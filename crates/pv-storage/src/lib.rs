//! PV Studio consumption and storage (M8).
//!
//! - [`profiles`]: standard load profiles scaled to the annual consumption.
//! - [`table`]: measured load curves from Excel sheets or CSV files (timestamp layouts,
//!   column and unit detection), on the quarter hours of the year, gaps reconstructed and
//!   counted; [`import`]: price curves (and the former CSV load reader).
//! - [`flows`]: hourly or quarter-hourly flows with an AC-coupled battery: self-consumption
//!   (scenario 1), peak shaving (scenario 2) or optimised on the bill (scenario 3, linear
//!   programme of [`bill`]; [`optimise`] is its fallback).
//! - [`tariffs`]: hourly purchase prices (flat, high/low, imported curve).
//! - [`sources`]: tariffs of the open services (ElCom by municipality, Groupe E and EKZ
//!   dynamic prices).
//! - [`sizes`]: the sizes a library battery can be built in.
//! - [`economics`]: cash flows, payback, net present value, cost of the kWh.

pub mod bill;
pub mod economics;
pub mod flows;
pub mod import;
pub mod optimise;
pub mod profiles;
pub mod sizes;
pub mod sources;
pub mod table;
pub mod tariffs;

use pv_model::{Battery, Consumption};
use serde::{Deserialize, Serialize};
use specta::Type;

pub use economics::{study, CashFlowYear, EconomicReport};
pub use flows::{simulate, steps_per_hour, to_steps, Flows, Totals};
pub use import::{parse_csv, parse_prices, HourlyLoad, HourlyPrices, ImportError};
pub use sizes::{sizes, BatterySize};
pub use table::{LoadImport, LoadImportOptions, LoadImportReport, LoadUnit};
pub use tariffs::{hourly_feed_in, hourly_prices};

/// The consumption study of a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConsumptionReport {
    /// With the project's battery (or without, if it has none).
    pub flows: Flows,
    /// Without battery, for comparison (`None` when the project has no battery).
    #[specta(optional)]
    pub without_battery: Option<Flows>,
    pub economics: EconomicReport,
    /// Hours of the load curve that were reconstructed.
    pub filled_hours: u32,
}

/// One candidate battery size, simulated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SizeResult {
    pub size: BatterySize,
    pub self_consumption_rate: f64,
    pub autarky_rate: f64,
    pub cycles: f64,
    /// Year-1 gain over no battery: grid purchases avoided minus feed-in lost, plus the
    /// power tariff saved [CHF].
    pub yearly_gain_chf: f64,
    /// Highest grid draw of the year (mean over a step) [kW].
    pub peak_grid_kw: f64,
    /// Installed price of this size [CHF] (from the pricing workbook), when known.
    #[specta(optional)]
    pub price_chf: Option<f64>,
    /// Net present value of adding this size over the study period [CHF]: the project's
    /// with the battery minus without it (replacements, degradation and discounting
    /// included), when the price is known.
    #[specta(optional)]
    pub npv_chf: Option<f64>,
    /// Price over the year-1 gain [years], when known and the gain is positive.
    #[specta(optional)]
    pub payback_years: Option<f64>,
}

/// Purchase prices and feed-in remuneration of each step [CHF/kWh].
fn step_prices(consumption: &Consumption, steps: usize) -> (Vec<f64>, Vec<f64>) {
    let k = steps_per_hour(steps);
    (
        to_steps(&hourly_prices(consumption), k, false),
        to_steps(&hourly_feed_in(consumption), k, false),
    )
}

/// The study of `consumption` against the PV production [kWh per step: hours or quarter
/// hours, as `load`].
#[must_use]
pub fn report(
    consumption: &Consumption,
    pv: &[f64],
    load: &[f64],
    filled_hours: u32,
) -> ConsumptionReport {
    let battery = consumption.battery.as_ref();
    let (prices, feed_in) = step_prices(consumption, load.len());
    let power = consumption.economics.power_chf_kw_month;
    let flows = simulate(pv, load, battery, &prices, &feed_in, power);
    let without = battery.map(|_| simulate(pv, load, None, &prices, &feed_in, power));
    let economics = study(&flows, battery, &consumption.economics);
    ConsumptionReport {
        flows,
        without_battery: without,
        economics,
        filled_hours,
    }
}

/// Every size of a library battery, simulated with the project's battery settings
/// (efficiency, reserve, strategy) and tariffs; `price_of` gives a size's installed price
/// when it is known, for its net present value.
#[must_use]
pub fn size_sweep(
    consumption: &Consumption,
    template: &Battery,
    candidates: &[BatterySize],
    pv: &[f64],
    load: &[f64],
    price_of: &dyn Fn(&BatterySize) -> Option<f64>,
) -> Vec<SizeResult> {
    let (prices, feed_in) = step_prices(consumption, load.len());
    let e = &consumption.economics;
    let power = e.power_chf_kw_month;
    let base = simulate(pv, load, None, &prices, &feed_in, power);
    let base_npv = study(&base, None, e).npv_chf;
    candidates
        .iter()
        .map(|s| {
            let b = Battery {
                capacity_kwh: s.capacity_kwh,
                power_kw: s.power_kw,
                modules: Some(s.modules),
                standby_kw: s.standby_kw,
                ..template.clone()
            };
            let f = simulate(pv, load, Some(&b), &prices, &feed_in, power);
            let gain = (base.purchase_cost_chf - f.purchase_cost_chf)
                - (base.feed_in_revenue_chf - f.feed_in_revenue_chf)
                + (base.monthly_peak_kw.iter().sum::<f64>()
                    - f.monthly_peak_kw.iter().sum::<f64>())
                    * e.power_chf_kw_month;
            let price = price_of(s);
            let npv = price.map(|p| {
                let priced = Battery {
                    price_chf: p,
                    ..b.clone()
                };
                study(&f, Some(&priced), e).npv_chf - base_npv
            });
            SizeResult {
                size: s.clone(),
                self_consumption_rate: f.self_consumption_rate,
                autarky_rate: f.autarky_rate,
                cycles: f.battery_cycles,
                yearly_gain_chf: gain,
                peak_grid_kw: f.peak_grid_kw,
                price_chf: price,
                npv_chf: npv,
                payback_years: price.filter(|_| gain > 0.0).map(|p| p / gain),
            }
        })
        .collect()
}
