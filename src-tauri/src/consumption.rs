//! Consumption study of the open project (M8): self-consumption with the battery, economic
//! study, battery sizes, and the import of a measured load curve.

use std::path::PathBuf;
use std::sync::Mutex;

use pv_model::command::keys;
use pv_model::component::ComponentSpec;
use pv_model::{Battery, CommandError, ComponentId, LoadProfile, PriceCurve, Project};
use pv_solar::{simulate, NotSimulated, SimulationAssumptions};
use pv_storage::table::{self, Sheet};
use pv_storage::{ConsumptionReport, ImportError, LoadImport, LoadImportOptions, SizeResult};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::state::AppState;

fn internal(e: impl ToString) -> CommandError {
    CommandError::new(keys::STATICS_INTERNAL).with_text("detail", e.to_string())
}

/// PV production and consumption of the project [kWh per step: quarter hours for a measured
/// curve that has them, else hours], with the reconstructed hours.
pub(crate) fn series(project: &Project) -> Result<(Vec<f64>, Vec<f64>, u32), CommandError> {
    let profile = project
        .consumption
        .profile
        .as_ref()
        .ok_or_else(|| CommandError::new(keys::CONSUMPTION_NO_PROFILE))?;
    let yield_report =
        simulate(project, &SimulationAssumptions::of(project)).map_err(|e| match e {
            NotSimulated::NoWeather => CommandError::new(keys::YIELD_NO_WEATHER),
            NotSimulated::NoModules => CommandError::new(keys::YIELD_NO_MODULES),
        })?;
    let temps = project.site.weather.as_ref().map(|w| w.temp_c.as_slice());
    let load = pv_storage::profiles::steps(profile, temps);
    let filled = match profile {
        LoadProfile::Measured { filled_hours, .. } => *filled_hours,
        LoadProfile::Standard { .. } => 0,
    };
    let pv: Vec<f64> = yield_report
        .hourly_ac_kwh
        .iter()
        .map(|&x| f64::from(x))
        .collect();
    // Hourly weather: the PV of an hour is spread evenly over its quarters.
    let pv = pv_storage::to_steps(&pv, pv_storage::steps_per_hour(load.len()), true);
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
/// efficiency, reserve and strategy, or typical ones), priced from the pricing workbook
/// when it holds that battery, with each size's net present value.
#[tauri::command]
#[specta::specta]
pub async fn battery_sizes(
    app: AppHandle,
    state: State<'_, AppState>,
    component: ComponentId,
) -> Result<Vec<SizeResult>, CommandError> {
    let entry = state.with_library(|lib| {
        lib.get(component)?.ok_or_else(|| {
            CommandError::new(keys::COMPONENT_UNKNOWN).with_text("id", component.to_string())
        })
    })?;
    let name = crate::quote::library_name(&entry.component);
    let ComponentSpec::Battery(spec) = entry.component.spec else {
        return Err(CommandError::new(keys::CONSUMPTION_NOT_BATTERY));
    };
    let project = state.with(|store| Ok(store.project().clone()))?;
    // Without a workbook (or an unreadable one) the sizes are compared without prices.
    let catalog = crate::quote::load(&app).ok().flatten();
    let bom = crate::quote::current_bom(&state);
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
            standby_kw: 0.0,
        });
        let template = Battery {
            component: Some(component),
            ..template
        };
        let pricer = catalog.and_then(|c| {
            crate::quote::BatteryPricer::new(&project, &template, &name, c, bom.as_ref())
        });
        let candidates = pv_storage::sizes(&spec);
        Ok(pv_storage::size_sweep(
            &project.consumption,
            &template,
            &candidates,
            &pv,
            &load,
            &|s| pricer.as_ref().map(|p| p.price(s.modules, s.capacity_kwh)),
        ))
    })
    .await
    .map_err(internal)?
}

fn import_error(e: ImportError) -> CommandError {
    match e {
        ImportError::NoData => CommandError::new(keys::CONSUMPTION_NO_DATA),
        ImportError::TooShort => CommandError::new(keys::CONSUMPTION_TOO_SHORT),
    }
}

/// The table being imported (file name, sheets), kept while the user checks the column and
/// the unit.
static TABLE: Mutex<Option<(String, Vec<Sheet>)>> = Mutex::new(None);

/// A load curve file: Excel sheets read in the front end, or the text of a CSV file.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum LoadSource {
    Sheets { sheets: Vec<Sheet> },
    Text { text: String },
}

fn read_table(
    name: &str,
    sheets: &[Sheet],
    options: &LoadImportOptions,
) -> Result<LoadImport, CommandError> {
    table::read(sheets, name, options).map_err(import_error)
}

/// Reads a load curve file (kept for [`load_curve_options`]): the profile and what was
/// understood (layout, column, unit, interval, totals), to check before `SetLoadProfile`.
#[tauri::command]
#[specta::specta]
pub async fn load_curve_open(
    name: String,
    source: LoadSource,
    options: LoadImportOptions,
) -> Result<LoadImport, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let sheets = match source {
            LoadSource::Sheets { sheets } => sheets,
            LoadSource::Text { text } => vec![table::csv_sheet(&name, &text)],
        };
        let read = read_table(&name, &sheets, &options);
        *TABLE.lock().map_err(internal)? = Some((name, sheets));
        read
    })
    .await
    .map_err(internal)?
}

/// Reads the open load curve file again with other choices (sheet, column, unit, interval
/// labels).
#[tauri::command]
#[specta::specta]
pub async fn load_curve_options(options: LoadImportOptions) -> Result<LoadImport, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let guard = TABLE.lock().map_err(internal)?;
        let (name, sheets) = guard
            .as_ref()
            .ok_or_else(|| CommandError::new(keys::CONSUMPTION_NO_DATA))?;
        read_table(name, sheets, &options)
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
    let text = read_text(&path)?;
    let source = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let sheets = [table::csv_sheet(&source, &text)];
    Ok(Some(
        read_table(&source, &sheets, &LoadImportOptions::default())?.profile,
    ))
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
    let prices = pv_storage::parse_prices(&read_text(&path)?).map_err(import_error)?;
    let source = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok(Some(PriceCurve {
        source,
        chf_kwh: prices.chf_kwh,
        filled_hours: prices.filled_hours,
    }))
}
