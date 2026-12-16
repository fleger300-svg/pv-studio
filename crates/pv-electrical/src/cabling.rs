//! Cabling of a project: length and section of every string cable, the AC line of every
//! inverter, string fuses, the AC breaker, and the protections to plan (surge protection,
//! equipotential bonding, residual current device).
//!
//! Rules (NIN/NIBT 7.12, IEC 62548-1, usual Swiss practice):
//! - **Lengths.** Each pole of a string runs from its end module to the inverter's DC route
//!   (drawn, else proposed: [`crate::routes`]), joins it at its nearest point and follows it
//!   to the inverter; without a route (inverter not placed and none drawn) it is routed along
//!   the axes (|Δeast| + |Δnorth| + |Δheight|). An inverter's AC line is its AC route drawn,
//!   else the length given, else the AC route proposed to the placed board. Consecutive modules of a string farther apart
//!   than their own leads reach ([`LEAD_REACH_M`]) need a jumper. Every routed length gets the
//!   routing reserve. An inverter not placed is taken [`pv_model::CablingSettings::default_dc_run_m`]
//!   away.
//! - **Loss limits** apply to the STC loss or the real loss over the year (STC loss × the
//!   annual factor), [`pv_model::CablingSettings::loss_basis`]; Younergy: 3 % DC, 4 % AC.
//! - **DC section.** The smallest offered section whose voltage drop at STC (`Impp`) stays
//!   within [`pv_model::CablingSettings::max_dc_drop_pct`], whose current-carrying capacity
//!   covers `1.25 · Isc` both on the roof (solar cable H1Z2Z2-K, KBE Solar DB+ / EN 50618, in
//!   its installation at the roof temperature) and in the containment that carries the
//!   inverter's strings to it (bunched circuits derated, see [`crate::containment`]), and
//!   whose drop with the inverter's AC
//!   line stays within [`pv_model::CablingSettings::max_total_drop_pct`] (Younergy: no more
//!   than 3 % lost in the cables, a larger section beyond); when the largest DC section is not
//!   enough, the AC line is enlarged.
//! - **String fuses.** Needed on a tracker when the other strings in parallel can push more
//!   than the module withstands in reverse: `(n − 1) · 1.25 · Isc > I_max_fuse`; rating: the
//!   smallest standard fuse `≥ 1.5 · Isc`, which must not exceed the module's maximum fuse.
//! - **AC line.** Current from the datasheet's maximum AC current (else nominal power at 230 V
//!   single-phase, 400 V three-phase); breaker: smallest standard size above it; section: the
//!   smallest whose capacity (NIBT 5.2.3 tables for the installation method, temperature and
//!   grouping of the NIBT site facts, and the cable's insulation) covers the breaker and whose
//!   drop at that current stays within [`pv_model::CablingSettings::max_ac_drop_pct`]
//!   ([`crate::ampacity`]).
//! - **Containment.** Per inverter, the smallest tube, tray or duct that takes its DC circuits
//!   and an earth cable at the fill limit.
//! - DC copper at operating temperature: `ρ = 0.0225 Ω·mm²/m`; AC: the insulation's.
//!
//! Every finding is an i18n key with parameters, as for the checks.

use std::collections::BTreeMap;

use pv_model::{ComponentSpec, InverterId, ModuleRef, Project, RouteKind, StringId, Vec3};
use serde::Serialize;
use specta::Type;

use crate::ampacity::{self, AcConditions};
use crate::containment::{self, ContainmentFit};
use crate::routes::{self, RouteReport};
use crate::{module_sites, Issue, Severity};

/// Resistivity of copper at operating temperature [Ω·mm²/m].
pub const RHO_CU: f64 = 0.0225;
/// Centre-to-centre distance two neighbouring modules' own leads bridge [m].
pub const LEAD_REACH_M: f64 = 2.5;
/// Standard string fuses (gPV) [A].
const FUSES: [f64; 9] = [10.0, 12.0, 15.0, 16.0, 20.0, 25.0, 30.0, 32.0, 40.0];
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
    /// Voltage drop (= loss) at STC [%].
    pub drop_pct: f64,
    /// Real loss over the year [%] (STC loss × the annual factor).
    pub annual_loss_pct: f64,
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
    /// The length was given or measured on a route (otherwise the default was assumed).
    pub given: bool,
    /// The length is that of the inverter's AC route (drawn or proposed).
    pub routed: bool,
    pub phases: u8,
    pub voltage_v: f64,
    pub current_a: f64,
    pub breaker_a: f64,
    pub section_mm2: f64,
    /// Voltage drop (= loss) at the line's current [%].
    pub drop_pct: f64,
    /// Real loss over the year [%].
    pub annual_loss_pct: f64,
    /// Loss at the line's current [W].
    pub loss_w: f64,
}

/// The containment of one inverter's DC cables.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InverterContainment {
    pub inverter: InverterId,
    /// Route from the array to the inverter [m].
    pub length_m: f64,
    pub fit: ContainmentFit,
}

/// Cable to order, per kind and section.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CableTotal {
    /// `dc` (solar cable, per conductor), `ac` (multi-core cable), `earth` (16 mm² earth
    /// cable along the DC cables), or a containment: `tube`, `meshTray`, `duct`.
    pub kind: String,
    /// Conductors in one cable: 1 for solar cable, 3 (L, N, PE) or 5 (L1–L3, N, PE) for AC;
    /// 0 for a containment.
    pub cores: u32,
    /// Section [mm²]; containment: tube outer diameter or tray / duct width [mm].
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
    /// Per inverter, what carries its DC cables.
    pub containments: Vec<InverterContainment>,
    /// Per inverter, what carries its AC line (same kind as the DC one, never shared).
    pub ac_containments: Vec<InverterContainment>,
    /// Cable routes, drawn or proposed (DC then AC per inverter).
    pub routes: Vec<RouteReport>,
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

/// Capacity of a solar cable on the roof [A].
fn roof_rating(c: &pv_model::CablingSettings, section: f64) -> f64 {
    ampacity::dc_iz(section, c.dc_install, c.dc_ambient_c, 1)
}

/// Computes the cabling of `project`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn cabling(project: &Project) -> CablingReport {
    let w = &project.wiring;
    let c = &w.cabling;
    let reserve = 1.0 + c.routing_reserve_pct / 100.0;
    // The limits apply to the STC loss or the real (annual) one: as STC limits.
    let k_basis = match c.loss_basis {
        pv_model::LossBasis::Stc => 1.0,
        pv_model::LossBasis::Annual => c.annual_loss_factor,
    };
    let max_dc = c.max_dc_drop_pct / k_basis;
    let max_ac = c.max_ac_drop_pct / k_basis;
    let max_total = c.max_total_drop_pct / k_basis;
    let sites = module_sites(project);
    let position = |m: &ModuleRef| -> Option<Vec3> {
        let site = sites.get(m)?;
        let module = project.module(site.id)?;
        project.module_transform(module).map(|(p, _)| p)
    };
    let mut report = CablingReport {
        routes: routes::routes(project),
        ..CablingReport::default()
    };
    let route_of = |inv: InverterId, kind: RouteKind| {
        report
            .routes
            .iter()
            .find(|r| r.inverter == inv && r.kind == kind)
            .cloned()
    };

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
        let breaker = ampacity::BREAKERS
            .iter()
            .copied()
            .find(|&b| b >= current - 1e-9)
            .unwrap_or(f64::INFINITY);
        let conditions = AcConditions {
            method: w.nibt.install_method,
            insulation: c.ac_insulation,
            ambient_c: w.nibt.ambient_c,
            grouped: w.nibt.grouped_circuits.max(1),
            three_phase: three,
            voltage_v: voltage,
            ..AcConditions::default()
        };
        let ac_route = route_of(inv.id, RouteKind::Ac);
        let (length, given, routed_line) = match (&ac_route, inv.ac_length_m) {
            (Some(r), _) if r.drawn => (r.length_m, true, true),
            (_, Some(l)) => (l, true, false),
            (Some(r), None) => (r.length_m, true, true),
            (None, None) => (c.default_ac_length_m, false, false),
        };
        let line = Line {
            conditions,
            routed: routed_line,
            inverter: inv.id,
            name: inv.name.clone(),
            three,
            phases,
            voltage,
            current,
            breaker,
            length: length * reserve,
            given,
            section: 0.0,
        };
        let section = conditions
            .size(
                current,
                line.length,
                max_ac,
                breaker.is_finite().then_some(breaker),
                ampacity::SIZES[ampacity::SIZES.len() - 1],
            )
            .map_or(ampacity::SIZES[ampacity::SIZES.len() - 1], |x| {
                x.section_mm2
            });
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
    let mut cables: Vec<(StringCable, f64, f64)> = Vec::new();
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
        let dc_route = route_of(inv.id, RouteKind::Dc);
        let (plus, minus) = match (&dc_route, inv.position) {
            (Some(r), at) => {
                let end = r.points[r.points.len() - 1];
                let tail = at.map_or(0.0, |p| routed(end, p));
                let leg = |q: Vec3| {
                    let (d, along) = routes::reach(&r.points, q);
                    (d + along + tail) * reserve
                };
                (leg(*first), leg(*last))
            }
            (None, Some(p)) => (routed(*first, p) * reserve, routed(*last, p) * reserve),
            (None, None) => (c.default_dc_run_m * reserve, c.default_dc_run_m * reserve),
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
        let fits = |a: f64| roof_rating(c, a) >= needed && drop(a) <= max_dc;
        let section = c
            .dc_sections_mm2
            .iter()
            .copied()
            .find(|&a| fits(a) && drop(a) + ac <= max_total)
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
                annual_loss_pct: round(drop(section) * c.annual_loss_factor, 2),
                loss_w: round(current * current * RHO_CU * length / section, 1),
                placed: inv.position.is_some() || dc_route.is_some(),
            },
            needed,
            voltage,
        ));
    }

    // Containment per inverter: its strings bunched; a section the bunching overloads grows.
    let t_cont = c.containment_ambient_c;
    for inv in &w.inverters {
        let idx: Vec<usize> = (0..cables.len())
            .filter(|i| cables[*i].0.inverter == inv.id)
            .collect();
        if idx.is_empty() {
            continue;
        }
        let needed = idx.iter().map(|i| cables[*i].1).fold(0.0, f64::max);
        let mut fit = None;
        for _ in 0..c.dc_sections_mm2.len() {
            let sections: Vec<f64> = idx.iter().map(|i| cables[*i].0.section_mm2).collect();
            let f = containment::fit(c.containment, &sections, needed, t_cont);
            let Some(f) = f else { break };
            if f.i_z_a + 1e-9 >= needed {
                fit = Some(f);
                break;
            }
            // The smallest sections grow one step.
            let smallest = sections.iter().copied().fold(f64::INFINITY, f64::min);
            let Some(next) = c
                .dc_sections_mm2
                .iter()
                .copied()
                .find(|a| *a > smallest + 1e-9)
            else {
                fit = Some(f);
                break;
            };
            for i in &idx {
                let (cable, _, voltage) = &mut cables[*i];
                if (cable.section_mm2 - smallest).abs() < 1e-9 {
                    let length = cable.length_m;
                    let current = cable.current_a;
                    cable.section_mm2 = next;
                    cable.drop_pct = round(current * RHO_CU * length / next / *voltage * 100.0, 2);
                    cable.annual_loss_pct = round(cable.drop_pct * c.annual_loss_factor, 2);
                    cable.loss_w = round(current * current * RHO_CU * length / next, 1);
                }
            }
        }
        if let Some(f) = fit {
            let length = idx
                .iter()
                .map(|i| cables[*i].0.plus_m.min(cables[*i].0.minus_m))
                .fold(0.0, f64::max);
            report.containments.push(InverterContainment {
                inverter: inv.id,
                length_m: round(length, 1),
                fit: f,
            });
        }
    }

    // A path still above the limit (largest DC section reached): a larger AC line.
    for line in &mut lines {
        let worst = cables
            .iter()
            .filter(|(x, _, _)| x.inverter == line.inverter)
            .map(|(x, _, _)| x.drop_pct)
            .fold(0.0, f64::max);
        if line.drop(line.section) + worst > max_total + 1e-9 {
            if let Some(a) = ampacity::SIZES
                .iter()
                .find(|a| **a >= line.section && line.drop(**a) + worst <= max_total)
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
    for (cable, needed, _) in cables {
        let section = cable.section_mm2;
        if cable.drop_pct > max_dc + 1e-9 {
            report.issues.push(
                Issue::new(Severity::Warning, "cableDropHigh")
                    .text("string", name(&cable))
                    .num("drop", round(cable.drop_pct * k_basis, 2))
                    .num("max", c.max_dc_drop_pct)
                    .num("section", section),
            );
        }
        let path = cable.drop_pct + ac_drop(&lines, cable.inverter);
        if path > max_total + 1e-9 {
            report.issues.push(
                Issue::new(Severity::Warning, "pathLossHigh")
                    .text("string", name(&cable))
                    .num("loss", round(path * k_basis, 2))
                    .num("max", c.max_total_drop_pct),
            );
        }
        let rating = report
            .containments
            .iter()
            .find(|x| x.inverter == cable.inverter)
            .map_or(f64::INFINITY, |x| {
                containment::derate(
                    x.fit.kind,
                    section,
                    x.fit.circuits,
                    t_cont,
                    x.fit.k_group > ampacity::group_factor(x.fit.circuits) + 1e-9,
                )
                .0
            })
            .min(roof_rating(c, section));
        if rating < needed {
            report.issues.push(
                Issue::new(Severity::Error, "cableOverloaded")
                    .text("string", name(&cable))
                    .num("current", needed)
                    .num("rating", round(rating, 1))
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
        if drop_pct > max_ac + 1e-9 || !l.breaker.is_finite() {
            report.issues.push(
                Issue::new(Severity::Warning, "acLineHigh")
                    .text("inverter", l.name.clone())
                    .num("drop", round(drop_pct * k_basis, 2))
                    .num("max", c.max_ac_drop_pct)
                    .num("current", l.current),
            );
        }
        let conductors = if l.three { 3.0 } else { 2.0 };
        let loss =
            conductors * l.current * l.current * ampacity::rho_cu(c.ac_insulation) * l.length
                / l.section;
        let power = if l.three { 3f64.sqrt() } else { 1.0 } * l.voltage * l.current;
        ac_losses.insert(l.inverter, (loss, power));
        let cores = if l.three { 5 } else { 3 };
        *lengths.entry(("ac", cores, key(l.section))).or_default() += l.length;
        if let Some(fit) = containment::fit_ac(c.containment, l.section) {
            report.ac_containments.push(InverterContainment {
                inverter: l.inverter,
                length_m: round(l.length, 1),
                fit,
            });
        }
        report.ac.push(AcLine {
            inverter: l.inverter,
            length_m: round(l.length, 1),
            given: l.given,
            routed: l.routed,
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
            annual_loss_pct: round(drop_pct * c.annual_loss_factor, 2),
            loss_w: round(loss, 1),
        });
    }

    for x in &report.containments {
        let kind = match x.fit.kind {
            pv_model::Containment::Tube | pv_model::Containment::TubeInGround => "tube",
            pv_model::Containment::MeshTray => "meshTray",
            pv_model::Containment::Duct => "duct",
        };
        let runs = f64::from(x.fit.runs);
        *lengths
            .entry((kind, 0, key(x.fit.size.outer_mm)))
            .or_default() += x.length_m * runs;
        *lengths.entry(("earth", 1, key(16.0))).or_default() += x.length_m * runs;
    }
    // The AC line's containment (its PE conductor is in the cable: no earth cable).
    for x in &report.ac_containments {
        let kind = match x.fit.kind {
            pv_model::Containment::Tube | pv_model::Containment::TubeInGround => "tube",
            pv_model::Containment::MeshTray => "meshTray",
            pv_model::Containment::Duct => "duct",
        };
        *lengths
            .entry((kind, 0, key(x.fit.size.outer_mm)))
            .or_default() += x.length_m;
    }
    if report
        .containments
        .iter()
        .chain(&report.ac_containments)
        .any(|x| !x.fit.fits)
    {
        report
            .issues
            .push(Issue::new(Severity::Warning, "containmentFull"));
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
    if w.inverters
        .iter()
        .any(|i| i.position.is_none() && w.route(i.id, RouteKind::Dc).is_none())
        && !w.strings.is_empty()
    {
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
    conditions: AcConditions,
    inverter: InverterId,
    name: String,
    three: bool,
    phases: u8,
    voltage: f64,
    current: f64,
    breaker: f64,
    length: f64,
    given: bool,
    routed: bool,
    section: f64,
}

impl Line {
    /// Voltage drop at the line's current for section `a` [%].
    fn drop(&self, a: f64) -> f64 {
        self.conditions.vd_pct(self.current, self.length, a)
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
    fn empty_project_has_no_cabling() {
        let r = cabling(&Project::empty("x"));
        assert!(r.strings.is_empty() && r.ac.is_empty() && r.recommendations.is_empty());
    }
}
