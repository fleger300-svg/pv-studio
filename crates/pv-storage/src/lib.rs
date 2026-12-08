//! PV Studio consumption and storage (M8).
//!
//! - [`profiles`]: standard load profiles scaled to the annual consumption.
//! - [`import`]: measured load curves (CSV, 15 min or hourly), resampled to hours, gaps
//!   reconstructed and counted.
//! - [`flows`]: hourly flows with an AC-coupled battery: self-consumption (scenario 1) or
//!   peak shaving (scenario 2).
//! - [`sizes`]: the sizes a library battery can be built in.
//! - [`economics`]: cash flows, payback, net present value, cost of the kWh.
//!
//! Dynamic tariffs (scenario 3) are not done yet.

pub mod economics;
pub mod flows;
pub mod import;
pub mod profiles;
pub mod sizes;

use pv_model::{Battery, Consumption};
use serde::{Deserialize, Serialize};
use specta::Type;

pub use economics::{study, CashFlowYear, EconomicReport};
pub use flows::{simulate, Flows, Totals};
pub use import::{parse_csv, HourlyLoad, ImportError};
pub use sizes::{sizes, BatterySize};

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
    /// Highest hourly grid draw of the year [kW].
    pub peak_grid_kw: f64,
}

/// The study of `consumption` against the hourly PV production [kWh].
#[must_use]
pub fn report(
    consumption: &Consumption,
    pv: &[f64],
    load: &[f64],
    filled_hours: u32,
) -> ConsumptionReport {
    let battery = consumption.battery.as_ref();
    let flows = simulate(pv, load, battery);
    let without = battery.map(|_| simulate(pv, load, None));
    let economics = study(&flows, battery, &consumption.economics);
    ConsumptionReport {
        flows,
        without_battery: without,
        economics,
        filled_hours,
    }
}

/// Every size of a library battery, simulated with the project's battery settings
/// (efficiency, reserve) and tariffs.
#[must_use]
pub fn size_sweep(
    consumption: &Consumption,
    template: &Battery,
    candidates: &[BatterySize],
    pv: &[f64],
    load: &[f64],
) -> Vec<SizeResult> {
    let base = simulate(pv, load, None);
    let e = &consumption.economics;
    candidates
        .iter()
        .map(|s| {
            let b = Battery {
                capacity_kwh: s.capacity_kwh,
                power_kw: s.power_kw,
                modules: Some(s.modules),
                ..template.clone()
            };
            let f = simulate(pv, load, Some(&b));
            let gain = (base.year.purchased_kwh() - f.year.purchased_kwh()) * e.purchase_chf_kwh
                - (base.year.feed_in_kwh - f.year.feed_in_kwh) * e.feed_in_chf_kwh
                + (base.monthly_peak_kw.iter().sum::<f64>()
                    - f.monthly_peak_kw.iter().sum::<f64>())
                    * e.power_chf_kw_month;
            SizeResult {
                size: s.clone(),
                self_consumption_rate: f.self_consumption_rate,
                autarky_rate: f.autarky_rate,
                cycles: f.battery_cycles,
                yearly_gain_chf: gain,
                peak_grid_kw: f.peak_grid_kw,
            }
        })
        .collect()
}
