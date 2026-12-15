//! Lifelines (EN 795 type C rope systems) of the roof faces, drawn from their settings
//! ([`pv_model::Lifeline`]).
//!
//! Swiss frame (OTConst, Suva 44066 « Travaux sur les toits » and 44096 « Anschlageinrichtungen
//! auf Dächern planen »): fall protection from a fall height of 3 m; collective protection
//! (guardrail, parapet high enough) first; within 2 m of a fall edge is the danger zone.
//!
//! - **Flat roof** (tilt under [`FLAT_MAX_DEG`]): the rope runs parallel to every free edge,
//!   `inset_m` inside it; edges with a guardrail or against a wall need none. Where only
//!   some edges are free the rope is open; all free, it closes round the roof.
//! - **Pitched roof**: along each ridge edge, `inset_m` below it (on the ridge by default);
//!   the same ridge seen from the two faces of a gable is drawn once.
//! - **Obstacles** (chimneys, windows, keep-out zones of the outline) closer than
//!   [`CLEARANCE_M`] to the rope: it goes round them on the roof side (away from the edge).
//! - **Posts**: at the ends and corners, and between them at most `max_span_m` apart.

use pv_model::{Lifeline, Project, RoofEdgeKind, RoofFace, RoofFaceId, Vec3};
use serde::Serialize;
use specta::Type;

/// Faces flatter than this are flat roofs [deg].
pub const FLAT_MAX_DEG: f64 = 10.0;
/// Clear distance kept around an obstacle [m].
pub const CLEARANCE_M: f64 = 0.5;
/// Fall height from which Swiss rules ask for fall protection [m] (OTConst).
pub const FALL_HEIGHT_M: f64 = 3.0;

type P2 = [f64; 2];

/// The lifeline of one roof face.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LifelineReport {
    pub face: RoofFaceId,
    /// Rope polylines (world ENU, m; a closed loop repeats its first point).
    pub lines: Vec<Vec<Vec3>>,
    /// Posts (world ENU, m).
    pub posts: Vec<Vec3>,
    /// Rope length [m].
    pub length_m: f64,
    /// Height of the face's lowest edge above the ground [m].
    pub fall_height_m: f64,
    /// Why nothing is drawn: `lifeline.tooSmall` (the roof is narrower than twice the
    /// distance), `lifeline.noRidge`, `lifeline.allProtected` (every edge has a guardrail or
    /// a wall).
    #[specta(optional)]
    pub issue: Option<String>,
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn scale(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn norm(a: P2) -> f64 {
    a[0].hypot(a[1])
}

/// Outline of a face with its edge kinds, counter-clockwise.
fn ring(face: &RoofFace, flat: bool) -> (Vec<P2>, Vec<RoofEdgeKind>) {
    let (mut pts, mut kinds) = face.outline.as_ref().map_or_else(
        || {
            (
                vec![
                    [0.0, 0.0],
                    [face.width_m, 0.0],
                    [face.width_m, face.height_m],
                    [0.0, face.height_m],
                ],
                if flat {
                    vec![RoofEdgeKind::Eave; 4]
                } else {
                    vec![
                        RoofEdgeKind::Eave,
                        RoofEdgeKind::Verge,
                        RoofEdgeKind::Ridge,
                        RoofEdgeKind::Verge,
                    ]
                },
            )
        },
        |o| (o.vertices_uv.clone(), o.edge_kinds.clone()),
    );
    let n = pts.len();
    kinds.resize(n, RoofEdgeKind::Other);
    let area: f64 = (0..n).map(|i| cross(pts[i], pts[(i + 1) % n])).sum();
    if area < 0.0 && n >= 3 {
        // Reversed, edge j joins the old vertices n-1-j and n-2-j: the old edge n-2-j.
        pts.reverse();
        kinds = (0..n).map(|j| kinds[(2 * n - 2 - j) % n]).collect();
    }
    (pts, kinds)
}

/// Unit direction of edge `i` and its inward normal (counter-clockwise ring).
fn edge(pts: &[P2], i: usize) -> Option<(P2, P2)> {
    let d = sub(pts[(i + 1) % pts.len()], pts[i]);
    let l = norm(d);
    (l > 1e-9).then(|| {
        let d = scale(d, 1.0 / l);
        (d, [-d[1], d[0]])
    })
}

/// The ring moved `inset` inwards (vertex `i` between the moved edges `i - 1` and `i`);
/// `None` when it turns inside out (the roof is too small).
fn inset_ring(pts: &[P2], inset: f64) -> Option<Vec<P2>> {
    let n = pts.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = (i + n - 1) % n;
        let (d0, n0) = edge(pts, prev)?;
        let (d1, n1) = edge(pts, i)?;
        let a0 = add(pts[prev], scale(n0, inset));
        let a1 = add(pts[i], scale(n1, inset));
        let den = cross(d0, d1);
        out.push(if den.abs() < 1e-9 {
            a1
        } else {
            add(a0, scale(d0, cross(sub(a1, a0), d1) / den))
        });
    }
    // Every moved edge keeps its direction and the area stays positive.
    let area: f64 = (0..n).map(|i| cross(out[i], out[(i + 1) % n])).sum();
    let kept = (0..n).all(|i| {
        let (d, _) = edge(pts, i).unwrap_or(([1.0, 0.0], [0.0, 1.0]));
        dot(sub(out[(i + 1) % n], out[i]), d) > 1e-6
    });
    (area > 1e-6 && kept).then_some(out)
}

/// Obstacles of the face, as footprints (`(u, v)`).
fn obstacles(face: &RoofFace) -> Vec<Vec<P2>> {
    face.outline
        .as_ref()
        .map(|o| {
            o.obstacles
                .iter()
                .filter(|x| x.footprint_uv.len() >= 3)
                .map(|x| x.footprint_uv.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Segment `a → b` going round the obstacles on the side of `inward`.
fn detour(a: P2, b: P2, inward: P2, obstacles: &[Vec<P2>]) -> Vec<P2> {
    let d = sub(b, a);
    let len = norm(d);
    if len < 1e-9 {
        return vec![a, b];
    }
    let d = scale(d, 1.0 / len);
    // Along / across extents of each obstacle near the segment, with the clearance.
    let mut boxes: Vec<(f64, f64, f64)> = obstacles
        .iter()
        .filter_map(|o| {
            let (mut s0, mut s1, mut t0, mut t1) = (
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            );
            for p in o {
                let q = sub(*p, a);
                s0 = s0.min(dot(q, d));
                s1 = s1.max(dot(q, d));
                t0 = t0.min(dot(q, inward));
                t1 = t1.max(dot(q, inward));
            }
            let (s0, s1) = (s0 - CLEARANCE_M, s1 + CLEARANCE_M);
            let (t0, t1) = (t0 - CLEARANCE_M, t1 + CLEARANCE_M);
            (t0 < 0.0 && t1 > 0.0 && s1 > 0.0 && s0 < len).then_some((s0.max(0.0), s1.min(len), t1))
        })
        .collect();
    boxes.sort_by(|x, y| x.0.total_cmp(&y.0));
    // Overlapping boxes are one detour, as far in as the deepest.
    let mut merged: Vec<(f64, f64, f64)> = Vec::new();
    for b in boxes {
        match merged.last_mut() {
            Some(m) if b.0 <= m.1 => {
                m.1 = m.1.max(b.1);
                m.2 = m.2.max(b.2);
            }
            _ => merged.push(b),
        }
    }
    let at = |s: f64, t: f64| add(add(a, scale(d, s)), scale(inward, t));
    let mut out = vec![a];
    for (s0, s1, t) in merged {
        out.extend([at(s0, 0.0), at(s0, t), at(s1, t), at(s1, 0.0)]);
    }
    out.push(b);
    out.dedup_by(|x, y| norm(sub(*x, *y)) < 1e-6);
    out
}

/// Rope polylines of a face in its `(u, v)`, or the reason there are none.
///
/// # Errors
/// The issue key (see [`LifelineReport::issue`]).
pub fn lines_uv(face: &RoofFace, settings: &Lifeline) -> Result<Vec<Vec<P2>>, String> {
    let flat = face.tilt_deg.abs() < FLAT_MAX_DEG;
    let (pts, kinds) = ring(face, flat);
    let n = pts.len();
    if n < 3 {
        return Err("lifeline.tooSmall".into());
    }
    let obstacles = obstacles(face);
    let route = |line: &[P2], inward: &[P2]| -> Vec<P2> {
        let mut out: Vec<P2> = vec![line[0]];
        for (w, n) in line.windows(2).zip(inward) {
            out.extend(detour(w[0], w[1], *n, &obstacles).into_iter().skip(1));
        }
        out
    };
    if flat {
        let free: Vec<bool> = kinds
            .iter()
            .map(|k| !matches!(k, RoofEdgeKind::Guardrail | RoofEdgeKind::Abutment))
            .collect();
        if free.iter().all(|f| !f) {
            return Err("lifeline.allProtected".into());
        }
        let inner = inset_ring(&pts, settings.inset_m).ok_or("lifeline.tooSmall")?;
        let normal = |i: usize| edge(&pts, i).map_or([0.0, 1.0], |(_, n)| n);
        if free.iter().all(|f| *f) {
            let mut line: Vec<P2> = inner.clone();
            line.push(inner[0]);
            let inward: Vec<P2> = (0..n).map(normal).collect();
            return Ok(vec![route(&line, &inward)]);
        }
        // Runs of free edges, starting after a protected one.
        let start = (0..n).find(|i| !free[*i]).unwrap_or(0);
        let mut lines = Vec::new();
        let mut current: Option<(Vec<P2>, Vec<P2>)> = None;
        for k in 1..=n {
            let i = (start + k) % n;
            if free[i] {
                let (line, inward) = current.get_or_insert_with(|| (vec![inner[i]], Vec::new()));
                line.push(inner[(i + 1) % n]);
                inward.push(normal(i));
            } else if let Some((line, inward)) = current.take() {
                lines.push(route(&line, &inward));
            }
        }
        if let Some((line, inward)) = current.take() {
            lines.push(route(&line, &inward));
        }
        return Ok(lines);
    }
    let lines: Vec<Vec<P2>> = (0..n)
        .filter(|i| kinds[*i] == RoofEdgeKind::Ridge)
        .filter_map(|i| {
            let (_, inward) = edge(&pts, i)?;
            let a = add(pts[i], scale(inward, settings.inset_m));
            let b = add(pts[(i + 1) % n], scale(inward, settings.inset_m));
            Some(route(&[a, b], &[inward]))
        })
        .collect();
    if lines.is_empty() {
        return Err("lifeline.noRidge".into());
    }
    Ok(lines)
}

/// Posts along a polyline: its vertices, and between them at most `max_span` apart.
#[must_use]
pub fn posts(line: &[P2], max_span: f64) -> Vec<P2> {
    let mut out: Vec<P2> = Vec::new();
    for w in line.windows(2) {
        let l = norm(sub(w[1], w[0]));
        let k = (l / max_span).ceil().max(1.0) as usize;
        for j in 0..k {
            out.push(add(w[0], scale(sub(w[1], w[0]), j as f64 / k as f64)));
        }
    }
    if let Some(last) = line.last() {
        out.push(*last);
    }
    out.dedup_by(|x, y| norm(sub(*x, *y)) < 1e-6);
    if out.len() > 2 && norm(sub(out[0], out[out.len() - 1])) < 1e-6 {
        out.pop();
    }
    out
}

fn same_segment(a: &[Vec3], b: &[Vec3]) -> bool {
    let close =
        |p: Vec3, q: Vec3| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.2 && (p[2] - q[2]).abs() < 0.2;
    match (a, b) {
        ([a0, a1], [b0, b1]) => {
            (close(*a0, *b0) && close(*a1, *b1)) || (close(*a0, *b1) && close(*a1, *b0))
        }
        _ => false,
    }
}

/// The lifeline of every face that has one.
#[must_use]
pub fn lifelines(project: &Project) -> Vec<LifelineReport> {
    let mut out: Vec<LifelineReport> = Vec::new();
    for face in &project.roof_faces {
        let Some(settings) = face.outline.as_ref().and_then(|o| o.lifeline) else {
            continue;
        };
        let ground = project
            .buildings
            .iter()
            .find(|b| b.id == face.building_id)
            .map_or(0.0, |b| b.origin[2]);
        let world = |p: P2| face.uv_to_world(p[0], p[1]);
        let low = {
            let (pts, _) = ring(face, face.tilt_deg.abs() < FLAT_MAX_DEG);
            pts.iter()
                .map(|p| world(*p)[2])
                .fold(f64::INFINITY, f64::min)
        };
        let mut report = LifelineReport {
            face: face.id,
            lines: Vec::new(),
            posts: Vec::new(),
            length_m: 0.0,
            fall_height_m: ((low - ground) * 100.0).round() / 100.0,
            issue: None,
        };
        match lines_uv(face, &settings) {
            Ok(lines) => {
                for line in lines {
                    let w: Vec<Vec3> = line.iter().map(|p| world(*p)).collect();
                    // A ridge already drawn from the other face of the gable.
                    if out
                        .iter()
                        .flat_map(|r| &r.lines)
                        .any(|l| same_segment(l, &w))
                    {
                        continue;
                    }
                    report.length_m += line.windows(2).map(|s| norm(sub(s[1], s[0]))).sum::<f64>();
                    report
                        .posts
                        .extend(posts(&line, settings.max_span_m).into_iter().map(world));
                    report.lines.push(w);
                }
                report.length_m = (report.length_m * 10.0).round() / 10.0;
            }
            Err(key) => report.issue = Some(key),
        }
        out.push(report);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pv_model::{BuildingId, ObstacleKind, RoofObstacle, RoofOutlineSpec};

    fn face(tilt: f64, kinds: Vec<RoofEdgeKind>, obstacles: Vec<RoofObstacle>) -> RoofFace {
        RoofFace {
            id: RoofFaceId::new(),
            building_id: BuildingId::new(),
            name: "F".into(),
            origin: [0.0, 0.0, 8.0],
            tilt_deg: tilt,
            azimuth_deg: 180.0,
            width_m: 20.0,
            height_m: 12.0,
            outline: Some(RoofOutlineSpec {
                vertices_uv: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 12.0], [0.0, 12.0]],
                edge_kinds: kinds,
                obstacles,
                lifeline: Some(Lifeline::proposal(tilt < FLAT_MAX_DEG)),
            }),
            support_grid: None,
            covering: None,
        }
    }

    #[test]
    fn flat_roof_loop_inside_the_free_edges() {
        let f = face(0.0, vec![RoofEdgeKind::Parapet; 4], Vec::new());
        let lines = lines_uv(&f, &Lifeline::proposal(true)).unwrap();
        assert_eq!(
            lines,
            vec![vec![
                [2.5, 2.5],
                [17.5, 2.5],
                [17.5, 9.5],
                [2.5, 9.5],
                [2.5, 2.5]
            ]]
        );
        // 15 m sides: 2 spans of 7.5 m; 7 m sides: one. 4 corners and 2 in between.
        assert_eq!(posts(&lines[0], 7.5).len(), 6);
    }

    #[test]
    fn guardrail_edges_need_no_rope() {
        let f = face(
            0.0,
            vec![
                RoofEdgeKind::Parapet,
                RoofEdgeKind::Guardrail,
                RoofEdgeKind::Guardrail,
                RoofEdgeKind::Guardrail,
            ],
            Vec::new(),
        );
        let lines = lines_uv(&f, &Lifeline::proposal(true)).unwrap();
        assert_eq!(lines, vec![vec![[2.5, 2.5], [17.5, 2.5]]]);
        let all = face(0.0, vec![RoofEdgeKind::Guardrail; 4], Vec::new());
        assert_eq!(
            lines_uv(&all, &Lifeline::proposal(true)),
            Err("lifeline.allProtected".into())
        );
    }

    #[test]
    fn rope_goes_round_an_obstacle_on_the_roof_side() {
        let chimney = RoofObstacle {
            name: "Cheminée".into(),
            kind: ObstacleKind::Chimney,
            footprint_uv: vec![[9.0, 2.0], [11.0, 2.0], [11.0, 3.0], [9.0, 3.0]],
            height_m: 1.0,
            clearance_m: None,
        };
        let f = face(
            0.0,
            vec![
                RoofEdgeKind::Parapet,
                RoofEdgeKind::Guardrail,
                RoofEdgeKind::Guardrail,
                RoofEdgeKind::Guardrail,
            ],
            vec![chimney],
        );
        let lines = lines_uv(&f, &Lifeline::proposal(true)).unwrap();
        let close = |a: P2, b: P2| norm(sub(a, b)) < 1e-9;
        let expected = [
            [2.5, 2.5],
            [8.5, 2.5],
            [8.5, 3.5],
            [11.5, 3.5],
            [11.5, 2.5],
            [17.5, 2.5],
        ];
        assert_eq!(lines[0].len(), expected.len(), "{:?}", lines[0]);
        assert!(lines[0].iter().zip(expected).all(|(a, b)| close(*a, b)));
    }

    #[test]
    fn pitched_roof_along_the_ridge_and_too_small_roofs() {
        let f = face(
            30.0,
            vec![
                RoofEdgeKind::Eave,
                RoofEdgeKind::Verge,
                RoofEdgeKind::Ridge,
                RoofEdgeKind::Verge,
            ],
            Vec::new(),
        );
        let lines = lines_uv(&f, &Lifeline::proposal(false)).unwrap();
        assert_eq!(lines, vec![vec![[20.0, 12.0], [0.0, 12.0]]]);
        let flat = face(0.0, vec![RoofEdgeKind::Parapet; 4], Vec::new());
        let wide = Lifeline {
            inset_m: 7.0,
            max_span_m: 7.5,
        };
        assert_eq!(lines_uv(&flat, &wide), Err("lifeline.tooSmall".into()));
    }

    #[test]
    fn clockwise_outlines_keep_their_edge_kinds() {
        let mut f = face(
            0.0,
            vec![
                RoofEdgeKind::Guardrail,
                RoofEdgeKind::Guardrail,
                RoofEdgeKind::Parapet,
                RoofEdgeKind::Guardrail,
            ],
            Vec::new(),
        );
        // Same square, clockwise: edge 2 (top, v = 12) is the only free one.
        if let Some(o) = f.outline.as_mut() {
            o.vertices_uv = vec![[0.0, 12.0], [20.0, 12.0], [20.0, 0.0], [0.0, 0.0]];
            o.edge_kinds = vec![
                RoofEdgeKind::Guardrail,
                RoofEdgeKind::Guardrail,
                RoofEdgeKind::Parapet,
                RoofEdgeKind::Guardrail,
            ];
        }
        let lines = lines_uv(&f, &Lifeline::proposal(true)).unwrap();
        // Clockwise edge 2 joins (20, 0) and (0, 0): the bottom edge.
        assert_eq!(lines, vec![vec![[2.5, 2.5], [17.5, 2.5]]]);
    }
}
