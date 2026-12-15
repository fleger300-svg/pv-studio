//! Quick offer: the quote of a project designed without 3-D (PV fields typed in by hand, see
//! [`pv_model::QuickDesign`]). Modules are counted from the peak power typed in, inverters are
//! the cheapest set around a target DC/AC ratio, as energyswitCH sizes a fast quote
//! (`younergy-suite/core/quote.py`, `suggest` / `fast_fill`). A battery asked for (kWh) is
//! priced with its BMS and recycling fee, coupled on the AC side or on the port of hybrid
//! inverters able to carry its power (DC).

use pv_model::{BatteryCoupling, ModuleState, Project};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::catalog::{bms_for, bms_units, inobat_fee, module_range, runs_battery};
use crate::catalog::{Catalog, Category, Product};

/// Each extra inverter also costs AC cable, breaker, mounting and commissioning, CHF
/// (energyswitCH `INV_UNIT_CHF`).
pub const INV_UNIT_CHF: f64 = 1500.0;
/// Small cost per kW away from the target AC power: ties go to the closest, CHF/kW
/// (energyswitCH `DEV_CHF_KW`).
pub const DEV_CHF_KW: f64 = 20.0;
/// Most units of one model in a set.
const MAX_UNITS: u32 = 24;
/// Sets shown to choose from.
const SHOWN: usize = 8;

/// Pick ids of the quick offer in [`pv_model::QuoteSettings::picks`].
pub const MODULE_PICK: &str = "module:quick";
pub const STRUCTURE_PICK: &str = "structure:quick";
pub const BATTERY_PICK: &str = "battery:quick";
/// Most battery modules of one offer (energyswitCH: 60).
const MAX_PACKS: u32 = 60;

/// The battery of a quick offer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuickBattery {
    /// Catalog key of the battery module.
    pub key: String,
    /// Modules: enough for the kWh asked, at least the fewest of its stack.
    pub packs: u32,
    /// Capacity of the modules, kWh.
    pub kwh: f64,
    pub coupling: BatteryCoupling,
    /// Charge / discharge power, kW (the catalog's, else 0.5 C).
    pub power_kw: f64,
    /// Purchase cost: modules, BMS and recycling fee, CHF excl. VAT (catalog prices).
    pub cost: f64,
}

/// A set of inverters: one model × k, or two models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InverterSet {
    /// Brand, lower case.
    pub brand: String,
    /// (catalog key, count).
    pub inverters: Vec<(String, u32)>,
    /// Total AC power, kW.
    pub ac_kw: f64,
    /// Purchase cost of the inverters (and battery), CHF excl. VAT (catalog prices, before
    /// overhead and margin).
    pub cost: f64,
    /// Battery of the set, when one is asked for.
    #[specta(optional)]
    pub battery: Option<QuickBattery>,
}

/// What the quick offer chose from the fields typed in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuickSizing {
    /// Catalog key of the module: the user's pick, else the cheapest per Wp.
    #[specta(optional)]
    pub module: Option<String>,
    pub module_wp: f64,
    /// Modules of each field, in the order typed in.
    pub per_field: Vec<u32>,
    pub modules: u32,
    /// Peak power of the modules counted, kWp (the typed power rounded to whole modules).
    pub kwp: f64,
    pub ratio: f64,
    /// Cheapest set of each brand, cheapest first.
    pub options: Vec<InverterSet>,
    /// Brands with an inverter in the catalog.
    pub brands: Vec<String>,
    /// Inverters of the quote: (catalog key, count).
    pub chosen: Vec<(String, u32)>,
    /// AC power of the chosen inverters, kW.
    pub ac_kw: f64,
    /// The chosen inverters are the user's.
    pub picked: bool,
    /// Battery of the quote (when one is asked for and one fits).
    #[specta(optional)]
    pub battery: Option<QuickBattery>,
    /// The battery chosen is the user's.
    pub battery_picked: bool,
    /// Battery products of the catalog (key), for the user to pick from.
    pub batteries: Vec<String>,
}

/// Whether `project` is priced as a quick offer: fields typed in, no module laid out.
#[must_use]
pub fn is_quick(project: &Project) -> bool {
    !project.quick.arrays.is_empty()
        && !project
            .modules
            .iter()
            .any(|m| m.state == ModuleState::Active)
}

/// Cheapest set (one model × k, or with up to three of a second, not larger, model) whose AC
/// total lies in `[lo, hi]` and whose hybrid inverters give at least `need_h` kW: (score,
/// cost, set, total AC kW).
#[allow(clippy::type_complexity)]
fn cheapest_set<'a>(
    invs: &[&'a Product],
    lo: f64,
    hi: f64,
    target: f64,
    need_h: f64,
) -> Option<(f64, f64, Vec<(&'a Product, u32)>, f64)> {
    let mut best: Option<(f64, f64, Vec<(&'a Product, u32)>, f64)> = None;
    for &a in invs {
        let a_kw = a.kw.unwrap_or(0.0);
        for ka in 1..=MAX_UNITS {
            let pa = f64::from(ka) * a_kw;
            if pa > hi + 1e-6 {
                break;
            }
            let seconds = std::iter::once(None).chain(
                invs.iter()
                    .filter(|b| !std::ptr::eq(**b, a) && b.kw.unwrap_or(0.0) < a_kw + 1e-6)
                    .map(|b| Some(*b)),
            );
            for b in seconds {
                let counts: &[u32] = if b.is_none() { &[0] } else { &[1, 2, 3] };
                for &kb in counts {
                    let b_kw = b.map_or(0.0, |b| b.kw.unwrap_or(0.0));
                    let tot = pa + f64::from(kb) * b_kw;
                    let hybrid = if a.is_hybrid() { pa } else { 0.0 }
                        + b.filter(|b| b.is_hybrid())
                            .map_or(0.0, |_| f64::from(kb) * b_kw);
                    if tot < lo - 1e-6 || tot > hi + 1e-6 || hybrid < need_h - 1e-6 {
                        continue;
                    }
                    let cost = f64::from(ka) * (a.price + INV_UNIT_CHF)
                        + b.map_or(0.0, |b| f64::from(kb) * (b.price + INV_UNIT_CHF));
                    let score = cost + DEV_CHF_KW * (tot - target).abs();
                    if best.as_ref().is_none_or(|x| score < x.0) {
                        let mut set = vec![(a, ka)];
                        if let Some(b) = b {
                            set.push((b, kb));
                        }
                        best = Some((score, cost, set, tot));
                    }
                }
            }
        }
    }
    best
}

/// What battery a quick offer asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatteryWish<'a> {
    pub kwh: f64,
    /// `None`: AC or DC, the cheaper.
    pub coupling: Option<BatteryCoupling>,
    /// That battery product only.
    pub key: Option<&'a str>,
}

/// A battery able to give the kWh asked, with the couplings it allows.
struct BatteryOption<'a> {
    product: &'a Product,
    packs: u32,
    cost: f64,
    power_kw: f64,
    modes: Vec<BatteryCoupling>,
}

impl BatteryOption<'_> {
    fn quick(&self, coupling: BatteryCoupling) -> QuickBattery {
        QuickBattery {
            key: self.product.key.clone(),
            packs: self.packs,
            kwh: f64::from(self.packs) * self.product.kwh.unwrap_or(0.0),
            coupling,
            power_kw: self.power_kw,
            cost: self.cost,
        }
    }
}

/// Every battery of the catalog able to give `wish.kwh` (energyswitCH `_bess_options`):
/// modules = kWh asked ÷ module kWh rounded up, at least the fewest of its stack, at most 60.
fn battery_options<'a>(catalog: &'a Catalog, wish: &BatteryWish<'_>) -> Vec<BatteryOption<'a>> {
    if wish.kwh <= 0.0 {
        return Vec::new();
    }
    catalog
        .products(Category::Bess)
        .iter()
        .filter(|p| p.kwh.is_some_and(|k| k > 0.0) && p.price > 0.0)
        .filter(|p| wish.key.is_none_or(|k| k == p.key))
        .filter_map(|p| {
            let module_kwh = p.kwh.unwrap_or(1.0);
            let mut packs = (wish.kwh / module_kwh - 1e-9).ceil().max(1.0) as u32;
            if let Some((lo, _)) = module_range(p) {
                packs = packs.max(lo);
            }
            if packs > MAX_PACKS {
                return None;
            }
            let n = f64::from(packs);
            let bms = bms_for(catalog, p).map_or(0.0, |b| bms_units(p, n) * b.price);
            let cost = n * p.price + bms + n * inobat_fee(&catalog.params, p);
            let c = p.coupling.to_uppercase();
            // DC first: on a tie the hybrid inverter's port wins (no second inverter).
            let mut modes: Vec<BatteryCoupling> = [BatteryCoupling::Dc, BatteryCoupling::Ac]
                .into_iter()
                .filter(|m| match m {
                    BatteryCoupling::Ac => c.contains("AC"),
                    BatteryCoupling::Dc => c.contains("DC") || c.trim().is_empty(),
                })
                .collect();
            if let Some(w) = wish.coupling {
                modes.retain(|m| *m == w);
            }
            let power_kw = p.kw.map_or(0.5 * n * module_kwh, |k| n * k);
            (!modes.is_empty()).then_some(BatteryOption {
                product: p,
                packs,
                cost,
                power_kw,
                modes,
            })
        })
        .collect()
}

/// Kilowatts of hybrid inverters in a set [(key, count)].
fn hybrid_kw(catalog: &Catalog, set: &[(String, u32)]) -> f64 {
    set.iter()
        .filter_map(|(k, n)| {
            catalog
                .get(Category::Inverters, k)
                .filter(|p| p.is_hybrid())
                .map(|p| p.kw.unwrap_or(0.0) * f64::from(*n))
        })
        .sum()
}

/// The cheapest battery that fits a set of inverters of `brand` (DC: a battery brand it runs,
/// hybrid power at least the battery's).
fn battery_for_set(
    catalog: &Catalog,
    set: &[(String, u32)],
    brand: &str,
    wish: &BatteryWish<'_>,
) -> Option<QuickBattery> {
    let hybrid = hybrid_kw(catalog, set);
    battery_options(catalog, wish)
        .iter()
        .filter_map(|o| {
            o.modes
                .iter()
                .find(|m| match m {
                    BatteryCoupling::Ac => true,
                    BatteryCoupling::Dc => {
                        runs_battery(brand, &o.product.brand()) && hybrid >= o.power_kw - 0.05
                    }
                })
                .map(|m| o.quick(*m))
        })
        .min_by(|a, b| a.cost.total_cmp(&b.cost))
}

/// The cheapest inverter set of each brand for `kwp` at a DC/AC `ratio`, cheapest first
/// (`brand`: that brand only). The AC total stays within `kwp / (ratio + 0.15)` and
/// `kwp / max(ratio − 0.25, 0.9)`.
#[must_use]
pub fn suggest(catalog: &Catalog, kwp: f64, ratio: f64, brand: Option<&str>) -> Vec<InverterSet> {
    suggest_with_battery(catalog, kwp, ratio, brand, None)
}

/// As [`suggest`], with the battery asked for (energyswitCH `suggest`): every battery that can
/// give the kWh, AC-coupled on any set or DC-coupled on hybrid inverters of a brand that runs
/// it with enough hybrid power; the cheapest sets (inverters + battery) first.
#[must_use]
pub fn suggest_with_battery(
    catalog: &Catalog,
    kwp: f64,
    ratio: f64,
    brand: Option<&str>,
    battery: Option<&BatteryWish<'_>>,
) -> Vec<InverterSet> {
    let all: Vec<&Product> = catalog
        .products(Category::Inverters)
        .iter()
        .filter(|p| p.kw.is_some_and(|k| k > 0.0) && p.price > 0.0)
        .collect();
    let mut brands: Vec<String> = all.iter().map(|p| p.brand()).collect();
    brands.sort();
    brands.dedup();
    if let Some(b) = brand {
        brands.retain(|x| x == b);
    }
    let target = kwp / ratio;
    let lo = kwp / (ratio + 0.15);
    let hi = kwp / (ratio - 0.25).max(0.9);
    let options = battery
        .map(|w| battery_options(catalog, w))
        .unwrap_or_default();
    let wants_battery = battery.is_some_and(|w| w.kwh > 0.0);
    let mut out: Vec<InverterSet> = Vec::new();
    for b in brands {
        let invs: Vec<&Product> = all.iter().copied().filter(|p| p.brand() == b).collect();
        let set_of = |need: f64| {
            cheapest_set(&invs, lo, hi, target, need).map(|(_, cost, set, ac)| InverterSet {
                brand: b.clone(),
                inverters: set.iter().map(|(p, k)| (p.key.clone(), *k)).collect(),
                ac_kw: ac,
                cost,
                battery: None,
            })
        };
        if !wants_battery {
            out.extend(set_of(0.0));
            continue;
        }
        let mut cache: Vec<(f64, Option<InverterSet>)> = Vec::new();
        for o in &options {
            for &mode in &o.modes {
                if mode == BatteryCoupling::Dc && !runs_battery(&b, &o.product.brand()) {
                    continue;
                }
                let need = if mode == BatteryCoupling::Dc {
                    (o.power_kw * 10.0).round() / 10.0
                } else {
                    0.0
                };
                let set = match cache.iter().find(|(n, _)| (*n - need).abs() < 1e-9) {
                    Some((_, s)) => s.clone(),
                    None => {
                        let s = set_of(need);
                        cache.push((need, s.clone()));
                        s
                    }
                };
                if let Some(mut s) = set {
                    s.cost += o.cost;
                    s.battery = Some(o.quick(mode));
                    out.push(s);
                }
            }
        }
    }
    out.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    // One entry per inverters + battery product: the cheapest coupling (DC on a tie).
    let mut seen: Vec<String> = Vec::new();
    out.retain(|s| {
        let id = format!("{:?} {:?}", s.inverters, s.battery.as_ref().map(|b| &b.key));
        if seen.contains(&id) {
            false
        } else {
            seen.push(id);
            true
        }
    });
    out
}

/// The quick offer of `project`; `None` when it is not one ([`is_quick`]).
#[must_use]
pub fn quick_sizing(project: &Project, catalog: &Catalog) -> Option<QuickSizing> {
    if !is_quick(project) {
        return None;
    }
    let q = &project.quote;
    let modules = catalog.products(Category::Modules);
    let module = q
        .picks
        .get(MODULE_PICK)
        .and_then(|k| catalog.get(Category::Modules, k))
        .or_else(|| {
            modules
                .iter()
                .filter(|p| p.wp.is_some_and(|w| w > 0.0) && p.price > 0.0)
                .min_by(|a, b| {
                    (a.price / a.wp.unwrap_or(1.0)).total_cmp(&(b.price / b.wp.unwrap_or(1.0)))
                })
        });
    // As energyswitCH: 450 Wp when the module gives no power.
    let wp = module.and_then(|m| m.wp).unwrap_or(450.0);
    let per_field: Vec<u32> = project
        .quick
        .arrays
        .iter()
        .map(|a| ((a.peak_kw * 1000.0 / wp).round() as u32).max(1))
        .collect();
    let n: u32 = per_field.iter().sum();
    let kwp = f64::from(n) * wp / 1000.0;
    let ratio = q.quick_ratio;
    let battery_key = q
        .quick_battery
        .as_deref()
        .or_else(|| q.picks.get(BATTERY_PICK).map(String::as_str))
        .filter(|k| catalog.get(Category::Bess, k).is_some());
    let wish = BatteryWish {
        kwh: q.quick_battery_kwh,
        coupling: q.quick_coupling,
        key: battery_key,
    };
    let options = suggest_with_battery(catalog, kwp, ratio, q.quick_brand.as_deref(), Some(&wish));
    let mut brands: Vec<String> = catalog
        .products(Category::Inverters)
        .iter()
        .filter(|p| p.kw.is_some())
        .map(Product::brand)
        .collect();
    brands.sort();
    brands.dedup();
    let own = !q.quick_inverters.is_empty()
        && q.quick_inverters
            .iter()
            .all(|(k, _)| catalog.get(Category::Inverters, k).is_some());
    let (chosen, battery) = if own {
        let brand = q
            .quick_inverters
            .first()
            .and_then(|(k, _)| catalog.get(Category::Inverters, k))
            .map(Product::brand)
            .unwrap_or_default();
        let battery = battery_for_set(catalog, &q.quick_inverters, &brand, &wish);
        (q.quick_inverters.clone(), battery)
    } else {
        options
            .first()
            .map(|o| (o.inverters.clone(), o.battery.clone()))
            .unwrap_or_default()
    };
    let mut batteries: Vec<String> = catalog
        .products(Category::Bess)
        .iter()
        .filter(|p| p.kwh.is_some_and(|k| k > 0.0))
        .map(|p| p.key.clone())
        .collect();
    batteries.sort();
    let ac_kw = chosen
        .iter()
        .map(|(k, c)| {
            catalog
                .get(Category::Inverters, k)
                .and_then(|p| p.kw)
                .unwrap_or(0.0)
                * f64::from(*c)
        })
        .sum();
    Some(QuickSizing {
        module: module.map(|m| m.key.clone()),
        module_wp: wp,
        per_field,
        modules: n,
        kwp,
        ratio,
        options: options.into_iter().take(SHOWN).collect(),
        brands,
        chosen,
        ac_kw,
        picked: own,
        battery_picked: battery.is_some() && battery_key.is_some(),
        battery,
        batteries,
    })
}
