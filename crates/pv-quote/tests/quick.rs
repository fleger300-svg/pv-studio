//! Quick offer on a synthetic catalog (invented prices: no real price is committed).

use pv_model::quick::{QuickArray, QuickDesign};
use pv_model::Project;
use pv_quote::{compute, input_from_project, quick_sizing, suggest, Catalog, Category, Product};

fn product(key: &str, price: f64) -> Product {
    Product {
        key: key.into(),
        oem: key.split_whitespace().next().unwrap_or("").into(),
        model: key.into(),
        price,
        ..Product::default()
    }
}

fn inverter(key: &str, kw: f64, price: f64) -> Product {
    Product {
        kw: Some(kw),
        ..product(key, price)
    }
}

fn catalog() -> Catalog {
    let mut c = Catalog::default();
    c.items.insert(
        Category::Modules,
        vec![
            Product {
                wp: Some(450.0),
                ..product("ACME M450 | 450Wp", 108.0)
            },
            // Cheaper per Wp: 0.22 CHF/Wp against 0.24.
            Product {
                wp: Some(500.0),
                ..product("ACME M500 | 500Wp", 110.0)
            },
        ],
    );
    c.items.insert(
        Category::Inverters,
        vec![
            inverter("Volta V10 | 10kW", 10.0, 1500.0),
            inverter("Volta V20 | 20kW", 20.0, 2200.0),
            inverter("Volta V5 | 5kW", 5.0, 900.0),
            inverter("Ampere A25 | 25kW", 25.0, 3900.0),
        ],
    );
    c.items.insert(
        Category::Structures,
        vec![Product {
            per_day: Some(40.0),
            ..product("K2 Flat | ballasted", 60.0)
        }],
    );
    c
}

fn quick_project(kwp: &[f64]) -> Project {
    let mut p = Project::empty("Quick");
    p.quick = QuickDesign {
        arrays: kwp
            .iter()
            .map(|&k| QuickArray {
                name: "F".into(),
                peak_kw: k,
                tilt_deg: 15.0,
                azimuth_deg: 180.0,
                free_standing: true,
            })
            .collect(),
        ..QuickDesign::default()
    };
    p
}

#[test]
fn inverters_are_the_cheapest_set_around_the_ratio() {
    let cat = catalog();
    // 24 kWp at 1.2: target 20 kW AC, accepted 17.78 … 25.26 kW.
    let sets = suggest(&cat, 24.0, 1.2, None);
    assert_eq!(sets.len(), 2, "one set per brand");
    let volta = &sets[0];
    assert_eq!(volta.brand, "volta");
    // 1 × 20 kW: 2200 + 1500 = 3700 CHF (2 × 10 kW: 6000; 20 + 5: 6100).
    assert_eq!(volta.inverters, vec![("Volta V20 | 20kW".to_owned(), 1)]);
    assert!((volta.ac_kw - 20.0).abs() < 1e-9);
    assert!((volta.cost - 3700.0).abs() < 1e-9);
    // Ampere: 1 × 25 kW, within the upper bound.
    assert_eq!(sets[1].inverters, vec![("Ampere A25 | 25kW".to_owned(), 1)]);
    // A brand asked for: that brand only.
    let only = suggest(&cat, 24.0, 1.2, Some("ampere"));
    assert_eq!(only.len(), 1);
    assert_eq!(only[0].brand, "ampere");
}

#[test]
fn two_models_when_one_does_not_fit() {
    let cat = catalog();
    // 30 kWp at 1.2: target 25 kW, accepted 22.2 … 31.6 kW. Volta: 20 + 5 = 25 kW
    // (3700 + 2400 = 6100) beats 3 × 10 kW (7500) and 20 + 10 (6700).
    let sets = suggest(&cat, 30.0, 1.2, Some("volta"));
    assert_eq!(
        sets[0].inverters,
        vec![
            ("Volta V20 | 20kW".to_owned(), 1),
            ("Volta V5 | 5kW".to_owned(), 1)
        ]
    );
    assert!((sets[0].ac_kw - 25.0).abs() < 1e-9);
}

#[test]
fn modules_are_counted_from_the_typed_power() {
    let cat = catalog();
    let p = quick_project(&[12.2, 6.1]);
    let qs = quick_sizing(&p, &cat).expect("quick offer");
    // Cheapest per Wp: the 500 Wp module. 12.2 kWp → 24, 6.1 kWp → 12.
    assert_eq!(qs.module.as_deref(), Some("ACME M500 | 500Wp"));
    assert_eq!(qs.per_field, vec![24, 12]);
    assert_eq!(qs.modules, 36);
    assert!((qs.kwp - 18.0).abs() < 1e-9);
    // 18 kWp at 1.2: target 15 kW, accepted 13.3 … 18.9 kW (20 kW is out). Volta 10 + 5 kW:
    // 1500 + 900 + 2 × 1500 = 5400 CHF, against 3 × 5 kW: 7200 CHF.
    assert_eq!(
        qs.chosen,
        vec![
            ("Volta V10 | 10kW".to_owned(), 1),
            ("Volta V5 | 5kW".to_owned(), 1)
        ]
    );
    assert!((qs.ac_kw - 15.0).abs() < 1e-9);
    assert!(!qs.picked);
}

#[test]
fn the_quote_prices_the_quick_design() {
    let cat = catalog();
    let mut p = quick_project(&[18.0]);
    p.quote
        .picks
        .insert("structure:quick".into(), "K2 Flat | ballasted".into());
    let input = input_from_project(&p, &cat, &[], None);
    assert_eq!(input.modules.len(), 1);
    assert!((input.modules[0].quantity - 36.0).abs() < 1e-9);
    assert_eq!(
        input.structures[0].key.as_deref(),
        Some("K2 Flat | ballasted")
    );
    assert_eq!(input.inverters.len(), 2);
    let quote = compute(&input, &p.quote, &cat);
    let section = |k: &str| quote.sections.iter().find(|s| s.key == k).unwrap().cost;
    assert!((section("pv") - 36.0 * 110.0).abs() < 1e-6);
    assert!(section("inverters") > 0.0);
    assert!(section("structure") > 0.0);
    assert!(!quote
        .warnings
        .iter()
        .any(|w| w.code.starts_with("quote.unmatched")));
}

#[test]
fn the_users_inverters_win_and_a_laid_out_project_is_not_quick() {
    let cat = catalog();
    let mut p = quick_project(&[18.0]);
    p.quote.quick_inverters = vec![("Ampere A25 | 25kW".into(), 1)];
    let qs = quick_sizing(&p, &cat).unwrap();
    assert!(qs.picked);
    assert_eq!(qs.chosen, vec![("Ampere A25 | 25kW".to_owned(), 1)]);
    // A key no longer in the catalog: back to the cheapest.
    p.quote.quick_inverters = vec![("Gone | 9kW".into(), 1)];
    assert!(!quick_sizing(&p, &cat).unwrap().picked);
    // No field typed in: not a quick offer.
    assert!(quick_sizing(&quick_project(&[]), &cat).is_none());
}
