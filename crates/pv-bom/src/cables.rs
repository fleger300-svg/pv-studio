//! Cable articles: the cable to order from the cabling (`pv_electrical::cabling`), as bill
//! of materials lines on the project Total, one piece = one metre.
//!
//! The articles are the ones Younergy specifies in its technical files:
//! - DC: KBE Solar DB+ (H1Z2Z2-K, EN 50618), sold in 100 m rings; masses from the
//!   H1Z2Z2-K datasheets (kg/km).
//! - AC: FG16M16-flex FE05C 0.6/1 kV (halogen-free), referenced by its Swiss E-number;
//!   masses from the data sheet (kg/100 m), estimated from the copper where it gives none.
//!
//! List prices are 0 (unknown) until a price source fills them.

use std::collections::BTreeMap;

use pv_model::Article;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Cable to order: kind, conductors, section and length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CableRun {
    /// `dc` (solar cable, per conductor), `ac` (multi-core cable), `earth` (earth cable along
    /// the DC cables), or a containment: `tube`, `meshTray`, `duct`.
    pub kind: String,
    pub cores: u32,
    /// Section [mm²]; containment: tube outer diameter or tray / duct width [mm].
    pub section_mm2: f64,
    pub length_m: f64,
}

/// Manufacturer of the DC solar cable.
pub const DC_MANUFACTURER: &str = "KBE";
/// "Manufacturer" of the AC cable: the E-number catalogue (several makers sell it).
pub const AC_MANUFACTURER: &str = "FE05C";

/// H1Z2Z2-K masses [mm², kg/m].
const DC_MASS: [(f64, f64); 6] = [
    (2.5, 0.045),
    (4.0, 0.060),
    (6.0, 0.080),
    (10.0, 0.126),
    (16.0, 0.170),
    (25.0, 0.260),
];

/// FG16M16 FE05C: cores, section [mm²], E-number, mass [kg/m] (None: estimated).
const AC_CABLES: [(u32, f64, &str, Option<f64>); 12] = [
    (3, 4.0, "777 805 233", Some(0.258)),
    (5, 4.0, "777 805 253", Some(0.326)),
    (3, 6.0, "777 806 233", Some(0.500)),
    (5, 6.0, "777 806 253", Some(0.778)),
    (3, 10.0, "777 807 233", Some(0.881)),
    (5, 10.0, "777 807 253", Some(1.630)),
    (5, 16.0, "777 808 253", None),
    (5, 25.0, "777 809 253", Some(3.351)),
    (5, 35.0, "777 810 253", Some(5.686)),
    (5, 50.0, "777 811 253", None),
    (5, 70.0, "777 812 253", None),
    (5, 95.0, "777 813 253", None),
];

/// Copper density [kg/(m·mm²)].
const CU_KG_PER_M_MM2: f64 = 0.00896;
/// Cable mass over its copper mass, for the sections the data sheet gives no mass for.
const AC_MASS_PER_CU: f64 = 1.3;

fn section_text(a: f64) -> String {
    if a.fract() == 0.0 {
        format!("{a:.0}")
    } else {
        format!("{a}")
    }
}

fn descriptions(fr: String, de: String, en: String) -> BTreeMap<String, String> {
    BTreeMap::from([("fr".into(), fr), ("de".into(), de), ("en".into(), en)])
}

/// The article of a cable run (sold by the metre).
#[must_use]
pub fn cable_article(run: &CableRun) -> Article {
    let a = section_text(run.section_mm2);
    let plain = |no: String, maker: &str, label: String, d: [String; 3], mass: f64| Article {
        article_no: no,
        manufacturer: maker.into(),
        label,
        descriptions: descriptions(d[0].clone(), d[1].clone(), d[2].clone()),
        unit_mass_kg: mass,
        pack_qty: 1,
        list_price: 0.0,
        currency: "CHF".into(),
    };
    match run.kind.as_str() {
        "earth" => {
            return plain(
                format!("T-LITZE {a}"),
                "Cu",
                format!("Earth cable T-Litze Cu {a} mm² green-yellow (m)"),
                [
                    format!("Câble de terre T-Litze Cu {a} mm² vert-jaune, au mètre"),
                    format!("Erdungsleiter T-Litze Cu {a} mm² grün-gelb, pro Meter"),
                    format!("Earth cable T-Litze Cu {a} mm² green-yellow, per metre"),
                ],
                run.section_mm2 * CU_KG_PER_M_MM2 * 1.2,
            );
        }
        "tube" => {
            return plain(
                format!("PE-TUBE {a}"),
                "PE",
                format!("Corrugated PE cable protection tube Ø {a} mm (m)"),
                [
                    format!("Tube de protection PE annelé Ø {a} mm, au mètre"),
                    format!("Kabelschutzrohr PE gewellt Ø {a} mm, pro Meter"),
                    format!("Corrugated PE cable protection tube Ø {a} mm, per metre"),
                ],
                run.section_mm2 * 0.004,
            );
        }
        "meshTray" => {
            return plain(
                format!("LANZ-GR {a}x60"),
                "Lanz",
                format!("Mesh cable tray {a} × 60 mm (m)"),
                [
                    format!("Chemin de câbles grillagé {a} × 60 mm, au mètre"),
                    format!("Gitterrinne {a} × 60 mm, pro Meter"),
                    format!("Mesh cable tray {a} × 60 mm, per metre"),
                ],
                run.section_mm2 * 0.01,
            );
        }
        "duct" => {
            return plain(
                format!("RKSM {a}x60"),
                "Bettermann",
                format!("Cable duct RKSM {a} × 60 mm with lid (m)"),
                [
                    format!("Canal de câbles RKSM {a} × 60 mm avec couvercle, au mètre"),
                    format!("Kabelrinne RKSM {a} × 60 mm mit Deckel, pro Meter"),
                    format!("Cable duct RKSM {a} × 60 mm with lid, per metre"),
                ],
                run.section_mm2 * 0.02,
            );
        }
        _ => {}
    }
    if run.kind == "dc" {
        let mass = DC_MASS
            .iter()
            .find(|(s, _)| (s - run.section_mm2).abs() < 1e-9)
            .map_or(run.section_mm2 * CU_KG_PER_M_MM2 * 1.4, |m| m.1);
        return Article {
            article_no: format!("SOLAR-DB+ 1x{a}"),
            manufacturer: DC_MANUFACTURER.into(),
            label: format!("KBE Solar DB+ H1Z2Z2-K 1×{a} mm² (m)"),
            descriptions: descriptions(
                format!("Câble solaire H1Z2Z2-K 1×{a} mm², au mètre (anneaux de 100 m)"),
                format!("Solarkabel H1Z2Z2-K 1×{a} mm², pro Meter (100-m-Ringe)"),
                format!("Solar cable H1Z2Z2-K 1×{a} mm², per metre (100 m rings)"),
            ),
            unit_mass_kg: mass,
            pack_qty: 100,
            list_price: 0.0,
            currency: "CHF".into(),
        };
    }
    let cores = run.cores;
    let known = AC_CABLES
        .iter()
        .find(|(c, s, _, _)| *c == cores && (s - run.section_mm2).abs() < 1e-9);
    let copper = f64::from(cores) * run.section_mm2 * CU_KG_PER_M_MM2;
    let mass = known.and_then(|k| k.3).unwrap_or(copper * AC_MASS_PER_CU);
    Article {
        article_no: known.map_or_else(|| format!("FG16M16 {cores}x{a}"), |k| k.2.to_owned()),
        manufacturer: AC_MANUFACTURER.into(),
        label: format!("FG16M16-flex FE05C 0.6/1 kV {cores}×{a} mm² (m)"),
        descriptions: descriptions(
            format!("Câble AC sans halogène FG16M16 FE05C {cores}×{a} mm², au mètre"),
            format!("AC-Kabel halogenfrei FG16M16 FE05C {cores}×{a} mm², pro Meter"),
            format!("Halogen-free AC cable FG16M16 FE05C {cores}×{a} mm², per metre"),
        ),
        unit_mass_kg: mass,
        pack_qty: 1,
        list_price: 0.0,
        currency: "CHF".into(),
    }
}

/// Articles and metres of the cable runs (whole metres, rounded up).
#[must_use]
pub fn cable_lines(runs: &[CableRun]) -> Vec<(Article, u64)> {
    runs.iter()
        .filter(|r| r.length_m > 0.0)
        .map(|r| (cable_article(r), r.length_m.ceil() as u64))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_ac_cable_has_its_e_number_and_mass() {
        let a = cable_article(&CableRun {
            kind: "ac".into(),
            cores: 5,
            section_mm2: 6.0,
            length_m: 12.0,
        });
        assert_eq!(a.article_no, "777 806 253");
        assert!((a.unit_mass_kg - 0.778).abs() < 1e-9);
    }

    #[test]
    fn dc_cable_is_sold_in_rings() {
        let runs = [CableRun {
            kind: "dc".into(),
            cores: 1,
            section_mm2: 6.0,
            length_m: 234.5,
        }];
        let lines = cable_lines(&runs);
        assert_eq!(lines[0].1, 235);
        assert_eq!(lines[0].0.pack_qty, 100);
        assert_eq!(lines[0].0.article_no, "SOLAR-DB+ 1x6");
    }

    #[test]
    fn unknown_section_gets_a_generic_reference() {
        let a = cable_article(&CableRun {
            kind: "ac".into(),
            cores: 3,
            section_mm2: 16.0,
            length_m: 1.0,
        });
        assert_eq!(a.article_no, "FG16M16 3x16");
        assert!(a.unit_mass_kg > 3.0 * 16.0 * CU_KG_PER_M_MM2);
    }
}
