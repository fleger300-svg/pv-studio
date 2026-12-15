//! Quote settings of a project: what the price calculation (`pv-quote`) cannot read from the
//! design — site figures, options of the Younergy pricing workbook (V4), commercial rates and
//! the user's corrections line by line. Replaced as a whole by `SetQuote`.
//!
//! Prices never live here: they come from the pricing workbook imported on this computer.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::command::keys;
use crate::component::electrical::BatteryCoupling;
use crate::CommandError;

/// How the mounting structure is priced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum StructurePricing {
    /// The bill of materials when its articles have prices, else the workbook's price per panel.
    #[default]
    Auto,
    /// The bill of materials (K2 list prices less the project discount).
    Bom,
    /// The workbook's estimate per panel (data_PV Structure).
    PerPanel,
}

/// AC board line of the workbook (row 56).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AcBoard {
    /// New board: 40 CHF per ampere of the main breaker.
    #[default]
    New,
    /// Upgrade of the existing board: 10 CHF per ampere.
    Upgrade,
    /// No board line.
    None,
}

/// Lifting the panels to the roof.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "name")]
pub enum Lifting {
    #[default]
    None,
    /// A crane of the workbook's list (data_Various, Craning - database), by name.
    Crane(String),
    /// Drone: 200 panels per hour, 1'700 CHF per day, −10 % above 5 days.
    Drone,
}

/// A line corrected by hand: each value given replaces the automatic one.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct LineOverride {
    #[specta(optional)]
    pub quantity: Option<f64>,
    /// Unit cost, CHF excl. VAT.
    #[specta(optional)]
    pub unit_cost: Option<f64>,
    #[specta(optional)]
    pub overhead_pct: Option<f64>,
    #[specta(optional)]
    pub margin_pct: Option<f64>,
    /// Catalog product chosen instead of the automatic one.
    #[specta(optional)]
    pub product: Option<String>,
    /// Line removed from the quote.
    pub hidden: bool,
    pub comment: String,
}

/// A line added by hand (the workbook's « Other » rows).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExtraLine {
    /// Section key (`pv`, `structure`, … `contingency`).
    pub section: String,
    pub item: String,
    pub unit: String,
    pub quantity: f64,
    pub unit_cost: f64,
}

/// Everything the quote needs beyond the design.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct QuoteSettings {
    // --- site (workbook « Building specifics ») ---
    /// One-way travel time to the site, min.
    pub travel_min: f64,
    /// Building height, m.
    pub building_height_m: f64,
    /// PV area → inverters, m (`None`: from the cabling, else 50 m).
    #[specta(optional)]
    pub pv_to_inverter_m: Option<f64>,
    /// Inverters → main AC board, m (`None`: from the cabling, else 20 m).
    #[specta(optional)]
    pub inverter_to_board_m: Option<f64>,
    /// Edge to scaffold, m (0: no scaffolding).
    pub scaffold_m: f64,
    pub scaffold_towers: u32,
    /// Edge secured with a permanent life line, m.
    pub lifeline_m: f64,
    pub trench_m: f64,
    /// Trench type of the workbook's list (`1 x PE120`…).
    pub trench_kind: String,
    pub slab_m2: f64,
    /// Core drillings for cable passage.
    pub holes: u32,
    pub snowbar_m: f64,
    pub lifting: Lifting,

    // --- options ---
    pub structure_pricing: StructurePricing,
    pub ac_board: AcBoard,
    /// Premium stickers (× 5).
    pub premium_stickers: bool,
    /// « Accessories others » at 1 % of the panels instead of 0.5 % of panels + structure +
    /// inverters.
    pub accessories_one_pct: bool,
    /// Workforce (V) RCP line.
    pub rcp: bool,
    pub ac_electricians: u32,
    /// Panels laid per day and person (`None`: from the structure of the workbook).
    #[specta(optional)]
    pub dc_panels_per_day: Option<f64>,
    pub spare_panels: u32,

    // --- commercial (`None`: the workbook's value) ---
    #[specta(optional)]
    pub overhead_pct: Option<f64>,
    #[specta(optional)]
    pub margin_pct: Option<f64>,
    #[specta(optional)]
    pub vat_pct: Option<f64>,
    #[specta(optional)]
    pub min_margin_pct: Option<f64>,
    pub contingency_pct: f64,
    pub insurance: bool,
    pub insurance_prepayment_pct: f64,
    pub insurance_completion_pct: f64,
    pub insurance_defects_pct: f64,

    /// Catalog product of a design item: `module:<component id>`, `inverter:<component id>`,
    /// `optimizer:<component id>`, `battery:<component id>`, `structure:<component id>` → key.
    pub picks: BTreeMap<String, String>,
    /// Corrections by line id.
    pub lines: BTreeMap<String, LineOverride>,
    pub extras: Vec<ExtraLine>,

    // --- quick offer (PV fields typed in by hand, no 3-D layout) ---
    /// Target DC/AC ratio of the inverters chosen for a quick offer.
    pub quick_ratio: f64,
    /// Inverter brand of a quick offer, lower case (`None`: the cheapest of any brand).
    #[specta(optional)]
    pub quick_brand: Option<String>,
    /// Inverters chosen for a quick offer: (catalog key, count); empty: the cheapest set.
    pub quick_inverters: Vec<(String, u32)>,
    /// Battery of a quick offer, kWh (0: none).
    pub quick_battery_kwh: f64,
    /// Coupling of that battery (`None`: the cheaper of AC and DC).
    #[specta(optional)]
    pub quick_coupling: Option<BatteryCoupling>,
    /// Battery product chosen for a quick offer (catalog key; `None`: the cheapest that fits).
    #[specta(optional)]
    pub quick_battery: Option<String>,
}

impl Default for QuoteSettings {
    fn default() -> Self {
        Self {
            travel_min: 30.0,
            building_height_m: 10.0,
            pv_to_inverter_m: None,
            inverter_to_board_m: None,
            scaffold_m: 0.0,
            scaffold_towers: 0,
            lifeline_m: 0.0,
            trench_m: 0.0,
            trench_kind: "1 x PE120".to_owned(),
            slab_m2: 0.0,
            holes: 0,
            snowbar_m: 0.0,
            lifting: Lifting::None,
            structure_pricing: StructurePricing::Auto,
            ac_board: AcBoard::New,
            premium_stickers: false,
            accessories_one_pct: false,
            rcp: false,
            ac_electricians: 2,
            dc_panels_per_day: None,
            spare_panels: 0,
            overhead_pct: None,
            margin_pct: None,
            vat_pct: None,
            min_margin_pct: None,
            contingency_pct: 0.0,
            insurance: false,
            insurance_prepayment_pct: 0.673,
            insurance_completion_pct: 1.346,
            insurance_defects_pct: 0.4,
            picks: BTreeMap::new(),
            lines: BTreeMap::new(),
            extras: Vec::new(),
            quick_ratio: 1.2,
            quick_brand: None,
            quick_inverters: Vec::new(),
            quick_battery_kwh: 0.0,
            quick_coupling: None,
            quick_battery: None,
        }
    }
}

fn finite_non_negative(x: f64) -> bool {
    x.is_finite() && x >= 0.0
}

/// Checks the figures of a quote: no negative or non-finite value.
///
/// # Errors
/// [`keys::QUOTE_INVALID`] naming the first bad field.
pub fn validate_quote(q: &QuoteSettings) -> Result<(), CommandError> {
    let bad = |field: &str| Err(CommandError::new(keys::QUOTE_INVALID).with_text("field", field));
    let plain = [
        ("travelMin", q.travel_min),
        ("buildingHeightM", q.building_height_m),
        ("scaffoldM", q.scaffold_m),
        ("lifelineM", q.lifeline_m),
        ("trenchM", q.trench_m),
        ("slabM2", q.slab_m2),
        ("snowbarM", q.snowbar_m),
        ("contingencyPct", q.contingency_pct),
        ("insurancePrepaymentPct", q.insurance_prepayment_pct),
        ("insuranceCompletionPct", q.insurance_completion_pct),
        ("insuranceDefectsPct", q.insurance_defects_pct),
    ];
    for (field, v) in plain {
        if !finite_non_negative(v) {
            return bad(field);
        }
    }
    let optional = [
        ("pvToInverterM", q.pv_to_inverter_m),
        ("inverterToBoardM", q.inverter_to_board_m),
        ("dcPanelsPerDay", q.dc_panels_per_day),
        ("overheadPct", q.overhead_pct),
        ("marginPct", q.margin_pct),
        ("vatPct", q.vat_pct),
        ("minMarginPct", q.min_margin_pct),
    ];
    for (field, v) in optional {
        if v.is_some_and(|v| !finite_non_negative(v)) {
            return bad(field);
        }
    }
    if !(q.quick_ratio.is_finite() && (0.8..=2.0).contains(&q.quick_ratio)) {
        return bad("quickRatio");
    }
    if !(q.quick_battery_kwh.is_finite() && (0.0..=5000.0).contains(&q.quick_battery_kwh)) {
        return bad("quickBatteryKwh");
    }
    if q.quick_inverters.iter().any(|(_, n)| *n == 0 || *n > 200) {
        return bad("quickInverters");
    }
    if q.dc_panels_per_day == Some(0.0) {
        return bad("dcPanelsPerDay");
    }
    for o in q.lines.values() {
        for v in [o.quantity, o.unit_cost, o.overhead_pct, o.margin_pct] {
            if v.is_some_and(|v| !finite_non_negative(v)) {
                return bad("lines");
            }
        }
    }
    for e in &q.extras {
        // A credit line (negative unit cost) is allowed; quantities are not negative.
        if !finite_non_negative(e.quantity) || !e.unit_cost.is_finite() {
            return bad("extras");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_workbook_ones_and_valid() {
        let q = QuoteSettings::default();
        assert_eq!(q.travel_min, 30.0);
        assert_eq!(q.insurance_completion_pct, 1.346);
        assert!(validate_quote(&q).is_ok());
    }

    #[test]
    fn an_old_project_reads_the_defaults() {
        let q: QuoteSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(q, QuoteSettings::default());
        let q: QuoteSettings = serde_json::from_str(r#"{"travelMin": 45}"#).unwrap();
        assert_eq!(q.travel_min, 45.0);
        assert_eq!(q.ac_electricians, 2);
    }

    #[test]
    fn negative_figures_are_refused() {
        let q = QuoteSettings {
            trench_m: -1.0,
            ..QuoteSettings::default()
        };
        let e = validate_quote(&q).unwrap_err();
        assert_eq!(e.key, keys::QUOTE_INVALID);
        let mut q = QuoteSettings::default();
        q.lines.insert(
            "pv.0".into(),
            LineOverride {
                quantity: Some(f64::NAN),
                ..LineOverride::default()
            },
        );
        assert!(validate_quote(&q).is_err());
        let q = QuoteSettings {
            dc_panels_per_day: Some(0.0),
            ..QuoteSettings::default()
        };
        assert!(validate_quote(&q).is_err());
    }

    #[test]
    fn lifting_round_trips() {
        for l in [Lifting::None, Lifting::Drone, Lifting::Crane("AT4".into())] {
            let s = serde_json::to_string(&l).unwrap();
            assert_eq!(serde_json::from_str::<Lifting>(&s).unwrap(), l);
        }
    }
}
