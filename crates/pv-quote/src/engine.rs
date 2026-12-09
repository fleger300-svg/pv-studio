//! The price calculation: the « Pricing » sheet of the workbook (V4), as energyswitCH ports it
//! (`younergy-suite/core/quote.py`), fed by the design instead of typed quantities.
//!
//! Every line follows the sheet: cost G = quantity × unit cost, overhead K = G × OH,
//! margin M = (G + K) × margin, client price N = round(G + K + M). Overhead and margin are the
//! workbook's (J12, L12) unless the line or the quote sets its own; insurance and contingency
//! lines carry none (J/L = 0 in the sheet).
//!
//! Where the design knows better than the workbook's estimates, the design wins: strings,
//! DC and AC metres from the cabling, DC boxes from the strings on each inverter's trackers,
//! the structure from the priced bill of materials.

use std::collections::BTreeMap;

use pv_model::{AcBoard, Lifting, LineOverride, QuoteSettings, StructurePricing};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::catalog::{norm, Catalog, Category, Product};

/// Sections of the quote, in the sheet's order: (key, title).
pub const SECTIONS: [(&str, &str); 18] = [
    ("pv", "Solar PV panels"),
    ("structure", "PV mounting structure"),
    ("inverters", "PV inverters"),
    ("bess", "Battery storage (BESS)"),
    ("dc", "DC power management"),
    ("ac", "AC power management"),
    ("earthing", "Equipotential bonding & LPS"),
    ("comms", "Communication & sensors"),
    ("accessories", "Accessories (trunking, ...)"),
    ("civil", "Civil works & technical room"),
    ("safety", "Health & safety"),
    ("logistics", "Logistics"),
    ("utility", "Utility costs"),
    (
        "workforce",
        "Workforce: installation, testing & commissioning",
    ),
    ("permits", "Permits & controls"),
    ("maintenance", "Maintenance & formation"),
    ("rcp", "(V) RCP"),
    ("contingency", "Contingency / insurance"),
];

/// Material sections (the rest is installation).
const MATERIAL: [&str; 9] = [
    "pv",
    "structure",
    "inverters",
    "bess",
    "dc",
    "ac",
    "earthing",
    "comms",
    "accessories",
];

/// Day rate of a DC installer, CHF.
pub const DC_DAY_CHF: f64 = 500.0;
/// Day rate of an electrician, CHF.
pub const AC_DAY_CHF: f64 = 600.0;
/// Drone lifting: CHF per day, panels per hour, discount above 5 days.
pub const DRONE_DAY_CHF: f64 = 1700.0;
pub const DRONE_PANELS_PER_HOUR: f64 = 200.0;
pub const DRONE_DISCOUNT: f64 = 0.10;

/// A design item priced from the catalog (one module type, one inverter model…).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DesignItem {
    /// Pick id in [`QuoteSettings::picks`] (`module:<component id>`).
    pub pick: String,
    /// Name in the design (manufacturer and model).
    pub label: String,
    pub quantity: f64,
    /// Catalog key: the user's pick, else the closest product; `None` when nothing matches.
    #[specta(optional)]
    pub key: Option<String>,
    /// Whether the key was chosen by the user.
    pub picked: bool,
}

/// One inverter of the wiring, as the DC boxes need it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InverterUse {
    /// Pick id of its model ([`DesignItem::pick`]).
    pub pick: String,
    pub name: String,
    /// AC power, kW.
    pub kw: f64,
    /// Strings on it.
    pub strings: u32,
    /// Trackers with at least one string.
    pub trackers_used: u32,
    /// Most strings on one tracker.
    pub max_strings_per_tracker: u32,
    /// Surge protection type I+II built in (no DC box).
    pub spd_type1: bool,
}

/// What the quote reads from the design.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuoteInput {
    pub modules: Vec<DesignItem>,
    /// Quantity = panels on that mounting system.
    pub structures: Vec<DesignItem>,
    /// Total of the bill of materials when every article has a price (CHF, after discount).
    #[specta(optional)]
    pub structure_bom_chf: Option<f64>,
    /// Articles of the bill of materials without a price.
    pub structure_bom_unpriced: u32,
    pub inverters: Vec<DesignItem>,
    pub inverter_units: Vec<InverterUse>,
    pub optimizers: Vec<DesignItem>,
    pub batteries: Vec<DesignItem>,
    /// Strings of the wiring (0: estimated, 15 modules each).
    pub strings: u32,
    /// DC cable to order: (section mm², metres of conductor).
    pub dc_cable_m: Vec<(f64, f64)>,
    /// AC cable to order: (cores, section mm², metres).
    pub ac_cable_m: Vec<(u32, f64, f64)>,
    /// Longest PV → inverter route of the cabling, m.
    #[specta(optional)]
    pub pv_to_inverter_m: Option<f64>,
    /// Mean inverter → board length of the cabling, m.
    #[specta(optional)]
    pub inverter_to_board_m: Option<f64>,
}

/// One quote line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuoteLine {
    pub id: String,
    pub section: String,
    pub item: String,
    /// Catalog product, when the line prices one.
    #[specta(optional)]
    pub product: Option<String>,
    /// Family of products the user may pick from.
    #[specta(optional)]
    pub category: Option<Category>,
    pub supplier: String,
    pub unit: String,
    pub quantity: f64,
    pub unit_cost: f64,
    pub cost: f64,
    pub overhead: f64,
    pub margin: f64,
    pub price: f64,
    pub overhead_pct: f64,
    pub margin_pct: f64,
    /// How the automatic figures were found.
    pub note: String,
    /// The automatic quantity and unit cost (before the user's correction).
    pub auto_quantity: f64,
    pub auto_unit_cost: f64,
    /// Corrected by the user.
    pub corrected: bool,
    /// Filled by hand only (no estimate).
    pub manual_only: bool,
    /// Removed by the user: shown, not counted.
    pub hidden: bool,
    pub comment: String,
    /// Index in [`QuoteSettings::extras`] for a line added by hand.
    #[specta(optional)]
    pub extra: Option<u32>,
}

/// Totals of one section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SectionTotal {
    pub key: String,
    pub title: String,
    pub cost: f64,
    pub overhead: f64,
    pub margin: f64,
    pub price: f64,
}

/// Something to check, as a translation key and its subject.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuoteWarning {
    pub code: String,
    pub subject: String,
}

/// The quote of a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub lines: Vec<QuoteLine>,
    pub sections: Vec<SectionTotal>,
    /// Costs, excl. VAT.
    pub cost: f64,
    /// Client price excl. VAT.
    pub price: f64,
    pub vat_pct: f64,
    pub vat: f64,
    /// Client price incl. VAT.
    pub total: f64,
    pub gross_margin_pct: f64,
    pub min_margin_pct: f64,
    pub material_cost: f64,
    pub install_cost: f64,
    pub kwp: f64,
    pub ac_kw: f64,
    pub modules: u32,
    #[specta(optional)]
    pub price_per_kwp: Option<f64>,
    #[specta(optional)]
    pub dc_ac_ratio: Option<f64>,
    pub warnings: Vec<QuoteWarning>,
    /// Workbook the prices come from.
    pub catalog_source: String,
    pub catalog_version: String,
    pub catalog_imported: String,
}

/// Round half up to the franc (Excel `ROUND(x, 0)` on positive values).
fn xround(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `ceil` that ignores floating-point noise (`ceil(3.0000000001)` = 3).
fn ceil(x: f64) -> f64 {
    (x - 1e-9).ceil()
}

/// Excel `MROUND`.
fn mround(x: f64, m: f64) -> f64 {
    xround(x / m) * m
}

/// AC current of a three-phase power, A.
fn ac_amps(kw: f64, factor: f64) -> f64 {
    if kw > 0.0 {
        kw * 1000.0 * factor / (3f64.sqrt() * 400.0)
    } else {
        0.0
    }
}

/// (MPP channels, string inputs per channel) of a DC box, from its description
/// (`4 MPP, 2IN/MPP, …`).
fn cabinet_spec(p: &Product) -> (u32, u32) {
    let t = format!("{} {}", p.note, p.key);
    let number_before = |pat: &str| -> Option<u32> {
        let up = t.to_uppercase();
        let i = up.find(pat)?;
        let digits: String = up[..i]
            .trim_end()
            .chars()
            .rev()
            .take_while(char::is_ascii_digit)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        digits.parse().ok()
    };
    let mpp = number_before("MPP").unwrap_or(1).max(1);
    let inputs = number_before("IN/MPP")
        .or_else(|| number_before("INX"))
        .or_else(|| number_before("IN"))
        .unwrap_or(1)
        .max(1);
    (mpp, inputs)
}

/// Cheapest DC box (or several of the same) for `used` trackers with `per` strings each.
fn dc_box(boxes: &[Product], used: u32, per: u32) -> Option<(&Product, u32)> {
    let usable = |b: &&Product| !b.note.to_lowercase().contains("pompier");
    let fits: Vec<&Product> = boxes
        .iter()
        .filter(usable)
        .filter(|b| cabinet_spec(b).1 >= per)
        .collect();
    let pool: Vec<&Product> = if fits.is_empty() {
        boxes.iter().collect()
    } else {
        fits
    };
    pool.into_iter()
        .map(|b| (b, used.div_ceil(cabinet_spec(b).0)))
        .min_by(|a, b| {
            (a.0.price * f64::from(a.1))
                .total_cmp(&(b.0.price * f64::from(b.1)))
                .then(a.1.cmp(&b.1))
        })
}

struct Builder<'a> {
    cat: &'a Catalog,
    q: &'a QuoteSettings,
    oh: f64,
    mg: f64,
    lines: Vec<QuoteLine>,
    warnings: Vec<QuoteWarning>,
}

/// A line before overhead and margin.
struct Draft<'s> {
    section: &'s str,
    id: String,
    item: String,
    category: Option<Category>,
    product: Option<String>,
    unit: &'s str,
    quantity: f64,
    unit_cost: f64,
    note: String,
    manual_only: bool,
    /// Overhead and margin of the line regardless of the quote's (insurance: 0, 0).
    fixed_rates: Option<(f64, f64)>,
    /// Client price rounded to the cent instead of the franc (utility rows of the sheet).
    cents: bool,
}

impl<'s> Draft<'s> {
    fn new(section: &'s str, id: impl Into<String>, item: impl Into<String>) -> Self {
        Self {
            section,
            id: id.into(),
            item: item.into(),
            category: None,
            product: None,
            unit: "#",
            quantity: 0.0,
            unit_cost: 0.0,
            note: String::new(),
            manual_only: false,
            fixed_rates: None,
            cents: false,
        }
    }
    fn qty(mut self, q: f64, uc: f64) -> Self {
        self.quantity = q;
        self.unit_cost = uc;
        self
    }
    fn unit(mut self, u: &'s str) -> Self {
        self.unit = u;
        self
    }
    fn note(mut self, n: impl Into<String>) -> Self {
        self.note = n.into();
        self
    }
    fn product(mut self, cat: Category, p: Option<&Product>) -> Self {
        self.category = Some(cat);
        self.product = p.map(|p| p.key.clone());
        self
    }
    fn manual(mut self) -> Self {
        self.manual_only = true;
        self
    }
}

impl Builder<'_> {
    fn push(&mut self, d: Draft<'_>) {
        let o: LineOverride = self.q.lines.get(&d.id).cloned().unwrap_or_default();
        let mut product = d.product.clone();
        let mut unit_cost = d.unit_cost;
        // A product picked by the user replaces the automatic one, at its price.
        if let (Some(cat), Some(key)) = (d.category, o.product.as_deref()) {
            if let Some(p) = self.cat.get(cat, key) {
                product = Some(p.key.clone());
                unit_cost = p.price;
            }
        }
        let quantity = o.quantity.unwrap_or(d.quantity);
        let unit_cost = o.unit_cost.unwrap_or(unit_cost);
        let (doh, dmg) = d.fixed_rates.unwrap_or((self.oh, self.mg));
        let ohp = o.overhead_pct.unwrap_or(doh);
        let mgp = o.margin_pct.unwrap_or(dmg);
        let cost = quantity * unit_cost;
        let overhead = cost * ohp / 100.0;
        let margin = (cost + overhead) * mgp / 100.0;
        let raw = cost + overhead + margin;
        let price = if d.cents {
            xround(raw * 100.0) / 100.0
        } else {
            xround(raw)
        };
        let supplier = product
            .as_deref()
            .and_then(|k| d.category.and_then(|c| self.cat.get(c, k)))
            .map(|p| p.supplier.clone())
            .unwrap_or_default();
        let corrected = o.quantity.is_some()
            || o.unit_cost.is_some()
            || o.overhead_pct.is_some()
            || o.margin_pct.is_some()
            || o.product.is_some();
        self.lines.push(QuoteLine {
            id: d.id,
            section: d.section.to_owned(),
            item: d.item,
            product,
            category: d.category,
            supplier,
            unit: d.unit.to_owned(),
            quantity,
            unit_cost,
            cost,
            overhead,
            margin,
            price,
            overhead_pct: ohp,
            margin_pct: mgp,
            note: d.note,
            auto_quantity: d.quantity,
            auto_unit_cost: d.unit_cost,
            corrected,
            manual_only: d.manual_only,
            hidden: o.hidden,
            comment: o.comment,
            extra: None,
        });
    }

    fn warn(&mut self, code: &str, subject: impl Into<String>) {
        self.warnings.push(QuoteWarning {
            code: code.to_owned(),
            subject: subject.into(),
        });
    }

    fn product(&self, cat: Category, key: Option<&str>) -> Option<&Product> {
        key.and_then(|k| self.cat.get(cat, k))
    }

    /// Sum of the costs of the counted lines of a section so far.
    fn section_cost(&self, sec: &str) -> f64 {
        self.lines
            .iter()
            .filter(|l| l.section == sec && !l.hidden)
            .map(|l| l.cost)
            .sum()
    }
}

/// Totals of the design figures the estimates read.
struct Figures {
    panels: f64,
    kwp: f64,
    ac_kw: f64,
    n_inv: f64,
    strings: f64,
    width_m: f64,
    area_m2: f64,
    d_pv_inv: f64,
    d_inv_board: f64,
}

/// Computes the quote of a design.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn compute(input: &QuoteInput, q: &QuoteSettings, cat: &Catalog) -> Quote {
    let p = &cat.params;
    let prod = |c: Category, k: Option<&str>| k.and_then(|k| cat.get(c, k));
    let mut b = Builder {
        cat,
        q,
        oh: q.overhead_pct.unwrap_or(p.overhead_pct),
        mg: q.margin_pct.unwrap_or(p.margin_pct),
        lines: Vec::new(),
        warnings: Vec::new(),
    };

    // Design figures ------------------------------------------------------------------------
    let mut panels = 0.0;
    let mut kwp = 0.0;
    let mut main_module: Option<&Product> = None;
    for m in &input.modules {
        panels += m.quantity;
        match prod(Category::Modules, m.key.as_deref()) {
            Some(pr) => {
                kwp += pr.wp.unwrap_or(0.0) * m.quantity / 1000.0;
                if main_module.is_none() {
                    main_module = Some(pr);
                }
            }
            None => b.warn("quote.unmatched.module", m.label.clone()),
        }
    }
    let mut ac_kw = 0.0;
    let mut n_inv = 0.0;
    for i in &input.inverters {
        n_inv += i.quantity;
        match prod(Category::Inverters, i.key.as_deref()) {
            Some(pr) => ac_kw += pr.kw.unwrap_or(0.0) * i.quantity,
            None => b.warn("quote.unmatched.inverter", i.label.clone()),
        }
    }
    let strings_auto = ceil(panels / 15.0).max(0.0);
    let f = Figures {
        panels,
        kwp,
        ac_kw,
        n_inv,
        strings: if input.strings > 0 {
            f64::from(input.strings)
        } else {
            strings_auto
        },
        width_m: main_module.and_then(|m| m.width_mm).unwrap_or(1134.0) / 1000.0,
        area_m2: main_module.and_then(|m| m.area_m2).unwrap_or(2.0),
        d_pv_inv: q
            .pv_to_inverter_m
            .or(input.pv_to_inverter_m)
            .unwrap_or(50.0),
        d_inv_board: q
            .inverter_to_board_m
            .or(input.inverter_to_board_m)
            .unwrap_or(20.0),
    };

    // 1 PV panels ---------------------------------------------------------------------------
    for (i, m) in input.modules.iter().enumerate() {
        let pr = prod(Category::Modules, m.key.as_deref()).cloned();
        b.push(
            Draft::new(
                "pv",
                format!("pv.module.{i}"),
                format!("PV panel: {}", m.label),
            )
            .product(Category::Modules, pr.as_ref())
            .qty(m.quantity, pr.as_ref().map_or(0.0, |p| p.price)),
        );
    }
    if q.spare_panels > 0 {
        let pr = main_module.cloned();
        b.push(
            Draft::new("pv", "pv.spare", "PV panel (spare)")
                .product(Category::Modules, pr.as_ref())
                .qty(
                    f64::from(q.spare_panels),
                    pr.as_ref().map_or(0.0, |p| p.price),
                ),
        );
    }

    // 2 Structure ---------------------------------------------------------------------------
    let use_bom = match q.structure_pricing {
        StructurePricing::Bom => true,
        StructurePricing::PerPanel => false,
        StructurePricing::Auto => {
            input.structure_bom_chf.is_some_and(|c| c > 0.0) && input.structure_bom_unpriced == 0
        }
    };
    if use_bom {
        let chf = input.structure_bom_chf.unwrap_or(0.0);
        b.push(
            Draft::new(
                "structure",
                "structure.bom",
                "PV mounting structure (bill of materials)",
            )
            .unit("")
            .qty(1.0, chf)
            .note("list prices less the project's discounts"),
        );
        if input.structure_bom_unpriced > 0 {
            b.warn(
                "quote.bomUnpriced",
                input.structure_bom_unpriced.to_string(),
            );
        }
    } else {
        for (i, s) in input.structures.iter().enumerate() {
            let pr = prod(Category::Structures, s.key.as_deref()).cloned();
            if pr.is_none() {
                b.warn("quote.unmatched.structure", s.label.clone());
            }
            let note = pr
                .as_ref()
                .and_then(|p| p.per_day)
                .map(|d| format!("price per panel (workbook estimate); {d} panels / day / person"))
                .unwrap_or_else(|| "price per panel (workbook estimate)".into());
            b.push(
                Draft::new(
                    "structure",
                    format!("structure.{i}"),
                    format!("PV structure: {}", s.label),
                )
                .product(Category::Structures, pr.as_ref())
                .qty(s.quantity, pr.as_ref().map_or(0.0, |p| p.price))
                .note(note),
            );
        }
    }

    // 3 Inverters ---------------------------------------------------------------------------
    for (i, inv) in input.inverters.iter().enumerate() {
        let pr = prod(Category::Inverters, inv.key.as_deref()).cloned();
        b.push(
            Draft::new(
                "inverters",
                format!("inv.{i}"),
                format!("PV inverter: {}", inv.label),
            )
            .product(Category::Inverters, pr.as_ref())
            .qty(inv.quantity, pr.as_ref().map_or(0.0, |p| p.price)),
        );
    }
    for (i, o) in input.optimizers.iter().enumerate() {
        let pr = prod(Category::Optimizers, o.key.as_deref()).cloned();
        if pr.is_none() {
            b.warn("quote.unmatched.optimizer", o.label.clone());
        }
        b.push(
            Draft::new(
                "inverters",
                format!("opt.{i}"),
                format!("Optimizers: {}", o.label),
            )
            .product(Category::Optimizers, pr.as_ref())
            .qty(o.quantity, pr.as_ref().map_or(0.0, |p| p.price)),
        );
    }

    // 4 BESS --------------------------------------------------------------------------------
    let mut bess_units: Vec<(Product, f64)> = Vec::new();
    for (i, bat) in input.batteries.iter().enumerate() {
        let pr = prod(Category::Bess, bat.key.as_deref()).cloned();
        if pr.is_none() {
            b.warn("quote.unmatched.battery", bat.label.clone());
        }
        b.push(
            Draft::new(
                "bess",
                format!("bess.{i}"),
                format!("Battery: {}", bat.label),
            )
            .product(Category::Bess, pr.as_ref())
            .qty(bat.quantity, pr.as_ref().map_or(0.0, |p| p.price)),
        );
        if let Some(pr) = pr {
            // BMS of the same brand sharing a model word, when the catalog lists one.
            let words: Vec<String> = pr
                .model
                .to_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| w.len() > 2 && !["bms", "modul", "module", "battery"].contains(w))
                .map(str::to_owned)
                .collect();
            let bms = cat
                .products(Category::Bms)
                .iter()
                .filter(|x| x.brand() == pr.brand() && !x.key.to_lowercase().contains("ems"))
                .max_by_key(|x| {
                    words
                        .iter()
                        .filter(|w| x.key.to_lowercase().contains(w.as_str()))
                        .count()
                })
                .filter(|x| {
                    words
                        .iter()
                        .any(|w| x.key.to_lowercase().contains(w.as_str()))
                })
                .cloned();
            if let Some(bms) = bms {
                b.push(
                    Draft::new(
                        "bess",
                        format!("bess.bms.{i}"),
                        format!("BMS for {}", pr.model),
                    )
                    .product(Category::Bms, Some(&bms))
                    .qty(1.0, bms.price),
                );
            }
            bess_units.push((pr, bat.quantity));
        }
    }
    if !bess_units.is_empty() {
        let fee: f64 = bess_units
            .iter()
            .map(|(p, n)| {
                n * p
                    .weight_kg
                    .map_or(p.kwh.unwrap_or(0.0) * cat.params.inobat_chf_kwh, |w| {
                        w * cat.params.inobat_chf_kg
                    })
            })
            .sum();
        b.push(
            Draft::new("bess", "bess.inobat", "INOBAT recycling fee")
                .unit("")
                .qty(1.0, fee)
                .note("weight × CHF/kg, else kWh × CHF/kWh"),
        );
        b.push(
            Draft::new(
                "bess",
                "bess.acc",
                "BESS accessories (fire extinguisher, signage, glands, …)",
            )
            .manual(),
        );
    }

    // 5 DC ----------------------------------------------------------------------------------
    let dc_cables = cat.products(Category::DcCables);
    let cable_for = |mm2: f64| -> Option<&Product> {
        dc_cables
            .iter()
            .filter(|c| c.mm2.is_some_and(|s| s >= mm2 - 1e-6))
            .min_by(|a, b| a.mm2.unwrap_or(0.0).total_cmp(&b.mm2.unwrap_or(0.0)))
            .or_else(|| {
                dc_cables
                    .iter()
                    .max_by(|a, b| a.mm2.unwrap_or(0.0).total_cmp(&b.mm2.unwrap_or(0.0)))
            })
    };
    let mut dc_mm2 = 6.0;
    if input.dc_cable_m.is_empty() {
        // Workbook E50: modules × width + strings × √(2 N area) + 2 × strings × distance.
        let m = if f.panels > 0.0 {
            ceil(
                f.panels * f.width_m
                    + 2.0 * strings_auto * (2.0 * f.panels * f.area_m2).sqrt() / 2.0
                    + 2.0 * strings_auto * f.d_pv_inv,
            )
        } else {
            0.0
        };
        let c = cable_for(6.0).cloned();
        b.push(
            Draft::new("dc", "dc.cable", "DC power conductors")
                .product(Category::DcCables, c.as_ref())
                .unit("m")
                .qty(m, c.as_ref().map_or(0.0, |c| c.price))
                .note(format!(
                    "estimate: {strings_auto} strings of ≤ 15 modules, {} m PV → inverters",
                    f.d_pv_inv
                )),
        );
    } else {
        for &(mm2, m) in &input.dc_cable_m {
            dc_mm2 = f64::max(dc_mm2, mm2);
            let c = cable_for(mm2).cloned();
            if c.as_ref()
                .and_then(|c| c.mm2)
                .is_some_and(|s| (s - mm2).abs() > 1e-6)
            {
                b.warn("quote.dcSection", format!("{mm2} mm²"));
            }
            b.push(
                Draft::new(
                    "dc",
                    format!("dc.cable.{mm2}"),
                    format!("DC power conductors {mm2} mm²"),
                )
                .product(Category::DcCables, c.as_ref())
                .unit("m")
                .qty(ceil(m), c.as_ref().map_or(0.0, |c| c.price))
                .note("measured on the cabling (both conductors, routing reserve included)"),
            );
        }
    }
    let wide = dc_mm2 >= 10.0;
    for gender in ["FEMALE", "MALE"] {
        let list: Vec<&Product> = cat
            .products(Category::DcConnectors)
            .iter()
            .filter(|c| {
                c.key
                    .to_uppercase()
                    .replace('-', " ")
                    .split_whitespace()
                    .any(|w| w == gender)
            })
            .collect();
        let con = list
            .iter()
            .find(|c| (c.mm2 == Some(10.0)) == wide)
            .or(list.first())
            .map(|c| (*c).clone());
        if let Some(con) = con {
            b.push(
                Draft::new(
                    "dc",
                    format!("dc.{}", gender.to_lowercase()),
                    format!("DC connectors {gender}"),
                )
                .product(Category::DcConnectors, Some(&con))
                .qty(3.0 * f.strings, con.price)
                .note("3 per string"),
            );
        }
    }
    // DC boxes: per inverter, none with surge protection type I+II built in.
    let boxes = cat.products(Category::DcCabinets);
    let units: Vec<InverterUse> = if input.inverter_units.is_empty() {
        // No wiring yet: strings shared by power, as the workbook's DC table.
        let total_kw: f64 = input
            .inverters
            .iter()
            .map(|i| {
                prod(Category::Inverters, i.key.as_deref())
                    .and_then(|p| p.kw)
                    .unwrap_or(1.0)
                    * i.quantity
            })
            .sum::<f64>()
            .max(1.0);
        input
            .inverters
            .iter()
            .flat_map(|i| {
                let kw = prod(Category::Inverters, i.key.as_deref())
                    .and_then(|p| p.kw)
                    .unwrap_or(1.0);
                let s = ceil(f.strings * kw / total_kw).max(1.0) as u32;
                let spd = i.key.as_deref().is_some_and(|k| {
                    let k = k.to_uppercase().replace(' ', "");
                    k.contains("SPDI/II") || k.contains("SPDI+II")
                });
                // quote.py keeps separate ≤ 12 and ≤ 25 kW bands, both with 2 trackers.
                let trackers = if kw <= 25.0 {
                    2
                } else if kw <= 60.0 {
                    4
                } else if kw <= 100.0 {
                    8
                } else {
                    10
                };
                let used = s.min(trackers).max(1);
                std::iter::repeat_n(
                    InverterUse {
                        pick: i.pick.clone(),
                        name: i.label.clone(),
                        kw,
                        strings: s,
                        trackers_used: used,
                        max_strings_per_tracker: s.div_ceil(used).max(1),
                        spd_type1: spd,
                    },
                    i.quantity.max(0.0) as usize,
                )
            })
            .collect()
    } else {
        input.inverter_units.clone()
    };
    for (i, u) in units.iter().enumerate() {
        if u.spd_type1 {
            b.push(
                Draft::new("dc", format!("dc.box.{i}"), format!("DC box: {}", u.name))
                    .note("surge protection type I+II built into the inverter: no DC box needed"),
            );
            continue;
        }
        if u.strings == 0 {
            continue;
        }
        if let Some((bx, k)) = dc_box(
            boxes,
            u.trackers_used.max(1),
            u.max_strings_per_tracker.max(1),
        ) {
            let (mpp, inputs) = cabinet_spec(bx);
            let bx = bx.clone();
            b.push(
                Draft::new("dc", format!("dc.box.{i}"), format!("DC box: {}", u.name))
                    .product(Category::DcCabinets, Some(&bx))
                    .qty(f64::from(k), bx.price)
                    .note(format!(
                        "{} tracker(s) × {} string(s) → {k} box(es) of {mpp} MPP / {inputs} IN",
                        u.trackers_used, u.max_strings_per_tracker
                    )),
            );
        }
    }

    // 6 AC ----------------------------------------------------------------------------------
    let breakers: Vec<f64> = if p.breakers.is_empty() {
        vec![400.0]
    } else {
        p.breakers.clone()
    };
    let mut amps = 0.0;
    if f.ac_kw > 0.0 {
        let a = ac_amps(f.ac_kw, 1.1);
        let last = breakers.iter().copied().fold(0.0, f64::max);
        amps = if a > last {
            ceil(f.ac_kw * 1000.0 * 1.05 / (3.0 * 230.0))
        } else {
            breakers
                .iter()
                .copied()
                .filter(|x| *x > a)
                .fold(f64::INFINITY, f64::min)
        };
    }
    match q.ac_board {
        AcBoard::None => {}
        board => {
            let (title, uc) = if board == AcBoard::New {
                ("AC LV cabinet & switchgear (new board)", 40.0)
            } else {
                ("AC LV cabinet & switchgear (upgrade)", 10.0)
            };
            b.push(
                Draft::new("ac", "ac.board", title)
                    .unit("A")
                    .qty(amps, uc)
                    .note(format!("{:.1} kW AC × 1.1 → next breaker size", f.ac_kw)),
            );
        }
    }
    let ac_list = cat.products(Category::AcCables);
    let ac_by_section = |s: &str| ac_list.iter().find(|c| norm(&c.section) == norm(s));
    if input.ac_cable_m.is_empty() {
        // Workbook F57: each inverter's recommended cable × distance inverters → board.
        let mut per_m = 0.0;
        let mut parts = Vec::new();
        let mut main: Option<Product> = None;
        for i in &input.inverters {
            if let Some(pr) = prod(Category::Inverters, i.key.as_deref()) {
                if let Some(c) = ac_by_section(&pr.cable) {
                    per_m += c.price * i.quantity;
                    main.get_or_insert_with(|| c.clone());
                }
                parts.push(format!(
                    "{}×{}",
                    i.quantity,
                    if pr.cable.is_empty() { "?" } else { &pr.cable }
                ));
            }
        }
        b.push(
            Draft::new("ac", "ac.cables", "AC power conductors")
                .product(Category::AcCables, main.as_ref())
                .unit("m")
                .qty(f.d_inv_board, per_m)
                .note(format!(
                    "{} per metre (inverter datasheet section)",
                    parts.join(" + ")
                )),
        );
    } else {
        for &(cores, mm2, m) in &input.ac_cable_m {
            let want = format!("{cores}G{mm2}");
            let c = ac_by_section(&want)
                .or_else(|| {
                    ac_list
                        .iter()
                        .filter(|c| section_mm2(&c.section).is_some_and(|s| s >= mm2 - 1e-6))
                        .min_by(|a, b| {
                            section_mm2(&a.section)
                                .unwrap_or(0.0)
                                .total_cmp(&section_mm2(&b.section).unwrap_or(0.0))
                        })
                })
                .cloned();
            if c.as_ref().is_none_or(|c| norm(&c.section) != norm(&want)) {
                b.warn("quote.acSection", want.clone());
            }
            b.push(
                Draft::new(
                    "ac",
                    format!("ac.cable.{cores}G{mm2}"),
                    format!("AC power conductors {want}"),
                )
                .product(Category::AcCables, c.as_ref())
                .unit("m")
                .qty(ceil(m), c.as_ref().map_or(0.0, |c| c.price))
                .note("measured on the cabling"),
            );
        }
    }

    // 7 Earthing ----------------------------------------------------------------------------
    b.push(
        Draft::new("earthing", "earth.cables", "Earthing cables")
            .qty(f.panels, 1.0)
            .note("CHF 1 per panel"),
    );
    b.push(
        Draft::new("earthing", "earth.conn", "Earthing connectors")
            .qty(f.panels, 0.5)
            .note("CHF 0.5 per panel"),
    );
    b.push(Draft::new("earthing", "earth.rod", "Lightning rod").manual());

    // 8 Communication: power sensor of the inverters' brand -----------------------------------
    let brands: Vec<String> = input
        .inverters
        .iter()
        .filter_map(|i| prod(Category::Inverters, i.key.as_deref()))
        .map(Product::brand)
        .collect();
    if f.n_inv > 0.0 {
        let main_a = ac_amps(f.ac_kw, 1.0);
        let meters = cat.products(Category::SmartMeters);
        let own: Vec<&Product> = meters
            .iter()
            .filter(|m| brands.first().is_some_and(|br| m.brand() == *br))
            .collect();
        let pick = if own.is_empty() {
            let mut logs: Vec<&Product> = meters
                .iter()
                .filter(|m| m.key.to_lowercase().contains("solarlog"))
                .collect();
            logs.sort_by(|a, b| a.amps.unwrap_or(0.0).total_cmp(&b.amps.unwrap_or(0.0)));
            logs.iter()
                .find(|m| m.amps.unwrap_or(0.0) >= f.kwp)
                .or(logs.last())
                .copied()
        } else {
            let mut sized: Vec<&Product> =
                own.iter().copied().filter(|m| m.amps.is_some()).collect();
            sized.sort_by(|a, b| a.amps.unwrap_or(0.0).total_cmp(&b.amps.unwrap_or(0.0)));
            sized
                .iter()
                .find(|m| m.amps.unwrap_or(0.0) >= main_a)
                .or(sized.last())
                .copied()
                .or(own.first().copied())
        };
        if let Some(m) = pick.cloned() {
            let mut note = format!(
                "{} compatible, PV AC current {main_a:.0} A",
                brands.first().map_or("generic", String::as_str)
            );
            if m.amps.is_some_and(|a| main_a > a) {
                note.push_str(" — above its range: add CTs");
            }
            b.push(
                Draft::new("comms", "comm.pv", "Power sensor (PV production)")
                    .product(Category::SmartMeters, Some(&m))
                    .qty(1.0, m.price)
                    .note(note),
            );
        }
    }

    // 9 Accessories -------------------------------------------------------------------------
    trunking(&mut b, input, &f);
    let stick = (f.strings * 10.0 + f.n_inv * 5.0) * if q.premium_stickers { 5.0 } else { 1.0 };
    b.push(
        Draft::new(
            "accessories",
            "acc.stickers",
            if q.premium_stickers {
                "Stickers (premium)"
            } else {
                "Stickers (standard)"
            },
        )
        .unit("")
        .qty(1.0, stick)
        .note("10 CHF per string + 5 per inverter"),
    );
    if q.accessories_one_pct {
        let base = b.section_cost("pv");
        b.push(
            Draft::new(
                "accessories",
                "acc.other",
                "Accessories others (1 % of panels)",
            )
            .unit("%")
            .qty(1.0, base * 0.01),
        );
    } else {
        let base = b.section_cost("pv") + b.section_cost("structure") + b.section_cost("inverters");
        b.push(
            Draft::new(
                "accessories",
                "acc.other",
                "Accessories others (0.5 % of panels + structure + inverters)",
            )
            .unit("%")
            .qty(1.0, base * 0.005),
        );
    }
    if q.snowbar_m > 0.0 {
        b.push(
            Draft::new("accessories", "acc.snow", "Snow bars Glaromat (A12 hooks)")
                .unit("m")
                .qty(q.snowbar_m, p.snowbar_chf_m)
                .note("price per metre of the workbook's example"),
        );
    }
    b.push(Draft::new("accessories", "acc.mat", "Protective mat (roof)").manual());

    // 10 Civil works ------------------------------------------------------------------------
    if q.trench_m > 0.0 {
        let tr = p
            .trenching
            .iter()
            .find(|t| t.name == q.trench_kind)
            .or(p.trenching.first())
            .map_or((q.trench_kind.clone(), 110.0), |t| {
                (t.name.clone(), t.price)
            });
        b.push(
            Draft::new("civil", "civil.trench", format!("Trenching ({})", tr.0))
                .unit("m")
                .qty(q.trench_m, tr.1),
        );
    }
    if q.slab_m2 > 0.0 {
        b.push(
            Draft::new("civil", "civil.slab", "Concrete slab for technical room")
                .unit("m²")
                .qty(q.slab_m2, 230.0),
        );
    }
    b.push(Draft::new("civil", "civil.container", "Technical room container").manual());
    if q.holes > 0 {
        b.push(
            Draft::new(
                "civil",
                "civil.holes",
                "Hole for cable passage (Ø 60 mm, 30 cm deep)",
            )
            .qty(f64::from(q.holes), 320.0),
        );
    }

    // 11 Health & safety --------------------------------------------------------------------
    if q.scaffold_m > 0.0 || q.scaffold_towers > 0 {
        // Workbook F96: edge × 70 + towers × the tower for the building height.
        let mut towers = p.towers.clone();
        towers.sort_by(|a, b| {
            a.height_m
                .unwrap_or(0.0)
                .total_cmp(&b.height_m.unwrap_or(0.0))
        });
        let tower = towers
            .iter()
            .find(|t| q.building_height_m < t.height_m.unwrap_or(0.0))
            .map(|t| t.price)
            .unwrap_or_else(|| {
                if q.building_height_m < 12.0 {
                    1000.0
                } else if q.building_height_m < 25.0 {
                    3000.0
                } else {
                    6000.0
                }
            });
        let uc = q.scaffold_m * 70.0 + tower * f64::from(q.scaffold_towers);
        b.push(
            Draft::new("safety", "safety.scaffold", "Scaffolding")
                .unit("")
                .qty(1.0, uc)
                .note(format!(
                    "{} m × 70 CHF + {} tower(s) × {tower} CHF ({} m building)",
                    q.scaffold_m, q.scaffold_towers, q.building_height_m
                )),
        );
    }
    b.push(
        Draft::new(
            "safety",
            "safety.lifeline",
            "Life line (permanent) installation",
        )
        .manual()
        .note(format!("K2 hook {} CHF (workbook)", p.lifeline_hook_chf)),
    );
    b.push(
        Draft::new(
            "safety",
            "safety.anchor",
            "Life anchor (permanent) installation",
        )
        .manual(),
    );

    // 12 Logistics --------------------------------------------------------------------------
    b.push(
        Draft::new("logistics", "log.transport", "Material transport")
            .qty(
                if f.panels > 0.0 {
                    ceil(f.panels / 200.0)
                } else {
                    0.0
                },
                700.0,
            )
            .note("1 truck per 200 panels"),
    );
    match &q.lifting {
        Lifting::None => {}
        Lifting::Drone if f.panels > 0.0 => {
            let hours = f.panels / DRONE_PANELS_PER_HOUR;
            let days = (ceil(hours / 8.0 * 2.0) / 2.0).max(0.5);
            let disc = if days > 5.0 { DRONE_DISCOUNT } else { 0.0 };
            b.push(
                Draft::new("logistics", "log.drone", "Panel lifting by drone")
                    .unit("days")
                    .qty(days, DRONE_DAY_CHF * (1.0 - disc))
                    .note(format!(
                        "{hours:.1} h at {DRONE_PANELS_PER_HOUR} panels/h → {days} d × {DRONE_DAY_CHF} CHF{}",
                        if disc > 0.0 { " −10 %" } else { "" }
                    )),
            );
        }
        Lifting::Drone => {}
        Lifting::Crane(name) => {
            if let Some(cr) = p
                .cranes
                .iter()
                .find(|c| &c.name == name)
                .filter(|_| f.panels > 0.0)
            {
                // data_Various BX: 180 panels per hour; whole days at the 8 h rate + the rest.
                let hours = ceil(f.panels / 180.0) as usize;
                let (full, rest) = (hours / 8, hours % 8);
                let rate = |h: usize| cr.hours.get(h).copied().unwrap_or(0.0);
                let price = full as f64 * (cr.travel + rate(7))
                    + if rest > 0 {
                        cr.travel + rate(rest - 1)
                    } else {
                        0.0
                    };
                b.push(
                    Draft::new("logistics", "log.crane", format!("Craning ({})", cr.name))
                        .unit("")
                        .qty(1.0, price)
                        .note(format!(
                            "{hours} h (180 panels per hour) = {full} d + {rest} h, incl. travel {} per day",
                            cr.travel
                        )),
                );
            } else if f.panels > 0.0 {
                b.warn("quote.unknownCrane", name.clone());
            }
        }
    }
    b.push(
        Draft::new("logistics", "log.waste", "Waste management")
            .qty(f.panels, 3.0)
            .note("CHF 3 per panel"),
    );

    // 13 Utility (by hand; the sheet rounds them to the cent) -------------------------------
    for (id, t) in [
        (
            "util.upgrade",
            "Utility connection upgrade (cables & switchgear)",
        ),
        ("util.trench", "Utility trenching and/or cable pulling"),
        ("util.meter", "Utility meter change"),
    ] {
        let mut d = Draft::new("utility", id, t).manual();
        d.cents = true;
        b.push(d);
    }

    // 14 Workforce --------------------------------------------------------------------------
    let day = (8.0 - 2.0 * q.travel_min / 60.0) / 8.0;
    let mut person_days = 0.0;
    let structures: Vec<(f64, Option<f64>)> = if input.structures.is_empty() {
        vec![(f.panels, None)]
    } else {
        input
            .structures
            .iter()
            .map(|s| {
                (
                    s.quantity,
                    prod(Category::Structures, s.key.as_deref()).and_then(|p| p.per_day),
                )
            })
            .collect()
    };
    for (n, per) in &structures {
        let per = q.dc_panels_per_day.or(*per).unwrap_or(5.0);
        if day > 0.0 {
            person_days += n / (per * day);
        }
    }
    b.push(
        Draft::new(
            "workforce",
            "wf.dc",
            "Workforce DC (incl. transport & accommodation)",
        )
        .unit("person-days")
        .qty(ceil(person_days), DC_DAY_CHF)
        .note(format!(
            "panels / (panels per day per person × {day:.2} of a day on site)"
        )),
    );
    let mut days = 0.0;
    let inv_kw: Vec<(f64, f64)> = input
        .inverters
        .iter()
        .map(|i| {
            (
                prod(Category::Inverters, i.key.as_deref())
                    .and_then(|p| p.kw)
                    .unwrap_or(0.0),
                i.quantity,
            )
        })
        .collect();
    for (kw, n) in &inv_kw {
        let per = if *kw < 75.0 { 1.0 } else { 2.0 };
        days += per * n * if f.n_inv >= 5.0 { 0.75 } else { 1.0 };
    }
    let days = ceil((days + days * 2.0 * (q.travel_min / 60.0) / 8.0) * 10.0) / 10.0;
    let workers = f64::from(q.ac_electricians.max(1));
    let extra = if f.d_inv_board >= 5.0 {
        mround(
            1.1 * (-0.002 * f.d_inv_board).exp() * (f.d_inv_board / 10.0),
            0.5,
        )
    } else {
        0.0
    };
    b.push(
        Draft::new(
            "workforce",
            "wf.ac",
            format!("Workforce AC ({workers} electricians)"),
        )
        .unit("")
        .qty(1.0, days * 2.0 * AC_DAY_CHF + extra * workers * AC_DAY_CHF)
        .note(format!(
            "{days} team-days for {} inverter(s) + {extra} days of cable pulling ({} m)",
            f.n_inv, f.d_inv_board
        )),
    );
    let pm_rate = if f.kwp < 100.0 { 35.0 } else { 30.0 };
    b.push(
        Draft::new("workforce", "wf.pm", "Workforce PM")
            .unit("kWp")
            .qty((f.kwp * 100.0).round() / 100.0, pm_rate)
            .note("35 CHF/kWp below 100 kWp, 30 above"),
    );
    b.push(
        Draft::new(
            "workforce",
            "wf.admin",
            "Workforce admin (TAG, IA, Pronovo, ...)",
        )
        .unit("")
        .qty(if f.panels > 0.0 { 1.0 } else { 0.0 }, 700.0),
    );
    if q.rcp {
        b.push(
            Draft::new("workforce", "wf.rcp", "Workforce (V) RCP")
                .unit("")
                .qty(1.0, 700.0),
        );
    }
    if !bess_units.is_empty() {
        let bd = 1.0
            + bess_units
                .iter()
                .map(|(p, n)| {
                    let k = p.kwh.unwrap_or(0.0);
                    n * if k < 20.0 {
                        0.15
                    } else if k < 100.0 {
                        0.5
                    } else {
                        1.0
                    }
                })
                .sum::<f64>();
        b.push(
            Draft::new("workforce", "wf.bess", "Workforce BESS (2 electricians)")
                .unit("team-days")
                .qty((bd * 100.0).round() / 100.0, 2.0 * AC_DAY_CHF)
                .note("1 day + 0.15 / module, 0.5 / cabinet, 1 / outdoor unit"),
        );
    }

    // 15 Permits ----------------------------------------------------------------------------
    let ctrl = if f.ac_kw <= 0.0 {
        0.0
    } else if f.ac_kw < 130.0 {
        500.0
    } else {
        1000.0
    };
    b.push(
        Draft::new("permits", "perm.cif", "Final control (internal – CIF)")
            .unit("")
            .qty(1.0, ctrl),
    );
    b.push(
        Draft::new("permits", "perm.cdr", "Reception control (external – CDR)")
            .unit("")
            .qty(1.0, ctrl),
    );
    b.push(
        Draft::new("permits", "perm.build", "Building permit (municipality)")
            .unit("")
            .qty(1.0, if f.panels > 0.0 { 300.0 } else { 0.0 }),
    );

    // 16-17 By hand -------------------------------------------------------------------------
    b.push(
        Draft::new("maintenance", "maint.maint", "Maintenance")
            .unit("years")
            .manual(),
    );
    b.push(Draft::new("maintenance", "maint.form", "Formation").manual());
    b.push(Draft::new("rcp", "rcp.offer", "Offer from Neovac (or other)").manual());
    b.push(
        Draft::new(
            "rcp",
            "rcp.meters",
            "Specific meters (production, main, ...)",
        )
        .manual(),
    );

    // Lines added by hand -------------------------------------------------------------------
    for (i, e) in q.extras.iter().enumerate() {
        let section = SECTIONS
            .iter()
            .find(|(k, _)| *k == e.section)
            .map_or("utility", |(k, _)| *k);
        let mut d =
            Draft::new(section, format!("extra.{i}"), e.item.clone()).qty(e.quantity, e.unit_cost);
        let unit = e.unit.clone();
        d.manual_only = true;
        b.push(d);
        if let Some(l) = b.lines.last_mut() {
            l.unit = unit;
            l.extra = u32::try_from(i).ok();
        }
    }

    // 18 Contingency / insurance (% of everything above; no overhead nor margin) ------------
    let base_cost: f64 = b.lines.iter().filter(|l| !l.hidden).map(|l| l.cost).sum();
    let base_price: f64 = b.lines.iter().filter(|l| !l.hidden).map(|l| l.price).sum();
    if q.contingency_pct > 0.0 {
        let mut d = Draft::new("contingency", "cont.cont", "Contingency")
            .unit("%")
            .qty(q.contingency_pct / 100.0, base_cost)
            .note("% of the costs above");
        d.fixed_rates = Some((0.0, 0.0));
        b.push(d);
    }
    if q.insurance {
        for (id, t, pct) in [
            (
                "cont.pre",
                "Insurance (prepayment warranty)",
                q.insurance_prepayment_pct,
            ),
            (
                "cont.done",
                "Insurance (completion of works warranty)",
                q.insurance_completion_pct,
            ),
            (
                "cont.defect",
                "Insurance (defects warranty)",
                q.insurance_defects_pct,
            ),
        ] {
            let mut d = Draft::new("contingency", id, t)
                .unit("%")
                .qty(pct / 100.0, base_price)
                .note("% of the client price above");
            d.fixed_rates = Some((0.0, 0.0));
            b.push(d);
        }
    }

    // Totals --------------------------------------------------------------------------------
    let counted = || b.lines.iter().filter(|l| !l.hidden);
    let sections = SECTIONS
        .iter()
        .filter_map(|(k, t)| {
            let ls: Vec<&QuoteLine> = counted().filter(|l| l.section == *k).collect();
            (!ls.is_empty()).then(|| SectionTotal {
                key: (*k).to_owned(),
                title: (*t).to_owned(),
                cost: ls.iter().map(|l| l.cost).sum(),
                overhead: ls.iter().map(|l| l.overhead).sum(),
                margin: ls.iter().map(|l| l.margin).sum(),
                price: ls.iter().map(|l| l.price).sum(),
            })
        })
        .collect();
    let cost: f64 = counted().map(|l| l.cost).sum();
    let price: f64 = counted().map(|l| l.price).sum();
    let material: f64 = counted()
        .filter(|l| MATERIAL.contains(&l.section.as_str()))
        .map(|l| l.cost)
        .sum();
    let vat_pct = q.vat_pct.unwrap_or(p.vat_pct);
    let min_margin_pct = q.min_margin_pct.unwrap_or(p.min_margin_pct);
    let gm = if price > 0.0 {
        (price - cost) / price * 100.0
    } else {
        0.0
    };
    if price > 0.0 && gm < min_margin_pct {
        b.warn("quote.lowMargin", format!("{gm:.1}"));
    }
    if cat.is_empty() {
        b.warn("quote.noCatalog", "");
    }
    let vat = price * vat_pct / 100.0;
    Quote {
        sections,
        cost,
        price,
        vat_pct,
        vat,
        total: price + vat,
        gross_margin_pct: gm,
        min_margin_pct,
        material_cost: material,
        install_cost: cost - material,
        kwp: f.kwp,
        ac_kw: f.ac_kw,
        modules: f.panels.max(0.0) as u32,
        price_per_kwp: (f.kwp > 0.0).then(|| price / f.kwp),
        dc_ac_ratio: (f.ac_kw > 0.0).then(|| f.kwp / f.ac_kw),
        lines: b.lines,
        warnings: b.warnings,
        catalog_source: cat.source.clone(),
        catalog_version: cat.version.clone(),
        catalog_imported: cat.imported.clone(),
    }
}

/// Section in mm² of a multi-core designation (`5G16` → 16, `5x1G95` → 95).
fn section_mm2(s: &str) -> Option<f64> {
    let up = s.to_uppercase();
    let i = up.rfind('G')?;
    up[i + 1..]
        .trim()
        .trim_end_matches("MM2")
        .trim()
        .parse()
        .ok()
}

/// Cable ducts (workbook row 80, energyswitCH sizing): a duct for the cables it carries (fill
/// ≤ 33 %), duct + lid per metre. DC route: PV area → inverters; AC route: inverters → board.
fn trunking(b: &mut Builder<'_>, input: &QuoteInput, f: &Figures) {
    let trays: Vec<Product> = b.cat.products(Category::Trays).to_vec();
    let duct_for = |need: f64| -> Option<(Product, Option<Product>, f64)> {
        let mut ducts: Vec<&Product> = trays
            .iter()
            .filter(|p| p.key.to_lowercase().contains("rksm"))
            .collect();
        ducts.sort_by(|a, b| {
            a.width_mm
                .unwrap_or(0.0)
                .total_cmp(&b.width_mm.unwrap_or(0.0))
        });
        if ducts.is_empty() {
            return None;
        }
        let mut runs = 1.0;
        loop {
            if let Some(d) = ducts
                .iter()
                .find(|d| d.width_mm.unwrap_or(0.0) * d.height_mm.unwrap_or(60.0) * runs >= need)
            {
                let lid = trays
                    .iter()
                    .find(|x| {
                        x.key.to_lowercase().contains("couvercle") && x.width_mm == d.width_mm
                    })
                    .cloned();
                return Some(((*d).clone(), lid, runs));
            }
            runs += 1.0;
            if runs > 20.0 {
                return None;
            }
        }
    };
    if f.panels <= 0.0 {
        return;
    }
    let od: f64 = 6.0; // outer Ø of a solar cable, mm (the V4 workbook gives none)
    let area =
        2.0 * f.strings * std::f64::consts::PI * (od / 2.0).powi(2) + std::f64::consts::PI * 16.0;
    let side: f64 = input
        .modules
        .iter()
        .map(|m| {
            let a = b
                .product(Category::Modules, m.key.as_deref())
                .and_then(|p| p.area_m2)
                .unwrap_or(2.0);
            (2.0 * m.quantity * a).sqrt()
        })
        .sum();
    let m = ceil(side + f.d_pv_inv);
    match duct_for(area / 0.33) {
        Some((d, lid, runs)) => {
            let per_m = runs * (d.price + lid.as_ref().map_or(0.0, |l| l.price));
            b.push(
                Draft::new("accessories", "acc.trunking", "Trunking DC: cable ducts & trays (PV → inverters)")
                    .product(Category::Trays, Some(&d))
                    .unit("m")
                    .qty(m, per_m)
                    .note(format!(
                        "{side:.0} m on the roof + {} m to the inverters | {:.0}×{:.0} mm × {runs} | {} strings + 1 earth",
                        f.d_pv_inv,
                        d.width_mm.unwrap_or(0.0),
                        d.height_mm.unwrap_or(60.0),
                        f.strings
                    )),
            );
        }
        None => b.push(
            Draft::new(
                "accessories",
                "acc.trunking",
                "Trunking DC: cable ducts & trays (PV → inverters)",
            )
            .unit("m")
            .qty(m, 0.0)
            .note("no duct in the price list"),
        ),
    }
    if f.n_inv > 0.0 {
        let n_cab = f.n_inv;
        let area = n_cab * std::f64::consts::PI * 11.0_f64.powi(2); // 5G16 ≈ Ø 22 mm
        let m = ceil(f.d_inv_board);
        if let Some((d, lid, runs)) = duct_for(area / 0.33) {
            let per_m = runs * (d.price + lid.as_ref().map_or(0.0, |l| l.price));
            b.push(
                Draft::new(
                    "accessories",
                    "acc.trunking_ac",
                    "Trunking AC: cable ducts & trays (inverters → AC board)",
                )
                .product(Category::Trays, Some(&d))
                .unit("m")
                .qty(m, per_m)
                .note(format!(
                    "{m} m inverters → main AC board | {n_cab} AC cable(s) ~Ø 22 mm"
                )),
            );
        }
    }
}

/// Keys of the products of a family, for the line's product picker.
#[must_use]
pub fn choices(cat: &Catalog, c: Category) -> Vec<String> {
    cat.products(c).iter().map(|p| p.key.clone()).collect()
}

/// The quote's lines by id (tests, export).
#[must_use]
pub fn by_id(q: &Quote) -> BTreeMap<&str, &QuoteLine> {
    q.lines.iter().map(|l| (l.id.as_str(), l)).collect()
}
