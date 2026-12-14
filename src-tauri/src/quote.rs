//! Quote (« chiffrage »): the pricing workbook imported on this computer, and the quote of the
//! open project.
//!
//! The catalog lives in the app data folder (`quote_catalog.json`): prices are never in the
//! project file, the repository or any request. The quote settings (site figures, options,
//! corrections) are in the project and change through `SetQuote`.

use std::path::PathBuf;
use std::sync::PoisonError;

use pv_library::import::{ImportCell, ImportSheet};
use pv_model::command::keys;
use pv_model::CommandError;
use pv_pipeline::BomOutcome;
use pv_quote::{Catalog, CatalogImportReport, Category, Product, Quote, QuoteInput};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager, State};

use crate::state::AppState;

const FILE: &str = "quote_catalog.json";

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::STORE_FAILURE).with_text("detail", e.to_string())
}

fn path(app: &AppHandle) -> Result<PathBuf, CommandError> {
    let dir = app.path().app_data_dir().map_err(failure)?;
    std::fs::create_dir_all(&dir).map_err(failure)?;
    Ok(dir.join(FILE))
}

pub(crate) fn load(app: &AppHandle) -> Result<Option<Catalog>, CommandError> {
    let p = path(app)?;
    if !p.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&p).map_err(failure)?;
    serde_json::from_str(&text).map(Some).map_err(failure)
}

/// A library component's name as the quote matches it (as `pv_quote::link`'s labels).
pub(crate) fn library_name(c: &pv_model::component::Component) -> String {
    if c.model.is_empty() {
        c.label.clone()
    } else {
        format!("{} {}", c.manufacturer, c.model)
    }
}

/// The bill of materials of the last pipeline run, if it succeeded.
pub(crate) fn current_bom(state: &AppState) -> Option<pv_bom::Bom> {
    let c = state.results.read().unwrap_or_else(PoisonError::into_inner);
    c.bom.as_ref().and_then(|r| match &r.outcome {
        BomOutcome::Ok { bom } => Some(bom.clone()),
        BomOutcome::Failed { .. } => None,
    })
}

/// Prices a battery of the project in several sizes: the quote with it minus the quote
/// without it (client price excl. VAT: battery packs, BMS, INOBAT fee, accessories,
/// workforce, overheads and margins). A size is priced with the packs of the matched
/// product's series that come closest to its capacity (the workbook sells e.g. 7, 14 and
/// 21 kWh packs).
pub(crate) struct BatteryPricer {
    input: QuoteInput,
    settings: pv_model::QuoteSettings,
    catalog: Catalog,
    base_price: f64,
    /// The matched product's series: (key, kWh) of each pack.
    series: Vec<(String, f64)>,
}

impl BatteryPricer {
    /// `None` when the battery is not in the workbook.
    pub(crate) fn new(
        project: &pv_model::Project,
        battery: &pv_model::Battery,
        battery_name: &str,
        catalog: Catalog,
        bom: Option<&pv_bom::Bom>,
    ) -> Option<Self> {
        let mut p = project.clone();
        p.consumption.battery = Some(pv_model::Battery {
            modules: Some(1),
            ..battery.clone()
        });
        let cables = pv_pipeline::batch::cables_of(&p);
        let name = battery_name.to_owned();
        let input = pv_quote::input_with_names(&p, &catalog, &cables, bom, &|_| Some(name.clone()));
        let key = input.batteries.first()?.key.clone()?;
        let matched = catalog.get(Category::Bess, &key)?.clone();
        let word = pv_quote::series_word(&matched.model);
        let series = catalog
            .products(Category::Bess)
            .iter()
            .filter(|x| x.oem == matched.oem && pv_quote::series_word(&x.model) == word)
            .filter_map(|x| x.kwh.map(|k| (x.key.clone(), k)))
            .collect();
        let mut base = input.clone();
        base.batteries.clear();
        let base_price = pv_quote::compute(&base, &p.quote, &catalog).price;
        Some(Self {
            input,
            settings: p.quote,
            catalog,
            base_price,
            series,
        })
    }

    /// Installed price of a size of `modules` modules and `kwh` usable kWh [CHF].
    pub(crate) fn price(&self, modules: u32, kwh: f64) -> f64 {
        let mut input = self.input.clone();
        if let Some(b) = input.batteries.first_mut() {
            match pv_quote::closest_packs(&self.series, kwh) {
                Some((key, n)) => {
                    b.key = Some(key);
                    b.quantity = n;
                }
                // Capacities unknown in the workbook: one of the matched product per module.
                None => b.quantity = f64::from(modules.max(1)),
            }
        }
        pv_quote::compute(&input, &self.settings, &self.catalog).price - self.base_price
    }
}

/// The imported workbook, without its prices.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CatalogStatus {
    pub source: String,
    pub version: String,
    pub imported: String,
    pub products: u32,
    /// Cranes of the workbook, by name (the lifting choice).
    pub cranes: Vec<String>,
    /// Trench types of the workbook.
    pub trenches: Vec<String>,
    #[specta(optional)]
    pub report: Option<CatalogImportReport>,
}

fn status(c: &Catalog, report: Option<CatalogImportReport>) -> CatalogStatus {
    CatalogStatus {
        source: c.source.clone(),
        version: c.version.clone(),
        imported: c.imported.clone(),
        products: u32::try_from(c.len()).unwrap_or(u32::MAX),
        cranes: c.params.cranes.iter().map(|x| x.name.clone()).collect(),
        trenches: c.params.trenching.iter().map(|x| x.name.clone()).collect(),
        report,
    }
}

fn to_cell(c: ImportCell) -> pv_quote::Cell {
    match c {
        ImportCell::Empty => pv_quote::Cell::Empty,
        ImportCell::Text(s) => pv_quote::Cell::Text(s),
        ImportCell::Number(n) => pv_quote::Cell::Number(n),
    }
}

fn now() -> String {
    // Local time is not needed: the date tells which workbook is in use.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let rem = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        rem / 3600,
        rem / 60 % 60
    )
}

/// Imports the pricing workbook (sheets read by the front end) and keeps its catalog on this
/// computer, replacing the previous one.
#[tauri::command]
#[specta::specta]
pub async fn quote_import_workbook(
    app: AppHandle,
    file_name: String,
    sheets: Vec<ImportSheet>,
) -> Result<CatalogStatus, CommandError> {
    let sheets: pv_quote::Sheets = sheets
        .into_iter()
        .map(|s| {
            (
                s.name,
                s.rows
                    .into_iter()
                    .map(|r| r.into_iter().map(to_cell).collect())
                    .collect(),
            )
        })
        .collect();
    let (catalog, report) = pv_quote::workbook::read(&sheets, &file_name, &now())
        .map_err(|e| CommandError::new(keys::QUOTE_WORKBOOK).with_text("detail", e))?;
    let json = serde_json::to_string(&catalog).map_err(failure)?;
    std::fs::write(path(&app)?, json).map_err(failure)?;
    Ok(status(&catalog, Some(report)))
}

/// The workbook in use, `None` before the first import.
#[tauri::command]
#[specta::specta]
pub async fn quote_catalog_status(app: AppHandle) -> Result<Option<CatalogStatus>, CommandError> {
    Ok(load(&app)?.map(|c| status(&c, None)))
}

/// Products of one family, for the pickers.
#[tauri::command]
#[specta::specta]
pub async fn quote_products(
    app: AppHandle,
    category: Category,
) -> Result<Vec<Product>, CommandError> {
    Ok(load(&app)?
        .map(|c| c.products(category).to_vec())
        .unwrap_or_default())
}

/// The quote of the open project and what it read from the design.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuoteReport {
    pub quote: Quote,
    pub input: QuoteInput,
    /// What the quick offer chose (project designed without 3-D).
    #[specta(optional)]
    pub quick: Option<pv_quote::QuickSizing>,
}

/// The quote of `project` with the last bill of materials of the pipeline (the open
/// project's) and `catalog`.
pub(crate) fn quote_of(
    state: &AppState,
    project: &pv_model::Project,
    catalog: &Catalog,
) -> QuoteReport {
    let bom = current_bom(state);
    // The battery is chosen from the library, not frozen into the project: its name.
    let battery_name = project
        .consumption
        .battery
        .as_ref()
        .and_then(|b| b.component)
        .and_then(|id| state.with_library(|lib| Ok(lib.get(id)?)).ok().flatten())
        .map(|e| library_name(&e.component));
    let cables = pv_pipeline::batch::cables_of(project);
    let input = pv_quote::input_with_names(project, catalog, &cables, bom.as_ref(), &|_| {
        battery_name.clone()
    });
    let quote = pv_quote::compute(&input, &project.quote, catalog);
    let quick = pv_quote::quick_sizing(project, catalog);
    QuoteReport {
        quote,
        input,
        quick,
    }
}

/// Computes the quote of the open project.
#[tauri::command]
#[specta::specta]
pub async fn quote_compute(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<QuoteReport, CommandError> {
    let catalog = load(&app)?.ok_or_else(|| CommandError::new(keys::QUOTE_NO_CATALOG))?;
    let project = state.with(|store| Ok(store.project().clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        quote_of(&state, &project, &catalog)
    })
    .await
    .map_err(failure)
}

/// The quote's client price split between the PV installation and the battery, as the
/// economic study takes them (`Economics::investment_chf` is the installation without the
/// battery, `Battery::price_chf` the battery).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuoteInvestment {
    /// Client price excl. VAT without the battery [CHF].
    pub pv_chf: f64,
    /// What the battery adds to the client price excl. VAT (packs, BMS, INOBAT fee,
    /// accessories, workforce, overheads and margins) [CHF]; `None` without a battery in the
    /// quote.
    #[specta(optional)]
    pub battery_chf: Option<f64>,
    pub vat_pct: f64,
}

/// Splits the open project's quote into investment and battery price (as the battery sizes
/// are priced: the quote with the battery minus the quote without it).
#[tauri::command]
#[specta::specta]
pub async fn quote_investment(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<QuoteInvestment, CommandError> {
    let catalog = load(&app)?.ok_or_else(|| CommandError::new(keys::QUOTE_NO_CATALOG))?;
    let project = state.with(|store| Ok(store.project().clone()))?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let full = quote_of(&state, &project, &catalog);
        if full.input.batteries.is_empty() {
            return QuoteInvestment {
                pv_chf: full.quote.price,
                battery_chf: None,
                vat_pct: full.quote.vat_pct,
            };
        }
        let mut input = full.input;
        input.batteries.clear();
        let pv = pv_quote::compute(&input, &project.quote, &catalog).price;
        QuoteInvestment {
            pv_chf: pv,
            battery_chf: Some((full.quote.price - pv).max(0.0)),
            vat_pct: full.quote.vat_pct,
        }
    })
    .await
    .map_err(failure)
}

/// The company's letterhead for documents built by the front end (the printed quote).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Letterhead {
    /// The logo as an SVG document.
    pub logo_svg: String,
    pub address: Vec<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn company_letterhead() -> Result<Letterhead, CommandError> {
    Ok(Letterhead {
        logo_svg: pv_cad::logo::svg(),
        address: pv_cad::strings::COMPANY_ADDRESS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    })
}
