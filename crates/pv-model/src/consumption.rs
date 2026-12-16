//! Consumption and storage (M8): the site's load profile, an optional battery and the
//! economic parameters of the project. Tariffs and subsidies are project parameters, never
//! constants of the code: every default amount is 0 (not entered).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::command::{keys, CommandError};
use crate::ids::ComponentId;
use crate::weather::HOURS_PER_YEAR;

/// Quarter hours of a 365-day year.
pub const QUARTERS_PER_YEAR: usize = HOURS_PER_YEAR * 4;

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
        /// The same curve in quarter hours (35 040 values, kWh per quarter hour) when the
        /// file had 15-minute steps or finer, else empty: the flows then keep the short
        /// peaks an hour would average out.
        #[serde(default)]
        quarter_kwh: Vec<f32>,
    },
}

impl LoadProfile {
    fn validate(&self) -> Result<(), CommandError> {
        let ok = match self {
            LoadProfile::Standard { annual_kwh, .. } => {
                annual_kwh.is_finite() && (0.0..=1e9).contains(annual_kwh)
            }
            LoadProfile::Measured {
                hourly_kwh,
                quarter_kwh,
                ..
            } => {
                let values = |v: &[f32]| v.iter().all(|x| x.is_finite() && *x >= 0.0);
                hourly_kwh.len() == HOURS_PER_YEAR
                    && values(hourly_kwh)
                    && (quarter_kwh.is_empty()
                        || (quarter_kwh.len() == QUARTERS_PER_YEAR && values(quarter_kwh)))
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
    /// Dynamic tariffs (scenario 3): charged (from the PV or the grid) and discharged hour by
    /// hour to lower the electricity bill, on the purchase tariff known in advance. Not with
    /// `peak_limit_kw`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional)]
    pub price_optimised: bool,
    /// Standby consumption of the battery system (auxiliaries), from its datasheet, drawn
    /// at every hour like a load [kW]; 0: not given.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[specta(optional)]
    pub standby_kw: f64,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(x: &f64) -> bool {
    *x == 0.0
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
            && self.peak_limit_kw.is_none_or(|p| p.is_finite() && p > 0.0)
            && !(self.price_optimised && self.peak_limit_kw.is_some())
            && self.standby_kw.is_finite()
            && (0.0..=100.0).contains(&self.standby_kw);
        ok.then_some(()).ok_or_else(|| invalid("battery"))
    }
}

/// How the purchase price varies over the year.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type"
)]
pub enum PurchaseTariff {
    /// `purchase_chf_kwh` at every hour.
    #[default]
    Flat,
    /// High tariff (`purchase_chf_kwh`) on working days from `high_start_h` to `high_end_h`,
    /// low tariff otherwise (the year starts on a Monday, as the load profiles).
    TimeOfUse {
        low_chf_kwh: f64,
        high_start_h: u8,
        high_end_h: u8,
    },
    /// The project's imported price curve (`Consumption::price_curve`); `purchase_chf_kwh`
    /// while none is imported.
    Hourly,
}

/// How the feed-in remuneration varies over the year.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FeedInTariff {
    /// `feed_in_chf_kwh` at every hour.
    #[default]
    Flat,
    /// The project's imported feed-in curve (`Consumption::feed_in_curve`), e.g. a
    /// remuneration indexed on the market price; `feed_in_chf_kwh` while none is imported.
    Hourly,
}

/// An hourly purchase price curve (e.g. spot prices with the grid charges), 8760 values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PriceCurve {
    /// File it came from (name only).
    pub source: String,
    /// [CHF/kWh], may be negative.
    pub chf_kwh: Vec<f32>,
    /// Hours that were missing and reconstructed.
    #[serde(default)]
    pub filled_hours: u32,
}

impl PriceCurve {
    fn validate(&self) -> Result<(), CommandError> {
        let ok = self.chf_kwh.len() == HOURS_PER_YEAR
            && self
                .chf_kwh
                .iter()
                .all(|x| x.is_finite() && (-10.0..=10.0).contains(x));
        ok.then_some(()).ok_or_else(|| invalid("priceCurve"))
    }

    /// Mean price [CHF/kWh].
    #[must_use]
    pub fn mean(&self) -> f64 {
        self.chf_kwh.iter().map(|&x| f64::from(x)).sum::<f64>() / self.chf_kwh.len().max(1) as f64
    }
}

/// The price curve without its values (project summary).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PriceCurveSummary {
    pub source: String,
    pub mean_chf_kwh: f64,
    pub min_chf_kwh: f64,
    pub max_chf_kwh: f64,
    pub filled_hours: u32,
}

impl From<&PriceCurve> for PriceCurveSummary {
    fn from(c: &PriceCurve) -> Self {
        let it = || c.chf_kwh.iter().map(|&x| f64::from(x));
        Self {
            source: c.source.clone(),
            mean_chf_kwh: c.mean(),
            min_chf_kwh: it().fold(f64::INFINITY, f64::min),
            max_chf_kwh: it().fold(f64::NEG_INFINITY, f64::max),
            filled_hours: c.filled_hours,
        }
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
    /// How the purchase price varies (flat by default).
    pub tariff: PurchaseTariff,
    /// How the feed-in remuneration varies (flat by default).
    pub feed_in_tariff: FeedInTariff,
    /// Where the purchase price comes from (e.g. the ElCom tariff of the municipality), for
    /// the record; `None` when typed in.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub tariff_source: Option<String>,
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
            tariff: PurchaseTariff::Flat,
            feed_in_tariff: FeedInTariff::Flat,
            tariff_source: None,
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
            && (-0.2..0.2).contains(&self.price_escalation)
            && self.tariff_source.as_ref().is_none_or(|t| t.len() <= 300)
            && match self.tariff {
                PurchaseTariff::Flat | PurchaseTariff::Hourly => true,
                PurchaseTariff::TimeOfUse {
                    low_chf_kwh,
                    high_start_h,
                    high_end_h,
                } => {
                    low_chf_kwh.is_finite()
                        && low_chf_kwh >= 0.0
                        && high_start_h < high_end_h
                        && high_end_h <= 24
                }
            };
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
    /// Imported hourly purchase prices (used by the `Hourly` tariff).
    #[specta(optional)]
    pub price_curve: Option<PriceCurve>,
    /// Imported hourly feed-in remuneration (used by the `Hourly` feed-in tariff).
    #[specta(optional)]
    pub feed_in_curve: Option<PriceCurve>,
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
pub(crate) fn validate_price_curve(c: &PriceCurve) -> Result<(), CommandError> {
    c.validate()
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
        /// Step of the stored curve [min]: 15 or 60.
        #[serde(default = "default_step_min")]
        step_min: u32,
        /// Highest consumption over a step [kW].
        #[serde(default)]
        peak_kw: f64,
    },
}

fn default_step_min() -> u32 {
    60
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
                quarter_kwh,
            } => {
                let (values, per_hour) = if quarter_kwh.is_empty() {
                    (hourly_kwh, 1.0)
                } else {
                    (quarter_kwh, 4.0)
                };
                Self::Measured {
                    source: source.clone(),
                    annual_kwh: hourly_kwh.iter().map(|&x| f64::from(x)).sum(),
                    filled_hours: *filled_hours,
                    step_min: if quarter_kwh.is_empty() { 60 } else { 15 },
                    peak_kw: values.iter().fold(0.0f64, |m, &x| m.max(f64::from(x))) * per_hour,
                }
            }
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
    #[specta(optional)]
    pub price_curve: Option<PriceCurveSummary>,
    #[specta(optional)]
    pub feed_in_curve: Option<PriceCurveSummary>,
}

impl From<&Consumption> for ConsumptionSummary {
    fn from(c: &Consumption) -> Self {
        Self {
            profile: c.profile.as_ref().map(LoadProfileSummary::from),
            battery: c.battery.clone(),
            economics: c.economics.clone(),
            price_curve: c.price_curve.as_ref().map(PriceCurveSummary::from),
            feed_in_curve: c.feed_in_curve.as_ref().map(PriceCurveSummary::from),
        }
    }
}
