//! Consumption study of the open project (M8): self-consumption with the battery, economic
//! study, battery sizes, and the import of a measured load curve.

use std::path::PathBuf;

use pv_model::command::keys;
use pv_model::component::ComponentSpec;
use pv_model::{Battery, CommandError, ComponentId, LoadProfile, PriceCurve, Project};
use pv_solar::{simulate, NotSimulated, SimulationAssumptions};
use pv_storage::{ConsumptionReport, ImportError, SizeResult};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::state::AppState;

fn internal(e: impl ToString) -> CommandError {
    CommandError::new(keys::STATICS_INTERNAL).with_text("detail", e.to_string())
}

/// Hourly PV production and consumption of the project [kWh], with the reconstructed hours.
fn series(project: &Project) -> Result<(Vec<f64>, Vec<f64>, u32), CommandError> {
    let profile = project
        .consumption
        .profile
        .as_ref()
        .ok_or_else(|| CommandError::new(keys::CONSUMPTION_NO_PROFILE))?;
    let yield_report =
        simulate(project, &SimulationAssumptions::default()).map_err(|e| match e {
            NotSimulated::NoWeather => CommandError::new(keys::YIELD_NO_WEATHER),
            NotSimulated::NoModules => CommandError::new(keys::YIELD_NO_MODULES),
        })?;
    let temps = project.site.weather.as_ref().map(|w| w.temp_c.as_slice());
    let load = pv_storage::profiles::hourly(profile, temps);
    let filled = match profile {
        LoadProfile::Measured { filled_hours, .. } => *filled_hours,
        LoadProfile::Standard { .. } => 0,
    };
    let pv = yield_report
        .hourly_ac_kwh
        .iter()
        .map(|&x| f64::from(x))
        .collect();
    Ok((pv, load, filled))
}

/// Self-consumption, battery and economics of the open project.
#[tauri::command]
#[specta::specta]
pub async fn consumption_report(
    state: State<'_, AppState>,
) -> Result<ConsumptionReport, CommandError> {
    let project = state.with(|store| Ok(store.project().clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        let (pv, load, filled) = series(&project)?;
        Ok(pv_storage::report(&project.consumption, &pv, &load, filled))
    })
    .await
    .map_err(internal)?
}

/// Every size of a library battery simulated on the open project (with its battery's
/// efficiency and reserve, or typical ones).
#[tauri::command]
#[specta::specta]
pub async fn battery_sizes(
    state: State<'_, AppState>,
    component: ComponentId,
) -> Result<Vec<SizeResult>, CommandError> {
    let entry = state.with_library(|lib| {
        lib.get(component)?.ok_or_else(|| {
            CommandError::new(keys::COMPONENT_UNKNOWN).with_text("id", component.to_string())
        })
    })?;
    let ComponentSpec::Battery(spec) = entry.component.spec else {
        return Err(CommandError::new(keys::CONSUMPTION_NOT_BATTERY));
    };
    let project = state.with(|store| Ok(store.project().clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        let (pv, load, _) = series(&project)?;
        let template = project.consumption.battery.clone().unwrap_or(Battery {
            component: Some(component),
            modules: None,
            capacity_kwh: 1.0,
            power_kw: 1.0,
            round_trip_efficiency: spec
                .round_trip_efficiency_pct
                .map_or(0.9, |p| (p / 100.0).clamp(0.5, 1.0)),
            min_soc: 0.1,
            price_chf: 0.0,
            life_years: 15,
            peak_limit_kw: None,
            price_optimised: false,
        });
        let candidates = pv_storage::sizes(&spec);
        Ok(pv_storage::size_sweep(
            &project.consumption,
            &template,
            &candidates,
            &pv,
            &load,
        ))
    })
    .await
    .map_err(internal)?
}

/// Reads a measured load curve (CSV): the profile to set with `SetLoadProfile`, or `None`
/// when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn read_load_curve(
    app: AppHandle,
    path: Option<String>,
) -> Result<Option<LoadProfile>, CommandError> {
    let path = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let chosen = app
                .dialog()
                .file()
                .add_filter("CSV", &["csv", "txt"])
                .blocking_pick_file();
            match chosen {
                Some(file) => file.into_path().map_err(internal)?,
                None => return Ok(None),
            }
        }
    };
    let text = std::fs::read(&path).map_err(internal)?;
    // UTF-8, else Latin-1 (Excel exports).
    let text = String::from_utf8(text.clone())
        .unwrap_or_else(|_| text.iter().map(|&b| char::from(b)).collect());
    let load = pv_storage::parse_csv(&text).map_err(|e| match e {
        ImportError::NoData => CommandError::new(keys::CONSUMPTION_NO_DATA),
        ImportError::TooShort => CommandError::new(keys::CONSUMPTION_TOO_SHORT),
    })?;
    let source = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(Some(LoadProfile::Measured {
        source,
        hourly_kwh: load.hourly_kwh,
        filled_hours: load.filled_hours,
    }))
}

/// The file chosen in a dialog (CSV), or `path`; `None` when the dialog is cancelled.
fn pick_csv(app: &AppHandle, path: Option<String>) -> Result<Option<PathBuf>, CommandError> {
    match path {
        Some(p) => Ok(Some(PathBuf::from(p))),
        None => match app
            .dialog()
            .file()
            .add_filter("CSV", &["csv", "txt"])
            .blocking_pick_file()
        {
            Some(file) => Ok(Some(file.into_path().map_err(internal)?)),
            None => Ok(None),
        },
    }
}

/// UTF-8, else Latin-1 (Excel exports).
fn read_text(path: &std::path::Path) -> Result<String, CommandError> {
    let bytes = std::fs::read(path).map_err(internal)?;
    Ok(String::from_utf8(bytes.clone())
        .unwrap_or_else(|_| bytes.iter().map(|&b| char::from(b)).collect()))
}

/// Reads an hourly price curve (CSV, 15 min or hourly; CHF/kWh, Rp./kWh or CHF/MWh): the
/// curve to set with `SetPriceCurve`, or `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn read_price_curve(
    app: AppHandle,
    path: Option<String>,
) -> Result<Option<PriceCurve>, CommandError> {
    let Some(path) = pick_csv(&app, path)? else {
        return Ok(None);
    };
    let prices = pv_storage::parse_prices(&read_text(&path)?).map_err(|e| match e {
        ImportError::NoData => CommandError::new(keys::CONSUMPTION_NO_DATA),
        ImportError::TooShort => CommandError::new(keys::CONSUMPTION_TOO_SHORT),
    })?;
    let source = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(Some(PriceCurve {
        source,
        chf_kwh: prices.chf_kwh,
        filled_hours: prices.filled_hours,
    }))
}
