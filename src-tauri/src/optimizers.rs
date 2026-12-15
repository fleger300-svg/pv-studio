//! Module optimizers against shading (B8): the yield gain of optimizers on the shaded
//! modules or on all of them, their price (the quote with them minus the quote without, from
//! the pricing workbook, or a unit price typed in) and their profitability over the
//! project's study period.

use pv_model::command::keys;
use pv_model::{Command, CommandError, ComponentId, Project, Wiring};
use pv_solar::optimizers::{
    optimizer_yields, scoped_wiring, shaded_modules, without_optimizers, OptimizerCase,
    OptimizerScope, OptimizerYields,
};
use pv_solar::{NotSimulated, SimulationAssumptions};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State};

use crate::state::AppState;

/// Where the value of a kWh comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum KwhValueSource {
    /// Typed in.
    Given,
    /// The consumption study: bill savings and feed-in over the PV energy.
    Consumption,
    /// No consumption profile: the extra energy is fed in.
    FeedIn,
    /// Neither profile nor feed-in price: the purchase price.
    Purchase,
    /// No tariff entered.
    None,
}

/// One case with its price and profitability.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OptimizerOffer {
    pub case: OptimizerCase,
    /// What the optimizers add to the client price excl. VAT [CHF], when known.
    #[specta(optional)]
    pub price_chf: Option<f64>,
    /// Year-1 value of the gain [CHF].
    pub yearly_chf: f64,
    #[specta(optional)]
    pub payback_years: Option<f64>,
    /// Over the study period, discounted, degradation included [CHF].
    #[specta(optional)]
    pub npv_chf: Option<f64>,
}

/// The study.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OptimizerStudy {
    pub base_ac_kwh: f64,
    pub near_shading: f64,
    pub modules: u32,
    pub shaded_modules: u32,
    pub current_optimizers: u32,
    /// Whether the near shading makes optimizers worth a look.
    pub worth_a_look: bool,
    pub value_chf_kwh: f64,
    pub value_source: KwhValueSource,
    /// Whether the price comes from the pricing workbook (else typed in, or unknown).
    pub priced_from_workbook: bool,
    pub offers: Vec<OptimizerOffer>,
}

fn internal(e: impl ToString) -> CommandError {
    CommandError::new(keys::STATICS_INTERNAL).with_text("detail", e.to_string())
}

fn not_simulated(e: NotSimulated) -> CommandError {
    match e {
        NotSimulated::NoWeather => CommandError::new(keys::YIELD_NO_WEATHER),
        NotSimulated::NoModules => CommandError::new(keys::YIELD_NO_MODULES),
    }
}

/// The value of a PV kWh: typed in, else from the consumption study, else the feed-in or
/// purchase price.
fn kwh_value(project: &Project, given: Option<f64>) -> (f64, KwhValueSource) {
    if let Some(v) = given.filter(|v| v.is_finite() && *v >= 0.0) {
        return (v, KwhValueSource::Given);
    }
    let e = &project.consumption.economics;
    if project.consumption.profile.is_some() {
        if let Ok((pv, load, filled)) = crate::consumption::series(project) {
            let r = pv_storage::report(&project.consumption, &pv, &load, filled);
            let f = &r.flows;
            if f.year.pv_kwh > 0.0 && (f.load_cost_chf > 0.0 || f.feed_in_revenue_chf > 0.0) {
                let value =
                    (f.load_cost_chf - f.purchase_cost_chf + f.feed_in_revenue_chf) / f.year.pv_kwh;
                return (value, KwhValueSource::Consumption);
            }
        }
    }
    if e.feed_in_chf_kwh > 0.0 {
        (e.feed_in_chf_kwh, KwhValueSource::FeedIn)
    } else if e.purchase_chf_kwh > 0.0 {
        (e.purchase_chf_kwh, KwhValueSource::Purchase)
    } else {
        (0.0, KwhValueSource::None)
    }
}

/// Net present value of `yearly` CHF in year 1 for `price` CHF, over the project's study
/// period with its degradation and discount rate.
fn npv(project: &Project, price: f64, yearly: f64) -> f64 {
    let e = &project.consumption.economics;
    (1..=e.lifetime_years).fold(-price, |acc, y| {
        let k = f64::from(y - 1);
        acc + yearly * (1.0 - e.degradation).powf(k) / (1.0 + e.discount_rate).powf(f64::from(y))
    })
}

/// The open project with `optimizer` adopted (the study needs its record).
fn with_component(
    state: &AppState,
    project: &Project,
    optimizer: ComponentId,
) -> Result<Project, CommandError> {
    let probe = pv_solar::optimizers::with_optimizers(&project.wiring, optimizer, &|_| true);
    let cmd = state.complete_command(
        project,
        Command::SetWiring {
            wiring: Box::new(probe),
        },
    )?;
    let mut p = project.clone();
    if let Command::Batch { commands } = cmd {
        for c in commands
            .iter()
            .filter(|c| matches!(c, Command::AdoptComponents { .. }))
        {
            c.apply(&mut p)?;
        }
    }
    if !matches!(
        p.component(optimizer).map(|c| &c.component.spec),
        Some(pv_model::component::ComponentSpec::Optimizer(_))
    ) {
        return Err(
            CommandError::new(keys::COMPONENT_WRONG_FAMILY).with_text("id", optimizer.to_string())
        );
    }
    Ok(p)
}

/// The optimizer study of the open project with `optimizer` (a library optimizer):
/// `value_chf_kwh` and `unit_price_chf` override the value of a kWh and the price from the
/// workbook.
#[tauri::command]
#[specta::specta]
pub async fn optimizer_study(
    app: AppHandle,
    state: State<'_, AppState>,
    optimizer: ComponentId,
    value_chf_kwh: Option<f64>,
    unit_price_chf: Option<f64>,
) -> Result<OptimizerStudy, CommandError> {
    let project = state.with(|store| Ok(store.project().clone()))?;
    if project.wiring.strings.is_empty() {
        return Err(CommandError::new(keys::OPTIMIZERS_NO_STRINGS));
    }
    let project = with_component(&state, &project, optimizer)?;
    let catalog = crate::quote::load(&app).ok().flatten();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let yields: OptimizerYields =
            optimizer_yields(&project, optimizer, &SimulationAssumptions::of(&project))
                .map_err(not_simulated)?;
        let (value, source) = kwh_value(&project, value_chf_kwh);
        let quote_price = |w: &Wiring| -> Option<(f64, bool)> {
            let catalog = catalog.as_ref()?;
            let mut p = project.clone();
            p.wiring = w.clone();
            let r = crate::quote::quote_of(&state, &p, catalog);
            let matched = r.input.optimizers.iter().all(|o| o.key.is_some());
            Some((r.quote.price, matched))
        };
        let unit = unit_price_chf.filter(|v| v.is_finite() && *v >= 0.0);
        let base_quote = if unit.is_none() {
            quote_price(&without_optimizers(&project.wiring))
        } else {
            None
        };
        // The shaded modules again, for the wiring of each case (cheap next to the yields).
        let shaded = if base_quote.is_some() {
            shaded_modules(&project, project.assumptions.albedo)
                .map(|(s, _)| s)
                .unwrap_or_default()
        } else {
            Default::default()
        };
        let mut from_workbook = false;
        let offers = yields
            .cases
            .iter()
            .map(|c| {
                let price = match unit {
                    Some(u) => Some(u * f64::from(c.optimizers)),
                    None => base_quote.and_then(|(base, _)| {
                        let w = scoped_wiring(&project, optimizer, c.scope, &shaded);
                        let (with, matched) = quote_price(&w)?;
                        matched.then(|| {
                            from_workbook = true;
                            with - base
                        })
                    }),
                };
                let yearly = c.gain_kwh * value;
                OptimizerOffer {
                    case: c.clone(),
                    price_chf: price,
                    yearly_chf: yearly,
                    payback_years: price.filter(|_| yearly > 0.0).map(|p| p / yearly),
                    npv_chf: price.map(|p| npv(&project, p, yearly)),
                }
            })
            .collect();
        Ok(OptimizerStudy {
            base_ac_kwh: yields.base_ac_kwh,
            near_shading: yields.near_shading,
            modules: yields.modules,
            shaded_modules: yields.shaded_modules,
            current_optimizers: yields.current_optimizers,
            worth_a_look: yields.near_shading >= pv_solar::optimizers::WORTH_A_LOOK,
            value_chf_kwh: value,
            value_source: source,
            priced_from_workbook: from_workbook,
            offers,
        })
    })
    .await
    .map_err(internal)?
}

/// Sets `optimizer` on the modules of `scope` (as the study counts them now) or, without a
/// scope, removes every optimizer: one undo step.
#[tauri::command]
#[specta::specta]
pub async fn optimizers_apply(
    app: AppHandle,
    state: State<'_, AppState>,
    optimizer: ComponentId,
    scope: Option<OptimizerScope>,
) -> Result<crate::commands::ApplyResult, CommandError> {
    let project = state.with(|store| Ok(store.project().clone()))?;
    let wiring = match scope {
        None => without_optimizers(&project.wiring),
        Some(scope) => {
            let p = project.clone();
            let (shaded, _) = tauri::async_runtime::spawn_blocking(move || {
                shaded_modules(&p, p.assumptions.albedo)
            })
            .await
            .map_err(internal)?
            .map_err(not_simulated)?;
            scoped_wiring(&project, optimizer, scope, &shaded)
        }
    };
    state.with(|store| {
        let started = std::time::Instant::now();
        let cmd = state.complete_command(
            store.project(),
            Command::SetWiring {
                wiring: Box::new(wiring),
            },
        )?;
        let changes = store
            .apply(&cmd, pv_store::Author::User)
            .map_err(CommandError::from)?;
        crate::commands::finish(&app, &state, store, changes, started)
    })
}
