//! External pressure coefficients per roof zone.
//!
//! A [`CpSource`] gives, for one roof zone and loaded area, the most unfavourable pressure
//! (c_pe ≥ 0) and suction (c_pe ≤ 0) coefficient. Two kinds of source exist:
//!
//! - [`CpSource::Standard`]: normative tables (SN EN 1991-1-4 §7.2, which SIA 261 refers to
//!   for roof zones), interpolated on pitch and loaded area.
//! - [`CpSource::Manufacturer`]: explicit values from a manufacturer (wind-tunnel tests,
//!   e.g. K2 D-Dome / S-Dome). They are injected as data and take precedence when they exist.
//!
//! # Zones
//!
//! [`RoofZone`] is the position of a field on the roof face, as K2 Base names it. Each
//! position can be hit by several normative zones depending on wind direction (θ = 0° / 90°),
//! so a position's coefficient is the envelope over those zones. The mapping for hipped roofs
//! reproduces K2 Base 3.2.109 exactly (see `testdata/k2/reference_loads.json`, case `ref-a`);
//! the duopitch and monopitch mappings reproduce the K2 Base reports Schär (duopitch 15°),
//! Haines (duopitch 29°) and Grieder (monopitch 17°) to the printed digit.

use serde::{Deserialize, Serialize};

use crate::trace::{NormRef, Traced, Unit};
use crate::StaticsError;

pub const EN_1991_1_4_AREA: NormRef = NormRef::new("SN EN 1991-1-4", "§7.2.1, fig. 7.2");
pub const EN_1991_1_4_FLAT: NormRef = NormRef::new("SN EN 1991-1-4", "§7.2.3, tab. 7.2");
pub const EN_1991_1_4_HIPPED: NormRef = NormRef::new("SN EN 1991-1-4", "§7.2.6, tab. 7.5");
pub const EN_1991_1_4_MONOPITCH: NormRef = NormRef::new("SN EN 1991-1-4", "§7.2.4, tab. 7.3a/b");
pub const EN_1991_1_4_DUOPITCH: NormRef = NormRef::new("SN EN 1991-1-4", "§7.2.5, tab. 7.4a/b");

/// Roof shape, for the choice of the normative coefficient table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofShape {
    /// α < 5°.
    Flat,
    Monopitch,
    Duopitch,
    Hipped,
}

/// Position of a field on the roof face (K2 Base nomenclature).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofZone {
    /// K2: « Zone de champ interne ».
    Interior,
    /// Strip along the ridge. K2: « Bord du faîte du toit ».
    Ridge,
    /// Strip along the verge, or along the hip line on a hipped roof.
    /// K2: « Rebord d'avant-toit ».
    Verge,
    /// Strip along the eave. K2: « Solin de gouttière ».
    Eave,
    /// Corner at the eave. K2: « Zone d'angle (gouttière) ».
    EaveCorner,
    /// Corner at the high edge of a monopitch roof. K2: « Eckbereich (First) ».
    RidgeCorner,
}

impl RoofZone {
    pub const ALL: [RoofZone; 6] = [
        RoofZone::Interior,
        RoofZone::Ridge,
        RoofZone::Verge,
        RoofZone::Eave,
        RoofZone::EaveCorner,
        RoofZone::RidgeCorner,
    ];

    /// Message key for the zone name (resolved by the i18n layer).
    #[must_use]
    pub fn label_key(self) -> &'static str {
        match self {
            RoofZone::Interior => "statics.zone.interior",
            RoofZone::Ridge => "statics.zone.ridge",
            RoofZone::Verge => "statics.zone.verge",
            RoofZone::Eave => "statics.zone.eave",
            RoofZone::EaveCorner => "statics.zone.eave_corner",
            RoofZone::RidgeCorner => "statics.zone.ridge_corner",
        }
    }
}

/// Coefficients of one zone for one loaded area.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZoneCp {
    pub zone: RoofZone,
    pub loaded_area_m2: f64,
    /// Most unfavourable pressure coefficient, ≥ 0.
    pub pressure: Traced,
    /// Most unfavourable suction coefficient, ≤ 0.
    pub suction: Traced,
}

/// Explicit coefficients for one roof zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpEntry {
    pub zone: RoofZone,
    pub cp_pressure: f64,
    pub cp_suction: f64,
}

/// A manufacturer's coefficient table (wind-tunnel values), loaded from the component
/// library. The provenance fields are shown in the report next to the values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManufacturerCpTable {
    pub manufacturer: String,
    pub product: String,
    /// Source document, e.g. a wind-tunnel report reference.
    pub document: String,
    /// Valid pitch range of the roof [°].
    pub pitch_range_deg: (f64, f64),
    pub entries: Vec<CpEntry>,
}

/// Coefficients fixed explicitly by the engineer (e.g. a roof shape without normative
/// table in the engine yet, or values taken over from another calculation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExplicitCpTable {
    /// Where the values come from; shown in the report.
    pub reference: String,
    pub entries: Vec<CpEntry>,
}

/// Where the pressure coefficients come from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum CpSource {
    #[default]
    Standard,
    Manufacturer(ManufacturerCpTable),
    Explicit(ExplicitCpTable),
}

impl CpSource {
    /// Coefficients of `zone` on a roof of the given shape and pitch, for a loaded area [m²].
    pub fn zone_coefficients(
        &self,
        shape: RoofShape,
        pitch_deg: f64,
        zone: RoofZone,
        loaded_area_m2: f64,
    ) -> Result<ZoneCp, StaticsError> {
        StaticsError::check_range("loaded_area_m2", loaded_area_m2, 0.01, 10_000.0)?;
        match self {
            CpSource::Standard => standard_coefficients(shape, pitch_deg, zone, loaded_area_m2),
            CpSource::Manufacturer(table) => {
                let (lo, hi) = table.pitch_range_deg;
                StaticsError::check_range("pitch_deg", pitch_deg, lo, hi)?;
                let provenance = format!(
                    "{} {} — {}",
                    table.manufacturer, table.product, table.document
                );
                table_coefficients(
                    &table.entries,
                    zone,
                    loaded_area_m2,
                    NormRef::new("Manufacturer data", "wind-tunnel test"),
                    "statics.assumption.cp.manufacturer",
                    provenance,
                )
            }
            CpSource::Explicit(table) => table_coefficients(
                &table.entries,
                zone,
                loaded_area_m2,
                NormRef::new("Explicit values", "engineer input"),
                "statics.assumption.cp.explicit",
                table.reference.clone(),
            ),
        }
    }
}

fn table_coefficients(
    entries: &[CpEntry],
    zone: RoofZone,
    loaded_area_m2: f64,
    reference: NormRef,
    assumption_key: &'static str,
    provenance: String,
) -> Result<ZoneCp, StaticsError> {
    let entry = entries
        .iter()
        .find(|e| e.zone == zone)
        .ok_or(StaticsError::MissingCoefficient { zone })?;
    let make = |symbol: &str, value: f64| {
        Traced::given(symbol, value, Unit::Dimensionless)
            .reference(reference)
            .assume(assumption_key, provenance.clone())
    };
    Ok(ZoneCp {
        zone,
        loaded_area_m2,
        pressure: make("c_pe,+", entry.cp_pressure.max(0.0)),
        suction: make("c_pe,−", entry.cp_suction.min(0.0)),
    })
}

// ---------------------------------------------------------------------------------------------
// Normative tables
// ---------------------------------------------------------------------------------------------

/// One cell of an EN 1991-1-4 roof table: suction c_pe,10 and c_pe,1 (≤ 0) and pressure
/// (≥ 0, area-independent in the tables used here). A missing value in the standard is 0.
#[derive(Debug, Clone, Copy)]
struct Cell {
    suction_10: f64,
    suction_1: f64,
    pressure: f64,
}

const fn c(suction_10: f64, suction_1: f64, pressure: f64) -> Cell {
    Cell {
        suction_10,
        suction_1,
        pressure,
    }
}

/// Zones of SN EN 1991-1-4 fig. 7.9 / tab. 7.5 (hipped roofs), in table column order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HipZone {
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
}

impl HipZone {
    fn name(self) -> &'static str {
        match self {
            HipZone::F => "F",
            HipZone::G => "G",
            HipZone::H => "H",
            HipZone::I => "I",
            HipZone::J => "J",
            HipZone::K => "K",
            HipZone::L => "L",
            HipZone::M => "M",
            HipZone::N => "N",
        }
    }
}

/// SN EN 1991-1-4 tab. 7.5, rows by pitch [°], columns F G H I J K L M N.
#[rustfmt::skip]
const HIPPED_TABLE: [(f64, [Cell; 9]); 6] = [
    (5.0,  [c(-1.7, -2.5, 0.0), c(-1.2, -2.0, 0.0), c(-0.6, -1.2, 0.0), c(-0.3, -0.3, 0.0), c(-0.6, -0.6, 0.0),
            c(-0.6, -0.6, 0.0), c(-1.2, -2.0, 0.0), c(-0.6, -1.2, 0.0), c(-0.4, -0.4, 0.0)]),
    (15.0, [c(-0.9, -2.0, 0.2), c(-0.8, -1.5, 0.2), c(-0.3, -0.3, 0.2), c(-0.5, -0.5, 0.0), c(-1.0, -1.5, 0.0),
            c(-1.2, -2.0, 0.0), c(-1.4, -2.0, 0.0), c(-0.6, -1.2, 0.0), c(-0.3, -0.3, 0.0)]),
    (30.0, [c(-0.5, -1.5, 0.5), c(-0.5, -1.5, 0.7), c(-0.2, -0.2, 0.4), c(-0.4, -0.4, 0.0), c(-0.7, -1.2, 0.0),
            c(-0.5, -0.5, 0.0), c(-1.4, -2.0, 0.0), c(-0.8, -1.2, 0.0), c(-0.2, -0.2, 0.0)]),
    (45.0, [c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.6),   c(-0.3, -0.3, 0.0), c(-0.6, -0.6, 0.0),
            c(-0.3, -0.3, 0.0), c(-1.3, -2.0, 0.0), c(-0.8, -1.2, 0.0), c(-0.2, -0.2, 0.0)]),
    (60.0, [c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7),   c(-0.3, -0.3, 0.0), c(-0.6, -0.6, 0.0),
            c(-0.3, -0.3, 0.0), c(-1.2, -2.0, 0.0), c(-0.4, -0.4, 0.0), c(-0.2, -0.2, 0.0)]),
    (75.0, [c(0.0, 0.0, 0.8),   c(0.0, 0.0, 0.8),   c(0.0, 0.0, 0.8),   c(-0.3, -0.3, 0.0), c(-0.6, -0.6, 0.0),
            c(-0.3, -0.3, 0.0), c(-1.2, -2.0, 0.0), c(-0.4, -0.4, 0.0), c(-0.2, -0.2, 0.0)]),
];

/// Normative zones that can act on each roof position of a hipped roof, over all wind
/// directions. Calibrated against K2 Base 3.2.109 (case `ref-a`: all 5 positions, 10 m² and
/// module area, match to < 0.3 %).
fn hipped_envelope(zone: RoofZone) -> &'static [HipZone] {
    use HipZone::{F, G, H, I, J, K, L, M, N};
    match zone {
        RoofZone::Interior => &[H, I, M, N],
        RoofZone::Ridge => &[H, I, J, K],
        RoofZone::Verge => &[H, I, L, M],
        RoofZone::Eave => &[G, H],
        RoofZone::EaveCorner => &[F, G, L],
        // Only on monopitch roofs; elsewhere the ridge corner is a verge (K2).
        RoofZone::RidgeCorner => &[H, I, L, M],
    }
}

/// Interpolated row of a pitch table (rows by pitch [°]).
fn table_row<const N: usize>(
    table: &[(f64, [Cell; N])],
    pitch_deg: f64,
) -> Result<[Cell; N], StaticsError> {
    let (first, last) = (table[0].0, table[table.len() - 1].0);
    StaticsError::check_range("pitch_deg", pitch_deg, first, last)?;
    for pair in table.windows(2) {
        let ((a0, ra), (a1, rb)) = (pair[0], pair[1]);
        if pitch_deg <= a1 {
            let t = (pitch_deg - a0) / (a1 - a0);
            return Ok(std::array::from_fn(|i| interpolate_cell(ra[i], rb[i], t)));
        }
    }
    Ok(table[table.len() - 1].1)
}

/// SN EN 1991-1-4 tab. 7.4a, duopitch roofs, θ = 0°, columns F G H I J. Where the table gives
/// a suction and a pressure, both are kept (the envelope takes the worse of each).
#[rustfmt::skip]
const DUOPITCH_0: [(f64, [Cell; 5]); 6] = [
    (5.0,  [c(-1.7, -2.5, 0.0), c(-1.2, -2.0, 0.0), c(-0.6, -1.2, 0.0), c(-0.6, -0.6, 0.2), c(-0.6, -0.6, 0.2)]),
    (15.0, [c(-0.9, -2.0, 0.2), c(-0.8, -1.5, 0.2), c(-0.3, -0.3, 0.2), c(-0.4, -0.4, 0.0), c(-1.0, -1.5, 0.0)]),
    (30.0, [c(-0.5, -1.5, 0.7), c(-0.5, -1.5, 0.7), c(-0.2, -0.2, 0.4), c(-0.4, -0.4, 0.0), c(-0.5, -0.5, 0.0)]),
    (45.0, [c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.6),   c(-0.2, -0.2, 0.0), c(-0.3, -0.3, 0.0)]),
    (60.0, [c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7),   c(-0.2, -0.2, 0.0), c(-0.3, -0.3, 0.0)]),
    (75.0, [c(0.0, 0.0, 0.8),   c(0.0, 0.0, 0.8),   c(0.0, 0.0, 0.8),   c(-0.2, -0.2, 0.0), c(-0.3, -0.3, 0.0)]),
];

/// SN EN 1991-1-4 tab. 7.4b, duopitch roofs, θ = 90°, columns F G H I.
#[rustfmt::skip]
const DUOPITCH_90: [(f64, [Cell; 4]); 6] = [
    (5.0,  [c(-1.6, -2.2, 0.0), c(-1.3, -2.0, 0.0), c(-0.7, -1.2, 0.0), c(-0.6, -0.6, 0.0)]),
    (15.0, [c(-1.3, -2.0, 0.0), c(-1.3, -2.0, 0.0), c(-0.6, -1.2, 0.0), c(-0.5, -0.5, 0.0)]),
    (30.0, [c(-1.1, -1.5, 0.0), c(-1.4, -2.0, 0.0), c(-0.8, -1.2, 0.0), c(-0.5, -0.5, 0.0)]),
    (45.0, [c(-1.1, -1.5, 0.0), c(-1.4, -2.0, 0.0), c(-0.9, -1.2, 0.0), c(-0.5, -0.5, 0.0)]),
    (60.0, [c(-1.1, -1.5, 0.0), c(-1.2, -2.0, 0.0), c(-0.8, -1.0, 0.0), c(-0.5, -0.5, 0.0)]),
    (75.0, [c(-1.1, -1.5, 0.0), c(-1.2, -2.0, 0.0), c(-0.8, -1.0, 0.0), c(-0.5, -0.5, 0.0)]),
];

/// Normative zones (θ = 0°: F G H I J; θ = 90°: F G H I) acting on each position of a
/// duopitch roof face: the eave corner sees F (θ = 0° and 90°), the verge the gable-edge zone
/// G (θ = 90°), the ridge strip J (leeward side, θ = 0°). Reproduces K2 Base, reports Schär
/// (15°) and Haines (29°), suction and pressure.
fn duopitch_envelope(zone: RoofZone) -> (&'static [usize], &'static [usize]) {
    const F: usize = 0;
    const G: usize = 1;
    const H: usize = 2;
    const I: usize = 3;
    const J: usize = 4;
    match zone {
        RoofZone::Interior => (&[H, I], &[H, I]),
        RoofZone::Ridge => (&[H, I, J], &[H, I]),
        RoofZone::Verge | RoofZone::RidgeCorner => (&[H, I], &[G, H]),
        RoofZone::Eave => (&[G, H], &[H, I]),
        RoofZone::EaveCorner => (&[F, G], &[F]),
    }
}

/// SN EN 1991-1-4 tab. 7.3a, monopitch roofs, θ = 0° (wind onto the low eave), columns F G H.
#[rustfmt::skip]
const MONOPITCH_0: [(f64, [Cell; 3]); 6] = [
    (5.0,  [c(-1.7, -2.5, 0.0), c(-1.2, -2.0, 0.0), c(-0.6, -1.2, 0.0)]),
    (15.0, [c(-0.9, -2.0, 0.2), c(-0.8, -1.5, 0.2), c(-0.3, -0.3, 0.2)]),
    (30.0, [c(-0.5, -1.5, 0.7), c(-0.5, -1.5, 0.7), c(-0.2, -0.2, 0.4)]),
    (45.0, [c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.6)]),
    (60.0, [c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7),   c(0.0, 0.0, 0.7)]),
    (75.0, [c(0.0, 0.0, 0.8),   c(0.0, 0.0, 0.8),   c(0.0, 0.0, 0.8)]),
];

/// SN EN 1991-1-4 tab. 7.3a, monopitch roofs, θ = 180° (wind onto the high edge), columns
/// F G H.
#[rustfmt::skip]
const MONOPITCH_180: [(f64, [Cell; 3]); 6] = [
    (5.0,  [c(-2.3, -2.5, 0.0), c(-1.3, -2.0, 0.0), c(-0.8, -1.2, 0.0)]),
    (15.0, [c(-2.5, -2.8, 0.0), c(-1.3, -2.0, 0.0), c(-0.9, -1.2, 0.0)]),
    (30.0, [c(-1.1, -2.3, 0.0), c(-0.8, -1.5, 0.0), c(-0.8, -0.8, 0.0)]),
    (45.0, [c(-0.6, -1.3, 0.0), c(-0.5, -0.5, 0.0), c(-0.7, -0.7, 0.0)]),
    (60.0, [c(-0.5, -1.0, 0.0), c(-0.5, -0.5, 0.0), c(-0.5, -0.5, 0.0)]),
    (75.0, [c(-0.5, -1.0, 0.0), c(-0.5, -0.5, 0.0), c(-0.5, -0.5, 0.0)]),
];

/// SN EN 1991-1-4 tab. 7.3b, monopitch roofs, θ = 90°, columns Fup Flow G H I.
#[rustfmt::skip]
const MONOPITCH_90: [(f64, [Cell; 5]); 6] = [
    (5.0,  [c(-2.1, -2.6, 0.0), c(-2.1, -2.4, 0.0), c(-1.8, -2.0, 0.0), c(-0.6, -1.2, 0.0), c(-0.5, -0.5, 0.0)]),
    (15.0, [c(-2.4, -2.9, 0.0), c(-1.6, -2.4, 0.0), c(-1.9, -2.5, 0.0), c(-0.8, -1.2, 0.0), c(-0.7, -1.2, 0.0)]),
    (30.0, [c(-2.1, -2.9, 0.0), c(-1.3, -2.0, 0.0), c(-1.5, -2.0, 0.0), c(-1.0, -1.3, 0.0), c(-0.8, -1.2, 0.0)]),
    (45.0, [c(-1.5, -2.4, 0.0), c(-1.3, -2.0, 0.0), c(-1.4, -2.0, 0.0), c(-1.0, -1.3, 0.0), c(-0.9, -1.2, 0.0)]),
    (60.0, [c(-1.2, -2.0, 0.0), c(-1.2, -2.0, 0.0), c(-1.2, -2.0, 0.0), c(-1.0, -1.3, 0.0), c(-0.7, -1.2, 0.0)]),
    (75.0, [c(-1.2, -2.0, 0.0), c(-1.2, -2.0, 0.0), c(-1.2, -2.0, 0.0), c(-1.0, -1.3, 0.0), c(-0.5, -0.5, 0.0)]),
];

/// Normative zones (θ = 0°: F G H; θ = 180°: F G H; θ = 90°: Fup Flow G H I) acting on each
/// position of a monopitch roof: the high edge (ridge) sees G at θ = 180°, its corners F
/// (θ = 180°) and Fup (θ = 90°), the eave corners Flow (θ = 90°), the verges G (θ = 90°), and
/// the interior the leeward H (θ = 180°). Reproduces K2 Base, report Grieder (17°), every one
/// of its six positions, suction and pressure.
fn monopitch_envelope(zone: RoofZone) -> (&'static [usize], &'static [usize], &'static [usize]) {
    const F: usize = 0;
    const G: usize = 1;
    const H: usize = 2;
    const F_UP: usize = 0;
    const F_LOW: usize = 1;
    const G90: usize = 2;
    const H90: usize = 3;
    const I90: usize = 4;
    match zone {
        RoofZone::Interior => (&[H], &[H], &[H90, I90]),
        RoofZone::Eave => (&[G, H], &[H], &[H90]),
        RoofZone::Ridge => (&[H], &[G, H], &[H90, I90]),
        RoofZone::Verge => (&[H], &[H], &[G90, H90]),
        RoofZone::EaveCorner => (&[F, G], &[H], &[F_LOW]),
        RoofZone::RidgeCorner => (&[H], &[F], &[F_UP]),
    }
}

fn named<const N: usize>(
    row: &[Cell; N],
    columns: &[usize],
    names: &[&'static str; N],
) -> Vec<(&'static str, Cell)> {
    columns.iter().map(|&k| (names[k], row[k])).collect()
}

/// SN EN 1991-1-4 tab. 7.2, flat roofs with sharp eaves, columns F G H I.
const FLAT_TABLE: [Cell; 4] = [
    c(-1.8, -2.5, 0.0),
    c(-1.2, -2.0, 0.0),
    c(-0.7, -1.2, 0.0),
    c(-0.2, -0.2, 0.2),
];
const FLAT_NAMES: [&str; 4] = ["F", "G", "H", "I"];

fn flat_envelope(zone: RoofZone) -> Result<&'static [usize], StaticsError> {
    match zone {
        RoofZone::EaveCorner => Ok(&[0]),
        RoofZone::Eave | RoofZone::Verge => Ok(&[1]),
        RoofZone::Interior => Ok(&[2, 3]),
        RoofZone::Ridge | RoofZone::RidgeCorner => Err(StaticsError::MissingCoefficient { zone }),
    }
}

/// c_pe(A) = c_pe,1 − (c_pe,1 − c_pe,10)·log₁₀ A, clamped to [1, 10] m².
fn area_interpolate(cp1: f64, cp10: f64, area_m2: f64) -> f64 {
    let a = area_m2.clamp(1.0, 10.0);
    cp1 - (cp1 - cp10) * a.log10()
}

fn interpolate_cell(a: Cell, b: Cell, t: f64) -> Cell {
    let lerp = |x: f64, y: f64| x + (y - x) * t;
    Cell {
        suction_10: lerp(a.suction_10, b.suction_10),
        suction_1: lerp(a.suction_1, b.suction_1),
        pressure: lerp(a.pressure, b.pressure),
    }
}

fn hipped_row(pitch_deg: f64) -> Result<[Cell; 9], StaticsError> {
    table_row(&HIPPED_TABLE, pitch_deg)
}

fn standard_coefficients(
    shape: RoofShape,
    pitch_deg: f64,
    zone: RoofZone,
    area_m2: f64,
) -> Result<ZoneCp, StaticsError> {
    // (name, cell) of every normative zone in the envelope.
    let (members, reference): (Vec<(&'static str, Cell)>, NormRef) = match shape {
        RoofShape::Hipped => {
            let row = hipped_row(pitch_deg)?;
            let members = hipped_envelope(zone)
                .iter()
                .map(|&z| (z.name(), row[z as usize]))
                .collect();
            (members, EN_1991_1_4_HIPPED)
        }
        RoofShape::Flat => {
            StaticsError::check_range("pitch_deg", pitch_deg, 0.0, 5.0)?;
            let members = flat_envelope(zone)?
                .iter()
                .map(|&i| (FLAT_NAMES[i], FLAT_TABLE[i]))
                .collect();
            (members, EN_1991_1_4_FLAT)
        }
        RoofShape::Duopitch => {
            let (r0, r90) = (
                table_row(&DUOPITCH_0, pitch_deg)?,
                table_row(&DUOPITCH_90, pitch_deg)?,
            );
            let (z0, z90) = duopitch_envelope(zone);
            let mut members = named(&r0, z0, &["F(0°)", "G(0°)", "H(0°)", "I(0°)", "J(0°)"]);
            members.extend(named(&r90, z90, &["F(90°)", "G(90°)", "H(90°)", "I(90°)"]));
            (members, EN_1991_1_4_DUOPITCH)
        }
        RoofShape::Monopitch => {
            let (r0, r180, r90) = (
                table_row(&MONOPITCH_0, pitch_deg)?,
                table_row(&MONOPITCH_180, pitch_deg)?,
                table_row(&MONOPITCH_90, pitch_deg)?,
            );
            let (z0, z180, z90) = monopitch_envelope(zone);
            let mut members = named(&r0, z0, &["F(0°)", "G(0°)", "H(0°)"]);
            members.extend(named(&r180, z180, &["F(180°)", "G(180°)", "H(180°)"]));
            members.extend(named(
                &r90,
                z90,
                &["Fup(90°)", "Flow(90°)", "G(90°)", "H(90°)", "I(90°)"],
            ));
            (members, EN_1991_1_4_MONOPITCH)
        }
    };

    let envelope_detail =
        format!(
        "Envelope over zones {} (all wind directions), α = {pitch_deg:.1}°, A = {area_m2:.2} m²",
        members.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
    );
    let mut pressure = Traced::new("c_pe,+", 0.0, Unit::Dimensionless)
        .formula("c_pe,+ = max over zones of c_pe (pressure)")
        .reference(reference)
        .input("A", area_m2, Unit::SquareMetre)
        .input("α", pitch_deg, Unit::Degree)
        .assume("statics.assumption.cp.envelope", envelope_detail.clone());
    let mut suction = Traced::new("c_pe,−", 0.0, Unit::Dimensionless)
        .formula("c_pe,− = min over zones of c_pe,1 − (c_pe,1 − c_pe,10)·log₁₀ A")
        .reference(reference)
        .input("A", area_m2, Unit::SquareMetre)
        .input("α", pitch_deg, Unit::Degree)
        .assume("statics.assumption.cp.envelope", envelope_detail);
    for (name, cell) in members {
        let s = area_interpolate(cell.suction_1, cell.suction_10, area_m2);
        pressure = pressure.input(
            format!("c_pe,+({name})"),
            cell.pressure,
            Unit::Dimensionless,
        );
        suction = suction.input(format!("c_pe,−({name})"), s, Unit::Dimensionless);
        pressure.value = pressure.value.max(cell.pressure);
        suction.value = suction.value.min(s);
    }
    Ok(ZoneCp {
        zone,
        loaded_area_m2: area_m2,
        pressure,
        suction,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_interpolation_endpoints() {
        assert_eq!(area_interpolate(-2.0, -1.4, 0.5), -2.0);
        assert_eq!(area_interpolate(-2.0, -1.4, 1.0), -2.0);
        assert!((area_interpolate(-2.0, -1.4, 10.0) + 1.4).abs() < 1e-12);
        assert!((area_interpolate(-2.0, -1.4, 50.0) + 1.4).abs() < 1e-12);
    }

    #[test]
    fn hipped_table_rows_are_exact_at_grid_points() {
        let row = hipped_row(15.0).unwrap();
        assert_eq!(row[HipZone::K as usize].suction_10, -1.2);
        let row = hipped_row(75.0).unwrap();
        assert_eq!(row[HipZone::H as usize].pressure, 0.8);
        assert!(hipped_row(4.0).is_err());
    }

    #[test]
    fn manufacturer_table_takes_precedence() {
        let table = ManufacturerCpTable {
            manufacturer: "Test".into(),
            product: "Dome".into(),
            document: "WT-1".into(),
            pitch_range_deg: (0.0, 5.0),
            entries: vec![CpEntry {
                zone: RoofZone::Interior,
                cp_pressure: 0.3,
                cp_suction: -0.4,
            }],
        };
        let src = CpSource::Manufacturer(table);
        let cp = src
            .zone_coefficients(RoofShape::Flat, 2.0, RoofZone::Interior, 2.0)
            .unwrap();
        assert_eq!((cp.pressure.value, cp.suction.value), (0.3, -0.4));
        assert!(matches!(
            src.zone_coefficients(RoofShape::Flat, 2.0, RoofZone::EaveCorner, 2.0),
            Err(StaticsError::MissingCoefficient { .. })
        ));
    }

    fn cp(shape: RoofShape, pitch: f64, zone: RoofZone) -> (f64, f64) {
        let z = CpSource::Standard
            .zone_coefficients(shape, pitch, zone, 10.0)
            .unwrap();
        (z.pressure.value, z.suction.value)
    }

    fn close(got: (f64, f64), want: (f64, f64)) {
        assert!(
            (got.0 - want.0).abs() < 6e-4 && (got.1 - want.1).abs() < 6e-4,
            "{got:?} != {want:?}"
        );
    }

    /// K2 Base report Schär (Safenwil, duopitch 15°), loaded area 10 m².
    #[test]
    fn duopitch_15_matches_k2_schaer() {
        use RoofShape::Duopitch as D;
        close(cp(D, 15.0, RoofZone::Interior), (0.2, -0.6));
        close(cp(D, 15.0, RoofZone::Ridge), (0.2, -1.0));
        close(cp(D, 15.0, RoofZone::Verge), (0.2, -1.3));
        close(cp(D, 15.0, RoofZone::EaveCorner), (0.2, -1.3));
    }

    /// K2 Base report Haines (Richterswil, duopitch 29°), 10 m².
    #[test]
    fn duopitch_29_matches_k2_haines() {
        use RoofShape::Duopitch as D;
        close(cp(D, 29.0, RoofZone::Interior), (0.387, -0.787));
        close(cp(D, 29.0, RoofZone::Ridge), (0.387, -0.787));
        close(cp(D, 29.0, RoofZone::Verge), (0.387, -1.393));
        close(cp(D, 29.0, RoofZone::EaveCorner), (0.667, -1.113));
    }

    /// K2 Base report Grieder (Ramlinsburg, monopitch 17°), its six positions, 10 m².
    #[test]
    fn monopitch_17_matches_k2_grieder() {
        use RoofShape::Monopitch as M;
        close(cp(M, 17.0, RoofZone::Interior), (0.227, -0.887));
        close(cp(M, 17.0, RoofZone::Eave), (0.267, -0.887));
        close(cp(M, 17.0, RoofZone::Ridge), (0.227, -1.233));
        close(cp(M, 17.0, RoofZone::EaveCorner), (0.267, -1.560));
        close(cp(M, 17.0, RoofZone::Verge), (0.227, -1.847));
        close(cp(M, 17.0, RoofZone::RidgeCorner), (0.227, -2.360));
    }
}
