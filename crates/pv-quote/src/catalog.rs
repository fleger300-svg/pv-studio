//! The price catalog: every product of the pricing workbook's `data_*` sheets, with its price
//! in CHF excl. VAT, and the constants the workbook's automatic estimates read.
//!
//! Keys are the workbook's own « Concatenate for list » texts, so a quote names products
//! exactly as the Excel file does. The catalog is stored on this computer only (prices are
//! never committed nor sent anywhere).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

/// Product families of the workbook.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Modules,
    FakeModules,
    Inverters,
    Optimizers,
    Bess,
    Bms,
    Structures,
    Ballast,
    DcCabinets,
    DcCables,
    DcConnectors,
    AcCables,
    RotarySwitches,
    SmartMeters,
    CommDevices,
    Trays,
    EarthCables,
}

impl Category {
    pub const ALL: [Self; 17] = [
        Self::Modules,
        Self::FakeModules,
        Self::Inverters,
        Self::Optimizers,
        Self::Bess,
        Self::Bms,
        Self::Structures,
        Self::Ballast,
        Self::DcCabinets,
        Self::DcCables,
        Self::DcConnectors,
        Self::AcCables,
        Self::RotarySwitches,
        Self::SmartMeters,
        Self::CommDevices,
        Self::Trays,
        Self::EarthCables,
    ];
}

/// One product. Figures the workbook does not give are `None`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Product {
    /// The workbook's « Concatenate for list » text.
    pub key: String,
    pub oem: String,
    pub model: String,
    /// CHF excl. VAT, per piece (per metre for cables and trays).
    pub price: f64,
    pub supplier: String,
    pub note: String,
    /// Module power, Wp.
    #[specta(optional)]
    pub wp: Option<f64>,
    /// Inverter AC power, battery charge/discharge power, kW.
    #[specta(optional)]
    pub kw: Option<f64>,
    #[specta(optional)]
    pub kwh: Option<f64>,
    /// Conductor section, mm² (DC cables, connectors, earth cables).
    #[specta(optional)]
    pub mm2: Option<f64>,
    /// Multi-core section as written (`5G16`, `5x1G95`): AC cables.
    pub section: String,
    /// Recommended AC cable of an inverter (`5G16`).
    pub cable: String,
    #[specta(optional)]
    pub length_mm: Option<f64>,
    #[specta(optional)]
    pub width_mm: Option<f64>,
    #[specta(optional)]
    pub height_mm: Option<f64>,
    #[specta(optional)]
    pub area_m2: Option<f64>,
    #[specta(optional)]
    pub weight_kg: Option<f64>,
    /// Panels laid per day and person (structures).
    #[specta(optional)]
    pub per_day: Option<f64>,
    /// Measurement range, A (smart meters).
    #[specta(optional)]
    pub amps: Option<f64>,
    /// Hybrid inverter (battery port).
    pub hybrid: bool,
    /// Battery coupling (`AC`, `DC`, `AC/DC`) when the workbook gives it.
    pub coupling: String,
    /// Indoor / outdoor.
    pub location: String,
}

impl Product {
    /// Hybrid inverter (battery port): the workbook's « Hybrid » column, else the model's name
    /// for the families known to carry a battery (Huawei MAP0 / MB0 / M1 / L1, GoodWe ET / EH,
    /// Sungrow SH, Fronius Plus / GEN24, SMA Smart Energy, Solinteg, Sigenergy).
    #[must_use]
    pub fn is_hybrid(&self) -> bool {
        if self.hybrid {
            return true;
        }
        let model = self
            .key
            .split(" | ")
            .next()
            .unwrap_or(&self.key)
            .to_uppercase();
        let words: Vec<&str> = model
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        match self.brand().as_str() {
            "huawei" => words
                .iter()
                .any(|w| matches!(*w, "MAP0" | "MB0" | "M1" | "L1")),
            "goodwe" => words.iter().any(|w| matches!(*w, "ET" | "EH" | "ETC")),
            "sungrow" => words.iter().any(|w| w.starts_with("SH")),
            "fronius" => words.iter().any(|w| matches!(*w, "PLUS" | "GEN24")),
            "sma" => model.contains("SMART ENERGY") || words.contains(&"SE"),
            "solinteg" | "sigenergy" => true,
            _ => false,
        }
    }

    /// First word of the manufacturer, lower case (`huawei`).
    #[must_use]
    pub fn brand(&self) -> String {
        brand_of(if self.oem.is_empty() {
            &self.key
        } else {
            &self.oem
        })
    }
}

/// First word of a manufacturer's name, lower case.
#[must_use]
pub fn brand_of(name: &str) -> String {
    name.split_whitespace().next().unwrap_or("").to_lowercase()
}

/// A named price of a workbook list (scaffolding towers, trenches).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NamedPrice {
    pub name: String,
    pub price: f64,
    /// Tower height, m (towers only).
    #[specta(optional)]
    pub height_m: Option<f64>,
}

/// A crane of the workbook: travel per day and the price of 1 to 8 hours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Crane {
    pub name: String,
    pub travel: f64,
    pub hours: Vec<f64>,
}

/// Constants of the automatic estimates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Params {
    pub eur_chf: f64,
    pub vat_pct: f64,
    pub overhead_pct: f64,
    pub margin_pct: f64,
    pub min_margin_pct: f64,
    pub inobat_chf_kg: f64,
    pub inobat_chf_kwh: f64,
    /// Snow bars with A12 hooks, CHF per metre of eave.
    pub snowbar_chf_m: f64,
    pub towers: Vec<NamedPrice>,
    pub trenching: Vec<NamedPrice>,
    pub cranes: Vec<Crane>,
    /// Permanent life line: CHF per K2 hook.
    pub lifeline_hook_chf: f64,
    /// Breaker ratings, A (data_AC, « size to power »).
    pub breakers: Vec<f64>,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            eur_chf: 0.97,
            vat_pct: 8.1,
            overhead_pct: 16.0,
            margin_pct: 15.0,
            min_margin_pct: 20.0,
            inobat_chf_kg: 1.6,
            inobat_chf_kwh: 11.0,
            snowbar_chf_m: 0.0,
            towers: Vec::new(),
            trenching: Vec::new(),
            cranes: Vec::new(),
            lifeline_hook_chf: 0.0,
            breakers: Vec::new(),
        }
    }
}

/// The catalog read from one workbook.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Catalog {
    /// File name of the workbook.
    pub source: String,
    /// Version written in the workbook (Pricing!O8), when found.
    pub version: String,
    /// When it was imported (ISO date-time, local).
    pub imported: String,
    pub items: BTreeMap<Category, Vec<Product>>,
    pub params: Params,
}

impl Catalog {
    #[must_use]
    pub fn products(&self, cat: Category) -> &[Product] {
        self.items.get(&cat).map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn get(&self, cat: Category, key: &str) -> Option<&Product> {
        self.products(cat).iter().find(|p| p.key == key)
    }

    /// Number of products, all families.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.values().map(Vec::len).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Letters and digits, lower case: the comparison key of names coming from elsewhere.
#[must_use]
pub fn norm(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The catalog product closest to a name from the design (`Huawei SUN2000-100KTL-M2`): the
/// longest model word with a digit found in the product's model, plus 3 points when the power
/// matches within 0.6 kW (as energyswitCH's `match`). `None` when no word matches.
#[must_use]
pub fn best_match<'a>(products: &'a [Product], name: &str, kw: Option<f64>) -> Option<&'a Product> {
    let words: Vec<String> = name
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .filter(|w| w.len() > 1 && w.chars().any(|c| c.is_ascii_digit()))
        .map(norm)
        .filter(|w| !w.is_empty())
        .collect();
    let mut best: Option<(usize, &Product)> = None;
    for p in products {
        let m = norm(if p.model.is_empty() { &p.key } else { &p.model });
        if m.is_empty() {
            continue;
        }
        let mut score = words
            .iter()
            .filter(|w| m.contains(w.as_str()) || w.contains(m.as_str()))
            .map(String::len)
            .max()
            .unwrap_or(0);
        if score > 0 {
            if let (Some(a), Some(b)) = (kw, p.kw) {
                if (a - b).abs() < 0.6 {
                    score += 3;
                }
            }
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// The BMS of a battery: one of the same brand sharing a word of its model (EMS excluded);
/// `None` when the catalog has none (the quote then asks to fill it in).
#[must_use]
pub fn bms_for<'a>(cat: &'a Catalog, battery: &Product) -> Option<&'a Product> {
    let words: Vec<String> = battery
        .model
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() > 2 && !["bms", "modul", "module", "battery", "batterie"].contains(w))
        .map(str::to_owned)
        .collect();
    let score = |x: &Product| {
        let k = x.key.to_lowercase();
        words.iter().filter(|w| k.contains(w.as_str())).count()
    };
    cat.products(Category::Bms)
        .iter()
        .filter(|x| x.brand() == battery.brand() && !x.key.to_lowercase().contains("ems"))
        .filter(|x| score(x) > 0)
        .max_by_key(|x| score(x))
}

/// The module range of a stackable battery, (fewest, most per BMS), from its note
/// (« 3-15 modules »).
#[must_use]
pub fn module_range(battery: &Product) -> Option<(u32, u32)> {
    let note = battery.note.to_lowercase();
    let at = note.find("modul")?;
    let head = note[..at].trim_end();
    let digits_back = |t: &str| -> Option<(u32, usize)> {
        let start = t
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_digit())
            .last()
            .map(|(i, _)| i)?;
        Some((t[start..].parse().ok()?, start))
    };
    let (hi, start) = digits_back(head)?;
    let rest = head[..start].trim_end().strip_suffix('-')?.trim_end();
    let (lo, _) = digits_back(rest)?;
    (lo <= hi && hi > 0).then_some((lo, hi))
}

/// BMS units for `packs` modules of `battery`: one per stack of at most its module range.
#[must_use]
pub fn bms_units(battery: &Product, packs: f64) -> f64 {
    module_range(battery).map_or(1.0, |(_, hi)| (packs / f64::from(hi)).ceil().max(1.0))
}

/// INOBAT recycling fee of one battery unit, CHF: weight × CHF/kg, else kWh × CHF/kWh.
#[must_use]
pub fn inobat_fee(params: &Params, battery: &Product) -> f64 {
    battery
        .weight_kg
        .map_or(battery.kwh.unwrap_or(0.0) * params.inobat_chf_kwh, |w| {
            w * params.inobat_chf_kg
        })
}

/// Battery brands a hybrid inverter brand runs (energyswitCH `BATTERY_BRANDS`); any other
/// inverter brand runs its own brand's batteries.
#[must_use]
pub fn runs_battery(inverter_brand: &str, battery_brand: &str) -> bool {
    match inverter_brand {
        "solinteg" => matches!(battery_brand, "dyness" | "pylontech"),
        b => b == battery_brand,
    }
}

/// First word of a model, upper case (`LUNA2000-7-S1` → `LUNA2000`).
#[must_use]
pub fn series_word(model: &str) -> String {
    model
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|w| !w.is_empty())
        .unwrap_or("")
        .to_uppercase()
}

/// The battery packs of a series [(key, kWh)] closest to `kwh`, as (key, count) closest to `kwh`: least relative error, then fewest packs.
#[must_use]
pub fn closest_packs(series: &[(String, f64)], kwh: f64) -> Option<(String, f64)> {
    series
        .iter()
        .filter(|(_, k)| *k > 0.0)
        .map(|(key, k)| {
            let n = (kwh / k).round().max(1.0);
            ((n * k - kwh).abs() / kwh.max(1e-9), n, key)
        })
        .min_by(|a, b| {
            (a.0 + 1e-6 * a.1)
                .partial_cmp(&(b.0 + 1e-6 * b.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(_, n, key)| (key.clone(), n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inv(key: &str, model: &str, kw: f64) -> Product {
        Product {
            key: key.into(),
            oem: "Huawei".into(),
            model: model.into(),
            kw: Some(kw),
            ..Product::default()
        }
    }

    #[test]
    fn matches_the_model_and_prefers_the_power() {
        let list = vec![
            inv(
                "Huawei SUN2000-30K-MC0 | 30kW",
                "SUN2000-30K-MC0 - SPDI/II",
                30.0,
            ),
            inv(
                "Huawei SUN2000-40K-MC0 | 40kW",
                "SUN2000-40K-MC0 - SPDI/II",
                40.0,
            ),
            inv(
                "Huawei SUN2000-100KTL-M2 | 100kW",
                "SUN2000-100KTL-M2",
                100.0,
            ),
        ];
        let p = best_match(&list, "Huawei Technologies SUN2000-40K-MC0", Some(40.0)).unwrap();
        assert_eq!(p.kw, Some(40.0));
        let p = best_match(&list, "SUN2000-100KTL-M2 (400Vac)", None).unwrap();
        assert_eq!(p.kw, Some(100.0));
        assert!(best_match(&list, "Fronius Symo", None).is_none());
    }

    #[test]
    fn brand_is_the_first_word() {
        assert_eq!(brand_of("Huawei Technologies"), "huawei");
        assert_eq!(brand_of(""), "");
    }

    #[test]
    fn battery_sizes_take_the_closest_packs() {
        let s = vec![
            ("7".to_owned(), 6.9),
            ("14".to_owned(), 13.8),
            ("21".to_owned(), 20.7),
        ];
        assert_eq!(closest_packs(&s, 6.7), Some(("7".to_owned(), 1.0)));
        assert_eq!(closest_packs(&s, 13.4), Some(("14".to_owned(), 1.0)));
        assert_eq!(closest_packs(&s, 20.1), Some(("21".to_owned(), 1.0)));
        // 4 modules: two 14 kWh packs (rather than four 7 kWh).
        assert_eq!(closest_packs(&s, 26.8), Some(("14".to_owned(), 2.0)));
        assert_eq!(closest_packs(&[], 10.0), None);
    }

    #[test]
    fn stack_ranges_come_from_the_note() {
        let b = |note: &str| Product {
            note: note.into(),
            ..Product::default()
        };
        assert_eq!(module_range(&b("Stackable 3-15 modules")), Some((3, 15)));
        assert_eq!(module_range(&b("2 - 8 Module pro BMS")), Some((2, 8)));
        assert_eq!(module_range(&b("15 modules")), None);
        assert_eq!(module_range(&b("")), None);
        assert!((bms_units(&b("3-15 modules"), 16.0) - 2.0).abs() < 1e-9);
        assert!((bms_units(&b(""), 16.0) - 1.0).abs() < 1e-9);
        assert!(runs_battery("solinteg", "dyness"));
        assert!(runs_battery("huawei", "huawei"));
        assert!(!runs_battery("huawei", "byd"));
    }

    #[test]
    fn hybrid_inverters_are_known_by_their_model() {
        let p = |key: &str| Product {
            key: key.into(),
            oem: key.split_whitespace().next().unwrap_or("").into(),
            ..Product::default()
        };
        assert!(p("Huawei SUN2000-12K-MAP0 | 12kW").is_hybrid());
        assert!(p("Huawei SUN2000-20K-MB0 | 20kW").is_hybrid());
        assert!(!p("Huawei SUN2000-30K-MC0 - SPDI/II | 30kW").is_hybrid());
        assert!(!p("Huawei SUN2000-100KTL-M2 -AFCI | 100kW").is_hybrid());
        assert!(p("Goodwe GW50K-ET-10 SPD I/II AFCI | 50kW").is_hybrid());
        assert!(!p("Goodwe GW150K-GT - SPD I/II AFCI | 150kW").is_hybrid());
        assert!(p("Fronius VERTO PLUS 33.0 SPD I+II | 33kW").is_hybrid());
        assert!(!p("Fronius VERTO 30.0 SPD I+II | 30kW").is_hybrid());
        assert!(!p("Sungrow SG50CX-P2-V12 | 50kW").is_hybrid());
        assert!(p("Sungrow SH10RT | 10kW").is_hybrid());
        let mut flagged = p("Acme X1 | 5kW");
        flagged.hybrid = true;
        assert!(flagged.is_hybrid());
    }
}
