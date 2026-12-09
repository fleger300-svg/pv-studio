//! The real pricing workbook, on a computer that has it: `PV_QUOTE_SHEETS` names a JSON dump
//! of its sheets (`{sheet: [[cell]]}`, cells as the front end sends them) and, optionally,
//! `PV_QUOTE_REFERENCE` the catalog energyswitCH reads from the same file. Skipped elsewhere:
//! prices never enter the repository.

use std::collections::BTreeMap;

use pv_quote::{Category, Sheets};

fn sheets() -> Option<Sheets> {
    let path = std::env::var("PV_QUOTE_SHEETS").ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

#[test]
fn reads_the_real_workbook_like_energyswitch() {
    let Some(sheets) = sheets() else {
        eprintln!("PV_QUOTE_SHEETS not set: skipped");
        return;
    };
    let (catalog, report) = pv_quote::workbook::read(&sheets, "pricing file.xlsm", "now").unwrap();
    eprintln!("{report:?}");
    assert!(catalog.products(Category::Modules).len() >= 3);
    assert!(catalog.products(Category::Inverters).len() >= 10);
    assert!(catalog.params.cranes.len() >= 2);
    assert!(!catalog.params.trenching.is_empty());
    let Some(reference) = std::env::var("PV_QUOTE_REFERENCE")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
    else {
        return;
    };
    // energyswitCH's catalog: {"items": {category: [{key, price, ...}]}, "params": {...}}.
    let r: serde_json::Value = serde_json::from_str(&reference).unwrap();
    let names: BTreeMap<&str, Category> = [
        ("modules", Category::Modules),
        ("fake_modules", Category::FakeModules),
        ("inverters", Category::Inverters),
        ("dc_cabinets", Category::DcCabinets),
        ("dc_cables", Category::DcCables),
        ("dc_connectors", Category::DcConnectors),
        ("ac_cables", Category::AcCables),
        ("rotary_switches", Category::RotarySwitches),
        ("smart_meters", Category::SmartMeters),
        ("comm_devices", Category::CommDevices),
        ("structures", Category::Structures),
        ("ballast", Category::Ballast),
        ("trays", Category::Trays),
        ("earth_cables", Category::EarthCables),
    ]
    .into_iter()
    .collect();
    let mut compared = 0;
    for (name, cat) in names {
        let theirs = r["items"][name].as_array().cloned().unwrap_or_default();
        let ours = catalog.products(cat);
        assert_eq!(ours.len(), theirs.len(), "{name}: product count");
        for t in &theirs {
            let key = t["key"].as_str().unwrap();
            let p = ours
                .iter()
                .find(|p| p.key == key)
                .unwrap_or_else(|| panic!("{name}: {key} missing"));
            let price = t["price"].as_f64().unwrap();
            // energyswitCH rounds prices to 4 decimals; the workbook (and we) do not.
            assert!(
                (p.price - price).abs() < 1e-4,
                "{name} {key}: {} vs {price}",
                p.price
            );
            for (field, ours) in [
                ("wp", p.wp),
                ("kw", p.kw),
                ("mm2", p.mm2),
                ("per_day", p.per_day),
                ("amps", p.amps),
            ] {
                if let Some(v) = t.get(field).and_then(serde_json::Value::as_f64) {
                    assert_eq!(ours, Some(v), "{name} {key} {field}");
                }
            }
            compared += 1;
        }
    }
    // Their BESS columns are fixed letters of another version: compare keys and prices only.
    for t in r["items"]["bess"].as_array().cloned().unwrap_or_default() {
        let key = t["key"].as_str().unwrap();
        let p = catalog.get(Category::Bess, key).unwrap();
        assert!((p.price - t["price"].as_f64().unwrap()).abs() < 1e-4);
        compared += 1;
    }
    let pr = &r["params"];
    let close = |a: f64, b: &serde_json::Value| {
        assert!((a - b.as_f64().unwrap()).abs() < 1e-9, "{a} vs {b}")
    };
    close(catalog.params.vat_pct, &pr["vat_pct"]);
    close(catalog.params.overhead_pct, &pr["overhead_pct"]);
    close(catalog.params.margin_pct, &pr["margin_pct"]);
    close(catalog.params.min_margin_pct, &pr["min_margin_pct"]);
    close(catalog.params.snowbar_chf_m, &pr["snowbar_a12_chf_m"]);
    close(catalog.params.lifeline_hook_chf, &pr["lifeline_hook"]);
    assert_eq!(
        catalog.params.cranes.len(),
        pr["cranes"].as_array().unwrap().len()
    );
    eprintln!("{compared} products identical to energyswitCH's reading");
}

/// The same quote computed by energyswitCH (`quote.compute` on the same workbook):
/// `PV_QUOTE_CROSSCHECK` names its result (`{keys, lines: {id: {cost, price}}, cost}`).
#[test]
fn computes_like_energyswitch() {
    let (Some(sheets), Some(theirs)) = (
        sheets(),
        std::env::var("PV_QUOTE_CROSSCHECK")
            .ok()
            .and_then(|p| std::fs::read_to_string(p).ok()),
    ) else {
        eprintln!("PV_QUOTE_CROSSCHECK not set: skipped");
        return;
    };
    let r: serde_json::Value = serde_json::from_str(&theirs).unwrap();
    let (catalog, _) = pv_quote::workbook::read(&sheets, "pricing file.xlsm", "now").unwrap();
    let key = |k: &str| Some(r["keys"][k].as_str().unwrap().to_owned());
    let item = |k: &str, q: f64| pv_quote::DesignItem {
        pick: k.into(),
        label: k.into(),
        quantity: q,
        key: key(k),
        picked: true,
    };
    let input = pv_quote::QuoteInput {
        modules: vec![item("module", 200.0)],
        structures: vec![item("structure", 200.0)],
        inverters: vec![item("inverter", 2.0)],
        ..pv_quote::QuoteInput::default()
    };
    // energyswitCH's default quote cranes with the first crane of the list.
    let settings = pv_model::QuoteSettings {
        lifting: pv_model::Lifting::Crane("Volvo 82 TM".into()),
        ..pv_model::QuoteSettings::default()
    };
    let q = pv_quote::compute(&input, &settings, &catalog);
    let ours = pv_quote::engine::by_id(&q);
    let map = [
        ("modules.0", "pv.module.0"),
        ("structures.0", "structure.0"),
        ("inverters.0", "inv.0"),
        ("dc.cable", "dc.cable"),
        ("dc.female", "dc.female"),
        ("dc.male", "dc.male"),
        ("ac.board", "ac.board"),
        ("earth.cables", "earth.cables"),
        ("earth.conn", "earth.conn"),
        ("comm.pv", "comm.pv"),
        ("acc.trunking", "acc.trunking"),
        ("acc.trunking_ac", "acc.trunking_ac"),
        ("acc.stickers", "acc.stickers"),
        ("acc.other", "acc.other"),
        ("log.transport", "log.transport"),
        ("log.crane", "log.crane"),
        ("log.waste", "log.waste"),
        ("wf.dc", "wf.dc"),
        ("wf.ac", "wf.ac"),
        ("wf.pm", "wf.pm"),
        ("wf.admin", "wf.admin"),
        ("perm.cif", "perm.cif"),
        ("perm.cdr", "perm.cdr"),
        ("perm.build", "perm.build"),
    ];
    let mut matched = 0.0;
    for (t, o) in map {
        let tl = &r["lines"][t];
        let ol = ours.get(o).unwrap_or_else(|| panic!("{o} missing"));
        let (tc, tp) = (tl["cost"].as_f64().unwrap(), tl["price"].as_f64().unwrap());
        assert!((ol.cost - tc).abs() < 0.01, "{o}: cost {} vs {tc}", ol.cost);
        assert!(
            (ol.price - tp).abs() < 0.5,
            "{o}: price {} vs {tp}",
            ol.price
        );
        matched += ol.cost;
    }
    // energyswitCH reads no cable section for the inverters of this workbook version (its
    // column letter is another version's): the AC cables are ours only.
    let ac = ours["ac.cables"].cost;
    eprintln!("AC cables (PV Studio only): {ac:.2}");
    assert!(
        (q.cost - matched - ac).abs() < 0.01,
        "lines outside the comparison: {}",
        q.cost - matched - ac
    );
    assert!((r["cost"].as_f64().unwrap() + ac - q.cost).abs() < 0.01);
}
