//! NIBT 2025 (SN 411000) decision engine for PV + battery + EV-charger installations,
//! ported from the Younergy single-line tool (energyswitCH, `nibt.py`) with its rules and
//! its acceptance cases.
//!
//! The engine never decides a protective device silently: each one carries a status
//! (mandatory, Younergy standard, optional, not required), the NIBT reference and the reason.
//! References: 7.12 (PV), 4.4.3 + 5.3.4 (surge protection), 5.4 (earthing / PE), 7.22 (EV
//! charging).
//!
//! One project may hold several inverters: the PV side (strings, DC protections, the inverter
//! circuit) is evaluated per inverter, the building side (origin, supply, battery on its own
//! circuit, EV charger) once.

use pv_model::{BatteryCoupling, Earthing, LightningProtection, NibtSettings, RcdType, SpdType};
use serde::Serialize;
use specta::Type;

use crate::cables::{self, AcLine, CableKind, CableResult};
use crate::facts::{BuiltinSpd, InverterFacts};
use crate::Msg;

/// Critical unshielded DC length (7.12.4.4.3) north / south of the Alps [m].
pub const L_CRIT_NORTH_M: f64 = 30.0;
pub const L_CRIT_SOUTH_M: f64 = 20.0;
/// Effective protection distance of a surge protection (5.3.4.4.9) [m].
pub const EFFECTIVE_ZONE_M: f64 = 10.0;
pub const MCB_RATINGS: [u32; 15] = [
    10, 13, 16, 20, 25, 32, 40, 50, 63, 80, 100, 125, 160, 200, 250,
];
pub const GPV_RATINGS: [f64; 11] = [
    6.0, 8.0, 10.0, 12.0, 15.0, 16.0, 20.0, 25.0, 30.0, 32.0, 40.0,
];
/// Cell temperature of the hot MPP voltage [°C].
pub const T_CELL_HOT_C: f64 = 70.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Mandatory,
    /// Younergy standard (not required by the NIBT): drawn when selected.
    CompanyStandard,
    Optional,
    NotRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DeviceId {
    /// DC surge protection at the inverter.
    DcSpd,
    /// Second DC surge protection at the DC entry of the building.
    DcSpdEntry,
    StringFuses,
    /// Combiner box with DC surge protection type I+II (GAK).
    CombinerBox,
    DcIsolator,
    /// AC surge protection at the origin (main board).
    AcSpdOrigin,
    /// AC surge protection near the inverter.
    AcSpdInverter,
    /// Back-up fuse of the origin surge protection.
    SpdBackup,
    /// Breaker (and RCD) of an inverter circuit.
    InverterProtection,
    /// Rotary AC isolator.
    Rotary,
    /// RCD and breaker of the EV charger.
    EvRcd,
}

/// A protective device and why.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: DeviceId,
    /// Index of the inverter it belongs to; `None`: the building side.
    pub inverter: Option<u32>,
    pub label: Msg,
    pub status: Status,
    pub nibt_ref: String,
    pub reason: Vec<Msg>,
    #[specta(optional)]
    pub spd: Option<SpdType>,
    /// Built into the inverter: not drawn as a separate device.
    pub builtin: bool,
    /// Already installed (existing surge protection at the origin): not drawn.
    pub existing: bool,
    #[specta(optional)]
    pub rating_a: Option<f64>,
    /// Connection of the surge protection: `4+0` or `3+1`.
    #[specta(optional)]
    pub scheme: Option<String>,
    pub selectable: bool,
    pub selected: bool,
}

impl Device {
    fn new(
        id: DeviceId,
        inverter: Option<u32>,
        label: Msg,
        status: Status,
        nibt_ref: &str,
    ) -> Self {
        Self {
            id,
            inverter,
            label,
            status,
            nibt_ref: nibt_ref.to_owned(),
            reason: Vec::new(),
            spd: None,
            builtin: false,
            existing: false,
            rating_a: None,
            scheme: None,
            selectable: false,
            selected: true,
        }
    }

    fn because(mut self, m: Msg) -> Self {
        self.reason.push(m);
        self
    }

    /// On the drawing: mandatory, or a standard / optional device that is selected; never
    /// a built-in or existing one.
    #[must_use]
    pub fn drawn(&self) -> bool {
        if self.builtin || self.existing {
            return false;
        }
        match self.status {
            Status::Mandatory => true,
            Status::CompanyStandard | Status::Optional => self.selected,
            Status::NotRequired => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "index")]
pub enum CircuitKind {
    Inverter(u32),
    /// AC-coupled battery inverter.
    Battery,
    Ev,
}

/// A final circuit from the board.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Circuit {
    pub kind: CircuitKind,
    pub i_b_a: f64,
    #[specta(optional)]
    pub mcb_a: Option<u32>,
    #[specta(optional)]
    pub rcd: Option<(RcdType, u32)>,
    #[specta(optional)]
    pub cable: Option<CableResult>,
}

/// Module data the checks need.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModuleData {
    pub pmax_w: f64,
    pub voc_v: f64,
    pub isc_a: f64,
    pub vmpp_v: f64,
    pub impp_a: f64,
    /// [%/K]; `None`: unknown.
    pub beta_voc_pct_per_k: Option<f64>,
    pub max_series_fuse_a: Option<f64>,
}

/// One inverter and its PV generator.
#[derive(Debug, Clone, PartialEq)]
pub struct InverterInputs {
    pub name: String,
    pub facts: InverterFacts,
    pub module: ModuleData,
    pub n_modules: u32,
    pub n_strings: u32,
    pub modules_per_string: u32,
    /// Most strings in parallel on one tracker.
    pub strings_per_mppt: u32,
    /// One-way length of a string cable [m].
    pub string_cable_m: Option<f64>,
    /// Length of the inverter's AC line [m].
    pub ac_cable_m: Option<f64>,
    /// Sections the cabling orders (the diagram shows at least these) [mm²].
    pub string_section_mm2: Option<f64>,
    pub ac_section_mm2: Option<f64>,
    /// Loss limits of the cabling (STC) [%]; default 1 % (Younergy single-line rules).
    pub max_dc_vd_pct: Option<f64>,
    pub max_ac_vd_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatteryInputs {
    pub model: String,
    pub kwh: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Inputs {
    pub settings: NibtSettings,
    /// Lowest cell temperature for the open-circuit voltage [°C].
    pub t_min_c: f64,
    pub inverters: Vec<InverterInputs>,
    pub battery: Option<BatteryInputs>,
}

/// Figures of one inverter's generator.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GeneratorValues {
    pub u_oc_cold_v: f64,
    pub u_mpp_hot_v: f64,
    /// Reverse current into a faulty string [A].
    pub reverse_current_a: f64,
    pub string_cable: CableResult,
    pub main_cable: CableResult,
}

/// Result of the evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Evaluation {
    pub devices: Vec<Device>,
    pub warnings: Vec<Msg>,
    pub errors: Vec<Msg>,
    pub circuits: Vec<Circuit>,
    pub generators: Vec<GeneratorValues>,
    pub l_crit_m: f64,
    pub dc_spd_required: bool,
    #[specta(optional)]
    pub dc_spd_type: Option<SpdType>,
    /// Connection of the AC surge protections.
    pub spd_scheme: String,
    pub main_cable: CableResult,
    /// Earthing of the drawing and its checks.
    pub earthing: EarthingModel,
    pub earthing_failures: Vec<Msg>,
}

impl Evaluation {
    #[must_use]
    pub fn device(&self, id: DeviceId, inverter: Option<u32>) -> Option<&Device> {
        self.devices
            .iter()
            .find(|d| d.id == id && d.inverter == inverter)
    }

    fn device_mut(&mut self, id: DeviceId, inverter: Option<u32>) -> Option<&mut Device> {
        self.devices
            .iter_mut()
            .find(|d| d.id == id && d.inverter == inverter)
    }

    /// Everything to fix before the diagram is exported.
    #[must_use]
    pub fn export_blockers(&self) -> Vec<Msg> {
        self.errors
            .iter()
            .chain(&self.earthing_failures)
            .cloned()
            .collect()
    }
}

/// Does a surge protection `available` (built in) cover type `required`?
fn builtin_covers(available: Option<BuiltinSpd>, required: SpdType) -> bool {
    matches!(
        (available, required),
        (Some(BuiltinSpd::T1 | BuiltinSpd::T12), SpdType::T1)
            | (Some(BuiltinSpd::T2 | BuiltinSpd::T12), SpdType::T2)
    )
}

fn existing_covers(existing: Option<SpdType>, required: SpdType) -> bool {
    matches!(
        (existing, required),
        (Some(SpdType::T1 | SpdType::T12), SpdType::T1)
            | (Some(SpdType::T2 | SpdType::T12), SpdType::T2)
            | (Some(SpdType::T12), SpdType::T12)
    )
}

fn spd_text(t: SpdType) -> &'static str {
    match t {
        SpdType::T1 => "1",
        SpdType::T2 => "2",
        SpdType::T12 => "I+II",
    }
}

fn builtin_text(b: Option<BuiltinSpd>) -> &'static str {
    match b {
        None => "?",
        Some(BuiltinSpd::None) => "–",
        Some(BuiltinSpd::T1) => "I",
        Some(BuiltinSpd::T2) => "II",
        Some(BuiltinSpd::T12) => "I+II",
    }
}

fn rcd_text(t: RcdType) -> &'static str {
    match t {
        RcdType::A => "A",
        RcdType::F => "F",
        RcdType::B => "B",
    }
}

fn next_mcb(current: f64) -> Option<u32> {
    MCB_RATINGS
        .iter()
        .copied()
        .find(|r| f64::from(*r) >= current - 1e-9)
}

fn line(s: &NibtSettings, max_vd_pct: f64, three_phase: bool) -> AcLine {
    AcLine {
        method: s.install_method,
        ambient_c: s.ambient_c,
        grouped: s.grouped_circuits,
        max_vd_pct,
        three_phase,
    }
}

/// Evaluates the protections of the installation.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn evaluate(inputs: &Inputs) -> Evaluation {
    let s = &inputs.settings;
    let l_crit = match s.alps {
        pv_model::AlpsSide::North => L_CRIT_NORTH_M,
        pv_model::AlpsSide::South => L_CRIT_SOUTH_M,
    };
    let lps = s.lightning;
    let lps_not_kept = lps == LightningProtection::SeparationNotKept;
    // DC surge protection required (7.12.4.4.3), and its type: the same for every inverter.
    let (dc_required, dc_type, dc_reason) = match lps {
        LightningProtection::None => {
            let req = s.dc_inside_m >= l_crit;
            (
                req,
                req.then_some(SpdType::T2),
                Msg::new(if req {
                    "reason.dcLongNoLps"
                } else {
                    "reason.dcShortNoLps"
                })
                .num("l", s.dc_inside_m)
                .num("crit", l_crit)
                .text("alps", if l_crit > 25.0 { "north" } else { "south" }),
            )
        }
        LightningProtection::SeparationKept => {
            (true, Some(SpdType::T2), Msg::new("reason.dcLpsKept"))
        }
        LightningProtection::SeparationNotKept => {
            (true, Some(SpdType::T1), Msg::new("reason.dcLpsNotKept"))
        }
    };
    let mut ev = Evaluation {
        devices: Vec::new(),
        warnings: Vec::new(),
        errors: Vec::new(),
        circuits: Vec::new(),
        generators: Vec::new(),
        l_crit_m: l_crit,
        dc_spd_required: dc_required,
        dc_spd_type: dc_type,
        spd_scheme: if s.earthing == Earthing::Tt || s.rcd_upstream_of_spd {
            "3+1".into()
        } else {
            "4+0".into()
        },
        main_cable: cables::size_dc_cable(0.0, 1, None, None, 0.0, 1.0, None),
        earthing: EarthingModel::default(),
        earthing_failures: Vec::new(),
    };

    for (k, inv) in inputs.inverters.iter().enumerate() {
        let k = u32::try_from(k).unwrap_or(u32::MAX);
        evaluate_generator(&mut ev, inputs, inv, k, dc_reason.clone());
    }

    // ---------------------------------------------------------------- AC surge protection
    let origin_required = s.building.requires_origin_spd() || s.value_above_50x_spd;
    let mut nibt_origin = false;
    let mut origin = if lps_not_kept {
        nibt_origin = true;
        let mut d = Device::new(
            DeviceId::AcSpdOrigin,
            None,
            Msg::new("device.acSpdOriginT1"),
            Status::Mandatory,
            "7.12.4.4.3",
        )
        .because(Msg::new("reason.acOriginLps"));
        d.spd = Some(SpdType::T12);
        d.existing = existing_covers(s.existing_origin_spd, SpdType::T1);
        d
    } else if origin_required {
        nibt_origin = true;
        let why = if s.building.requires_origin_spd() {
            Msg::new("reason.acOriginCategory")
                .text("category", format!("{:?}", s.building).to_lowercase())
        } else {
            Msg::new("reason.acOriginValue")
        };
        let mut d = Device::new(
            DeviceId::AcSpdOrigin,
            None,
            Msg::new("device.acSpdOrigin").text("type", "2"),
            Status::Mandatory,
            "4.4.3.4",
        )
        .because(why);
        d.spd = Some(SpdType::T2);
        d.existing = existing_covers(s.existing_origin_spd, SpdType::T2);
        d
    } else if let Some(grd) = s.grid_operator_spd {
        let mut d = Device::new(
            DeviceId::AcSpdOrigin,
            None,
            Msg::new("device.acSpdOriginGrid").text("type", spd_text(grd)),
            Status::Mandatory,
            "GRD",
        )
        .because(
            Msg::new("reason.acOriginGrid")
                .text("category", format!("{:?}", s.building).to_lowercase()),
        );
        d.spd = Some(grd);
        d.existing = existing_covers(s.existing_origin_spd, grd);
        d
    } else {
        let mut d = Device::new(
            DeviceId::AcSpdOrigin,
            None,
            Msg::new("device.acSpdOriginNone"),
            Status::NotRequired,
            "4.4.3.4",
        )
        .because(
            Msg::new("reason.acOriginNotRequired")
                .text("category", format!("{:?}", s.building).to_lowercase()),
        );
        d.spd = Some(SpdType::T2);
        d
    };
    if nibt_origin {
        if let Some(grd) = s.grid_operator_spd {
            // The NIBT already requires one: the grid operator may ask for a higher type.
            if grd == SpdType::T12 && origin.spd == Some(SpdType::T2) {
                origin.spd = Some(SpdType::T12);
                origin.label = Msg::new("device.acSpdOrigin").text("type", "I+II");
                origin.existing = s.existing_origin_spd == Some(SpdType::T12);
            }
            origin.nibt_ref.push_str(" + GRD");
            origin
                .reason
                .push(Msg::new("reason.acOriginGridToo").text("type", spd_text(grd)));
        }
    }
    if origin.existing {
        origin.reason.push(
            Msg::new("reason.acOriginExisting")
                .text("type", s.existing_origin_spd.map_or("?", spd_text)),
        );
    }
    let origin_status = origin.status;
    if origin_status != Status::NotRequired {
        origin.scheme = Some(ev.spd_scheme.clone());
    }
    ev.devices.push(origin);

    // Near each inverter, when the origin protection is more than 10 m away.
    for (k, inv) in inputs.inverters.iter().enumerate() {
        let k = u32::try_from(k).unwrap_or(u32::MAX);
        let mut d = if lps_not_kept || (nibt_origin && s.inverter_to_origin_m > EFFECTIVE_ZONE_M) {
            let builtin = builtin_covers(inv.facts.ac_spd, SpdType::T2);
            let mut d = Device::new(
                DeviceId::AcSpdInverter,
                Some(k),
                Msg::new("device.acSpdInverter"),
                Status::Mandatory,
                "7.12.4.4.3 / 5.3.4.4.9",
            )
            .because(if lps_not_kept {
                Msg::new("reason.acInverterLps")
            } else {
                Msg::new("reason.acInverterFar")
                    .num("d", s.inverter_to_origin_m)
                    .num("zone", EFFECTIVE_ZONE_M)
            });
            if builtin {
                d.reason.push(
                    Msg::new("reason.acInverterBuiltin")
                        .text("type", builtin_text(inv.facts.ac_spd)),
                );
            }
            d.spd = Some(SpdType::T2);
            d.builtin = builtin;
            d.scheme = Some(ev.spd_scheme.clone());
            d
        } else {
            Device::new(
                DeviceId::AcSpdInverter,
                Some(k),
                Msg::new("device.acSpdInverterNone"),
                Status::NotRequired,
                "5.3.4.4.9",
            )
            .because(
                Msg::new("reason.acInverterNear")
                    .num("d", s.inverter_to_origin_m)
                    .num("zone", EFFECTIVE_ZONE_M),
            )
        };
        d.inverter = Some(k);
        ev.devices.push(d);
    }

    // Back-up of the origin surge protection (5.3.4.4.5).
    let origin_drawn = ev
        .device(DeviceId::AcSpdOrigin, None)
        .is_some_and(Device::drawn);
    if origin_drawn {
        if s.subscriber_breaker_a > s.spd_max_backup_a {
            let mut d = Device::new(
                DeviceId::SpdBackup,
                None,
                Msg::new("device.spdBackup").num("a", f64::from(s.spd_max_backup_a)),
                Status::Mandatory,
                "5.3.4.4.5",
            )
            .because(
                Msg::new("reason.spdBackup")
                    .num("breaker", f64::from(s.subscriber_breaker_a))
                    .num("max", f64::from(s.spd_max_backup_a)),
            );
            d.rating_a = Some(f64::from(s.spd_max_backup_a));
            ev.devices.push(d);
        } else if let Some(o) = ev.device_mut(DeviceId::AcSpdOrigin, None) {
            o.reason.push(
                Msg::new("reason.spdBackedBySubscriber")
                    .num("breaker", f64::from(s.subscriber_breaker_a))
                    .num("max", f64::from(s.spd_max_backup_a)),
            );
        }
    }
    if s.rcd_upstream_of_spd {
        ev.warnings.push(Msg::new("warn.rcdUpstreamOfSpd"));
    }

    // ---------------------------------------------------------------- inverter circuits
    for (k, inv) in inputs.inverters.iter().enumerate() {
        let k = u32::try_from(k).unwrap_or(u32::MAX);
        inverter_circuit(&mut ev, s, inv, k);
    }
    ev.devices.push(
        Device::new(
            DeviceId::Rotary,
            None,
            Msg::new("device.rotary"),
            Status::NotRequired,
            "5.3.6 / 7.12.5.3.7",
        )
        .because(Msg::new("reason.rotary")),
    );

    // ---------------------------------------------------------------- supply
    if s.service_fuse_a == s.subscriber_breaker_a {
        ev.warnings
            .push(Msg::new("warn.selectivityEqual").num("a", f64::from(s.service_fuse_a)));
    } else if s.subscriber_breaker_a > s.service_fuse_a {
        ev.errors.push(
            Msg::new("err.subscriberAboveService")
                .num("breaker", f64::from(s.subscriber_breaker_a))
                .num("fuse", f64::from(s.service_fuse_a)),
        );
    }
    let n_par = s.main_cable_parallel.max(1);
    let main_iz = cables::parallel_iz(s.install_method, s.main_cable_mm2, n_par, s.ambient_c);
    let main_label = cables::label(CableKind::Ac3, s.main_cable_mm2, n_par, None, false);
    match main_iz {
        None => ev.errors.push(
            Msg::new("err.mainNotTabulated")
                .text("cable", main_label.clone())
                .text("method", format!("{:?}", s.install_method)),
        ),
        Some(iz) if iz < f64::from(s.subscriber_breaker_a) => ev.errors.push(
            Msg::new("err.mainBelowBreaker")
                .text("cable", main_label.clone())
                .num("iz", iz.round())
                .text("method", format!("{:?}", s.install_method))
                .num("n", f64::from(n_par))
                .num("breaker", f64::from(s.subscriber_breaker_a)),
        ),
        Some(_) => {}
    }
    ev.main_cable = CableResult {
        section_mm2: s.main_cable_mm2,
        length_m: s.main_cable_length_m,
        i_b_a: f64::from(s.subscriber_breaker_a),
        i_z_a: main_iz,
        vd_pct: None,
        pe_mm2: cables::pe_section(s.main_cable_mm2),
        kind: CableKind::Ac3,
        manual: false,
        parallel: n_par,
        label: cables::label(
            CableKind::Ac3,
            s.main_cable_mm2,
            n_par,
            s.main_cable_length_m,
            false,
        ),
        notes: Vec::new(),
        errors: Vec::new(),
    };

    // ---------------------------------------------------------------- battery
    if let Some(b) = &inputs.battery {
        battery_checks(&mut ev, inputs, b);
    }

    // ---------------------------------------------------------------- 7.22 EV charger
    if let Some(e) = &s.ev {
        let recommended = if e.rdc_dd == Some(true) {
            RcdType::A
        } else {
            RcdType::B
        };
        let chosen = e.rcd_type.unwrap_or(recommended);
        if e.rdc_dd.is_none() {
            ev.warnings.push(Msg::new("warn.evRdcDdUnknown"));
        }
        if chosen == RcdType::B && e.rdc_dd == Some(true) {
            ev.warnings.push(Msg::new("warn.evTypeBNotNeeded"));
        }
        if chosen != RcdType::B && e.rdc_dd != Some(true) {
            ev.errors.push(Msg::new("err.evNeedsTypeB"));
        }
        let three = e.phases == 3;
        let i_b = if three {
            e.power_kw * 1000.0 / (3f64.sqrt() * 400.0)
        } else {
            e.power_kw * 1000.0 / 230.0
        };
        let mcb = next_mcb(i_b);
        let cable =
            cables::size_ac_cable(mcb.unwrap_or(0), i_b, e.cable_m, line(s, 3.0, three), None);
        ev.errors.extend(cable.errors.iter().map(|m| {
            Msg::new("err.cableOf")
                .text("circuit", "ev")
                .text("key", m.key.clone())
                .with(m)
        }));
        ev.circuits.push(Circuit {
            kind: CircuitKind::Ev,
            i_b_a: i_b,
            mcb_a: mcb,
            rcd: Some((chosen, 30)),
            cable: Some(cable),
        });
        ev.devices.push(
            Device::new(
                DeviceId::EvRcd,
                None,
                Msg::new("device.evRcd")
                    .text("type", rcd_text(chosen))
                    .num("mcb", f64::from(mcb.unwrap_or(0))),
                Status::Mandatory,
                "7.22.5.3.1.101",
            )
            .because(Msg::new(if e.rdc_dd == Some(true) {
                "reason.evTypeA"
            } else {
                "reason.evTypeB"
            })),
        );
        if mcb.is_some_and(|m| m > s.subscriber_breaker_a) {
            ev.errors.push(
                Msg::new("err.evAboveSubscriber")
                    .num("mcb", f64::from(mcb.unwrap_or(0)))
                    .num("breaker", f64::from(s.subscriber_breaker_a)),
            );
        }
    }

    ev.earthing = earthing_model(inputs, &ev);
    ev.earthing_failures = validate_earthing(&ev.earthing);
    ev
}

impl Msg {
    /// Copies the parameters of `m` into this message (wrapping a cable error).
    #[must_use]
    fn with(mut self, m: &Msg) -> Self {
        for (k, v) in &m.params {
            self.params.entry(k.clone()).or_insert_with(|| v.clone());
        }
        self
    }
}

/// The PV side of one inverter: string checks, DC surge protection, string fuses, combiner
/// box, DC isolation, DC cables.
#[allow(clippy::too_many_lines)]
fn evaluate_generator(
    ev: &mut Evaluation,
    inputs: &Inputs,
    inv: &InverterInputs,
    k: u32,
    dc_reason: Msg,
) {
    let s = &inputs.settings;
    let m = &inv.module;
    let f = &inv.facts;
    let name = inv.name.clone();
    let beta = m.beta_voc_pct_per_k.unwrap_or(-0.30);
    if m.beta_voc_pct_per_k.is_none() {
        ev.warnings
            .push(Msg::new("warn.betaUnknown").text("inv", name.clone()));
    }
    let mps = f64::from(inv.modules_per_string);
    let u_oc_cold = mps * m.voc_v * (1.0 + beta / 100.0 * (inputs.t_min_c - 25.0));
    let u_mpp_hot = mps * m.vmpp_v * (1.0 + beta / 100.0 * (T_CELL_HOT_C - 25.0));
    if let Some(u_max) = f.u_dc_max_v {
        if u_oc_cold > u_max {
            ev.errors.push(
                Msg::new("err.vocCold")
                    .text("inv", name.clone())
                    .num("t", inputs.t_min_c)
                    .num("u", u_oc_cold.round())
                    .num("max", u_max),
            );
        }
    }
    let n_par = inv.strings_per_mppt.max(1);
    if let Some(i_mppt) = f.i_max_per_mppt_a {
        let i = f64::from(inv.strings_per_mppt) * m.impp_a;
        if i > i_mppt {
            ev.warnings.push(
                Msg::new("warn.mpptCurrent")
                    .text("inv", name.clone())
                    .num("n", f64::from(inv.strings_per_mppt))
                    .num("impp", m.impp_a)
                    .num("i", i)
                    .num("max", i_mppt),
            );
        }
    }
    if let Some(count) = f.mppt_count {
        let needed = inv.n_strings.div_ceil(n_par);
        if needed > count {
            ev.errors.push(
                Msg::new("err.mpptCount")
                    .text("inv", name.clone())
                    .num("strings", f64::from(inv.n_strings))
                    .num("per", f64::from(n_par))
                    .num("needed", f64::from(needed))
                    .num("count", f64::from(count)),
            );
        }
    }

    // ---------------------------------------------------------------- DC surge protection
    let dc_type = ev.dc_spd_type;
    if let Some(t) = dc_type {
        let builtin = builtin_covers(f.dc_spd, t);
        if f.dc_spd.is_none() {
            ev.warnings
                .push(Msg::new("warn.dcSpdUnknown").text("inv", name.clone()));
        }
        let mut d = Device::new(
            DeviceId::DcSpd,
            Some(k),
            Msg::new("device.dcSpd").text("type", spd_text(t)),
            Status::Mandatory,
            "7.12.4.4.3 / 7.12.5.3.4.101–104",
        )
        .because(dc_reason.clone())
        .because(
            Msg::new(if builtin {
                "reason.dcBuiltinOk"
            } else {
                "reason.dcBuiltinShort"
            })
            .text("builtin", builtin_text(f.dc_spd))
            .text("type", spd_text(t)),
        );
        d.spd = Some(t);
        d.builtin = builtin;
        ev.devices.push(d);
        if s.dc_inside_m > EFFECTIVE_ZONE_M {
            let mut e = Device::new(
                DeviceId::DcSpdEntry,
                Some(k),
                Msg::new("device.dcSpdEntry").text("type", spd_text(t)),
                Status::Mandatory,
                "5.3.4.4.9",
            )
            .because(
                Msg::new("reason.dcEntry")
                    .num("l", s.dc_inside_m)
                    .num("zone", EFFECTIVE_ZONE_M),
            );
            e.spd = Some(t);
            ev.devices.push(e);
        }
    } else {
        ev.devices.push(
            Device::new(
                DeviceId::DcSpd,
                Some(k),
                Msg::new("device.dcSpdNone"),
                Status::NotRequired,
                "7.12.4.4.3",
            )
            .because(dc_reason),
        );
    }

    // ---------------------------------------------------------------- string fuses
    let i_rev = f64::from(n_par - 1) * 1.25 * m.isc_a;
    let mut fuses_mandatory = false;
    match m.max_series_fuse_a {
        None => {
            ev.warnings
                .push(Msg::new("warn.ocprUnknown").text("inv", name.clone()));
            let mut d = Device::new(
                DeviceId::StringFuses,
                Some(k),
                Msg::new("device.stringFusesCheck"),
                Status::Optional,
                "7.12.4.3.1",
            )
            .because(Msg::new("reason.ocprUnknown"));
            d.selectable = true;
            d.selected = false;
            ev.devices.push(d);
        }
        Some(ocpr) if i_rev > ocpr => {
            fuses_mandatory = true;
            let lo = 1.5 * m.isc_a;
            let hi = (2.4 * m.isc_a).min(ocpr);
            let rating = GPV_RATINGS.iter().copied().find(|r| lo <= *r && *r <= hi);
            if rating.is_none() {
                ev.errors.push(
                    Msg::new("err.noGpvRating")
                        .text("inv", name.clone())
                        .num("lo", lo)
                        .num("hi", hi),
                );
            }
            let mut d = Device::new(
                DeviceId::StringFuses,
                Some(k),
                Msg::new("device.stringFuses").num("a", rating.unwrap_or(0.0)),
                Status::Mandatory,
                "7.12.4.3.1 / 7.12.4.3.3",
            )
            .because(
                Msg::new("reason.stringFuses")
                    .num("n", f64::from(n_par))
                    .num("isc", m.isc_a)
                    .num("irev", i_rev)
                    .num("ocpr", ocpr)
                    .num("lo", lo)
                    .num("hi", hi),
            );
            d.rating_a = rating;
            ev.devices.push(d);
        }
        Some(ocpr) => ev.devices.push(
            Device::new(
                DeviceId::StringFuses,
                Some(k),
                Msg::new("device.stringFusesNone"),
                Status::NotRequired,
                "7.12.4.3.1",
            )
            .because(
                Msg::new("reason.noStringFuses")
                    .num("irev", i_rev)
                    .num("ocpr", ocpr),
            ),
        ),
    }

    // ---------------------------------------------------------------- combiner box (GAK)
    let mut why = Vec::new();
    if dc_type == Some(SpdType::T1) && f.dc_spd != Some(BuiltinSpd::T12) {
        why.push(Msg::new("reason.gakType1"));
    }
    if ev.dc_spd_required && matches!(f.dc_spd, None | Some(BuiltinSpd::None)) {
        why.push(Msg::new("reason.gakNoBuiltin"));
    }
    if fuses_mandatory {
        why.push(Msg::new("reason.gakFuses"));
    }
    let mut gak = if why.is_empty() {
        let mut d = Device::new(
            DeviceId::CombinerBox,
            Some(k),
            Msg::new("device.gakStandard"),
            Status::CompanyStandard,
            "–",
        )
        .because(Msg::new("reason.gakStandard"));
        d.selectable = true;
        d.selected = s.combiner_box;
        d
    } else {
        let mut d = Device::new(
            DeviceId::CombinerBox,
            Some(k),
            Msg::new("device.gak"),
            Status::Mandatory,
            "7.12.4.4.3 / 7.12.4.3.1",
        );
        d.reason = why;
        d
    };
    gak.spd = Some(SpdType::T12);
    let gak_drawn = gak.drawn();
    // The model: from the boxes Younergy buys (data sheets, `data/gak.json`).
    if gak_drawn {
        let need = crate::gak::GakNeed {
            n_strings: inv.n_strings,
            strings_per_mppt: inv.strings_per_mppt,
            isc_a: m.isc_a,
            u_oc_cold_v: u_oc_cold,
            fuses: fuses_mandatory,
        };
        match crate::gak::choose(&need) {
            Some(c) => {
                gak.reason.push(
                    Msg::new("reason.gakModel")
                        .text("model", c.model.name())
                        .text("order", c.model.order_no.clone())
                        .num("qty", f64::from(c.quantity)),
                );
                if c.parallel > 1 {
                    gak.reason.push(
                        Msg::new("reason.gakParallel")
                            .num("n", f64::from(c.parallel))
                            .num(
                                "i",
                                (1.25 * m.isc_a * f64::from(c.parallel) * 10.0).round() / 10.0,
                            ),
                    );
                }
                if c.without_margin {
                    ev.warnings.push(
                        Msg::new("warn.gakMargin")
                            .text("inv", name.clone())
                            .text("model", c.model.name())
                            .num("isc", m.isc_a)
                            .num("max", c.model.input_current_a),
                    );
                }
            }
            None => ev.warnings.push(
                Msg::new("warn.gakNoModel")
                    .text("inv", name.clone())
                    .num("isc", m.isc_a)
                    .num("u", u_oc_cold.round()),
            ),
        }
    }
    ev.devices.push(gak);
    if ev.device(DeviceId::DcSpdEntry, Some(k)).is_some() && !gak_drawn {
        ev.errors
            .push(Msg::new("err.entrySpdNeedsGak").text("inv", name.clone()));
    }

    // ---------------------------------------------------------------- DC isolation
    match f.dc_switch_integrated {
        Some(true) => {
            let mut d = Device::new(
                DeviceId::DcIsolator,
                Some(k),
                Msg::new("device.dcIsolatorBuiltin"),
                Status::NotRequired,
                "7.12.5.3.7.2.2",
            )
            .because(Msg::new("reason.dcIsolatorBuiltin"));
            d.builtin = true;
            ev.devices.push(d);
        }
        other => {
            ev.devices.push(
                Device::new(
                    DeviceId::DcIsolator,
                    Some(k),
                    Msg::new("device.dcIsolator"),
                    Status::Mandatory,
                    "7.12.5.3.7.2.2",
                )
                .because(Msg::new(if other == Some(false) {
                    "reason.dcIsolatorNone"
                } else {
                    "reason.dcIsolatorUnknown"
                })),
            );
            if other.is_none() {
                ev.warnings
                    .push(Msg::new("warn.dcSwitchUnknown").text("inv", name.clone()));
            }
        }
    }

    // ---------------------------------------------------------------- DC cables
    let string_cable = cables::size_dc_cable(
        m.isc_a,
        1,
        inv.string_cable_m,
        Some(u_mpp_hot),
        m.impp_a,
        inv.max_dc_vd_pct.unwrap_or(1.0),
        inv.string_section_mm2,
    );
    // The combiner boxes Younergy uses do not combine strings (one way per MPPT input).
    let main_cable = cables::size_dc_cable(
        m.isc_a,
        1,
        (s.dc_inside_m > 0.0).then_some(s.dc_inside_m),
        Some(u_mpp_hot),
        m.impp_a,
        inv.max_dc_vd_pct.unwrap_or(1.0),
        inv.string_section_mm2,
    );
    for (c, which) in [(&string_cable, "string"), (&main_cable, "main")] {
        for e in &c.errors {
            ev.errors.push(
                Msg::new("err.dcCable")
                    .text("inv", name.clone())
                    .text("which", which)
                    .text("key", e.key.clone())
                    .with(e),
            );
        }
    }
    if let Some(o) = inv.string_section_mm2 {
        if string_cable.section_mm2 > o + 1e-9 {
            ev.warnings.push(
                Msg::new("warn.sectionAboveOrder")
                    .text("inv", name.clone())
                    .text("which", "dc")
                    .num("drawn", string_cable.section_mm2)
                    .num("ordered", o),
            );
        }
    }
    ev.generators.push(GeneratorValues {
        u_oc_cold_v: u_oc_cold,
        u_mpp_hot_v: u_mpp_hot,
        reverse_current_a: i_rev,
        string_cable,
        main_cable,
    });
}

/// Breaker, RCD and cable of one inverter's circuit.
fn inverter_circuit(ev: &mut Evaluation, s: &NibtSettings, inv: &InverterInputs, k: u32) {
    let name = inv.name.clone();
    let f = &inv.facts;
    let i_ac = f.i_ac_max_a.unwrap_or(0.0);
    if i_ac <= 0.0 {
        ev.errors
            .push(Msg::new("err.iacUnknown").text("inv", name.clone()));
    }
    let mcb = next_mcb(i_ac).filter(|_| i_ac > 0.0);
    let rec = f.rcd.as_ref();
    let ds_type = rec.and_then(|r| r.rcd_type).or(if f.rdc_dd == Some(true) {
        Some(RcdType::A)
    } else {
        None
    });
    let ds_ma = rec.and_then(|r| r.ma);
    let rcd = s.inverter_rcd.or(match (ds_type, ds_ma) {
        (Some(t), Some(ma)) => Some((t, ma)),
        _ => None,
    });
    if rcd.is_none() {
        ev.warnings
            .push(Msg::new("warn.noInverterRcd").text("inv", name.clone()));
    }
    if let (Some((_, 30)), Some(ma)) = (rcd, ds_ma) {
        if ma >= 100 {
            ev.warnings.push(
                Msg::new("warn.rcd30mA")
                    .text("inv", name.clone())
                    .num("ma", f64::from(ma)),
            );
        }
    }
    if let (Some((chosen, _)), Some(t)) = (s.inverter_rcd, ds_type) {
        if chosen != t {
            ev.warnings.push(
                Msg::new("warn.rcdTypeDiffers")
                    .text("inv", name.clone())
                    .text("chosen", rcd_text(chosen))
                    .text("datasheet", rcd_text(t)),
            );
        }
    }
    // At least the section the cabling orders.
    let cable = mcb.map(|m| {
        let c = cables::size_ac_cable(
            m,
            i_ac,
            inv.ac_cable_m,
            line(s, inv.max_ac_vd_pct.unwrap_or(1.0), true),
            None,
        );
        match inv.ac_section_mm2 {
            Some(a) if a > c.section_mm2 + 1e-9 => cables::size_ac_cable(
                m,
                i_ac,
                inv.ac_cable_m,
                line(s, inv.max_ac_vd_pct.unwrap_or(1.0), true),
                Some(a),
            ),
            _ => c,
        }
    });
    if let (Some(c), Some(o)) = (&cable, inv.ac_section_mm2) {
        if c.section_mm2 > o + 1e-9 {
            ev.warnings.push(
                Msg::new("warn.sectionAboveOrder")
                    .text("inv", name.clone())
                    .text("which", "ac")
                    .num("drawn", c.section_mm2)
                    .num("ordered", o),
            );
        }
    }
    if let Some(c) = &cable {
        for e in &c.errors {
            ev.errors.push(
                Msg::new("err.cableOf")
                    .text("circuit", name.clone())
                    .text("key", e.key.clone())
                    .with(e),
            );
        }
    }
    let label = match rcd {
        Some((t, ma)) => Msg::new("device.inverterProtectionRcd")
            .num("mcb", f64::from(mcb.unwrap_or(0)))
            .text("type", rcd_text(t))
            .num("ma", f64::from(ma)),
        None => Msg::new("device.inverterProtection").num("mcb", f64::from(mcb.unwrap_or(0))),
    };
    let mut d = Device::new(
        DeviceId::InverterProtection,
        Some(k),
        label,
        Status::Mandatory,
        "4.3 / 5.3.1 / 7.12.5.3.1",
    )
    .because(Msg::new("reason.inverterMcb").num("iac", i_ac));
    d.reason
        .push(match (rcd, rec.and_then(|r| r.text.clone())) {
            (Some(_), Some(text)) => Msg::new("reason.rcdDatasheet").text("text", text),
            (Some(_), None) => Msg::new("reason.rcdChosen"),
            (None, _) => Msg::new("reason.rcdNone"),
        });
    d.rating_a = mcb.map(f64::from);
    ev.devices.push(d);
    if mcb.is_some_and(|m| m > s.subscriber_breaker_a) {
        ev.errors.push(
            Msg::new("err.inverterAboveSubscriber")
                .text("inv", name)
                .num("mcb", f64::from(mcb.unwrap_or(0)))
                .num("breaker", f64::from(s.subscriber_breaker_a)),
        );
    }
    ev.circuits.push(Circuit {
        kind: CircuitKind::Inverter(k),
        i_b_a: i_ac,
        mcb_a: mcb,
        rcd,
        cable,
    });
}

/// Battery: compatibility with a hybrid inverter (DC coupling) or its own AC circuit.
fn battery_checks(ev: &mut Evaluation, inputs: &Inputs, b: &BatteryInputs) {
    let s = &inputs.settings;
    let model = b.model.trim();
    match s.battery_coupling {
        BatteryCoupling::Dc => {
            if model.is_empty() {
                ev.errors.push(Msg::new("err.batteryModel"));
                return;
            }
            if model.to_ascii_uppercase().contains("SUN2000") {
                ev.errors
                    .push(Msg::new("err.batteryIsInverter").text("model", model));
                return;
            }
            // Fine when one of the inverters takes it.
            let mut unknown = false;
            let mut fits = false;
            let mut names = Vec::new();
            for inv in &inputs.inverters {
                match &inv.facts.batteries {
                    None => unknown = true,
                    Some(list) => {
                        if list.iter().any(|x| x.eq_ignore_ascii_case(model)) {
                            fits = true;
                        }
                        names.push(inv.facts.model.clone());
                    }
                }
            }
            if fits {
                return;
            }
            if unknown {
                ev.warnings
                    .push(Msg::new("warn.batteryUnknown").text("model", model));
            } else {
                ev.errors.push(
                    Msg::new("err.batteryIncompatible")
                        .text("model", model)
                        .text("inverters", names.join(", ")),
                );
            }
        }
        BatteryCoupling::Ac => {
            if model.to_ascii_uppercase().contains("SUN2000") {
                ev.errors
                    .push(Msg::new("err.batteryIsInverter").text("model", model));
            }
            let i_b = s.battery_ac_kw * 1000.0 / (3f64.sqrt() * 400.0);
            let mcb = next_mcb(i_b);
            if s.battery_rcd.is_none() {
                ev.errors.push(Msg::new("err.batteryRcd"));
            }
            let cable =
                cables::size_ac_cable(mcb.unwrap_or(0), i_b, None, line(s, 1.0, true), None);
            for e in &cable.errors {
                ev.errors.push(
                    Msg::new("err.cableOf")
                        .text("circuit", "battery")
                        .text("key", e.key.clone())
                        .with(e),
                );
            }
            ev.circuits.push(Circuit {
                kind: CircuitKind::Battery,
                i_b_a: i_b,
                mcb_a: mcb,
                rcd: s.battery_rcd,
                cable: Some(cable),
            });
        }
    }
}

// ------------------------------------------------------------------------------- earthing

/// Something the drawing connects to the green PE / equipotential line.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EarthNode {
    pub id: String,
    pub label: Msg,
    pub pe_linked: bool,
    #[specta(optional)]
    pub pe_mm2: Option<f64>,
    #[specta(optional)]
    pub note: Option<Msg>,
}

/// Earthing of the diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EarthingModel {
    pub earthing: Option<Earthing>,
    pub foundation_to_met: bool,
    #[specta(optional)]
    pub met_mm2: Option<f64>,
    /// PEN split drawn at the main board (TN-C-S).
    pub pen_split_drawn: bool,
    pub pen_after_split: bool,
    pub cable_labels: Vec<String>,
    pub nodes: Vec<EarthNode>,
    /// The PV structure is bonded to the lightning protection.
    pub lps_bond_required: bool,
    pub lps_bond_drawn: bool,
}

fn earthing_model(inputs: &Inputs, ev: &Evaluation) -> EarthingModel {
    let s = &inputs.settings;
    let mut nodes = Vec::new();
    for d in &ev.devices {
        let is_spd = matches!(
            d.id,
            DeviceId::AcSpdOrigin | DeviceId::AcSpdInverter | DeviceId::DcSpd
        );
        if is_spd && d.drawn() {
            nodes.push(EarthNode {
                id: format!("spd:{:?}:{}", d.id, d.inverter.map_or(-1, i64::from)),
                label: d.label.clone(),
                pe_linked: true,
                pe_mm2: d.spd.map(cables::spd_earth_lead_mm2),
                note: None,
            });
        }
        if d.id == DeviceId::CombinerBox && d.drawn() {
            nodes.push(EarthNode {
                id: format!("gak:{}", d.inverter.map_or(-1, i64::from)),
                label: Msg::new("earth.gak"),
                pe_linked: true,
                pe_mm2: Some(cables::spd_earth_lead_mm2(SpdType::T12)),
                note: None,
            });
        }
    }
    for (k, inv) in inputs.inverters.iter().enumerate() {
        let k = u32::try_from(k).unwrap_or(u32::MAX);
        let circuit_pe = ev
            .circuits
            .iter()
            .find(|c| c.kind == CircuitKind::Inverter(k))
            .and_then(|c| c.cable.as_ref())
            .map_or(6.0, |c| c.pe_mm2);
        let builtin_t1 = ev
            .device(DeviceId::DcSpd, Some(k))
            .is_some_and(|d| d.builtin && d.spd == Some(SpdType::T1));
        let (pe, note) = if builtin_t1 && circuit_pe < 16.0 {
            // The built-in type I+II acts as the type 1 protection.
            (
                cables::spd_earth_lead_mm2(SpdType::T1),
                Some(Msg::new("earth.inverterType1")),
            )
        } else {
            (circuit_pe, None)
        };
        nodes.push(EarthNode {
            id: format!("inverter:{k}"),
            label: Msg::new("earth.inverter").text("inv", inv.name.clone()),
            pe_linked: true,
            pe_mm2: Some(pe),
            note,
        });
    }
    if inputs.battery.is_some() {
        nodes.push(EarthNode {
            id: "battery".into(),
            label: Msg::new("earth.battery"),
            pe_linked: true,
            pe_mm2: Some(6.0),
            note: Some(Msg::new("earth.batteryNote")),
        });
    }
    let lps_bond = s.lightning == LightningProtection::SeparationNotKept;
    nodes.push(EarthNode {
        id: "pv_structure".into(),
        label: Msg::new("earth.structure"),
        pe_linked: true,
        pe_mm2: Some(cables::array_bonding_mm2(lps_bond)),
        note: None,
    });
    if let Some(c) = ev.circuits.iter().find(|c| c.kind == CircuitKind::Ev) {
        nodes.push(EarthNode {
            id: "ev".into(),
            label: Msg::new("earth.ev"),
            pe_linked: true,
            pe_mm2: c.cable.as_ref().map(|c| c.pe_mm2),
            note: None,
        });
    }
    let mut labels = vec![ev.main_cable.label.clone()];
    labels.extend(
        ev.circuits
            .iter()
            .filter_map(|c| c.cable.as_ref().map(|c| c.label.clone())),
    );
    EarthingModel {
        earthing: Some(s.earthing),
        foundation_to_met: true,
        met_mm2: Some(s.foundation_earth_mm2).filter(|m| *m > 0.0),
        pen_split_drawn: s.earthing == Earthing::TnCS,
        pen_after_split: false,
        cable_labels: labels,
        nodes,
        lps_bond_required: lps_bond,
        lps_bond_drawn: lps_bond,
    }
}

/// Checks of the earthing drawing (empty: fine).
#[must_use]
pub fn validate_earthing(m: &EarthingModel) -> Vec<Msg> {
    let mut out = Vec::new();
    if !m.foundation_to_met || m.met_mm2.is_none() {
        out.push(Msg::new("earthErr.foundation"));
    }
    if m.earthing == Some(Earthing::TnCS) {
        if !m.pen_split_drawn {
            out.push(Msg::new("earthErr.penSplit"));
        }
        if m.pen_after_split {
            out.push(Msg::new("earthErr.penAfterSplit"));
        }
    }
    for l in &m.cable_labels {
        let bare = l.split(" × ").last().unwrap_or(l);
        if !(bare.starts_with("LNPE 5×") || bare.starts_with("LNPE 3×")) {
            out.push(Msg::new("earthErr.cableWithoutPe").text("cable", l.clone()));
        }
    }
    for n in &m.nodes {
        if !n.pe_linked {
            out.push(Msg::new("earthErr.notLinked").text("node", n.label.key.clone()));
        } else if n.pe_mm2.is_none() {
            out.push(Msg::new("earthErr.noSection").text("node", n.label.key.clone()));
        }
    }
    if !m.nodes.iter().any(|n| n.id.starts_with("inverter:")) {
        out.push(Msg::new("earthErr.inverterNotEarthed"));
    }
    if !m.nodes.iter().any(|n| n.id == "pv_structure") {
        out.push(Msg::new("earthErr.structureNotEarthed"));
    }
    if m.lps_bond_required && !m.lps_bond_drawn {
        out.push(Msg::new("earthErr.lpsBond"));
    }
    out
}
