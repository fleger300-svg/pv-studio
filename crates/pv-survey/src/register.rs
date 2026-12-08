//! Registration of a surface model in the project frame (PV*SOL's, imported) on swisstopo's:
//! the horizontal shift that best lines up the two, so a project whose location is not
//! exactly where its scene stands (PV*SOL's scene origin is its map section's, not the
//! address) can be placed in Swiss coordinates.
//!
//! The score is the correlation of the heights **above their neighbourhood** (each height
//! minus the mean over [`BOX_M`]): buildings and trees line up, the slope of the terrain and
//! a vertical offset do not count.

use pv_model::{GeoLocation, Surroundings};

use crate::Grid;

/// Side of the neighbourhood removed from the heights [m].
pub const BOX_M: f64 = 20.0;
/// Least correlation for a registration to be trusted.
pub const MIN_SCORE: f64 = 0.6;

/// A shift of the project frame in LV95 [m] and its score.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Registration {
    pub east_m: f64,
    pub north_m: f64,
    pub score: f64,
    /// Altitude of the reference's `z = 0` [m]: the median gap between the two surfaces.
    pub zero_m: f64,
}

/// `v` (rows × cols, NaN unknown) minus its mean over a `2 × half + 1` square of known
/// values; NaN stays NaN.
fn high_pass(v: &[f64], cols: usize, rows: usize, half: usize) -> Vec<f64> {
    let w = cols + 1;
    let mut sum = vec![0.0f64; w * (rows + 1)];
    let mut cnt = vec![0u32; w * (rows + 1)];
    for r in 0..rows {
        for c in 0..cols {
            let x = v[r * cols + c];
            let (a, k) = if x.is_finite() { (x, 1) } else { (0.0, 0) };
            let i = (r + 1) * w + c + 1;
            sum[i] = a + sum[i - 1] + sum[i - w] - sum[i - w - 1];
            cnt[i] = k + cnt[i - 1] + cnt[i - w] - cnt[i - w - 1];
        }
    }
    let mut out = vec![f64::NAN; v.len()];
    for r in 0..rows {
        let (r0, r1) = (r.saturating_sub(half), (r + half + 1).min(rows));
        for c in 0..cols {
            let x = v[r * cols + c];
            if !x.is_finite() {
                continue;
            }
            let (c0, c1) = (c.saturating_sub(half), (c + half + 1).min(cols));
            let s = sum[r1 * w + c1] - sum[r0 * w + c1] - sum[r1 * w + c0] + sum[r0 * w + c0];
            let k = cnt[r1 * w + c1] + cnt[r0 * w + c0] - cnt[r0 * w + c1] - cnt[r1 * w + c0];
            out[r * cols + c] = x - s / f64::from(k.max(1));
        }
    }
    out
}

/// The register-ready values of the reference at its kept cells (one every `every` m):
/// project-frame centre and high-passed height.
fn reference_points(s: &Surroundings, every: f64) -> Vec<([f64; 2], f64)> {
    let (cols, rows) = (s.cols as usize, s.rows as usize);
    let v: Vec<f64> = s
        .heights_cm
        .iter()
        .map(|&h| {
            if h == Surroundings::CUT {
                f64::NAN
            } else {
                f64::from(h) / 100.0
            }
        })
        .collect();
    let half = (BOX_M / 2.0 / s.cell_m).round() as usize;
    let hp = high_pass(&v, cols, rows, half);
    let k = (every / s.cell_m).round().max(1.0) as usize;
    let mut out = Vec::new();
    for r in (0..rows).step_by(k) {
        for c in (0..cols).step_by(k) {
            let x = hp[r * cols + c];
            if x.is_finite() {
                out.push((
                    [
                        s.origin_east_m + (c as f64 + 0.5) * s.cell_m,
                        s.origin_north_m - (r as f64 + 0.5) * s.cell_m,
                    ],
                    x,
                ));
            }
        }
    }
    out
}

fn score(pts: &[([f64; 2], f64)], g: &Grid, hp: &[f64], origin: [f64; 2]) -> f64 {
    let (mut n, mut sa, mut sb, mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, a) in pts {
        let c = ((origin[0] + p[0] - g.west) / g.cell).floor();
        let r = ((g.north - origin[1] - p[1]) / g.cell).floor();
        if c < 0.0 || r < 0.0 || c as usize >= g.cols || r as usize >= g.rows {
            continue;
        }
        let b = hp[r as usize * g.cols + c as usize];
        if !b.is_finite() {
            continue;
        }
        n += 1.0;
        sa += a;
        sb += b;
        sab += a * b;
        saa += a * a;
        sbb += b * b;
    }
    if n < 200.0 {
        return -1.0;
    }
    let cov = sab - sa * sb / n;
    let va = saa - sa * sa / n;
    let vb = sbb - sb * sb / n;
    if va <= 0.0 || vb <= 0.0 {
        return -1.0;
    }
    cov / (va * vb).sqrt()
}

/// The shift (within `reach_m`) that lines `reference` (project frame around `loc`) up with
/// `grid` (LV95, covering the reference's square widened by `reach_m`); `None` when no
/// shift scores [`MIN_SCORE`].
#[must_use]
pub fn register(
    reference: &Surroundings,
    grid: &Grid,
    loc: &GeoLocation,
    reach_m: f64,
) -> Option<Registration> {
    let v: Vec<f64> = grid.alt.iter().map(|&x| f64::from(x)).collect();
    let hp = high_pass(
        &v,
        grid.cols,
        grid.rows,
        (BOX_M / 2.0 / grid.cell).round() as usize,
    );
    let coarse = reference_points(reference, 4.0);
    let fine = reference_points(reference, 1.0);
    let at = |pts: &[([f64; 2], f64)], dx: f64, dy: f64| {
        score(pts, grid, &hp, [loc.east_m + dx, loc.north_m + dy])
    };
    let mut best = (f64::NEG_INFINITY, 0.0, 0.0);
    let n = (reach_m / 2.0).floor() as i32;
    for j in -n..=n {
        for i in -n..=n {
            let (dx, dy) = (f64::from(i) * 2.0, f64::from(j) * 2.0);
            let s = at(&coarse, dx, dy);
            if s > best.0 {
                best = (s, dx, dy);
            }
        }
    }
    let (_, x0, y0) = best;
    let mut best = (at(&fine, x0, y0), x0, y0);
    for j in -4..=4 {
        for i in -4..=4 {
            let (dx, dy) = (x0 + f64::from(i) * 0.5, y0 + f64::from(j) * 0.5);
            let s = at(&fine, dx, dy);
            if s > best.0 {
                best = (s, dx, dy);
            }
        }
    }
    if best.0 < MIN_SCORE {
        return None;
    }
    // Vertical: median of (survey altitude − reference height) over the kept cells.
    let (ox, oy) = (loc.east_m + best.1, loc.north_m + best.2);
    let mut gaps = Vec::new();
    for r in 0..reference.rows as usize {
        for c in 0..reference.cols as usize {
            let h = reference.heights_cm[r * reference.cols as usize + c];
            if h == Surroundings::CUT {
                continue;
            }
            let e = reference.origin_east_m + (c as f64 + 0.5) * reference.cell_m;
            let n = reference.origin_north_m - (r as f64 + 0.5) * reference.cell_m;
            let gc = ((ox + e - grid.west) / grid.cell).floor();
            let gr = ((grid.north - oy - n) / grid.cell).floor();
            if gc < 0.0 || gr < 0.0 || gc as usize >= grid.cols || gr as usize >= grid.rows {
                continue;
            }
            let a = grid.alt[gr as usize * grid.cols + gc as usize];
            if a.is_finite() {
                gaps.push(f64::from(a) - f64::from(h) / 100.0);
            }
        }
    }
    gaps.sort_by(f64::total_cmp);
    let zero_m = *gaps.get(gaps.len() / 2)?;
    Some(Registration {
        east_m: best.1,
        north_m: best.2,
        score: best.0,
        zero_m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Blocks on a slope, surveyed in LV95; the reference is the same scene placed 23 m west
    /// and 11.5 m north of where the location says.
    #[test]
    fn finds_the_shift_of_a_scene() {
        let loc = GeoLocation {
            label: "x".into(),
            lat_deg: 46.9,
            lon_deg: 7.4,
            east_m: 2_600_000.0,
            north_m: 1_200_000.0,
            altitude_m: 500.0,
        };
        let world = |x: f64, y: f64| {
            let mut z = 500.0 + 0.1 * y;
            for (cx, cy, w, h) in [
                (10.0, 5.0, 12.0, 9.0),
                (-30.0, 20.0, 8.0, 15.0),
                (25.0, -35.0, 20.0, 6.0),
                (-15.0, -20.0, 10.0, 10.0),
            ] {
                if (x - cx).abs() < w / 2.0 && (y - cy).abs() < h / 2.0 {
                    z += 7.0 + w / 4.0;
                }
            }
            z
        };
        let (sx, sy) = (23.0, -11.5);
        let (cols, rows) = (200u32, 200u32);
        let mut heights = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                let e = -50.0 + (f64::from(c) + 0.5) * 0.5;
                let n = 50.0 - (f64::from(r) + 0.5) * 0.5;
                // The reference shows at (e, n) what stands at (e + sx, n + sy) in LV95.
                heights.push(((world(e + sx, n + sy) - 480.0) * 100.0).round() as i32);
            }
        }
        let reference = Surroundings {
            source: "x".into(),
            origin_east_m: -50.0,
            origin_north_m: 50.0,
            cell_m: 0.5,
            cols,
            rows,
            heights_cm: heights,
        };
        let mut g = Grid::new(2_599_900.0, 1_199_900.0, 2_600_100.0, 1_200_100.0, 0.5);
        for r in 0..g.rows {
            for c in 0..g.cols {
                let x = g.west + (c as f64 + 0.5) * 0.5 - loc.east_m;
                let y = g.north - (r as f64 + 0.5) * 0.5 - loc.north_m;
                g.alt[r * g.cols + c] = world(x, y) as f32;
            }
        }
        let reg = register(&reference, &g, &loc, 40.0).unwrap();
        assert!(
            (reg.east_m - sx).abs() < 0.6 && (reg.north_m - sy).abs() < 0.6,
            "{reg:?}"
        );
        assert!(reg.score > 0.9);
        assert!((reg.zero_m - 480.0).abs() < 0.05, "{reg:?}");
    }
}
