//! Statics calculation note: the traced loads and checks of every field (formulas, inputs,
//! standard references and assumptions), for the printable report.

use pv_graph::Instance;
use pv_model::command::keys;
use pv_model::{ArrayId, CommandError};
use pv_pipeline::nodes::{ballast::Ballast, descent::Descent, loads::ZoneLoads};
use serde::Serialize;
use specta::Type;

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::STORE_FAILURE).with_text("detail", e.to_string())
}

/// Calculation note of one field.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FieldNote {
    pub array_id: ArrayId,
    /// JSON object `{ loads, descent, ballast }` of the engine's traced results (each `null`
    /// when it does not apply or cannot be computed: the statics summary says why).
    pub json: String,
}

/// Traced statics of every field of the open project.
#[tauri::command]
#[specta::specta]
pub async fn statics_note(
    state: tauri::State<'_, crate::state::AppState>,
) -> Result<Vec<FieldNote>, CommandError> {
    let project = state.with(|s| Ok(s.project().clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut graph = pv_pipeline::new_graph();
        pv_pipeline::sync_project(&mut graph, &project).map_err(failure)?;
        project
            .arrays
            .iter()
            .map(|a| {
                let i = Instance::Array(a.id);
                let loads = graph.get::<ZoneLoads>(i).ok();
                let descent = graph.get::<Descent>(i).ok();
                let ballast = graph.get::<Ballast>(i).ok();
                let json = serde_json::to_string(&serde_json::json!({
                    "loads": loads.as_deref(),
                    "descent": descent.as_deref(),
                    "ballast": ballast.as_deref(),
                }))
                .map_err(failure)?;
                Ok(FieldNote {
                    array_id: a.id,
                    json,
                })
            })
            .collect()
    })
    .await
    .map_err(failure)?
}
