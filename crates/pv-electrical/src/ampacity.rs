//! Current-carrying capacity of cables (NIBT / NIN SN 411000 §5.2.3, mirroring IEC 60364-5-52)
//! and the sizing of an AC line: `I_b ≤ I_n ≤ I_z` after derating, then the voltage drop.
//!
//! Ported from the Younergy cable-sizing tool (energyswitCH, `cable_sizing/tables.py` and
//! `ac.py`), with its reference cases. DC solar cable H1Z2Z2-K: KBE Solar DB+ datasheet (4–10
//! mm²) and EN 50618 table A.3 (16–35 mm²); in the ground, IEC B.52.3 column D1.

use pv_model::{DcInstall, InstallMethod, Insulation};

/// Standard sections [mm²].
pub const SIZES: [f64; 16] = [
    1.5, 2.5, 4.0, 6.0, 10.0, 16.0, 25.0, 35.0, 50.0, 70.0, 95.0, 120.0, 150.0, 185.0, 240.0, 300.0,
];
/// Standard circuit breakers [A].
pub const BREAKERS: [f64; 22] = [
    2.0, 4.0, 6.0, 10.0, 13.0, 16.0, 20.0, 25.0, 32.0, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0,
    200.0, 250.0, 320.0, 400.0, 500.0, 630.0,
];
/// Solar cable sections [mm²].
pub const DC_SECS: [f64; 6] = [4.0, 6.0, 10.0, 16.0, 25.0, 35.0];
/// Reactance from 50 mm² up [Ω/m]; negligible below.
const X_PER_M: f64 = 0.000_08;

/// Base insulation of a table: 70 °C (PVC column) or 90 °C (XLPE column).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Base {
    Pvc,
    Xlpe,
}

const fn base_t(b: Base) -> f64 {
    match b {
        Base::Pvc => 70.0,
        Base::Xlpe => 90.0,
    }
}

/// Insulation: its table column and its maximum conductor temperature [°C].
const fn insulation(i: Insulation) -> (Base, f64) {
    match i {
        Insulation::Hf70 | Insulation::Pvc | Insulation::Rubber70 => (Base::Pvc, 70.0),
        Insulation::Hf90 | Insulation::Xlpe => (Base::Xlpe, 90.0),
        Insulation::Rubber85 => (Base::Xlpe, 85.0),
    }
}

/// Copper current-carrying capacity [A], ambient 30 °C in air / 20 °C in the ground, per
/// section of [`SIZES`]: B.52.2 (PVC, 2 loaded), B.52.4 (PVC, 3), B.52.3 (XLPE, 2), B.52.5
/// (XLPE, 3); method E: B.52.10 / B.52.12.
#[allow(clippy::too_many_lines)]
fn amp_row(base: Base, loaded: u8, method: InstallMethod) -> [f64; 16] {
    use InstallMethod as M;
    match (base, loaded == 2, method) {
        (Base::Pvc, true, M::A1) => [
            14.5, 19.5, 26., 34., 46., 61., 80., 99., 119., 151., 182., 210., 240., 273., 321.,
            367.,
        ],
        (Base::Pvc, true, M::A2) => [
            14., 18.5, 25., 32., 43., 57., 75., 92., 110., 139., 167., 192., 219., 248., 291., 334.,
        ],
        (Base::Pvc, true, M::B1) => [
            17.5, 24., 32., 41., 57., 76., 101., 125., 151., 192., 232., 269., 300., 341., 400.,
            458.,
        ],
        (Base::Pvc, true, M::B2) => [
            16.5, 23., 30., 38., 52., 69., 90., 111., 133., 168., 201., 232., 258., 294., 344.,
            394.,
        ],
        (Base::Pvc, true, M::C) => [
            19.5, 27., 36., 46., 63., 85., 112., 138., 168., 213., 258., 299., 344., 392., 461.,
            530.,
        ],
        (Base::Pvc, true, M::E) => [
            22., 30., 40., 51., 70., 94., 119., 148., 180., 232., 282., 328., 379., 434., 514.,
            593.,
        ],
        (Base::Pvc, true, M::D1) => [
            22., 29., 37., 46., 60., 78., 99., 119., 140., 173., 204., 231., 261., 292., 336., 379.,
        ],
        (Base::Pvc, false, M::A1) => [
            13.5, 18., 24., 31., 42., 56., 73., 89., 108., 136., 164., 188., 216., 245., 286., 328.,
        ],
        (Base::Pvc, false, M::A2) => [
            13., 17.5, 23., 29., 39., 52., 68., 83., 99., 125., 150., 172., 196., 223., 261., 298.,
        ],
        (Base::Pvc, false, M::B1) => [
            15.5, 21., 28., 36., 50., 68., 89., 110., 134., 171., 207., 239., 262., 296., 346.,
            394.,
        ],
        (Base::Pvc, false, M::B2) => [
            15., 20., 27., 34., 46., 62., 80., 99., 118., 149., 179., 206., 225., 255., 297., 339.,
        ],
        (Base::Pvc, false, M::C) => [
            17.5, 24., 32., 41., 57., 76., 96., 119., 144., 184., 223., 259., 299., 341., 403.,
            464.,
        ],
        (Base::Pvc, false, M::E) => [
            18.5, 25., 34., 43., 60., 80., 101., 126., 153., 198., 238., 278., 319., 364., 430.,
            497.,
        ],
        (Base::Pvc, false, M::D1) => [
            18., 24., 30., 38., 50., 64., 82., 98., 116., 143., 169., 192., 217., 243., 280., 316.,
        ],
        (Base::Xlpe, true, M::A1) => [
            19., 26., 35., 45., 61., 81., 106., 131., 158., 200., 241., 278., 318., 362., 424.,
            486.,
        ],
        (Base::Xlpe, true, M::A2) => [
            18.5, 25., 33., 42., 57., 76., 99., 121., 145., 183., 220., 253., 290., 329., 386.,
            442.,
        ],
        (Base::Xlpe, true, M::B1) => [
            23., 31., 42., 54., 75., 100., 133., 164., 198., 253., 306., 354., 393., 449., 528.,
            603.,
        ],
        (Base::Xlpe, true, M::B2) => [
            22., 30., 40., 51., 69., 91., 119., 146., 175., 221., 265., 305., 334., 384., 459.,
            532.,
        ],
        (Base::Xlpe, true, M::C) => [
            24., 33., 45., 58., 80., 107., 138., 171., 209., 269., 328., 382., 441., 506., 599.,
            693.,
        ],
        (Base::Xlpe, true, M::E) => [
            26., 36., 49., 63., 86., 115., 149., 185., 225., 289., 352., 410., 473., 542., 641.,
            741.,
        ],
        (Base::Xlpe, true, M::D1) => [
            25., 33., 43., 53., 71., 91., 116., 139., 164., 203., 239., 271., 306., 343., 395.,
            446.,
        ],
        (Base::Xlpe, false, M::A1) => [
            17., 23., 31., 40., 54., 73., 95., 117., 141., 179., 216., 249., 285., 324., 380., 435.,
        ],
        (Base::Xlpe, false, M::A2) => [
            16.5, 22., 30., 38., 51., 68., 89., 109., 130., 164., 197., 227., 259., 295., 346.,
            396.,
        ],
        (Base::Xlpe, false, M::B1) => [
            20., 28., 37., 48., 66., 88., 117., 144., 175., 222., 269., 312., 342., 384., 450.,
            514.,
        ],
        (Base::Xlpe, false, M::B2) => [
            19.5, 26., 35., 44., 60., 80., 105., 128., 154., 194., 233., 268., 300., 340., 398.,
            455.,
        ],
        (Base::Xlpe, false, M::C) => [
            22., 30., 40., 52., 71., 96., 119., 147., 179., 229., 278., 322., 371., 424., 500.,
            576.,
        ],
        (Base::Xlpe, false, M::E) => [
            23., 32., 42., 54., 75., 100., 127., 158., 192., 246., 298., 346., 399., 456., 538.,
            621.,
        ],
        (Base::Xlpe, false, M::D1) => [
            21., 28., 36., 44., 58., 75., 96., 115., 135., 167., 197., 223., 251., 281., 324., 365.,
        ],
    }
}

/// Ambient air temperature factors, reference 30 °C (B.52.14).
const KTEMP_PVC: [(f64, f64); 13] = [
    (10., 1.22),
    (15., 1.17),
    (20., 1.12),
    (25., 1.06),
    (30., 1.00),
    (35., 0.94),
    (40., 0.87),
    (45., 0.79),
    (50., 0.71),
    (55., 0.61),
    (60., 0.50),
    (65., 0.35),
    (70., 0.0),
];
const KTEMP_XLPE: [(f64, f64); 16] = [
    (10., 1.15),
    (15., 1.12),
    (20., 1.08),
    (25., 1.04),
    (30., 1.00),
    (35., 0.96),
    (40., 0.91),
    (45., 0.87),
    (50., 0.82),
    (55., 0.76),
    (60., 0.71),
    (65., 0.65),
    (70., 0.58),
    (75., 0.50),
    (80., 0.41),
    (85., 0.29),
];
/// Ground temperature factors, reference 20 °C (B.52.15).
const KT_GROUND_PVC: [(f64, f64); 11] = [
    (10., 1.10),
    (15., 1.05),
    (20., 1.00),
    (25., 0.95),
    (30., 0.89),
    (35., 0.84),
    (40., 0.77),
    (45., 0.71),
    (50., 0.63),
    (55., 0.55),
    (60., 0.45),
];
const KT_GROUND_XLPE: [(f64, f64); 15] = [
    (10., 1.07),
    (15., 1.04),
    (20., 1.00),
    (25., 0.96),
    (30., 0.93),
    (35., 0.89),
    (40., 0.85),
    (45., 0.80),
    (50., 0.76),
    (55., 0.71),
    (60., 0.65),
    (65., 0.60),
    (70., 0.53),
    (75., 0.46),
    (80., 0.38),
];
/// Soil thermal resistivity [K·m/W] → factor, cables in buried ducts (B.52.16).
const K_SOIL: [(f64, f64); 7] = [
    (0.5, 1.28),
    (0.7, 1.20),
    (1.0, 1.18),
    (1.5, 1.10),
    (2.0, 1.05),
    (2.5, 1.00),
    (3.0, 0.96),
];
/// Single-core cables in single-way ducts in the ground (B.52.19 B), 2–20 ducts; columns:
/// touching, 0.25 m, 0.5 m, 1 m apart.
const K_DUCT: [[f64; 4]; 19] = [
    [0.80, 0.90, 0.90, 0.95],
    [0.70, 0.80, 0.85, 0.90],
    [0.65, 0.75, 0.80, 0.90],
    [0.60, 0.70, 0.80, 0.90],
    [0.60, 0.70, 0.80, 0.90],
    [0.53, 0.66, 0.76, 0.87],
    [0.50, 0.63, 0.74, 0.87],
    [0.47, 0.61, 0.73, 0.86],
    [0.45, 0.59, 0.72, 0.85],
    [0.43, 0.57, 0.70, 0.85],
    [0.41, 0.56, 0.69, 0.84],
    [0.39, 0.54, 0.68, 0.84],
    [0.37, 0.53, 0.68, 0.83],
    [0.35, 0.52, 0.67, 0.83],
    [0.34, 0.51, 0.66, 0.83],
    [0.33, 0.50, 0.65, 0.82],
    [0.31, 0.49, 0.65, 0.82],
    [0.30, 0.48, 0.64, 0.82],
    [0.29, 0.47, 0.63, 0.81],
];
/// Grouping, bunched in air / on a surface / enclosed (B.52.17 item 1), 1–20 circuits.
const KGROUP: [f64; 20] = [
    1.00, 0.80, 0.70, 0.65, 0.60, 0.57, 0.54, 0.52, 0.50, 0.48, 0.46, 0.45, 0.44, 0.43, 0.42, 0.41,
    0.40, 0.39, 0.39, 0.38,
];
/// Single layer on a perforated tray (B.52.17 item 4), 1–9 circuits.
const KGROUP_TRAY: [f64; 9] = [1.00, 0.88, 0.82, 0.77, 0.75, 0.73, 0.73, 0.72, 0.72];

/// Solar cable H1Z2Z2-K current-carrying capacity [A] per section of [`DC_SECS`].
const fn kbe(install: DcInstall) -> [f64; 6] {
    match install {
        DcInstall::Air => [57., 72., 98., 132., 176., 218.],
        DcInstall::Surface => [54., 69., 96., 125., 167., 207.],
        DcInstall::Touching => [45., 58., 80., 107., 142., 176.],
        DcInstall::Soil => [43., 53., 71., 91., 116., 139.],
    }
}
/// Solar cable in conduit or trunking (IEC B.52.3 column B1, XLPE, 2 loaded) [A].
const IZ_B1_DC: [f64; 6] = [42., 54., 75., 100., 133., 164.];
/// Solar cable in air, KBE datasheet (reference 30 °C), above 70 °C IEC B.52.14 XLPE.
const KT_AIR_PV: [(f64, f64); 10] = [
    (0., 1.22),
    (10., 1.15),
    (20., 1.08),
    (30., 1.00),
    (40., 0.91),
    (50., 0.82),
    (60., 0.71),
    (70., 0.58),
    (75., 0.50),
    (80., 0.41),
];
/// Tinned class 5 conductor resistance at 20 °C [mΩ/m] (EN 60228), per [`DC_SECS`].
const KBE_R20: [f64; 6] = [5.09, 3.39, 1.95, 1.24, 0.795, 0.565];

/// Outer diameter of a solar cable [mm] per [`DC_SECS`] (4–10 KBE, 16–35 typical).
pub const DC_OD: [f64; 6] = [5.4, 6.0, 7.1, 8.7, 10.3, 11.9];
/// Earth cable T-Litze 16 mm² [mm].
pub const EARTH_OD: f64 = 8.6;
/// Multi-core AC cable 5G… outer diameter (FG16M16 / FG16OM16, typical) [mm²→mm].
pub const AC_OD_MULTI: [(f64, f64); 12] = [
    (1.5, 11.1),
    (2.5, 12.2),
    (4.0, 13.8),
    (6.0, 15.2),
    (10.0, 18.0),
    (16.0, 20.6),
    (25.0, 25.1),
    (35.0, 27.6),
    (50.0, 32.3),
    (70.0, 37.0),
    (95.0, 42.6),
    (120.0, 46.6),
];
/// Corrugated PE tubes: outer / inner diameter [mm].
pub const TUBES: [(f64, f64); 7] = [
    (50., 41.),
    (63., 52.),
    (75., 61.),
    (90., 76.),
    (110., 94.),
    (125., 107.),
    (160., 137.),
];

/// Linear interpolation in a `(x, y)` table, clamped at its ends (never below 0).
#[must_use]
pub fn interp(table: &[(f64, f64)], t: f64) -> f64 {
    let (Some(first), Some(last)) = (table.first(), table.last()) else {
        return 1.0;
    };
    if t <= first.0 {
        return first.1;
    }
    if t >= last.0 {
        return last.1.max(0.0);
    }
    table
        .windows(2)
        .find(|w| w[0].0 <= t && t <= w[1].0)
        .map_or(1.0, |w| {
            w[0].1 + (w[1].1 - w[0].1) * (t - w[0].0) / (w[1].0 - w[0].0)
        })
}

/// Grouping factor of `n` circuits bunched (B.52.17 item 1).
#[must_use]
pub fn group_factor(n: u32) -> f64 {
    KGROUP[(n.clamp(1, 20) - 1) as usize]
}

/// Grouping factor of `n` circuits in a single layer on a perforated tray.
#[must_use]
pub fn tray_group_factor(n: u32) -> f64 {
    KGROUP_TRAY[(n.clamp(1, 9) - 1) as usize]
}

/// Grouping factor of `n` buried ducts `gap` apart (0 touching, 1: 0.25 m, 2: 0.5 m, 3: 1 m).
#[must_use]
pub fn duct_group_factor(n: u32, gap: u8) -> f64 {
    if n <= 1 {
        1.0
    } else {
        K_DUCT[(n.min(20) - 2) as usize][usize::from(gap.min(3))]
    }
}

#[must_use]
pub fn soil_factor(rho: f64) -> f64 {
    K_SOIL
        .iter()
        .find(|(r, _)| (r - rho).abs() < 1e-9)
        .map_or(1.0, |(_, k)| *k)
}

/// Insulation scaling of the tabulated capacity (85 °C rubber from the 90 °C table:
/// `I ∝ √(θmax − θref)`).
fn amp_scale(ins: Insulation, ground: bool) -> f64 {
    let (b, tmax) = insulation(ins);
    if (tmax - base_t(b)).abs() < 1e-9 {
        return 1.0;
    }
    let reference = if ground { 20.0 } else { 30.0 };
    ((tmax - reference) / (base_t(b) - reference)).sqrt()
}

/// Temperature factor of an insulation at ambient `t`.
#[must_use]
pub fn temp_factor(ins: Insulation, t: f64, ground: bool) -> f64 {
    let (b, tmax) = insulation(ins);
    if (tmax - base_t(b)).abs() < 1e-9 {
        let table: &[(f64, f64)] = match (b, ground) {
            (Base::Pvc, false) => &KTEMP_PVC,
            (Base::Xlpe, false) => &KTEMP_XLPE,
            (Base::Pvc, true) => &KT_GROUND_PVC,
            (Base::Xlpe, true) => &KT_GROUND_XLPE,
        };
        return interp(table, t);
    }
    let reference = if ground { 20.0 } else { 30.0 };
    if t >= tmax {
        0.0
    } else {
        ((tmax - t) / (tmax - reference)).sqrt()
    }
}

/// Copper operating resistivity of an insulation [Ω·mm²/m] (Electrical Installation Guide
/// G29: 0.0222 at 70 °C, 0.0237 at 90 °C).
#[must_use]
pub fn rho_cu(ins: Insulation) -> f64 {
    let (_, tmax) = insulation(ins);
    0.0222 + (0.0237 - 0.0222) * (tmax - 70.0) / 20.0
}

/// Smallest standard breaker with `i_b ≤ I_n ≤ i_z`.
#[must_use]
pub fn pick_breaker(i_b: f64, i_z: f64) -> Option<f64> {
    BREAKERS
        .iter()
        .copied()
        .find(|&b| i_b <= b + 1e-9 && b <= i_z + 1e-9)
}

/// Resistance of a solar cable at conductor temperature `t_c` [Ω/m].
#[must_use]
pub fn dc_r(section: f64, t_c: f64) -> f64 {
    dc_index(section).map_or(f64::INFINITY, |i| {
        KBE_R20[i] / 1000.0 * (1.0 + 0.003_93 * (t_c - 20.0))
    })
}

fn dc_index(section: f64) -> Option<usize> {
    DC_SECS.iter().position(|s| (s - section).abs() < 1e-9)
}

/// Capacity of a solar cable [A] in its installation at ambient `t` (air) or ground
/// temperature, with `circuits` bunched (or ducts in the trench).
#[must_use]
pub fn dc_iz(section: f64, install: DcInstall, t: f64, circuits: u32) -> f64 {
    let Some(i) = dc_index(section) else {
        // Off the table: rated as the next smaller section.
        return DC_SECS
            .iter()
            .rev()
            .find(|s| **s <= section)
            .map_or(0.0, |s| dc_iz(*s, install, t, circuits));
    };
    let soil = install == DcInstall::Soil;
    let kt = if soil {
        interp(&KT_GROUND_XLPE, t)
    } else {
        interp(&KT_AIR_PV, t)
    };
    let kg = if soil {
        duct_group_factor(circuits, 0)
    } else {
        group_factor(circuits)
    };
    kbe(install)[i] * kt * kg
}

/// Capacity of a solar cable in conduit or trunking (method B1), ambient `t` [A].
#[must_use]
pub fn dc_iz_conduit(section: f64, t: f64, circuits: u32) -> f64 {
    dc_index(section).map_or(0.0, |i| {
        IZ_B1_DC[i] * interp(&KT_AIR_PV, t) * group_factor(circuits)
    })
}

/// Outer diameter of a solar cable [mm].
#[must_use]
pub fn dc_od(section: f64) -> f64 {
    dc_index(section).map_or_else(|| 6.0 * (section / 6.0).sqrt(), |i| DC_OD[i])
}

/// Outer diameter of a 5G… (or 3G…) AC cable [mm], scaled by √section off the table.
#[must_use]
pub fn ac_od(section: f64) -> f64 {
    AC_OD_MULTI
        .iter()
        .find(|(s, _)| (s - section).abs() < 1e-9)
        .map_or_else(
            || {
                let (s, d) = AC_OD_MULTI
                    .iter()
                    .min_by(|a, b| (a.0 - section).abs().total_cmp(&(b.0 - section).abs()))
                    .copied()
                    .unwrap_or((16.0, 20.6));
                (d * (section / s).sqrt() * 10.0).round() / 10.0
            },
            |(_, d)| *d,
        )
}

/// Conditions of an AC line.
#[derive(Debug, Clone, Copy)]
pub struct AcConditions {
    pub method: InstallMethod,
    pub insulation: Insulation,
    /// Ambient air (ground for D1) temperature [°C].
    pub ambient_c: f64,
    /// Circuits bunched (D1: ducts in the trench).
    pub grouped: u32,
    pub soil_rho: f64,
    pub duct_gap: u8,
    /// Three-phase (3 loaded conductors) or single-phase (2).
    pub three_phase: bool,
    pub voltage_v: f64,
    pub cos_phi: f64,
}

impl Default for AcConditions {
    fn default() -> Self {
        Self {
            method: InstallMethod::E,
            insulation: Insulation::Hf90,
            ambient_c: 30.0,
            grouped: 1,
            soil_rho: 2.5,
            duct_gap: 0,
            three_phase: true,
            voltage_v: 400.0,
            cos_phi: 1.0,
        }
    }
}

/// An AC line sized.
#[derive(Debug, Clone, PartialEq)]
pub struct AcSizing {
    pub section_mm2: f64,
    /// Capacity after derating [A].
    pub i_z_a: f64,
    pub vd_pct: f64,
    /// Breaker `I_b ≤ I_n ≤ I_z`, when one fits.
    pub breaker_a: Option<f64>,
    /// Total derating factor.
    pub k: f64,
    /// Raised above the capacity's section for the voltage drop.
    pub upsized_for_vd: bool,
}

impl AcConditions {
    fn ground(&self) -> bool {
        self.method == InstallMethod::D1
    }

    /// Total derating factor.
    #[must_use]
    pub fn k(&self) -> f64 {
        let ground = self.ground();
        let kt = temp_factor(self.insulation, self.ambient_c, ground);
        let kg = if ground {
            duct_group_factor(self.grouped, self.duct_gap)
        } else {
            group_factor(self.grouped)
        };
        let ks = if ground {
            soil_factor(self.soil_rho)
        } else {
            1.0
        };
        kt * kg * ks
    }

    /// Capacity of `section` after derating; `None` when not tabulated.
    #[must_use]
    pub fn iz(&self, section: f64) -> Option<f64> {
        let (b, _) = insulation(self.insulation);
        let i = SIZES.iter().position(|s| (s - section).abs() < 1e-9)?;
        let loaded = if self.three_phase { 3 } else { 2 };
        Some(
            amp_row(b, loaded, self.method)[i]
                * amp_scale(self.insulation, self.ground())
                * self.k(),
        )
    }

    /// Voltage drop [%] at `i_b` over `length_m` with `section`.
    #[must_use]
    pub fn vd_pct(&self, i_b: f64, length_m: f64, section: f64) -> f64 {
        let r = rho_cu(self.insulation) / section;
        let x = if section >= 50.0 { X_PER_M } else { 0.0 };
        let sin = (1.0 - self.cos_phi * self.cos_phi).max(0.0).sqrt();
        let (k, u) = if self.three_phase {
            (3f64.sqrt(), self.voltage_v)
        } else {
            (2.0, self.voltage_v)
        };
        100.0 * k * i_b * length_m * (r * self.cos_phi + x * sin) / u
    }

    /// Smallest section carrying `max(i_b, i_n)` after derating, raised until the drop is
    /// within `max_vd_pct`; `None` when no section up to `max_csa` carries it.
    #[must_use]
    pub fn size(
        &self,
        i_b: f64,
        length_m: f64,
        max_vd_pct: f64,
        i_n: Option<f64>,
        max_csa: f64,
    ) -> Option<AcSizing> {
        let k = self.k();
        if k <= 0.0 {
            return None;
        }
        let need = i_b.max(i_n.unwrap_or(0.0));
        let sizes: Vec<f64> = SIZES
            .iter()
            .copied()
            .filter(|s| *s <= max_csa + 1e-3)
            .collect();
        let first = sizes
            .iter()
            .position(|s| self.iz(*s).is_some_and(|iz| iz >= need - 1e-9))?;
        let mut pick = first;
        for (i, s) in sizes.iter().enumerate().skip(first) {
            pick = i;
            if self.vd_pct(i_b, length_m, *s) <= max_vd_pct + 1e-9 {
                break;
            }
        }
        let section = sizes[pick];
        let i_z = self.iz(section).unwrap_or(0.0);
        let breaker = match i_n {
            None => pick_breaker(i_b, i_z),
            Some(n) => (i_b <= n + 1e-9 && n <= i_z + 1e-9).then_some(n),
        };
        Some(AcSizing {
            section_mm2: section,
            i_z_a: i_z,
            vd_pct: self.vd_pct(i_b, length_m, section),
            breaker_a: breaker,
            k,
            upsized_for_vd: pick > first,
        })
    }
}

/// Design current of an AC load [A] (`power_w` active power, phase-to-neutral voltage
/// `u_ll / √3` when single-phase).
#[must_use]
pub fn design_current(power_w: f64, three_phase: bool, cos_phi: f64, u_ll: f64) -> f64 {
    let va = power_w / if cos_phi > 0.0 { cos_phi } else { 1.0 };
    if three_phase {
        va / (3f64.sqrt() * u_ll)
    } else {
        va / (u_ll / 3f64.sqrt())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    fn hf90_e() -> AcConditions {
        AcConditions::default()
    }

    // Reference cases of the colleague's cable-sizing tool (checked against the Schneider
    // cable calculator).
    #[test]
    fn schneider_150_kw() {
        let ib = design_current(150_000.0, true, 0.85, 400.0);
        let c = AcConditions {
            insulation: Insulation::Xlpe,
            cos_phi: 0.85,
            ..hf90_e()
        };
        let r = c.size(ib, 30.0, 4.0, None, 300.0).unwrap();
        assert!((r.section_mm2 - 95.0).abs() < 1e-9);
        assert!(close(r.vd_pct, 0.841, 0.01));
    }

    #[test]
    fn inverter_100_kw_feeder() {
        let ib = design_current(100_000.0, true, 1.0, 400.0);
        let r = hf90_e().size(ib, 30.0, 1.0, None, 300.0).unwrap();
        assert_eq!((r.section_mm2, r.breaker_a), (50.0, Some(160.0)));
        assert!(close(r.i_z_a, 192.0, 0.01) && close(r.vd_pct, 0.89, 0.01));
    }

    #[test]
    fn chosen_breaker_must_be_carried() {
        let ib = design_current(100_000.0, true, 1.0, 400.0);
        let r = hf90_e().size(ib, 30.0, 1.0, Some(200.0), 300.0).unwrap();
        assert_eq!((r.section_mm2, r.breaker_a), (70.0, Some(200.0)));
    }

    #[test]
    fn voltage_drop_drives_the_section() {
        let ib = design_current(100_000.0, true, 1.0, 400.0);
        assert!(
            (hf90_e()
                .size(ib, 30.0, 3.0, None, 300.0)
                .unwrap()
                .section_mm2
                - 35.0)
                .abs()
                < 1e-9
        );
        assert!(
            (hf90_e()
                .size(ib, 30.0, 0.5, None, 300.0)
                .unwrap()
                .section_mm2
                - 95.0)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn d1_trench() {
        let ib = design_current(100_000.0, true, 1.0, 400.0);
        for (ducts, rho, section, iz) in [
            (1, 2.5, 70.0, 167.0),
            (3, 2.5, 120.0, 156.1),
            (3, 1.0, 95.0, 162.7),
        ] {
            let c = AcConditions {
                method: InstallMethod::D1,
                ambient_c: 20.0,
                grouped: ducts,
                soil_rho: rho,
                ..hf90_e()
            };
            let r = c.size(ib, 30.0, 1.0, None, 300.0).unwrap();
            assert!(
                (r.section_mm2 - section).abs() < 1e-9,
                "{ducts} {rho}: {}",
                r.section_mm2
            );
            assert!(close(r.i_z_a, iz, 0.06), "{ducts} {rho}: {}", r.i_z_a);
        }
    }

    #[test]
    fn insulation_types() {
        let ib = design_current(100_000.0, true, 1.0, 400.0);
        for (ins, iz) in [
            (Insulation::Rubber85, 183.8),
            (Insulation::Rubber70, 153.0),
            (Insulation::Pvc, 153.0),
        ] {
            let c = AcConditions {
                insulation: ins,
                ..hf90_e()
            };
            let r = c.size(ib, 30.0, 1.0, None, 300.0).unwrap();
            assert!((r.section_mm2 - 50.0).abs() < 1e-9);
            assert!(close(r.i_z_a, iz, 0.06), "{ins:?}: {}", r.i_z_a);
        }
    }

    #[test]
    fn dc_capacity_in_a_tube_in_the_ground() {
        // Colleague's case: 4 circuits of 10 mm² in a buried tube, 20 °C: I_z 46.15 A.
        let iz = dc_iz(10.0, DcInstall::Soil, 20.0, 1) * group_factor(4);
        assert!(close(iz, 46.15, 0.01), "{iz}");
        let iz = dc_iz(6.0, DcInstall::Soil, 20.0, 1) * group_factor(24);
        assert!(close(iz, 20.14, 0.01), "{iz}");
    }
}
