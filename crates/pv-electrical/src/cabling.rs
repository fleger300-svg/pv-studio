//! Cabling of a project: length and section of every string cable, the AC line of every
//! inverter, string fuses, the AC breaker, and the protections to plan (surge protection,
//! equipotential bonding, residual current device).
//!
//! Rules (NIN/NIBT 7.12, IEC 62548-1, usual Swiss practice):
//! - **Lengths.** Each pole of a string runs from its end module to the inverter, routed along
//!   the axes (|Δeast| + |Δnorth| + |Δheight|). Consecutive modules of a string farther apart
//!   than their own leads reach ([`LEAD_REACH_M`]) need a jumper. Every routed length gets the
//!   routing reserve. An inverter not placed is taken [`pv_model::CablingSettings::default_dc_run_m`]
//!   away.
//! - **DC section.** The smallest offered section whose voltage drop at STC (`Impp`) stays
//!   within [`pv_model::CablingSettings::max_dc_drop_pct`], whose current rating (solar cable
//!   H1Z2Z2-K, EN 50618, in air) covers `1.25 · Isc`, and whose drop with the inverter's AC
//!   line stays within [`pv_model::CablingSettings::max_total_drop_pct`] (Younergy: no more
//!   than 3 % lost in the cables, a larger section beyond); when the largest DC section is not
//!   enough, the AC line is enlarged.
//! - **String fuses.** Needed on a tracker when the other strings in parallel can push more
//!   than the module withstands in reverse: `(n − 1) · 1.25 · Isc > I_max_fuse`; rating: the
//!   smallest standard fuse `≥ 1.5 · Isc`, which must not exceed the module's maximum fuse.
//! - **AC line.** Current from the datasheet's maximum AC current (else nominal power at 230 V
//!   single-phase, 400 V three-phase); breaker: smallest standard size above it; section: the
//!   smallest whose rating covers the breaker and whose drop at that current stays within
//!   [`pv_model::CablingSettings::max_ac_drop_pct`].
//! - Copper at operating temperature: `ρ = 0.0225 Ω·mm²/m`.
//!
//! Every finding is an i18n key with parameters, as for the checks.

use std::collections::BTreeMap;

use pv_model::{ComponentSpec, InverterId, ModuleRef, Project, StringId, Vec3};
use serde::Serialize;
use specta::Type;

use crate::{module_sites, Issue, Severity};

/// Resistivity of copper at operating temperature [Ω·mm²/m].
pub const RHO_CU: f64 = 0.0225;
/// Centre-to-centre distance two neighbouring modules' own leads bridge [m].
pub const LEAD_REACH_M: f64 = 2.5;
/// Current rating of solar cable H1Z2Z2-K, single cable in air (EN 50618, 60 °C) [mm², A].
const DC_RATING: [(f64, f64); 6] = [
    (2.5, 41.0),
    (4.0, 55.0),
    (6.0, 70.0),
    (10.0, 98.0),
    (16.0, 132.0),
    (25.0, 176.0),
];
/// Current rating of an AC cable, copper, PVC, reference installation C [mm², A].
const AC_RATING: [(f64, f64); 10] = [
    (1.5, 13.0),
    (2.5, 20.0),
    (4.0, 25.0),
    (6.0, 32.0),
    (10.0, 50.0),
    (16.0, 63.0),
    (25.0, 80.0),
    (35.0, 100.0),
    (50.0, 125.0),
    (70.0, 160.0),
];
/// Standard string fuses (gPV) [A].
const FUSES: [f64; 9] = [10.0, 12.0, 15.0, 16.0, 20.0, 25.0, 30.0, 32.0, 40.0];
/// Standard circuit breakers [A].
const BREAKERS: [f64; 13] = [
    10.0, 13.0, 16.0, 20.0, 25.0, 32.0, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0,
];

/// The cable of one string: both poles to the inverter and its jumpers.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StringCable {
    pub string: StringId,
    pub inverter: InverterId,
    pub tracker: u32,
    /// Routed lengths, reserve included [m].
    pub plus_m: f64,
    pub minus_m: f64,
    pub jumpers_m: f64,
    /// Conductor length (both poles and jumpers) [m].
    pub length_m: f64,
    pub section_mm2: f64,
    /// MPP current at STC [A].
    pub current_a: f64,
    pub drop_pct: f64,
    /// Loss at STC [W].
    pub loss_w: f64,
    /// The inverter is placed (otherwise the default run was assumed).
    pub placed: bool,
}

/// String fuses of one tracker.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackerFuses {
    pub inverter: InverterId,
    pub tracker: u32,
    pub strings: u32,
    /// Fuse rating, when fuses are needed [A].
    #[specta(optional)]
    pub fuse_a: Option<f64>,
}

/// The AC line of one inverter.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AcLine {
    pub inverter: InverterId,
    pub length_m: f64,
    /// The length was given (otherwise the default was assumed).
    pub given: bool,
    pub phases: u8,
    pub voltage_v: f64,
    pub current_a: f64,
    pub breaker_a: f64,
    pub section_mm2: f64,
    pub drop_pct: f64,
    /// Loss at the line's current [W].
    pub loss_w: f64,
}

/// Cable to order, per kind and section.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CableTotal {
    /// `dc` (solar cable, per conductor) or `ac` (multi-core cable).
    pub kind: String,
    /// Conductors in one cable: 1 for solar cable, 3 (L, N, PE) or 5 (L1–L3, N, PE) for AC.
    pub cores: u32,
    pub section_mm2: f64,
    pub length_m: f64,
}

/// DC cable loss of one inverter at STC, for the simulation.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InverterCableLoss {
    pub inverter: InverterId,
    /// Loss over the inverter's DC power at STC [-].
    pub loss_fraction: f64,
    /// DC power of its strings at STC [W].
    pub stc_power_w: f64,
    /// AC line loss at the line's current over the AC power at that current [-].
    pub ac_loss_fraction: f64,
    /// That AC power [W].
    pub ac_power_w: f64,
}

/// The cabling of a project.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CablingReport {
    pub strings: Vec<StringCable>,
    pub fuses: Vec<TrackerFuses>,
    pub ac: Vec<AcLine>,
    pub totals: Vec<CableTotal>,
    pub losses: Vec<InverterCableLoss>,
    /// Problems of the design.
    pub issues: Vec<Issue>,
    /// Protections to plan (always shown).
    pub recommendations: Vec<Issue>,
}

fn round(v: f64, digits: i32) -> f64 {
    let f = 10f64.powi(digits);
    (v * f).round() / f
}

/// Axis-routed length between two points [m].
fn routed(a: Vec3, b: Vec3) -> f64 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()
}

fn dc_rating(section: f64) -> f64 {
    DC_RATING
        .iter()
        .find(|(a, _)| (*a - section).abs() < 1e-9)
        .map_or_else(
            // Sections off the table: rated as the next smaller one.
            || {
                DC_RATING
                    .iter()
                    .rev()
                    .find(|(a, _)| *a <= section)
                    .map_or(0.0, |(_, i)| *i)
            },
            |(_, i)| *i,
        )
}

/// Computes the cabling of `project`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn cabling(project: &Project) -> CablingReport {
    let w = &project.wiring;
    let c = &w.cabling;
    let reserve = 1.0 + c.routing_reserve_pct / 100.0;
    let sites = module_sites(project);
    let position = |m: &ModuleRef| -> Option<Vec3> {
        let site = sites.get(m)?;
        let module = project.module(site.id)?;
        project.module_transform(module).map(|(p, _)| p)
    };
    let mut report = CablingReport::default();

    // AC lines first: each string's path loss is its cable plus its inverter's line.
    let mut lines: Vec<Line> = Vec::new();
    for inv in &w.inverters {
        let Some(ComponentSpec::Inverter(spec)) =
            project.component(inv.component).map(|x| &x.component.spec)
        else {
            continue;
        };
        let phases = spec.ac.phases.max(1);
        let three = phases >= 3;
        let voltage = spec
            .ac
            .nominal_voltage_v
            .unwrap_or(if three { 400.0 } else { 230.0 });
        let current = spec.ac.max_current_a.unwrap_or_else(|| {
            spec.ac.nominal_power_w
                / if three {
                    3f64.sqrt() * voltage
                } else {
                    voltage
                }
        });
        let breaker = BREAKERS
            .iter()
            .copied()
            .find(|&b| b >= current - 1e-9)
            .unwrap_or(f64::INFINITY);
        let line = Line {
            inverter: inv.id,
            name: inv.name.clone(),
            three,
            phases,
            voltage,
            current,
            breaker,
            length: inv.ac_length_m.unwrap_or(c.default_ac_length_m) * reserve,
            given: inv.ac_length_m.is_some(),
            section: 0.0,
        };
        let section = AC_RATING
            .iter()
            .find(|(a, iz)| *iz >= breaker && line.drop(*a) <= c.max_ac_drop_pct)
            .map_or(AC_RATING[AC_RATING.len() - 1].0, |(a, _)| *a);
        lines.push(Line { section, ..line });
    }
    let ac_drop = |lines: &[Line], inv: InverterId| {
        lines
            .iter()
            .find(|l| l.inverter == inv)
            .map_or(0.0, |l| l.drop(l.section))
    };

    // String cables: the smallest section within the DC limit and, with the AC line, within
    // the path limit (Younergy: 3 % of losses in the cables).
    let mut cables: Vec<(StringCable, f64)> = Vec::new();
    for s in &w.strings {
        let Some(inv) = w.inverters.iter().find(|i| i.id == s.inverter) else {
            continue;
        };
        let electrical = s
            .modules
            .iter()
            .find_map(|m| sites.get(m).and_then(|x| x.electrical));
        let points: Vec<Vec3> = s.modules.iter().filter_map(&position).collect();
        let (Some(e), Some(first), Some(last)) = (electrical, points.first(), points.last()) else {
            continue;
        };
        let (plus, minus) = match inv.position {
            Some(p) => (routed(*first, p) * reserve, routed(*last, p) * reserve),
            None => (c.default_dc_run_m * reserve, c.default_dc_run_m * reserve),
        };
        let jumpers: f64 = points
            .windows(2)
            .map(|p| routed(p[0], p[1]))
            .filter(|d| *d > LEAD_REACH_M)
            .sum::<f64>()
            * reserve;
        let length = plus + minus + jumpers;
        let (current, voltage) = (e.impp_a, e.vmpp_v * s.modules.len() as f64);
        let drop = |a: f64| current * RHO_CU * length / a / voltage * 100.0;
        let needed = 1.25 * e.isc_a;
        let ac = ac_drop(&lines, s.inverter);
        let fits = |a: f64| dc_rating(a) >= needed && drop(a) <= c.max_dc_drop_pct;
        let section = c
            .dc_sections_mm2
            .iter()
            .copied()
            .find(|&a| fits(a) && drop(a) + ac <= c.max_total_drop_pct)
            .or_else(|| c.dc_sections_mm2.iter().copied().find(|&a| fits(a)))
            .unwrap_or_else(|| c.dc_sections_mm2.last().copied().unwrap_or(4.0));
        cables.push((
            StringCable {
                string: s.id,
                inverter: s.inverter,
                tracker: s.tracker,
                plus_m: round(plus, 1),
                minus_m: round(minus, 1),
                jumpers_m: round(jumpers, 1),
                length_m: round(length, 1),
                section_mm2: section,
                current_a: round(current, 2),
                drop_pct: round(drop(section), 2),
                loss_w: round(current * current * RHO_CU * length / section, 1),
                placed: inv.position.is_some(),
            },
            needed,
        ));
    }

    // A path still above the limit (largest DC section reached): a larger AC line.
    for line in &mut lines {
        let worst = cables
            .iter()
            .filter(|(x, _)| x.inverter == line.inverter)
            .map(|(x, _)| x.drop_pct)
            .fold(0.0, f64::max);
        if line.drop(line.section) + worst > c.max_total_drop_pct + 1e-9 {
            if let Some((a, _)) = AC_RATING
                .iter()
                .find(|(a, _)| *a >= line.section && line.drop(*a) + worst <= c.max_total_drop_pct)
            {
                line.section = *a;
            }
        }
    }

    let mut lengths: BTreeMap<(&str, u32, i64), f64> = BTreeMap::new();
    let key = |a: f64| (a * 100.0).round() as i64;
    let mut losses: BTreeMap<InverterId, (f64, f64)> = BTreeMap::new();
    let name = |cable: &StringCable| {
        let inv = w.inverters.iter().find(|i| i.id == cable.inverter);
        format!(
            "{} · {}",
            inv.map_or("", |i| i.name.as_str()),
            w.strings
                .iter()
                .filter(|x| x.inverter == cable.inverter)
                .position(|x| x.id == cable.string)
                .map_or(0, |i| i + 1)
        )
    };
    for (cable, needed) in cables {
        let section = cable.section_mm2;
        if cable.drop_pct > c.max_dc_drop_pct + 1e-9 {
            report.issues.push(
                Issue::new(Severity::Warning, "cableDropHigh")
                    .text("string", name(&cable))
                    .num("drop", cable.drop_pct)
                    .num("max", c.max_dc_drop_pct)
                    .num("section", section),
            );
        }
        let path = cable.drop_pct + ac_drop(&lines, cable.inverter);
        if path > c.max_total_drop_pct + 1e-9 {
            report.issues.push(
                Issue::new(Severity::Warning, "pathLossHigh")
                    .text("string", name(&cable))
                    .num("loss", path)
                    .num("max", c.max_total_drop_pct),
            );
        }
        if dc_rating(section) < needed {
            report.issues.push(
                Issue::new(Severity::Error, "cableOverloaded")
                    .text("string", name(&cable))
                    .num("current", needed)
                    .num("rating", dc_rating(section))
                    .num("section", section),
            );
        }
        *lengths.entry(("dc", 1, key(section))).or_default() += cable.length_m;
        let l = losses.entry(cable.inverter).or_default();
        let n = w
            .strings
            .iter()
            .find(|s| s.id == cable.string)
            .map_or(0.0, |s| s.modules.len() as f64);
        let vmpp = w
            .strings
            .iter()
            .find(|s| s.id == cable.string)
            .and_then(|s| s.modules.iter().find_map(|m| sites.get(m)?.electrical))
            .map_or(0.0, |e| e.vmpp_v);
        l.0 += cable.loss_w;
        l.1 += cable.current_a * vmpp * n;
        report.strings.push(cable);
    }

    // String fuses, per tracker.
    let mut trackers: BTreeMap<(InverterId, u32), Vec<f64>> = BTreeMap::new();
    for s in &w.strings {
        let isc = s
            .modules
            .iter()
            .find_map(|m| sites.get(m).and_then(|x| x.electrical))
            .map_or(0.0, |e| e.isc_a);
        trackers
            .entry((s.inverter, s.tracker))
            .or_default()
            .push(isc);
    }
    for ((inverter, tracker), iscs) in &trackers {
        let n = iscs.len();
        let isc = iscs.iter().copied().fold(0.0, f64::max);
        let needed = n >= 2 && (n as f64 - 1.0) * 1.25 * isc > c.module_max_fuse_a;
        let fuse = needed.then(|| {
            FUSES
                .iter()
                .copied()
                .find(|&f| f >= 1.5 * isc)
                .unwrap_or(f64::INFINITY)
        });
        if let Some(f) = fuse {
            if f > c.module_max_fuse_a {
                report.issues.push(
                    Issue::new(Severity::Error, "fuseAboveModule")
                        .num("tracker", f64::from(tracker + 1))
                        .num("fuse", if f.is_finite() { f } else { 1.5 * isc })
                        .num("max", c.module_max_fuse_a),
                );
            }
        }
        report.fuses.push(TrackerFuses {
            inverter: *inverter,
            tracker: *tracker,
            strings: n as u32,
            fuse_a: fuse.filter(|f| f.is_finite()),
        });
    }

    let mut ac_losses: BTreeMap<InverterId, (f64, f64)> = BTreeMap::new();
    for l in &lines {
        let drop_pct = l.drop(l.section);
        if drop_pct > c.max_ac_drop_pct + 1e-9 || !l.breaker.is_finite() {
            report.issues.push(
                Issue::new(Severity::Warning, "acLineHigh")
                    .text("inverter", l.name.clone())
                    .num("drop", drop_pct)
                    .num("current", l.current),
            );
        }
        let conductors = if l.three { 3.0 } else { 2.0 };
        let loss = conductors * l.current * l.current * RHO_CU * l.length / l.section;
        let power = if l.three { 3f64.sqrt() } else { 1.0 } * l.voltage * l.current;
        ac_losses.insert(l.inverter, (loss, power));
        let cores = if l.three { 5 } else { 3 };
        *lengths.entry(("ac", cores, key(l.section))).or_default() += l.length;
        report.ac.push(AcLine {
            inverter: l.inverter,
            length_m: round(l.length, 1),
            given: l.given,
            phases: l.phases,
            voltage_v: l.voltage,
            current_a: round(l.current, 1),
            breaker_a: if l.breaker.is_finite() {
                l.breaker
            } else {
                0.0
            },
            section_mm2: l.section,
            drop_pct: round(drop_pct, 2),
            loss_w: round(loss, 1),
        });
    }

    report.totals = lengths
        .into_iter()
        .map(|((kind, cores, a), l)| CableTotal {
            kind: kind.to_owned(),
            cores,
            section_mm2: a as f64 / 100.0,
            length_m: (l / 5.0).ceil() * 5.0,
        })
        .collect();
    let mut inverters: Vec<InverterId> = losses.keys().chain(ac_losses.keys()).copied().collect();
    inverters.sort();
    inverters.dedup();
    report.losses = inverters
        .into_iter()
        .map(|inverter| {
            let (loss, power) = losses.get(&inverter).copied().unwrap_or((0.0, 0.0));
            let (ac_loss, ac_power) = ac_losses.get(&inverter).copied().unwrap_or((0.0, 0.0));
            InverterCableLoss {
                inverter,
                loss_fraction: if power > 0.0 { loss / power } else { 0.0 },
                stc_power_w: power,
                ac_loss_fraction: if ac_power > 0.0 {
                    ac_loss / ac_power
                } else {
                    0.0
                },
                ac_power_w: ac_power,
            }
        })
        .collect();
    if w.inverters.iter().any(|i| i.position.is_none()) && !w.strings.is_empty() {
        report
            .issues
            .push(Issue::new(Severity::Info, "inverterNotPlaced").num("run", c.default_dc_run_m));
    }
    if !w.inverters.is_empty() {
        let lps = c.lightning_protection;
        report.recommendations = vec![
            Issue::new(Severity::Info, "spdDc").text("type", if lps { "1+2" } else { "2" }),
            Issue::new(Severity::Info, "spdAc").text("type", if lps { "1+2" } else { "2" }),
            Issue::new(Severity::Info, "bonding").num("section", if lps { 16.0 } else { 6.0 }),
            Issue::new(Severity::Info, "rcd"),
            Issue::new(Severity::Info, "dcIsolator"),
        ];
    }
    report
}

/// An inverter's AC line while its section is chosen.
#[derive(Clone)]
struct Line {
    inverter: InverterId,
    name: String,
    three: bool,
    phases: u8,
    voltage: f64,
    current: f64,
    breaker: f64,
    length: f64,
    given: bool,
    section: f64,
}

impl Line {
    /// Voltage drop at the line's current for section `a` [%].
    fn drop(&self, a: f64) -> f64 {
        let k = if self.three { 3f64.sqrt() } else { 2.0 };
        k * self.current * RHO_CU * self.length / a / self.voltage * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_follows_the_axes() {
        assert!((routed([0.0, 0.0, 8.0], [3.0, -4.0, 1.0]) - 14.0).abs() < 1e-12);
    }

    #[test]
    fn dc_ratings_round_down_off_table() {
        assert!((dc_rating(6.0) - 70.0).abs() < 1e-12);
        assert!((dc_rating(8.0) - 70.0).abs() < 1e-12);
        assert!(dc_rating(1.0).abs() < 1e-12);
    }

    #[test]
    fn empty_project_has_no_cabling() {
        let r = cabling(&Project::empty("x"));
        assert!(r.strings.is_empty() && r.ac.is_empty() && r.recommendations.is_empty());
    }
}
