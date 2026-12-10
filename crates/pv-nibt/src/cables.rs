//! Cable and protective-conductor sizing (NIBT / SN 411000 §5.2.3 and §5.4), copper.
//!
//! - AC: `I_b ≤ I_n ≤ I_z` with `I_z = I_z,table(method) · k_temperature · k_grouping`, then
//!   the voltage drop.
//! - DC: `I_b = 1.25 · I_SC · N_parallel`, H1Z2Z2-K (EN 50618), at least 6 mm² (Younergy),
//!   drop at the hot MPP voltage ≤ 1 %.
//! - PE: `S ≤ 16 → S`; `16 < S ≤ 35 → 16`; `S > 35 → S/2`.
//!
//! Ported from the Younergy single-line tool (energyswitCH, `cables.py`), with its rules.

use pv_model::InstallMethod;
use serde::Serialize;
use specta::Type;

use crate::Msg;

/// Resistivity of copper at its operating temperature [Ω·mm²/m] (conservative against
/// 0.01786 at 20 °C).
pub const RHO_CU: f64 = 0.0225;

pub const AC_SECTIONS: [f64; 12] = [
    1.5, 2.5, 4.0, 6.0, 10.0, 16.0, 25.0, 35.0, 50.0, 70.0, 95.0, 120.0,
];
pub const DC_SECTIONS: [f64; 6] = [4.0, 6.0, 10.0, 16.0, 25.0, 35.0];
/// Younergy standard for the PV DC cable (EN 50618 minimum: 4 mm²).
pub const DC_MIN_MM2: f64 = 6.0;

/// Default section per protective-device rating [A → mm²].
pub const DEFAULT_AC_SECTION: [(u32, f64); 15] = [
    (10, 1.5),
    (13, 1.5),
    (16, 2.5),
    (20, 2.5),
    (25, 4.0),
    (32, 6.0),
    (40, 10.0),
    (50, 16.0),
    (63, 16.0),
    (80, 25.0),
    (100, 35.0),
    (125, 50.0),
    (160, 70.0),
    (200, 95.0),
    (250, 120.0),
];

/// Sections of the I_z tables [mm²].
const IZ_SECTIONS: [f64; 16] = [
    1.5, 2.5, 4.0, 6.0, 10.0, 16.0, 25.0, 35.0, 50.0, 70.0, 95.0, 120.0, 150.0, 185.0, 240.0, 300.0,
];

/// I_z [A], Cu/PVC 70 °C, 3 loaded conductors, ambient 30 °C (IEC 60364-5-52 tables B.52.4 /
/// B.52.10, identical in NIBT 5.2.3), per section of [`IZ_SECTIONS`]; `NAN`: not tabulated
/// (150–300 mm² for B1 / B2).
fn iz_row(method: InstallMethod) -> [f64; 16] {
    const N: f64 = f64::NAN;
    match method {
        InstallMethod::A1 => [
            13.5, 18.0, 24.0, 31.0, 42.0, 56.0, 73.0, 89.0, 108.0, 136.0, 164.0, 188.0, 216.0,
            245.0, 286.0, 328.0,
        ],
        InstallMethod::A2 => [
            13.0, 17.5, 23.0, 29.0, 39.0, 52.0, 68.0, 83.0, 99.0, 125.0, 150.0, 172.0, 196.0,
            223.0, 261.0, 298.0,
        ],
        InstallMethod::B1 => [
            15.5, 21.0, 28.0, 36.0, 50.0, 68.0, 89.0, 110.0, 134.0, 171.0, 207.0, 239.0, N, N, N, N,
        ],
        InstallMethod::B2 => [
            15.0, 20.0, 27.0, 34.0, 46.0, 62.0, 80.0, 99.0, 118.0, 149.0, 179.0, 206.0, N, N, N, N,
        ],
        InstallMethod::C => [
            17.5, 24.0, 32.0, 41.0, 57.0, 76.0, 96.0, 119.0, 144.0, 184.0, 223.0, 259.0, 299.0,
            341.0, 403.0, 464.0,
        ],
        InstallMethod::E => [
            18.5, 25.0, 34.0, 43.0, 60.0, 80.0, 101.0, 126.0, 153.0, 196.0, 238.0, 276.0, 318.0,
            362.0, 424.0, 486.0,
        ],
        // In ducts in the ground (B.52.4 column D1, ground at 20 °C).
        InstallMethod::D1 => [
            18.0, 24.0, 30.0, 38.0, 50.0, 64.0, 82.0, 98.0, 116.0, 143.0, 169.0, 192.0, 217.0,
            243.0, 280.0, 316.0,
        ],
    }
}

/// Tabulated I_z of `section` [A]; `None` when not tabulated.
#[must_use]
pub fn iz_table(method: InstallMethod, section: f64) -> Option<f64> {
    let i = IZ_SECTIONS
        .iter()
        .position(|s| (s - section).abs() < 1e-9)?;
    let v = iz_row(method)[i];
    v.is_finite().then_some(v)
}

/// Ambient temperature factor, PVC in air (table B.52.14).
const K_TEMP: [(f64, f64); 7] = [
    (20.0, 1.12),
    (25.0, 1.06),
    (30.0, 1.00),
    (35.0, 0.94),
    (40.0, 0.87),
    (45.0, 0.79),
    (50.0, 0.71),
];
/// Grouping factor, bunched on a surface (table B.52.17, item 1), for 1–9 circuits.
const K_GROUP: [f64; 9] = [1.00, 0.80, 0.70, 0.65, 0.60, 0.57, 0.54, 0.52, 0.50];

/// I_z of H1Z2Z2-K (EN 50618, table A.3), single cable in free air, 60 °C ambient.
const IZ_DC: [(f64, f64); 6] = [
    (4.0, 55.0),
    (6.0, 70.0),
    (10.0, 98.0),
    (16.0, 132.0),
    (25.0, 176.0),
    (35.0, 218.0),
];

fn iz_dc(section: f64) -> f64 {
    IZ_DC
        .iter()
        .find(|(s, _)| (s - section).abs() < 1e-9)
        .map_or(0.0, |(_, i)| *i)
}

/// Factor of the next tabulated temperature ≥ `ambient_c` (conservative).
#[must_use]
pub fn k_temperature(ambient_c: f64) -> f64 {
    K_TEMP
        .iter()
        .find(|(t, _)| *t >= ambient_c)
        .map_or(K_TEMP[K_TEMP.len() - 1].1, |(_, k)| *k)
}

#[must_use]
pub fn k_grouping(n: u32) -> f64 {
    K_GROUP[(n.clamp(1, 9) - 1) as usize]
}

/// I_z of `n` identical cables in parallel, bunched (grouping factor for `n` circuits);
/// `None` when not tabulated.
#[must_use]
pub fn parallel_iz(method: InstallMethod, section: f64, n: u32, ambient_c: f64) -> Option<f64> {
    let n = n.max(1);
    iz_table(method, section).map(|iz| f64::from(n) * iz * k_temperature(ambient_c) * k_grouping(n))
}

/// NIBT 5.4.3.1: PE of the same material as the phase conductor.
#[must_use]
pub fn pe_section(phase_mm2: f64) -> f64 {
    if phase_mm2 <= 16.0 {
        phase_mm2
    } else if phase_mm2 <= 35.0 {
        16.0
    } else {
        phase_mm2 / 2.0
    }
}

/// Earthing conductor of a surge protection: type 1 or 1+2 → ≥ 16 mm² Cu; type 2 → ≥ 6 mm².
#[must_use]
pub fn spd_earth_lead_mm2(spd: pv_model::SpdType) -> f64 {
    match spd {
        pv_model::SpdType::T2 => 6.0,
        pv_model::SpdType::T1 | pv_model::SpdType::T12 => 16.0,
    }
}

/// Bonding of the PV structure: 16 mm² when bonded to the lightning protection, else 6.
#[must_use]
pub fn array_bonding_mm2(to_lightning_protection: bool) -> f64 {
    if to_lightning_protection {
        16.0
    } else {
        6.0
    }
}

/// Voltage drop [%] of a line at `i_b`.
#[must_use]
pub fn ac_voltage_drop_pct(i_b: f64, length_m: f64, section: f64, three_phase: bool) -> f64 {
    if three_phase {
        3f64.sqrt() * i_b * length_m * RHO_CU / section / 400.0 * 100.0
    } else {
        2.0 * i_b * length_m * RHO_CU / section / 230.0 * 100.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum CableKind {
    /// Three-phase (5 conductors with PE).
    Ac3,
    /// Single-phase (3 conductors with PE).
    Ac1,
    Dc,
}

/// A sized cable.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CableResult {
    pub section_mm2: f64,
    pub length_m: Option<f64>,
    pub i_b_a: f64,
    /// Corrected ampacity [A].
    pub i_z_a: Option<f64>,
    pub vd_pct: Option<f64>,
    pub pe_mm2: f64,
    pub kind: CableKind,
    /// Section chosen by hand.
    pub manual: bool,
    /// Identical cables in parallel (supply).
    pub parallel: u32,
    pub label: String,
    pub notes: Vec<Msg>,
    pub errors: Vec<Msg>,
}

/// Designation of a cable: `LNPE 5×16 mm² – L = 15 m`, `H1Z2Z2-K 1×6 mm²`.
#[must_use]
pub fn label(
    kind: CableKind,
    section: f64,
    parallel: u32,
    length_m: Option<f64>,
    manual: bool,
) -> String {
    let s = fmt(section);
    let mut base = match kind {
        CableKind::Dc => format!("H1Z2Z2-K 1×{s} mm²"),
        CableKind::Ac1 => format!("LNPE 3×{s} mm²"),
        CableKind::Ac3 => format!("LNPE 5×{s} mm²"),
    };
    if parallel > 1 {
        base = format!("{parallel} × {base}");
    }
    if let Some(l) = length_m.filter(|l| *l > 0.0) {
        base = format!("{base} – L = {} m", fmt(l));
    }
    if manual {
        base.push_str(" *");
    }
    base
}

/// A number without useless decimals (`16`, `2.5`).
#[must_use]
pub fn fmt(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round())
    } else {
        let s = format!("{r:.2}");
        s.trim_end_matches('0').to_owned()
    }
}

fn next_section(table: &[f64], s: f64) -> Option<f64> {
    table.iter().copied().find(|x| *x > s + 1e-9)
}

/// Options of an AC line.
#[derive(Debug, Clone, Copy)]
pub struct AcLine {
    pub method: InstallMethod,
    pub ambient_c: f64,
    pub grouped: u32,
    pub max_vd_pct: f64,
    pub three_phase: bool,
}

/// Sizes an AC line protected at `i_n` carrying `i_b`.
#[must_use]
pub fn size_ac_cable(
    i_n: u32,
    i_b: f64,
    length_m: Option<f64>,
    line: AcLine,
    override_mm2: Option<f64>,
) -> CableResult {
    let k = k_temperature(line.ambient_c) * k_grouping(line.grouped);
    let iz = |s: f64| iz_table(line.method, s).unwrap_or(0.0) * k;
    let length = length_m.filter(|l| *l > 0.0);
    let drop = |s: f64| length.map(|l| ac_voltage_drop_pct(i_b, l, s, line.three_phase));
    let mut notes = Vec::new();
    let mut errors = Vec::new();
    let last = AC_SECTIONS[AC_SECTIONS.len() - 1];
    let s = if let Some(s) = override_mm2 {
        s
    } else {
        let mut s = DEFAULT_AC_SECTION
            .iter()
            .find(|(r, _)| *r >= i_n)
            .map_or(last, |(_, s)| *s);
        let start = s;
        while iz(s) < f64::from(i_n) && s < last {
            s = next_section(&AC_SECTIONS, s).unwrap_or(last);
        }
        if (s - start).abs() > 1e-9 {
            notes.push(
                Msg::new("cable.raisedIz")
                    .num("from", start)
                    .num("to", s)
                    .num("k", k)
                    .num("in", f64::from(i_n)),
            );
        }
        let before = s;
        while drop(s).is_some_and(|d| d > line.max_vd_pct) && s < last {
            s = next_section(&AC_SECTIONS, s).unwrap_or(last);
        }
        if (s - before).abs() > 1e-9 {
            notes.push(
                Msg::new("cable.raisedDrop")
                    .num("from", before)
                    .num("to", s)
                    .num("max", line.max_vd_pct),
            );
        }
        s
    };
    let vd = drop(s);
    if iz(s) < f64::from(i_n) {
        errors.push(
            Msg::new("cable.izBelowIn")
                .num("iz", iz(s))
                .num("in", f64::from(i_n)),
        );
    }
    if i_b > f64::from(i_n) + 1e-9 {
        errors.push(
            Msg::new("cable.ibAboveIn")
                .num("ib", i_b)
                .num("in", f64::from(i_n)),
        );
    }
    if let Some(v) = vd.filter(|v| *v > line.max_vd_pct) {
        errors.push(
            Msg::new("cable.drop")
                .num("vd", v)
                .num("max", line.max_vd_pct),
        );
    }
    let kind = if line.three_phase {
        CableKind::Ac3
    } else {
        CableKind::Ac1
    };
    let manual = override_mm2.is_some();
    CableResult {
        section_mm2: s,
        length_m: length,
        i_b_a: i_b,
        i_z_a: Some(iz(s)),
        vd_pct: vd,
        pe_mm2: pe_section(s),
        kind,
        manual,
        parallel: 1,
        label: label(kind, s, 1, length, manual),
        notes,
        errors,
    }
}

/// DC cable for `n_parallel` strings. The drop uses the loop length (2·L) at I_MPP.
/// `min_mm2`: the section is at least this (the one the cabling orders).
#[must_use]
pub fn size_dc_cable(
    i_sc: f64,
    n_parallel: u32,
    length_m: Option<f64>,
    u_mpp_hot_v: Option<f64>,
    i_mpp: f64,
    max_vd_pct: f64,
    min_mm2: Option<f64>,
) -> CableResult {
    let n = f64::from(n_parallel.max(1));
    let i_b = 1.25 * i_sc * n;
    let length = length_m.filter(|l| *l > 0.0);
    let vd = |s: f64| match (length, u_mpp_hot_v) {
        (Some(l), Some(u)) if u > 0.0 => Some(2.0 * l * i_mpp * n * RHO_CU / s / u * 100.0),
        _ => None,
    };
    let last = DC_SECTIONS[DC_SECTIONS.len() - 1];
    let mut notes = Vec::new();
    let mut errors = Vec::new();
    let mut s = DC_SECTIONS
        .iter()
        .copied()
        .find(|x| *x >= DC_MIN_MM2.max(min_mm2.unwrap_or(0.0)) - 1e-9 && iz_dc(*x) >= i_b)
        .unwrap_or(last);
    let before = s;
    while vd(s).is_some_and(|v| v > max_vd_pct) && s < last {
        s = next_section(&DC_SECTIONS, s).unwrap_or(last);
    }
    if (s - before).abs() > 1e-9 {
        notes.push(
            Msg::new("cable.raisedDcDrop")
                .num("from", before)
                .num("to", s)
                .num("max", max_vd_pct),
        );
    }
    if iz_dc(s) < i_b {
        errors.push(Msg::new("cable.dcIz").num("iz", iz_dc(s)).num("ib", i_b));
    }
    let v = vd(s);
    if let Some(v) = v.filter(|v| *v > max_vd_pct) {
        errors.push(Msg::new("cable.dcDrop").num("vd", v).num("max", max_vd_pct));
    }
    CableResult {
        section_mm2: s,
        length_m: length,
        i_b_a: i_b,
        i_z_a: Some(iz_dc(s)),
        vd_pct: v,
        pe_mm2: 0.0,
        kind: CableKind::Dc,
        manual: false,
        parallel: 1,
        label: label(CableKind::Dc, s, 1, length, false),
        notes,
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: AcLine = AcLine {
        method: InstallMethod::C,
        ambient_c: 30.0,
        grouped: 1,
        max_vd_pct: 3.0,
        three_phase: true,
    };

    #[test]
    fn ac_default_table_and_pe() {
        let r = size_ac_cable(50, 47.9, Some(15.0), C, None);
        assert!((r.section_mm2 - 16.0).abs() < 1e-9 && (r.pe_mm2 - 16.0).abs() < 1e-9);
        assert_eq!(r.label, "LNPE 5×16 mm² – L = 15 m");
        assert!((pe_section(25.0) - 16.0).abs() < 1e-9 && (pe_section(70.0) - 35.0).abs() < 1e-9);
    }

    #[test]
    fn ac_voltage_drop_raises_the_section() {
        let line = AcLine {
            max_vd_pct: 1.0,
            ..C
        };
        let r = size_ac_cable(16, 14.5, Some(60.0), line, None);
        assert!(r.section_mm2 > 2.5 && r.vd_pct.unwrap() <= 1.0);
        assert!(r.errors.is_empty());
    }

    #[test]
    fn dc_is_at_least_6_mm2() {
        let r = size_dc_cable(15.43, 1, Some(20.0), Some(330.0), 14.73, 1.0, None);
        assert!((r.section_mm2 - 6.0).abs() < 1e-9);
        assert_eq!(r.label, "H1Z2Z2-K 1×6 mm² – L = 20 m");
    }

    #[test]
    fn spd_earth_leads() {
        assert!((spd_earth_lead_mm2(pv_model::SpdType::T12) - 16.0).abs() < 1e-9);
        assert!((spd_earth_lead_mm2(pv_model::SpdType::T2) - 6.0).abs() < 1e-9);
    }

    #[test]
    fn parallel_supply_cables() {
        // Method C: 6 · 464 · 0.57 = 1587 A; 7 · 464 · 0.54 = 1754 A.
        let six = parallel_iz(InstallMethod::C, 300.0, 6, 30.0).unwrap();
        assert!((six - 1586.88).abs() < 0.01);
        let seven = parallel_iz(InstallMethod::C, 300.0, 7, 30.0).unwrap();
        assert!(seven > 1600.0);
        assert!(parallel_iz(InstallMethod::B1, 240.0, 1, 30.0).is_none());
        assert_eq!(
            label(CableKind::Ac3, 300.0, 7, None, false),
            "7 × LNPE 5×300 mm²"
        );
    }
}
