//! Layout commands for the array panel: a new array's defaults, and the automatic layout
//! of a face as one explicit batch (applied with `apply_command`: one undo).

use pv_layout::Search;
use pv_model::command::keys;
use pv_model::component::{presets, ComponentSpec};
use pv_model::{Command, CommandError, PanelArray, RoofFaceId};
use tauri::State;

use crate::state::AppState;

/// A new array for a roof face: the base catalogue's module (LONGi LR7-54HVH-490M) and
/// system (K2 SingleRail), usual gaps and setbacks. The components are frozen when the array
/// is applied (`apply_layout` / `apply_command`).
#[tauri::command]
#[specta::specta]
pub async fn default_array(
    state: State<'_, AppState>,
    face_id: RoofFaceId,
) -> Result<PanelArray, CommandError> {
    state.with(|store| default_array_for(&state, store.project(), face_id))
}

/// See [`default_array`].
pub(crate) fn default_array_for(
    state: &AppState,
    project: &pv_model::Project,
    face_id: RoofFaceId,
) -> Result<PanelArray, CommandError> {
    {
        let store_project = project;
        let face = store_project
            .roof_face(face_id)
            .ok_or_else(|| CommandError::new(keys::ENTITY_UNKNOWN).with_text("kind", "roofFace"))?;
        let mut array = pv_layout::default_array(face);
        // The module as frozen in the project, else as the library holds it now.
        let module = match store_project.component(presets::LR7_54HVH_490M) {
            Some(s) => Some(s.component.clone()),
            None => state
                .with_library(|lib| {
                    Ok(lib
                        .get(presets::LR7_54HVH_490M)
                        .map_err(CommandError::from)?
                        .map(|e| e.component))
                })
                .ok()
                .flatten(),
        };
        if let Some(ComponentSpec::Module(m)) = module.as_ref().map(|c| &c.spec) {
            array.module_length_m = m.length_m;
            array.module_width_m = m.width_m;
            array.module = Some(presets::LR7_54HVH_490M);
            array.mounting = Some(presets::K2_SINGLE_RAIL);
        }
        Ok(array)
    }
}

/// The layout batch of `array`, preceded by the adoption of the library components it refers
/// to that the project lacks (the planner validates the array against the project, so they
/// are frozen on a copy first). One batch: one undo step.
pub(crate) fn layout_command(
    state: &AppState,
    project: &pv_model::Project,
    array: &PanelArray,
) -> Result<Command, CommandError> {
    let completed = state.complete_command(
        project,
        Command::UpsertArray {
            array: Box::new(array.clone()),
            at: None,
        },
    )?;
    let Command::Batch { mut commands } = completed else {
        return pv_layout::plan_layout(project, array, Search::default());
    };
    let adopt = commands.remove(0);
    let mut preview = project.clone();
    adopt.apply(&mut preview)?;
    let layout = pv_layout::plan_layout(&preview, array, Search::default())?;
    Ok(Command::Batch {
        commands: vec![adopt, layout],
    })
}

/// The batch that gives `array` (new or changed) its settings and lays out its whole face
/// again. Pure: nothing changes until the front-end applies it.
#[tauri::command]
#[specta::specta]
pub async fn plan_layout(
    state: State<'_, AppState>,
    array: PanelArray,
) -> Result<Command, CommandError> {
    state.with(|store| layout_command(&state, store.project(), &array))
}

/// Plans and applies the layout of `array`'s face in one call (the journal records the
/// explicit batch, like `apply_command`): large fields do not send their thousands of
/// module slots to the front-end and back.
#[tauri::command]
#[specta::specta]
pub async fn apply_layout(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    array: PanelArray,
) -> Result<crate::commands::ApplyResult, CommandError> {
    state.with(|store| {
        let started = std::time::Instant::now();
        let cmd = layout_command(&state, store.project(), &array)?;
        let changes = store
            .apply(&cmd, pv_store::Author::User)
            .map_err(CommandError::from)?;
        crate::commands::finish(&app, &state, store, changes, started)
    })
}

/// The batch that turns `face_id` into one east-west ballasted field with the mounting
/// system `mounting` (library or project id): the face's other arrays are replaced, the
/// module is the face's current one (else the default), the tilt is the system's. Library
/// components the project lacks are frozen first. One batch: one undo step.
pub(crate) fn east_west_command(
    state: &AppState,
    project: &pv_model::Project,
    face_id: RoofFaceId,
    mounting: pv_model::ComponentId,
) -> Result<Command, CommandError> {
    let mut template = default_array_for(state, project, face_id)?;
    // Keep the module the face already carries.
    if let Some(a) = project
        .arrays
        .iter()
        .find(|a| a.roof_face_id == face_id && a.module.is_some())
    {
        template.module = a.module;
        template.module_length_m = a.module_length_m;
        template.module_width_m = a.module_width_m;
    }
    template.mounting = Some(mounting);
    let completed = state.complete_command(
        project,
        Command::UpsertArray {
            array: Box::new(template.clone()),
            at: None,
        },
    )?;
    let mut preview = project.clone();
    let adopt = match completed {
        Command::Batch { mut commands } if commands.len() > 1 => {
            let adopt = commands.remove(0);
            adopt.apply(&mut preview)?;
            Some(adopt)
        }
        _ => None,
    };
    let tilt = match preview.component(mounting).map(|s| &s.component.spec) {
        Some(ComponentSpec::MountingSystem(m)) => match &m.structure {
            pv_model::component::MountingStructure::Ballasted { ballast } => {
                ballast.module_tilt_deg
            }
            pv_model::component::MountingStructure::CrestClipped { clips } => clips.module_tilt_deg,
            pv_model::component::MountingStructure::CrossRail { .. } => {
                return Err(CommandError::new(keys::LAYOUT_INVALID_PARAMETERS)
                    .with_text("detail", "not an east-west ballasted system"));
            }
        },
        _ => return Err(CommandError::new(keys::ENTITY_UNKNOWN).with_text("kind", "component")),
    };
    let ew = pv_layout::plan_east_west(&preview, &template, tilt, Search::default())?;
    Ok(match adopt {
        Some(a) => Command::Batch {
            commands: vec![a, ew],
        },
        None => ew,
    })
}

/// Turns a roof face into one east-west ballasted field (see [`east_west_command`]) and
/// applies it.
#[tauri::command]
#[specta::specta]
pub async fn apply_east_west(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    face_id: RoofFaceId,
    mounting: pv_model::ComponentId,
) -> Result<crate::commands::ApplyResult, CommandError> {
    state.with(|store| {
        let started = std::time::Instant::now();
        let cmd = east_west_command(&state, store.project(), face_id, mounting)?;
        let changes = store
            .apply(&cmd, pv_store::Author::User)
            .map_err(CommandError::from)?;
        crate::commands::finish(&app, &state, store, changes, started)
    })
}

/// A ballasted east-west mounting system of the library, for the east-west picker.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EastWestSystem {
    pub id: pv_model::ComponentId,
    pub label: String,
    /// Module tilt of the system [°].
    pub tilt_deg: f64,
}

/// The library's east-west mounting systems (ballasted, or clipped to a trapezoidal sheet).
#[tauri::command]
#[specta::specta]
pub async fn east_west_systems(
    state: State<'_, AppState>,
) -> Result<Vec<EastWestSystem>, CommandError> {
    state.with_library(|lib| {
        let rows = lib
            .search(&pv_library::SearchQuery {
                family: Some(pv_model::component::ComponentFamily::MountingSystem),
                ..pv_library::SearchQuery::default()
            })
            .map_err(CommandError::from)?;
        let mut out = Vec::new();
        for r in rows {
            let Some(e) = lib.get(r.id).map_err(CommandError::from)? else {
                continue;
            };
            if let ComponentSpec::MountingSystem(m) = &e.component.spec {
                let tilt = match &m.structure {
                    pv_model::component::MountingStructure::Ballasted { ballast } => {
                        Some(ballast.module_tilt_deg)
                    }
                    pv_model::component::MountingStructure::CrestClipped { clips } => {
                        Some(clips.module_tilt_deg)
                    }
                    pv_model::component::MountingStructure::CrossRail { .. } => None,
                };
                if let Some(tilt_deg) = tilt {
                    out.push(EastWestSystem {
                        id: r.id,
                        label: r.label.clone(),
                        tilt_deg,
                    });
                }
            }
        }
        Ok(out)
    })
}
