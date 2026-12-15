//! Single-line diagram of the installation as drawing primitives, in millimetres on an A3
//! landscape sheet (y down, as SVG; the DXF export flips it). Texts are messages the front
//! end translates (or plain designations: cables, models, ratings).
//!
//! One row per inverter, left to right: PV generator → combiner box (string fuses, DC surge
//! protection) → DC isolator → inverter (DC battery below) → AC line → breaker and RCD in
//! the main board. The board's busbar feeds up to the origin (surge protection, subscriber
//! breaker, meter, service fuse, grid) and right to the other circuits (AC battery, EV
//! charger). The PE / equipotential line runs along the bottom with the main earthing bar,
//! the foundation earth and every earthed part with its section.

use serde::Serialize;
use specta::Type;

use crate::cables::fmt;
use crate::engine::{CircuitKind, Device, DeviceId, Evaluation, Inputs, Status};
use crate::Msg;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Layer {
    /// DC conductors (red).
    Dc,
    /// AC conductors (black).
    Ac,
    /// PE / equipotential bonding (green).
    Pe,
    /// Devices and boxes.
    Device,
    Text,
    /// Sheet frame and title block.
    Frame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    Start,
    Middle,
    End,
}

/// A text: a message to translate or a plain designation.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Label {
    Plain(String),
    Msg(Msg),
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Item {
    Line {
        layer: Layer,
        a: [f64; 2],
        b: [f64; 2],
        dashed: bool,
    },
    Rect {
        layer: Layer,
        at: [f64; 2],
        size: [f64; 2],
        dashed: bool,
    },
    Circle {
        layer: Layer,
        c: [f64; 2],
        r: f64,
    },
    Text {
        layer: Layer,
        at: [f64; 2],
        size: f64,
        anchor: Anchor,
        text: Label,
    },
}

/// The diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Sld {
    pub width: f64,
    pub height: f64,
    pub items: Vec<Item>,
}

/// What the title block shows.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleBlock {
    pub project: String,
    pub address: String,
    pub date: String,
}

const TXT: f64 = 2.5;
const SMALL: f64 = 2.0;
const ROW: f64 = 62.0;
const BUS_X: f64 = 300.0;
const TOP: f64 = 62.0;

struct Pen {
    items: Vec<Item>,
}

impl Pen {
    fn line(&mut self, layer: Layer, a: [f64; 2], b: [f64; 2]) {
        self.items.push(Item::Line {
            layer,
            a,
            b,
            dashed: false,
        });
    }
    fn dashed(&mut self, layer: Layer, a: [f64; 2], b: [f64; 2]) {
        self.items.push(Item::Line {
            layer,
            a,
            b,
            dashed: true,
        });
    }
    fn rect(&mut self, layer: Layer, at: [f64; 2], size: [f64; 2]) {
        self.items.push(Item::Rect {
            layer,
            at,
            size,
            dashed: false,
        });
    }
    fn dashed_rect(&mut self, layer: Layer, at: [f64; 2], size: [f64; 2]) {
        self.items.push(Item::Rect {
            layer,
            at,
            size,
            dashed: true,
        });
    }
    fn text(&mut self, at: [f64; 2], size: f64, anchor: Anchor, text: Label) {
        self.items.push(Item::Text {
            layer: Layer::Text,
            at,
            size,
            anchor,
            text,
        });
    }
    fn plain(&mut self, at: [f64; 2], anchor: Anchor, s: impl Into<String>) {
        self.text(at, TXT, anchor, Label::Plain(s.into()));
    }
    fn small(&mut self, at: [f64; 2], anchor: Anchor, m: Label) {
        self.text(at, SMALL, anchor, m);
    }

    /// Breaker on a horizontal line at `x`: a contact opened upwards with a cross.
    fn breaker(&mut self, layer: Layer, x: f64, y: f64) {
        self.line(layer, [x - 4.0, y], [x - 2.0, y]);
        self.line(layer, [x - 2.0, y], [x + 2.5, y - 3.0]);
        self.line(Layer::Device, [x + 1.0, y - 1.0], [x + 3.0, y + 1.0]);
        self.line(Layer::Device, [x + 1.0, y + 1.0], [x + 3.0, y - 1.0]);
        self.line(layer, [x + 2.0, y], [x + 4.0, y]);
    }

    /// Isolating switch on a horizontal line at `x`.
    fn switch(&mut self, layer: Layer, x: f64, y: f64) {
        self.line(layer, [x - 4.0, y], [x - 2.0, y]);
        self.line(layer, [x - 2.0, y], [x + 2.5, y - 3.0]);
        self.line(Layer::Device, [x + 2.0, y - 1.0], [x + 2.0, y + 1.0]);
        self.line(layer, [x + 2.0, y], [x + 4.0, y]);
    }

    /// Fuse on a horizontal line at `x`.
    fn fuse(&mut self, layer: Layer, x: f64, y: f64) {
        self.rect(Layer::Device, [x - 3.0, y - 1.2], [6.0, 2.4]);
        self.line(layer, [x - 4.0, y], [x + 4.0, y]);
    }

    /// Surge protection hanging from `(x, y)` down to the PE line at `pe_y`.
    fn spd(&mut self, x: f64, y: f64, pe_y: f64, label: Label, section: Option<f64>) {
        self.line(Layer::Device, [x, y], [x, y + 4.0]);
        self.rect(Layer::Device, [x - 2.5, y + 4.0], [5.0, 7.0]);
        // Arrow of the varistor.
        self.line(Layer::Device, [x - 1.5, y + 9.5], [x + 1.5, y + 5.5]);
        self.small([x + 3.5, y + 8.0], Anchor::Start, label);
        self.line(Layer::Pe, [x, y + 11.0], [x, pe_y]);
        if let Some(s) = section {
            self.small(
                [x + 1.0, pe_y - 2.0],
                Anchor::Start,
                Label::Plain(format!("{} mm²", fmt(s))),
            );
        }
    }

    fn earth(&mut self, x: f64, y: f64) {
        self.line(Layer::Pe, [x - 3.0, y], [x + 3.0, y]);
        self.line(Layer::Pe, [x - 2.0, y + 1.0], [x + 2.0, y + 1.0]);
        self.line(Layer::Pe, [x - 1.0, y + 2.0], [x + 1.0, y + 2.0]);
    }
}

fn drawn(ev: &Evaluation, id: DeviceId, inv: Option<u32>) -> Option<&Device> {
    ev.device(id, inv).filter(|d| d.drawn())
}

fn spd_label(d: &Device) -> Label {
    Label::Msg(Msg::new("sld.spd").text(
        "type",
        match d.spd {
            Some(pv_model::SpdType::T1) => "1",
            Some(pv_model::SpdType::T2) | None => "2",
            Some(pv_model::SpdType::T12) => "1+2",
        },
    ))
}

fn pe_of(ev: &Evaluation, prefix: &str) -> Option<f64> {
    ev.earthing
        .nodes
        .iter()
        .find(|n| n.id.starts_with(prefix))
        .and_then(|n| n.pe_mm2)
}

/// Draws the diagram of an evaluated installation.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn draw(inputs: &Inputs, ev: &Evaluation, title: &TitleBlock) -> Sld {
    let s = &inputs.settings;
    let rows = inputs.inverters.len().max(1);
    let ev_circuit = ev.circuits.iter().find(|c| c.kind == CircuitKind::Ev);
    let bat_circuit = ev.circuits.iter().find(|c| c.kind == CircuitKind::Battery);
    let right_rows = usize::from(ev_circuit.is_some()) + usize::from(bat_circuit.is_some());
    #[allow(clippy::cast_precision_loss)]
    let body = (rows.max(right_rows) as f64) * ROW;
    let height = (TOP + body + 70.0).max(297.0);
    let width = 420.0;
    let pe_y = height - 50.0;
    let mut p = Pen { items: Vec::new() };

    // Frame.
    p.rect(Layer::Frame, [5.0, 5.0], [width - 10.0, height - 10.0]);
    p.text(
        [15.0, 16.0],
        5.0,
        Anchor::Start,
        Label::Msg(Msg::new("sld.title")),
    );

    let yc = |k: usize| {
        #[allow(clippy::cast_precision_loss)]
        let k = k as f64;
        TOP + 22.0 + k * ROW
    };
    let mut bus_top = f64::INFINITY;
    let mut bus_bottom = f64::NEG_INFINITY;

    for (k, inv) in inputs.inverters.iter().enumerate() {
        let ki = u32::try_from(k).unwrap_or(u32::MAX);
        let y = yc(k);
        let g = ev.generators.get(k);
        // PV generator.
        p.rect(Layer::Device, [15.0, y - 12.0], [40.0, 24.0]);
        p.line(Layer::Device, [15.0, y + 12.0], [55.0, y - 12.0]);
        p.plain([35.0, y - 15.0], Anchor::Middle, inv.name.clone());
        let kwp = f64::from(inv.n_modules) * inv.module.pmax_w / 1000.0;
        p.small(
            [35.0, y + 16.0],
            Anchor::Middle,
            Label::Msg(
                Msg::new("sld.generator")
                    .num("strings", f64::from(inv.n_strings))
                    .num("modules", f64::from(inv.modules_per_string))
                    .num("kwp", kwp),
            ),
        );
        if let Some(g) = g {
            p.small(
                [35.0, y + 19.0],
                Anchor::Middle,
                Label::Plain(g.string_cable.label.clone()),
            );
            p.small(
                [35.0, y + 22.0],
                Anchor::Middle,
                Label::Msg(
                    Msg::new("sld.voltages")
                        .num("voc", g.u_oc_cold_v.round())
                        .num("vmpp", g.u_mpp_hot_v.round()),
                ),
            );
        }
        // Structure bonding.
        p.line(Layer::Pe, [20.0, y + 12.0], [20.0, y + 13.5]);
        p.dashed(Layer::Pe, [20.0, y + 24.0], [20.0, pe_y]);
        if let Some(sec) = pe_of(ev, "pv_structure") {
            p.small(
                [21.0, pe_y - 2.0],
                Anchor::Start,
                Label::Plain(format!("{} mm²", fmt(sec))),
            );
        }

        // DC line to the inverter.
        p.line(Layer::Dc, [55.0, y], [175.0, y]);
        p.small([57.0, y - 2.0], Anchor::Start, Label::Plain("DC".into()));
        // Combiner box.
        if let Some(gak) = drawn(ev, DeviceId::CombinerBox, Some(ki)) {
            p.dashed_rect(Layer::Device, [65.0, y - 14.0], [50.0, 26.0]);
            p.small(
                [66.0, y - 15.5],
                Anchor::Start,
                Label::Msg(if gak.status == Status::Mandatory {
                    Msg::new("sld.gak")
                } else {
                    Msg::new("sld.gakStandard")
                }),
            );
            if let Some(f) = drawn(ev, DeviceId::StringFuses, Some(ki)) {
                p.fuse(Layer::Dc, 77.0, y);
                p.small(
                    [77.0, y - 3.0],
                    Anchor::Middle,
                    Label::Plain(format!("gPV {} A", fmt(f.rating_a.unwrap_or(0.0)))),
                );
            }
            p.spd(
                100.0,
                y,
                pe_y,
                Label::Msg(Msg::new("sld.spd").text("type", "1+2")),
                pe_of(ev, &format!("gak:{ki}")),
            );
        }
        // External DC surge protection at the inverter (not built in).
        if let Some(d) = drawn(ev, DeviceId::DcSpd, Some(ki)) {
            p.spd(
                128.0,
                y,
                pe_y,
                spd_label(d),
                pe_of(ev, &format!("spd:DcSpd:{ki}")),
            );
        }
        // External DC isolator.
        if drawn(ev, DeviceId::DcIsolator, Some(ki)).is_some() {
            p.switch(Layer::Dc, 145.0, y);
            p.small(
                [145.0, y - 5.0],
                Anchor::Middle,
                Label::Msg(Msg::new("sld.dcIsolator")),
            );
        }
        if let Some(g) = g {
            p.small(
                [163.0, y + 3.5],
                Anchor::Middle,
                Label::Plain(g.main_cable.label.replace(" – L = ", " ")),
            );
        }

        // Inverter.
        p.rect(Layer::Device, [175.0, y - 15.0], [30.0, 30.0]);
        p.line(Layer::Device, [175.0, y + 15.0], [205.0, y - 15.0]);
        p.plain([179.0, y - 8.0], Anchor::Start, "=");
        p.plain([201.0, y + 11.0], Anchor::End, "~");
        p.plain(
            [190.0, y - 17.0],
            Anchor::Middle,
            format!("{} {}", inv.facts.brand, inv.facts.model)
                .trim()
                .to_owned(),
        );
        let mut notes = Vec::new();
        if ev
            .device(DeviceId::DcIsolator, Some(ki))
            .is_some_and(|d| d.builtin)
        {
            notes.push(Msg::new("sld.builtinSwitch"));
        }
        if ev
            .device(DeviceId::DcSpd, Some(ki))
            .is_some_and(|d| d.builtin)
        {
            notes.push(Msg::new("sld.builtinDcSpd"));
        }
        if ev
            .device(DeviceId::AcSpdInverter, Some(ki))
            .is_some_and(|d| d.builtin)
        {
            notes.push(Msg::new("sld.builtinAcSpd"));
        }
        for (i, n) in notes.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let dy = 18.0 + 2.6 * i as f64;
            p.small([189.0, y + dy], Anchor::Middle, Label::Msg(n));
        }
        // Inverter PE (from its corner, clear of the notes under it).
        p.dashed(Layer::Pe, [208.0, y + 15.0], [208.0, pe_y]);
        p.line(Layer::Pe, [200.0, y + 15.0], [208.0, y + 15.0]);
        if let Some(sec) = pe_of(ev, &format!("inverter:{ki}")) {
            p.small(
                [209.0, pe_y - 6.0],
                Anchor::Start,
                Label::Plain(format!("{} mm²", fmt(sec))),
            );
        }

        // AC line to the board.
        p.line(Layer::Ac, [205.0, y], [BUS_X, y]);
        if let Some(d) = drawn(ev, DeviceId::AcSpdInverter, Some(ki)) {
            p.spd(
                218.0,
                y,
                pe_y,
                spd_label(d),
                pe_of(ev, &format!("spd:AcSpdInverter:{ki}")),
            );
        }
        let circuit = ev
            .circuits
            .iter()
            .find(|c| c.kind == CircuitKind::Inverter(ki));
        if let Some(c) = circuit.and_then(|c| c.cable.as_ref()) {
            p.small(
                [245.0, y - 2.0],
                Anchor::Middle,
                Label::Plain(c.label.clone()),
            );
        }
        // Breaker and RCD (in the board).
        p.breaker(Layer::Ac, 282.0, y);
        if let Some(c) = circuit {
            let text = match c.rcd {
                Some((t, ma)) => format!(
                    "LS {} A · DDR {} {ma} mA",
                    c.mcb_a.unwrap_or(0),
                    match t {
                        pv_model::RcdType::A => "A",
                        pv_model::RcdType::F => "F",
                        pv_model::RcdType::B => "B",
                    }
                ),
                None => format!("LS {} A", c.mcb_a.unwrap_or(0)),
            };
            if c.rcd.is_some() {
                p.dashed_rect(Layer::Device, [276.0, y - 5.0], [12.0, 8.0]);
            }
            p.small([282.0, y + 6.0], Anchor::Middle, Label::Plain(text));
        }
        bus_top = bus_top.min(y);
        bus_bottom = bus_bottom.max(y);
    }

    // DC-coupled battery below the first inverter.
    if let (Some(b), pv_model::BatteryCoupling::Dc) = (&inputs.battery, s.battery_coupling) {
        if !inputs.inverters.is_empty() {
            let y = yc(0);
            p.line(Layer::Dc, [185.0, y + 15.0], [185.0, y + 26.0]);
            p.rect(Layer::Device, [178.0, y + 26.0], [14.0, 9.0]);
            p.line(Layer::Device, [182.0, y + 28.0], [182.0, y + 33.0]);
            p.line(Layer::Device, [185.0, y + 29.0], [185.0, y + 32.0]);
            p.small(
                [194.0, y + 31.0],
                Anchor::Start,
                Label::Plain(
                    format!("{} · {} kWh", b.model, fmt(b.kwh))
                        .trim_start_matches(" · ")
                        .to_owned(),
                ),
            );
        }
    }

    // Busbar of the main board.
    if !bus_top.is_finite() {
        bus_top = TOP + 22.0;
        bus_bottom = bus_top;
    }
    let mut right_y = bus_top;
    let mut right = Vec::new();
    if let Some(c) = bat_circuit {
        right.push((c, Msg::new("sld.batteryAc"), None));
    }
    if let Some(c) = ev_circuit {
        right.push((
            c,
            Msg::new("sld.ev").text(
                "model",
                s.ev.as_ref().map_or(String::new(), |e| e.model.clone()),
            ),
            pe_of(ev, "ev"),
        ));
    }
    for (c, name, pe) in &right {
        let y = right_y;
        p.line(Layer::Ac, [BUS_X, y], [385.0, y]);
        p.breaker(Layer::Ac, 312.0, y);
        if c.rcd.is_some() {
            p.dashed_rect(Layer::Device, [306.0, y - 5.0], [12.0, 8.0]);
        }
        let text = match c.rcd {
            Some((t, ma)) => format!(
                "LS {} A · DDR {} {ma} mA",
                c.mcb_a.unwrap_or(0),
                match t {
                    pv_model::RcdType::A => "A",
                    pv_model::RcdType::F => "F",
                    pv_model::RcdType::B => "B",
                }
            ),
            None => format!("LS {} A", c.mcb_a.unwrap_or(0)),
        };
        p.small([312.0, y + 6.0], Anchor::Middle, Label::Plain(text));
        if let Some(cab) = &c.cable {
            p.small(
                [350.0, y - 2.0],
                Anchor::Middle,
                Label::Plain(cab.label.clone()),
            );
        }
        p.rect(Layer::Device, [385.0, y - 6.0], [20.0, 12.0]);
        p.small([395.0, y - 8.0], Anchor::Middle, Label::Msg(name.clone()));
        p.dashed(Layer::Pe, [400.0, y + 6.0], [400.0, pe_y]);
        if let Some(sec) = pe {
            p.small(
                [401.0, pe_y - 2.0],
                Anchor::Start,
                Label::Plain(format!("{} mm²", fmt(*sec))),
            );
        }
        bus_bottom = bus_bottom.max(y);
        right_y += ROW;
    }

    // Board: busbar and its frame.
    let origin_y = TOP - 22.0;
    p.line(Layer::Ac, [BUS_X, origin_y], [BUS_X, bus_bottom + 2.0]);
    p.dashed_rect(
        Layer::Device,
        [268.0, origin_y - 8.0],
        [60.0, bus_bottom - origin_y + 22.0],
    );
    p.small(
        [270.0, origin_y - 9.5],
        Anchor::Start,
        Label::Msg(Msg::new("sld.board")),
    );
    if s.earthing == pv_model::Earthing::TnCS {
        p.small(
            [270.0, bus_bottom + 12.0],
            Anchor::Start,
            Label::Msg(Msg::new("sld.penSplit")),
        );
    }

    // Origin: surge protection, subscriber breaker, meter, service fuse, grid.
    p.line(Layer::Ac, [BUS_X, origin_y], [398.0, origin_y]);
    if let Some(d) = drawn(ev, DeviceId::AcSpdOrigin, None) {
        let x = 310.0;
        if let Some(b) = drawn(ev, DeviceId::SpdBackup, None) {
            p.line(Layer::Ac, [x, origin_y], [x, origin_y + 2.0]);
            p.rect(Layer::Device, [x - 1.2, origin_y + 2.0], [2.4, 5.0]);
            p.small(
                [x - 2.0, origin_y + 5.0],
                Anchor::End,
                Label::Plain(format!("{} A gG", fmt(b.rating_a.unwrap_or(0.0)))),
            );
            p.spd(
                x,
                origin_y + 7.0,
                pe_y,
                spd_label(d),
                pe_of(ev, "spd:AcSpdOrigin"),
            );
        } else {
            p.spd(
                x,
                origin_y,
                pe_y,
                spd_label(d),
                pe_of(ev, "spd:AcSpdOrigin"),
            );
        }
    }
    p.breaker(Layer::Ac, 340.0, origin_y);
    p.small(
        [340.0, origin_y - 4.0],
        Anchor::Middle,
        Label::Msg(Msg::new("sld.subscriber").num("a", f64::from(s.subscriber_breaker_a))),
    );
    p.rect(Layer::Device, [355.0, origin_y - 5.0], [14.0, 10.0]);
    p.plain([362.0, origin_y + 1.0], Anchor::Middle, "kWh");
    if !s.meter_number.trim().is_empty() {
        p.small(
            [362.0, origin_y + 8.0],
            Anchor::Middle,
            Label::Plain(format!("N° {}", s.meter_number.trim())),
        );
    }
    p.fuse(Layer::Ac, 383.0, origin_y);
    p.small(
        [383.0, origin_y - 4.0],
        Anchor::Middle,
        Label::Msg(Msg::new("sld.serviceFuse").num("a", f64::from(s.service_fuse_a))),
    );
    p.small(
        [383.0, origin_y + 5.0],
        Anchor::Middle,
        Label::Plain(ev.main_cable.label.clone()),
    );
    p.circle_grid(398.0, origin_y);

    // PE / equipotential line, main earthing bar, foundation earth.
    p.line(Layer::Pe, [15.0, pe_y], [410.0, pe_y]);
    // Under the line: above it, the PE sections of the drops would run into it.
    p.small(
        [15.0, pe_y + 3.0],
        Anchor::Start,
        Label::Msg(Msg::new("sld.pe")),
    );
    p.rect(Layer::Device, [290.0, pe_y - 3.0], [20.0, 6.0]);
    p.plain([300.0, pe_y + 1.0], Anchor::Middle, "MET");
    p.line(Layer::Pe, [BUS_X, bus_bottom + 2.0], [BUS_X, pe_y - 3.0]);
    p.line(Layer::Pe, [300.0, pe_y + 3.0], [300.0, pe_y + 10.0]);
    p.earth(300.0, pe_y + 10.0);
    p.small(
        [304.0, pe_y + 9.0],
        Anchor::Start,
        Label::Msg(Msg::new("sld.foundation").num("mm2", s.foundation_earth_mm2)),
    );
    if ev.earthing.lps_bond_drawn {
        p.small(
            [15.0, pe_y + 6.5],
            Anchor::Start,
            Label::Msg(Msg::new("sld.lpsBond")),
        );
    }

    // Title block.
    let tb = [270.0, height - 32.0];
    p.rect(Layer::Frame, tb, [145.0, 27.0]);
    p.text(
        [tb[0] + 3.0, tb[1] + 6.0],
        3.5,
        Anchor::Start,
        Label::Plain(title.project.clone()),
    );
    p.small(
        [tb[0] + 3.0, tb[1] + 11.0],
        Anchor::Start,
        Label::Plain(title.address.clone()),
    );
    p.small(
        [tb[0] + 3.0, tb[1] + 16.0],
        Anchor::Start,
        Label::Msg(Msg::new("sld.subtitle").text(
            "earthing",
            match s.earthing {
                pv_model::Earthing::TnS => "TN-S",
                pv_model::Earthing::TnCS => "TN-C-S",
                pv_model::Earthing::Tt => "TT",
            },
        )),
    );
    p.small(
        [tb[0] + 3.0, tb[1] + 21.0],
        Anchor::Start,
        Label::Plain(title.date.clone()),
    );

    Sld {
        width,
        height,
        items: p.items,
    }
}

impl Pen {
    /// The grid: a circle with a wave.
    fn circle_grid(&mut self, x: f64, y: f64) {
        self.items.push(Item::Circle {
            layer: Layer::Device,
            c: [x + 4.0, y],
            r: 4.0,
        });
        self.plain([x + 4.0, y + 1.0], Anchor::Middle, "~");
        self.small(
            [x + 4.0, y - 5.5],
            Anchor::Middle,
            Label::Msg(Msg::new("sld.grid")),
        );
    }
}
