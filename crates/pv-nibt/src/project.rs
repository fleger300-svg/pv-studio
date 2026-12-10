//! The engine's inputs read from a project: one PV generator per inverter (module data,
//! strings, string and AC cable lengths from the cabling), the site facts of the wiring, the
//! battery of the consumption study.

use pv_model::{ComponentSpec, InverterId, Project};

use crate::engine::{BatteryInputs, Inputs, InverterInputs, ModuleData};
use crate::facts;

/// Module data of `id`'s datasheet.
fn module_data(project: &Project, s: &pv_model::PvString) -> Option<ModuleData> {
    let m = s.modules.first()?;
    let arr = project.arrays.iter().find(|a| a.id == m.array)?;
    let c = project.component(arr.module?)?;
    let ComponentSpec::Module(spec) = &c.component.spec else {
        return None;
    };
    let e = spec.electrical?;
    Some(ModuleData {
        pmax_w: e.pmax_w,
        voc_v: e.voc_v,
        isc_a: e.isc_a,
        vmpp_v: e.vmpp_v,
        impp_a: e.impp_a,
        beta_voc_pct_per_k: Some(e.temp_coeff_voc_pct_per_k),
        max_series_fuse_a: spec.details.max_series_fuse_a,
    })
}

/// Inputs of the evaluation of `project`. `battery_model`: the model of the battery of the
/// consumption study, when there is one (it may come from the library).
#[must_use]
pub fn inputs(project: &Project, battery_model: Option<String>) -> Inputs {
    let w = &project.wiring;
    let cabling = pv_electrical::cabling::cabling(project);
    // The cabling's loss limits, as STC limits.
    let limits = &w.cabling;
    let k = match limits.loss_basis {
        pv_model::LossBasis::Stc => 1.0,
        pv_model::LossBasis::Annual => limits.annual_loss_factor,
    };
    let mut inverters = Vec::new();
    for unit in &w.inverters {
        let Some(c) = project.component(unit.component) else {
            continue;
        };
        let Some(f) = facts::of_component(&c.component) else {
            continue;
        };
        let strings: Vec<&pv_model::PvString> = w
            .strings
            .iter()
            .filter(|s| s.inverter == unit.id && !s.modules.is_empty())
            .collect();
        let Some(module) = strings.iter().find_map(|s| module_data(project, s)) else {
            continue;
        };
        let per_tracker = |t: u32| strings.iter().filter(|s| s.tracker == t).count();
        let strings_per_mppt = strings
            .iter()
            .map(|s| per_tracker(s.tracker))
            .max()
            .unwrap_or(1);
        let longest = |id: InverterId| {
            cabling
                .strings
                .iter()
                .filter(|c| c.inverter == id)
                .map(|c| c.plus_m.max(c.minus_m))
                .reduce(f64::max)
        };
        inverters.push(InverterInputs {
            name: unit.name.clone(),
            facts: f,
            module,
            n_modules: u32::try_from(strings.iter().map(|s| s.modules.len()).sum::<usize>())
                .unwrap_or(u32::MAX),
            n_strings: u32::try_from(strings.len()).unwrap_or(u32::MAX),
            modules_per_string: u32::try_from(
                strings.iter().map(|s| s.modules.len()).max().unwrap_or(0),
            )
            .unwrap_or(u32::MAX),
            strings_per_mppt: u32::try_from(strings_per_mppt).unwrap_or(1),
            string_cable_m: longest(unit.id),
            ac_cable_m: cabling
                .ac
                .iter()
                .find(|l| l.inverter == unit.id)
                .map(|l| l.length_m),
            string_section_mm2: cabling
                .strings
                .iter()
                .filter(|c| c.inverter == unit.id)
                .map(|c| c.section_mm2)
                .reduce(f64::max),
            ac_section_mm2: cabling
                .ac
                .iter()
                .find(|l| l.inverter == unit.id)
                .map(|l| l.section_mm2),
            max_dc_vd_pct: Some(limits.max_dc_drop_pct / k),
            max_ac_vd_pct: Some(limits.max_ac_drop_pct / k),
        });
    }
    let battery = project.consumption.battery.as_ref().map(|b| BatteryInputs {
        model: battery_model.unwrap_or_default(),
        kwh: b.capacity_kwh,
    });
    Inputs {
        settings: w.nibt.clone(),
        t_min_c: w.settings.min_cell_temp_c,
        inverters,
        battery,
    }
}
