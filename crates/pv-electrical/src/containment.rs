//! What carries an inverter's DC cables from the roof to it: a PE tube (in the building or
//! buried), an open mesh tray or a closed duct. The smallest size that takes every circuit
//! (+ and −) and one 16 mm² earth cable at the fill limit (tubes 1/3, trays and ducts 1/2),
//! several in parallel when none does; the cables laid out in the section (gravity circle
//! packing, largest first); the derating of the circuits bunched in it.
//!
//! Ported from the Younergy cable-sizing tool (energyswitCH, `containment.py`,
//! `section.py`). AC and DC never share a containment.

use pv_model::{Containment, DcInstall};
use serde::Serialize;
use specta::Type;

use crate::ampacity::{self, EARTH_OD, TUBES};

/// Height of trays and ducts [mm].
pub const TRAY_HEIGHT_MM: f64 = 60.0;
/// Mesh tray widths (Lanz) [mm].
pub const TRAY_WIDTHS: [f64; 6] = [100.0, 200.0, 300.0, 400.0, 500.0, 600.0];
/// Duct widths (Bettermann RKSM) [mm].
pub const DUCT_WIDTHS: [f64; 7] = [100.0, 150.0, 200.0, 300.0, 400.0, 500.0, 600.0];

/// A size of a containment.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ContainerSize {
    /// Tube: outer diameter; tray / duct: width [mm].
    pub outer_mm: f64,
    /// Tube: inner diameter; tray / duct: height [mm].
    pub inner_mm: f64,
}

/// One cable drawn in the section.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlacedCable {
    /// `dc+`, `dc-` or `pe`.
    pub kind: String,
    /// Centre: tube from its centre; tray from its bottom-left inner corner, y up [mm].
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub section_mm2: f64,
}

/// The containment of one inverter's DC cables.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ContainmentFit {
    pub kind: Containment,
    pub size: ContainerSize,
    /// Containments of this size in parallel.
    pub runs: u32,
    /// DC circuits (strings) in the fullest one.
    pub circuits: u32,
    /// Fill of the fullest one [%] and the limit.
    pub fill_pct: f64,
    pub fill_limit_pct: f64,
    /// Grouping factor of the circuits in it.
    pub k_group: f64,
    /// Capacity of the smallest section in it after derating [A], and the current it must
    /// carry (`1.25 · I_SC`).
    pub i_z_a: f64,
    pub i_b_a: f64,
    /// The cables fit inside (no size fits them otherwise).
    pub fits: bool,
    /// Layout of the fullest one.
    pub cables: Vec<PlacedCable>,
}

/// Sizes of a containment, smallest first.
#[must_use]
pub fn sizes(kind: Containment) -> Vec<ContainerSize> {
    match kind {
        Containment::Tube | Containment::TubeInGround => TUBES
            .iter()
            .map(|(o, i)| ContainerSize {
                outer_mm: *o,
                inner_mm: *i,
            })
            .collect(),
        Containment::MeshTray => TRAY_WIDTHS
            .iter()
            .map(|w| ContainerSize {
                outer_mm: *w,
                inner_mm: TRAY_HEIGHT_MM,
            })
            .collect(),
        Containment::Duct => DUCT_WIDTHS
            .iter()
            .map(|w| ContainerSize {
                outer_mm: *w,
                inner_mm: TRAY_HEIGHT_MM,
            })
            .collect(),
    }
}

const fn is_tube(kind: Containment) -> bool {
    matches!(kind, Containment::Tube | Containment::TubeInGround)
}

fn area(kind: Containment, s: ContainerSize) -> f64 {
    if is_tube(kind) {
        std::f64::consts::PI / 4.0 * s.inner_mm * s.inner_mm
    } else {
        s.outer_mm * s.inner_mm
    }
}

/// Fill limit of a containment.
#[must_use]
pub const fn fill_limit(kind: Containment) -> f64 {
    if is_tube(kind) {
        0.33
    } else {
        0.5
    }
}

/// Capacity of one solar cable of `section` among `circuits` in the containment, at its
/// temperature `t` [A] and the grouping factor; `single_layer`: one layer on a tray.
#[must_use]
pub fn derate(
    kind: Containment,
    section: f64,
    circuits: u32,
    t: f64,
    single_layer: bool,
) -> (f64, f64) {
    match kind {
        Containment::TubeInGround => {
            let kg = ampacity::group_factor(circuits);
            (ampacity::dc_iz(section, DcInstall::Soil, t, 1) * kg, kg)
        }
        Containment::MeshTray => {
            let kg = if single_layer {
                ampacity::tray_group_factor(circuits)
            } else {
                ampacity::group_factor(circuits)
            };
            (ampacity::dc_iz(section, DcInstall::Touching, t, 1) * kg, kg)
        }
        Containment::Tube | Containment::Duct => {
            let kg = ampacity::group_factor(circuits);
            (ampacity::dc_iz_conduit(section, t, 1) * kg, kg)
        }
    }
}

/// A cable to place.
#[derive(Debug, Clone, Copy)]
struct Cable {
    kind: &'static str,
    r: f64,
    circuit: usize,
    section: f64,
}

/// Centres at distance `ra` from A and `rb` from B (0 or 2 points).
fn tangent(a: (f64, f64), ra: f64, b: (f64, f64), rb: f64) -> Vec<(f64, f64)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let d = dx.hypot(dy);
    if d < 1e-9 || d > ra + rb || d < (ra - rb).abs() {
        return Vec::new();
    }
    let l = (ra * ra - rb * rb + d * d) / (2.0 * d);
    let h = (ra * ra - l * l).max(0.0).sqrt();
    let (mx, my) = (a.0 + l * dx / d, a.1 + l * dy / d);
    vec![
        (mx + h * dy / d, my - h * dx / d),
        (mx - h * dy / d, my + h * dx / d),
    ]
}

/// Drops the cables one by one (largest first) to the lowest free spot; `false` when one
/// finds no spot inside (stacked above).
fn pack(
    cables: &[Cable],
    tube_d: Option<f64>,
    tray_w: f64,
    tray_h: f64,
) -> (Vec<PlacedCable>, bool) {
    let mut order: Vec<Cable> = cables.to_vec();
    order.sort_by(|a, b| {
        b.r.total_cmp(&a.r)
            .then(a.circuit.cmp(&b.circuit))
            .then(a.kind.cmp(b.kind))
    });
    let big_r = tube_d.unwrap_or(0.0) / 2.0;
    let eps = 1e-6;
    let mut placed: Vec<PlacedCable> = Vec::new();
    let mut inside = true;
    for c in order {
        let r = c.r;
        let mut cands: Vec<(f64, f64)> = Vec::new();
        if tube_d.is_some() {
            cands.push((0.0, -(big_r - r)));
            for p in &placed {
                cands.extend(tangent((0.0, 0.0), big_r - r, (p.x, p.y), p.r + r));
            }
        } else {
            cands.push((r, r));
            cands.push((tray_w - r, r));
            for p in &placed {
                for wall in [r, tray_w - r] {
                    let dx = (p.x - wall).abs();
                    if dx <= p.r + r {
                        let h = ((p.r + r).powi(2) - dx * dx).sqrt();
                        cands.push((wall, p.y + h));
                        cands.push((wall, p.y - h));
                    }
                }
                let dy = r - p.y;
                if dy.abs() <= p.r + r {
                    let h = ((p.r + r).powi(2) - dy * dy).sqrt();
                    cands.push((p.x + h, r));
                    cands.push((p.x - h, r));
                }
            }
        }
        for (i, p) in placed.iter().enumerate() {
            for q in &placed[i + 1..] {
                if (p.x - q.x).hypot(p.y - q.y) <= p.r + q.r + 2.0 * r {
                    cands.extend(tangent((p.x, p.y), p.r + r, (q.x, q.y), q.r + r));
                }
            }
        }
        let free = |(x, y): (f64, f64)| {
            let within = if tube_d.is_some() {
                x.hypot(y) <= big_r - r + eps
            } else {
                x >= r - eps && x <= tray_w - r + eps && y >= r - eps && y <= tray_h - r + eps
            };
            within
                && placed
                    .iter()
                    .all(|p| (x - p.x).hypot(y - p.y) >= p.r + r - eps)
        };
        let best = cands.into_iter().filter(|c| free(*c)).min_by(|a, b| {
            let ka = (
                (a.1 * 1000.0).round(),
                if tube_d.is_some() { a.0.abs() } else { a.0 },
            );
            let kb = (
                (b.1 * 1000.0).round(),
                if tube_d.is_some() { b.0.abs() } else { b.0 },
            );
            ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
        });
        let (x, y) = best.unwrap_or_else(|| {
            inside = false;
            let top = placed.iter().map(|p| p.y + p.r).fold(0.0, f64::max);
            let base = if tube_d.is_some() { big_r } else { tray_h };
            (
                if tube_d.is_some() { 0.0 } else { r },
                top.max(base) + r + 2.0,
            )
        });
        placed.push(PlacedCable {
            kind: c.kind.to_owned(),
            x,
            y,
            r,
            section_mm2: c.section,
        });
    }
    for p in &mut placed {
        p.x = (p.x * 1000.0).round() / 1000.0;
        p.y = (p.y * 1000.0).round() / 1000.0;
    }
    (placed, inside)
}

/// Whole circuits to the least-filled run, largest first; one earth cable per run.
fn split(circuits: &[(f64, f64)], runs: usize) -> Vec<Vec<Cable>> {
    let mut order: Vec<(usize, f64, f64)> = circuits
        .iter()
        .enumerate()
        .map(|(i, (s, od))| (i, *s, *od))
        .collect();
    order.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut bins: Vec<Vec<Cable>> = vec![Vec::new(); runs];
    let fill = |b: &Vec<Cable>| b.iter().map(|c| c.r * c.r).sum::<f64>();
    for (i, s, od) in order {
        let k = (0..runs)
            .min_by(|a, b| fill(&bins[*a]).total_cmp(&fill(&bins[*b])))
            .unwrap_or(0);
        for kind in ["dc+", "dc-"] {
            bins[k].push(Cable {
                kind,
                r: od / 2.0,
                circuit: i,
                section: s,
            });
        }
    }
    for b in &mut bins {
        b.push(Cable {
            kind: "pe",
            r: EARTH_OD / 2.0,
            circuit: usize::MAX,
            section: 16.0,
        });
    }
    bins
}

/// A container size, its number of runs, the cables per run and the drawn cross-section.
type Choice = (ContainerSize, usize, Vec<Vec<Cable>>, Vec<PlacedCable>);

/// Fits the DC circuits of one inverter (`sections`: one per string) in a containment at
/// temperature `t`, each circuit carrying `i_b`.
#[must_use]
pub fn fit(kind: Containment, sections: &[f64], i_b: f64, t: f64) -> Option<ContainmentFit> {
    if sections.is_empty() {
        return None;
    }
    let circuits: Vec<(f64, f64)> = sections.iter().map(|s| (*s, ampacity::dc_od(*s))).collect();
    let all = sizes(kind);
    let limit = fill_limit(kind);
    let cable_area = |b: &[Cable]| {
        b.iter()
            .map(|c| std::f64::consts::PI * c.r * c.r)
            .sum::<f64>()
    };
    let biggest = all.last().copied()?;
    let tube = is_tube(kind);
    let layout = |s: ContainerSize, b: &[Cable]| {
        if tube {
            pack(b, Some(s.inner_mm), 0.0, 0.0)
        } else {
            pack(b, None, s.outer_mm, s.inner_mm)
        }
    };
    let mut chosen: Option<Choice> = None;
    'runs: for runs in 1..=50usize {
        let bins = split(&circuits, runs);
        if bins
            .iter()
            .any(|b| cable_area(b) > limit * area(kind, biggest) + 1e-9)
        {
            continue;
        }
        let need = bins.iter().map(|b| cable_area(b)).fold(0.0, f64::max);
        for s in &all {
            if need > limit * area(kind, *s) + 1e-9 {
                continue;
            }
            let lays: Vec<(Vec<PlacedCable>, bool)> = bins.iter().map(|b| layout(*s, b)).collect();
            if lays.iter().all(|(_, ok)| *ok) {
                let fullest = (0..bins.len())
                    .max_by(|a, b| cable_area(&bins[*a]).total_cmp(&cable_area(&bins[*b])))
                    .unwrap_or(0);
                let placed = lays[fullest].0.clone();
                chosen = Some((*s, runs, bins, placed));
                break 'runs;
            }
        }
    }
    let (size, runs, bins, placed, fits) = match chosen {
        Some((s, r, b, p)) => (s, r, b, p, true),
        None => {
            let bins = split(&circuits, 1);
            let (p, _) = layout(biggest, &bins[0]);
            (biggest, 1, bins, p, false)
        }
    };
    let fullest = bins
        .iter()
        .max_by(|a, b| cable_area(a).total_cmp(&cable_area(b)))?;
    let n = fullest.iter().filter(|c| c.kind == "dc+").count() as u32;
    let smallest = fullest
        .iter()
        .filter(|c| c.kind == "dc+")
        .map(|c| c.section)
        .fold(f64::INFINITY, f64::min);
    let single_layer =
        !tube && 2.0 * f64::from(n) * ampacity::dc_od(smallest) + EARTH_OD <= size.outer_mm;
    let (i_z, kg) = derate(kind, smallest, n, t, single_layer);
    Some(ContainmentFit {
        kind,
        size,
        runs: runs as u32,
        circuits: n,
        fill_pct: (cable_area(fullest) / area(kind, size) * 1000.0).round() / 10.0,
        fill_limit_pct: limit * 100.0,
        k_group: kg,
        i_z_a: (i_z * 100.0).round() / 100.0,
        i_b_a: (i_b * 100.0).round() / 100.0,
        fits,
        cables: placed,
    })
}

/// The containment of an inverter's AC line: one multi-core cable of `section` (its own
/// containment, AC and DC never share one), the smallest size within the fill limit. The
/// line's current capacity is the AC line's own sizing (NIBT tables): `i_z_a` / `i_b_a`
/// are 0 here.
#[must_use]
pub fn fit_ac(kind: Containment, section: f64) -> Option<ContainmentFit> {
    let cable = [Cable {
        kind: "ac",
        r: ampacity::ac_od(section) / 2.0,
        circuit: 0,
        section,
    }];
    let need = std::f64::consts::PI * cable[0].r * cable[0].r;
    let limit = fill_limit(kind);
    let all = sizes(kind);
    let biggest = all.last().copied()?;
    let lay = |s: ContainerSize| {
        if is_tube(kind) {
            pack(&cable, Some(s.inner_mm), 0.0, 0.0)
        } else {
            pack(&cable, None, s.outer_mm, s.inner_mm)
        }
    };
    let chosen = all
        .iter()
        .copied()
        .filter(|s| need <= limit * area(kind, *s) + 1e-9)
        .find_map(|s| {
            let (placed, ok) = lay(s);
            ok.then_some((s, placed))
        });
    let (size, placed, fits) = match chosen {
        Some((s, p)) => (s, p, true),
        None => (biggest, lay(biggest).0, false),
    };
    Some(ContainmentFit {
        kind,
        size,
        runs: 1,
        circuits: 1,
        fill_pct: (need / area(kind, size) * 1000.0).round() / 10.0,
        fill_limit_pct: limit * 100.0,
        k_group: 1.0,
        i_z_a: 0.0,
        i_b_a: 0.0,
        fits,
        cables: placed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_overlap(f: &ContainmentFit) -> bool {
        f.cables.iter().enumerate().all(|(i, a)| {
            f.cables[i + 1..]
                .iter()
                .all(|b| (a.x - b.x).hypot(a.y - b.y) >= a.r + b.r - 1e-2)
        })
    }

    #[test]
    fn an_ac_line_gets_its_own_tube() {
        // 5G16 (about 20.6 mm): a tube of at least 20.6 / √0.33 ≈ 36 mm inside.
        let f = fit_ac(Containment::Tube, 16.0).unwrap();
        assert!(f.fits && f.runs == 1 && f.cables.len() == 1);
        assert!(
            f.size.inner_mm >= 20.6 / 0.33f64.sqrt() - 1e-6,
            "{:?}",
            f.size
        );
        assert!(f.fill_pct <= 33.0 + 1e-9);
        let smaller = fit_ac(Containment::Tube, 6.0).unwrap();
        assert!(smaller.size.outer_mm <= f.size.outer_mm);
        let tray = fit_ac(Containment::MeshTray, 16.0).unwrap();
        assert!((tray.size.outer_mm - 100.0).abs() < 1e-9);
    }

    // Colleague's cases: 4 circuits of 10 mm² in a buried tube → 50 mm, 28 % fill, I_z
    // 46.15 A; 24 circuits of 6 mm² → 90 mm, I_z 20.14 A.
    #[test]
    fn tube_four_circuits() {
        let f = fit(Containment::TubeInGround, &[10.0; 4], 38.3, 20.0).unwrap();
        assert!((f.size.outer_mm - 50.0).abs() < 1e-9 && f.runs == 1 && f.fits);
        assert!((f.fill_pct - 28.0).abs() < 1.0, "{}", f.fill_pct);
        assert!((f.i_z_a - 46.15).abs() < 0.01, "{}", f.i_z_a);
        assert!(no_overlap(&f));
        let r = f.size.inner_mm / 2.0;
        assert!(f.cables.iter().all(|c| c.x.hypot(c.y) <= r - c.r + 1e-3));
    }

    #[test]
    fn tube_24_circuits() {
        let f = fit(Containment::TubeInGround, &[6.0; 24], 19.2, 20.0).unwrap();
        assert!((f.size.outer_mm - 90.0).abs() < 1e-9, "{}", f.size.outer_mm);
        assert!((f.i_z_a - 20.14).abs() < 0.01, "{}", f.i_z_a);
    }

    #[test]
    fn tray_takes_24_circuits_in_100_mm() {
        let f = fit(Containment::MeshTray, &[6.0; 24], 19.2, 30.0).unwrap();
        assert!((f.size.outer_mm - 100.0).abs() < 1e-9 && f.fits);
        assert!(no_overlap(&f));
        assert!(f
            .cables
            .iter()
            .all(|c| c.x >= c.r - 1e-3 && c.x <= 100.0 - c.r + 1e-3 && c.y + c.r <= 60.0 + 1e-3));
    }

    #[test]
    fn many_circuits_need_large_tube() {
        let f = fit(Containment::Tube, &[6.0; 80], 19.2, 30.0).unwrap();
        assert!(
            (f.size.outer_mm - 160.0).abs() < 1e-9,
            "{}",
            f.size.outer_mm
        );
    }
}
