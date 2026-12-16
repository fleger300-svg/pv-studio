//! The outline of a building seen from above from the union of its roof faces: the faces are
//! painted on a fine grid, small gaps between them closed, the outer boundary of the largest
//! piece traced and simplified. Courtyards are filled (a footprint has no holes); L-, T- and
//! U-shapes keep their shape, unlike a convex hull.

/// Grid cell [m].
const CELL_M: f64 = 0.25;
/// Gaps between faces narrower than this are closed [m].
const CLOSE_M: f64 = 0.5;
/// Simplification tolerance (Douglas–Peucker) [m]: smooths the grid's staircases.
const SIMPLIFY_M: f64 = 0.35;

fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
        j = i;
    }
    c
}

/// Square dilation (`grow`) or erosion of a mask by `k` cells.
fn morph(m: &[bool], cols: usize, rows: usize, k: usize, grow: bool) -> Vec<bool> {
    let pass = |src: &[bool], horizontal: bool| -> Vec<bool> {
        let mut out = vec![!grow; src.len()];
        for r in 0..rows {
            for c in 0..cols {
                let mut v = !grow;
                for d in 0..=2 * k {
                    let off = d as isize - k as isize;
                    let (rr, cc) = if horizontal {
                        (r as isize, c as isize + off)
                    } else {
                        (r as isize + off, c as isize)
                    };
                    let x = if rr < 0 || cc < 0 || rr >= rows as isize || cc >= cols as isize {
                        false
                    } else {
                        src[rr as usize * cols + cc as usize]
                    };
                    if x == grow {
                        v = grow;
                        break;
                    }
                }
                out[r * cols + c] = v;
            }
        }
        out
    };
    let h = pass(m, true);
    pass(&h, false)
}

fn area(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

fn simplify(pts: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    let dist = |p: [f64; 2]| {
        if len < 1e-12 {
            (p[0] - a[0]).hypot(p[1] - a[1])
        } else {
            ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len
        }
    };
    let (i, d) = pts[1..pts.len() - 1]
        .iter()
        .enumerate()
        .map(|(i, &p)| (i + 1, dist(p)))
        .fold((0, -1.0), |m, x| if x.1 > m.1 { x } else { m });
    if d <= tol {
        return vec![a, b];
    }
    let mut left = simplify(&pts[..=i], tol);
    let right = simplify(&pts[i..], tol);
    left.pop();
    left.extend(right);
    left
}

/// The counter-clockwise outline of the union of `polys` (same frame, metres), `None` when
/// nothing is left.
#[must_use]
pub fn union_outline(polys: &[Vec<[f64; 2]>]) -> Option<Vec<[f64; 2]>> {
    let pts = polys.iter().flatten();
    let (mut w, mut s, mut e, mut n) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in pts {
        w = w.min(p[0]);
        s = s.min(p[1]);
        e = e.max(p[0]);
        n = n.max(p[1]);
    }
    if !w.is_finite() {
        return None;
    }
    let pad = CLOSE_M + 2.0 * CELL_M;
    let (w, s) = (w - pad, s - pad);
    let cols = ((e + pad - w) / CELL_M).ceil() as usize;
    let rows = ((n + pad - s) / CELL_M).ceil() as usize;
    if cols * rows > 16_000_000 {
        return None;
    }
    // Row 0 at the south.
    let mut mask = vec![false; cols * rows];
    for poly in polys.iter().filter(|p| p.len() >= 3) {
        let (mut pw, mut ps, mut pe, mut pn) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in poly {
            pw = pw.min(p[0]);
            ps = ps.min(p[1]);
            pe = pe.max(p[0]);
            pn = pn.max(p[1]);
        }
        let c0 = ((pw - w) / CELL_M).floor().max(0.0) as usize;
        let c1 = (((pe - w) / CELL_M).ceil() as usize).min(cols);
        let r0 = ((ps - s) / CELL_M).floor().max(0.0) as usize;
        let r1 = (((pn - s) / CELL_M).ceil() as usize).min(rows);
        for r in r0..r1 {
            for c in c0..c1 {
                let p = [w + (c as f64 + 0.5) * CELL_M, s + (r as f64 + 0.5) * CELL_M];
                if inside(poly, p) {
                    mask[r * cols + c] = true;
                }
            }
        }
    }
    trace(&mask, cols, rows, [w, s], CELL_M, CLOSE_M, SIMPLIFY_M)
}

/// The counter-clockwise outer boundary of the largest piece of `mask` (`cols × rows`
/// cells of `cell` metres, row 0 at the south, `origin` its south-west corner), gaps
/// narrower than `close_m` closed first, simplified to `simplify_m` (Douglas–Peucker).
#[must_use]
pub fn trace(
    mask: &[bool],
    cols: usize,
    rows: usize,
    origin: [f64; 2],
    cell: f64,
    close_m: f64,
    simplify_m: f64,
) -> Option<Vec<[f64; 2]>> {
    let [w, s] = origin;
    let k = (close_m / 2.0 / cell).ceil() as usize;
    let mask = morph(&morph(mask, cols, rows, k, true), cols, rows, k, false);
    // Boundary edges, counter-clockwise around the filled cells, between grid corners.
    let corner = |c: usize, r: usize| (c, r);
    let mut next: std::collections::BTreeMap<(usize, usize), Vec<(usize, usize)>> =
        std::collections::BTreeMap::new();
    let filled = |c: isize, r: isize| {
        c >= 0
            && r >= 0
            && (c as usize) < cols
            && (r as usize) < rows
            && mask[r as usize * cols + c as usize]
    };
    for r in 0..rows {
        for c in 0..cols {
            if !mask[r * cols + c] {
                continue;
            }
            let (ci, ri) = (c as isize, r as isize);
            if !filled(ci, ri - 1) {
                next.entry(corner(c, r)).or_default().push(corner(c + 1, r));
            }
            if !filled(ci + 1, ri) {
                next.entry(corner(c + 1, r))
                    .or_default()
                    .push(corner(c + 1, r + 1));
            }
            if !filled(ci, ri + 1) {
                next.entry(corner(c + 1, r + 1))
                    .or_default()
                    .push(corner(c, r + 1));
            }
            if !filled(ci - 1, ri) {
                next.entry(corner(c, r + 1)).or_default().push(corner(c, r));
            }
        }
    }
    let mut best: Option<Vec<[f64; 2]>> = None;
    let mut best_area = 0.0;
    while let Some(&start) = next.keys().next() {
        let mut ring = vec![start];
        let mut at = start;
        while let Some(list) = next.get_mut(&at) {
            let to = list.pop();
            if list.is_empty() {
                next.remove(&at);
            }
            let Some(to) = to else { break };
            if to == start {
                break;
            }
            ring.push(to);
            at = to;
        }
        let poly: Vec<[f64; 2]> = ring
            .iter()
            .map(|&(c, r)| [w + c as f64 * cell, s + r as f64 * cell])
            .collect();
        let a = area(&poly);
        if a > best_area {
            best_area = a;
            best = Some(poly);
        }
    }
    let ring = best?;
    // Simplify from the vertex farthest from the first, as a closed ring in two halves.
    let far = (1..ring.len())
        .max_by(|&i, &j| {
            let d = |k: usize| (ring[k][0] - ring[0][0]).hypot(ring[k][1] - ring[0][1]);
            d(i).total_cmp(&d(j))
        })
        .unwrap_or(0);
    if far == 0 {
        return None;
    }
    let mut first: Vec<[f64; 2]> = ring[..=far].to_vec();
    let mut second: Vec<[f64; 2]> = ring[far..].to_vec();
    second.push(ring[0]);
    first = simplify(&first, simplify_m);
    second = simplify(&second, simplify_m);
    first.pop();
    second.pop();
    first.extend(second);
    (first.len() >= 3 && area(&first) > 0.0).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_l_shape_from_two_faces() {
        // 10 × 4 along the bottom, 4 × 6 up the left: an L of 64 m².
        let a = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [0.0, 4.0]];
        let b = vec![[0.0, 4.0], [4.0, 4.0], [4.0, 10.0], [0.0, 10.0]];
        let o = union_outline(&[a, b]).unwrap();
        assert!((area(&o) - 64.0).abs() < 2.0, "area {}", area(&o));
        assert!(o.len() <= 8, "{o:?}");
        // Not the hull: the notch's corner is in the outline.
        assert!(o
            .iter()
            .any(|p| (p[0] - 4.0).abs() < 0.4 && (p[1] - 4.0).abs() < 0.4));
    }

    #[test]
    fn closes_small_gaps_and_fills_courtyards() {
        // A ring of four faces around a 4 × 4 courtyard, with 0.3 m gaps between faces.
        let r = |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let polys = vec![
            r(0.0, 0.0, 12.0, 3.7),
            r(0.0, 8.3, 12.0, 12.0),
            r(0.0, 4.0, 3.7, 8.0),
            r(8.3, 4.0, 12.0, 8.0),
        ];
        let o = union_outline(&polys).unwrap();
        assert!((area(&o) - 144.0).abs() < 4.0, "area {}", area(&o));
    }

    #[test]
    fn a_diagonal_edge_stays_straight() {
        let tri = vec![[0.0, 0.0], [10.0, 0.0], [0.0, 7.0]];
        let o = union_outline(&[tri]).unwrap();
        assert!(o.len() <= 5, "{o:?}");
        assert!((area(&o) - 35.0).abs() < 2.0);
    }
}
