//! A building's roof faces from the drone's fine surface model alone, for a building the
//! roof survey ([`crate::roofs`]) does not know (a new one): the building is what stands
//! above the terrain at the chosen point, its faces the planes found on it by region
//! growing. The faces come out as the survey's would ([`SurveyFace`]), then are measured
//! like them ([`crate::refine`]).

use std::collections::VecDeque;

use crate::roofs::SurveyFace;
use crate::Grid;

/// What stands this high above the terrain is a building [m].
const MIN_HEIGHT_M: f64 = 2.5;
/// The chosen point may miss the building by this much [m].
const REACH_M: f64 = 5.0;
/// Half side of the window a cell's slope is measured on [cells].
const NORMAL_HALF: i64 = 2;
/// Cells whose window deviates more than this from a plane are not seeds [m].
const SEED_RMS_M: f64 = 0.04;
/// A cell joins a face within this of its plane [m] and this turn of its slope [°].
const JOIN_M: f64 = 0.1;
const JOIN_DEG: f64 = 12.0;
/// Least area of a face (in plan) [m²]: smaller planes are gutters, dormer cheeks.
const MIN_FACE_M2: f64 = 4.0;
/// Simplification of the faces' outlines [m] (the refinement then straightens them).
const SIMPLIFY_M: f64 = 0.35;
/// Steeper planes are walls, not roof faces [°].
const MAX_TILT_DEG: f64 = 70.0;
/// Largest building [m²] (cells visited).
const MAX_BUILDING_M2: f64 = 5000.0;

fn fit(pts: &[[f64; 3]]) -> Option<([f64; 3], f64)> {
    let n = pts.len() as f64;
    if pts.len() < 6 {
        return None;
    }
    let (mx, my) = (
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    );
    let (mut sxx, mut sxy, mut syy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in pts {
        let (x, y) = (p[0] - mx, p[1] - my);
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
        sxz += x * p[2];
        syz += y * p[2];
        sz += p[2];
    }
    let det = sxx * syy - sxy * sxy;
    if det.abs() < 1e-12 {
        return None;
    }
    let a = (sxz * syy - syz * sxy) / det;
    let b = (syz * sxx - sxz * sxy) / det;
    let c = sz / n - a * mx - b * my;
    let rms = (pts
        .iter()
        .map(|p| (p[2] - (a * p[0] + b * p[1] + c)).powi(2))
        .sum::<f64>()
        / n)
        .sqrt();
    Some(([a, b, c], rms))
}

fn angle_deg(p: [f64; 3], q: [f64; 3]) -> f64 {
    let n1 = [-p[0], -p[1], 1.0];
    let n2 = [-q[0], -q[1], 1.0];
    let dot = n1[0] * n2[0] + n1[1] * n2[1] + 1.0;
    let l =
        (n1[0].powi(2) + n1[1].powi(2) + 1.0).sqrt() * (n2[0].powi(2) + n2[1].powi(2) + 1.0).sqrt();
    (dot / l).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The roof faces of the building standing at LV95 `at`, on `fine` (altitudes), with
/// `ground` the terrain model (altitudes). Coordinates of the faces in LV95; empty when
/// nothing stands there.
#[must_use]
pub fn faces_at(fine: &Grid, ground: &Grid, at: [f64; 2]) -> Vec<SurveyFace> {
    let (cols, rows, cell) = (fine.cols, fine.rows, fine.cell);
    let centre = |i: usize| {
        [
            fine.west + ((i % cols) as f64 + 0.5) * cell,
            fine.north - ((i / cols) as f64 + 0.5) * cell,
        ]
    };
    let height = |i: usize| -> Option<f64> {
        let z = fine.alt[i];
        if !z.is_finite() {
            return None;
        }
        let p = centre(i);
        Some(f64::from(z) - ground.at(p[0], p[1])?)
    };
    let tall = |i: usize| height(i).is_some_and(|h| h > MIN_HEIGHT_M);
    // The building: the tall cells connected to the one nearest the point.
    let reach = (REACH_M / cell).ceil() as i64;
    let (c0, r0) = (
        ((at[0] - fine.west) / cell).floor() as i64,
        ((fine.north - at[1]) / cell).floor() as i64,
    );
    let mut start = None;
    let mut best = f64::INFINITY;
    for dr in -reach..=reach {
        for dc in -reach..=reach {
            let (r, c) = (r0 + dr, c0 + dc);
            if r < 0 || c < 0 || r >= rows as i64 || c >= cols as i64 {
                continue;
            }
            let i = r as usize * cols + c as usize;
            let d = (dr * dr + dc * dc) as f64;
            if d < best && tall(i) {
                best = d;
                start = Some(i);
            }
        }
    }
    let Some(start) = start else {
        return Vec::new();
    };
    let max_cells = (MAX_BUILDING_M2 / (cell * cell)) as usize;
    let mut building = vec![false; cols * rows];
    building[start] = true;
    let mut queue = VecDeque::from([start]);
    let mut count = 1;
    let neighbours = |i: usize| {
        let (r, c) = ((i / cols) as i64, (i % cols) as i64);
        [(r - 1, c), (r + 1, c), (r, c - 1), (r, c + 1)]
            .into_iter()
            .filter(move |&(r, c)| r >= 0 && c >= 0 && r < rows as i64 && c < cols as i64)
            .map(move |(r, c)| r as usize * cols + c as usize)
    };
    while let Some(i) = queue.pop_front() {
        for j in neighbours(i) {
            if !building[j] && tall(j) {
                building[j] = true;
                count += 1;
                if count > max_cells {
                    return Vec::new();
                }
                queue.push_back(j);
            }
        }
    }
    let point = |i: usize| {
        let p = centre(i);
        [p[0] - at[0], p[1] - at[1], f64::from(fine.alt[i])]
    };
    // Each cell's plane on its window.
    let local: Vec<Option<([f64; 3], f64)>> = (0..cols * rows)
        .map(|i| {
            if !building[i] {
                return None;
            }
            let (r, c) = ((i / cols) as i64, (i % cols) as i64);
            let mut pts = Vec::with_capacity(25);
            for dr in -NORMAL_HALF..=NORMAL_HALF {
                for dc in -NORMAL_HALF..=NORMAL_HALF {
                    let (rr, cc) = (r + dr, c + dc);
                    if rr < 0 || cc < 0 || rr >= rows as i64 || cc >= cols as i64 {
                        continue;
                    }
                    let j = rr as usize * cols + cc as usize;
                    if building[j] {
                        pts.push(point(j));
                    }
                }
            }
            fit(&pts)
        })
        .collect();
    // Region growing from the flattest seeds.
    let mut seeds: Vec<usize> = (0..cols * rows)
        .filter(|&i| local[i].is_some_and(|(_, rms)| rms < SEED_RMS_M))
        .collect();
    seeds.sort_by(|&i, &j| {
        let r = |k: usize| local[k].map_or(f64::INFINITY, |l| l.1);
        r(i).total_cmp(&r(j))
    });
    let mut owner = vec![usize::MAX; cols * rows];
    let mut regions: Vec<(Vec<usize>, [f64; 3])> = Vec::new();
    let min_cells = (MIN_FACE_M2 / (cell * cell)) as usize;
    for &seed in &seeds {
        if owner[seed] != usize::MAX {
            continue;
        }
        let Some((mut plane, _)) = local[seed] else {
            continue;
        };
        let id = regions.len();
        let mut members = vec![seed];
        owner[seed] = id;
        let mut queue = VecDeque::from([seed]);
        let mut refit_at = 50;
        while let Some(i) = queue.pop_front() {
            for j in neighbours(i) {
                if owner[j] != usize::MAX || !building[j] {
                    continue;
                }
                let p = point(j);
                let on = (p[2] - (plane[0] * p[0] + plane[1] * p[1] + plane[2])).abs() < JOIN_M;
                let turn = local[j].is_none_or(|(l, _)| angle_deg(l, plane) < JOIN_DEG);
                if on && turn {
                    owner[j] = id;
                    members.push(j);
                    queue.push_back(j);
                }
            }
            if members.len() >= refit_at {
                let pts: Vec<[f64; 3]> = members.iter().map(|&k| point(k)).collect();
                if let Some((p, _)) = fit(&pts) {
                    plane = p;
                }
                refit_at *= 2;
            }
        }
        if members.len() < min_cells {
            // Too small to be a face: its cells stay free for a larger neighbour, but do
            // not seed again.
            for &k in &members {
                owner[k] = usize::MAX - 1;
            }
            continue;
        }
        regions.push((members, plane));
    }
    // Each region: its outline and plane.
    let mut out = Vec::new();
    for (members, _) in &regions {
        let pts: Vec<[f64; 3]> = members.iter().map(|&k| point(k)).collect();
        let Some(([a, b, _], _)) = fit(&pts) else {
            continue;
        };
        let tilt = a.hypot(b).atan().to_degrees();
        if tilt > MAX_TILT_DEG {
            continue;
        }
        // The region's mask on its bounding box, row 0 at the south.
        let (mut rmin, mut rmax, mut cmin, mut cmax) = (usize::MAX, 0, usize::MAX, 0);
        for &k in members {
            rmin = rmin.min(k / cols);
            rmax = rmax.max(k / cols);
            cmin = cmin.min(k % cols);
            cmax = cmax.max(k % cols);
        }
        let (w, h) = (cmax - cmin + 3, rmax - rmin + 3);
        let mut mask = vec![false; w * h];
        for &k in members {
            let (r, c) = (k / cols, k % cols);
            mask[(rmax + 1 - r) * w + (c - cmin + 1)] = true;
        }
        let origin = [
            fine.west + (cmin as f64 - 1.0) * cell,
            fine.north - (rmax as f64 + 2.0) * cell,
        ];
        let Some(outline) = crate::outline::trace(&mask, w, h, origin, cell, 0.3, SIMPLIFY_M)
        else {
            continue;
        };
        let azimuth = if tilt < 1.0 {
            180.0
        } else {
            (-a).atan2(-b).to_degrees().rem_euclid(360.0)
        };
        let area = members.len() as f64 * cell * cell / tilt.to_radians().cos();
        out.push(SurveyFace {
            building_id: 0,
            outline,
            tilt_deg: tilt,
            azimuth_deg: azimuth,
            area_m2: area,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hipped house (13 × 9 m roof, 35°, eave at 6 m) next to a 1 m garden wall, on
    /// flat ground at 500 m.
    #[test]
    fn finds_the_faces_of_a_hipped_roof() {
        let (e0, n0) = (2_600_000.0, 1_200_000.0);
        let t = 35f64.to_radians().tan();
        let (hx, hy) = (6.5, 4.5);
        let mut fine = Grid::new(e0 - 15.0, n0 - 15.0, e0 + 15.0, n0 + 15.0, 0.1);
        let ground = {
            let mut g = Grid::new(e0 - 15.0, n0 - 15.0, e0 + 15.0, n0 + 15.0, 0.5);
            g.alt.iter_mut().for_each(|a| *a = 500.0);
            g
        };
        for r in 0..fine.rows {
            for c in 0..fine.cols {
                let x = fine.west + (c as f64 + 0.5) * 0.1 - e0;
                let y = fine.north - (r as f64 + 0.5) * 0.1 - n0;
                let z = if x.abs() <= hx && y.abs() <= hy {
                    506.0 + t * (hx - x.abs()).min(hy - y.abs())
                } else if (9.0..9.3).contains(&x) {
                    501.0
                } else {
                    500.0
                };
                fine.alt[r * fine.cols + c] = z as f32;
            }
        }
        let faces = faces_at(&fine, &ground, [e0 + 1.0, n0 + 1.0]);
        assert_eq!(faces.len(), 4, "{faces:#?}");
        let mut az: Vec<f64> = faces
            .iter()
            .map(|f| f.azimuth_deg.round() % 360.0)
            .collect();
        az.sort_by(f64::total_cmp);
        assert_eq!(az, vec![0.0, 90.0, 180.0, 270.0]);
        for f in &faces {
            assert!((f.tilt_deg - 35.0).abs() < 1.0, "{}", f.tilt_deg);
        }
        // Measured like the survey's faces: the eave of the south face spans the 13 m.
        let refined = crate::refine::refine(&faces, &fine);
        let south = refined
            .iter()
            .find(|f| f.face.azimuth_deg.round() == 180.0)
            .unwrap();
        assert!(south.measured);
        let xs: Vec<f64> = south.face.outline.iter().map(|p| p[0] - e0).collect();
        let span = xs.iter().copied().fold(f64::MIN, f64::max)
            - xs.iter().copied().fold(f64::MAX, f64::min);
        assert!((span - 13.0).abs() < 0.3, "{span} {:?}", south.face.outline);
        // Nothing at a point of the garden.
        assert!(faces_at(&fine, &ground, [e0 - 12.0, n0 - 12.0]).is_empty());
    }
}
