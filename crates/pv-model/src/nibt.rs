//! Site facts for the NIBT protections and the single-line diagram (`pv-nibt`): earthing
//! system, building category, lightning protection, supply, installation of the AC cables,
//! EV charger. Part of the wiring (replaced with it by `SetWiring`).

use serde::{Deserialize, Serialize};

/// Coupling of the battery (as the battery component's).
pub use crate::component::BatteryCoupling;
use specta::Type;

/// Earthing system of the building.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
pub enum Earthing {
    #[serde(rename = "TN-S")]
    TnS,
    #[default]
    #[serde(rename = "TN-C-S")]
    TnCS,
    #[serde(rename = "TT")]
    Tt,
}

/// Building category of NIBT 4.4.3.4 (surge protection at the origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum BuildingCategory {
    #[default]
    Villa,
    /// Multi-family housing.
    Multi,
    /// Public or cultural building.
    Public,
    /// Safety installations (> 300 people, emergency lighting, fire detection).
    Safety,
    Medical,
    /// Commercial / industrial with increased risk (≥ 20 people housed, fire or explosion
    /// risk, farm at risk).
    Risk,
    Commercial,
}

impl BuildingCategory {
    /// Surge protection at the origin required by NIBT 4.4.3.4.
    #[must_use]
    pub fn requires_origin_spd(self) -> bool {
        matches!(
            self,
            Self::Public | Self::Safety | Self::Medical | Self::Risk
        )
    }
}

/// Side of the Alps (critical DC length, NIBT 7.12.4.4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AlpsSide {
    #[default]
    North,
    South,
}

/// External lightning protection system (SPF / LPS) of the building.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LightningProtection {
    #[default]
    None,
    /// Present, separation distance `s` kept between it and the PV.
    SeparationKept,
    /// Present, separation distance not kept: the PV is bonded to it.
    SeparationNotKept,
}

/// Surge protection type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
pub enum SpdType {
    #[serde(rename = "1")]
    T1,
    #[default]
    #[serde(rename = "2")]
    T2,
    #[serde(rename = "1+2")]
    T12,
}

/// Residual current device type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum RcdType {
    A,
    F,
    B,
}

/// Reference installation method of the AC cables (IEC 60364-5-52 / NIBT 5.2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
pub enum InstallMethod {
    A1,
    A2,
    B1,
    B2,
    #[default]
    C,
    E,
    /// Single-core cables in ducts in the ground (trench).
    D1,
}

/// An EV charger fed from the board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct EvCharger {
    pub model: String,
    pub power_kw: f64,
    /// 1 or 3.
    pub phases: u8,
    /// Built-in 6 mA DC fault detection (RDC-DD); `None`: not confirmed.
    #[specta(optional)]
    pub rdc_dd: Option<bool>,
    #[specta(optional)]
    pub cable_m: Option<f64>,
    /// RCD type chosen; `None`: the recommended one.
    #[specta(optional)]
    pub rcd_type: Option<RcdType>,
}

impl Default for EvCharger {
    fn default() -> Self {
        Self {
            model: String::new(),
            power_kw: 11.0,
            phases: 3,
            rdc_dd: None,
            cable_m: None,
            rcd_type: None,
        }
    }
}

/// Site facts for the protections and the single-line diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct NibtSettings {
    pub earthing: Earthing,
    pub building: BuildingCategory,
    /// The installation is worth more than 50 × the surge protection (4.4.3.4).
    pub value_above_50x_spd: bool,
    pub alps: AlpsSide,
    pub lightning: LightningProtection,
    /// Service fuse (coupe-surintensité d'introduction) [A].
    pub service_fuse_a: u32,
    /// Subscriber breaker [A].
    pub subscriber_breaker_a: u32,
    /// Supply cable section [mm²] and identical cables in parallel.
    pub main_cable_mm2: f64,
    pub main_cable_parallel: u32,
    #[specta(optional)]
    pub main_cable_length_m: Option<f64>,
    /// Foundation earth conductor to the main earthing bar [mm²].
    pub foundation_earth_mm2: f64,
    /// Unshielded DC run inside the building, from the DC entry to the inverters [m].
    pub dc_inside_m: f64,
    /// Distance from the inverters to the surge protection at the origin [m].
    pub inverter_to_origin_m: f64,
    pub install_method: InstallMethod,
    pub ambient_c: f64,
    /// Circuits grouped with the inverter line.
    pub grouped_circuits: u32,
    /// Surge protection already at the origin, if any.
    #[specta(optional)]
    pub existing_origin_spd: Option<SpdType>,
    /// The grid operator asks for an AC surge protection at the origin, of this type.
    #[specta(optional)]
    pub grid_operator_spd: Option<SpdType>,
    /// An RCD upstream of the surge protection (3+1 connection).
    pub rcd_upstream_of_spd: bool,
    /// Largest upstream protection the surge protection allows [A].
    pub spd_max_backup_a: u32,
    /// RCD of the inverter circuits chosen by hand (type and sensitivity), else the
    /// datasheet's.
    #[specta(optional)]
    pub inverter_rcd: Option<(RcdType, u32)>,
    /// DC surge protection type I+II in a combiner box (Younergy standard).
    pub combiner_box: bool,
    pub battery_coupling: BatteryCoupling,
    /// AC power of an AC-coupled battery inverter [kW].
    pub battery_ac_kw: f64,
    #[specta(optional)]
    pub battery_rcd: Option<(RcdType, u32)>,
    #[specta(optional)]
    pub ev: Option<EvCharger>,
    pub meter_number: String,
}

impl Default for NibtSettings {
    fn default() -> Self {
        Self {
            earthing: Earthing::default(),
            building: BuildingCategory::default(),
            value_above_50x_spd: false,
            alps: AlpsSide::default(),
            lightning: LightningProtection::default(),
            service_fuse_a: 63,
            subscriber_breaker_a: 50,
            main_cable_mm2: 16.0,
            main_cable_parallel: 1,
            main_cable_length_m: None,
            foundation_earth_mm2: 10.0,
            dc_inside_m: 5.0,
            inverter_to_origin_m: 5.0,
            install_method: InstallMethod::default(),
            ambient_c: 30.0,
            grouped_circuits: 1,
            existing_origin_spd: None,
            grid_operator_spd: None,
            rcd_upstream_of_spd: false,
            spd_max_backup_a: 125,
            inverter_rcd: None,
            combiner_box: true,
            battery_coupling: BatteryCoupling::default(),
            battery_ac_kw: 0.0,
            battery_rcd: None,
            ev: None,
            meter_number: String::new(),
        }
    }
}

impl NibtSettings {
    /// First invalid field, if any.
    #[must_use]
    pub fn invalid_field(&self) -> Option<&'static str> {
        let fin = |x: f64| x.is_finite() && x >= 0.0;
        if self.service_fuse_a == 0 || self.service_fuse_a > 5000 {
            return Some("nibt.serviceFuseA");
        }
        if self.subscriber_breaker_a == 0 || self.subscriber_breaker_a > 5000 {
            return Some("nibt.subscriberBreakerA");
        }
        if !(fin(self.main_cable_mm2) && self.main_cable_mm2 > 0.0) {
            return Some("nibt.mainCableMm2");
        }
        if self.main_cable_parallel == 0 || self.main_cable_parallel > 10 {
            return Some("nibt.mainCableParallel");
        }
        if self.main_cable_length_m.is_some_and(|l| !fin(l)) {
            return Some("nibt.mainCableLengthM");
        }
        if !fin(self.foundation_earth_mm2) {
            return Some("nibt.foundationEarthMm2");
        }
        if !fin(self.dc_inside_m) || !fin(self.inverter_to_origin_m) {
            return Some("nibt.lengths");
        }
        if !(self.ambient_c.is_finite() && (-40.0..=70.0).contains(&self.ambient_c)) {
            return Some("nibt.ambientC");
        }
        if self.grouped_circuits == 0 || self.grouped_circuits > 50 {
            return Some("nibt.groupedCircuits");
        }
        if self.spd_max_backup_a == 0 {
            return Some("nibt.spdMaxBackupA");
        }
        if !fin(self.battery_ac_kw) {
            return Some("nibt.batteryAcKw");
        }
        if let Some(ev) = &self.ev {
            if !(ev.power_kw.is_finite() && ev.power_kw > 0.0 && ev.power_kw <= 400.0)
                || !matches!(ev.phases, 1 | 3)
                || ev.cable_m.is_some_and(|l| !fin(l))
            {
                return Some("nibt.ev");
            }
        }
        None
    }
}
