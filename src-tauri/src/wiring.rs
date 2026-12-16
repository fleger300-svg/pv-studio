//! DC design: the checks of the open project's wiring, its cabling and the automatic
//! stringing.

use std::time::Instant;

use pv_electrical::WiringReport;
use pv_model::{Command, CommandError};
use pv_store::Author;
use tauri::{AppHandle, State};

use crate::commands::{finish, ApplyResult};
use crate::state::AppState;

/// Checks of the open project's inverters and strings (computed on demand: fast).
#[tauri::command]
#[specta::specta]
pub async fn wiring_report(state: State<'_, AppState>) -> Result<WiringReport, CommandError> {
    state.with(|store| Ok(pv_electrical::check(store.project())))
}

/// Cable lengths and sections, protections and cable totals of the open project.
#[tauri::command]
#[specta::specta]
pub async fn cabling_report(
    state: State<'_, AppState>,
) -> Result<pv_electrical::cabling::CablingReport, CommandError> {
    state.with(|store| Ok(pv_electrical::cabling::cabling(store.project())))
}

/// The lifelines of the open project's roof faces (ropes, posts, fall height).
#[tauri::command]
#[specta::specta]
pub async fn lifelines(
    state: State<'_, AppState>,
) -> Result<Vec<pv_layout::lifeline::LifelineReport>, CommandError> {
    state.with(|store| Ok(pv_layout::lifeline::lifelines(store.project())))
}

/// Rebuilds every unlocked string of the open project automatically. One undo step.
#[tauri::command]
#[specta::specta]
pub async fn wiring_auto(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ApplyResult, CommandError> {
    state.with(|store| {
        let started = Instant::now();
        let wiring = pv_electrical::auto::auto_string(store.project());
        let changes = store
            .apply(
                &Command::SetWiring {
                    wiring: Box::new(wiring),
                },
                Author::User,
            )
            .map_err(CommandError::from)?;
        finish(&app, &state, store, changes, started)
    })
}

/// Makes the modules `module_ids` one locked string of `tracker` of `inverter` (taken out
/// of the strings that held them): in that order when `in_pick_order`, else in a snake row
/// by row. One undo step.
#[tauri::command]
#[specta::specta]
pub async fn wiring_paint_string(
    app: AppHandle,
    state: State<'_, AppState>,
    inverter: pv_model::InverterId,
    tracker: u32,
    module_ids: Vec<u32>,
    in_pick_order: bool,
) -> Result<ApplyResult, CommandError> {
    state.with(|store| {
        let started = Instant::now();
        let wiring = pv_electrical::paint::paint_string(
            store.project(),
            inverter,
            tracker,
            &module_ids,
            in_pick_order,
        )?;
        let changes = store
            .apply(
                &Command::SetWiring {
                    wiring: Box::new(wiring),
                },
                Author::User,
            )
            .map_err(CommandError::from)?;
        finish(&app, &state, store, changes, started)
    })
}
