//! Quick offer: the quote of a project designed without 3-D (PV fields typed in by hand, see
//! [`pv_model::QuickDesign`]). Modules are counted from the peak power typed in, inverters are
//! the cheapest set around a target DC/AC ratio, as energyswitCH sizes a fast quote
//! (`younergy-suite/core/quote.py`, `suggest` / `fast_fill`).

use pv_model::{ModuleState, Project};
use serde::{Deserialize, Serialize};
use specta::Type;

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
    /// Purchase cost of the inverters, CHF excl. VAT (catalog prices, before overhead and
    /// margin).
    pub cost: f64,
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
/// total lies in `[lo, hi]`: (score, cost, set, total AC kW).
#[allow(clippy::type_complexity)]
fn cheapest_set<'a>(
    invs: &[&'a Product],
    lo: f64,
    hi: f64,
    target: f64,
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
                    if tot < lo - 1e-6 || tot > hi + 1e-6 {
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

/// The cheapest inverter set of each brand for `kwp` at a DC/AC `ratio`, cheapest first
/// (`brand`: that brand only). The AC total stays within `kwp / (ratio + 0.15)` and
/// `kwp / max(ratio − 0.25, 0.9)`.
#[must_use]
pub fn suggest(catalog: &Catalog, kwp: f64, ratio: f64, brand: Option<&str>) -> Vec<InverterSet> {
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
    let mut out: Vec<InverterSet> = brands
        .into_iter()
        .filter_map(|b| {
            let invs: Vec<&Product> = all.iter().copied().filter(|p| p.brand() == b).collect();
            cheapest_set(&invs, lo, hi, target).map(|(_, cost, set, ac)| InverterSet {
                brand: b,
                inverters: set.iter().map(|(p, k)| (p.key.clone(), *k)).collect(),
                ac_kw: ac,
                cost,
            })
        })
        .collect();
    out.sort_by(|a, b| a.cost.total_cmp(&b.cost));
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
    let options = suggest(catalog, kwp, ratio, q.quick_brand.as_deref());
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
    let chosen = if own {
        q.quick_inverters.clone()
    } else {
        options
            .first()
            .map(|o| o.inverters.clone())
            .unwrap_or_default()
    };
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
    })
}
