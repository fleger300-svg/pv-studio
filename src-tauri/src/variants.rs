//! Project variants (as in PVsyst): several versions of one installation in the same file,
//! each with its key figures, to compare them.
//!
//! The figures of the variant being edited are computed live; those of the others were
//! computed when they were left (`pv_store::variants`).

use std::collections::BTreeMap;

use pv_model::component::ComponentSpec;
use pv_model::{CommandError, ModuleState, Project};
use pv_solar::{simulate, SimulationAssumptions};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use pv_model::ProjectSummary;

use crate::commands::summary;
use crate::state::AppState;

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(pv_model::command::keys::STORE_FAILURE).with_text("detail", e.to_string())
}

/// Key figures of a variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VariantFigures {
    /// Modules laid out (active), and their peak power [kWp] (`None` when no module has
    /// electrical data); fields typed in by hand count when there is no 3-D layout.
    pub modules: u32,
    #[specta(optional)]
    pub peak_kwp: Option<f64>,
    /// Module models used, most modules first.
    pub module_labels: Vec<String>,
    /// Inverters, « 2 × model », and their total AC power [kW] (`None` without inverter).
    pub inverters: Vec<String>,
    #[specta(optional)]
    pub inverter_ac_kw: Option<f64>,
    /// Simulated AC yield [kWh], specific yield [kWh/kWp] and performance ratio [-]; `None`
    /// without weather or modules.
    #[specta(optional)]
    pub yield_kwh: Option<f64>,
    #[specta(optional)]
    pub specific_yield: Option<f64>,
    #[specta(optional)]
    pub performance_ratio: Option<f64>,
    /// Self-consumption and autarky rates [-], net present value [CHF] and payback
    /// [years]; `None` without a consumption profile.
    #[specta(optional)]
    pub self_consumption_rate: Option<f64>,
    #[specta(optional)]
    pub autarky_rate: Option<f64>,
    #[specta(optional)]
    pub npv_chf: Option<f64>,
    #[specta(optional)]
    pub payback_years: Option<f64>,
    /// Usable battery capacity [kWh], when the variant has a battery.
    #[specta(optional)]
    pub battery_kwh: Option<f64>,
    /// Client price incl. VAT [CHF] from the pricing workbook; `None` when no workbook is
    /// loaded.
    #[specta(optional)]
    pub quote_total_chf: Option<f64>,
}

/// One variant of the project.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VariantInfo {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    /// The variant being edited.
    pub active: bool,
    /// Live for the active variant; as stored when the others were left.
    #[specta(optional)]
    pub figures: Option<VariantFigures>,
    /// Shared data (site, tariffs, load) changed since these figures were computed.
    pub stale: bool,
}

/// The project's variants (empty until the first one is made) and the figures of the
/// project as it stands.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VariantList {
    pub variants: Vec<VariantInfo>,
    pub current: VariantFigures,
    /// The load profile is common to the variants (site and tariffs always are).
    pub share_load: bool,
}

/// `(label, count)` sorted by count, then label.
fn ranked(counts: BTreeMap<String, u32>) -> Vec<(String, u32)> {
    let mut v: Vec<_> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

/// What the variant holds (modules, power, inverters), without simulation.
fn design_figures(project: &Project) -> VariantFigures {
    let mut per_array: BTreeMap<pv_model::ArrayId, u32> = BTreeMap::new();
    for m in &project.modules {
        if m.state == ModuleState::Active {
            *per_array.entry(m.array_id).or_default() += 1;
        }
    }
    let mut modules = 0;
    let mut peak_w = None::<f64>;
    let mut labels: BTreeMap<String, u32> = BTreeMap::new();
    for a in &project.arrays {
        let n = per_array.get(&a.id).copied().unwrap_or(0);
        if n == 0 {
            continue;
        }
        modules += n;
        let module = a.module.and_then(|id| project.component(id));
        if let Some(s) = module {
            if let ComponentSpec::Module(spec) = &s.component.spec {
                if let Some(e) = &spec.electrical {
                    *peak_w.get_or_insert(0.0) += e.pmax_w * f64::from(n);
                }
            }
            *labels.entry(s.component.label.clone()).or_default() += n;
        }
    }
    let mut peak_kwp = peak_w.map(|w| w / 1000.0);
    if modules == 0 && !project.quick.arrays.is_empty() {
        peak_kwp = Some(project.quick.arrays.iter().map(|a| a.peak_kw).sum());
    }
    let mut inverters: BTreeMap<String, u32> = BTreeMap::new();
    let mut inverter_ac_kw = None::<f64>;
    for inv in &project.wiring.inverters {
        let Some(s) = project.component(inv.component) else {
            continue;
        };
        if let ComponentSpec::Inverter(spec) = &s.component.spec {
            *inverter_ac_kw.get_or_insert(0.0) += spec.ac.nominal_power_w / 1000.0;
        }
        *inverters.entry(s.component.label.clone()).or_default() += 1;
    }
    if project.wiring.inverters.is_empty() {
        inverter_ac_kw = project.quick.inverter_ac_kw;
    }
    VariantFigures {
        modules,
        peak_kwp,
        module_labels: ranked(labels).into_iter().map(|(l, _)| l).collect(),
        inverters: ranked(inverters)
            .into_iter()
            .map(|(l, n)| format!("{n} × {l}"))
            .collect(),
        inverter_ac_kw,
        yield_kwh: None,
        specific_yield: None,
        performance_ratio: None,
        self_consumption_rate: None,
        autarky_rate: None,
        npv_chf: None,
        payback_years: None,
        battery_kwh: project.consumption.battery.as_ref().map(|b| b.capacity_kwh),
        quote_total_chf: None,
    }
}

/// Every key figure of `project`. The quote uses the pipeline's last bill of materials:
/// only meaningful for the open project (`with_quote`).
fn figures(app: &AppHandle, project: &Project, with_quote: bool) -> VariantFigures {
    let mut f = design_figures(project);
    if let Ok(y) = simulate(project, &SimulationAssumptions::of(project)) {
        f.yield_kwh = Some(y.ac_energy_kwh);
        f.specific_yield = Some(y.specific_yield);
        f.performance_ratio = Some(y.performance_ratio);
    }
    if let Ok((pv, load, filled)) = crate::consumption::series(project) {
        let r = pv_storage::report(&project.consumption, &pv, &load, filled);
        f.self_consumption_rate = Some(r.flows.self_consumption_rate);
        f.autarky_rate = Some(r.flows.autarky_rate);
        f.npv_chf = Some(r.economics.npv_chf);
        f.payback_years = r.economics.payback_years;
    }
    if with_quote {
        if let Ok(Some(catalog)) = crate::quote::load(app) {
            let state = app.state::<AppState>();
            f.quote_total_chf = Some(
                crate::quote::quote_of(&state, project, &catalog)
                    .quote
                    .total,
            );
        }
    }
    f
}

/// Figures of the open project (off the store lock).
async fn current_figures(
    app: &AppHandle,
    state: &AppState,
) -> Result<VariantFigures, CommandError> {
    let project = state.with(|store| Ok(store.project().clone()))?;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || figures(&app, &project, true))
        .await
        .map_err(failure)
}

fn parse_id(id: &str) -> Result<Uuid, CommandError> {
    Uuid::parse_str(id).map_err(|_| {
        CommandError::new(pv_model::command::keys::VARIANT_UNKNOWN).with_text("id", id.to_owned())
    })
}

fn to_json(f: &VariantFigures) -> Result<String, CommandError> {
    serde_json::to_string(f).map_err(failure)
}

/// The project's variants with their figures (the active one's computed now).
#[tauri::command]
#[specta::specta]
pub async fn variant_list(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<VariantList, CommandError> {
    let current = current_figures(&app, &state).await?;
    let (records, share_load) =
        state.with(|store| Ok((store.variants()?, store.variants_share_load()?)))?;
    let variants = records
        .into_iter()
        .map(|r| VariantInfo {
            id: r.id.to_string(),
            name: r.name,
            created_at: r.created_at,
            updated_at: r.updated_at,
            active: r.active,
            stale: r.stale && !r.active,
            figures: if r.active {
                Some(current.clone())
            } else {
                r.figures_json.and_then(|j| serde_json::from_str(&j).ok())
            },
        })
        .collect();
    Ok(VariantList {
        variants,
        current,
        share_load,
    })
}

/// Saves the project as it stands in its variant (the first time, as a variant named
/// `base_name`), then makes a copy of it named `name` the variant being edited. The undo
/// history is cleared.
#[tauri::command]
#[specta::specta]
pub async fn variant_add(
    app: AppHandle,
    state: State<'_, AppState>,
    base_name: String,
    name: String,
) -> Result<String, CommandError> {
    let f = to_json(&current_figures(&app, &state).await?)?;
    let id = state.with(|store| Ok(store.add_variant(&base_name, Some(&f), &name)?))?;
    Ok(id.to_string())
}

/// Saves the variant being edited, then opens variant `id` (the 3-D model, wiring,
/// consumption… everything is replaced; the undo history is cleared).
#[tauri::command]
#[specta::specta]
pub async fn variant_open(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ProjectSummary, CommandError> {
    let id = parse_id(&id)?;
    let f = to_json(&current_figures(&app, &state).await?)?;
    state.with_reloaded(|store| {
        store.open_variant(id, Some(&f))?;
        summary(store)
    })
}

/// Renames variant `id`.
#[tauri::command]
#[specta::specta]
pub async fn variant_rename(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<(), CommandError> {
    let id = parse_id(&id)?;
    state.with(|store| Ok(store.rename_variant(id, &name)?))
}

/// Deletes variant `id` (not the one being edited).
#[tauri::command]
#[specta::specta]
pub async fn variant_delete(state: State<'_, AppState>, id: String) -> Result<(), CommandError> {
    let id = parse_id(&id)?;
    state.with(|store| Ok(store.delete_variant(id)?))
}

/// Recomputes the stored figures of the variants not being edited from their copies (the
/// simulation and consumption study only: their quote needs their bill of materials and
/// stays as it was).
#[tauri::command]
#[specta::specta]
pub async fn variant_refresh(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), CommandError> {
    let stored = state.with(|store| {
        let mut out = Vec::new();
        for r in store.variants()? {
            if !r.active {
                let old: Option<VariantFigures> =
                    r.figures_json.and_then(|j| serde_json::from_str(&j).ok());
                out.push((r.id, store.variant_project(r.id)?, old));
            }
        }
        Ok(out)
    })?;
    let app2 = app.clone();
    let fresh = tauri::async_runtime::spawn_blocking(move || {
        stored
            .into_iter()
            .map(|(id, project, old)| {
                let mut f = figures(&app2, &project, false);
                f.quote_total_chf = old.and_then(|o| o.quote_total_chf);
                (id, f)
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(failure)?;
    state.with(|store| {
        for (id, f) in &fresh {
            store.set_variant_figures(*id, &to_json(f)?)?;
        }
        Ok(())
    })
}

/// Name of the variant being edited (`None` while the project has no variants): cheap, for
/// the title bar.
#[tauri::command]
#[specta::specta]
pub async fn variant_active(state: State<'_, AppState>) -> Result<Option<String>, CommandError> {
    state.with(|store| {
        Ok(store
            .variants()?
            .into_iter()
            .find(|v| v.active)
            .map(|v| v.name))
    })
}

/// Shares the load profile between the variants or not (sharing copies the current one into
/// the others).
#[tauri::command]
#[specta::specta]
pub async fn variant_share_load(
    state: State<'_, AppState>,
    share: bool,
) -> Result<(), CommandError> {
    state.with(|store| Ok(store.set_variants_share_load(share)?))
}
