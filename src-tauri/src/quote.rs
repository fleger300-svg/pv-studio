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

fn load(app: &AppHandle) -> Result<Option<Catalog>, CommandError> {
    let p = path(app)?;
    if !p.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&p).map_err(failure)?;
    serde_json::from_str(&text).map(Some).map_err(failure)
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
    let bom = {
        let c = state.results.read().unwrap_or_else(PoisonError::into_inner);
        c.bom.as_ref().and_then(|r| match &r.outcome {
            BomOutcome::Ok { bom } => Some(bom.clone()),
            BomOutcome::Failed { .. } => None,
        })
    };
    tauri::async_runtime::spawn_blocking(move || {
        let cables = pv_pipeline::batch::cables_of(&project);
        let input = pv_quote::input_from_project(&project, &catalog, &cables, bom.as_ref());
        let quote = pv_quote::compute(&input, &project.quote, &catalog);
        QuoteReport { quote, input }
    })
    .await
    .map_err(failure)
}
