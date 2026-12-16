//! Obstacles on a roof face, found on the drone's fine surface model and its colours
//! ([`crate::drone::Surface`]):
//!
//! - what stands out of the face (chimneys, vents, dormers): cells more than
//!   [`RAISED_M`] above its plane, grouped;
//! - roof windows, almost flush with the face: cells that are not the covering's colour
//!   (on tiles: much less red, which holds in the shade too), smoothed, grouped, kept when
//!   the group is a rectangle of a roof window's size lined up with the face.
//!
//! Each obstacle is the smallest rectangle around its group on the face.

use pv_geo::{min_area_rect, Vec2};
use pv_model::{GeoLocation, ObstacleKind, RoofFace, RoofObstacle};

use crate::drone::Surface;

/// Cells this far above the face's plane stand out of it [m].
pub const RAISED_M: f64 = 0.15;
/// Cells this far below the face's plane are cut into it [m].
const SUNKEN_M: f64 = 0.4;
/// A cut into the face is at least this wide (a roof terrace, a loggia) [m].
const MIN_SUNKEN_WIDTH_M: f64 = 1.0;
/// Least area of a cut into the face [m²].
const MIN_SUNKEN_M2: f64 = 0.5;
/// Cells this close to the face's edges are left out (gutters, ridge tiles) [m].
const EDGE_M: f64 = 0.25;
/// Least area of an obstacle [m²].
const MIN_AREA_M2: f64 = 0.04;
/// Larger groups are not obstacles of the roof (a tree over it, a neighbour) [m²].
const MAX_AREA_M2: f64 = 20.0;
/// Colour gap from the covering that marks a window (RGB distance), on coverings that are
/// not red.
const WINDOW_COLOUR_GAP: f64 = 70.0;
/// A covering at least this red (median redness of the face) is told from windows by its
/// redness.
const RED_COVERING: f64 = 0.08;
/// A cell less red than this share of the covering's redness is glass or frame.
const WINDOW_RED_SHARE: f64 = 0.45;
/// A window piece this close to an obstacle already found belongs to it [m].
const WINDOW_MERGE_M: f64 = 0.3;
/// Least share of its rectangle a window group fills (often a ring: the frame stands out
/// of the covering more than the glass).
const WINDOW_FILL: f64 = 0.35;
/// Window rectangle's short and long sides [m].
const WINDOW_SHORT_M: (f64, f64) = (0.35, 1.6);
const WINDOW_LONG_M: (f64, f64) = (0.5, 2.0);
/// A larger patch of something else than the tiles (a dormer's front seen from above, a
/// glazed opening, a hatch), kept free: short and long sides [m], least area [m²] and
/// largest long/short ratio (longer strips run along the eave or the ridge: gutters,
/// flashing).
const OPENING_SHORT_M: (f64, f64) = (0.8, 3.0);
const OPENING_LONG_M: f64 = 4.0;
const OPENING_M2: f64 = 1.5;
const OPENING_RATIO: f64 = 2.5;
/// Largest turn of a window from the face's axes [°].
const WINDOW_TURN_DEG: f64 = 15.0;
/// Least lead of green over red in the mean colour of foliage (blue-green conifers
/// included); grey chimneys and vents stay under it.
const FOLIAGE_GREEN_LEAD: f64 = 10.0;

/// Whether the mean colour `[r, g, b]` of a raised piece is foliage's.
fn is_foliage([r, g, b]: [f64; 3]) -> bool {
    g - r >= FOLIAGE_GREEN_LEAD && g >= b
}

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
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l2 = ex * ex + ey * ey;
        let t = if l2 > 0.0 {
            (((p[0] - a[0]) * ex + (p[1] - a[1]) * ey) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if (p[0] - a[0] - t * ex).hypot(p[1] - a[1] - t * ey) < margin {
            return false;
        }
    }
    c
}

/// Inside `poly` or within `d` of its sides.
fn near(poly: &[[f64; 2]], p: [f64; 2], d: f64) -> bool {
    inside_by(poly, p, 0.0)
        || !inside_by(poly, p, d) && {
            let n = poly.len();
            (0..n).any(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                let l2 = ex * ex + ey * ey;
                let t = if l2 > 0.0 {
                    (((p[0] - a[0]) * ex + (p[1] - a[1]) * ey) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (p[0] - a[0] - t * ex).hypot(p[1] - a[1] - t * ey) < d
            })
        }
}

/// How red a colour is: `(r - b) / (r + g + b)` (tiles ≈ 0.15–0.25, glass ≈ 0).
fn redness(rgb: [u8; 3]) -> f64 {
    let [r, g, b] = rgb.map(f64::from);
    (r - b) / (r + g + b + 1.0)
}

/// One cell of the face: roof `(u, v)`, height above the plane, colour.
struct Cell {
    uv: [f64; 2],
    w: f64,
    rgb: [u8; 3],
}

/// Groups of the cells (grid indices) marked in `mask`, 8-connected.
fn groups(mask: &std::collections::BTreeSet<usize>, cols: usize) -> Vec<Vec<usize>> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for &start in mask {
        if !seen.insert(start) {
            continue;
        }
        let mut group = vec![start];
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            let (r, c) = ((i / cols) as i64, (i % cols) as i64);
            for dr in -1..=1 {
                for dc in -1..=1 {
                    let (rr, cc) = (r + dr, c + dc);
                    if rr < 0 || cc < 0 || cc >= cols as i64 {
                        continue;
                    }
                    let j = rr as usize * cols + cc as usize;
                    if mask.contains(&j) && seen.insert(j) {
                        group.push(j);
                        stack.push(j);
                    }
                }
            }
        }
        out.push(group);
    }
    out
}

/// The rectangle around `pts` (roof `(u, v)`), grown by half a cell: corners and sides.
fn rectangle(pts: &[Vec2], half_cell: f64) -> Option<([[f64; 2]; 4], f64, f64, f64)> {
    let r = if pts.len() >= 3 {
        min_area_rect(pts)
    } else {
        None
    };
    let r = r.unwrap_or_else(|| {
        let (mut lo, mut hi) = (Vec2::new(f64::MAX, f64::MAX), Vec2::new(f64::MIN, f64::MIN));
        for p in pts {
            lo = Vec2::new(lo.u.min(p.u), lo.v.min(p.v));
            hi = Vec2::new(hi.u.max(p.u), hi.v.max(p.v));
        }
        pv_geo::OrientedRect::from_corners(lo, hi)
    });
    let grown = pv_geo::OrientedRect {
        half_u: r.half_u + half_cell,
        half_v: r.half_v + half_cell,
        ..r
    };
    let c = grown.corners().map(|p| [p.u, p.v]);
    Some((c, 2.0 * grown.half_u, 2.0 * grown.half_v, grown.angle_rad))
}

/// The obstacles on `face` (project frame around `loc`) seen on `surface`.
#[must_use]
pub fn detect(face: &RoofFace, surface: &Surface, loc: &GeoLocation) -> Vec<RoofObstacle> {
    let Some(outline) = face.outline.as_ref() else {
        return Vec::new();
    };
    let poly = &outline.vertices_uv;
    let grid = &surface.grid;
    let frame = face.frame();
    // The face's footprint in plan, to visit only the cells under it.
    let corners: Vec<[f64; 3]> = poly
        .iter()
        .map(|p| frame.to_world(p[0], p[1], 0.0))
        .collect();
    let (mut w, mut s, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for c in &corners {
        w = w.min(c[0] + loc.east_m);
        e = e.max(c[0] + loc.east_m);
        s = s.min(c[1] + loc.north_m);
        n = n.max(c[1] + loc.north_m);
    }
    let col = |x: f64| ((x - grid.west) / grid.cell).floor().max(0.0) as usize;
    let row = |y: f64| ((grid.north - y) / grid.cell).floor().max(0.0) as usize;
    let (c0, c1) = (col(w), (col(e) + 1).min(grid.cols));
    let (r0, r1) = (row(n), (row(s) + 1).min(grid.rows));
    let mut cells: std::collections::BTreeMap<usize, Cell> = std::collections::BTreeMap::new();
    for r in r0..r1 {
        for c in c0..c1 {
            let i = r * grid.cols + c;
            let z = grid.alt[i];
            if !z.is_finite() {
                continue;
            }
            let p = [
                grid.west + (c as f64 + 0.5) * grid.cell - loc.east_m,
                grid.north - (r as f64 + 0.5) * grid.cell - loc.north_m,
                f64::from(z) - loc.altitude_m,
            ];
            // Roof (u, v) and height above the plane along its normal.
            let (u, v, wn) = frame.to_local(p);
            if !inside_by(poly, [u, v], EDGE_M) {
                continue;
            }
            cells.insert(
                i,
                Cell {
                    uv: [u, v],
                    w: wn,
                    rgb: surface.rgb.get(i).copied().unwrap_or([0; 3]),
                },
            );
        }
    }
    if cells.len() < 50 {
        return Vec::new();
    }
    let cell_area = grid.cell * grid.cell;
    let half = grid.cell / 2.0;
    let mut out = Vec::new();

    // Standing out of the face.
    let raised: std::collections::BTreeSet<usize> = cells
        .iter()
        .filter(|(_, c)| c.w > RAISED_M)
        .map(|(&i, _)| i)
        .collect();
    for g in groups(&raised, grid.cols) {
        let area = g.len() as f64 * cell_area;
        if !(MIN_AREA_M2..=MAX_AREA_M2).contains(&area) {
            continue;
        }
        // A tree over the roof (its shade is the surroundings' business).
        let n = g.len() as f64;
        let mean = [0, 1, 2].map(|k| g.iter().map(|i| f64::from(cells[i].rgb[k])).sum::<f64>() / n);
        if is_foliage(mean) {
            continue;
        }
        let pts: Vec<Vec2> = g
            .iter()
            .map(|i| Vec2::new(cells[i].uv[0], cells[i].uv[1]))
            .collect();
        let mut hs: Vec<f64> = g.iter().map(|i| cells[i].w).collect();
        hs.sort_by(f64::total_cmp);
        let height = hs[(hs.len() - 1) * 9 / 10];
        let Some((footprint, a, b, _)) = rectangle(&pts, half) else {
            continue;
        };
        let kind = if a * b > 3.0 && height > 1.0 {
            ObstacleKind::Dormer
        } else if a * b >= 0.12 && height > 0.4 {
            ObstacleKind::Chimney
        } else {
            ObstacleKind::Vent
        };
        out.push(RoofObstacle {
            name: String::new(),
            kind,
            footprint_uv: footprint.to_vec(),
            height_m: (height * 100.0).round() / 100.0,
            clearance_m: None,
        });
    }

    // Cut into the face (roof terraces, loggias): kept free.
    let sunken: std::collections::BTreeSet<usize> = cells
        .iter()
        .filter(|(_, c)| c.w < -SUNKEN_M)
        .map(|(&i, _)| i)
        .collect();
    for g in groups(&sunken, grid.cols) {
        let area = g.len() as f64 * cell_area;
        if !(MIN_SUNKEN_M2..=MAX_AREA_M2).contains(&area) {
            continue;
        }
        let pts: Vec<Vec2> = g
            .iter()
            .map(|i| Vec2::new(cells[i].uv[0], cells[i].uv[1]))
            .collect();
        let Some((footprint, a, b, _)) = rectangle(&pts, half) else {
            continue;
        };
        // A narrow strip is the face's edge dropping away (eave, gutter), not a terrace.
        if a.min(b) < MIN_SUNKEN_WIDTH_M {
            continue;
        }
        out.push(RoofObstacle {
            name: String::new(),
            kind: ObstacleKind::KeepOut,
            footprint_uv: footprint.to_vec(),
            height_m: 0.0,
            clearance_m: None,
        });
    }

    // Roof windows. On a red covering (tiles) the redness `(r - b) / (r + g + b)` tells the
    // covering from glass and frames, in the sun as in the shade (a shaded tile stays red, a
    // window turns grey or blue); on other coverings, the RGB distance to the covering's
    // median colour.
    let flush: Vec<&Cell> = cells.values().filter(|c| c.w.abs() < RAISED_M).collect();
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    let red_ref = median(flush.iter().map(|c| redness(c.rgb)).collect());
    let covering: [f64; 3] =
        std::array::from_fn(|k| median(flush.iter().map(|c| f64::from(c.rgb[k])).collect()));
    let tiled = red_ref >= RED_COVERING;
    let raw: std::collections::BTreeSet<usize> = cells
        .iter()
        .filter(|(_, c)| {
            c.w.abs() < RAISED_M
                && if tiled {
                    redness(c.rgb) < WINDOW_RED_SHARE * red_ref
                } else {
                    let d: f64 = (0..3)
                        .map(|k| (f64::from(c.rgb[k]) - covering[k]).powi(2))
                        .sum::<f64>()
                        .sqrt();
                    d > WINDOW_COLOUR_GAP
                }
        })
        .map(|(&i, _)| i)
        .collect();
    // Speckle of the photogrammetry: a cell is kept when most of its 3 × 3 block is marked
    // (a median filter: straight window sides stay where they are).
    let cols = grid.cols as i64;
    let odd: std::collections::BTreeSet<usize> = cells
        .keys()
        .copied()
        .filter(|&i| {
            let (r, c) = ((i as i64) / cols, (i as i64) % cols);
            let mut n = 0;
            for dr in -1..=1 {
                for dc in -1..=1 {
                    let (rr, cc) = (r + dr, c + dc);
                    if rr >= 0
                        && (0..cols).contains(&cc)
                        && raw.contains(&((rr * cols + cc) as usize))
                    {
                        n += 1;
                    }
                }
            }
            n >= 5
        })
        .collect();
    let mut found: Vec<(f64, [[f64; 2]; 4], Vec2, ObstacleKind)> = Vec::new();
    for g in groups(&odd, grid.cols) {
        let area = g.len() as f64 * cell_area;
        if area < 0.15 {
            continue;
        }
        let pts: Vec<Vec2> = g
            .iter()
            .map(|i| Vec2::new(cells[i].uv[0], cells[i].uv[1]))
            .collect();
        let Some((footprint, a, b, angle)) = rectangle(&pts, half) else {
            continue;
        };
        let (short, long) = (a.min(b), a.max(b));
        let turn =
            (angle.to_degrees().rem_euclid(90.0)).min(90.0 - angle.to_degrees().rem_euclid(90.0));
        if area < WINDOW_FILL * a * b || turn > WINDOW_TURN_DEG {
            continue;
        }
        let window = (WINDOW_SHORT_M.0..=WINDOW_SHORT_M.1).contains(&short)
            && (WINDOW_LONG_M.0..=WINDOW_LONG_M.1).contains(&long);
        // Only on tiles: elsewhere a shadow differs from the covering as much.
        let opening = !window
            && tiled
            && area >= OPENING_M2
            && (OPENING_SHORT_M.0..=OPENING_SHORT_M.1).contains(&short)
            && long <= OPENING_LONG_M
            && long <= OPENING_RATIO * short;
        if !window && !opening {
            continue;
        }
        let kind = if window {
            ObstacleKind::Skylight
        } else {
            ObstacleKind::KeepOut
        };
        let c = pts.iter().fold(Vec2::new(0.0, 0.0), |s, p| s + *p) * (1.0 / pts.len() as f64);
        found.push((area, footprint, c, kind));
    }
    // The largest first; a piece next to a window (its frame, its flashing) or inside
    // something already found is the same object.
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, footprint, c, kind) in found {
        if out
            .iter()
            .any(|o| near(&o.footprint_uv, [c.u, c.v], WINDOW_MERGE_M))
        {
            continue;
        }
        out.push(RoofObstacle {
            name: String::new(),
            kind,
            footprint_uv: footprint.to_vec(),
            height_m: if kind == ObstacleKind::Skylight {
                0.1
            } else {
                0.0
            },
            clearance_m: None,
        });
    }
    // Named by kind, numbered.
    let mut counts = std::collections::HashMap::new();
    for o in &mut out {
        let k = counts.entry(o.kind).or_insert(0);
        *k += 1;
        let label = match o.kind {
            ObstacleKind::Chimney => "Chimney",
            ObstacleKind::Skylight => "Roof window",
            ObstacleKind::Vent => "Vent",
            ObstacleKind::Dormer => "Dormer",
            ObstacleKind::KeepOut => "Cut-out",
        };
        o.name = format!("{label} {k}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pv_model::{BuildingId, RoofEdgeKind, RoofFaceId, RoofOutlineSpec};

    /// A south face at 30°, 10 × 6 m on the slope, on a 10 cm surface painted by
    /// `paint(u, v) -> (colour, height above the plane)`.
    fn scene(paint: impl Fn(f64, f64) -> ([u8; 3], f64)) -> (RoofFace, Surface, GeoLocation) {
        let loc = GeoLocation {
            label: "x".into(),
            lat_deg: 46.5,
            lon_deg: 6.6,
            east_m: 2_600_000.0,
            north_m: 1_200_000.0,
            altitude_m: 500.0,
        };
        let t = 30f64.to_radians();
        let face = RoofFace {
            id: RoofFaceId::new(),
            building_id: BuildingId::new(),
            name: "South".into(),
            origin: [-5.0, -3.0 * t.cos(), 6.0],
            tilt_deg: 30.0,
            azimuth_deg: 180.0,
            width_m: 10.0,
            height_m: 6.0,
            outline: Some(RoofOutlineSpec {
                lifeline: None,
                vertices_uv: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]],
                edge_kinds: vec![RoofEdgeKind::Eave; 4],
                obstacles: Vec::new(),
            }),
            support_grid: None,
            covering: None,
        };
        let frame = face.frame();
        let mut grid = crate::Grid::new(
            loc.east_m - 8.0,
            loc.north_m - 8.0,
            loc.east_m + 8.0,
            loc.north_m + 8.0,
            0.1,
        );
        let mut rgb = vec![[0u8; 3]; grid.alt.len()];
        for r in 0..grid.rows {
            for c in 0..grid.cols {
                let x = grid.west + (c as f64 + 0.5) * 0.1 - loc.east_m;
                let y = grid.north - (r as f64 + 0.5) * 0.1 - loc.north_m;
                // The plane's height under (x, y): the normal's height grows by cos t per
                // metre up.
                let z = -frame.to_local([x, y, 0.0]).2 / t.cos();
                let (u, v, _) = frame.to_local([x, y, z]);
                let i = r * grid.cols + c;
                if !(0.0..10.0).contains(&u) || !(0.0..6.0).contains(&v) {
                    grid.alt[i] = 500.0;
                    rgb[i] = [90, 140, 60];
                    continue;
                }
                let (colour, h) = paint(u, v);
                grid.alt[i] = (500.0 + z + h / t.cos()) as f32;
                rgb[i] = colour;
            }
        }
        (face, Surface { grid, rgb }, loc)
    }

    const TILE: [u8; 3] = [170, 80, 60];

    /// A conifer leaning over the tiles (2 × 2 m, 3 m above them) is no obstacle; a grey
    /// chimney beside it is.
    #[test]
    fn a_tree_over_the_roof_is_no_obstacle() {
        let (face, surface, loc) = scene(|u, v| {
            let tree = (5.0..7.0).contains(&u) && (2.0..4.0).contains(&v);
            let chimney = (2.0..2.6).contains(&u) && (3.0..3.6).contains(&v);
            if tree {
                ([60, 100, 70], 3.0)
            } else if chimney {
                ([120, 120, 120], 1.2)
            } else {
                (TILE, 0.0)
            }
        });
        let found = detect(&face, &surface, &loc);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, ObstacleKind::Chimney);
    }

    /// Red tiles with a chimney (0.6 × 0.6 m, 1.2 m high) and a roof window (0.8 × 1.2 m,
    /// dark, flush).
    #[test]
    fn finds_a_chimney_and_a_roof_window() {
        let (face, surface, loc) = scene(|u, v| {
            let chimney = (2.0..2.6).contains(&u) && (3.0..3.6).contains(&v);
            let window = (6.0..6.8).contains(&u) && (2.0..3.2).contains(&v);
            (
                if window { [40, 50, 60] } else { TILE },
                if chimney { 1.2 } else { 0.0 },
            )
        });
        let found = detect(&face, &surface, &loc);
        assert_eq!(found.len(), 2, "{found:?}");
        let chimney = found
            .iter()
            .find(|o| o.kind == ObstacleKind::Chimney)
            .unwrap();
        assert!(
            (chimney.height_m - 1.2).abs() < 0.15,
            "{}",
            chimney.height_m
        );
        let us: Vec<f64> = chimney.footprint_uv.iter().map(|p| p[0]).collect();
        let (lo, hi) = (
            us.iter().copied().fold(f64::MAX, f64::min),
            us.iter().copied().fold(f64::MIN, f64::max),
        );
        assert!(
            (lo - 2.0).abs() < 0.2 && (hi - 2.6).abs() < 0.2,
            "{lo} {hi}"
        );
        let window = found
            .iter()
            .find(|o| o.kind == ObstacleKind::Skylight)
            .unwrap();
        let vs: Vec<f64> = window.footprint_uv.iter().map(|p| p[1]).collect();
        let span = vs.iter().copied().fold(f64::MIN, f64::max)
            - vs.iter().copied().fold(f64::MAX, f64::min);
        assert!((span - 1.2).abs() < 0.2, "{span}");
        assert_eq!(chimney.name, "Chimney 1");
    }

    /// The left half of the face lies in a shadow (tiles darker, still red) with a window
    /// in it (grey-blue, darker too); a square patch of shadow on the right (a chimney's
    /// shadow) is not a window. Both windows are found, nothing else.
    #[test]
    fn finds_a_window_in_the_shade_but_not_a_shadow() {
        let shade = |c: [u8; 3]| c.map(|x| x / 2);
        let (face, surface, loc) = scene(|u, v| {
            let window_shade = (2.0..2.8).contains(&u) && (2.0..3.2).contains(&v);
            let window_sun = (7.0..7.8).contains(&u) && (2.0..3.2).contains(&v);
            let shadow = (5.5..6.5).contains(&u) && (4.0..5.0).contains(&v);
            let colour = if window_shade {
                shade([90, 100, 120])
            } else if window_sun {
                [90, 100, 120]
            } else if u < 5.0 || shadow {
                shade(TILE)
            } else {
                TILE
            };
            (colour, 0.0)
        });
        let found = detect(&face, &surface, &loc);
        let windows: Vec<_> = found
            .iter()
            .filter(|o| o.kind == ObstacleKind::Skylight)
            .collect();
        assert_eq!(windows.len(), 2, "{found:?}");
        assert_eq!(found.len(), 2, "{found:?}");
        let centre_u = |o: &RoofObstacle| {
            o.footprint_uv.iter().map(|p| p[0]).sum::<f64>() / o.footprint_uv.len() as f64
        };
        let mut us: Vec<f64> = windows.iter().map(|o| centre_u(o)).collect();
        us.sort_by(f64::total_cmp);
        assert!(
            (us[0] - 2.4).abs() < 0.15 && (us[1] - 7.4).abs() < 0.15,
            "{us:?}"
        );
    }

    /// A grey patch of 2 × 3 m in the tiles (a dormer seen from above) is kept free; a grey
    /// strip of 0.6 × 4 m along the eave (gutter, flashing) is nothing.
    #[test]
    fn keeps_a_large_opening_free_but_not_a_strip() {
        let (face, surface, loc) = scene(|u, v| {
            let opening = (6.0..8.0).contains(&u) && (1.5..4.5).contains(&v);
            let strip = (1.0..5.0).contains(&u) && (0.3..0.9).contains(&v);
            (
                if opening || strip {
                    [110, 110, 115]
                } else {
                    TILE
                },
                0.0,
            )
        });
        let found = detect(&face, &surface, &loc);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, ObstacleKind::KeepOut);
        let us: Vec<f64> = found[0].footprint_uv.iter().map(|p| p[0]).collect();
        let lo = us.iter().copied().fold(f64::MAX, f64::min);
        assert!((lo - 6.0).abs() < 0.2, "{lo}");
    }

    /// A grey covering (fibre cement): windows are told by their colour gap; a window's
    /// frame next to it is not a second window.
    #[test]
    fn finds_a_window_on_a_grey_covering() {
        let (face, surface, loc) = scene(|u, v| {
            let glass = (4.0..4.8).contains(&u) && (2.0..3.2).contains(&v);
            let flashing = (4.85..5.05).contains(&u) && (2.0..3.2).contains(&v);
            let colour = if glass {
                [30, 35, 45]
            } else if flashing {
                [220, 220, 225]
            } else {
                [120, 120, 118]
            };
            (colour, 0.0)
        });
        let found = detect(&face, &surface, &loc);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, ObstacleKind::Skylight);
    }
}
