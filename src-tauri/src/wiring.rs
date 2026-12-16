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

/// Up to three inverter sets for the open project at the DC/AC `ratio`, each strung and
/// checked (M1.3): from the library's inverters, priced from the pricing workbook when it
/// has the model. Nothing is changed in the project.
#[tauri::command]
#[specta::specta]
pub async fn wiring_propose_inverters(
    app: AppHandle,
    state: State<'_, AppState>,
    ratio: f64,
) -> Result<pv_electrical::propose::InverterProposals, CommandError> {
    let catalog = crate::quote::load(&app).ok().flatten();
    let candidates = state.with_library(|lib| {
        let rows = lib
            .search(&pv_library::SearchQuery {
                family: Some(pv_model::component::ComponentFamily::Inverter),
                limit: Some(5000),
                ..Default::default()
            })
            .map_err(CommandError::from)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let Some(entry) = lib.get(row.id).map_err(CommandError::from)? else {
                continue;
            };
            let c = entry.component;
            let price_chf = catalog.as_ref().and_then(|cat| price_of(cat, &c));
            out.push(pv_electrical::propose::Candidate {
                snapshot: pv_model::component::ComponentSnapshot {
                    component: c,
                    price: None,
                },
                price_chf,
            });
        }
        Ok(out)
    })?;
    state.with(|store| {
        Ok(pv_electrical::propose::propose(
            store.project(),
            &candidates,
            ratio,
            3,
        ))
    })
}

/// Price of a library inverter in the pricing workbook: same brand, closest model.
fn price_of(cat: &pv_quote::Catalog, c: &pv_model::component::Component) -> Option<f64> {
    let pv_model::ComponentSpec::Inverter(spec) = &c.spec else {
        return None;
    };
    let brand = pv_quote::catalog::brand_of(&c.manufacturer);
    let same: Vec<pv_quote::Product> = cat
        .products(pv_quote::Category::Inverters)
        .iter()
        .filter(|p| p.brand() == brand && p.price > 0.0)
        .cloned()
        .collect();
    pv_quote::catalog::best_match(
        &same,
        &crate::quote::library_name(c),
        Some(spec.ac.nominal_power_w / 1000.0),
    )
    // The model must match: a product of the right power alone is not the same inverter.
    .filter(|p| {
        p.kw.is_none_or(|kw| (kw * 1000.0 - spec.ac.nominal_power_w).abs() < 600.0)
    })
    .map(|p| p.price)
}
