//! House-format ballast plan (« Plan de lestage », Younergy Plan2 style) of east-west fields
//! on flat roofs: the A3 sheet of the string plan with
//!
//! - the wind edge zone of each ballasted roof (strip e/10 along the edges) hatched;
//! - every active module, ballasted fields in blue;
//! - one marker per ballast position (pair of modules) with its number of blocks: green 1,
//!   yellow 2, red 3 and more; a small white square where no block is needed beyond the
//!   system's own;
//! - per field: product, block, positions per block count, total blocks and mass; a legend;
//! - the title block, plan type « Plan de lestage ».
//!
//! The blocks per position come from the statics (`pv-pipeline` ballast node); this module
//! only draws them.

use std::collections::BTreeMap;

use pv_model::{ArrayId, ModuleId, Project, RoofFaceId};
use serde::Serialize;
use specta::Type;

use crate::strings::{
    cartouche, number, Base, Pen, PlanAnchor, PlanItem, PlanText, PlanTitle, AREA, GREY, INK,
    SHEET, SIDE_W, SIDE_X, WHITE,
};

/// Layers of the ballast plan (besides the shared ones).
pub mod layer {
    pub const MODULES: &str = "PV-MODULES";
    pub const BALLAST: &str = "PV-BALLAST";
    pub const EDGE_ZONE: &str = "PV-EDGE-ZONE";
}

/// Module fill of ballasted fields.
pub const MODULE_BLUE: &str = "#7FA7E0";
const MODULE_EDGE: &str = "#1D3557";
/// Marker colours: 1, 2, 3+ blocks.
pub const ONE: &str = "#3FB950";
pub const TWO: &str = "#F9C80E";
pub const THREE: &str = "#D7263D";

/// One ballast position: the modules it holds (a pair) and its blocks.
#[derive(Debug, Clone, PartialEq)]
pub struct BallastPosition {
    pub modules: Vec<ModuleId>,
    pub blocks: u32,
}

/// Ballast of one east-west field, as the statics computed it.
#[derive(Debug, Clone, PartialEq)]
pub struct BallastField {
    /// The half that carries the computation.
    pub array: ArrayId,
    pub product: String,
    pub block_name: String,
    pub block_mass_kg: f64,
    pub positions: Vec<BallastPosition>,
}

/// Wind edge zones of a roof face, in metres: the strip along the edges (e/10) and the
/// corners (within the strip of one edge and `corner_m` = e/4 of the next, SN EN 1991-1-4
/// §7.2.3, as the statics classifies the modules).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeZone {
    pub face: RoofFaceId,
    pub strip_m: f64,
    pub corner_m: f64,
}

/// Summary of one field (for the view).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BallastFieldSummary {
    pub product: String,
    pub block_name: String,
    pub block_mass_kg: f64,
    /// (blocks per position, positions), ascending.
    pub positions: Vec<(u32, u32)>,
    pub blocks: u32,
    pub mass_kg: f64,
}

/// The sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BallastSheet {
    pub width: f64,
    pub height: f64,
    /// Sheet millimetres per plan metre (hand dimensions measure with it).
    pub scale: f64,
    pub items: Vec<PlanItem>,
    pub fields: Vec<BallastFieldSummary>,
    pub total_blocks: u32,
    pub total_mass_kg: f64,
}

fn marker_colour(blocks: u32) -> &'static str {
    match blocks {
        0 => WHITE,
        1 => ONE,
        2 => TWO,
        _ => THREE,
    }
}

/// `ring` moved inwards by `d` (plan metres; mitred corners, for convex and mildly concave
/// outlines).
#[must_use]
pub fn inset(ring: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    let n = ring.len();
    if n < 3 {
        return ring.to_vec();
    }
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    // Offset line of each edge: point and direction.
    let lines: Vec<([f64; 2], [f64; 2])> = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dy).max(1e-12);
            let nrm = [-dy / l * sign, dx / l * sign];
            ([a[0] + nrm[0] * d, a[1] + nrm[1] * d], [dx, dy])
        })
        .collect();
    (0..n)
        .map(|i| {
            let (p, r) = lines[(i + n - 1) % n];
            let (q, s) = lines[i];
            let den = r[0] * s[1] - r[1] * s[0];
            if den.abs() < 1e-12 {
                q
            } else {
                let t = ((q[0] - p[0]) * s[1] - (q[1] - p[1]) * s[0]) / den;
                [p[0] + t * r[0], p[1] + t * r[1]]
            }
        })
        .collect()
}

/// Corner zones of a roof outline: at each convex corner, a rectangle `strip` wide and
/// `corner` long inside the outline along each of its two edges (shortened to the edge).
#[must_use]
pub fn corner_zones(ring: &[[f64; 2]], strip: f64, corner: f64) -> Vec<[[f64; 2]; 4]> {
    let n = ring.len();
    if n < 3 || strip <= 0.0 || corner <= 0.0 {
        return Vec::new();
    }
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut out = Vec::new();
    for i in 0..n {
        let (prev, v, next) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let d_in = [v[0] - prev[0], v[1] - prev[1]];
        let d_out = [next[0] - v[0], next[1] - v[1]];
        // Convex when the turn has the outline's orientation.
        if (d_in[0] * d_out[1] - d_in[1] * d_out[0]) * sign <= 0.0 {
            continue;
        }
        // Along the outgoing edge (towards `next`) and back along the incoming one.
        for (to, edge) in [(next, d_out), (prev, [-d_in[0], -d_in[1]])] {
            let l = edge[0].hypot(edge[1]);
            if l < 1e-9 {
                continue;
            }
            let u = [edge[0] / l, edge[1] / l];
            // Inward normal of the edge (same side for both, the outline's inside).
            let along_out = to == next;
            let nrm = if along_out {
                [-u[1] * sign, u[0] * sign]
            } else {
                [u[1] * sign, -u[0] * sign]
            };
            let len = corner.min(l);
            let a = v;
            let b = [v[0] + u[0] * len, v[1] + u[1] * len];
            out.push([
                a,
                b,
                [b[0] + nrm[0] * strip, b[1] + nrm[1] * strip],
                [a[0] + nrm[0] * strip, a[1] + nrm[1] * strip],
            ]);
        }
    }
    out
}

/// Even-odd hatch of `rings` (sheet mm) with 45° lines `spacing` apart.
#[must_use]
pub fn hatch(rings: &[Vec<[f64; 2]>], spacing: f64) -> Vec<[[f64; 2]; 2]> {
    let k = std::f64::consts::FRAC_1_SQRT_2;
    // Rotated frame: u along the hatch lines, v across.
    let rot = |p: [f64; 2]| [(p[0] + p[1]) * k, (p[1] - p[0]) * k];
    let back = |u: f64, v: f64| [(u - v) * k, (u + v) * k];
    let r: Vec<Vec<[f64; 2]>> = rings
        .iter()
        .map(|ring| ring.iter().map(|p| rot(*p)).collect())
        .collect();
    let vs = r.iter().flatten().map(|p| p[1]);
    let (lo, hi) = vs.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
        (a.min(v), b.max(v))
    });
    let mut out = Vec::new();
    if !lo.is_finite() {
        return out;
    }
    let mut v = (lo / spacing).ceil() * spacing;
    while v < hi {
        let mut us: Vec<f64> = Vec::new();
        for ring in &r {
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                if (a[1] <= v) != (b[1] <= v) {
                    us.push(a[0] + (v - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
        }
        us.sort_by(f64::total_cmp);
        for [a, b] in us.as_chunks::<2>().0 {
            out.push([back(*a, v), back(*b, v)]);
        }
        v += spacing;
    }
    out
}

/// The house ballast plan of `project`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn ballast_plan(
    project: &Project,
    fields: &[BallastField],
    zones: &[EdgeZone],
    title: &PlanTitle,
) -> BallastSheet {
    let base = Base::of(project, title.align_roof);
    let mut pen = Pen { items: Vec::new() };
    base.draw_frame(&mut pen, "ballastPlan");
    crate::annot::obstacles(&mut pen, &base, project);
    let guardrails = crate::annot::guardrails(&mut pen, &base, project);
    let lifelines = crate::annot::lifelines(&mut pen, &base, project);

    // Modules: ballasted fields in blue, the others white.
    let ballasted: Vec<ArrayId> = fields
        .iter()
        .flat_map(|f| {
            let partner = project
                .arrays
                .iter()
                .find(|a| a.id == f.array)
                .and_then(|a| a.layout.paired_with);
            std::iter::once(f.array).chain(partner)
        })
        .collect();
    let mut refs: Vec<_> = base.placed.keys().copied().collect();
    refs.sort_by_key(|r| (r.array, r.row, r.col));
    for r in &refs {
        let m = &base.placed[r];
        let pts: Vec<[f64; 2]> = m.corners.iter().map(|p| base.sheet(*p)).collect();
        if ballasted.contains(&r.array) {
            pen.poly(
                layer::MODULES,
                pts,
                true,
                Some(MODULE_EDGE),
                Some(MODULE_BLUE),
                0.15,
            );
        } else {
            pen.poly(layer::MODULES, pts, true, Some(GREY), Some(WHITE), 0.15);
        }
    }

    // Edge zones, hatched over the modules.
    let mut strips: Vec<f64> = Vec::new();
    let mut corners = false;
    for (face, outline) in &base.faces {
        let Some(z) = zones.iter().find(|z| z.face == *face) else {
            continue;
        };
        if z.strip_m <= 0.0 {
            continue;
        }
        strips.push(z.strip_m);
        let outer: Vec<[f64; 2]> = outline.iter().map(|p| base.sheet(*p)).collect();
        let inner: Vec<[f64; 2]> = inset(outline, z.strip_m)
            .iter()
            .map(|p| base.sheet(*p))
            .collect();
        for seg in hatch(&[outer, inner.clone()], 2.0) {
            pen.poly(
                layer::EDGE_ZONE,
                seg.to_vec(),
                false,
                Some(GREY),
                None,
                0.15,
            );
        }
        pen.poly(layer::EDGE_ZONE, inner, true, Some(GREY), None, 0.25);
        // Corners: denser hatch.
        for rect in corner_zones(outline, z.strip_m, z.corner_m) {
            let r: Vec<[f64; 2]> = rect.iter().map(|p| base.sheet(*p)).collect();
            for seg in hatch(std::slice::from_ref(&r), 0.8) {
                pen.poly(
                    layer::EDGE_ZONE,
                    seg.to_vec(),
                    false,
                    Some(GREY),
                    None,
                    0.15,
                );
            }
            pen.poly(layer::EDGE_ZONE, r, true, Some(GREY), None, 0.25);
            corners = true;
        }
    }

    // Markers.
    let side = if base.module_short_m.is_finite() {
        (0.4 * base.module_short_m * base.scale).clamp(2.0, 5.0)
    } else {
        3.0
    };
    let mut summaries = Vec::new();
    for f in fields {
        let mut per: BTreeMap<u32, u32> = BTreeMap::new();
        for p in &f.positions {
            *per.entry(p.blocks).or_insert(0) += 1;
            let centres: Vec<[f64; 2]> = p
                .modules
                .iter()
                .filter_map(|id| base.ids.get(id))
                .filter_map(|r| base.placed.get(r))
                .map(|m| base.sheet(m.centre))
                .collect();
            if centres.is_empty() {
                continue;
            }
            let n = centres.len() as f64;
            let c = [
                centres.iter().map(|p| p[0]).sum::<f64>() / n,
                centres.iter().map(|p| p[1]).sum::<f64>() / n,
            ];
            // No extra block: a small white square, no number (the legend says it).
            let h = if p.blocks == 0 {
                side / 4.0
            } else {
                side / 2.0
            };
            pen.poly(
                layer::BALLAST,
                vec![
                    [c[0] - h, c[1] - h],
                    [c[0] + h, c[1] - h],
                    [c[0] + h, c[1] + h],
                    [c[0] - h, c[1] + h],
                ],
                true,
                Some(INK),
                Some(marker_colour(p.blocks)),
                0.15,
            );
            if p.blocks == 0 {
                continue;
            }
            pen.text_full(
                layer::BALLAST,
                [c[0], c[1] + side * 0.3],
                side * 0.8,
                PlanAnchor::Middle,
                INK,
                true,
                PlanText::plain(p.blocks.to_string()),
            );
        }
        let blocks: u32 = f.positions.iter().map(|p| p.blocks).sum();
        summaries.push(BallastFieldSummary {
            product: f.product.clone(),
            block_name: f.block_name.clone(),
            block_mass_kg: f.block_mass_kg,
            positions: per.into_iter().collect(),
            blocks,
            mass_kg: f64::from(blocks) * f.block_mass_kg,
        });
    }

    crate::annot::sections(&mut pen, &base, project, &ballasted);
    let runs = crate::annot::dc_runs(&mut pen, &base, project);
    crate::annot::dimensions(&mut pen, &base, project);

    // Field tables.
    let row = 5.5;
    let mut y = 40.0;
    for (i, s) in summaries.iter().enumerate() {
        pen.rect(crate::strings::layer::TABLE, SIDE_X, y, SIDE_W, row, None);
        pen.text_full(
            crate::strings::layer::TABLE,
            [SIDE_X + 1.5, y + row * 0.7],
            2.6,
            PlanAnchor::Start,
            INK,
            true,
            PlanText::key("ballastField")
                .with("n", pv_model::ErrorParam::Number((i + 1) as f64))
                .with("product", pv_model::ErrorParam::Text(s.product.clone())),
        );
        y += row;
        let mut lines: Vec<(Option<&str>, PlanText)> = s
            .positions
            .iter()
            .map(|(b, n)| {
                (
                    Some(marker_colour(*b)),
                    PlanText::key("ballastRow")
                        .with("blocks", pv_model::ErrorParam::Number(f64::from(*b)))
                        .with("positions", pv_model::ErrorParam::Number(f64::from(*n))),
                )
            })
            .collect();
        lines.push((
            None,
            PlanText::key("ballastBlock")
                .with("name", pv_model::ErrorParam::Text(s.block_name.clone()))
                .with("kg", number(s.block_mass_kg)),
        ));
        lines.push((
            None,
            PlanText::key("ballastTotal")
                .with("blocks", pv_model::ErrorParam::Number(f64::from(s.blocks)))
                .with("kg", number(s.mass_kg)),
        ));
        for (colour, text) in lines {
            pen.rect(crate::strings::layer::TABLE, SIDE_X, y, SIDE_W, row, None);
            if let Some(c) = colour {
                pen.rect(
                    crate::strings::layer::TABLE,
                    SIDE_X + 1.5,
                    y + 1.0,
                    6.0,
                    row - 2.0,
                    Some(c),
                );
            }
            pen.text([SIDE_X + 10.0, y + row * 0.7], 2.4, PlanAnchor::Start, text);
            y += row;
        }
        y += row;
    }
    if summaries.is_empty() {
        pen.text(
            [SIDE_X, 44.0],
            2.6,
            PlanAnchor::Start,
            PlanText::key("noBallast"),
        );
    }

    // Legend.
    let mut ly = y.max(AREA[3] - 34.0);
    for (colour, key) in [
        (WHITE, "noBlock"),
        (ONE, "oneBlock"),
        (TWO, "twoBlocks"),
        (THREE, "threeBlocks"),
    ] {
        pen.rect(
            layer::BALLAST,
            SIDE_X + 0.5,
            ly - 2.0,
            5.0,
            4.0,
            Some(colour),
        );
        pen.text(
            [SIDE_X + 8.0, ly + 1.0],
            2.6,
            PlanAnchor::Start,
            PlanText::key(key),
        );
        ly += 6.0;
    }
    if guardrails > 0 {
        crate::annot::guardrail_legend(&mut pen, SIDE_X, ly);
        ly += 6.0;
    }
    if lifelines > 0 {
        crate::annot::lifeline_legend(&mut pen, SIDE_X, ly);
        ly += 6.0;
    }
    ly += crate::annot::routes_legend(&mut pen, runs, SIDE_X, ly);
    if let Some(strip) = strips.iter().copied().reduce(f64::max) {
        let sample = vec![
            [SIDE_X + 0.5, ly - 2.0],
            [SIDE_X + 5.5, ly - 2.0],
            [SIDE_X + 5.5, ly + 2.0],
            [SIDE_X + 0.5, ly + 2.0],
        ];
        for seg in hatch(std::slice::from_ref(&sample), 1.2) {
            pen.poly(
                layer::EDGE_ZONE,
                seg.to_vec(),
                false,
                Some(GREY),
                None,
                0.15,
            );
        }
        pen.poly(layer::EDGE_ZONE, sample, true, Some(GREY), None, 0.2);
        pen.text(
            [SIDE_X + 8.0, ly + 1.0],
            2.6,
            PlanAnchor::Start,
            PlanText::key("edgeZone").with("m", number(strip)),
        );
        if corners {
            ly += 6.0;
            let sample = vec![
                [SIDE_X + 0.5, ly - 2.0],
                [SIDE_X + 5.5, ly - 2.0],
                [SIDE_X + 5.5, ly + 2.0],
                [SIDE_X + 0.5, ly + 2.0],
            ];
            for seg in hatch(std::slice::from_ref(&sample), 0.6) {
                pen.poly(
                    layer::EDGE_ZONE,
                    seg.to_vec(),
                    false,
                    Some(GREY),
                    None,
                    0.15,
                );
            }
            pen.poly(layer::EDGE_ZONE, sample, true, Some(GREY), None, 0.2);
            pen.text(
                [SIDE_X + 8.0, ly + 1.0],
                2.6,
                PlanAnchor::Start,
                PlanText::key("cornerZone"),
            );
        }
    }

    cartouche(
        &mut pen,
        project,
        title,
        base.placed.len(),
        "ballastPlan",
        (1, 1),
    );

    let total_blocks = summaries.iter().map(|s| s.blocks).sum();
    let total_mass_kg = summaries.iter().map(|s| s.mass_kg).sum();
    BallastSheet {
        width: SHEET[0],
        height: SHEET[1],
        scale: base.scale,
        items: pen.items,
        fields: summaries,
        total_blocks,
        total_mass_kg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inset_of_a_rectangle() {
        let r = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        let i = inset(&r, 1.0);
        assert_eq!(i.len(), 4);
        for (p, q) in i
            .iter()
            .zip([[1.0, 1.0], [9.0, 1.0], [9.0, 5.0], [1.0, 5.0]])
        {
            assert!(
                (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9,
                "{p:?}"
            );
        }
        // Clockwise outline: still inwards.
        let mut cw = r.to_vec();
        cw.reverse();
        let j = inset(&cw, 1.0);
        assert!(j
            .iter()
            .all(|p| p[0] > 0.5 && p[0] < 9.5 && p[1] > 0.5 && p[1] < 5.5));
    }

    #[test]
    fn corner_zones_of_a_rectangle() {
        // 10 × 6, strip 1, corner 2.5: two rectangles per corner, inside the outline.
        for r in [
            vec![[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]],
            vec![[0.0, 6.0], [10.0, 6.0], [10.0, 0.0], [0.0, 0.0]],
        ] {
            let z = corner_zones(&r, 1.0, 2.5);
            assert_eq!(z.len(), 8);
            for rect in &z {
                for p in rect {
                    assert!((-1e-9..=10.0 + 1e-9).contains(&p[0]), "{rect:?}");
                    assert!((-1e-9..=6.0 + 1e-9).contains(&p[1]), "{rect:?}");
                }
                let w = (rect[1][0] - rect[0][0]).hypot(rect[1][1] - rect[0][1]);
                let h = (rect[3][0] - rect[0][0]).hypot(rect[3][1] - rect[0][1]);
                assert!((w - 2.5).abs() < 1e-9 && (h - 1.0).abs() < 1e-9);
            }
        }
        // A concave corner (L shape) gets none.
        let l = vec![
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 4.0],
            [4.0, 4.0],
            [4.0, 10.0],
            [0.0, 10.0],
        ];
        assert_eq!(corner_zones(&l, 1.0, 2.5).len(), 10);
    }

    #[test]
    fn hatch_skips_the_hole() {
        let outer = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let hole = vec![[2.0, 2.0], [8.0, 2.0], [8.0, 8.0], [2.0, 8.0]];
        let segs = hatch(&[outer, hole], 1.0);
        assert!(!segs.is_empty());
        for s in &segs {
            let mid = [(s[0][0] + s[1][0]) / 2.0, (s[0][1] + s[1][1]) / 2.0];
            let inside_hole = mid[0] > 2.0 + 1e-6
                && mid[0] < 8.0 - 1e-6
                && mid[1] > 2.0 + 1e-6
                && mid[1] < 8.0 - 1e-6;
            assert!(!inside_hole, "{s:?}");
        }
    }
}
