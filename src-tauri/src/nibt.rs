//! NIBT protections and single-line diagram of the open project (`pv-nibt`), and saving the
//! drawing the front end exports (DXF / SVG).

use std::path::PathBuf;

use pv_model::command::keys;
use pv_model::CommandError;
use pv_nibt::facts::InverterFacts;
use pv_nibt::sld::{Sld, TitleBlock};
use pv_nibt::Evaluation;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::state::AppState;

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::STORE_FAILURE).with_text("detail", e.to_string())
}

/// Protections, diagram and the inverter facts they used.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NibtReport {
    pub evaluation: Evaluation,
    pub diagram: Sld,
    /// Per inverter of the evaluation, with the inverter unit's name.
    pub inverters: Vec<(String, InverterFacts)>,
    /// Inverter units left out (no component, no strings or no module data).
    pub skipped: Vec<String>,
}

/// Evaluates the protections of the open project and draws its single-line diagram; `date`
/// goes into the title block.
#[tauri::command]
#[specta::specta]
pub async fn nibt_report(
    state: State<'_, AppState>,
    date: String,
) -> Result<NibtReport, CommandError> {
    let project = state.with(|store| Ok(store.project().clone()))?;
    // The battery is chosen from the library, not frozen into the project: its model.
    let battery_model = project
        .consumption
        .battery
        .as_ref()
        .and_then(|b| b.component)
        .and_then(|id| state.with_library(|lib| Ok(lib.get(id)?)).ok().flatten())
        .map(|e| e.component.model.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let inputs = pv_nibt::project::inputs(&project, battery_model);
        let evaluation = pv_nibt::evaluate(&inputs);
        let title = TitleBlock {
            project: project.name.clone(),
            address: project
                .site
                .location
                .as_ref()
                .map(|l| l.label.clone())
                .unwrap_or_default(),
            date,
        };
        let diagram = pv_nibt::sld::draw(&inputs, &evaluation, &title);
        let kept: Vec<&str> = inputs.inverters.iter().map(|i| i.name.as_str()).collect();
        let skipped = project
            .wiring
            .inverters
            .iter()
            .filter(|u| !kept.contains(&u.name.as_str()))
            .map(|u| u.name.clone())
            .collect();
        NibtReport {
            inverters: inputs
                .inverters
                .iter()
                .map(|i| (i.name.clone(), i.facts.clone()))
                .collect(),
            evaluation,
            diagram,
            skipped,
        }
    })
    .await
    .map_err(failure)
}

/// Saves a drawing the front end built (`kind`: `dxf` or `svg`). Without `path`, asks where
/// (native dialog, `suggested_name` pre-filled); `None` when the user cancels.
#[tauri::command]
#[specta::specta]
pub async fn save_drawing(
    app: AppHandle,
    suggested_name: String,
    kind: String,
    text: String,
    path: Option<String>,
) -> Result<Option<String>, CommandError> {
    let ext = if kind == "svg" { "svg" } else { "dxf" };
    let target: PathBuf = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let chosen = app
                .dialog()
                .file()
                .set_file_name(&suggested_name)
                .add_filter(ext.to_uppercase(), &[ext])
                .blocking_save_file();
            match chosen {
                Some(file) => file.into_path().map_err(failure)?,
                None => return Ok(None),
            }
        }
    };
    std::fs::write(&target, text).map_err(failure)?;
    Ok(Some(target.display().to_string()))
}
