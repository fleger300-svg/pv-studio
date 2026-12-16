//! M1: DC design on project A roof 1 (LONGi LR7-54HVH-490M) with a Huawei SUN2000-30KTL-M3
//! (4 trackers × 2 inputs, 1100 V, MPP 200–1000 V, Isc 40 A per tracker): string limits,
//! automatic stringing, checks, and undo through the `SetWiring` command.

#![allow(dead_code)]

mod common;

use common::*;
use pv_electrical::{auto::auto_string, check, module_voltages, string_limits, Severity};
use pv_model::component::ComponentSnapshot;
use pv_model::{
    Command, ComponentSpec, InverterId, InverterUnit, Project, PvString, StringId, Wiring,
    WiringSettings,
};

fn with_inverter() -> (Project, pv_model::component::InverterSpec) {
    let mut p = ref_a_roof1();
    let inv = pv_library::catalog::components()
        .unwrap()
        .into_iter()
        .find(|c| c.model == "SUN2000-30KTL-M3")
        .expect("catalogue inverter");
    let ComponentSpec::Inverter(spec) = inv.spec.clone() else {
        panic!("inverter")
    };
    let id = inv.id;
    Command::AdoptComponents {
        snapshots: vec![ComponentSnapshot {
            component: inv,
            price: None,
        }],
    }
    .apply(&mut p)
    .unwrap();
    let wiring = Wiring {
        inverters: vec![InverterUnit {
            id: InverterId::new(),
            name: "WR1".into(),
            component: id,
            position: None,
            ac_length_m: None,
        }],
        strings: vec![],
        settings: WiringSettings::default(),
        cabling: pv_model::CablingSettings::default(),
        nibt: pv_model::NibtSettings::default(),
        routes: Vec::new(),
    };
    Command::SetWiring {
        wiring: Box::new(wiring),
    }
    .apply(&mut p)
    .unwrap();
    (p, *spec)
}

fn lr7() -> pv_model::component::ModuleElectrical {
    let ComponentSpec::Module(m) = pv_model::component::presets::lr7_54hvh_490m().spec else {
        panic!()
    };
    m.electrical.unwrap()
}

#[test]
fn string_limits_follow_the_temperature_model() {
    let (_, spec) = with_inverter();
    let e = lr7();
    let s = WiringSettings::default();
    let v = module_voltages(&e, &s);
    // Voc(−10 °C) = 40.52 · (1 + 0.002 · 35) = 43.356 V.
    assert!((v.voc_cold - 43.3564).abs() < 1e-3, "{}", v.voc_cold);
    // Vmpp(70 °C) = 33.51 · (1 − 0.0031 · 45) = 28.835 V.
    assert!((v.vmpp_hot - 28.8354).abs() < 1e-3, "{}", v.vmpp_hot);
    // 1100 V / 43.356 V = 25.4 → 25; 200 V / 28.835 V = 6.9 → 7.
    assert_eq!(string_limits(&e, &spec, &s), Some((7, 25)));
}

#[test]
fn automatic_stringing_passes_its_own_checks() {
    let (mut p, _) = with_inverter();
    let before = p.clone();
    let wiring = auto_string(&p);
    assert!(!wiring.strings.is_empty());
    let cmd = Command::SetWiring {
        wiring: Box::new(wiring),
    };
    let undo = cmd.inverse(&p);
    let changes = cmd.apply(&mut p).unwrap();
    assert!(changes.wiring);

    let r = check(&p);
    assert!(
        r.worst.is_none_or(|w| w < Severity::Error),
        "{:#?}",
        r.inverters[0]
            .trackers
            .iter()
            .map(|t| &t.issues)
            .collect::<Vec<_>>()
    );
    let inv = &r.inverters[0];
    for t in &inv.trackers {
        let lengths: std::collections::BTreeSet<u32> =
            t.strings.iter().map(|s| s.modules).collect();
        assert!(lengths.len() <= 1, "equal strings per tracker");
        assert!(t.strings.len() <= 2);
        assert!(t.issues.iter().all(|i| i.severity < Severity::Error));
        for s in &t.strings {
            assert!((7..=25).contains(&s.modules));
            assert!(s.voc_cold_v <= 1100.0);
        }
    }
    let assigned: u32 = inv
        .trackers
        .iter()
        .flat_map(|t| &t.strings)
        .map(|s| s.modules)
        .sum();
    assert_eq!(assigned + r.unassigned_modules, r.active_modules);
    // 35 modules: two strings, 18 and 17, on two trackers (as PV*SOL would).
    assert_eq!(r.unassigned_modules, 0);
    let mut lengths: Vec<u32> = inv
        .trackers
        .iter()
        .flat_map(|t| &t.strings)
        .map(|s| s.modules)
        .collect();
    lengths.sort_unstable();
    assert_eq!(lengths, vec![17, 18]);
    println!(
        "{} modules: {} assigned, DC/AC {:.1} %, strings {:?}",
        r.active_modules,
        assigned,
        inv.dc_ac_ratio * 100.0,
        inv.trackers
            .iter()
            .map(|t| t.strings.iter().map(|s| s.modules).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    );

    undo.apply(&mut p).unwrap();
    assert_eq!(p, before);
}

#[test]
fn a_too_long_string_is_an_error() {
    let (mut p, _) = with_inverter();
    let inverter = p.wiring.inverters[0].id;
    // 26 modules in a row → Voc(−10 °C) = 1127 V > 1100 V.
    let modules: Vec<pv_model::ModuleRef> = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active)
        .take(26)
        .map(|m| pv_model::ModuleRef {
            array: m.array_id,
            row: m.row,
            col: m.col,
        })
        .collect();
    assert_eq!(modules.len(), 26);
    let mut w = p.wiring.clone();
    w.strings.push(PvString {
        id: StringId::new(),
        inverter,
        tracker: 0,
        modules,
        locked: false,
        optimizer: None,
        optimized: Vec::new(),
        optimizer_parallel: None,
    });
    Command::SetWiring {
        wiring: Box::new(w),
    }
    .apply(&mut p)
    .unwrap();
    let r = check(&p);
    let t = &r.inverters[0].trackers[0];
    assert!(
        t.issues.iter().any(|i| i.key == "wiring.issues.maxVoltage"),
        "{:?}",
        t.issues
    );
    assert_eq!(r.worst, Some(Severity::Error));
    // String plan table: 26 × 40.52 V = 1053.5 V; × 1.15 = 1211.5 V.
    let s = &t.strings[0];
    assert!((s.voc_stc_v - 1053.52).abs() < 1e-6 && (s.voc_plan_v - 1211.548).abs() < 1e-6);
}

#[test]
fn invalid_wiring_is_refused() {
    let (mut p, _) = with_inverter();
    let mut w = p.wiring.clone();
    w.strings.push(PvString {
        id: StringId::new(),
        inverter: w.inverters[0].id,
        tracker: 9,
        modules: vec![pv_model::ModuleRef {
            array: p.arrays[0].id,
            row: 0,
            col: 0,
        }],
        locked: false,
        optimizer: None,
        optimized: Vec::new(),
        optimizer_parallel: None,
    });
    let before = p.clone();
    assert!(Command::SetWiring {
        wiring: Box::new(w)
    }
    .apply(&mut p)
    .is_err());
    assert_eq!(p, before);
}

/// A string of `n` modules on tracker 0, every module carrying the catalogue optimizer `model`.
fn optimized_string(p: &mut Project, n: usize, model: &str) -> Vec<String> {
    let opt = pv_library::catalog::components()
        .unwrap()
        .into_iter()
        .find(|c| c.model == model)
        .expect("catalogue optimizer");
    let id = opt.id;
    Command::AdoptComponents {
        snapshots: vec![ComponentSnapshot {
            component: opt,
            price: None,
        }],
    }
    .apply(p)
    .unwrap();
    let inverter = p.wiring.inverters[0].id;
    let modules: Vec<pv_model::ModuleRef> = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active)
        .take(n)
        .map(|m| pv_model::ModuleRef {
            array: m.array_id,
            row: m.row,
            col: m.col,
        })
        .collect();
    let mut w = p.wiring.clone();
    w.strings = vec![PvString {
        id: StringId::new(),
        inverter,
        tracker: 0,
        optimized: (0..modules.len() as u32).collect(),
        optimizer_parallel: None,
        modules,
        locked: false,
        optimizer: Some(id),
    }];
    Command::SetWiring {
        wiring: Box::new(w),
    }
    .apply(p)
    .unwrap();
    check(p).inverters[0].trackers[0].strings[0]
        .issues
        .iter()
        .map(|i| i.key.trim_start_matches("wiring.issues.").to_owned())
        .collect()
}

#[test]
fn optimised_strings_follow_the_optimizer_data_sheet() {
    // MERC-1300W-P on a SUN2000-30KTL-M3: the printed rule « SUN2000-30~40KTL-M3 » allows
    // 8 to 25 optimizers and 20 000 W per string.
    let (mut p, _) = with_inverter();
    assert_eq!(
        optimized_string(&mut p, 18, "MERC-1300W-P"),
        Vec::<String>::new()
    );
    assert_eq!(
        optimized_string(&mut p, 26, "MERC-1300W-P"),
        vec!["optimizerCount"]
    );
    // SUN2000-600W-P (rule « SUN2000-30K/36K/40K-M3 »: 12 000 W per string; input 14.5 A
    // under the module's 15.33 A).
    let issues = optimized_string(&mut p, 26, "SUN2000-600W-P");
    assert!(
        issues.contains(&"optimizerStringPower".to_owned()),
        "{issues:?}"
    );
    assert!(issues.contains(&"optimizerIsc".to_owned()), "{issues:?}");
    // A 450 W optimizer under a 490 W module.
    let issues = optimized_string(&mut p, 18, "SUN2000-450W-P");
    assert!(issues.contains(&"optimizerPower".to_owned()), "{issues:?}");
}

#[test]
fn a_painted_string_takes_its_modules_from_the_others() {
    let (mut p, _) = with_inverter();
    let wiring = auto_string(&p);
    Command::SetWiring {
        wiring: Box::new(wiring),
    }
    .apply(&mut p)
    .unwrap();
    let inverter = p.wiring.inverters[0].id;
    // The last 9 active modules, picked backwards, on tracker 3.
    let ids: Vec<u32> = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active)
        .map(|m| m.id.0)
        .collect();
    let picked: Vec<u32> = ids
        .iter()
        .rev()
        .take(9)
        .copied()
        .chain([ids[ids.len() - 1]])
        .collect();
    let wiring = pv_electrical::paint::paint_string(&p, inverter, 2, &picked, true).unwrap();
    Command::SetWiring {
        wiring: Box::new(wiring),
    }
    .apply(&mut p)
    .unwrap();
    let painted = p.wiring.strings.last().unwrap();
    assert!(painted.locked);
    assert_eq!(painted.tracker, 2);
    assert_eq!(painted.modules.len(), 9, "the repeat is skipped");
    let first = p.modules.iter().find(|m| m.id.0 == picked[0]).unwrap();
    assert_eq!(
        (painted.modules[0].row, painted.modules[0].col),
        (first.row, first.col)
    );
    let r = check(&p);
    assert_eq!(
        r.unassigned_modules, 0,
        "every module is still in exactly one string"
    );
    assert!(pv_electrical::paint::paint_string(&p, inverter, 0, &[u32::MAX], false).is_err());
}

#[test]
fn proposed_inverters_pass_their_own_checks() {
    use pv_electrical::propose::{propose, Candidate};
    let (p, _) = with_inverter();
    let candidates: Vec<Candidate> = pv_library::catalog::components()
        .unwrap()
        .into_iter()
        .filter(|c| matches!(c.spec, ComponentSpec::Inverter(_)))
        .map(|c| Candidate {
            // A made-up price on one model only: it must come first.
            price_chf: (c.model == "SUN2000-15KTL-M5").then_some(2000.0),
            snapshot: ComponentSnapshot {
                component: c,
                price: None,
            },
        })
        .collect();
    let r = propose(&p, &candidates, 1.2, 3);
    println!("{r:#?}");
    assert!((r.dc_power_wp - 35.0 * 490.0).abs() < 1.0);
    assert_eq!(r.proposals.len(), 3);
    let brands: std::collections::BTreeSet<String> = r
        .proposals
        .iter()
        .map(|x| x.manufacturer.to_lowercase())
        .collect();
    assert_eq!(brands.len(), 3, "one proposal per brand");
    for x in &r.proposals {
        assert!((0.9..=1.6).contains(&x.dc_ac_ratio), "{x:?}");
        assert!(x.strings > 0);
    }
    if let Some(first) = r.proposals.first() {
        if candidates.iter().any(|c| c.price_chf.is_some()) && first.cost_chf.is_some() {
            assert_eq!(first.model, "SUN2000-15KTL-M5");
        }
    }
}

/// Two strings of `n` modules on tracker 0 of the SUN2000-30KTL-M3 (Isc 40 A per tracker), the
/// module made bifacial (`bifaciality`) and its face tilted `tilt_deg`: the tracker's
/// short-circuit current and its short-circuit issue keys.
fn tracker_with(bifaciality: Option<f64>, tilt_deg: f64, n: usize) -> (f64, Vec<String>) {
    let (mut p, _) = with_inverter();
    let module = p.arrays[0].module.expect("module");
    for s in &mut p.components {
        if s.component.id == module {
            if let ComponentSpec::Module(m) = &mut s.component.spec {
                m.electrical.as_mut().expect("electrical").bifaciality = bifaciality;
            }
        }
    }
    p.roof_faces[0].tilt_deg = tilt_deg;
    let inverter = p.wiring.inverters[0].id;
    let refs: Vec<pv_model::ModuleRef> = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active && m.array_id == p.arrays[0].id)
        .take(2 * n)
        .map(|m| pv_model::ModuleRef {
            array: m.array_id,
            row: m.row,
            col: m.col,
        })
        .collect();
    assert_eq!(refs.len(), 2 * n);
    let mut w = p.wiring.clone();
    w.strings = refs
        .chunks(n)
        .map(|c| PvString {
            id: StringId::new(),
            inverter,
            tracker: 0,
            modules: c.to_vec(),
            locked: false,
            optimizer: None,
            optimized: Vec::new(),
            optimizer_parallel: None,
        })
        .collect();
    Command::SetWiring {
        wiring: Box::new(w),
    }
    .apply(&mut p)
    .unwrap();
    let t = check(&p).inverters[0].trackers[0].clone();
    let keys = t
        .issues
        .iter()
        .map(|i| i.key.trim_start_matches("wiring.issues.").to_owned())
        // The short-circuit checks only (the MPP current may clip already).
        .filter(|k| k.contains("Isc"))
        .collect();
    (t.isc_a, keys)
}

#[test]
fn bifacial_gain_counts_on_flat_roofs_only() {
    let isc = lr7().isc_a;
    // Monofacial, or bifacial on a pitched roof: STC currents; 2 × 15.33 A × 1.25 = 38.3 A
    // stays under the 40 A of the tracker.
    let (mono, keys) = tracker_with(None, 0.0, 8);
    assert!((mono - 2.0 * isc).abs() < 1e-9);
    assert!(keys.is_empty(), "{keys:?}");
    let (pitched, keys) = tracker_with(Some(0.8), 20.0, 8);
    assert!((pitched - 2.0 * isc).abs() < 1e-9);
    assert!(keys.is_empty(), "{keys:?}");
    // Bifacial (80 %) on a flat roof: × (1 + 0.8 × 0.135) = 1.108 → 33.97 A, within 40 A but
    // not with the 1.25 margin (42.5 A): an orange warning, not an error.
    let (flat, keys) = tracker_with(Some(0.8), 0.0, 8);
    assert!((flat - 2.0 * isc * 1.108).abs() < 1e-9, "{flat}");
    assert_eq!(keys, vec!["trackerIscMargin"]);
}
