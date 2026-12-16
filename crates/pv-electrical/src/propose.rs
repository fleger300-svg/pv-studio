//! Inverter proposals for a laid-out project (M1.3): for each inverter of the library, the
//! number of units whose AC power suits the field's peak power at the target DC/AC ratio;
//! each set is strung automatically and checked like a hand-made design, and only sets
//! whose strings pass (no error, every module strung) are kept. Ranked by price when the
//! pricing workbook knows the model (units plus the cost of each extra inverter, as the
//! quick offer), else by how close the ratio comes to the target; one proposal per brand.

use serde::{Deserialize, Serialize};
use specta::Type;

use pv_model::component::{ComponentSnapshot, InverterKind};
use pv_model::{ComponentId, ComponentSpec, InverterId, InverterUnit, Project};

use crate::{check, module_sites, Severity};

/// Cost of each inverter beyond its price (AC cable, breaker, mounting, commissioning), CHF
/// (as the quick offer, energyswitCH `INV_UNIT_CHF`).
pub const INV_UNIT_CHF: f64 = 1500.0;
/// Most units of one model in a proposal.
const MAX_UNITS: u32 = 12;
/// Most sets strung and checked (each is a full automatic stringing).
const MAX_TRIALS: usize = 80;

/// An inverter the proposals may use, with its price when the pricing workbook has it.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub snapshot: ComponentSnapshot,
    /// CHF excl. VAT, one unit.
    pub price_chf: Option<f64>,
}

/// One proposed set: `count` units of one inverter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InverterProposal {
    pub component: ComponentId,
    pub manufacturer: String,
    pub model: String,
    pub count: u32,
    pub ac_power_w: f64,
    pub dc_ac_ratio: f64,
    /// Strings the automatic stringing makes.
    pub strings: u32,
    /// Warnings left by the checks (no error is ever proposed).
    pub warnings: u32,
    /// Units and their installation, CHF excl. VAT; `None` when the workbook has no price.
    #[specta(optional)]
    pub cost_chf: Option<f64>,
}

/// What the proposals start from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InverterProposals {
    pub dc_power_wp: f64,
    pub target_ratio: f64,
    pub proposals: Vec<InverterProposal>,
    /// Sets strung and checked.
    pub tried: u32,
}

/// Peak power of the project's active modules, W.
#[must_use]
pub fn active_peak_w(project: &Project) -> f64 {
    module_sites(project)
        .values()
        .filter(|s| s.active)
        .filter_map(|s| s.electrical.map(|e| e.pmax_w))
        .sum()
}

/// Up to `n` inverter sets for `project` at the DC/AC `ratio`, best first, one per brand.
/// The AC total stays within `kWp / (ratio + 0.15)` and `kWp / max(ratio − 0.25, 0.9)`.
#[must_use]
pub fn propose(
    project: &Project,
    candidates: &[Candidate],
    ratio: f64,
    n: usize,
) -> InverterProposals {
    let dc = active_peak_w(project);
    let mut out = InverterProposals {
        dc_power_wp: dc,
        target_ratio: ratio,
        proposals: Vec::new(),
        tried: 0,
    };
    if dc <= 0.0 || ratio <= 0.0 {
        return out;
    }
    let lo = dc / (ratio + 0.15);
    let hi = dc / (ratio - 0.25).max(0.9);
    // Every (inverter, units) in range, ranked before any stringing.
    let mut sets: Vec<(f64, &Candidate, u32, f64)> = Vec::new();
    for c in candidates {
        let ComponentSpec::Inverter(spec) = &c.snapshot.component.spec else {
            continue;
        };
        // Micro-inverters are not strung; inverters without trackers cannot be.
        if spec.kind == InverterKind::Micro || spec.dc.trackers.is_empty() {
            continue;
        }
        let ac = spec.ac.nominal_power_w;
        if ac <= 0.0 {
            continue;
        }
        for k in 1..=MAX_UNITS {
            let total = ac * f64::from(k);
            if total > hi {
                break;
            }
            if total < lo {
                continue;
            }
            let off = (dc / total - ratio).abs();
            let score = match c.price_chf {
                Some(p) => f64::from(k) * (p + INV_UNIT_CHF) + off * 1000.0,
                // Unpriced sets come after the priced ones, closest ratio and fewest units
                // first.
                None => 1e9 + off * 1e4 + f64::from(k),
            };
            sets.push((score, c, k, total));
        }
    }
    sets.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut brands: Vec<String> = Vec::new();
    for (_, c, k, total) in sets {
        if out.proposals.len() >= n || out.tried as usize >= MAX_TRIALS {
            break;
        }
        let brand = c.snapshot.component.manufacturer.to_lowercase();
        if brands.contains(&brand) {
            continue;
        }
        out.tried += 1;
        let Some(p) = trial(project, c, k) else {
            continue;
        };
        brands.push(brand);
        out.proposals.push(InverterProposal {
            component: c.snapshot.component.id,
            manufacturer: c.snapshot.component.manufacturer.clone(),
            model: c.snapshot.component.model.clone(),
            count: k,
            ac_power_w: total,
            dc_ac_ratio: dc / total,
            strings: p.0,
            warnings: p.1,
            cost_chf: c.price_chf.map(|x| f64::from(k) * (x + INV_UNIT_CHF)),
        });
    }
    out
}

/// `k` units of `c` in place of the project's inverters, strung automatically: (strings,
/// warnings) when every module is strung without error.
fn trial(project: &Project, c: &Candidate, k: u32) -> Option<(u32, u32)> {
    let mut p = project.clone();
    if p.component(c.snapshot.component.id).is_none() {
        p.components.push(c.snapshot.clone());
    }
    p.wiring.strings.clear();
    p.wiring.inverters = (0..k)
        .map(|i| InverterUnit {
            id: InverterId::new(),
            name: format!("WR{}", i + 1),
            component: c.snapshot.component.id,
            position: None,
            ac_length_m: None,
        })
        .collect();
    p.wiring = crate::auto::auto_string(&p);
    let r = check(&p);
    if r.unassigned_modules > 0 || r.worst.is_some_and(|w| w >= Severity::Error) {
        return None;
    }
    let warnings = r
        .issues
        .iter()
        .chain(r.inverters.iter().flat_map(|i| {
            i.issues.iter().chain(i.trackers.iter().flat_map(|t| {
                t.issues
                    .iter()
                    .chain(t.strings.iter().flat_map(|s| &s.issues))
            }))
        }))
        .filter(|i| i.severity == Severity::Warning)
        .count() as u32;
    Some((p.wiring.strings.len() as u32, warnings))
}
