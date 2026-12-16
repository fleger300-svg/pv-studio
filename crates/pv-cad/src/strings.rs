//! House-format string plan (Younergy Â« Plan de string Â»): an A3 sheet in millimetres, y
//! down, that the front end renders as SVG and DXF.
//!
//! - the roof faces that carry modules (and the other faces of their buildings);
//! - every active module filled with its string's colour: one hue per MPPT, lighter shades
//!   for the further strings of the same MPPT (the colleague's Â« distinct Â» palette, side A
//!   for odd inverters, side B for even ones); modules on no string stay white;
//! - the string's wire through the module centres in string order, a red Â« + Â» terminal at
//!   its first module and a blue Â« âˆ’ Â» one at its last, both labelled `inverter.mppt.string`;
//! - a dark square on each module that carries an optimizer;
//! - a north arrow, one table per inverter (MPPT, colour, `strings x modules`) and a legend;
//! - the title block (cartouche) at the bottom: project, address, revision row, project
//!   number, plan type, installation type, modules, DC power, building, altitude, page,
//!   free scale, company address.
//!
//! The plan is scaled to fit (Â« Ã©chelle libre Â»). Texts are plain strings or i18n keys
//! (`stringPlan.â€¦`) that the front end translates.

use std::collections::{BTreeMap, HashMap};

use pv_model::component::ComponentSpec;
use pv_model::{ErrorParam, ModuleId, ModuleRef, ModuleState, Project, RoofFace, RoofFaceId};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::plan;

/// Sheet size (A3 landscape), mm.
pub const SHEET: [f64; 2] = [420.0, 297.0];
const MARGIN: f64 = 5.0;
/// Drawing area of the plan (x0, y0, x1, y1).
pub(crate) const AREA: [f64; 4] = [12.0, 12.0, 308.0, 246.0];
/// Right column (north arrow, tables, legend).
pub(crate) const SIDE_X: f64 = 316.0;
pub(crate) const SIDE_W: f64 = 94.0;
/// Top of the title block.
pub(crate) const CARTOUCHE_Y: f64 = 252.0;

/// Company address of the title block (under the logo).
pub const COMPANY_ADDRESS: [&str; 2] = ["Route de Marcolet 37", "1023 Crissier"];

/// Plus / minus terminal colours (stringforge `layers.yaml`).
pub const PLUS: &str = "#D21414";
pub const MINUS: &str = "#143CD2";
pub(crate) const INK: &str = "#000000";
pub(crate) const GREY: &str = "#8A8F98";
pub(crate) const WHITE: &str = "#FFFFFF";
/// Optimizer marker.
const OPTIMIZER_FILL: &str = "#2B2B2B";

/// Â« distinct Â» palette of stringforge: one colour per MPPT.
pub const SIDE_A: [&str; 8] = [
    "#D7263D", "#F46036", "#F9C80E", "#9B2335", "#C77D18", "#FF8C61", "#E8A33D", "#8C4A1E",
];
pub const SIDE_B: [&str; 8] = [
    "#1B998B", "#2E86DE", "#3FB950", "#6A4C93", "#00B4D8", "#1D3557", "#8AC926", "#5E60CE",
];
/// Lightness added per further string of the same MPPT.
const LIGHTNESS_STEP: f64 = 0.17;

/// Layer names (English, DXF).
pub mod layer {
    pub const ROOF: &str = "PV-ROOF";
    pub const MODULES: &str = "PV-MODULES";
    pub const STRING_COLOR: &str = "PV-STRING-COLOR";
    pub const UNUSED: &str = "PV-UNUSED-MODULES";
    pub const WIRING: &str = "PV-STRING-WIRING";
    pub const POLARITY: &str = "PV-POLARITY";
    pub const LABELS: &str = "PV-STRING-LABELS";
    pub const TABLE: &str = "PV-TABLE";
    pub const NORTH: &str = "PV-NORTH";
    pub const FRAME: &str = "PV-FRAME";
    pub const TEXT: &str = "PV-TEXT";
    pub const LOGO: &str = "PV-LOGO";
    /// Module optimizers (a dark square on each optimised module).
    pub const OPTIMIZER: &str = "PV-OPTIMIZER";
    pub const ALL: [&str; 12] = [
        ROOF,
        MODULES,
        STRING_COLOR,
        UNUSED,
        WIRING,
        POLARITY,
        LABELS,
        TABLE,
        NORTH,
        FRAME,
        TEXT,
        LOGO,
    ];
}

/// A text: plain, or an i18n key with parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PlanText {
    Plain {
        value: String,
    },
    Key {
        key: String,
        params: BTreeMap<String, ErrorParam>,
    },
}

impl PlanText {
    pub(crate) fn plain(s: impl Into<String>) -> Self {
        Self::Plain { value: s.into() }
    }

    pub(crate) fn key(name: &str) -> Self {
        Self::Key {
            key: format!("stringPlan.{name}"),
            params: BTreeMap::new(),
        }
    }

    #[must_use]
    pub(crate) fn with(mut self, name: &str, v: ErrorParam) -> Self {
        if let Self::Key { params, .. } = &mut self {
            params.insert(name.into(), v);
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PlanAnchor {
    Start,
    Middle,
    End,
}

/// One drawing primitive (sheet millimetres, y down; colours `#RRGGBB`).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum PlanItem {
    Poly {
        layer: String,
        points: Vec<[f64; 2]>,
        closed: bool,
        #[specta(optional)]
        stroke: Option<String>,
        #[specta(optional)]
        fill: Option<String>,
        width: f64,
    },
    /// Filled region of several rings, even-odd (holes inside letters).
    Shape {
        layer: String,
        rings: Vec<Vec<[f64; 2]>>,
        fill: String,
    },
    Circle {
        layer: String,
        c: [f64; 2],
        r: f64,
        #[specta(optional)]
        stroke: Option<String>,
        #[specta(optional)]
        fill: Option<String>,
    },
    Text {
        layer: String,
        at: [f64; 2],
        size: f64,
        anchor: PlanAnchor,
        color: String,
        bold: bool,
        text: PlanText,
        /// Degrees, counter-clockwise as seen on the sheet (0: horizontal).
        angle: f64,
    },
}

/// One string of the plan (for the view's list).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanString {
    /// `inverter.mppt.string`, 1-based.
    pub label: String,
    pub color: String,
    pub modules: u32,
}

/// The sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StringPlan {
    pub width: f64,
    pub height: f64,
    /// Sheet millimetres per plan metre (hand dimensions measure with it).
    pub scale: f64,
    pub items: Vec<PlanItem>,
    pub strings: Vec<PlanString>,
    /// Active modules on no string.
    pub unstrung: u32,
    /// Continuation sheets (pages 2…): the inverter tables that did not fit beside the plan.
    pub more_pages: Vec<Vec<PlanItem>>,
}

/// What the title block shows besides the project's own facts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanTitle {
    pub date: String,
    pub author: String,
    pub project_no: String,
    /// Revision index (`A`, `B`, â€¦).
    pub index: String,
    pub description: String,
    /// Turn the plan so the main roof lies square on the sheet (the north arrow turns
    /// with it); otherwise north up.
    pub align_roof: bool,
}

pub(crate) struct Pen {
    pub items: Vec<PlanItem>,
}

impl Pen {
    pub(crate) fn poly(
        &mut self,
        layer: &str,
        points: Vec<[f64; 2]>,
        closed: bool,
        stroke: Option<&str>,
        fill: Option<&str>,
        width: f64,
    ) {
        self.items.push(PlanItem::Poly {
            layer: layer.into(),
            points,
            closed,
            stroke: stroke.map(Into::into),
            fill: fill.map(Into::into),
            width,
        });
    }

    pub(crate) fn rect(&mut self, layer: &str, x: f64, y: f64, w: f64, h: f64, fill: Option<&str>) {
        self.poly(
            layer,
            vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
            true,
            Some(INK),
            fill,
            0.25,
        );
    }

    pub(crate) fn line(&mut self, layer: &str, a: [f64; 2], b: [f64; 2], width: f64) {
        self.poly(layer, vec![a, b], false, Some(INK), None, width);
    }

    pub(crate) fn circle(
        &mut self,
        layer: &str,
        c: [f64; 2],
        r: f64,
        stroke: &str,
        fill: Option<&str>,
    ) {
        self.items.push(PlanItem::Circle {
            layer: layer.into(),
            c,
            r,
            stroke: Some(stroke.into()),
            fill: fill.map(Into::into),
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_full(
        &mut self,
        layer: &str,
        at: [f64; 2],
        size: f64,
        anchor: PlanAnchor,
        color: &str,
        bold: bool,
        text: PlanText,
    ) {
        self.items.push(PlanItem::Text {
            layer: layer.into(),
            at,
            size,
            anchor,
            color: color.into(),
            bold,
            text,
            angle: 0.0,
        });
    }

    /// A text turned by `angle` degrees (counter-clockwise as seen on the sheet).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_angle(
        &mut self,
        layer: &str,
        at: [f64; 2],
        size: f64,
        anchor: PlanAnchor,
        color: &str,
        angle: f64,
        text: PlanText,
    ) {
        self.items.push(PlanItem::Text {
            layer: layer.into(),
            at,
            size,
            anchor,
            color: color.into(),
            bold: false,
            text,
            angle,
        });
    }

    pub(crate) fn text(&mut self, at: [f64; 2], size: f64, anchor: PlanAnchor, text: PlanText) {
        self.text_full(layer::TEXT, at, size, anchor, INK, false, text);
    }
}

/// `#RRGGBB` lightened by `amount` of HSL lightness (capped at 0.9).
#[must_use]
pub fn lighten(hex: &str, amount: f64) -> String {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    let [r, g, b] = [(v >> 16) & 255, (v >> 8) & 255, v & 255].map(|c| f64::from(c) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let (h, s) = if d == 0.0 {
        (0.0, 0.0)
    } else {
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if (max - r).abs() < f64::EPSILON {
            ((g - b) / d).rem_euclid(6.0)
        } else if (max - g).abs() < f64::EPSILON {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s)
    };
    let l = (l + amount).min(0.9);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{:02X}{:02X}{:02X}", to(r), to(g), to(b))
}

/// Colour of string `k` (0-based) of MPPT `mppt` (0-based) on inverter `inv` (0-based).
#[must_use]
pub fn string_color(inv: usize, mppt: usize, k: usize) -> String {
    let side = if inv.is_multiple_of(2) {
        SIDE_A
    } else {
        SIDE_B
    };
    let base = side[mppt % side.len()];
    if k == 0 {
        base.to_string()
    } else {
        lighten(base, LIGHTNESS_STEP * k as f64)
    }
}

/// A string as drawn: its label, colour and modules in string order.
struct Drawn<'a> {
    inv: usize,
    mppt: u32,
    label: String,
    color: String,
    modules: &'a [ModuleRef],
}

/// Smallest table row, mm; below it the tables go on to continuation sheets.
const MIN_ROW_H: f64 = 3.0;
/// Table row on paged sheets, mm.
const PAGED_ROW_H: f64 = 4.0;

/// One row of the inverter tables.
enum TableRow {
    /// Inverter number, model, « continued ».
    Head(usize, String, bool),
    String {
        inv: usize,
        model: String,
        /// The MPPT, on its first string.
        mppt: Option<u32>,
        label: String,
        color: String,
        text: String,
    },
    Gap,
}

/// Where tables go: a column of a sheet.
struct TableSlot {
    page: usize,
    x: f64,
    top: f64,
    bottom: f64,
}

fn page_pen<'a>(first: &'a mut Pen, more: &'a mut [Pen], page: usize) -> &'a mut Pen {
    if page == 0 {
        first
    } else {
        &mut more[page - 1]
    }
}

fn draw_row(pen: &mut Pen, x0: f64, y: f64, row_h: f64, row: &TableRow) {
    let cols = [22.0, 38.0, SIDE_W - 60.0];
    match row {
        TableRow::Gap => {}
        TableRow::Head(ii, model, continued) => {
            pen.rect(layer::TABLE, x0, y, SIDE_W, row_h, None);
            pen.text_full(
                layer::TABLE,
                [x0 + 1.5, y + row_h * 0.7],
                (row_h * 0.5).min(2.8),
                PlanAnchor::Start,
                INK,
                true,
                PlanText::key(if *continued {
                    "inverterContinued"
                } else {
                    "inverter"
                })
                .with("n", ErrorParam::Number((ii + 1) as f64))
                .with("model", ErrorParam::Text(model.clone())),
            );
        }
        TableRow::String {
            mppt,
            label,
            color,
            text,
            ..
        } => {
            let mut x = x0;
            for w in cols {
                pen.rect(layer::TABLE, x, y, w, row_h, None);
                x += w;
            }
            let size = (row_h * 0.5).min(2.6);
            if let Some(m) = mppt {
                pen.text_full(
                    layer::TABLE,
                    [x0 + 1.5, y + row_h * 0.7],
                    size,
                    PlanAnchor::Start,
                    INK,
                    false,
                    PlanText::key("mppt").with("n", ErrorParam::Number(f64::from(m + 1))),
                );
            }
            pen.rect(
                layer::TABLE,
                x0 + cols[0] + 1.0,
                y + 0.6,
                cols[1] - 2.0,
                row_h - 1.2,
                Some(color),
            );
            pen.text_full(
                layer::TABLE,
                [x0 + cols[0] + cols[1] / 2.0, y + row_h * 0.7],
                size,
                PlanAnchor::Middle,
                INK,
                true,
                PlanText::plain(label.clone()),
            );
            pen.text_full(
                layer::TABLE,
                [x0 + cols[0] + cols[1] + 1.5, y + row_h * 0.7],
                size,
                PlanAnchor::Start,
                INK,
                false,
                PlanText::plain(text.clone()),
            );
        }
    }
}

/// Module rectangle in plan metres (counter-clockwise corners) and its centre.
pub(crate) struct Placed {
    pub corners: [[f64; 2]; 4],
    pub centre: [f64; 2],
}

/// What every sheet shares: the active modules and roof faces in plan metres, and the fit of
/// the plan into the drawing area (north up).
pub(crate) struct Base {
    pub placed: HashMap<ModuleRef, Placed>,
    pub ids: HashMap<ModuleId, ModuleRef>,
    /// Faces drawn: those of the buildings that carry modules (all faces without modules).
    pub faces: Vec<(RoofFaceId, Vec<[f64; 2]>)>,
    pub module_short_m: f64,
    pub scale: f64,
    mid: [f64; 2],
    /// Turn of the plan on the sheet, radians counter-clockwise (0: north up).
    turn: f64,
}

impl Base {
    pub fn of(project: &Project, align_roof: bool) -> Self {
        let mut placed = HashMap::new();
        let mut ids = HashMap::new();
        let mut module_short_m = f64::INFINITY;
        for a in &project.arrays {
            let Some(face) = project.roof_faces.iter().find(|f| f.id == a.roof_face_id) else {
                continue;
            };
            let (hu, hv) = a.half_footprint();
            module_short_m = module_short_m.min(2.0 * hu.min(hv));
            for m in project
                .modules
                .iter()
                .filter(|m| m.array_id == a.id && m.state == ModuleState::Active)
            {
                let r = ModuleRef {
                    array: a.id,
                    row: m.row,
                    col: m.col,
                };
                ids.insert(m.id, r);
                placed.insert(
                    r,
                    Placed {
                        corners: [
                            plan(face, m.u - hu, m.v - hv),
                            plan(face, m.u + hu, m.v - hv),
                            plan(face, m.u + hu, m.v + hv),
                            plan(face, m.u - hu, m.v + hv),
                        ],
                        centre: plan(face, m.u, m.v),
                    },
                );
            }
        }
        let used: Vec<_> = project
            .arrays
            .iter()
            .filter(|a| placed.keys().any(|r| r.array == a.id))
            .map(|a| a.roof_face_id)
            .collect();
        let buildings: Vec<_> = project
            .roof_faces
            .iter()
            .filter(|f| used.contains(&f.id))
            .map(|f| f.building_id)
            .collect();
        let faces: Vec<(RoofFaceId, Vec<[f64; 2]>)> = project
            .roof_faces
            .iter()
            .filter(|f| buildings.is_empty() || buildings.contains(&f.building_id))
            .map(|f| (f.id, face_outline(f)))
            .collect();
        let turn = if align_roof {
            roof_turn(&faces, &placed)
        } else {
            0.0
        };
        let rot = |p: [f64; 2]| {
            let (sn, cs) = turn.sin_cos();
            [p[0] * cs - p[1] * sn, p[0] * sn + p[1] * cs]
        };
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let inverters: Vec<[f64; 2]> = project
            .wiring
            .inverters
            .iter()
            .filter_map(|i| i.position.map(|p| [p[0], p[1]]))
            .collect();
        for p in faces
            .iter()
            .flat_map(|f| f.1.iter())
            .chain(placed.values().flat_map(|m: &Placed| m.corners.iter()))
            .chain(inverters.iter())
        {
            let p = rot(*p);
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let (aw, ah) = (AREA[2] - AREA[0], AREA[3] - AREA[1]);
        let (scale, mid) = if lo[0].is_finite() {
            let (bw, bh) = ((hi[0] - lo[0]).max(1.0), (hi[1] - lo[1]).max(1.0));
            (
                (aw / bw).min(ah / bh) * 0.94,
                [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
            )
        } else {
            (1.0, [0.0, 0.0])
        };
        Self {
            placed,
            ids,
            faces,
            module_short_m,
            scale,
            mid,
            turn,
        }
    }

    /// Plan metres to view metres (the plan turned as on the sheet, x right, y up).
    pub fn view(&self, p: [f64; 2]) -> [f64; 2] {
        let (sn, cs) = self.turn.sin_cos();
        [p[0] * cs - p[1] * sn, p[0] * sn + p[1] * cs]
    }

    /// View metres to plan metres.
    pub fn unview(&self, p: [f64; 2]) -> [f64; 2] {
        let (sn, cs) = (-self.turn).sin_cos();
        [p[0] * cs - p[1] * sn, p[0] * sn + p[1] * cs]
    }

    /// Plan metres â†’ sheet millimetres.
    pub fn sheet(&self, p: [f64; 2]) -> [f64; 2] {
        let p = self.view(p);
        let cx = (AREA[0] + AREA[2]) / 2.0;
        let cy = (AREA[1] + AREA[3]) / 2.0;
        [
            cx + (p[0] - self.mid[0]) * self.scale,
            cy - (p[1] - self.mid[1]) * self.scale,
        ]
    }

    /// Sheet frame, right column rule, roof faces, north arrow and the sheet title
    /// (`stringPlan.<title_key>`).
    pub fn draw_frame(&self, pen: &mut Pen, title_key: &str) {
        pen.poly(
            layer::FRAME,
            vec![
                [MARGIN, MARGIN],
                [SHEET[0] - MARGIN, MARGIN],
                [SHEET[0] - MARGIN, SHEET[1] - MARGIN],
                [MARGIN, SHEET[1] - MARGIN],
            ],
            true,
            Some(INK),
            None,
            0.5,
        );
        pen.line(
            layer::FRAME,
            [SIDE_X - 4.0, MARGIN],
            [SIDE_X - 4.0, CARTOUCHE_Y],
            0.35,
        );
        for (_, f) in &self.faces {
            pen.poly(
                layer::ROOF,
                f.iter().map(|p| self.sheet(*p)).collect(),
                true,
                Some(INK),
                None,
                0.35,
            );
        }
        let nx = SIDE_X + SIDE_W - 12.0;
        // The arrow turns with the plan, about its middle.
        let (sn, cs) = self.turn.sin_cos();
        let arrow = [[nx, 12.0], [nx + 4.0, 26.0], [nx, 22.5], [nx - 4.0, 26.0]]
            .map(|p| {
                let (dx, dy) = (p[0] - nx, p[1] - 19.0);
                [nx + dx * cs + dy * sn, 19.0 - dx * sn + dy * cs]
            })
            .to_vec();
        pen.poly(layer::NORTH, arrow, true, Some(INK), Some(INK), 0.25);
        pen.text_full(
            layer::NORTH,
            [nx, 31.0],
            4.0,
            PlanAnchor::Middle,
            INK,
            true,
            PlanText::plain("N"),
        );
        pen.text_full(
            layer::TEXT,
            [SIDE_X, 16.0],
            5.0,
            PlanAnchor::Start,
            INK,
            true,
            PlanText::key(title_key),
        );
    }
}

/// Outline of a face in plan metres.
/// Turn that lays the main roof square on the sheet: the longest edge of the face with the
/// most modules (else the largest face) horizontal or vertical, whichever is the smaller
/// turn; radians counter-clockwise.
fn roof_turn(faces: &[(RoofFaceId, Vec<[f64; 2]>)], placed: &HashMap<ModuleRef, Placed>) -> f64 {
    let area = |ring: &[[f64; 2]]| {
        let n = ring.len();
        (0..n)
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            .abs()
            / 2.0
    };
    let inside = |ring: &[[f64; 2]], p: [f64; 2]| {
        let mut c = false;
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                c = !c;
            }
        }
        c
    };
    let weight = |r: &[[f64; 2]]| {
        let n = placed.values().filter(|m| inside(r, m.centre)).count();
        (n, area(r))
    };
    let main = faces.iter().max_by(|x, y| {
        let (a, b) = (weight(&x.1), weight(&y.1));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    let Some((_, ring)) = main else {
        return 0.0;
    };
    let n = ring.len();
    let len = |p: [f64; 2], q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    let Some((a, b)) = (0..n)
        .map(|i| (ring[i], ring[(i + 1) % n]))
        .max_by(|(a, b), (c, d)| len(*a, *b).total_cmp(&len(*c, *d)))
    else {
        return 0.0;
    };
    let alpha = (b[1] - a[1]).atan2(b[0] - a[0]);
    // Smallest turn putting that direction on an axis: in (-45 deg, 45 deg].
    let q = std::f64::consts::FRAC_PI_2;
    let mut t = (-alpha) % q;
    if t > q / 2.0 {
        t -= q;
    } else if t <= -q / 2.0 {
        t += q;
    }
    t
}

pub(crate) fn face_outline(f: &RoofFace) -> Vec<[f64; 2]> {
    let uv = f.outline.as_ref().map_or_else(
        || {
            vec![
                [0.0, 0.0],
                [f.width_m, 0.0],
                [f.width_m, f.height_m],
                [0.0, f.height_m],
            ]
        },
        |o| o.vertices_uv.clone(),
    );
    uv.iter().map(|p| plan(f, p[0], p[1])).collect()
}

pub(crate) fn number(v: f64) -> ErrorParam {
    ErrorParam::Number((v * 100.0).round() / 100.0)
}

/// The house string plan of `project`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn string_plan(project: &Project, title: &PlanTitle) -> StringPlan {
    // Strings, numbered like the rest of the app: inverter.mppt.string (1-based).
    let mut drawn: Vec<Drawn> = Vec::new();
    for (ii, inv) in project.wiring.inverters.iter().enumerate() {
        let mut ordinal: HashMap<u32, usize> = HashMap::new();
        for s in project
            .wiring
            .strings
            .iter()
            .filter(|s| s.inverter == inv.id)
        {
            let k = ordinal.entry(s.tracker).or_insert(0);
            drawn.push(Drawn {
                inv: ii,
                mppt: s.tracker,
                label: format!("{}.{}.{}", ii + 1, s.tracker + 1, *k + 1),
                color: string_color(ii, s.tracker as usize, *k),
                modules: &s.modules,
            });
            *k += 1;
        }
    }
    let optimised: std::collections::HashSet<ModuleRef> = project
        .wiring
        .strings
        .iter()
        .flat_map(|s| {
            s.modules
                .iter()
                .enumerate()
                .filter(|(i, _)| s.is_optimized(*i))
                .map(|(_, m)| *m)
        })
        .collect();
    let colour_of: HashMap<ModuleRef, usize> = drawn
        .iter()
        .enumerate()
        .flat_map(|(i, d)| d.modules.iter().map(move |m| (*m, i)))
        .collect();

    let base = Base::of(project, title.align_roof);
    let (placed, scale) = (&base.placed, base.scale);
    let module_short_m = base.module_short_m;
    let sheet = |p: [f64; 2]| base.sheet(p);
    let mut pen = Pen { items: Vec::new() };
    base.draw_frame(&mut pen, "planType");
    crate::annot::obstacles(&mut pen, &base, project);
    let guardrails = crate::annot::guardrails(&mut pen, &base, project);
    let lifelines = crate::annot::lifelines(&mut pen, &base, project);

    // Text height: 0.11 Ã— module width on paper (stringforge), kept legible.
    let h = if module_short_m.is_finite() {
        (0.11 * module_short_m * scale).clamp(1.2, 3.5)
    } else {
        2.0
    };

    // Modules: fill, outline, number within the string.
    let mut unstrung = 0;
    let mut refs: Vec<&ModuleRef> = placed.keys().collect();
    refs.sort_by_key(|r| (r.array, r.row, r.col));
    for r in refs {
        let m = &placed[r];
        let pts: Vec<[f64; 2]> = m.corners.iter().map(|p| sheet(*p)).collect();
        match colour_of.get(r) {
            Some(&i) => {
                let d = &drawn[i];
                pen.poly(
                    layer::STRING_COLOR,
                    pts,
                    true,
                    Some(INK),
                    Some(&d.color),
                    0.18,
                );
                let n = d.modules.iter().position(|x| x == r).unwrap_or(0) + 1;
                let c = sheet(m.centre);
                // Above the wire, which runs through the centre.
                let half = (m
                    .corners
                    .iter()
                    .map(|p| p[1])
                    .fold(f64::NEG_INFINITY, f64::max)
                    - m.corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min))
                    * scale
                    / 2.0;
                let size = (h * 0.9).min(half * 0.7);
                pen.text_full(
                    layer::LABELS,
                    [c[0], c[1] - 0.25 * half],
                    size,
                    PlanAnchor::Middle,
                    INK,
                    false,
                    PlanText::plain(n.to_string()),
                );
                if optimised.contains(r) {
                    // Under the wire, which runs through the centre.
                    let q = (h * 0.8).min(half * 0.45);
                    pen.poly(
                        layer::OPTIMIZER,
                        vec![
                            [c[0] - q / 2.0, c[1] + 0.3 * half],
                            [c[0] + q / 2.0, c[1] + 0.3 * half],
                            [c[0] + q / 2.0, c[1] + 0.3 * half + q],
                            [c[0] - q / 2.0, c[1] + 0.3 * half + q],
                        ],
                        true,
                        Some(INK),
                        Some(OPTIMIZER_FILL),
                        0.15,
                    );
                }
            }
            None => {
                unstrung += 1;
                pen.poly(layer::UNUSED, pts, true, Some(GREY), Some(WHITE), 0.18);
            }
        }
    }

    // Wires and terminals.
    let r_term = 1.6 * h * 0.6;
    for d in &drawn {
        let centres: Vec<[f64; 2]> = d
            .modules
            .iter()
            .filter_map(|m| placed.get(m))
            .map(|m| sheet(m.centre))
            .collect();
        let (Some(&first), Some(&last)) = (centres.first(), centres.last()) else {
            continue;
        };
        let end = |a: [f64; 2], b: Option<&[f64; 2]>| -> [f64; 2] {
            // Out of the end module, away from its neighbour.
            let (dx, dy, dist) = match b {
                Some(b) => {
                    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
                    let l = dx.hypot(dy);
                    if l > 1e-9 {
                        (dx / l, dy / l, l)
                    } else {
                        (0.0, -1.0, 2.0 * r_term)
                    }
                }
                None => (0.0, -1.0, module_short_m * scale),
            };
            let t = (dist / 2.0).min(module_short_m * scale);
            [a[0] + dx * t, a[1] + dy * t]
        };
        let plus = end(first, centres.get(1));
        let minus = end(
            last,
            centres.len().checked_sub(2).and_then(|i| centres.get(i)),
        );
        let mut wire = vec![plus];
        wire.extend(centres.iter().copied());
        wire.push(minus);
        pen.poly(layer::WIRING, wire, false, Some(INK), None, 0.35);
        for (at, sign, colour) in [(plus, "+", PLUS), (minus, "-", MINUS)] {
            pen.circle(layer::POLARITY, at, r_term, colour, Some(colour));
            pen.text_full(
                layer::POLARITY,
                [at[0], at[1] + 0.35 * h],
                h,
                PlanAnchor::Middle,
                WHITE,
                true,
                PlanText::plain(sign),
            );
            pen.text_full(
                layer::LABELS,
                [at[0], at[1] - r_term - 0.4 * h],
                h,
                PlanAnchor::Middle,
                colour,
                true,
                PlanText::plain(d.label.clone()),
            );
        }
    }

    let runs = crate::annot::dc_runs(&mut pen, &base, project);
    crate::annot::dimensions(&mut pen, &base, project);

    // Inverter tables: in the side panel; when they no longer fit at a legible row height,
    // they go on to continuation sheets (four columns of tables each).
    let mut rows: Vec<TableRow> = Vec::new();
    for (ii, inv) in project.wiring.inverters.iter().enumerate() {
        let model = project
            .components
            .iter()
            .find(|c| c.component.id == inv.component)
            .map(|c| format!("{} {}", c.component.manufacturer, c.component.model))
            .unwrap_or_else(|| inv.name.clone());
        let model = model.trim().to_string();
        rows.push(TableRow::Head(ii, model.clone(), false));
        let mut last_mppt = None;
        for d in drawn.iter().filter(|d| d.inv == ii) {
            let opt = d.modules.iter().filter(|m| optimised.contains(m)).count();
            rows.push(TableRow::String {
                inv: ii,
                model: model.clone(),
                mppt: (last_mppt != Some(d.mppt)).then_some(d.mppt),
                label: d.label.clone(),
                color: d.color.clone(),
                text: if opt > 0 {
                    format!("1 x {} · {opt} opt.", d.modules.len())
                } else {
                    format!("1 x {}", d.modules.len())
                },
            });
            last_mppt = Some(d.mppt);
        }
        rows.push(TableRow::Gap);
    }
    let first_h = AREA[3] - 40.0 - 36.0;
    let fits = rows.len() as f64 * MIN_ROW_H <= first_h;
    let row_h = if fits {
        (first_h / rows.len().max(1) as f64).clamp(MIN_ROW_H, 6.0)
    } else {
        PAGED_ROW_H
    };
    let mut slots = vec![TableSlot {
        page: 0,
        x: SIDE_X,
        top: 40.0,
        bottom: if fits { f64::INFINITY } else { AREA[3] - 30.0 },
    }];
    let mut more: Vec<Pen> = Vec::new();
    let (mut slot, mut y) = (0, 40.0);
    let mut i = 0;
    while i < rows.len() {
        let row = &rows[i];
        let room = |y: f64, s: &TableSlot| ((s.bottom - y) / row_h).floor().max(0.0) as usize;
        let need = match row {
            // A heading keeps its first string.
            TableRow::Head(..) => 2,
            _ => 1,
        };
        if room(y, &slots[slot]) < need && !matches!(row, TableRow::Gap) {
            slot += 1;
            if slot == slots.len() {
                let page = more.len() + 1;
                more.push(Pen { items: Vec::new() });
                for k in 0..4 {
                    slots.push(TableSlot {
                        page,
                        x: AREA[0] + k as f64 * (SIDE_W + 6.0),
                        top: AREA[1] + 4.0,
                        bottom: CARTOUCHE_Y - 6.0,
                    });
                }
            }
            y = slots[slot].top;
            // Strings carried over: their inverter again, « continued ».
            if let TableRow::String { inv, model, .. } = row {
                let target = page_pen(&mut pen, &mut more, slots[slot].page);
                draw_row(
                    target,
                    slots[slot].x,
                    y,
                    row_h,
                    &TableRow::Head(*inv, model.clone(), true),
                );
                y += row_h;
            }
        }
        if matches!(row, TableRow::Gap) && (y - slots[slot].top).abs() < 1e-9 {
            i += 1;
            continue;
        }
        let target = page_pen(&mut pen, &mut more, slots[slot].page);
        draw_row(target, slots[slot].x, y, row_h, row);
        y += row_h;
        i += 1;
    }
    let pages = more.len() + 1;
    for (k, p) in more.iter_mut().enumerate() {
        p.poly(
            layer::FRAME,
            vec![
                [MARGIN, MARGIN],
                [SHEET[0] - MARGIN, MARGIN],
                [SHEET[0] - MARGIN, SHEET[1] - MARGIN],
                [MARGIN, SHEET[1] - MARGIN],
            ],
            true,
            Some(INK),
            None,
            0.5,
        );
        p.text_full(
            layer::TEXT,
            [AREA[0], 12.0],
            4.0,
            PlanAnchor::Start,
            INK,
            true,
            PlanText::key("tablesContinued"),
        );
        cartouche(p, project, title, placed.len(), "planType", (k + 2, pages));
    }
    let y = if slot == 0 { y } else { AREA[3] - 30.0 };

    // Legend.
    let mut ly = y.max(AREA[3] - 30.0);
    for (colour, sign, key) in [(PLUS, "+", "positive"), (MINUS, "-", "negative")] {
        pen.circle(
            layer::POLARITY,
            [SIDE_X + 3.0, ly],
            2.0,
            colour,
            Some(colour),
        );
        pen.text_full(
            layer::POLARITY,
            [SIDE_X + 3.0, ly + 1.0],
            2.6,
            PlanAnchor::Middle,
            WHITE,
            true,
            PlanText::plain(sign),
        );
        pen.text(
            [SIDE_X + 8.0, ly + 1.0],
            2.6,
            PlanAnchor::Start,
            PlanText::key(key),
        );
        ly += 6.0;
    }
    if !optimised.is_empty() {
        pen.poly(
            layer::OPTIMIZER,
            vec![
                [SIDE_X + 1.5, ly - 1.5],
                [SIDE_X + 4.5, ly - 1.5],
                [SIDE_X + 4.5, ly + 1.5],
                [SIDE_X + 1.5, ly + 1.5],
            ],
            true,
            Some(INK),
            Some(OPTIMIZER_FILL),
            0.15,
        );
        pen.text(
            [SIDE_X + 8.0, ly + 1.0],
            2.6,
            PlanAnchor::Start,
            PlanText::key("optimizer").with("count", ErrorParam::Number(optimised.len() as f64)),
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
    if unstrung > 0 {
        pen.poly(
            layer::UNUSED,
            vec![
                [SIDE_X + 0.5, ly - 2.0],
                [SIDE_X + 5.5, ly - 2.0],
                [SIDE_X + 5.5, ly + 2.0],
                [SIDE_X + 0.5, ly + 2.0],
            ],
            true,
            Some(GREY),
            Some(WHITE),
            0.25,
        );
        pen.text(
            [SIDE_X + 8.0, ly + 1.0],
            2.6,
            PlanAnchor::Start,
            PlanText::key("unstrung"),
        );
    }

    cartouche(
        &mut pen,
        project,
        title,
        placed.len(),
        "planType",
        (1, pages),
    );

    StringPlan {
        width: SHEET[0],
        height: SHEET[1],
        scale,
        items: pen.items,
        strings: drawn
            .iter()
            .map(|d| PlanString {
                label: d.label.clone(),
                color: d.color.clone(),
                modules: d.modules.len() as u32,
            })
            .collect(),
        unstrung,
        more_pages: more.into_iter().map(|p| p.items).collect(),
    }
}

/// The company logo, `width` mm wide, top-left at `at`.
pub(crate) fn logo(pen: &mut Pen, at: [f64; 2], width: f64) {
    let pts = crate::logo::RINGS.iter().flat_map(|r| r.iter());
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let s = width / (hi[0] - lo[0]);
    pen.items.push(PlanItem::Shape {
        layer: layer::LOGO.into(),
        rings: crate::logo::RINGS
            .iter()
            .map(|r| {
                r.iter()
                    .map(|p| [at[0] + (p[0] - lo[0]) * s, at[1] + (p[1] - lo[1]) * s])
                    .collect()
            })
            .collect(),
        fill: crate::logo::COLOR.into(),
    });
}

/// Title block along the bottom of the sheet.
#[allow(clippy::too_many_lines)]
pub(crate) fn cartouche(
    pen: &mut Pen,
    project: &Project,
    title: &PlanTitle,
    modules: usize,
    plan_type: &str,
    page: (usize, usize),
) {
    let y0 = CARTOUCHE_Y;
    let y1 = SHEET[1] - MARGIN;
    let x0 = MARGIN;
    let x1 = SHEET[0] - MARGIN;
    pen.line(layer::FRAME, [x0, y0], [x1, y0], 0.5);

    // Company block.
    let xa = 75.0;
    pen.line(layer::FRAME, [xa, y0], [xa, y1], 0.35);
    logo(pen, [x0 + 6.0, y0 + 4.0], xa - x0 - 12.0);
    for (i, l) in COMPANY_ADDRESS.iter().enumerate() {
        pen.text(
            [(x0 + xa) / 2.0, y0 + 30.0 + 4.5 * i as f64],
            2.6,
            PlanAnchor::Middle,
            PlanText::plain(*l),
        );
    }

    // Project and revision block.
    let xb = 235.0;
    pen.line(layer::FRAME, [xb, y0], [xb, y1], 0.35);
    pen.text_full(
        layer::FRAME,
        [xa + 3.0, y0 + 8.5],
        5.0,
        PlanAnchor::Start,
        INK,
        true,
        PlanText::plain(project.name.clone()),
    );
    let address = project
        .site
        .location
        .as_ref()
        .map(|l| l.label.clone())
        .unwrap_or_default();
    pen.text(
        [xa + 3.0, y0 + 15.5],
        2.8,
        PlanAnchor::Start,
        PlanText::plain(address),
    );
    let ry = y0 + 22.0;
    pen.line(layer::FRAME, [xa, ry], [xb, ry], 0.25);
    pen.line(layer::FRAME, [xa, ry + 6.0], [xb, ry + 6.0], 0.25);
    let widths = [18.0, 28.0, 40.0, xb - xa - 86.0];
    let heads = ["index", "date", "author", "description"];
    let description = if title.description.trim().is_empty() {
        PlanText::key("creation")
    } else {
        PlanText::plain(title.description.clone())
    };
    let values = [
        PlanText::plain(if title.index.trim().is_empty() {
            "A".to_string()
        } else {
            title.index.clone()
        }),
        PlanText::plain(title.date.clone()),
        PlanText::plain(title.author.clone()),
        description,
    ];
    let mut x = xa;
    for ((w, head), value) in widths.iter().zip(heads).zip(values) {
        if x > xa {
            pen.line(layer::FRAME, [x, ry], [x, y1], 0.25);
        }
        pen.text_full(
            layer::FRAME,
            [x + 1.5, ry + 4.2],
            2.0,
            PlanAnchor::Start,
            INK,
            true,
            PlanText::key(head),
        );
        pen.text([x + 1.5, ry + 12.0], 2.6, PlanAnchor::Start, value);
        x += w;
    }

    // Facts block: 3 columns Ã— 4 rows of caption + value.
    let module = project.arrays.iter().find_map(|a| {
        let id = a.module?;
        let c = project.components.iter().find(|c| c.component.id == id)?;
        let pmax = match &c.component.spec {
            ComponentSpec::Module(m) => m.electrical.as_ref().map(|e| e.pmax_w),
            _ => None,
        };
        Some((
            format!("{} {}", c.component.manufacturer, c.component.model),
            pmax,
        ))
    });
    let kwp: f64 = project
        .arrays
        .iter()
        .map(|a| {
            let pmax = a
                .module
                .and_then(|id| project.components.iter().find(|c| c.component.id == id))
                .and_then(|c| match &c.component.spec {
                    ComponentSpec::Module(m) => m.electrical.as_ref().map(|e| e.pmax_w),
                    _ => None,
                })
                .unwrap_or(0.0);
            let n = project
                .modules
                .iter()
                .filter(|m| m.array_id == a.id && m.state == ModuleState::Active)
                .count();
            pmax * n as f64 / 1000.0
        })
        .sum();
    let flat = project
        .arrays
        .iter()
        .filter_map(|a| project.roof_faces.iter().find(|f| f.id == a.roof_face_id))
        .all(|f| f.tilt_deg < 5.0);
    let building_names: Vec<String> = {
        let mut ids: Vec<_> = project
            .arrays
            .iter()
            .filter_map(|a| project.roof_faces.iter().find(|f| f.id == a.roof_face_id))
            .map(|f| f.building_id)
            .collect();
        ids.dedup();
        project
            .buildings
            .iter()
            .filter(|b| ids.contains(&b.id))
            .map(|b| b.name.clone())
            .collect()
    };
    let altitude = project
        .site
        .location
        .as_ref()
        .map_or_else(String::new, |l| format!("{:.0} m", l.altitude_m));
    let modules_text = match &module {
        Some((name, _)) => format!("{modules} x {}", name.trim()),
        None => modules.to_string(),
    };
    let cells: [(&str, PlanText, f64, f64, f64); 9] = [
        // (caption, value, column, row, column span)
        (
            "projectNo",
            PlanText::plain(title.project_no.clone()),
            0.0,
            0.0,
            1.0,
        ),
        ("planTypeCaption", PlanText::key(plan_type), 1.0, 0.0, 1.0),
        (
            "page",
            PlanText::plain(format!("{} | {}", page.0, page.1)),
            2.0,
            0.0,
            1.0,
        ),
        (
            "installType",
            PlanText::key(if flat {
                "installFlat"
            } else {
                "installPitched"
            }),
            0.0,
            1.0,
            1.0,
        ),
        ("modules", PlanText::plain(modules_text), 1.0, 1.0, 2.0),
        (
            "dcPower",
            PlanText::key("kwp").with("kwp", number(kwp)),
            0.0,
            2.0,
            1.0,
        ),
        (
            "building",
            PlanText::plain(building_names.join(", ")),
            1.0,
            2.0,
            1.0,
        ),
        ("altitude", PlanText::plain(altitude), 2.0, 2.0, 1.0),
        ("scaleCaption", PlanText::key("scale"), 0.0, 3.0, 3.0),
    ];
    let cw = (x1 - xb) / 3.0;
    let rh = (y1 - y0) / 4.0;
    for (caption, value, col, row, span) in cells {
        let x = xb + col * cw;
        let y = y0 + row * rh;
        pen.poly(
            layer::FRAME,
            vec![
                [x, y],
                [x + cw * span, y],
                [x + cw * span, y + rh],
                [x, y + rh],
            ],
            true,
            Some(INK),
            None,
            0.25,
        );
        pen.text_full(
            layer::FRAME,
            [x + 1.5, y + 3.2],
            1.8,
            PlanAnchor::Start,
            INK,
            true,
            PlanText::key(caption),
        );
        pen.text([x + 1.5, y + rh - 2.2], 2.6, PlanAnchor::Start, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_shades() {
        assert_eq!(string_color(0, 0, 0), "#D7263D");
        assert_eq!(string_color(1, 1, 0), "#2E86DE");
        let lighter = string_color(0, 0, 1);
        assert_ne!(lighter, "#D7263D");
        // Lighter: higher sum of channels.
        let sum = |h: &str| {
            let v = u32::from_str_radix(&h[1..], 16).unwrap();
            ((v >> 16) & 255) + ((v >> 8) & 255) + (v & 255)
        };
        assert!(sum(&lighter) > sum("#D7263D"));
        assert_eq!(lighten("#808080", 0.0), "#808080");
    }
}
