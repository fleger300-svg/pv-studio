//! L3: K2 MultiRail 15 under each module clamp, trapezoidal steel sheet 0.80 mm (catalogue
//! system) through the graph: one fixation per clamp, each a short rail with 3 screws, and the
//! material list of the K2 Base report Ström.

mod common;

use common::*;
use pv_model::component::ComponentSnapshot;
use pv_model::{ComponentSpec, RailLayers, SupportGridKind, SupportGridSpec};
use pv_pipeline::nodes::bom::{FieldCountsNode, ProjectBom};
use pv_pipeline::nodes::descent::Descent;
use pv_pipeline::nodes::layout::Hardware;

const SYSTEM: &str = "MultiRail 15, steel 0.80 mm";

fn multirail_on_trapezoid() -> pv_model::Project {
    let mut p = ref_a_roof1();
    for f in &mut p.roof_faces {
        f.covering = Some(pv_model::RoofCovering::TrapezoidalSheet);
        f.support_grid = Some(SupportGridSpec {
            kind: SupportGridKind::Rafters,
            origin_m: 0.1,
            spacing_m: 0.3,
            direction: pv_model::SupportDirection::UpSlope,
            crest_spacing_m: None,
        });
    }
    let catalogue = catalogue();
    let system = catalogue
        .iter()
        .find(|s| s.component.model == SYSTEM)
        .expect("MultiRail system")
        .component
        .clone();
    let ComponentSpec::MountingSystem(spec) = &system.spec else {
        panic!("system")
    };
    let rails = spec.defaults.rails.expect("rails");
    assert_eq!(rails.layers, RailLayers::One);
    assert!(rails.at_clamps);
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

/// K2 Base report Ström: 70 modules, two clamps per module edge, columns of 5 modules, so 28
/// clamp lines of 5 modules. Material list: 168 MultiRail 15, 504 screws 6x25, 112 MC, 56 EC.
#[test]
fn the_strom_material_list() {
    let snaps = catalogue();
    let system = snaps
        .iter()
        .find(|s| s.component.model == SYSTEM)
        .expect("system");
    let module = pv_model::component::presets::lr7_54hvh_490m();
    let resolved =
        pv_model::component::resolve_mounting(&system.component, &module, snaps.as_slice())
            .expect("resolve");
    // The checked fixation is the group of 3 screws.
    let fixation = resolved.rails.as_ref().unwrap().fixation.clone().unwrap();
    assert!((fixation.uplift_kn - 3.33).abs() < 1e-9 && (fixation.parallel_kn - 2.85).abs() < 1e-9);
    let counts = pv_bom::FieldCounts {
        face: pv_bom::FaceRef {
            id: "1".into(),
            name: "Zone 1".into(),
        },
        modules: 70,
        top_rails: Vec::new(),
        clamp_rails: vec![5; 28],
        bottom_rails: vec![5.8; 28],
        climbers: 0,
        fixations: 168,
        ballast_blocks: 0,
        pair_runs: Vec::new(),
        parts: resolved.parts,
    };
    let bom =
        pv_bom::compute_with(&[counts], &[], &pv_model::Pricing::default(), "total").expect("bom");
    let list: Vec<(&str, u64)> = ["2004868", "1005207", "2004148", "2004545"]
        .into_iter()
        .map(|no| (no, qty(&bom, no)))
        .collect();
    assert_eq!(
        list,
        [
            ("2004868", 168),
            ("1005207", 504),
            ("2004148", 112),
            ("2004545", 56)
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
fn a_short_rail_under_every_clamp() {
    let p = multirail_on_trapezoid();
    let mut g = graph_for(&p);
    let mut fixations = 0;
    let mut clamps = 0;
    for k in 0..p.arrays.len() {
        let i = array(k, &p);
        let hw = g.get::<Hardware>(i).unwrap();
        let hw = hw.as_ref().as_ref().expect("hardware");
        let fx = hw.fixations.as_ref().expect("fixations at the clamps");
        // Both outer module edges and every joint of each rail.
        for (n, xs) in hw.rails.bottom_modules.iter().zip(&fx.positions) {
            assert_eq!(xs.len() as u32, n + 1);
            assert!(xs.windows(2).all(|w| w[1] > w[0]));
        }
        clamps += hw
            .rails
            .bottom_modules
            .iter()
            .map(|&n| u64::from(n) + 1)
            .sum::<u64>();
        let c = g.get::<FieldCountsNode>(i).unwrap();
        fixations += u64::from(c.fixations);

        let descent = g.get::<Descent>(i).unwrap();
        let zones = descent.as_ref().as_ref().expect("rail system");
        for z in zones.iter() {
            let check = z
                .result
                .fixation_check
                .as_ref()
                .expect("screws are checked");
            assert!(check.perpendicular_utilisation.value > 0.0);
            assert!(z.result.bottom_rail.bending_utilisation.value.abs() < 1e-12);
        }
    }
    assert!(fixations > 0);
    assert_eq!(fixations, clamps);
    let bom = (*g.get::<ProjectBom>(pv_graph::Instance::Project).unwrap()).clone();
    assert_eq!(qty(&bom, "2004868"), fixations);
    assert_eq!(qty(&bom, "1005207"), 3 * fixations);
    println!("{fixations} short rails");
}
