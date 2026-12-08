//! Consumption and storage (M8): the site's load profile, an optional battery and the
//! economic parameters of the project. Tariffs and subsidies are project parameters, never
//! constants of the code: every default amount is 0 (not entered).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::command::{keys, CommandError};
use crate::ids::ComponentId;
use crate::weather::HOURS_PER_YEAR;

/// Standard load profile shapes, scaled to the annual consumption.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LoadProfileKind {
    /// Household: morning and evening peaks, higher in winter.
    Household,
    /// Household with a heat pump: much higher in winter, flatter over the day.
    HouseholdHeatPump,
    /// Shop: opening hours, six days a week.
    Commerce,
    /// Office: working hours, five days a week.
    Office,
    /// Industry: two shifts on working days, base load at night and at weekends.
    Industry,
}

/// The site's consumption over a year.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type"
)]
pub enum LoadProfile {
    /// A standard shape scaled to `annual_kwh`.
    Standard {
        kind: LoadProfileKind,
        annual_kwh: f64,
    },
    /// A measured load curve, resampled to hours (8760 values, kWh per hour).
    Measured {
        /// File it came from (name only).
        source: String,
        hourly_kwh: Vec<f32>,
        /// Hours that were missing and reconstructed from the same weekday and month.
        #[serde(default)]
        filled_hours: u32,
    },
}

impl LoadProfile {
    fn validate(&self) -> Result<(), CommandError> {
        let ok = match self {
            LoadProfile::Standard { annual_kwh, .. } => {
                annual_kwh.is_finite() && (0.0..=1e9).contains(annual_kwh)
            }
            LoadProfile::Measured { hourly_kwh, .. } => {
                hourly_kwh.len() == HOURS_PER_YEAR
                    && hourly_kwh.iter().all(|x| x.is_finite() && *x >= 0.0)
            }
        };
        ok.then_some(()).ok_or_else(|| invalid("profile"))
    }
}

/// A stationary battery, AC-coupled for the energy flows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    /// Library battery it was sized from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub component: Option<ComponentId>,
    /// Modules of that battery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub modules: Option<u32>,
    /// Usable capacity [kWh].
    pub capacity_kwh: f64,
    /// Charge and discharge power limit [kW].
    pub power_kw: f64,
    /// Round-trip efficiency (AC to AC) [-].
    pub round_trip_efficiency: f64,
    /// State of charge kept in reserve [-].
    pub min_soc: f64,
    /// Price of the battery, installed [CHF] (0: not entered).
    #[serde(default)]
    pub price_chf: f64,
    /// Expected life [years]; replaced at its end within the study period.
    #[serde(default = "default_battery_life")]
    pub life_years: u32,
    /// Peak shaving (scenario 2): the grid draw is held under this limit [kW]; the battery
    /// then discharges only above it and also charges from the grid below it. `None`:
    /// self-consumption (scenario 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub peak_limit_kw: Option<f64>,
}

fn default_battery_life() -> u32 {
    15
}

impl Battery {
    fn validate(&self) -> Result<(), CommandError> {
        let ok = self.capacity_kwh.is_finite()
            && self.capacity_kwh > 0.0
            && self.power_kw.is_finite()
            && self.power_kw > 0.0
            && (0.5..=1.0).contains(&self.round_trip_efficiency)
            && (0.0..0.9).contains(&self.min_soc)
            && self.price_chf.is_finite()
            && self.price_chf >= 0.0
            && self.life_years >= 1
            && self.peak_limit_kw.is_none_or(|p| p.is_finite() && p > 0.0);
        ok.then_some(()).ok_or_else(|| invalid("battery"))
    }
}

/// Economic parameters of the project (CHF, without VAT unless the user enters it so).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Economics {
    /// Price of the PV installation, installed (battery apart) [CHF].
    pub investment_chf: f64,
    /// One-time subsidy (e.g. Pronovo one-off remuneration) [CHF].
    pub subsidy_chf: f64,
    /// Electricity purchase price, energy and grid use [CHF/kWh].
    pub purchase_chf_kwh: f64,
    /// Feed-in remuneration [CHF/kWh].
    pub feed_in_chf_kwh: f64,
    /// Yearly operation and maintenance [CHF].
    pub maintenance_chf_year: f64,
    /// Inverter replacement [CHF], in `inverter_replacement_year`.
    pub inverter_replacement_chf: f64,
    pub inverter_replacement_year: u32,
    /// Study period [years].
    pub lifetime_years: u32,
    /// Discount rate [-].
    pub discount_rate: f64,
    /// Yearly loss of PV output [-].
    pub degradation: f64,
    /// Yearly change of the purchase price [-].
    pub price_escalation: f64,
    /// Power tariff on the month's highest grid draw [CHF/kW/month] (0: none).
    pub power_chf_kw_month: f64,
}

impl Default for Economics {
    fn default() -> Self {
        Self {
            investment_chf: 0.0,
            subsidy_chf: 0.0,
            purchase_chf_kwh: 0.0,
            feed_in_chf_kwh: 0.0,
            maintenance_chf_year: 0.0,
            inverter_replacement_chf: 0.0,
            inverter_replacement_year: 15,
            lifetime_years: 25,
            discount_rate: 0.02,
            degradation: 0.005,
            price_escalation: 0.0,
            power_chf_kw_month: 0.0,
        }
    }
}

impl Economics {
    fn validate(&self) -> Result<(), CommandError> {
        let money = [
            self.investment_chf,
            self.subsidy_chf,
            self.purchase_chf_kwh,
            self.feed_in_chf_kwh,
            self.maintenance_chf_year,
            self.inverter_replacement_chf,
            self.power_chf_kw_month,
        ];
        let ok = money.iter().all(|v| v.is_finite() && *v >= 0.0)
            && (1..=50).contains(&self.lifetime_years)
            && (0.0..0.5).contains(&self.discount_rate)
            && (0.0..0.1).contains(&self.degradation)
            && (-0.2..0.2).contains(&self.price_escalation);
        ok.then_some(()).ok_or_else(|| invalid("economics"))
    }
}

/// Consumption, storage and economics of the project; replaced as a whole by
/// `SetConsumption`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Consumption {
    #[specta(optional)]
    pub profile: Option<LoadProfile>,
    #[specta(optional)]
    pub battery: Option<Battery>,
    pub economics: Economics,
}

/// Validation of the parts, for the commands that replace one of them.
pub(crate) fn validate_profile(p: &LoadProfile) -> Result<(), CommandError> {
    p.validate()
}
pub(crate) fn validate_battery(b: &Battery) -> Result<(), CommandError> {
    b.validate()
}
pub(crate) fn validate_economics(e: &Economics) -> Result<(), CommandError> {
    e.validate()
}

fn invalid(field: &str) -> CommandError {
    CommandError::new(keys::ENTITY_INVALID).with_text("field", field)
}

/// The load profile without its hourly values (project summary).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type"
)]
pub enum LoadProfileSummary {
    Standard {
        kind: LoadProfileKind,
        annual_kwh: f64,
    },
    Measured {
        source: String,
        annual_kwh: f64,
        filled_hours: u32,
    },
}

impl From<&LoadProfile> for LoadProfileSummary {
    fn from(p: &LoadProfile) -> Self {
        match p {
            LoadProfile::Standard { kind, annual_kwh } => Self::Standard {
                kind: *kind,
                annual_kwh: *annual_kwh,
            },
            LoadProfile::Measured {
                source,
                hourly_kwh,
                filled_hours,
            } => Self::Measured {
                source: source.clone(),
                annual_kwh: hourly_kwh.iter().map(|&x| f64::from(x)).sum(),
                filled_hours: *filled_hours,
            },
        }
    }
}

/// Consumption, storage and economics without the hourly values (project summary).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConsumptionSummary {
    #[specta(optional)]
    pub profile: Option<LoadProfileSummary>,
    #[specta(optional)]
    pub battery: Option<Battery>,
    pub economics: Economics,
}

impl From<&Consumption> for ConsumptionSummary {
    fn from(c: &Consumption) -> Self {
        Self {
            profile: c.profile.as_ref().map(LoadProfileSummary::from),
            battery: c.battery.clone(),
            economics: c.economics.clone(),
        }
    }
}
