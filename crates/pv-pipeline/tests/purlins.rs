//! L3: K2 SingleRail on hanger bolts, corrugated roof on purlins (catalogue system, report
//! Schär) through the graph: the statics choose how many corrugations apart the bottom rails
//! go, the layout lays them out up the slope at that spacing, a bolt at every purlin crossed,
//! and the material list follows.

mod common;

use common::*;
use pv_model::component::ComponentSnapshot;
use pv_model::{ComponentSpec, RoofCovering, SupportDirection, SupportGridKind, SupportGridSpec};
use pv_pipeline::nodes::bom::{FieldCountsNode, ProjectBom};
use pv_pipeline::nodes::descent::{BottomRailSpacing, Descent, FixationEvery};
use pv_pipeline::nodes::layout::Hardware;

const PURLIN0: f64 = 0.485;
const PURLINS_M: f64 = 1.4;
const CREST_M: f64 = 0.531;
const SYSTEM: &str = "SingleRail 36 Stockschraube M10x180 (67 mm in wood, waves 51 mm) 2 layers";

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

fn on_purlins() -> pv_model::Project {
    let mut p = ref_a_roof1();
    for f in &mut p.roof_faces {
        f.covering = Some(RoofCovering::CorrugatedFibreCement);
        f.support_grid = Some(SupportGridSpec {
            kind: SupportGridKind::Rafters,
            origin_m: PURLIN0,
            spacing_m: PURLINS_M,
            direction: SupportDirection::Horizontal,
            crest_spacing_m: Some(CREST_M),
        });
    }
    let catalogue = catalogue();
    let system = catalogue
        .iter()
        .find(|s| s.component.model == SYSTEM)
        .expect("hanger-bolt system")
        .component
        .clone();
    let ComponentSpec::MountingSystem(spec) = &system.spec else {
        panic!("system")
    };
    let rails = spec.defaults.rails.expect("rails");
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

fn qty(bom: &pv_bom::Bom, no: &str) -> u64 {
    bom.total
        .lines
        .iter()
        .filter(|l| l.article_no == no)
        .map(|l| u64::from(l.quantity))
        .sum()
}

#[test]
fn bottom_rails_follow_the_statics_on_purlins() {
    let p = on_purlins();
    let mut g = graph_for(&p);
    let mut bolts = 0;
    let mut climbers = 0;
    for k in 0..p.arrays.len() {
        let i = array(k, &p);
        assert_eq!(
            *g.get::<FixationEvery>(i).unwrap(),
            1,
            "a bolt at every purlin"
        );
        let s = g
            .get::<BottomRailSpacing>(i)
            .unwrap()
            .expect("spacing chosen by the statics");
        let n = s / CREST_M;
        assert!(n >= 1.0 - 1e-9 && (n - n.round()).abs() < 1e-9, "{s} m");

        // Every zone checked at that spacing, each allowing at least as much.
        let descent = g.get::<Descent>(i).unwrap();
        let zones = descent.as_ref().as_ref().expect("rail system");
        for z in zones.iter() {
            let allowed = z
                .result
                .bottom_rail_spacing
                .as_ref()
                .expect("purlins")
                .value;
            assert!(allowed + 1e-9 >= s);
            let check = z.result.fixation_check.as_ref().expect("bolts are checked");
            assert!(check.perpendicular_utilisation.value <= 1.0 + 1e-9);
            assert!(check.parallel_utilisation.value <= 1.0 + 1e-9);
            assert!((z.result.fixation_spacing.value - PURLINS_M).abs() < 1e-9);
        }

        // Laid out: bottom rails up the slope, no further apart than the statics allow, a
        // bolt on a purlin line.
        let hw = g.get::<Hardware>(i).unwrap();
        let hw = hw.as_ref().as_ref().expect("rails");
        assert!(!hw.rails.bottom.is_empty());
        let mut us: Vec<f64> = hw.rails.bottom.iter().map(|r| r.start.u).collect();
        for r in &hw.rails.bottom {
            assert!(
                (r.start.u - r.end.u).abs() < 1e-9,
                "bottom rails run up the slope"
            );
        }
        us.sort_by(f64::total_cmp);
        us.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        for w in us.windows(2) {
            assert!(
                w[1] - w[0] <= s + 1e-6,
                "bottom rails {} m apart",
                w[1] - w[0]
            );
        }
        let fx = hw.fixations.as_ref().expect("purlins");
        for pt in fx.points() {
            let k = (pt.v - PURLIN0) / PURLINS_M;
            assert!(
                (k - k.round()).abs() < 1e-9,
                "bolt off-purlin at v = {}",
                pt.v
            );
        }
        let c = g.get::<FieldCountsNode>(i).unwrap();
        assert_eq!(c.fixations as usize, fx.count());
        bolts += u64::from(c.fixations);
        climbers += u64::from(c.climbers);
    }
    let bom = (*g.get::<ProjectBom>(pv_graph::Instance::Project).unwrap()).clone();
    assert_eq!(qty(&bom, "2003272"), bolts);
    assert_eq!(qty(&bom, "2003145"), climbers);
    assert!(bolts > 0 && climbers > 0);
}

/// Without the corrugation pitch, the spacing still comes from the statics (1 cm steps).
#[test]
fn any_spacing_without_a_corrugation_pitch() {
    let mut p = on_purlins();
    for f in &mut p.roof_faces {
        if let Some(g) = f.support_grid.as_mut() {
            g.crest_spacing_m = None;
        }
    }
    let mut g = graph_for(&p);
    let s = g
        .get::<BottomRailSpacing>(array(0, &p))
        .unwrap()
        .expect("spacing");
    assert!(s > CREST_M, "{s} m");
}
