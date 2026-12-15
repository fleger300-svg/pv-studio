//! M5: cabling of project A roof 1 (LONGi LR7-54HVH-490M) on a Huawei SUN2000-30KTL-M3,
//! strings from the automatic stringing: cable lengths routed to the placed inverter, DC
//! sections from the voltage drop, string fuses, the AC line, and the cable totals.

#![allow(dead_code)]

mod common;

use common::*;
use pv_electrical::auto::auto_string;
use pv_electrical::cabling::{cabling, RHO_CU};
use pv_electrical::routes::{length, propose_dc, reach};
use pv_model::component::ComponentSnapshot;
use pv_model::{
    CableRoute, Command, ComponentSpec, InverterId, InverterUnit, Project, RouteKind, Wiring,
};

fn wired(position: Option<[f64; 3]>) -> Project {
    let mut p = ref_a_roof1();
    let inv = pv_library::catalog::components()
        .unwrap()
        .into_iter()
        .find(|c| c.model == "SUN2000-30KTL-M3")
        .expect("catalogue inverter");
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
            position,
            ac_length_m: Some(20.0),
        }],
        ..Wiring::default()
    };
    Command::SetWiring {
        wiring: Box::new(wiring),
    }
    .apply(&mut p)
    .unwrap();
    let wiring = auto_string(&p);
    Command::SetWiring {
        wiring: Box::new(wiring),
    }
    .apply(&mut p)
    .unwrap();
    p
}

fn lr7() -> pv_model::component::ModuleElectrical {
    let ComponentSpec::Module(m) = pv_model::component::presets::lr7_54hvh_490m().spec else {
        panic!()
    };
    m.electrical.unwrap()
}

#[test]
fn string_cables_follow_the_placed_inverter() {
    let p = wired(Some([0.0, 0.0, 0.0]));
    let r = cabling(&p);
    assert_eq!(r.strings.len(), p.wiring.strings.len());
    assert!(!r.strings.is_empty());
    let e = lr7();
    for c in &r.strings {
        let s = p.wiring.strings.iter().find(|s| s.id == c.string).unwrap();
        // Both poles from the end modules to the proposed DC route, then along it, with the
        // 15 % reserve.
        let pos = |k: usize| {
            let site = pv_electrical::module_sites(&p)[&s.modules[k]].id;
            p.module_transform(p.module(site).unwrap()).unwrap().0
        };
        let route = &r.routes[0];
        assert!(route.kind == RouteKind::Dc && !route.drawn);
        let routed = |a: [f64; 3]| {
            let (d, along) = reach(&route.points, a);
            (d + along) * 1.15
        };
        assert!(
            (c.plus_m - routed(pos(0))).abs() < 0.06,
            "{} plus",
            c.plus_m
        );
        assert!((c.minus_m - routed(pos(s.modules.len() - 1))).abs() < 0.06);
        // Drop at STC: I·ρ·L/A over the string's MPP voltage.
        let v = e.vmpp_v * s.modules.len() as f64;
        let drop = e.impp_a * RHO_CU * c.length_m / c.section_mm2 / v * 100.0;
        assert!((c.drop_pct - drop).abs() < 0.01, "{} vs {drop}", c.drop_pct);
        assert!(c.placed);
        assert!((c.current_a - e.impp_a).abs() < 0.01);
    }
    // Two strings per tracker at most: no fuse needed ((2 − 1) · 1.25 · Isc < 20 A).
    assert!(r.fuses.iter().all(|f| f.fuse_a.is_none()), "{:?}", r.fuses);
    // AC line: 20 m given, reserve added; breaker covers the datasheet current.
    let ac = &r.ac[0];
    assert!(ac.given && (ac.length_m - 23.0).abs() < 1e-9);
    assert_eq!(ac.phases, 3);
    assert!(ac.breaker_a >= ac.current_a && ac.drop_pct <= 3.0, "{ac:?}");
    // Younergy: at most 3 % from each string to the distribution board.
    for c in &r.strings {
        assert!(
            c.drop_pct + ac.drop_pct <= 3.0,
            "{} + {}",
            c.drop_pct,
            ac.drop_pct
        );
    }
    assert!(r
        .issues
        .iter()
        .all(|i| i.key != "wiring.issues.pathLossHigh"));
    // Totals: every DC conductor metre is ordered.
    let dc: f64 = r
        .totals
        .iter()
        .filter(|t| t.kind == "dc")
        .map(|t| t.length_m)
        .sum();
    let routed: f64 = r.strings.iter().map(|c| c.length_m).sum();
    assert!(dc >= routed && dc < routed + 5.0 * r.totals.len() as f64);
    assert_eq!(r.recommendations.len(), 5);
    assert!(r.losses[0].loss_fraction > 0.0 && r.losses[0].loss_fraction < 0.01);
}

#[test]
fn far_inverter_takes_a_larger_section() {
    let near = cabling(&wired(Some([0.0, 0.0, 0.0])));
    let far = cabling(&wired(Some([400.0, 0.0, 0.0])));
    let max = |r: &pv_electrical::cabling::CablingReport| {
        r.strings.iter().map(|c| c.section_mm2).fold(0.0, f64::max)
    };
    assert!(max(&far) > max(&near), "{} vs {}", max(&far), max(&near));
    assert!(far.losses[0].loss_fraction > near.losses[0].loss_fraction);
}

#[test]
fn unplaced_inverter_uses_the_default_run_and_says_so() {
    let r = cabling(&wired(None));
    for c in &r.strings {
        assert!(!c.placed);
        assert!((c.plus_m - 15.0 * 1.15).abs() < 0.06);
    }
    assert!(r
        .issues
        .iter()
        .any(|i| i.key == "wiring.issues.inverterNotPlaced"));
}

/// A year of hazy clear days in Bern (as the M3 tests).
fn located(mut p: Project) -> Project {
    use pv_model::{GeoLocation, ProjectSite, WeatherYear, HOURS_PER_YEAR};
    use pv_solar::sun::{extraterrestrial, position};
    let ghi = (0..HOURS_PER_YEAR)
        .map(|h| {
            let day = (h / 24) as u32 + 1;
            let cz = position(46.95, 7.44, day, (h % 24) as f64 + 0.5)
                .zenith_deg
                .to_radians()
                .cos();
            if cz > 0.0 {
                (0.6 * extraterrestrial(day) * cz) as f32
            } else {
                0.0
            }
        })
        .collect();
    Command::SetSite {
        site: Box::new(ProjectSite {
            location: Some(GeoLocation {
                label: "Bern".into(),
                lat_deg: 46.95,
                lon_deg: 7.44,
                east_m: 2_600_000.0,
                north_m: 1_200_000.0,
                altitude_m: 550.0,
            }),
            weather: Some(WeatherYear {
                source: "synthetic".into(),
                lat_deg: 46.95,
                lon_deg: 7.44,
                altitude_m: 550.0,
                ghi_w_m2: ghi,
                dhi_w_m2: Vec::new(),
                temp_c: vec![12.0; HOURS_PER_YEAR],
            }),
            surroundings: None,
            horizon: None,
            objects: Vec::new(),
            drone: None,
        }),
    }
    .apply(&mut p)
    .unwrap();
    p
}

#[test]
fn simulation_books_the_computed_cable_loss() {
    use pv_solar::{simulate, SimulationAssumptions};
    let a = SimulationAssumptions::default();
    let near = located(wired(Some([0.0, 0.0, 0.0])));
    let stc = cabling(&near).losses[0].loss_fraction;
    let r = simulate(&near, &a).unwrap();
    let b = &r.balance;
    let before =
        b.dc_cable_kwh + b.inverter_kwh + b.clipping_kwh + b.ac_cable_kwh + r.ac_energy_kwh;
    let share = b.dc_cable_kwh / before;
    // ∝ P²: below the STC share over a year of partial power, but not negligible.
    assert!(share > 0.2 * stc && share < stc, "{share} vs STC {stc}");
    // The AC line too: booked, and below its share at rated power.
    let ac_stc = cabling(&near).losses[0].ac_loss_fraction;
    let ac_share = b.ac_cable_kwh / (b.ac_cable_kwh + r.ac_energy_kwh);
    assert!(
        ac_share > 0.0 && ac_share < ac_stc,
        "{ac_share} vs {ac_stc}"
    );
    let far = simulate(&located(wired(Some([400.0, 0.0, 0.0]))), &a)
        .unwrap()
        .balance;
    assert!(far.dc_cable_kwh > b.dc_cable_kwh);
    // Off: the fixed share, as PV*SOL's comparison needs.
    let r = simulate(
        &near,
        &SimulationAssumptions {
            computed_cables: false,
            ..a
        },
    )
    .unwrap();
    let f = &r.balance;
    let before =
        f.dc_cable_kwh + f.inverter_kwh + f.clipping_kwh + f.ac_cable_kwh + r.ac_energy_kwh;
    assert_eq!(f.ac_cable_kwh, 0.0);
    assert!(
        (f.dc_cable_kwh / before - 0.01).abs() < 1e-6,
        "{}",
        f.dc_cable_kwh / before
    );
}

#[test]
fn bill_of_materials_lists_the_cable_to_order() {
    use pv_pipeline::nodes::bom::ProjectBom;
    let p = wired(Some([0.0, 0.0, 0.0]));
    let r = cabling(&p);
    let mut g = graph_for(&p);
    let bom = g.get::<ProjectBom>(pv_graph::Instance::Project).unwrap();
    // On the Total only, one line per cable or containment, by the metre.
    assert!(
        r.totals.iter().any(|t| t.kind == "tube") && r.totals.iter().any(|t| t.kind == "earth")
    );
    for t in &r.totals {
        let article = pv_bom::cables::cable_article(&pv_bom::CableRun {
            kind: t.kind.clone(),
            cores: t.cores,
            section_mm2: t.section_mm2,
            length_m: t.length_m,
        });
        let line = bom
            .total
            .lines
            .iter()
            .find(|l| l.article_no == article.article_no)
            .unwrap_or_else(|| panic!("no line for {t:?}"));
        assert_eq!(f64::from(line.quantity), t.length_m);
    }
    let ac = bom
        .total
        .lines
        .iter()
        .find(|l| l.manufacturer == "FE05C")
        .expect("AC cable line");
    assert!(ac.article_no.starts_with("777 8"), "{}", ac.article_no);
    for f in &bom.faces {
        assert!(f.lines.iter().all(|l| l.manufacturer != "KBE"));
    }
}

#[test]
fn proposed_dc_route_runs_along_the_field_to_the_inverter() {
    let p = wired(Some([0.0, -5.0, 0.0]));
    let id = p.wiring.inverters[0].id;
    let route = propose_dc(&p, id).expect("placed inverter: a proposal");
    // Ends at the inverter, after coming down the wall to its height.
    let last = route[route.len() - 1];
    assert_eq!(last, [0.0, -5.0, 0.0]);
    let before = route[route.len() - 2];
    assert!(before[2] < 1e-9 || (before[0] == last[0] || before[1] == last[1]));
    // Starts on the roof (above the inverter) and every string end lies near the route
    // (at most half the field across).
    assert!(route.len() >= 3 && route[0] != last, "{route:?}");
    let r = cabling(&p);
    assert!(r.routes.iter().any(|x| x.kind == RouteKind::Dc && !x.drawn));
    for c in &r.strings {
        assert!(c.placed && c.plus_m > 0.0 && c.minus_m > 0.0);
    }
    // Unplaced inverter, no drawn route: no proposal.
    assert!(propose_dc(&wired(None), id).is_none());
}

#[test]
fn drawn_routes_set_the_lengths() {
    let mut p = wired(Some([0.0, 0.0, 0.0]));
    let id = p.wiring.inverters[0].id;
    let mut w = p.wiring.clone();
    // A long detour drawn by hand: every pole gets longer than on the proposal.
    let proposal = cabling(&p);
    let mut points = propose_dc(&p, id).unwrap();
    let n = points.len();
    points.insert(n - 1, [60.0, 60.0, 0.0]);
    w.routes = vec![
        CableRoute {
            inverter: id,
            kind: RouteKind::Dc,
            points: points.clone(),
        },
        CableRoute {
            inverter: id,
            kind: RouteKind::Ac,
            points: vec![[0.0, 0.0, 0.0], [0.0, 30.0, 0.0], [0.0, 30.0, -3.0]],
        },
    ];
    Command::SetWiring {
        wiring: Box::new(w),
    }
    .apply(&mut p)
    .unwrap();
    let drawn = cabling(&p);
    let sites = pv_electrical::module_sites(&p);
    for (a, b) in drawn.strings.iter().zip(&proposal.strings) {
        let s = p.wiring.strings.iter().find(|s| s.id == a.string).unwrap();
        let first = p
            .module_transform(p.module(sites[&s.modules[0]].id).unwrap())
            .unwrap()
            .0;
        let (d, along) = reach(&points, first);
        assert!((a.plus_m - (d + along) * 1.15).abs() < 0.06);
        assert!(a.plus_m >= b.plus_m - 0.06, "{} vs {}", a.plus_m, b.plus_m);
    }
    assert!(drawn
        .strings
        .iter()
        .zip(&proposal.strings)
        .any(|(a, b)| a.plus_m > b.plus_m + 50.0));
    assert!(drawn.routes.iter().all(|r| r.drawn));
    // The drawn AC route wins over the 20 m given: 33 m + 15 %.
    let ac = &drawn.ac[0];
    assert!(
        ac.routed && ac.given && (ac.length_m - 33.0 * 1.15).abs() < 0.06,
        "{ac:?}"
    );
    assert!((length(&points) - drawn.routes[0].length_m).abs() < 0.01);
}

#[test]
fn ac_route_is_proposed_to_the_placed_board() {
    let mut p = wired(Some([0.0, 0.0, 1.5]));
    let mut w = p.wiring.clone();
    w.inverters[0].ac_length_m = None;
    w.cabling.board_position = Some([4.0, 3.0, -1.5]);
    Command::SetWiring {
        wiring: Box::new(w),
    }
    .apply(&mut p)
    .unwrap();
    let r = cabling(&p);
    let ac = &r.ac[0];
    // Along the axes: 4 + 3 + 3 m.
    assert!(
        ac.routed && (ac.length_m - 10.0 * 1.15).abs() < 0.06,
        "{ac:?}"
    );
    let route = r.routes.iter().find(|x| x.kind == RouteKind::Ac).unwrap();
    assert!(!route.drawn && route.points.len() == 4);
}

#[test]
fn bad_routes_are_refused() {
    let mut p = wired(Some([0.0, 0.0, 0.0]));
    let id = p.wiring.inverters[0].id;
    let mut w = p.wiring.clone();
    w.routes = vec![CableRoute {
        inverter: id,
        kind: RouteKind::Dc,
        points: vec![[0.0, 0.0, 0.0]],
    }];
    assert!(Command::SetWiring {
        wiring: Box::new(w),
    }
    .apply(&mut p)
    .is_err());
}
