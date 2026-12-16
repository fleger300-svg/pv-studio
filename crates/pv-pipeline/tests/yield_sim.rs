//! M3: yield simulation on project A roof 1 (LONGi 490 W, 19° south-ish) with a synthetic
//! weather year: the energy balance closes exactly, PR and specific yield are plausible, and
//! an undersized inverter clips.

#![allow(dead_code)]

mod common;

use common::*;
use pv_model::component::ComponentSnapshot;
use pv_model::{
    Command, ComponentSpec, GeoLocation, InverterId, InverterUnit, Project, ProjectSite,
    WeatherYear, Wiring, WiringSettings, HOURS_PER_YEAR,
};
use pv_solar::sun::{extraterrestrial, position};
use pv_solar::{simulate, NotSimulated, SimulationAssumptions};

/// A year of hazy clear days in Bern: GHI = 0.6 · E₀ · cos z, 12 °C.
fn synthetic_weather() -> WeatherYear {
    let mut ghi = Vec::with_capacity(HOURS_PER_YEAR);
    for h in 0..HOURS_PER_YEAR {
        let day = (h / 24) as u32 + 1;
        let sun = position(46.95, 7.44, day, (h % 24) as f64 + 0.5);
        let cz = sun.zenith_deg.to_radians().cos();
        ghi.push(if cz > 0.0 {
            (0.6 * extraterrestrial(day) * cz) as f32
        } else {
            0.0
        });
    }
    WeatherYear {
        source: "synthetic".into(),
        lat_deg: 46.95,
        lon_deg: 7.44,
        altitude_m: 550.0,
        ghi_w_m2: ghi,
        dhi_w_m2: Vec::new(),
        temp_c: vec![12.0; HOURS_PER_YEAR],
    }
}

fn located(mut p: Project) -> Project {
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
            weather: Some(synthetic_weather()),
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
fn without_weather_there_is_no_simulation() {
    assert_eq!(
        simulate(&ref_a_roof1(), &SimulationAssumptions::default()).unwrap_err(),
        NotSimulated::NoWeather
    );
}

#[test]
fn the_energy_balance_closes_and_is_plausible() {
    let p = located(ref_a_roof1());
    let r = simulate(&p, &SimulationAssumptions::default()).unwrap();
    let b = &r.balance;
    let losses = b.horizon_kwh
        + b.shading_kwh
        + b.iam_kwh
        + b.soiling_kwh
        + b.low_light_kwh
        + b.temperature_kwh
        + b.mismatch_kwh
        + b.wiring_mismatch_kwh
        + b.optimizer_kwh
        + b.dc_cable_kwh
        + b.inverter_kwh
        + b.clipping_kwh
        + b.ac_cable_kwh;
    assert!((b.nominal_kwh - losses - r.ac_energy_kwh).abs() < 1e-6 * b.nominal_kwh);
    assert!(
        (0.75..0.92).contains(&r.performance_ratio),
        "PR {}",
        r.performance_ratio
    );
    assert!(
        r.poa_kwh_m2 > r.ghi_kwh_m2,
        "a 19° south-facing roof gains over horizontal"
    );
    assert!((r.monthly_ac_kwh.iter().sum::<f64>() - r.ac_energy_kwh).abs() < 1e-6);
    assert!(r.monthly_ac_kwh[5] > r.monthly_ac_kwh[11]);
    assert_eq!(b.clipping_kwh, 0.0);
    println!(
        "{:.2} kWp: {:.0} kWh, {:.0} kWh/kWp, PR {:.1} %, GHI {:.0}, POA {:.0}",
        r.peak_power_kwp,
        r.ac_energy_kwh,
        r.specific_yield,
        r.performance_ratio * 100.0,
        r.ghi_kwh_m2,
        r.poa_kwh_m2
    );
}

#[test]
fn an_undersized_inverter_clips() {
    let mut p = located(ref_a_roof1());
    let inv = pv_library::catalog::components()
        .unwrap()
        .into_iter()
        .find(|c| c.model == "SUN2000-3KTL-M1")
        .expect("3 kW inverter");
    assert!(matches!(inv.spec, ComponentSpec::Inverter(_)));
    let id = inv.id;
    Command::AdoptComponents {
        snapshots: vec![ComponentSnapshot {
            component: inv,
            price: None,
        }],
    }
    .apply(&mut p)
    .unwrap();
    Command::SetWiring {
        wiring: Box::new(Wiring {
            inverters: vec![InverterUnit {
                id: InverterId::new(),
                name: "WR1".into(),
                component: id,
                position: None,
                ac_length_m: None,
            }],
            strings: Vec::new(),
            settings: WiringSettings::default(),
            cabling: pv_model::CablingSettings::default(),
            nibt: pv_model::NibtSettings::default(),
            routes: Vec::new(),
        }),
    }
    .apply(&mut p)
    .unwrap();
    // Every module on the 3 kW inverter: one long list of strings is not needed for the
    // simulation, which only maps modules to inverters.
    let mut w = p.wiring.clone();
    let modules: Vec<pv_model::ModuleRef> = p
        .modules
        .iter()
        .map(|m| pv_model::ModuleRef {
            array: m.array_id,
            row: m.row,
            col: m.col,
        })
        .collect();
    for (k, chunk) in modules.chunks(8).enumerate() {
        w.strings.push(pv_model::PvString {
            id: pv_model::StringId::new(),
            inverter: w.inverters[0].id,
            tracker: (k % 2) as u32,
            modules: chunk.to_vec(),
            locked: false,
            optimizer: None,
            optimized: Vec::new(),
            optimizer_parallel: None,
        });
    }
    p.wiring = w;
    let r = simulate(&p, &SimulationAssumptions::default()).unwrap();
    assert!(
        r.balance.clipping_kwh > 0.1 * r.ac_energy_kwh,
        "{:?}",
        r.balance
    );
    assert!(r.performance_ratio < 0.5);
}

/// Project A roof 1 with one inverter and two strings of `a` and `b` modules on tracker 0.
fn two_strings_on_one_tracker(a: usize, b: usize) -> Project {
    let mut p = located(ref_a_roof1());
    let inv = pv_library::catalog::components()
        .unwrap()
        .into_iter()
        .find(|c| c.model == "SUN2000-3KTL-M1")
        .expect("3 kW inverter");
    let component = inv.id;
    Command::AdoptComponents {
        snapshots: vec![ComponentSnapshot {
            component: inv,
            price: None,
        }],
    }
    .apply(&mut p)
    .unwrap();
    let modules: Vec<pv_model::ModuleRef> = p
        .modules
        .iter()
        .map(|m| pv_model::ModuleRef {
            array: m.array_id,
            row: m.row,
            col: m.col,
        })
        .collect();
    assert!(modules.len() >= a + b);
    let inverter = InverterId::new();
    let string = |m: &[pv_model::ModuleRef]| pv_model::PvString {
        id: pv_model::StringId::new(),
        inverter,
        tracker: 0,
        modules: m.to_vec(),
        locked: false,
        optimizer: None,
        optimized: Vec::new(),
        optimizer_parallel: None,
    };
    p.wiring = Wiring {
        inverters: vec![InverterUnit {
            id: inverter,
            name: "WR1".into(),
            component,
            position: None,
            ac_length_m: None,
        }],
        strings: vec![string(&modules[..a]), string(&modules[a..a + b])],
        settings: WiringSettings::default(),
        cabling: pv_model::CablingSettings::default(),
        nibt: pv_model::NibtSettings::default(),
        routes: Vec::new(),
    };
    p
}

#[test]
fn unequal_strings_on_one_tracker_lose_energy() {
    let a = SimulationAssumptions::default();
    let equal = simulate(&two_strings_on_one_tracker(8, 8), &a).unwrap();
    assert!(
        equal.balance.wiring_mismatch_kwh.abs() < 1e-9,
        "{:?}",
        equal.balance
    );
    let unequal = simulate(&two_strings_on_one_tracker(8, 6), &a).unwrap();
    let b = &unequal.balance;
    let before = b.nominal_kwh
        - b.horizon_kwh
        - b.shading_kwh
        - b.iam_kwh
        - b.soiling_kwh
        - b.low_light_kwh
        - b.temperature_kwh
        - b.mismatch_kwh;
    let share = b.wiring_mismatch_kwh / before;
    // PV*SOL books a few % for strings differing by a quarter of their length.
    assert!((0.01..0.15).contains(&share), "{share} {b:?}");
    let losses = b.horizon_kwh
        + b.shading_kwh
        + b.iam_kwh
        + b.soiling_kwh
        + b.low_light_kwh
        + b.temperature_kwh
        + b.mismatch_kwh
        + b.wiring_mismatch_kwh
        + b.optimizer_kwh
        + b.dc_cable_kwh
        + b.inverter_kwh
        + b.clipping_kwh
        + b.ac_cable_kwh;
    assert!((b.nominal_kwh - losses - unequal.ac_energy_kwh).abs() < 1e-6 * b.nominal_kwh);
    println!("8 + 6 modules on one tracker: {:.2} %", share * 100.0);
}

/// Fits a catalogue optimizer to every module of every string.
fn with_optimizers(mut p: Project) -> Project {
    let o = pv_library::catalog::components()
        .unwrap()
        .into_iter()
        .find(|c| matches!(c.spec, pv_model::ComponentSpec::Optimizer(_)))
        .expect("an optimizer in the catalogue");
    let id = o.id;
    Command::AdoptComponents {
        snapshots: vec![ComponentSnapshot {
            component: o,
            price: None,
        }],
    }
    .apply(&mut p)
    .unwrap();
    for s in &mut p.wiring.strings {
        s.optimizer = Some(id);
        s.optimized = (0..s.modules.len() as u32).collect();
    }
    p.wiring.validate(&p).unwrap();
    p
}

fn balance_closes(r: &pv_solar::YieldReport) -> bool {
    let b = &r.balance;
    let losses = b.horizon_kwh
        + b.shading_kwh
        + b.iam_kwh
        + b.soiling_kwh
        + b.low_light_kwh
        + b.temperature_kwh
        + b.mismatch_kwh
        + b.wiring_mismatch_kwh
        + b.optimizer_kwh
        + b.dc_cable_kwh
        + b.inverter_kwh
        + b.clipping_kwh
        + b.ac_cable_kwh;
    (b.nominal_kwh - losses - r.ac_energy_kwh).abs() < 1e-6 * b.nominal_kwh
}

#[test]
fn optimizers_take_out_the_mismatch_at_their_own_loss() {
    let a = SimulationAssumptions::default();
    // Unequal strings in parallel: the optimizers adapt the voltage.
    let unequal = simulate(&two_strings_on_one_tracker(8, 6), &a).unwrap();
    let optimized = simulate(&with_optimizers(two_strings_on_one_tracker(8, 6)), &a).unwrap();
    let b = &optimized.balance;
    assert!(unequal.balance.wiring_mismatch_kwh > 0.0);
    assert!(b.wiring_mismatch_kwh.abs() < 1e-9, "{b:?}");
    // Their conversion loss: about 1 % of the energy at their input.
    let share = b.optimizer_kwh / (b.nominal_kwh - b.shading_kwh - b.horizon_kwh);
    assert!((0.002..0.03).contains(&share), "{share} {b:?}");
    assert!(balance_closes(&optimized));

    // Partial shading: each optimized module at its own maximum, no string limited by it.
    let mut p = two_strings_on_one_tracker(8, 8);
    p.wiring.strings[1].tracker = 1;
    add_chimney(&mut p);
    let plain = simulate(&p, &a).unwrap();
    let opt = simulate(&with_optimizers(p), &a).unwrap();
    assert!(
        opt.balance.wiring_mismatch_kwh < 0.5 * plain.balance.wiring_mismatch_kwh,
        "{:?} → {:?}",
        plain.balance,
        opt.balance
    );
    assert!((opt.balance.shading_kwh - plain.balance.shading_kwh).abs() < 1e-6);
    assert!(balance_closes(&opt));
    println!(
        "chimney: partial shading {:.2} % → {:.2} % with optimizers (+ {:.2} % conversion)",
        plain.balance.wiring_mismatch_kwh / plain.balance.nominal_kwh * 100.0,
        opt.balance.wiring_mismatch_kwh / opt.balance.nominal_kwh * 100.0,
        opt.balance.optimizer_kwh / opt.balance.nominal_kwh * 100.0
    );
}

/// A 3 m high, 2 m wide chimney just below (south of) the middle of the modules.
fn add_chimney(p: &mut Project) {
    let us: Vec<f64> = p.modules.iter().map(|m| m.u).collect();
    let v0 = p.modules.iter().map(|m| m.v).fold(f64::INFINITY, f64::min);
    let u_mid = (us.iter().copied().fold(f64::INFINITY, f64::min)
        + us.iter().copied().fold(f64::NEG_INFINITY, f64::max))
        / 2.0;
    let face = &mut p.roof_faces[0];
    let outline = face.outline.as_mut().expect("outline");
    outline.obstacles.push(pv_model::RoofObstacle {
        name: "chimney".into(),
        kind: pv_model::ObstacleKind::Chimney,
        footprint_uv: vec![
            [u_mid - 1.0, v0 - 1.6],
            [u_mid + 1.0, v0 - 1.6],
            [u_mid + 1.0, v0 - 0.8],
            [u_mid - 1.0, v0 - 0.8],
        ],
        height_m: 3.0,
        clearance_m: None,
    });
}

#[test]
fn partial_shading_of_a_string_costs_more_than_the_shaded_area() {
    let a = SimulationAssumptions::default();
    // Every module in one string per tracker, so that no strings are in parallel.
    let mut p = two_strings_on_one_tracker(8, 8);
    p.wiring.strings[1].tracker = 1;
    let base = simulate(&p, &a).unwrap();
    add_chimney(&mut p);
    let r = simulate(&p, &a).unwrap();
    let b = &r.balance;
    assert!(b.shading_kwh > base.balance.shading_kwh, "{b:?}");
    assert!(
        b.wiring_mismatch_kwh > base.balance.wiring_mismatch_kwh + 0.001 * b.nominal_kwh,
        "{:?} → {b:?}",
        base.balance
    );
    let losses = b.horizon_kwh
        + b.shading_kwh
        + b.iam_kwh
        + b.soiling_kwh
        + b.low_light_kwh
        + b.temperature_kwh
        + b.mismatch_kwh
        + b.wiring_mismatch_kwh
        + b.optimizer_kwh
        + b.dc_cable_kwh
        + b.inverter_kwh
        + b.clipping_kwh
        + b.ac_cable_kwh;
    assert!((b.nominal_kwh - losses - r.ac_energy_kwh).abs() < 1e-6 * b.nominal_kwh);
    println!(
        "chimney: shading {:.2} %, partial shading (diodes) {:.2} %",
        b.shading_kwh / b.nominal_kwh * 100.0,
        b.wiring_mismatch_kwh / b.nominal_kwh * 100.0
    );
}

#[test]
fn a_chimney_in_front_of_the_modules_shades_them() {
    let p = located(ref_a_roof1());
    let base = simulate(&p, &SimulationAssumptions::default()).unwrap();
    // Without obstacles, only the building itself may shade (little or nothing).
    assert!(
        base.balance.shading_kwh < 0.02 * base.balance.nominal_kwh,
        "{:?}",
        base.balance
    );

    let mut shaded = p.clone();
    add_chimney(&mut shaded);
    let r = simulate(&shaded, &SimulationAssumptions::default()).unwrap();
    assert!(
        r.balance.shading_kwh > base.balance.shading_kwh + 0.005 * r.balance.nominal_kwh,
        "{:?}",
        r.balance
    );
    assert!(r.ac_energy_kwh < base.ac_energy_kwh);
    println!(
        "shading: {:.1} % → {:.1} %",
        base.balance.shading_kwh / base.balance.nominal_kwh * 100.0,
        r.balance.shading_kwh / r.balance.nominal_kwh * 100.0
    );
}

#[test]
fn a_far_horizon_costs_energy_and_the_balance_still_closes() {
    let p = located(ref_a_roof1());
    let base = simulate(&p, &SimulationAssumptions::default()).unwrap();
    assert!(base.balance.horizon_kwh.abs() < 1e-6, "no horizon: no loss");
    let mut hilly = p.clone();
    hilly.site.horizon = Some(pv_model::Horizon {
        source: "test".into(),
        points: vec![[0.0, 20.0], [180.0, 20.0]],
    });
    let r = simulate(&hilly, &SimulationAssumptions::default()).unwrap();
    let b = &r.balance;
    assert!(b.horizon_kwh > 0.05 * b.nominal_kwh, "{b:?}");
    let losses = b.horizon_kwh
        + b.shading_kwh
        + b.iam_kwh
        + b.soiling_kwh
        + b.low_light_kwh
        + b.temperature_kwh
        + b.mismatch_kwh
        + b.wiring_mismatch_kwh
        + b.optimizer_kwh
        + b.dc_cable_kwh
        + b.inverter_kwh
        + b.clipping_kwh
        + b.ac_cable_kwh;
    assert!((b.nominal_kwh - losses - r.ac_energy_kwh).abs() < 1e-6 * b.nominal_kwh);
    assert!(r.ac_energy_kwh < base.ac_energy_kwh);
}

#[test]
fn the_shading_of_each_module_adds_up_to_the_balance() {
    let mut p = located(ref_a_roof1());
    add_chimney(&mut p);
    p.site.horizon = Some(pv_model::Horizon {
        source: "test".into(),
        points: vec![[0.0, 10.0], [180.0, 10.0]],
    });
    let a = SimulationAssumptions::default();
    let r = simulate(&p, &a).unwrap();
    let map = pv_solar::module_shading::module_shading(&p, a.albedo).unwrap();
    let active = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active)
        .count();
    assert_eq!(map.modules.len(), active);
    // One module type on one face: the irradiation-weighted means are the balance's shares.
    let b = &r.balance;
    assert!(
        (map.near - b.shading_kwh / b.nominal_kwh).abs() < 1e-9,
        "{map:?} {b:?}"
    );
    assert!((map.horizon - b.horizon_kwh / b.nominal_kwh).abs() < 1e-9);
    // The chimney stands south of the middle of the lowest row: the most shaded module is
    // in that row, close to the middle.
    let worst = map
        .modules
        .iter()
        .max_by(|x, y| x.near.total_cmp(&y.near))
        .unwrap();
    let least = map
        .modules
        .iter()
        .map(|m| m.near)
        .fold(f64::INFINITY, f64::min);
    assert!(worst.near > least + 0.02, "{worst:?} vs {least}");
    let m = &p.modules[worst.module_id.0 as usize];
    let v0 = p.modules.iter().map(|m| m.v).fold(f64::INFINITY, f64::min);
    assert!(
        m.v - v0 < 1.5,
        "the worst module is in the lowest row: {m:?}"
    );
    // The horizon is the same for every module of the face.
    assert!(map
        .modules
        .iter()
        .all(|x| (x.horizon - map.horizon).abs() < 1e-12));
}

/// An external shading that shades the beam of every module fully, or puts the sun behind
/// its horizon, and masks a fixed share of the sky diffuse.
struct Fixed {
    beam: pv_solar::module_shading::ExternalBeam,
    diffuse: f64,
}

impl pv_solar::module_shading::ExternalShading for Fixed {
    fn beam(&self, _: pv_model::ModuleId, _: usize) -> pv_solar::module_shading::ExternalBeam {
        self.beam
    }
    fn diffuse(&self, _: pv_model::ModuleId) -> f64 {
        self.diffuse
    }
}

#[test]
fn an_external_shading_is_booked_on_pv_studio_irradiance() {
    use pv_solar::module_shading::{external_module_shading, ExternalBeam};
    let p = located(ref_a_roof1());
    let a = SimulationAssumptions::default();
    let open =
        |beam, diffuse| external_module_shading(&p, a.albedo, &Fixed { beam, diffuse }).unwrap();
    // Nothing shaded: nothing lost.
    let none = open(ExternalBeam::Shaded(0.0), 0.0);
    assert!(none.near.abs() < 1e-12 && none.horizon.abs() < 1e-12);
    // Beam and sky diffuse all lost: only the ground reflection is left (a few %).
    let all = open(ExternalBeam::Shaded(1.0), 1.0);
    assert!(all.horizon.abs() < 1e-12);
    assert!((0.9..1.0).contains(&all.near), "{all:?}");
    // The beam behind the horizon is booked as horizon, the same amount.
    let beam = open(ExternalBeam::Shaded(1.0), 0.0);
    let behind = open(ExternalBeam::BehindHorizon, 0.0);
    assert!((beam.near - behind.horizon).abs() < 1e-12 && behind.near.abs() < 1e-12);
    let active = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active)
        .count();
    assert_eq!(all.modules.len(), active);
}

#[test]
fn the_roof_map_shows_the_chimney_shadow_and_the_horizon_everywhere() {
    let mut p = located(ref_a_roof1());
    p.site.horizon = Some(pv_model::Horizon {
        source: "test".into(),
        points: vec![[0.0, 10.0], [180.0, 10.0]],
    });
    let a = SimulationAssumptions::default();
    let open = pv_solar::roof_shading::roof_shading(&p, a.albedo).unwrap();
    let map = pv_solar::module_shading::module_shading(&p, a.albedo).unwrap();
    // Without obstacles, the roof loses about the horizon alone (a little more at its edges,
    // under the neighbouring face).
    let face = open
        .faces
        .iter()
        .find(|f| f.face_id == p.roof_faces[0].id)
        .unwrap();
    let cells: Vec<f64> = face
        .losses
        .iter()
        .filter(|&&x| x >= 0)
        .map(|&x| f64::from(x) / 10_000.0)
        .collect();
    assert!(!cells.is_empty());
    let mut sorted = cells.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    assert!(
        (median - map.horizon).abs() < 0.01,
        "median {median} vs horizon {}",
        map.horizon
    );

    // A chimney: the cells just north of it (in its shadow) lose much more.
    add_chimney(&mut p);
    let shaded = pv_solar::roof_shading::roof_shading(&p, a.albedo).unwrap();
    let face = shaded
        .faces
        .iter()
        .find(|f| f.face_id == p.roof_faces[0].id)
        .unwrap();
    let obstacle = &p.roof_faces[0].outline.as_ref().unwrap().obstacles[0].footprint_uv;
    let (u_mid, v_top) = ((obstacle[0][0] + obstacle[1][0]) / 2.0, obstacle[2][1]);
    let at = |u: f64, v: f64| {
        let c = ((u - face.origin_uv[0]) / face.cell_m) as usize;
        let r = ((v - face.origin_uv[1]) / face.cell_m) as usize;
        f64::from(face.losses[r * face.cols as usize + c]) / 10_000.0
    };
    let behind = at(u_mid, v_top + 0.3);
    assert!(
        behind > median + 0.1,
        "behind the chimney {behind} vs {median}"
    );
    // Under the chimney there is no roof to show.
    assert_eq!(
        face.losses[((obstacle[0][1] + 0.3 - face.origin_uv[1]) / face.cell_m) as usize
            * face.cols as usize
            + ((u_mid - face.origin_uv[0]) / face.cell_m) as usize],
        pv_solar::roof_shading::OUTSIDE
    );
}

#[test]
fn the_surroundings_are_drawn_without_the_own_building() {
    let mut p = located(ref_a_roof1());
    assert!(pv_solar::shade::surroundings_view(&p, 100).is_none());
    // A flat survey 3 m high, 1 m cells, over 80 × 80 m around the building.
    let b = &p.buildings[0];
    let (mut w, mut s, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for q in &b.footprint {
        w = w.min(b.origin[0] + q[0]);
        e = e.max(b.origin[0] + q[0]);
        s = s.min(b.origin[1] + q[1]);
        n = n.max(b.origin[1] + q[1]);
    }
    let (cx, cy) = ((w + e) / 2.0, (s + n) / 2.0);
    p.site.surroundings = Some(pv_model::Surroundings {
        source: "test".into(),
        origin_east_m: cx - 40.0,
        origin_north_m: cy + 40.0,
        cell_m: 1.0,
        cols: 80,
        rows: 80,
        heights_cm: vec![300; 6400],
    });
    let v = pv_solar::shade::surroundings_view(&p, 100).unwrap();
    assert_eq!((v.cols, v.rows), (80, 80));
    let at = |east: f64, north: f64| {
        let c = ((east - v.origin_east_m) / v.cell_m) as usize;
        let r = ((v.origin_north_m - north) / v.cell_m) as usize;
        v.heights_cm[r * v.cols as usize + c]
    };
    assert_eq!(at(cx, cy), None, "the building's own cells are left out");
    assert_eq!(at(cx - 35.0, cy + 35.0), Some(300));
    // Reduced: at most 20 cells a side, 4 m each, the highest cell of each block.
    let small = pv_solar::shade::surroundings_view(&p, 20).unwrap();
    assert_eq!((small.cols, small.rows, small.cell_m), (20, 20, 4.0));
    assert_eq!(small.heights_cm[0], Some(300));
}

/// The fields of `p` typed in by hand: one per array, at its peak power and orientation.
fn quick_of(p: &Project) -> pv_model::QuickDesign {
    let r = simulate(p, &SimulationAssumptions::default()).unwrap();
    let face = &p.roof_faces[0];
    let gamma = p
        .components
        .iter()
        .find_map(|c| match &c.component.spec {
            ComponentSpec::Module(m) => m.electrical.map(|e| e.temp_coeff_pmax_pct_per_k),
            _ => None,
        })
        .unwrap();
    pv_model::QuickDesign {
        arrays: vec![pv_model::QuickArray {
            name: "Roof".into(),
            peak_kw: r.peak_power_kwp,
            tilt_deg: face.tilt_deg + p.arrays[0].tilt_on_roof_deg,
            azimuth_deg: face.azimuth_deg + p.arrays[0].azimuth_offset_deg,
            free_standing: false,
        }],
        temp_coeff_pct_per_k: gamma,
        inverter_efficiency_pct: SimulationAssumptions::default().default_inverter_efficiency
            * 100.0,
        inverter_ac_kw: None,
    }
}

#[test]
fn a_field_typed_in_by_hand_yields_like_the_same_modules_in_3d() {
    let p = located(ref_a_roof1());
    let full = simulate(&p, &SimulationAssumptions::default()).unwrap();
    assert!(!full.quick);
    let mut q = located(Project::empty("quick"));
    Command::SetQuick {
        quick: Box::new(quick_of(&p)),
    }
    .apply(&mut q)
    .unwrap();
    let r = simulate(&q, &SimulationAssumptions::default()).unwrap();
    assert!(r.quick);
    assert!((r.peak_power_kwp - full.peak_power_kwp).abs() < 1e-9);
    // Same chain without the near shading of the 3-D scene (none on this roof).
    let gap = r.ac_energy_kwh / full.ac_energy_kwh - 1.0;
    assert!(
        gap.abs() < 0.01,
        "quick {} vs 3-D {} kWh",
        r.ac_energy_kwh,
        full.ac_energy_kwh
    );
    assert!(balance_closes(&r));
    assert_eq!(r.hourly_ac_kwh.len(), HOURS_PER_YEAR);

    // The far horizon and the inverter clipping apply too.
    let mut hilly = q.clone();
    hilly.site.horizon = Some(pv_model::Horizon {
        source: "test".into(),
        points: vec![[0.0, 20.0], [180.0, 20.0]],
    });
    let h = simulate(&hilly, &SimulationAssumptions::default()).unwrap();
    assert!(h.balance.horizon_kwh > 0.05 * h.balance.nominal_kwh);
    assert!(balance_closes(&h));
    let mut small = quick_of(&p);
    small.inverter_ac_kw = Some(0.5 * r.peak_power_kwp);
    let mut clipped = q.clone();
    clipped.quick = small;
    let c = simulate(&clipped, &SimulationAssumptions::default()).unwrap();
    assert!(c.balance.clipping_kwh > 0.0 && c.ac_energy_kwh < r.ac_energy_kwh);
}

#[test]
fn modules_laid_out_in_3d_take_over_from_the_fields_typed_in_by_hand() {
    let mut p = located(ref_a_roof1());
    let full = simulate(&p, &SimulationAssumptions::default()).unwrap();
    let mut quick = quick_of(&p);
    quick.arrays[0].peak_kw *= 3.0;
    p.quick = quick;
    let r = simulate(&p, &SimulationAssumptions::default()).unwrap();
    assert!(!r.quick);
    assert!((r.ac_energy_kwh - full.ac_energy_kwh).abs() < 1e-9);
}

#[test]
fn the_projects_assumptions_drive_the_simulation_and_undo_restores_them() {
    let mut p = located(ref_a_roof1());
    let base = simulate(&p, &SimulationAssumptions::of(&p)).unwrap();
    assert_eq!(
        SimulationAssumptions::of(&p),
        SimulationAssumptions::default()
    );
    let cmd = Command::SetAssumptions {
        assumptions: Box::new(pv_model::Assumptions {
            soiling_loss: 0.05,
            albedo: 0.6,
            ..pv_model::Assumptions::default()
        }),
    };
    let undo = cmd.inverse(&p);
    let changes = cmd.apply(&mut p).unwrap();
    assert!(changes.assumptions);
    let r = simulate(&p, &SimulationAssumptions::of(&p)).unwrap();
    assert!((r.assumptions.soiling_loss - 0.05).abs() < 1e-12);
    // 5 % soiling instead of 2 %: the soiling loss grows about 2.5 times.
    let ratio = r.balance.soiling_kwh / base.balance.soiling_kwh;
    assert!((2.3..2.7).contains(&ratio), "soiling × {ratio}");
    assert!(balance_closes(&r));
    // An invalid value is refused, nothing changes.
    let bad = Command::SetAssumptions {
        assumptions: Box::new(pv_model::Assumptions {
            albedo: 1.5,
            ..pv_model::Assumptions::default()
        }),
    };
    assert!(bad.apply(&mut p).is_err());
    assert!((p.assumptions.albedo - 0.6).abs() < 1e-12);
    undo.apply(&mut p).unwrap();
    let back = simulate(&p, &SimulationAssumptions::of(&p)).unwrap();
    assert!((back.ac_energy_kwh - base.ac_energy_kwh).abs() < 1e-6);
}

#[test]
fn the_optimizer_study_finds_the_shaded_modules_and_their_gain() {
    use pv_solar::optimizers::{optimizer_yields, OptimizerScope};
    let a = SimulationAssumptions::default();
    let mut p = two_strings_on_one_tracker(8, 8);
    p.wiring.strings[1].tracker = 1;
    add_chimney(&mut p);
    // Strings over the modules around the chimney (modules 12 to 27 of the roof).
    let refs: Vec<pv_model::ModuleRef> = p
        .modules
        .iter()
        .map(|m| pv_model::ModuleRef {
            array: m.array_id,
            row: m.row,
            col: m.col,
        })
        .collect();
    p.wiring.strings[0].modules = refs[12..20].to_vec();
    p.wiring.strings[1].modules = refs[20..28].to_vec();
    // The optimizer adopted, none fitted yet.
    let fitted = with_optimizers(p.clone());
    let optimizer = fitted.wiring.strings[0].optimizer.unwrap();
    let mut q = fitted.clone();
    q.wiring = p.wiring.clone();
    let y = optimizer_yields(&q, optimizer, &a).unwrap();
    assert_eq!(y.modules, 16);
    assert_eq!(y.current_optimizers, 0);
    assert!(y.near_shading > 0.0);
    // Some modules behind the chimney, not all of them: both cases.
    assert!(y.shaded_modules > 0 && y.shaded_modules < 16, "{y:?}");
    assert_eq!(y.cases.len(), 2);
    let shaded = &y.cases[0];
    let all = &y.cases[1];
    assert_eq!(shaded.scope, OptimizerScope::Shaded);
    assert_eq!(shaded.optimizers, y.shaded_modules);
    assert_eq!((all.scope, all.optimizers), (OptimizerScope::All, 16));
    // Every module optimised: the same yield as the plain simulation of that wiring.
    let direct = simulate(&fitted, &a).unwrap().ac_energy_kwh;
    assert!((all.ac_energy_kwh - direct).abs() < 1e-6 * direct);
    assert!((all.gain_kwh - (direct - y.base_ac_kwh)).abs() < 1e-6 * direct);
    println!(
        "chimney: {} of 16 modules shaded ({:.1} % near shading); gain {:.1} kWh with {} optimizers, {:.1} kWh with 16",
        y.shaded_modules,
        y.near_shading * 100.0,
        shaded.gain_kwh,
        shaded.optimizers,
        all.gain_kwh
    );
}
