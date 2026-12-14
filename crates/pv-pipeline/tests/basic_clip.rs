//! L3: K2 BasicRail 22 on BasicClips, trapezoidal sheet (catalogue system, aluminium 0.50 mm)
//! through the graph: clips on every n-th crest as the combined DIBt check allows, and the
//! quantities of the K2 Base report Feller: a clip per fixation plus one on each side of every
//! rail joint, two screws per clip, a connector per joint, a lock per rail.

mod common;

use common::*;
use pv_model::component::ComponentSnapshot;
use pv_model::{ComponentSpec, RailLayers, SupportGridKind, SupportGridSpec};
use pv_pipeline::nodes::bom::{FieldCountsNode, ProjectBom};
use pv_pipeline::nodes::descent::{Descent, FixationEvery};

const CRESTS_M: f64 = 0.27;

fn basic_clip_on_trapezoid() -> pv_model::Project {
    let mut p = ref_a_roof1();
    for f in &mut p.roof_faces {
        f.covering = Some(pv_model::RoofCovering::TrapezoidalSheet);
        f.support_grid = Some(SupportGridSpec {
            kind: SupportGridKind::Rafters,
            origin_m: 0.1,
            spacing_m: CRESTS_M,
            direction: pv_model::SupportDirection::UpSlope,
            crest_spacing_m: None,
        });
    }
    let catalogue = catalogue();
    let system = catalogue
        .iter()
        .find(|s| s.component.model == "BasicRail 22 BasicClip, aluminium 0.50 mm")
        .expect("BasicClip system")
        .component
        .clone();
    let ComponentSpec::MountingSystem(spec) = &system.spec else {
        panic!("system")
    };
    let rails = spec.defaults.rails.expect("rails");
    assert_eq!(rails.layers, RailLayers::One);
    for s in catalogue {
        if p.component(s.component.id).is_none() {
            p.components.push(s);
        }
    }
    p.components.sort_by_key(|s| s.component.id);
    for a in &mut p.arrays {
        a.mounting = Some(system.id);
        a.layout.rails = Some(rails);
        a.layout.rail_stock_length_m = None;
    }
    p
}

fn catalogue() -> Vec<ComponentSnapshot> {
    pv_model::component::presets::all()
        .into_iter()
        .chain(pv_library::catalog::components().expect("catalogue"))
        .map(|component| ComponentSnapshot {
            component,
            price: None,
        })
        .collect()
}

/// K2 Base report Feller (Lutry): 6 modules on 4 rails of 5.306 m, 7 fixations per rail. The
/// material list: 36 BasicClips, 72 screws 6x38, 8 MC, 8 EC, 4 BasicLocks, 5 BasicRail 22 bars,
/// 4 BasicConnectors.
#[test]
fn the_feller_material_list() {
    let snaps = catalogue();
    let system = snaps
        .iter()
        .find(|s| s.component.model == "BasicRail 22 BasicClip, aluminium 0.50 mm")
        .expect("system");
    let module = pv_model::component::presets::lr7_54hvh_490m();
    let parts = pv_model::component::resolve_mounting(&system.component, &module, snaps.as_slice())
        .expect("resolve")
        .parts;
    let counts = pv_bom::FieldCounts {
        face: pv_bom::FaceRef {
            id: "1".into(),
            name: "Zone 1".into(),
        },
        modules: 6,
        top_rails: Vec::new(),
        clamp_rails: vec![3, 3, 3, 3],
        bottom_rails: vec![5.306; 4],
        climbers: 0,
        fixations: 28,
        ballast_blocks: 0,
        pair_runs: Vec::new(),
        parts,
    };
    let bom =
        pv_bom::compute_with(&[counts], &[], &pv_model::Pricing::default(), "total").expect("bom");
    let list: Vec<(&str, u64)> = [
        "1001164", "2003525", "2004148", "2004545", "1003558", "2004278", "1003571",
    ]
    .into_iter()
    .map(|no| (no, qty(&bom, no)))
    .collect();
    assert_eq!(
        list,
        [
            ("1001164", 36),
            ("2003525", 72),
            ("2004148", 8),
            ("2004545", 8),
            ("1003558", 4),
            ("2004278", 5),
            ("1003571", 4)
        ]
    );
}

fn qty(bom: &pv_bom::Bom, no: &str) -> u64 {
    bom.total
        .lines
        .iter()
        .filter(|l| l.article_no == no)
        .map(|l| u64::from(l.quantity))
        .sum()
}

#[test]
fn clips_follow_the_combined_check_and_the_k2_counts() {
    let p = basic_clip_on_trapezoid();
    let mut g = graph_for(&p);
    let i = array(0, &p);

    let every = *g.get::<FixationEvery>(i).unwrap();
    let descent = g.get::<Descent>(i).unwrap();
    let zones = descent.as_ref().as_ref().expect("rail system");
    let governing = zones
        .iter()
        .map(|z| z.result.fixation_spacing.value)
        .fold(f64::INFINITY, f64::min);
    assert!((governing - f64::from(every) * CRESTS_M).abs() < 1e-9);
    for z in zones.iter() {
        let check = z.result.fixation_check.as_ref().expect("clips are checked");
        // Uplift and shear together, within the resistance at the laid-out spacing.
        assert!(check.perpendicular_utilisation.value <= 1.0 + 1e-9);
    }

    // Every field of the project counts towards the Total tab.
    let mut fixations = 0;
    let mut pieces = Vec::new();
    for k in 0..p.arrays.len() {
        let c = g.get::<FieldCountsNode>(array(k, &p)).unwrap();
        fixations += u64::from(c.fixations);
        pieces.extend(c.bottom_rails.iter().copied());
    }
    let bom = (*g.get::<ProjectBom>(pv_graph::Instance::Project).unwrap()).clone();
    let joints: u64 = pieces
        .iter()
        .map(|&l| pv_bom::cutting::joints(l, 4.8))
        .sum();
    let rails = pieces.len() as u64;
    assert!(fixations > 0 && rails > 0);
    let clips = qty(&bom, "1001164");
    assert_eq!(clips, fixations + 2 * joints);
    assert_eq!(qty(&bom, "2003525"), 2 * clips);
    assert_eq!(qty(&bom, "1003571"), joints);
    assert_eq!(qty(&bom, "1003558"), rails);
    // Bars are cut field by field (or project-wide when that saves bars): at least the bars
    // of one project-wide cut.
    let bars = pv_bom::cutting::cut("2004278", &pieces, 4.8, 0.01)
        .unwrap()
        .bar_count();
    assert!(qty(&bom, "2004278") >= bars);
    println!(
        "every {every} crest(s): {fixations} fixations, {rails} rails, {joints} joints → \
         {clips} clips, {bars} bars"
    );
}
