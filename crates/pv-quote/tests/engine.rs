//! The quote engine on a synthetic catalog (invented prices: no real price is committed).
//! Figures checked by hand against the workbook's formulas (Pricing sheet, V4).

use pv_model::{Lifting, LineOverride, QuoteSettings, StructurePricing};
use pv_quote::catalog::{Crane, NamedPrice};
use pv_quote::engine::by_id;
use pv_quote::{compute, Catalog, Category, DesignItem, InverterUse, Params, Product, QuoteInput};

fn product(key: &str, price: f64) -> Product {
    Product {
        key: key.into(),
        oem: key.split_whitespace().next().unwrap_or("").into(),
        model: key.into(),
        price,
        ..Product::default()
    }
}

fn catalog() -> Catalog {
    let mut c = Catalog {
        source: "test.xlsm".into(),
        params: Params {
            towers: vec![
                NamedPrice {
                    name: "Tower 12m".into(),
                    price: 1000.0,
                    height_m: Some(12.0),
                },
                NamedPrice {
                    name: "Tower 25m".into(),
                    price: 3000.0,
                    height_m: Some(25.0),
                },
            ],
            trenching: vec![NamedPrice {
                name: "1 x PE120".into(),
                price: 110.0,
                height_m: None,
            }],
            cranes: vec![Crane {
                name: "Crane A".into(),
                travel: 300.0,
                hours: vec![100.0, 200.0, 300.0, 400.0, 500.0, 600.0, 700.0, 800.0],
            }],
            breakers: vec![
                16.0, 20.0, 25.0, 32.0, 40.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0,
            ],
            ..Params::default()
        },
        ..Catalog::default()
    };
    c.items.insert(
        Category::Modules,
        vec![Product {
            wp: Some(450.0),
            width_mm: Some(1134.0),
            area_m2: Some(2.0),
            ..product("ACME M450 | 450Wp", 100.0)
        }],
    );
    c.items.insert(
        Category::Structures,
        vec![Product {
            per_day: Some(6.0),
            ..product("K2 - Tiled roof - SingleHook 3S", 50.0)
        }],
    );
    c.items.insert(
        Category::Inverters,
        vec![Product {
            kw: Some(50.0),
            cable: "5G16".into(),
            ..product("Inv X50 | 50kW", 2000.0)
        }],
    );
    c.items.insert(
        Category::DcCables,
        vec![
            Product {
                mm2: Some(4.0),
                ..product("KBE DB+ 4 | 4 mm2", 0.8)
            },
            Product {
                mm2: Some(6.0),
                ..product("KBE DB+ 6 | 6 mm2", 1.0)
            },
        ],
    );
    c.items.insert(
        Category::DcConnectors,
        vec![
            Product {
                mm2: Some(6.0),
                ..product("St MC4 FEMALE - 4-6 mm2", 1.0)
            },
            Product {
                mm2: Some(6.0),
                ..product("St MC4 MALE - 4-6 mm2", 1.2)
            },
        ],
    );
    c.items.insert(
        Category::DcCabinets,
        vec![
            Product {
                note: "1 MPP, 2IN/MPP".into(),
                ..product("Box 1MPP", 150.0)
            },
            Product {
                note: "2 MPP, 2IN/MPP".into(),
                ..product("Box 2MPP", 250.0)
            },
        ],
    );
    c.items.insert(
        Category::AcCables,
        vec![Product {
            section: "5G16".into(),
            ..product("Cab 5G16", 10.0)
        }],
    );
    c.items.insert(
        Category::SmartMeters,
        vec![
            Product {
                amps: Some(100.0),
                ..product("Inv Meter 100A", 100.0)
            },
            Product {
                amps: Some(250.0),
                ..product("Inv Meter 250A", 150.0)
            },
        ],
    );
    c
}

fn item(pick: &str, key: &str, q: f64) -> DesignItem {
    DesignItem {
        pick: pick.into(),
        label: key.into(),
        quantity: q,
        key: Some(key.into()),
        picked: false,
    }
}

/// 200 modules of 450 Wp (90 kWp), 2 inverters of 50 kW, no wiring yet.
fn input() -> QuoteInput {
    QuoteInput {
        modules: vec![item("module:a", "ACME M450 | 450Wp", 200.0)],
        structures: vec![item(
            "structure:s",
            "K2 - Tiled roof - SingleHook 3S",
            200.0,
        )],
        inverters: vec![item("inverter:i", "Inv X50 | 50kW", 2.0)],
        ..QuoteInput::default()
    }
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

#[test]
fn every_line_follows_the_sheet() {
    let q = compute(&input(), &QuoteSettings::default(), &catalog());
    let l = by_id(&q);
    // Panels: 200 × 100 = 20'000; K = 16 %, M = 15 % of G + K; N rounded.
    let pv = l["pv.module.0"];
    near(pv.cost, 20_000.0);
    near(pv.overhead, 3_200.0);
    near(pv.margin, 3_480.0);
    near(pv.price, 26_680.0);
    near(q.kwp, 90.0);
    near(q.ac_kw, 100.0);
    // Structure per panel (no bill of materials).
    near(l["structure.0"].cost, 10_000.0);
    // DC estimate E50: 200 × 1.134 + 2 × 14 × √(2 × 200 × 2) / 2 + 2 × 14 × 50 → 2'023 m.
    let dc = l["dc.cable"];
    near(dc.quantity, 2023.0);
    near(dc.unit_cost, 1.0);
    // Connectors: 3 per string, 14 strings.
    near(l["dc.female"].quantity, 42.0);
    near(l["dc.male"].unit_cost, 1.2);
    // AC board: 100 kW × 1.1 / (√3 × 400) = 158.8 A → 160 A × 40 CHF.
    near(l["ac.board"].quantity, 160.0);
    near(l["ac.board"].cost, 6_400.0);
    // AC cables: 2 × 5G16 at 10 CHF/m, 20 m.
    near(l["ac.cables"].cost, 400.0);
    // Earthing 1 + 0.5 per panel.
    near(l["earth.cables"].cost, 200.0);
    near(l["earth.conn"].cost, 100.0);
    // Power sensor of the inverters' brand, sized on 100 kW → 144 A: the 250 A one.
    assert_eq!(l["comm.pv"].product.as_deref(), Some("Inv Meter 250A"));
    // Stickers: 14 strings × 10 + 2 inverters × 5.
    near(l["acc.stickers"].cost, 150.0);
    // Accessories others: 0.5 % of panels + structure + inverters = 0.5 % × 34'000.
    near(l["acc.other"].cost, 170.0);
    // Transport: 1 truck; waste 3 CHF per panel.
    near(l["log.transport"].cost, 700.0);
    near(l["log.waste"].cost, 600.0);
    // DC workforce: 200 / (6 × 0.875) = 38.1 → 39 person-days × 500.
    near(l["wf.dc"].quantity, 39.0);
    near(l["wf.dc"].cost, 19_500.0);
    // AC workforce: 2 inverters < 75 kW = 2 team-days, + travel 2 × 0.5 h / 8 h → 2.25 → 2.3;
    // cable pulling 20 m: MROUND(1.1 × e^(−0.04) × 2, 0.5) = 2 days × 2 electricians.
    near(l["wf.ac"].cost, 2.3 * 2.0 * 600.0 + 2.0 * 2.0 * 600.0);
    // PM 90 kWp × 35; admin 700; CIF and CDR 500 each (< 130 kW); building permit 300.
    near(l["wf.pm"].cost, 3_150.0);
    near(l["wf.admin"].cost, 700.0);
    near(l["perm.cif"].cost, 500.0);
    near(l["perm.build"].cost, 300.0);
    // No wiring: DC boxes by power share, 7 strings per inverter on 4 trackers × 2.
    let bx = l["dc.box.0"];
    assert_eq!(bx.product.as_deref(), Some("Box 2MPP"));
    near(bx.quantity, 2.0);
    // Totals.
    let cost: f64 = q.lines.iter().map(|l| l.cost).sum();
    near(q.cost, cost);
    near(q.vat, q.price * 0.081);
    near(q.total, q.price + q.vat);
    assert!(q.gross_margin_pct > 20.0 && q.gross_margin_pct < 30.0);
    assert!(q.warnings.is_empty(), "{:?}", q.warnings);
}

#[test]
fn the_design_wins_over_the_estimates() {
    let mut inp = input();
    inp.strings = 12;
    inp.dc_cable_m = vec![(6.0, 1500.4)];
    inp.ac_cable_m = vec![(5, 16.0, 35.0)];
    inp.inverter_units = vec![
        InverterUse {
            pick: "inverter:i".into(),
            name: "WR1".into(),
            kw: 50.0,
            strings: 6,
            trackers_used: 3,
            max_strings_per_tracker: 2,
            spd_type1: false,
        },
        InverterUse {
            pick: "inverter:i".into(),
            name: "WR2".into(),
            kw: 50.0,
            strings: 6,
            trackers_used: 3,
            max_strings_per_tracker: 2,
            spd_type1: true,
        },
    ];
    let q = compute(&inp, &QuoteSettings::default(), &catalog());
    let l = by_id(&q);
    near(l["dc.cable.6"].quantity, 1501.0);
    near(l["dc.female"].quantity, 36.0);
    near(l["ac.cable.5G16"].cost, 350.0);
    // 3 trackers × 2 strings: one 1-MPP box (150) × 3 = 450 or two 2-MPP boxes = 500.
    assert_eq!(l["dc.box.0"].product.as_deref(), Some("Box 1MPP"));
    near(l["dc.box.0"].quantity, 3.0);
    near(l["dc.box.1"].cost, 0.0);
}

#[test]
fn the_bill_of_materials_prices_the_structure_when_complete() {
    let mut inp = input();
    inp.structure_bom_chf = Some(12_345.0);
    let q = compute(&inp, &QuoteSettings::default(), &catalog());
    near(by_id(&q)["structure.bom"].cost, 12_345.0);
    // Some article without a price: the per-panel estimate, unless the user asks for the BOM.
    inp.structure_bom_unpriced = 3;
    let q = compute(&inp, &QuoteSettings::default(), &catalog());
    assert!(by_id(&q).contains_key("structure.0"));
    let s = QuoteSettings {
        structure_pricing: StructurePricing::Bom,
        ..QuoteSettings::default()
    };
    let q = compute(&inp, &s, &catalog());
    assert!(by_id(&q).contains_key("structure.bom"));
    assert!(q.warnings.iter().any(|w| w.code == "quote.bomUnpriced"));
}

#[test]
fn corrections_and_hidden_lines() {
    let mut s = QuoteSettings::default();
    s.lines.insert(
        "pv.module.0".into(),
        LineOverride {
            unit_cost: Some(90.0),
            margin_pct: Some(10.0),
            ..LineOverride::default()
        },
    );
    s.lines.insert(
        "log.waste".into(),
        LineOverride {
            hidden: true,
            ..LineOverride::default()
        },
    );
    s.lines.insert(
        "earth.rod".into(),
        LineOverride {
            quantity: Some(1.0),
            unit_cost: Some(1200.0),
            ..LineOverride::default()
        },
    );
    let base = compute(&input(), &QuoteSettings::default(), &catalog());
    let q = compute(&input(), &s, &catalog());
    let l = by_id(&q);
    let pv = l["pv.module.0"];
    assert!(pv.corrected);
    near(pv.cost, 18_000.0);
    near(pv.auto_unit_cost, 100.0);
    near(pv.price, (18_000.0f64 * 1.16 * 1.10 + 0.5).floor());
    assert!(l["log.waste"].hidden);
    near(l["earth.rod"].cost, 1200.0);
    let waste = by_id(&base)["log.waste"].cost;
    // The panels' 2'000 less also lowers « accessories others » (0.5 %) by 10.
    near(q.cost, base.cost - 2_000.0 - 10.0 - waste + 1200.0);
}

#[test]
fn options_of_the_workbook() {
    let s = QuoteSettings {
        scaffold_m: 40.0,
        scaffold_towers: 1,
        building_height_m: 14.0,
        trench_m: 10.0,
        slab_m2: 4.0,
        holes: 2,
        lifting: Lifting::Crane("Crane A".into()),
        insurance: true,
        contingency_pct: 5.0,
        premium_stickers: true,
        ..QuoteSettings::default()
    };
    let q = compute(&input(), &s, &catalog());
    let l = by_id(&q);
    // 40 m × 70 + one 25 m tower (building 14 m).
    near(l["safety.scaffold"].cost, 40.0 * 70.0 + 3000.0);
    near(l["civil.trench"].cost, 1_100.0);
    near(l["civil.slab"].cost, 920.0);
    near(l["civil.holes"].cost, 640.0);
    // 200 panels / 180 per hour → 2 h: travel 300 + 2 h rate 200.
    near(l["log.crane"].cost, 500.0);
    near(l["acc.stickers"].cost, 750.0);
    // Contingency and insurance: no overhead nor margin, on the lines above.
    let cont = l["cont.cont"];
    near(cont.overhead + cont.margin, 0.0);
    let pre = l["cont.pre"];
    let above: f64 = q
        .lines
        .iter()
        .filter(|x| x.section != "contingency")
        .map(|x| x.price)
        .sum();
    near(pre.cost, above * 0.00673);
}

#[test]
fn drone_lifting() {
    let s = QuoteSettings {
        lifting: Lifting::Drone,
        ..QuoteSettings::default()
    };
    let mut inp = input();
    inp.modules[0].quantity = 9000.0;
    let q = compute(&inp, &s, &catalog());
    let d = by_id(&q)["log.drone"];
    // 9000 / 200 = 45 h → 5.625 d → 6 half-days rounded up = 6 d, > 5 d: −10 %.
    near(d.quantity, 6.0);
    near(d.unit_cost, 1530.0);
}

#[test]
fn unknown_products_are_reported() {
    let mut inp = input();
    inp.modules[0].key = None;
    inp.inverters[0].key = Some("gone".into());
    let q = compute(&inp, &QuoteSettings::default(), &catalog());
    let codes: Vec<&str> = q.warnings.iter().map(|w| w.code.as_str()).collect();
    assert!(codes.contains(&"quote.unmatched.module"));
    assert!(codes.contains(&"quote.unmatched.inverter"));
}

#[test]
fn low_margin_is_flagged() {
    let s = QuoteSettings {
        overhead_pct: Some(0.0),
        margin_pct: Some(5.0),
        ..QuoteSettings::default()
    };
    let q = compute(&input(), &s, &catalog());
    assert!(q.warnings.iter().any(|w| w.code == "quote.lowMargin"));
}
