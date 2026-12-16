//! Writing exported files (Excel bills of materials) chosen by the user.
//!
//! The front end builds the file in a Web Worker; Rust only asks where to save it (native
//! « Enregistrer sous » dialog) and writes the bytes.

use std::path::PathBuf;

use pv_model::command::keys;
use pv_model::CommandError;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::STORE_FAILURE).with_text("detail", e.to_string())
}

/// Saves `bytes` as an Excel file. Without `path`, asks the user where (native dialog,
/// `suggested_name` pre-filled); `None` when the user cancels. With `path` (automation,
/// e.g. tests), writes there without asking.
#[tauri::command]
#[specta::specta]
pub async fn save_export(
    app: AppHandle,
    suggested_name: String,
    bytes: Vec<u8>,
    path: Option<String>,
) -> Result<Option<String>, CommandError> {
    let target: PathBuf = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let chosen = app
                .dialog()
                .file()
                .set_file_name(&suggested_name)
                .add_filter("Excel", &["xlsx"])
                .blocking_save_file();
            match chosen {
                Some(file) => file.into_path().map_err(failure)?,
                None => return Ok(None),
            }
        }
    };
    std::fs::write(&target, bytes).map_err(failure)?;
    Ok(Some(target.display().to_string()))
}

/// Exports the plan of the open project as DXF (English layers). Without `path`, asks where
/// (native dialog); `None` when the user cancels.
#[tauri::command]
#[specta::specta]
pub async fn export_dxf(
    app: AppHandle,
    state: tauri::State<'_, crate::state::AppState>,
    path: Option<String>,
) -> Result<Option<String>, CommandError> {
    let (project, name) = state.with(|s| Ok((s.project().clone(), s.project().name.clone())))?;
    // Rails and fixations as the pipeline lays them out (with the statics' spacing).
    let mut graph = pv_pipeline::new_graph();
    pv_pipeline::sync_project(&mut graph, &project).map_err(failure)?;
    let mut hardware = std::collections::HashMap::new();
    for a in &project.arrays {
        if let Ok(hw) =
            graph.get::<pv_pipeline::nodes::layout::Hardware>(pv_graph::Instance::Array(a.id))
        {
            if let Some(hw) = hw.as_ref() {
                hardware.insert(a.id, hw.clone());
            }
        }
    }
    let dxf = pv_cad::plan_dxf(&project, &hardware);
    let target: PathBuf = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let chosen = app
                .dialog()
                .file()
                .set_file_name(format!("{name}.dxf"))
                .add_filter("DXF", &["dxf"])
                .blocking_save_file();
            match chosen {
                Some(file) => file.into_path().map_err(failure)?,
                None => return Ok(None),
            }
        }
    };
    std::fs::write(&target, dxf).map_err(failure)?;
    Ok(Some(target.display().to_string()))
}

/// The house string plan of the open project (A3 sheet; the front end renders and saves it
/// as SVG or DXF through `save_drawing`).
#[tauri::command]
#[specta::specta]
pub async fn string_plan(
    state: tauri::State<'_, crate::state::AppState>,
    title: pv_cad::strings::PlanTitle,
) -> Result<pv_cad::strings::StringPlan, CommandError> {
    let project = state.with(|s| Ok(s.project().clone()))?;
    Ok(pv_cad::strings::string_plan(&project, &title))
}

/// The house ballast plan of the open project: blocks per position from the statics of every
/// east-west field, edge strips from the wind zones of their roofs.
#[tauri::command]
#[specta::specta]
pub async fn ballast_plan(
    state: tauri::State<'_, crate::state::AppState>,
    title: pv_cad::strings::PlanTitle,
) -> Result<pv_cad::ballast::BallastSheet, CommandError> {
    use pv_cad::ballast::{ballast_plan, BallastField, BallastPosition, EdgeZone};
    use pv_graph::Instance;
    use pv_pipeline::nodes::{ballast::Ballast, components::MountingNode, geometry::ZoneGeom};

    let project = state.with(|s| Ok(s.project().clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut graph = pv_pipeline::new_graph();
        pv_pipeline::sync_project(&mut graph, &project).map_err(failure)?;
        let mut fields = Vec::new();
        let mut zones: Vec<EdgeZone> = Vec::new();
        for a in &project.arrays {
            let i = Instance::Array(a.id);
            // A field whose statics fail is left out (the health view reports it).
            let Ok(plan) = graph.get::<Ballast>(i) else {
                continue;
            };
            let Some(plan) = plan.as_ref() else {
                continue;
            };
            let Ok(mounting) = graph.get::<MountingNode>(i) else {
                continue;
            };
            let Some(spec) = mounting.as_ref().as_ref().and_then(|m| m.ballast.clone()) else {
                continue;
            };
            let mut blocks = vec![0; plan.pairs.len()];
            for g in &plan.groups {
                for &(pos, n) in &g.blocks_per_position {
                    if let Some(b) = blocks.get_mut(pos) {
                        *b += n;
                    }
                }
            }
            fields.push(BallastField {
                array: a.id,
                product: format!("{} {}", spec.manufacturer, spec.product),
                block_name: spec.block_name.clone(),
                block_mass_kg: spec.block_mass_kg,
                positions: plan
                    .pairs
                    .iter()
                    .zip(blocks)
                    .map(|(p, blocks)| BallastPosition {
                        modules: std::iter::once(p.module).chain(p.partner).collect(),
                        blocks,
                    })
                    .collect(),
            });
            if !zones.iter().any(|z| z.face == a.roof_face_id) {
                if let Ok(g) = graph.get::<ZoneGeom>(Instance::Face(a.roof_face_id)) {
                    zones.push(EdgeZone {
                        face: a.roof_face_id,
                        strip_m: g.strip(),
                        corner_m: g.corner_length(),
                    });
                }
            }
        }
        Ok(ballast_plan(&project, &fields, &zones, &title))
    })
    .await
    .map_err(failure)?
}
