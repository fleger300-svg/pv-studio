//! From the design to the quote's input: what is laid out, wired and cabled, each item tied to
//! a catalog product (the user's pick, else the closest one).

use std::collections::BTreeMap;

use pv_bom::{Bom, CableRun};
use pv_model::{ComponentId, ComponentSpec, ModuleState, Project};

use crate::catalog::{best_match, Catalog, Category};
use crate::engine::{DesignItem, InverterUse, QuoteInput};
use crate::quick::{quick_sizing, BATTERY_PICK, MODULE_PICK, STRUCTURE_PICK};

fn label(project: &Project, id: ComponentId) -> String {
    project.component(id).map_or_else(
        || "?".to_owned(),
        |s| {
            let c = &s.component;
            if c.model.is_empty() {
                c.label.clone()
            } else {
                format!("{} {}", c.manufacturer, c.model)
            }
        },
    )
}

/// The catalog key of a design item: the user's pick when still in the catalog, else the best
/// match; `(key, picked)`.
fn resolve(
    catalog: &Catalog,
    picks: &BTreeMap<String, String>,
    cat: Category,
    pick: &str,
    name: &str,
    kw: Option<f64>,
) -> (Option<String>, bool) {
    if let Some(k) = picks.get(pick).filter(|k| catalog.get(cat, k).is_some()) {
        return (Some(k.clone()), true);
    }
    (
        best_match(catalog.products(cat), name, kw).map(|p| p.key.clone()),
        false,
    )
}

/// Module key by power when the model is not in the catalog: the same Wp within 10 W.
fn module_by_power(catalog: &Catalog, wp: f64) -> Option<String> {
    catalog
        .products(Category::Modules)
        .iter()
        .filter(|p| p.wp.is_some_and(|w| (w - wp).abs() <= 10.0))
        .min_by(|a, b| {
            (a.wp.unwrap_or(0.0) - wp)
                .abs()
                .total_cmp(&(b.wp.unwrap_or(0.0) - wp).abs())
        })
        .map(|p| p.key.clone())
}

fn spd_type1(text: Option<&str>) -> bool {
    let t = text.unwrap_or("").to_uppercase().replace(' ', "");
    ["I+II", "I/II", "T1+T2", "T1/T2", "TYPE1+2", "TYPE1/2"]
        .iter()
        .any(|p| t.contains(p))
}

/// The quote's input of a project.
///
/// `cables`: the cable to order (from the cabling); `bom`: the project's bill of materials
/// (its Total prices the structure when every article has a price).
#[must_use]
pub fn input_from_project(
    project: &Project,
    catalog: &Catalog,
    cables: &[CableRun],
    bom: Option<&Bom>,
) -> QuoteInput {
    input_with_names(project, catalog, cables, bom, &|_| None)
}

/// As [`input_from_project`]; `library_name` names the library components the project has
/// not frozen (the battery of the consumption study is chosen from the library without being
/// copied into the project).
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn input_with_names(
    project: &Project,
    catalog: &Catalog,
    cables: &[CableRun],
    bom: Option<&Bom>,
    library_name: &dyn Fn(ComponentId) -> Option<String>,
) -> QuoteInput {
    let label = |project: &Project, id: ComponentId| -> String {
        let l = label(project, id);
        if l == "?" {
            library_name(id).unwrap_or(l)
        } else {
            l
        }
    };
    let picks = &project.quote.picks;
    let mut input = QuoteInput::default();

    // Modules and structures: active modules per array's components.
    let mut modules: BTreeMap<ComponentId, f64> = BTreeMap::new();
    let mut systems: BTreeMap<ComponentId, f64> = BTreeMap::new();
    let mut module_order: Vec<ComponentId> = Vec::new();
    let mut system_order: Vec<ComponentId> = Vec::new();
    for a in &project.arrays {
        let n = project
            .modules
            .iter()
            .filter(|m| m.array_id == a.id && m.state == ModuleState::Active)
            .count() as f64;
        if n == 0.0 {
            continue;
        }
        if let Some(m) = a.module {
            if !modules.contains_key(&m) {
                module_order.push(m);
            }
            *modules.entry(m).or_default() += n;
        }
        if let Some(s) = a.mounting {
            if !systems.contains_key(&s) {
                system_order.push(s);
            }
            *systems.entry(s).or_default() += n;
        }
    }
    for id in module_order {
        let name = label(project, id);
        let pick = format!("module:{id}");
        let (mut key, picked) = resolve(catalog, picks, Category::Modules, &pick, &name, None);
        if key.is_none() {
            let wp = project.component(id).and_then(|s| match &s.component.spec {
                ComponentSpec::Module(m) => m.electrical.as_ref().map(|e| e.pmax_w),
                _ => None,
            });
            key = wp.and_then(|w| module_by_power(catalog, w));
        }
        input.modules.push(DesignItem {
            pick,
            label: name,
            quantity: modules[&id],
            key,
            picked,
        });
    }
    for id in system_order {
        let name = label(project, id);
        let pick = format!("structure:{id}");
        let (key, picked) = resolve(catalog, picks, Category::Structures, &pick, &name, None);
        input.structures.push(DesignItem {
            pick,
            label: name,
            quantity: systems[&id],
            key,
            picked,
        });
    }

    // Quick offer (no module laid out): modules from the peak power typed in, the cheapest
    // inverters around the target DC/AC ratio; strings and cables are estimated by the engine.
    if let Some(qs) = quick_sizing(project, catalog) {
        input.modules.push(DesignItem {
            pick: MODULE_PICK.to_owned(),
            label: format!("{:.2} kWp", qs.kwp),
            quantity: f64::from(qs.modules),
            key: qs.module.clone(),
            picked: picks.contains_key(MODULE_PICK),
        });
        let structure_of = |pick: &str| {
            picks
                .get(pick)
                .filter(|k| catalog.get(Category::Structures, k).is_some())
        };
        let common = structure_of(STRUCTURE_PICK);
        if qs.per_field.len() > 1 {
            // One structure per field (a flat roof and a pitched one are not built alike); a
            // field without its own pick takes the common one.
            for (i, (n, field)) in qs.per_field.iter().zip(&project.quick.arrays).enumerate() {
                let pick = format!("{STRUCTURE_PICK}:{i}");
                let own = structure_of(&pick);
                let name = if field.name.trim().is_empty() {
                    format!("#{}", i + 1)
                } else {
                    field.name.trim().to_owned()
                };
                input.structures.push(DesignItem {
                    label: name,
                    quantity: f64::from(*n),
                    key: own.or(common).cloned(),
                    picked: own.is_some() || common.is_some(),
                    pick,
                });
            }
        } else {
            input.structures.push(DesignItem {
                pick: STRUCTURE_PICK.to_owned(),
                label: format!("{} × {:.0} Wp", qs.modules, qs.module_wp),
                quantity: f64::from(qs.modules),
                key: common.cloned(),
                picked: common.is_some(),
            });
        }
        for (i, (key, n)) in qs.chosen.iter().enumerate() {
            input.inverters.push(DesignItem {
                pick: format!("inverter:quick:{i}"),
                label: key.split(" | ").next().unwrap_or(key).to_owned(),
                quantity: f64::from(*n),
                key: Some(key.clone()),
                picked: qs.picked,
            });
        }
        if let Some(b) = &qs.battery {
            input.batteries.push(DesignItem {
                pick: BATTERY_PICK.to_owned(),
                label: b.key.split(" | ").next().unwrap_or(&b.key).to_owned(),
                quantity: f64::from(b.packs),
                key: Some(b.key.clone()),
                picked: qs.battery_picked,
            });
        }
    }
    let quick_battery = input.batteries.iter().any(|b| b.pick == BATTERY_PICK);

    // Inverters, per model, and each unit's strings and trackers.
    let w = &project.wiring;
    let mut inv_count: BTreeMap<ComponentId, f64> = BTreeMap::new();
    let mut inv_order: Vec<ComponentId> = Vec::new();
    for inv in &w.inverters {
        if !inv_count.contains_key(&inv.component) {
            inv_order.push(inv.component);
        }
        *inv_count.entry(inv.component).or_default() += 1.0;
    }
    let spec_of = |id: ComponentId| {
        project.component(id).and_then(|s| match &s.component.spec {
            ComponentSpec::Inverter(i) => Some(i.as_ref()),
            _ => None,
        })
    };
    for id in inv_order {
        let name = label(project, id);
        let pick = format!("inverter:{id}");
        let kw = spec_of(id).map(|s| s.ac.nominal_power_w / 1000.0);
        let (key, picked) = resolve(catalog, picks, Category::Inverters, &pick, &name, kw);
        input.inverters.push(DesignItem {
            pick,
            label: name,
            quantity: inv_count[&id],
            key,
            picked,
        });
    }
    for inv in &w.inverters {
        let strings: Vec<_> = w.strings.iter().filter(|s| s.inverter == inv.id).collect();
        let mut per_tracker: BTreeMap<u32, u32> = BTreeMap::new();
        for s in &strings {
            *per_tracker.entry(s.tracker).or_default() += 1;
        }
        let spec = spec_of(inv.component);
        let key_spd = input
            .inverters
            .iter()
            .find(|i| i.pick == format!("inverter:{}", inv.component))
            .and_then(|i| i.key.as_deref())
            .is_some_and(|k| spd_type1(Some(k)));
        input.inverter_units.push(InverterUse {
            pick: format!("inverter:{}", inv.component),
            name: if inv.name.is_empty() {
                label(project, inv.component)
            } else {
                inv.name.clone()
            },
            kw: spec.map_or(0.0, |s| s.ac.nominal_power_w / 1000.0),
            strings: u32::try_from(strings.len()).unwrap_or(u32::MAX),
            trackers_used: u32::try_from(per_tracker.len()).unwrap_or(u32::MAX),
            max_strings_per_tracker: per_tracker.values().copied().max().unwrap_or(0),
            spd_type1: spd_type1(spec.and_then(|s| s.spd_dc.as_deref())) || key_spd,
        });
    }
    input.strings = u32::try_from(w.strings.len()).unwrap_or(u32::MAX);

    // Optimizers: one per optimised module (or per pair, as the optimizer says).
    let mut opt: BTreeMap<ComponentId, f64> = BTreeMap::new();
    for s in &w.strings {
        if let Some(o) = s.optimizer {
            let per = project
                .component(o)
                .and_then(|c| match &c.component.spec {
                    ComponentSpec::Optimizer(x) => x.modules_per_optimizer,
                    _ => None,
                })
                .unwrap_or(1)
                .max(1);
            *opt.entry(o).or_default() += (s.optimized.len() as f64 / f64::from(per)).ceil();
        }
    }
    for (id, n) in opt {
        let name = label(project, id);
        let pick = format!("optimizer:{id}");
        let (key, picked) = resolve(catalog, picks, Category::Optimizers, &pick, &name, None);
        input.optimizers.push(DesignItem {
            pick,
            label: name,
            quantity: n,
            key,
            picked,
        });
    }

    // Battery of the consumption study (unless the quick offer sized one).
    if let Some(b) = project
        .consumption
        .battery
        .as_ref()
        .filter(|_| !quick_battery)
    {
        let (name, pick) = match b.component {
            Some(id) => (label(project, id), format!("battery:{id}")),
            None => (
                format!("Battery {:.1} kWh", b.capacity_kwh),
                "battery".to_owned(),
            ),
        };
        let (key, picked) = resolve(catalog, picks, Category::Bess, &pick, &name, None);
        input.batteries.push(DesignItem {
            pick,
            label: name,
            quantity: f64::from(b.modules.unwrap_or(1).max(1)),
            key,
            picked,
        });
    }

    // Cables measured on the cabling.
    let mut dc: BTreeMap<u64, (f64, f64)> = BTreeMap::new();
    let mut ac: BTreeMap<(u32, u64), (u32, f64, f64)> = BTreeMap::new();
    for c in cables {
        if c.kind == "dc" {
            let e = dc
                .entry(c.section_mm2.to_bits())
                .or_insert((c.section_mm2, 0.0));
            e.1 += c.length_m * f64::from(c.cores.max(1));
        } else {
            let e = ac.entry((c.cores, c.section_mm2.to_bits())).or_insert((
                c.cores,
                c.section_mm2,
                0.0,
            ));
            e.2 += c.length_m;
        }
    }
    input.dc_cable_m = dc.into_values().collect();
    input.ac_cable_m = ac.into_values().collect();
    if !w.inverters.is_empty() {
        let lengths: Vec<f64> = w.inverters.iter().filter_map(|i| i.ac_length_m).collect();
        input.inverter_to_board_m = Some(if lengths.is_empty() {
            w.cabling.default_ac_length_m
        } else {
            lengths.iter().sum::<f64>() / lengths.len() as f64
        });
        input.pv_to_inverter_m = Some(w.cabling.default_dc_run_m);
    }

    // Structure from the bill of materials (cables excluded: they are priced apart).
    if let Some(bom) = bom {
        let parts = bom.total.lines.iter().filter(|l| {
            l.manufacturer != pv_bom::cables::DC_MANUFACTURER
                && l.manufacturer != pv_bom::cables::AC_MANUFACTURER
        });
        let mut chf = 0.0;
        let mut unpriced = 0u32;
        for l in parts {
            chf += l.price;
            if l.list_price <= 0.0 {
                unpriced += 1;
            }
        }
        if chf > 0.0 || unpriced > 0 {
            input.structure_bom_chf = Some(chf);
            input.structure_bom_unpriced = unpriced;
        }
    }
    input
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surge_protection_type_one_is_recognised() {
        assert!(spd_type1(Some("Type I + II")));
        assert!(spd_type1(Some("Huawei SUN2000-30K-MC0 - SPDI/II | 30kW")));
        assert!(spd_type1(Some("T1+T2")));
        assert!(!spd_type1(Some("Type II")));
        assert!(!spd_type1(None));
    }
}
