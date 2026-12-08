//! The roof survey's faces ([`crate::roofs`]) measured on a fine surface model, the drone's
//! ([`crate::drone::surface`]): the survey says which faces there are and roughly where,
//! the drone says exactly.
//!
//! - **Planes**: least-squares plane through the cells well inside each face (outliers such
//!   as chimneys and windows dropped); kept when it agrees with the survey's tilt and
//!   orientation, otherwise the survey's plane stays.
//! - **Edges**: an edge shared with a neighbouring face (ridge, hip, valley) becomes the
//!   intersection of the two planes; an outer edge (eave, verge) moves to where the roof
//!   ends on the surface model. Each corner is where its two edges' lines meet.

use crate::roofs::SurveyFace;
use crate::Grid;

/// Cells this close to a face's edge are left out of its plane [m].
const EDGE_MARGIN_M: f64 = 0.4;
/// Largest tilt and orientation gaps from the survey for a measured plane [°].
const MAX_TILT_GAP_DEG: f64 = 8.0;
const MAX_AZIMUTH_GAP_DEG: f64 = 20.0;
/// Largest typical deviation of the surface from a measured plane [m].
const MAX_RMS_M: f64 = 0.08;
/// Edges of two faces closer than this, and about parallel, are shared [m].
const SHARED_M: f64 = 0.75;
/// A surface point within this of a face's plane is on the face [m].
const ON_ROOF_M: f64 = 0.2;
/// How far an outer edge is searched for, inwards and outwards [m].
const SEARCH_IN_M: f64 = 0.6;
const SEARCH_OUT_M: f64 = 1.5;
/// Corners do not move further than this [m].
const MAX_MOVE_M: f64 = 2.0;

/// Plane `z = a·x + b·y + c` in coordinates relative to a reference point.
#[derive(Debug, Clone, Copy)]
struct Plane {
    a: f64,
    b: f64,
    c: f64,
}

impl Plane {
    fn at(&self, p: [f64; 2]) -> f64 {
        self.a * p[0] + self.b * p[1] + self.c
    }

    fn from_survey(f: &SurveyFace, c: f64) -> Self {
        let t = f.tilt_deg.to_radians().tan();
        let (s, co) = f.azimuth_deg.to_radians().sin_cos();
        Self {
            a: -t * s,
            b: -t * co,
            c,
        }
    }

    fn tilt_deg(&self) -> f64 {
        self.a.hypot(self.b).atan().to_degrees()
    }

    fn azimuth_deg(&self) -> f64 {
        (-self.a).atan2(-self.b).to_degrees().rem_euclid(360.0)
    }
}

/// A line in plan: a point and a unit direction.
#[derive(Debug, Clone, Copy)]
struct Line {
    p: [f64; 2],
    t: [f64; 2],
}

impl Line {
    fn through(a: [f64; 2], b: [f64; 2]) -> Option<Self> {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        (l > 1e-9).then(|| Self {
            p: a,
            t: [dx / l, dy / l],
        })
    }

    fn project(&self, q: [f64; 2]) -> [f64; 2] {
        let s = (q[0] - self.p[0]) * self.t[0] + (q[1] - self.p[1]) * self.t[1];
        [self.p[0] + s * self.t[0], self.p[1] + s * self.t[1]]
    }

    fn distance(&self, q: [f64; 2]) -> f64 {
        let r = self.project(q);
        (q[0] - r[0]).hypot(q[1] - r[1])
    }

    /// Where two lines meet; `None` when about parallel.
    fn meet(&self, o: &Self) -> Option<[f64; 2]> {
        let cross = self.t[0] * o.t[1] - self.t[1] * o.t[0];
        if cross.abs() < 0.25 {
            return None;
        }
        let (dx, dy) = (o.p[0] - self.p[0], o.p[1] - self.p[1]);
        let s = (dx * o.t[1] - dy * o.t[0]) / cross;
        Some([self.p[0] + s * self.t[0], self.p[1] + s * self.t[1]])
    }
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

fn signed_area(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

fn segment_distance(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
    let l2 = ex * ex + ey * ey;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * ex + (p[1] - a[1]) * ey) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * ex).hypot(p[1] - a[1] - t * ey)
}

/// Point in polygon, at least `margin` inside every edge.
fn inside_by(poly: &[[f64; 2]], p: [f64; 2], margin: f64) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
        if segment_distance(a, b, p) < margin {
            return false;
        }
    }
    c
}

/// The surface's cells well inside `poly` (relative coordinates, `r` the reference point).
fn cells(grid: &Grid, poly: &[[f64; 2]], r: [f64; 2]) -> (Vec<[f64; 3]>, usize) {
    let (mut w, mut s, mut e, mut n) =
        (f64::INFINITY, f64::INFINITY, -f64::INFINITY, -f64::INFINITY);
    for p in poly {
        w = w.min(p[0]);
        s = s.min(p[1]);
        e = e.max(p[0]);
        n = n.max(p[1]);
    }
    let c0 = (((w + r[0] - grid.west) / grid.cell).floor().max(0.0)) as usize;
    let c1 = (((e + r[0] - grid.west) / grid.cell).ceil().max(0.0) as usize).min(grid.cols);
    let r0 = (((grid.north - n - r[1]) / grid.cell).floor().max(0.0)) as usize;
    let r1 = (((grid.north - s - r[1]) / grid.cell).ceil().max(0.0) as usize).min(grid.rows);
    let mut out = Vec::new();
    let mut total = 0;
    for row in r0..r1 {
        let y = grid.north - (row as f64 + 0.5) * grid.cell - r[1];
        for col in c0..c1 {
            let x = grid.west + (col as f64 + 0.5) * grid.cell - r[0];
            if !inside_by(poly, [x, y], EDGE_MARGIN_M) {
                continue;
            }
            total += 1;
            let v = grid.alt[row * grid.cols + col];
            if v.is_finite() {
                out.push([x, y, f64::from(v)]);
            }
        }
    }
    (out, total)
}

/// What the measure found for one face.
#[derive(Debug, Clone, PartialEq)]
pub struct Refined {
    pub face: SurveyFace,
    /// The plane was measured on the surface (else the survey's tilt and orientation).
    pub measured: bool,
    /// Typical deviation of the surface from the measured plane [m].
    pub rms_m: f64,
}

/// The `faces` of one building measured on `fine` (LV95, altitudes). Faces the surface
/// does not cover come back unchanged.
#[must_use]
pub fn refine(faces: &[SurveyFace], fine: &Grid) -> Vec<Refined> {
    let Some(r) = faces.first().and_then(|f| f.outline.first()).copied() else {
        return Vec::new();
    };
    let rel: Vec<Vec<[f64; 2]>> = faces
        .iter()
        .map(|f| {
            f.outline
                .iter()
                .map(|p| [p[0] - r[0], p[1] - r[1]])
                .collect()
        })
        .collect();

    // Planes.
    let mut planes: Vec<Option<Plane>> = Vec::with_capacity(faces.len());
    let mut measured = vec![false; faces.len()];
    let mut rms = vec![f64::NAN; faces.len()];
    for (i, f) in faces.iter().enumerate() {
        let (mut pts, total) = cells(fine, &rel[i], r);
        if pts.len() < 50 || pts.len() * 2 < total {
            planes.push(None);
            continue;
        }
        let survey = Plane::from_survey(f, 0.0);
        let offset = median(pts.iter().map(|p| p[2] - survey.at([p[0], p[1]])).collect());
        let candidates = pts.len();
        let fit = crate::drone::robust_plane(&mut pts, 0.05).map(|[a, b, c]| Plane { a, b, c });
        let ok = fit.filter(|p| {
            let dev = (pts
                .iter()
                .map(|q| (q[2] - p.at([q[0], q[1]])).powi(2))
                .sum::<f64>()
                / pts.len().max(1) as f64)
                .sqrt();
            rms[i] = dev;
            let flat = f.tilt_deg < 5.0 && p.tilt_deg() < 5.0;
            let az_gap =
                ((p.azimuth_deg() - f.azimuth_deg + 540.0).rem_euclid(360.0) - 180.0).abs();
            pts.len() * 5 >= candidates * 2
                && dev <= MAX_RMS_M
                && (p.tilt_deg() - f.tilt_deg).abs() <= MAX_TILT_GAP_DEG
                && (flat || az_gap <= MAX_AZIMUTH_GAP_DEG)
        });
        measured[i] = ok.is_some();
        planes.push(ok.or_else(|| offset.map(|c| Plane::from_survey(f, c))));
    }

    // Edge lines.
    let mut out = Vec::with_capacity(faces.len());
    for (i, f) in faces.iter().enumerate() {
        let poly = &rel[i];
        let n = poly.len();
        let Some(plane) = planes[i] else {
            out.push(Refined {
                face: f.clone(),
                measured: false,
                rms_m: f64::NAN,
            });
            continue;
        };
        let ccw = signed_area(poly) > 0.0;
        let lines: Vec<Option<Line>> = (0..n)
            .map(|k| {
                let (a, b) = (poly[k], poly[(k + 1) % n]);
                let orig = Line::through(a, b)?;
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                // A neighbour's edge along this one?
                let shared = (0..faces.len())
                    .filter(|&j| j != i)
                    .filter_map(|j| {
                        let q = &rel[j];
                        let m = q.len();
                        (0..m)
                            .filter_map(|l| {
                                let e = Line::through(q[l], q[(l + 1) % m])?;
                                let cross = (orig.t[0] * e.t[1] - orig.t[1] * e.t[0]).abs();
                                let d = segment_distance(q[l], q[(l + 1) % m], mid);
                                (cross < 0.35 && d < SHARED_M).then_some(d)
                            })
                            .min_by(f64::total_cmp)
                            .map(|d| (j, d))
                    })
                    .min_by(|x, y| x.1.total_cmp(&y.1));
                if let Some((j, _)) = shared {
                    return Some(
                        planes[j]
                            .and_then(|o| meet_planes(&plane, &o, &orig, mid))
                            .unwrap_or(orig),
                    );
                }
                Some(outer_edge(fine, r, &plane, &orig, a, b, ccw).unwrap_or(orig))
            })
            .collect();
        let mut moved: Vec<[f64; 2]> = (0..n)
            .map(|k| {
                let v = poly[k];
                let (prev, next) = (lines[(k + n - 1) % n], lines[k]);
                let p = match (prev, next) {
                    (Some(a), Some(b)) => a.meet(&b).unwrap_or_else(|| {
                        let (x, y) = (a.project(v), b.project(v));
                        [(x[0] + y[0]) / 2.0, (x[1] + y[1]) / 2.0]
                    }),
                    (Some(a), None) | (None, Some(a)) => a.project(v),
                    (None, None) => v,
                };
                if (p[0] - v[0]).hypot(p[1] - v[1]) > MAX_MOVE_M {
                    v
                } else {
                    p
                }
            })
            .collect();
        // A new outline that folded or shrank too much: the survey's.
        let (a0, a1) = (signed_area(poly), signed_area(&moved));
        if a0 * a1 <= 0.0 || (a1 / a0) < 0.5 || (a1 / a0) > 2.0 {
            moved = poly.clone();
        }
        let mut face = f.clone();
        face.outline = moved.iter().map(|p| [p[0] + r[0], p[1] + r[1]]).collect();
        if measured[i] {
            face.tilt_deg = plane.tilt_deg();
            if !(f.tilt_deg < 5.0 && face.tilt_deg < 5.0) {
                face.azimuth_deg = plane.azimuth_deg();
            }
        }
        face.area_m2 = signed_area(&moved).abs() / face.tilt_deg.to_radians().cos().max(0.05);
        out.push(Refined {
            face,
            measured: measured[i],
            rms_m: rms[i],
        });
    }
    out
}

/// Where two faces' planes meet, as a line in plan, if that is a real fold near the edge.
fn meet_planes(p: &Plane, o: &Plane, orig: &Line, mid: [f64; 2]) -> Option<Line> {
    let (da, db, dc) = (p.a - o.a, p.b - o.b, p.c - o.c);
    let g = da.hypot(db);
    // About the same plane (a face split in two): no fold.
    if g < 0.09 {
        return None;
    }
    let line = Line {
        p: [-dc * da / (g * g), -dc * db / (g * g)],
        t: [-db / g, da / g],
    };
    let cross = (line.t[0] * orig.t[1] - line.t[1] * orig.t[0]).abs();
    (cross < 0.35 && line.distance(mid) < 1.0).then_some(line)
}

/// An outer edge moved to where the roof ends on the surface: the furthest offset
/// along the outward normal at which most of the edge still lies on the plane.
#[allow(clippy::too_many_arguments)]
fn outer_edge(
    fine: &Grid,
    r: [f64; 2],
    plane: &Plane,
    orig: &Line,
    a: [f64; 2],
    b: [f64; 2],
    ccw: bool,
) -> Option<Line> {
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    if len < 1.0 {
        return None;
    }
    let out = if ccw {
        [orig.t[1], -orig.t[0]]
    } else {
        [-orig.t[1], orig.t[0]]
    };
    let samples = ((len / 0.2) as usize).max(5);
    let on_roof = |d: f64| -> Option<f64> {
        let (mut on, mut seen) = (0usize, 0usize);
        for s in 0..samples {
            let f = 0.1 + 0.8 * (s as f64 + 0.5) / samples as f64;
            let p = [
                a[0] + f * (b[0] - a[0]) + d * out[0],
                a[1] + f * (b[1] - a[1]) + d * out[1],
            ];
            if let Some(z) = fine.at(p[0] + r[0], p[1] + r[1]) {
                seen += 1;
                if (z - plane.at(p)).abs() < ON_ROOF_M {
                    on += 1;
                }
            }
        }
        (seen * 2 >= samples).then(|| on as f64 / seen as f64)
    };
    if on_roof(-SEARCH_IN_M)? < 0.6 {
        return None;
    }
    let step = 0.05;
    let mut d = -SEARCH_IN_M;
    while d <= SEARCH_OUT_M {
        if on_roof(d).is_none_or(|f| f < 0.5) {
            let e = d - step / 2.0;
            return Some(Line {
                p: [a[0] + e * out[0], a[1] + e * out[1]],
                t: orig.t,
            });
        }
        d += step;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hipped roof of 13 × 9 m (a 12 × 8 m house with 0.5 m overhangs), 35° on all four
    /// sides, eave at altitude 506. The survey sees the faces on the 12 × 8 m wall line,
    /// with a 1° tilt error and a 4° turn.
    #[test]
    fn measures_a_hipped_roof() {
        let (e0, n0) = (2_600_000.0, 1_200_000.0);
        let t = 35f64.to_radians().tan();
        let (hx, hy) = (6.5, 4.5); // half sizes of the roof
        let z = |x: f64, y: f64| -> f64 {
            if x.abs() > hx || y.abs() > hy {
                return 500.0;
            }
            506.0 + t * (hx - x.abs()).min(hy - y.abs())
        };
        let mut fine = Grid::new(e0 - 15.0, n0 - 15.0, e0 + 15.0, n0 + 15.0, 0.1);
        for row in 0..fine.rows {
            for col in 0..fine.cols {
                let x = fine.west + (col as f64 + 0.5) * 0.1 - e0;
                let y = fine.north - (row as f64 + 0.5) * 0.1 - n0;
                // A chimney on the south face.
                let chimney = (1.0..1.6).contains(&x) && (-3.0..-2.4).contains(&y);
                fine.alt[row * fine.cols + col] =
                    (z(x, y) + if chimney { 1.2 } else { 0.0 }) as f32;
            }
        }
        // The survey: the wall line (6 × 4 half sizes), ridge from (−2, 0) to (2, 0).
        let p = |x: f64, y: f64| [e0 + x, n0 + y];
        let face = |outline: Vec<[f64; 2]>, az: f64| SurveyFace {
            building_id: 1,
            outline,
            tilt_deg: 34.0,
            azimuth_deg: az + 4.0,
            area_m2: 40.0,
        };
        let faces = vec![
            face(
                vec![p(-6.0, -4.0), p(6.0, -4.0), p(2.0, 0.0), p(-2.0, 0.0)],
                180.0,
            ),
            face(vec![p(6.0, -4.0), p(6.0, 4.0), p(2.0, 0.0)], 90.0),
            face(
                vec![p(6.0, 4.0), p(-6.0, 4.0), p(-2.0, 0.0), p(2.0, 0.0)],
                0.0,
            ),
            face(vec![p(-6.0, 4.0), p(-6.0, -4.0), p(-2.0, 0.0)], 270.0),
        ];
        let out = refine(&faces, &fine);
        assert_eq!(out.len(), 4);
        for (k, (o, az)) in out.iter().zip([180.0, 90.0, 0.0, 270.0]).enumerate() {
            assert!(o.measured, "face {k}");
            assert!(
                (o.face.tilt_deg - 35.0).abs() < 0.3,
                "tilt {k}: {}",
                o.face.tilt_deg
            );
            let gap = ((o.face.azimuth_deg - az + 540.0) % 360.0 - 180.0).abs();
            assert!(gap < 0.5, "azimuth {k}: {}", o.face.azimuth_deg);
        }
        // The south face: eave on the overhang (y = −4.5), ridge ends at the hips' apexes
        // (x = ±(6.5 − 4.5) = ±2, y = 0), eave corners at (±6.5, −4.5).
        let south = &out[0].face.outline;
        let near =
            |q: [f64; 2], x: f64, y: f64, tol: f64| (q[0] - e0 - x).hypot(q[1] - n0 - y) < tol;
        assert!(near(south[0], -6.5, -4.5, 0.15), "{:?}", south[0]);
        assert!(near(south[1], 6.5, -4.5, 0.15), "{:?}", south[1]);
        assert!(near(south[2], 2.0, 0.0, 0.15), "{:?}", south[2]);
        assert!(near(south[3], -2.0, 0.0, 0.15), "{:?}", south[3]);
        let east = &out[1].face.outline;
        assert!(
            near(east[0], 6.5, -4.5, 0.15) && near(east[1], 6.5, 4.5, 0.15),
            "{east:?}"
        );
    }

    #[test]
    fn leaves_uncovered_faces_alone() {
        let fine = Grid::new(0.0, 0.0, 10.0, 10.0, 0.1);
        let f = SurveyFace {
            building_id: 1,
            outline: vec![[2.0, 2.0], [8.0, 2.0], [8.0, 6.0], [2.0, 6.0]],
            tilt_deg: 30.0,
            azimuth_deg: 180.0,
            area_m2: 27.7,
        };
        let out = refine(std::slice::from_ref(&f), &fine);
        assert!(!out[0].measured);
        assert_eq!(out[0].face, f);
    }
}
