//! Battery sizes a library battery can be built in, and their usable capacity and power.

use pv_model::component::electrical::{BatteryPowerRule, BatterySpec};
use serde::{Deserialize, Serialize};
use specta::Type;

/// One buildable size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BatterySize {
    pub modules: u32,
    pub capacity_kwh: f64,
    pub power_kw: f64,
    /// Standby consumption of its stacks (cabinets), from the datasheet [kW]; 0: not given.
    #[serde(default)]
    pub standby_kw: f64,
}

/// Every module count from the minimum to the largest system (all stacks), with the usable
/// capacity and the power the datasheet allows. Sizes whose capacity or power the datasheet
/// does not give are skipped.
#[must_use]
pub fn sizes(spec: &BatterySpec) -> Vec<BatterySize> {
    let max = spec.max_modules_per_stack * spec.max_stacks.unwrap_or(1).max(1);
    (spec.min_modules.max(1)..=max)
        .filter_map(|n| {
            let config = spec.configurations.iter().find(|c| c.modules == n);
            let capacity = config
                .and_then(|c| c.usable_kwh.or(c.nominal_kwh))
                .or_else(|| spec.module_usable_kwh.map(|u| u * f64::from(n)))
                .or_else(|| {
                    let dod = spec.depth_of_discharge_pct.unwrap_or(100.0) / 100.0;
                    spec.module_nominal_kwh.map(|u| u * f64::from(n) * dod)
                })?;
            let power_w = match &spec.power {
                BatteryPowerRule::PerModule {
                    charge_w,
                    discharge_w,
                } => Some(charge_w.min(*discharge_w) * f64::from(n)),
                BatteryPowerRule::CurrentLimited { max_current_a } => config
                    .and_then(|c| c.voltage_v)
                    .or(spec.voltage_min_v)
                    .map(|v| v * max_current_a),
                BatteryPowerRule::CRate { max_c } => Some(capacity * 1000.0 * max_c),
                BatteryPowerRule::Fixed {
                    charge_w,
                    discharge_w,
                } => Some(charge_w.min(*discharge_w)),
                BatteryPowerRule::PerConfiguration => config.and_then(|c| c.max_power_w),
                // The inverter limits it: assume half a C, typical of hybrid inverters.
                BatteryPowerRule::InverterLimited => Some(capacity * 500.0),
            }?;
            let stacks = n.div_ceil(spec.max_modules_per_stack.max(1));
            (capacity > 0.0 && power_w > 0.0).then_some(BatterySize {
                modules: n,
                capacity_kwh: capacity,
                power_kw: power_w / 1000.0,
                standby_kw: spec
                    .standby_power_w
                    .map_or(0.0, |w| w * f64::from(stacks) / 1000.0),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standby_counts_every_cabinet() {
        // Huawei LUNA2000-107-1S11: 2 packs per cabinet, 150 W standby per cabinet.
        let mut spec: BatterySpec = serde_json::from_str(
            r#"{"chemistry": "LFP", "coupling": "ac", "moduleNominalKwh": 53.8,
                "minModules": 2, "maxModulesPerStack": 2, "maxStacks": 3,
                "power": {"kind": "fixed", "charge_w": 108000, "discharge_w": 108000},
                "configurations": [], "compatibleInverters": [], "standbyPowerW": 150}"#,
        )
        .expect("spec");
        let s = sizes(&spec);
        let kw = |n: u32| s.iter().find(|x| x.modules == n).map(|x| x.standby_kw);
        assert_eq!(kw(2), Some(0.15));
        assert_eq!(kw(3), Some(0.3), "a second cabinet");
        assert_eq!(kw(6), Some(0.45));
        spec.standby_power_w = None;
        assert!(sizes(&spec).iter().all(|x| x.standby_kw == 0.0));
    }
}
