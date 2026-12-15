//! Cable routes: the path the cables of an inverter follow, drawn by hand
//! ([`pv_model::CableRoute`]) or proposed here.
//!
//! - **DC proposal**: a main route along the edge of the inverter's field that faces the
//!   roof's way out (along the rows of modules, at the line of the strings' end modules),
//!   from the field's end farther from the way out to the point across from it, then to the
//!   outer roof edge (eave, verge,
//!   flat-roof edge: never a ridge, hip, valley or wall) nearest the inverter in plan, down
//!   the wall and to the inverter. Needs the inverter placed.
//! - **AC proposal**: from the inverter to the main board along the axes (east, north, then
//!   down or up). Needs the inverter and the board placed.
//!
//! A string cable joins the route at the route point nearest its end module, then follows
//! the route to its end ([`reach`]).

use std::collections::BTreeMap;

use pv_model::{InverterId, ModuleRef, Project, RoofEdgeKind, RoofFace, RouteKind, Vec3};
use serde::Serialize;
use specta::Type;

use crate::module_sites;

/// Points closer than this are merged [m].
const MERGE_M: f64 = 0.05;

/// The route of one inverter's cables, drawn or proposed.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RouteReport {
    pub inverter: InverterId,
    pub kind: RouteKind,
    /// Polyline (world ENU, m), toward the inverter (DC) or the board (AC).
    pub points: Vec<Vec3>,
    /// Length of the polyline, without reserve [m].
    pub length_m: f64,
    /// Drawn by hand (otherwise proposed).
    pub drawn: bool,
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dist(a: Vec3, b: Vec3) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Length of a polyline [m].
#[must_use]
pub fn length(points: &[Vec3]) -> f64 {
    points.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// How a cable from `q` joins the route `points`: its distance to the route and the length
/// it then follows along the route to the route's end [m].
#[must_use]
pub fn reach(points: &[Vec3], q: Vec3) -> (f64, f64) {
    let Some(last) = points.last() else {
        return (0.0, 0.0);
    };
    if points.len() == 1 {
        return (dist(q, *last), 0.0);
    }
    let mut after = vec![0.0; points.len()];
    for i in (0..points.len() - 1).rev() {
        after[i] = after[i + 1] + dist(points[i], points[i + 1]);
    }
    let mut best = (f64::INFINITY, 0.0);
    for i in 0..points.len() - 1 {
        let (a, b) = (points[i], points[i + 1]);
        let ab = sub(b, a);
        let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
        let t = if l2 > 0.0 {
            let aq = sub(q, a);
            ((aq[0] * ab[0] + aq[1] * ab[1] + aq[2] * ab[2]) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let c = [a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]];
        let d = dist(q, c);
        let along = dist(c, b) + after[i + 1];
        if d < best.0 - 1e-9 {
            best = (d, along);
        }
    }
    best
}

fn merged(points: Vec<Vec3>) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::with_capacity(points.len());
    for p in points {
        if out.last().is_none_or(|q| dist(*q, p) > MERGE_M) {
            out.push(p);
        }
    }
    out
}

/// Outline of a roof face in its `(u, v)` with the kind of each edge (edge `i` joins
/// vertices `i` and `i + 1`).
fn ring(face: &RoofFace) -> (Vec<[f64; 2]>, Vec<RoofEdgeKind>) {
    face.outline.as_ref().map_or_else(
        || {
            let flat = face.tilt_deg.abs() < 1.0;
            (
                vec![
                    [0.0, 0.0],
                    [face.width_m, 0.0],
                    [face.width_m, face.height_m],
                    [0.0, face.height_m],
                ],
                vec![
                    RoofEdgeKind::Eave,
                    RoofEdgeKind::Verge,
                    if flat {
                        RoofEdgeKind::Eave
                    } else {
                        RoofEdgeKind::Ridge
                    },
                    RoofEdgeKind::Verge,
                ],
            )
        },
        |o| (o.vertices_uv.clone(), o.edge_kinds.clone()),
    )
}

/// Where cables can leave a roof face: an outer edge (not a ridge, hip, valley or wall).
fn is_exit(kind: RoofEdgeKind) -> bool {
    !matches!(
        kind,
        RoofEdgeKind::Ridge | RoofEdgeKind::Hip | RoofEdgeKind::Valley | RoofEdgeKind::Abutment
    )
}

/// Where on the face's outer edges the cables leave for `target`, in the face's `(u, v)`:
/// the shortest way there, across in plan and down the wall.
fn exit_point(face: &RoofFace, target: Vec3) -> Option<[f64; 2]> {
    const STEPS: u32 = 40;
    let (ring, kinds) = ring(face);
    let n = ring.len();
    let mut best: Option<(f64, [f64; 2])> = None;
    for i in 0..n {
        if !kinds.get(i).copied().is_none_or(is_exit) {
            continue;
        }
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        for k in 0..=STEPS {
            let t = f64::from(k) / f64::from(STEPS);
            let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
            let w = face.uv_to_world(p[0], p[1]);
            let cost = (target[0] - w[0]).hypot(target[1] - w[1]) + (w[2] - target[2]).abs();
            if best.is_none_or(|(c, _)| cost < c - 1e-9) {
                best = Some((cost, p));
            }
        }
    }
    best.map(|(_, c)| c)
}

/// The proposed DC route of `inverter` (see the module notes); `None` when the inverter is
/// not placed or has no string on a roof.
#[must_use]
pub fn propose_dc(project: &Project, inverter: InverterId) -> Option<Vec<Vec3>> {
    let inv = project.wiring.inverters.iter().find(|i| i.id == inverter)?;
    let target = inv.position?;
    let sites = module_sites(project);
    let position = |m: &ModuleRef| -> Option<Vec3> {
        let module = project.module(sites.get(m)?.id)?;
        project.module_transform(module).map(|(p, _)| p)
    };
    let mut ends: Vec<(ModuleRef, Vec3)> = Vec::new();
    for s in project
        .wiring
        .strings
        .iter()
        .filter(|s| s.inverter == inverter)
    {
        for m in [s.modules.first(), s.modules.last()].into_iter().flatten() {
            if let Some(p) = position(m) {
                ends.push((*m, p));
            }
        }
    }
    // The field: the array that holds most string ends.
    let mut count: BTreeMap<pv_model::ArrayId, usize> = BTreeMap::new();
    for (m, _) in &ends {
        *count.entry(m.array).or_default() += 1;
    }
    let (&array_id, _) = count.iter().max_by_key(|(_, n)| **n)?;
    let array = project.arrays.iter().find(|a| a.id == array_id)?;
    let face = project.roof_face(array.roof_face_id)?;
    let uv = |p: Vec3| -> [f64; 2] {
        let (u, v) = face.world_to_uv(p);
        [u, v]
    };
    // Along the rows: the widest row of the array.
    let mut rows: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    for r in sites.keys().filter(|r| r.array == array_id) {
        let e = rows.entry(r.row).or_insert((r.col, r.col));
        e.0 = e.0.min(r.col);
        e.1 = e.1.max(r.col);
    }
    let axis = rows
        .iter()
        .max_by_key(|(_, (lo, hi))| hi - lo)
        .and_then(|(&row, &(lo, hi))| {
            let a = position(&ModuleRef {
                array: array_id,
                row,
                col: lo,
            })?;
            let b = position(&ModuleRef {
                array: array_id,
                row,
                col: hi,
            })?;
            let (a, b) = (uv(a), uv(b));
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = d[0].hypot(d[1]);
            (l > 1e-6).then(|| [d[0] / l, d[1] / l])
        })
        .unwrap_or([1.0, 0.0]);
    let across = [-axis[1], axis[0]];
    let along = |p: [f64; 2]| p[0] * axis[0] + p[1] * axis[1];
    let side = |p: [f64; 2]| p[0] * across[0] + p[1] * across[1];
    let on_face: Vec<[f64; 2]> = ends
        .iter()
        .filter(|(m, _)| m.array == array_id)
        .map(|(_, p)| uv(*p))
        .collect();
    let fold = |f: &dyn Fn([f64; 2]) -> f64| {
        on_face
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(f(*p)), hi.max(f(*p)))
            })
    };
    let (s_lo, s_hi) = fold(&along);
    let (t_lo, t_hi) = fold(&side);
    // Leaves the roof by its outer edge nearest the inverter; the main route runs along the
    // field's edge on that side.
    let exit = exit_point(face, target)?;
    let (si, ti) = (along(exit), side(exit));
    let t_line = if (ti - t_lo).abs() <= (ti - t_hi).abs() {
        t_lo
    } else {
        t_hi
    };
    // From the field's end farther from the way out to the point across from it (the
    // strings beyond join it there).
    let s_near = si.clamp(s_lo, s_hi);
    let s_far = if (si - s_lo).abs() >= (si - s_hi).abs() {
        s_lo
    } else {
        s_hi
    };
    let at =
        |s: f64, t: f64| -> [f64; 2] { [s * axis[0] + t * across[0], s * axis[1] + t * across[1]] };
    let world = |p: [f64; 2]| face.uv_to_world(p[0], p[1]);
    let exit_w = world(exit);
    Some(merged(vec![
        world(at(s_far, t_line)),
        world(at(s_near, t_line)),
        exit_w,
        [exit_w[0], exit_w[1], target[2]],
        target,
    ]))
}

/// The proposed AC route of `inverter`: to the board along the axes; `None` when the
/// inverter or the board is not placed.
#[must_use]
pub fn propose_ac(project: &Project, inverter: InverterId) -> Option<Vec<Vec3>> {
    let p = project
        .wiring
        .inverters
        .iter()
        .find(|i| i.id == inverter)?
        .position?;
    let b = project.wiring.cabling.board_position?;
    Some(merged(vec![p, [b[0], p[1], p[2]], [b[0], b[1], p[2]], b]))
}

/// The route of `kind` of `inverter`: drawn, else proposed.
#[must_use]
pub fn route(project: &Project, inverter: InverterId, kind: RouteKind) -> Option<RouteReport> {
    let (points, drawn) = match project.wiring.route(inverter, kind) {
        Some(r) => (r.points.clone(), true),
        None => (
            match kind {
                RouteKind::Dc => propose_dc(project, inverter),
                RouteKind::Ac => propose_ac(project, inverter),
            }?,
            false,
        ),
    };
    (points.len() >= 2).then(|| RouteReport {
        inverter,
        kind,
        length_m: (length(&points) * 100.0).round() / 100.0,
        points,
        drawn,
    })
}

/// Every route of the project, drawn or proposed, per inverter: DC then AC.
#[must_use]
pub fn routes(project: &Project) -> Vec<RouteReport> {
    project
        .wiring
        .inverters
        .iter()
        .flat_map(|i| [RouteKind::Dc, RouteKind::Ac].map(|k| route(project, i.id, k)))
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reach_joins_the_nearest_segment() {
        let route = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 5.0, 0.0]];
        let (d, along) = reach(&route, [3.0, 2.0, 0.0]);
        assert!((d - 2.0).abs() < 1e-12 && (along - 12.0).abs() < 1e-12);
        let (d, along) = reach(&route, [12.0, 4.0, 0.0]);
        assert!((d - 2.0).abs() < 1e-12 && (along - 1.0).abs() < 1e-12);
        assert!((length(&route) - 15.0).abs() < 1e-12);
    }

    #[test]
    fn cables_leave_a_pitched_roof_by_its_eave_or_verge() {
        let face = RoofFace {
            id: pv_model::RoofFaceId::new(),
            building_id: pv_model::BuildingId::new(),
            name: "S".into(),
            origin: [0.0, 0.0, 6.0],
            tilt_deg: 30.0,
            azimuth_deg: 180.0,
            width_m: 10.0,
            height_m: 6.0,
            outline: None,
            support_grid: None,
            covering: None,
        };
        // The inverter under the ridge, in the middle: out by the eave (v = 0), not the
        // ridge.
        let ridge = face.uv_to_world(5.0, 6.0);
        let at = exit_point(&face, [ridge[0], ridge[1], 0.0]).unwrap();
        assert!(at[1].abs() < 1e-9 && (at[0] - 5.0).abs() < 1e-9, "{at:?}");
        // Beside the house, east: out by the verge on that side.
        let east = face.uv_to_world(14.0, 3.0);
        let at = exit_point(&face, [east[0], east[1], 0.0]).unwrap();
        assert!((at[0] - 10.0).abs() < 1e-9 && at[1] < 3.0, "{at:?}");
    }
}
