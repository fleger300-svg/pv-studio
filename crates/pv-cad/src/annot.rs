//! Optional layers shared by the house sheets (shown or hidden in the view, switched off in
//! the DXF like AutoCAD layers):
//!
//! - `PV-CABLE-ROUTES`: the cable routes of the inverters as the cabling measures them
//!   (drawn by hand, else proposed): the DC route from the field to the inverter, the AC line
//!   to the main board, and the board;
//! - `PV-DC-CABLES` / `PV-INVERTER`: each string's + and − from its end module to the DC
//!   route (where it joins it), and the inverter symbol;
//! - `PV-DIMENSIONS`: roof face edges, field extents and the field's distance to the roof
//!   edges, in centimetres, and the passages between rows of modules (each width once per
//!   field, Plan2's « 60 / 40 »);
//! - `PV-SECTION`: on flat roofs, the section of a module on its structure at the end of each
//!   line of modules (base rail, legs, tilted module, ballast block on ballasted systems) with
//!   the side it faces; heights ×2 for legibility;
//! - `PV-OBSTACLES`: what stands on the roofs drawn — the obstacles of the roof outlines
//!   (chimneys, windows, keep-out zones) and the roof fixtures and dormers of the shading
//!   objects — grey, with their name;
//! - `PV-GUARDRAIL`: the roof edges marked « guardrail », a rail just inside the edge with its
//!   posts;
//! - `PV-LIFELINE`: the lifelines of the roofs drawn (`pv-layout::lifeline`), a bright magenta
//!   rope with its posts and the words « ligne de vie » along it.

use pv_model::component::SectionProfile;
use pv_model::{ArrayId, ComponentSpec, ModuleState, PanelArray, Project, RoofEdgeKind, RouteKind};

use crate::strings::{Base, Pen, PlanAnchor, PlanText, INK, MINUS, PLUS, WHITE};

/// Layer names.
pub mod layer {
    pub const DC_CABLES: &str = "PV-DC-CABLES";
    pub const ROUTES: &str = "PV-CABLE-ROUTES";
    pub const INVERTER: &str = "PV-INVERTER";
    pub const DIMENSIONS: &str = "PV-DIMENSIONS";
    pub const SECTION: &str = "PV-SECTION";
    pub const OBSTACLES: &str = "PV-OBSTACLES";
    pub const GUARDRAIL: &str = "PV-GUARDRAIL";
    pub const LIFELINE: &str = "PV-LIFELINE";
}

const OBSTACLE_FILL: &str = "#D3D6DB";
const DC_ROUTE_INK: &str = "#4B5563";
const AC_ROUTE_INK: &str = "#7C3AED";
const GUARDRAIL_INK: &str = "#B45309";
const LIFELINE_INK: &str = "#E6007E";
/// Spacing of the posts drawn along a guardrail, m.
const POST_SPACING_M: f64 = 2.0;
/// Guardrail drawn this far inside its roof edge, m.
const GUARDRAIL_INSET_M: f64 = 0.25;

const DIM_INK: &str = "#404040";
const SECTION_MODULE: &str = "#7FA7E0";
const SECTION_STEEL: &str = "#8A8F98";
const SECTION_BLOCK: &str = "#B0B0B0";
/// Height exaggeration of the sections.
pub const SECTION_HEIGHT_SCALE: f64 = 2.0;

fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn scale(a: [f64; 2], k: f64) -> [f64; 2] {
    [a[0] * k, a[1] * k]
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// Guardrails along the edges of the roofs drawn; the number of edges drawn.
pub(crate) fn guardrails(pen: &mut Pen, base: &Base, project: &Project) -> usize {
    let mut drawn = 0;
    for (id, ring) in &base.faces {
        let Some(outline) = project
            .roof_faces
            .iter()
            .find(|f| f.id == *id)
            .and_then(|f| f.outline.as_ref())
        else {
            continue;
        };
        let n = ring.len();
        if n < 3 {
            continue;
        }
        for (i, kind) in outline.edge_kinds.iter().enumerate().take(n) {
            if *kind != RoofEdgeKind::Guardrail {
                continue;
            }
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len < 1e-6 {
                continue;
            }
            let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let mut inward = [-d[1], d[0]];
            if !inside(ring, add(scale(add(a, b), 0.5), scale(inward, 0.05))) {
                inward = scale(inward, -1.0);
            }
            let (pa, pb) = (
                add(a, scale(inward, GUARDRAIL_INSET_M)),
                add(b, scale(inward, GUARDRAIL_INSET_M)),
            );
            pen.poly(
                layer::GUARDRAIL,
                vec![base.sheet(pa), base.sheet(pb)],
                false,
                Some(GUARDRAIL_INK),
                None,
                0.5,
            );
            let posts = (len / POST_SPACING_M).ceil().max(1.0) as usize;
            for j in 0..=posts {
                let t = j as f64 / posts as f64;
                let p = add(pa, scale([pb[0] - pa[0], pb[1] - pa[1]], t));
                pen.circle(
                    layer::GUARDRAIL,
                    base.sheet(p),
                    0.5,
                    GUARDRAIL_INK,
                    Some(GUARDRAIL_INK),
                );
            }
            drawn += 1;
        }
    }
    drawn
}

/// Lifelines of the roofs drawn; the number of ropes drawn.
pub(crate) fn lifelines(pen: &mut Pen, base: &Base, project: &Project) -> usize {
    let mut drawn = 0;
    for r in pv_layout::lifeline::lifelines(project) {
        if !base.faces.iter().any(|(id, _)| *id == r.face) {
            continue;
        }
        for line in &r.lines {
            let sheet: Vec<[f64; 2]> = line.iter().map(|p| base.sheet([p[0], p[1]])).collect();
            pen.poly(
                layer::LIFELINE,
                sheet.clone(),
                false,
                Some(LIFELINE_INK),
                None,
                0.7,
            );
            // The words along the longest stretch, just inside it.
            if let Some(w) = sheet.windows(2).max_by(|a, b| {
                let l = |w: &[[f64; 2]]| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                l(a).total_cmp(&l(b))
            }) {
                let (a, b) = (w[0], w[1]);
                let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                if len > 12.0 {
                    let mut angle = -(b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
                    if angle > 90.0 {
                        angle -= 180.0;
                    } else if angle < -90.0 {
                        angle += 180.0;
                    }
                    let mid = scale(add(a, b), 0.5);
                    let n = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
                    pen.text_angle(
                        layer::LIFELINE,
                        add(mid, scale(n, -1.2)),
                        2.2,
                        PlanAnchor::Middle,
                        LIFELINE_INK,
                        angle,
                        PlanText::key("lifelineLabel"),
                    );
                }
            }
            drawn += 1;
        }
        for p in &r.posts {
            let c = base.sheet([p[0], p[1]]);
            pen.poly(
                layer::LIFELINE,
                vec![
                    [c[0] - 0.6, c[1] - 0.6],
                    [c[0] + 0.6, c[1] - 0.6],
                    [c[0] + 0.6, c[1] + 0.6],
                    [c[0] - 0.6, c[1] + 0.6],
                ],
                true,
                Some(LIFELINE_INK),
                Some(LIFELINE_INK),
                0.2,
            );
        }
    }
    drawn
}

/// Legend line of the lifelines at height `y` of the side panel.
pub(crate) fn lifeline_legend(pen: &mut Pen, x: f64, y: f64) {
    pen.poly(
        layer::LIFELINE,
        vec![[x + 0.5, y], [x + 5.5, y]],
        false,
        Some(LIFELINE_INK),
        None,
        0.7,
    );
    for px in [x + 0.5, x + 5.5] {
        pen.poly(
            layer::LIFELINE,
            vec![
                [px - 0.6, y - 0.6],
                [px + 0.6, y - 0.6],
                [px + 0.6, y + 0.6],
                [px - 0.6, y + 0.6],
            ],
            true,
            Some(LIFELINE_INK),
            Some(LIFELINE_INK),
            0.2,
        );
    }
    pen.text(
        [x + 8.0, y + 1.0],
        2.6,
        PlanAnchor::Start,
        PlanText::key("lifeline"),
    );
}

/// Legend line of the guardrails at height `y` of the side panel.
pub(crate) fn guardrail_legend(pen: &mut Pen, x: f64, y: f64) {
    pen.poly(
        layer::GUARDRAIL,
        vec![[x + 0.5, y], [x + 5.5, y]],
        false,
        Some(GUARDRAIL_INK),
        None,
        0.5,
    );
    for px in [x + 0.5, x + 5.5] {
        pen.circle(
            layer::GUARDRAIL,
            [px, y],
            0.5,
            GUARDRAIL_INK,
            Some(GUARDRAIL_INK),
        );
    }
    pen.text(
        [x + 8.0, y + 1.0],
        2.6,
        PlanAnchor::Start,
        PlanText::key("guardrail"),
    );
}

/// Obstacles on the roofs drawn; the number drawn.
pub(crate) fn obstacles(pen: &mut Pen, base: &Base, project: &Project) -> usize {
    use pv_model::ShadingObjectKind;
    let mut shapes: Vec<(Vec<[f64; 2]>, &str)> = Vec::new();
    for f in &project.roof_faces {
        if !base.faces.iter().any(|(id, _)| *id == f.id) {
            continue;
        }
        for o in f.outline.iter().flat_map(|o| o.obstacles.iter()) {
            let pts: Vec<[f64; 2]> = o
                .footprint_uv
                .iter()
                .map(|p| crate::plan(f, p[0], p[1]))
                .collect();
            if pts.len() >= 3 {
                shapes.push((pts, o.name.as_str()));
            }
        }
    }
    for o in &project.site.objects {
        if !matches!(
            o.kind,
            ShadingObjectKind::RoofFixture | ShadingObjectKind::Dormer
        ) || o.outline.len() < 3
        {
            continue;
        }
        let pts: Vec<[f64; 2]> = o.outline.iter().map(|p| [p[0], p[1]]).collect();
        #[allow(clippy::cast_precision_loss)]
        let n = pts.len() as f64;
        let c = [
            pts.iter().map(|p| p[0]).sum::<f64>() / n,
            pts.iter().map(|p| p[1]).sum::<f64>() / n,
        ];
        if base.faces.iter().any(|(_, face)| inside(face, c)) {
            shapes.push((pts, o.name.as_str()));
        }
    }
    for (pts, name) in &shapes {
        let sheet: Vec<[f64; 2]> = pts.iter().map(|p| base.sheet(*p)).collect();
        #[allow(clippy::cast_precision_loss)]
        let n = sheet.len() as f64;
        let c = [
            sheet.iter().map(|p| p[0]).sum::<f64>() / n,
            sheet.iter().map(|p| p[1]).sum::<f64>() / n,
        ];
        pen.poly(
            layer::OBSTACLES,
            sheet,
            true,
            Some(INK),
            Some(OBSTACLE_FILL),
            0.25,
        );
        if !name.trim().is_empty() {
            pen.text_full(
                layer::OBSTACLES,
                [c[0], c[1] + 0.6],
                1.6,
                PlanAnchor::Middle,
                INK,
                false,
                PlanText::plain(name.trim()),
            );
        }
    }
    shapes.len()
}

/// What [`dc_runs`] drew, for the legend.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Runs {
    pub dc_routes: usize,
    pub ac_routes: usize,
}

/// Point of the polyline `line` nearest `p` (plan).
fn nearest_on_line(line: &[[f64; 2]], p: [f64; 2]) -> Option<[f64; 2]> {
    let mut best: Option<(f64, [f64; 2])> = None;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l2 = dot(ab, ab);
        let t = if l2 > 0.0 {
            (dot([p[0] - a[0], p[1] - a[1]], ab) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let c = add(a, scale(ab, t));
        let d = (p[0] - c[0]).hypot(p[1] - c[1]);
        if best.is_none_or(|(e, _)| d < e) {
            best = Some((d, c));
        }
    }
    best.map(|(_, c)| c)
}

/// Cable routes, each string's runs to its DC route, the inverters and the board.
pub(crate) fn dc_runs(pen: &mut Pen, base: &Base, project: &Project) -> Runs {
    let mut runs = Runs::default();
    let routes = pv_electrical::routes::routes(project);
    for r in &routes {
        let (ink, width) = match r.kind {
            RouteKind::Dc => (DC_ROUTE_INK, 0.9),
            RouteKind::Ac => (AC_ROUTE_INK, 0.6),
        };
        let line: Vec<[f64; 2]> = r.points.iter().map(|p| base.sheet([p[0], p[1]])).collect();
        pen.poly(layer::ROUTES, line, false, Some(ink), None, width);
        match r.kind {
            RouteKind::Dc => runs.dc_routes += 1,
            RouteKind::Ac => runs.ac_routes += 1,
        }
    }
    for inv in &project.wiring.inverters {
        let route = routes
            .iter()
            .find(|r| r.inverter == inv.id && r.kind == RouteKind::Dc);
        let at = inv
            .position
            .or_else(|| route.and_then(|r| r.points.last().copied()));
        let Some(p) = at else {
            continue;
        };
        let target = [p[0], p[1]];
        let line: Vec<[f64; 2]> = route.map_or_else(
            || vec![target],
            |r| r.points.iter().map(|q| [q[0], q[1]]).collect(),
        );
        for s in project
            .wiring
            .strings
            .iter()
            .filter(|s| s.inverter == inv.id)
        {
            let ends = [s.modules.first(), s.modules.last()]
                .map(|m| m.and_then(|r| base.placed.get(r)).map(|m| m.centre));
            let [Some(first), Some(last)] = ends else {
                continue;
            };
            for (from, colour, shift) in [(first, PLUS, 0.0), (last, MINUS, 0.6)] {
                let join = if line.len() >= 2 {
                    nearest_on_line(&line, from).unwrap_or(target)
                } else {
                    target
                };
                let path: Vec<[f64; 2]> = if line.len() >= 2 {
                    vec![from, join]
                } else {
                    vec![from, [target[0], from[1]], target]
                };
                let path = path
                    .iter()
                    .map(|q| add(base.sheet(*q), [shift, shift]))
                    .collect();
                pen.poly(layer::DC_CABLES, path, false, Some(colour), None, 0.3);
            }
        }
        let c = base.sheet(target);
        pen.rect(
            layer::INVERTER,
            c[0] - 5.0,
            c[1] - 3.0,
            10.0,
            6.0,
            Some(WHITE),
        );
        pen.text_full(
            layer::INVERTER,
            [c[0], c[1] + 0.9],
            2.2,
            PlanAnchor::Middle,
            INK,
            true,
            PlanText::plain(inv.name.clone()),
        );
    }
    if let Some(b) = project.wiring.cabling.board_position {
        let c = base.sheet([b[0], b[1]]);
        pen.poly(
            layer::ROUTES,
            vec![
                [c[0] - 4.0, c[1] - 2.5],
                [c[0] + 4.0, c[1] - 2.5],
                [c[0] + 4.0, c[1] + 2.5],
                [c[0] - 4.0, c[1] + 2.5],
            ],
            true,
            Some(AC_ROUTE_INK),
            Some(WHITE),
            0.35,
        );
        pen.text_full(
            layer::ROUTES,
            [c[0], c[1] + 0.8],
            2.0,
            PlanAnchor::Middle,
            AC_ROUTE_INK,
            true,
            PlanText::key("boardShort"),
        );
    }
    runs
}

/// Legend lines of the cable routes from height `y` of the side panel; the height used.
pub(crate) fn routes_legend(pen: &mut Pen, runs: Runs, x: f64, y: f64) -> f64 {
    let mut ly = y;
    for (n, ink, width, key) in [
        (runs.dc_routes, DC_ROUTE_INK, 0.9, "dcRoute"),
        (runs.ac_routes, AC_ROUTE_INK, 0.6, "acRoute"),
    ] {
        if n == 0 {
            continue;
        }
        pen.poly(
            layer::ROUTES,
            vec![[x + 0.5, ly], [x + 5.5, ly]],
            false,
            Some(ink),
            None,
            width,
        );
        pen.text(
            [x + 8.0, ly + 1.0],
            2.6,
            PlanAnchor::Start,
            PlanText::key(key),
        );
        ly += 6.0;
    }
    ly - y
}

/// A dimension from `a` to `b` (sheet mm), `off` mm along the unit normal `n` (0: on the
/// measured line itself, no extension lines), labelled `text`.
fn dim(pen: &mut Pen, a: [f64; 2], b: [f64; 2], n: [f64; 2], off: f64, text: String) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy);
    if l < 1.0 {
        return;
    }
    let d = [dx / l, dy / l];
    let (pa, pb) = (add(a, scale(n, off)), add(b, scale(n, off)));
    if off > 0.0 {
        for (from, to) in [(a, pa), (b, pb)] {
            pen.poly(
                layer::DIMENSIONS,
                vec![add(from, scale(n, 0.8)), add(to, scale(n, 1.0))],
                false,
                Some(DIM_INK),
                None,
                0.13,
            );
        }
    }
    pen.poly(
        layer::DIMENSIONS,
        vec![pa, pb],
        false,
        Some(DIM_INK),
        None,
        0.18,
    );
    let tick = scale(add(d, n), 0.7 / std::f64::consts::SQRT_2);
    for p in [pa, pb] {
        pen.poly(
            layer::DIMENSIONS,
            vec![add(p, scale(tick, -1.0)), add(p, tick)],
            false,
            Some(DIM_INK),
            None,
            0.3,
        );
    }
    // Readable: the text never upside down.
    let mut angle = (-dy).atan2(dx).to_degrees();
    if angle > 90.0 {
        angle -= 180.0;
    } else if angle <= -90.0 {
        angle += 180.0;
    }
    let mid = scale(add(pa, pb), 0.5);
    // Above the line as read.
    let rad = angle.to_radians();
    let up = [-rad.sin(), -rad.cos()];
    pen.text_angle(
        layer::DIMENSIONS,
        add(mid, scale(up, 0.7)),
        2.0,
        PlanAnchor::Middle,
        DIM_INK,
        angle,
        PlanText::plain(text),
    );
}

fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
    }
    c
}

/// Distance from `o` along unit `d` to the first edge of `poly` (plan metres).
fn ray_hit(poly: &[[f64; 2]], o: [f64; 2], d: [f64; 2]) -> Option<f64> {
    let n = poly.len();
    let mut best: Option<f64> = None;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let den = d[0] * e[1] - d[1] * e[0];
        if den.abs() < 1e-12 {
            continue;
        }
        let w = [a[0] - o[0], a[1] - o[1]];
        let t = (w[0] * e[1] - w[1] * e[0]) / den;
        let u = (w[0] * d[1] - w[1] * d[0]) / den;
        if t > 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&u) {
            best = Some(best.map_or(t, |x: f64| x.min(t)));
        }
    }
    best
}

fn cm(m: f64) -> String {
    format!("{:.0}", m * 100.0)
}

/// Smallest passage dimensioned, m (module gaps inside a block are smaller).
const MIN_PASSAGE_M: f64 = 0.15;

/// Passages between rows of modules, per field (an east-west pair is one field): along both
/// axes of the modules, the clear gaps between bands of modules; each width (to the
/// centimetre) dimensioned once, across its first gap at the middle of the field. The widths
/// dimensioned, in metres.
pub(crate) fn passages(pen: &mut Pen, base: &Base, project: &Project) -> Vec<f64> {
    let mut out = Vec::new();
    for a in &project.arrays {
        let partner = a.layout.paired_with;
        if partner.is_some_and(|p| p < a.id) {
            continue;
        }
        let modules: Vec<&crate::strings::Placed> = base
            .placed
            .iter()
            .filter(|(r, _)| r.array == a.id || Some(r.array) == partner)
            .map(|(_, m)| m)
            .collect();
        let Some(first) = modules.first() else {
            continue;
        };
        let c = first.corners;
        for edge in [[c[1], c[0]], [c[3], c[0]]] {
            let (ex, ey) = (edge[0][0] - edge[1][0], edge[0][1] - edge[1][1]);
            let l = ex.hypot(ey);
            if l < 1e-6 {
                continue;
            }
            let n = [ex / l, ey / l];
            let u = [-n[1], n[0]];
            let mut bands: Vec<[f64; 2]> = modules
                .iter()
                .map(|m| {
                    let s = m.corners.map(|p| dot(p, n));
                    [
                        s.iter().copied().fold(f64::INFINITY, f64::min),
                        s.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    ]
                })
                .collect();
            bands.sort_by(|x, y| x[0].total_cmp(&y[0]));
            let (mut tlo, mut thi) = (f64::INFINITY, f64::NEG_INFINITY);
            for m in &modules {
                for p in m.corners {
                    tlo = tlo.min(dot(p, u));
                    thi = thi.max(dot(p, u));
                }
            }
            let t = (tlo + thi) / 2.0;
            let mut reach = bands[0][1];
            let mut seen: Vec<i64> = Vec::new();
            for b in &bands[1..] {
                let gap = b[0] - reach;
                if gap >= MIN_PASSAGE_M {
                    let key = (gap * 100.0).round() as i64;
                    if !seen.contains(&key) {
                        seen.push(key);
                        let at = |s: f64| base.sheet(add(scale(n, s), scale(u, t)));
                        let (pa, pb) = (at(reach), at(b[0]));
                        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
                        let pl = dx.hypot(dy).max(1e-9);
                        dim(pen, pa, pb, [dy / pl, -dx / pl], 0.0, cm(gap));
                        out.push(gap);
                    }
                }
                reach = reach.max(b[1]);
            }
        }
    }
    out
}

/// Dimensions of the roof faces and of the fields (centimetres).
pub(crate) fn dimensions(pen: &mut Pen, base: &Base, project: &Project) {
    passages(pen, base, project);
    for (_, ring) in &base.faces {
        let paper: Vec<[f64; 2]> = ring.iter().map(|p| base.sheet(*p)).collect();
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len < 0.3 {
                continue;
            }
            let (pa, pb) = (paper[i], paper[(i + 1) % paper.len()]);
            let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
            let l = dx.hypot(dy);
            if l < 1e-9 {
                continue;
            }
            let mut n = [dy / l, -dx / l];
            let mid = scale(add(pa, pb), 0.5);
            if inside(&paper, add(mid, scale(n, 0.5))) {
                n = scale(n, -1.0);
            }
            dim(pen, pa, pb, n, 5.0, cm(len));
        }
    }
    for a in &project.arrays {
        // An east-west pair is one field: dimensioned once, with both halves.
        let partner = a.layout.paired_with;
        if partner.is_some_and(|p| p < a.id) {
            continue;
        }
        // In view metres: extents along the sheet's axes.
        let corners: Vec<[f64; 2]> = base
            .placed
            .iter()
            .filter(|(r, _)| r.array == a.id || Some(r.array) == partner)
            .flat_map(|(_, m)| m.corners)
            .map(|p| base.view(p))
            .collect();
        if corners.is_empty() {
            continue;
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &corners {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let at = |p: [f64; 2]| base.sheet(base.unview(p));
        // Extents, outside the field (top and left of the sheet).
        dim(
            pen,
            at([lo[0], hi[1]]),
            at([hi[0], hi[1]]),
            [0.0, -1.0],
            3.0,
            cm(hi[0] - lo[0]),
        );
        dim(
            pen,
            at([lo[0], lo[1]]),
            at([lo[0], hi[1]]),
            [-1.0, 0.0],
            3.0,
            cm(hi[1] - lo[1]),
        );
        // Distance to the roof edge on each side.
        let Some((_, ring)) = base.faces.iter().find(|(f, _)| *f == a.roof_face_id) else {
            continue;
        };
        let cx = (lo[0] + hi[0]) / 2.0;
        let cy = (lo[1] + hi[1]) / 2.0;
        for (o, d) in [
            ([cx, hi[1]], [0.0, 1.0]),
            ([cx, lo[1]], [0.0, -1.0]),
            ([hi[0], cy], [1.0, 0.0]),
            ([lo[0], cy], [-1.0, 0.0]),
        ] {
            // Rays along the sheet's axes, cast on the plan.
            let (o, dv) = (base.unview(o), d);
            let d = base.unview(dv);
            if let Some(t) = ray_hit(ring, o, d).filter(|t| *t > 0.05) {
                let (pa, pb) = (base.sheet(o), base.sheet(add(o, scale(d, t))));
                // Normal on paper: the axis turned a quarter.
                let n = [dv[1], dv[0]];
                dim(pen, pa, pb, n, 0.0, cm(t));
            }
        }
    }
}

/// Side view of a field's mounting system: its own profile, the K2 product its name gives,
/// or generic heights.
fn section_profile(project: &Project, a: &PanelArray) -> SectionProfile {
    a.mounting
        .and_then(|id| project.component(id))
        .and_then(|s| match &s.component.spec {
            ComponentSpec::MountingSystem(m) => m.section.clone().or_else(|| {
                SectionProfile::for_model(&s.component.model)
                    .or_else(|| SectionProfile::for_model(&s.component.label))
            }),
            _ => None,
        })
        .unwrap_or_else(SectionProfile::generic)
}

const CARDINALS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

/// Cardinal key of an azimuth (0 north, 90 east).
#[must_use]
pub fn cardinal(az: f64) -> &'static str {
    let i = (az.rem_euclid(360.0) / 45.0).round() as usize % 8;
    CARDINALS[i]
}

/// Sections at the end of each line of modules of the fields on flat faces (< 5°).
/// `ballasted`: fields drawn with a ballast block.
#[allow(clippy::too_many_lines)]
pub(crate) fn sections(pen: &mut Pen, base: &Base, project: &Project, ballasted: &[ArrayId]) {
    for a in &project.arrays {
        let Some(face) = project.roof_faces.iter().find(|f| f.id == a.roof_face_id) else {
            continue;
        };
        if face.tilt_deg >= 5.0 {
            continue;
        }
        let refs: Vec<_> = base
            .placed
            .iter()
            .filter(|(r, _)| r.array == a.id)
            .collect();
        if refs.is_empty()
            || !project
                .modules
                .iter()
                .any(|m| m.array_id == a.id && m.state == ModuleState::Active)
        {
            continue;
        }
        let az = face.azimuth_deg + a.azimuth_offset_deg;
        let f = [az.to_radians().sin(), az.to_radians().cos()];
        // Along the lines, pointing up the sheet (north first, then east).
        let mut r = [-f[1], f[0]];
        let rv = base.view(r);
        if rv[1] < -1e-9 || (rv[1].abs() <= 1e-9 && rv[0] < 0.0) {
            r = scale(r, -1.0);
        }
        let first = refs[0].1;
        let along: Vec<f64> = first.corners.iter().map(|p| dot(*p, f)).collect();
        let depth = along.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - along.iter().copied().fold(f64::INFINITY, f64::min);
        let tilt = a.tilt_on_roof_deg.to_radians();
        let rise = if tilt.cos() > 1e-6 {
            depth * tilt.tan()
        } else {
            0.0
        };
        // Lines: modules with the same position across them.
        let mut lines: std::collections::BTreeMap<i64, Vec<&crate::strings::Placed>> =
            std::collections::BTreeMap::new();
        for (_, m) in &refs {
            let key = (dot(m.centre, f) / 0.05).round() as i64;
            lines.entry(key).or_default().push(m);
        }
        let k = SECTION_HEIGHT_SCALE;
        let profile = section_profile(project, a);
        let block = ballasted.contains(&a.id);
        let last = lines.len().saturating_sub(1);
        for (li, ms) in lines.values().enumerate() {
            let s0 = ms.iter().map(|m| dot(m.centre, f)).sum::<f64>() / ms.len() as f64;
            let end = ms
                .iter()
                .flat_map(|m| m.corners.iter())
                .map(|p| dot(*p, r))
                .fold(f64::NEG_INFINITY, f64::max)
                + 0.5;
            let at = |s: f64, t: f64| base.sheet(add(scale(f, s0 + s), scale(r, end + t * k)));
            let h = depth / 2.0;
            let h0 = profile.low_edge_m;
            let rail = profile.base_height_m;
            // Base rail.
            pen.poly(
                layer::SECTION,
                vec![
                    at(-h - 0.05, 0.0),
                    at(h + 0.05, 0.0),
                    at(h + 0.05, rail),
                    at(-h - 0.05, rail),
                ],
                true,
                Some(INK),
                Some(SECTION_STEEL),
                0.1,
            );
            // Legs: low (front) and high (rear) edges.
            let low = h0;
            let high = h0 + rise;
            for (s, top) in [(h - 0.08, low), (-h + 0.08, high - 0.08 * tilt.tan())] {
                pen.poly(
                    layer::SECTION,
                    vec![at(s, rail), at(s, top)],
                    false,
                    Some(INK),
                    None,
                    0.2,
                );
            }
            // Module, facing `f`: low edge on the +f side.
            let th = 0.04;
            pen.poly(
                layer::SECTION,
                vec![at(h, low), at(-h, high), at(-h, high + th), at(h, low + th)],
                true,
                Some(INK),
                Some(SECTION_MODULE),
                0.12,
            );
            if block {
                pen.poly(
                    layer::SECTION,
                    vec![
                        at(-0.2, rail),
                        at(0.2, rail),
                        at(0.2, rail + 0.1),
                        at(-0.2, rail + 0.1),
                    ],
                    true,
                    Some(INK),
                    Some(SECTION_BLOCK),
                    0.1,
                );
            }
            // The side it faces, once per field: beyond its outermost line on that side.
            if li == last {
                pen.text_full(
                    layer::SECTION,
                    add(at(h + 0.6, h0), [0.0, 0.8]),
                    2.2,
                    PlanAnchor::Middle,
                    INK,
                    true,
                    PlanText::key(&format!("cardinal.{}", cardinal(az))),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cardinal_points() {
        assert_eq!(cardinal(90.0), "E");
        assert_eq!(cardinal(270.0), "W");
        assert_eq!(cardinal(180.0 + 90.0 + 360.0), "W");
        assert_eq!(cardinal(-90.0), "W");
        assert_eq!(cardinal(10.0), "N");
    }

    #[test]
    fn ray_hits_the_nearest_edge() {
        let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert!((ray_hit(&sq, [5.0, 5.0], [1.0, 0.0]).unwrap() - 5.0).abs() < 1e-9);
        assert!((ray_hit(&sq, [2.0, 5.0], [-1.0, 0.0]).unwrap() - 2.0).abs() < 1e-9);
        assert!(inside(&sq, [5.0, 5.0]) && !inside(&sq, [11.0, 5.0]));
    }
}
