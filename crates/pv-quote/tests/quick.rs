//! Quick offer on a synthetic catalog (invented prices: no real price is committed).

use pv_model::quick::{QuickArray, QuickDesign};
use pv_model::{BatteryCoupling, Project};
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

/// The catalog with a hybrid inverter, a stackable DC battery (2–6 modules, with its BMS) and
/// an AC battery of another brand.
fn battery_catalog() -> Catalog {
    let mut c = catalog();
    c.items
        .get_mut(&Category::Inverters)
        .unwrap()
        .push(Product {
            hybrid: true,
            ..inverter("Volta H10 | 10kW hybrid", 10.0, 2000.0)
        });
    c.items.insert(
        Category::Bess,
        vec![
            Product {
                kwh: Some(5.0),
                coupling: "DC".into(),
                note: "2-6 modules per BMS".into(),
                ..product("Volta Cell5 | 5kWh", 1000.0)
            },
            Product {
                kwh: Some(10.0),
                coupling: "AC".into(),
                weight_kg: Some(100.0),
                ..product("Ampere Box10 | 10kWh", 3000.0)
            },
        ],
    );
    c.items.insert(
        Category::Bms,
        vec![product("Volta BMS Cell5 | tower", 500.0)],
    );
    c
}

#[test]
fn a_dc_battery_takes_a_hybrid_inverter_able_to_carry_it() {
    let cat = battery_catalog();
    let mut p = quick_project(&[18.0]);
    p.quote.quick_battery_kwh = 9.0;
    let qs = quick_sizing(&p, &cat).unwrap();
    // Volta Cell5: 2 modules (10 kWh, 5 kW at 0.5 C), 2 × 1000 + BMS 500 + INOBAT 2 × 5 × 11
    // = 2610 CHF, on the port of a 10 kW hybrid: H10 + V5 (3500 + 2400) = 8510 CHF. The AC
    // battery (3000 + 100 kg × 1.6 = 3160) on V10 + V5 (5400) costs 8560.
    let b = qs.battery.as_ref().expect("battery");
    assert_eq!(b.key, "Volta Cell5 | 5kWh");
    assert_eq!(b.packs, 2);
    assert!((b.kwh - 10.0).abs() < 1e-9);
    assert_eq!(b.coupling, BatteryCoupling::Dc);
    assert!((b.cost - 2610.0).abs() < 1e-6, "{}", b.cost);
    assert!(qs
        .chosen
        .iter()
        .any(|(k, _)| k == "Volta H10 | 10kW hybrid"));
    assert!((qs.options[0].cost - 8510.0).abs() < 1e-6);
    assert!(!qs.battery_picked);

    // AC asked for: the AC battery beside the plain inverters.
    p.quote.quick_coupling = Some(BatteryCoupling::Ac);
    let qs = quick_sizing(&p, &cat).unwrap();
    let b = qs.battery.as_ref().unwrap();
    assert_eq!(b.key, "Ampere Box10 | 10kWh");
    assert_eq!(b.coupling, BatteryCoupling::Ac);
    assert!(!qs.chosen.iter().any(|(k, _)| k.contains("H10")));

    // DC only, with the user's plain inverters: no battery fits.
    p.quote.quick_coupling = Some(BatteryCoupling::Dc);
    p.quote.quick_inverters = vec![("Volta V10 | 10kW".into(), 1), ("Volta V5 | 5kW".into(), 1)];
    assert!(quick_sizing(&p, &cat).unwrap().battery.is_none());
}

#[test]
fn the_quick_battery_is_quoted_with_its_bms_and_fee() {
    let cat = battery_catalog();
    let mut p = quick_project(&[18.0]);
    p.quote.quick_battery_kwh = 9.0;
    p.quote.quick_battery = Some("Volta Cell5 | 5kWh".into());
    let input = input_from_project(&p, &cat, &[], None);
    assert_eq!(input.batteries.len(), 1);
    assert_eq!(input.batteries[0].pick, "battery:quick");
    assert!((input.batteries[0].quantity - 2.0).abs() < 1e-9);
    assert!(input.batteries[0].picked);
    let quote = compute(&input, &p.quote, &cat);
    let bess = quote
        .sections
        .iter()
        .find(|s| s.key == "bess")
        .unwrap()
        .cost;
    assert!((bess - 2610.0).abs() < 1e-6, "{bess}");
}

#[test]
fn each_field_has_its_structure() {
    let cat = catalog();
    let mut c = cat.clone();
    c.items
        .get_mut(&Category::Structures)
        .unwrap()
        .push(Product {
            per_day: Some(25.0),
            ..product("K2 Pitched | hooks", 45.0)
        });
    let mut p = quick_project(&[12.0, 6.0]);
    p.quick.arrays[0].name = "Flat roof".into();
    p.quick.arrays[1].name = "Garage".into();
    p.quote
        .picks
        .insert("structure:quick".into(), "K2 Flat | ballasted".into());
    p.quote
        .picks
        .insert("structure:quick:1".into(), "K2 Pitched | hooks".into());
    let input = input_from_project(&p, &c, &[], None);
    let s: Vec<_> = input
        .structures
        .iter()
        .map(|s| (s.pick.as_str(), s.key.as_deref(), s.quantity))
        .collect();
    assert_eq!(
        s,
        vec![
            ("structure:quick:0", Some("K2 Flat | ballasted"), 24.0),
            ("structure:quick:1", Some("K2 Pitched | hooks"), 12.0),
        ]
    );
    assert_eq!(input.structures[0].label, "Flat roof");
    let quote = compute(&input, &p.quote, &c);
    assert!(
        quote
            .sections
            .iter()
            .find(|s| s.key == "structure")
            .unwrap()
            .cost
            > 0.0
    );
}
