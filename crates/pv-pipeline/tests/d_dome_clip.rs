//! L3: K2 D-Dome 6.10 Classic LS on BasicRail 22 fixed by BasicClips to a trapezoidal sheet
//! (catalogue system, rules of the K2 Base report STEP Orbe): no ballast; every pair alone
//! (Peak = SD = 2 per module, EC = MK2 = M8x20 = 4 per module, no middle clamp); two rails per
//! row of pairs; clips on the crests under each rail plus one per rail joint, two screws per
//! clip; a FlatConnector per joint, a BasicLock per rail.

mod common;

use common::*;
use pv_model::component::ComponentSnapshot;
use pv_model::{SupportDirection, SupportGridKind, SupportGridSpec};
use pv_pipeline::nodes::ballast::Ballast;
use pv_pipeline::nodes::bom::{FieldCountsNode, ProjectBom};

const CRESTS_M: f64 = 0.207;
const MODEL: &str = "D-Dome 6.10 Classic LS (BasicRail) on BasicClip";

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

/// Project B (east-west on a flat roof) on a trapezoidal sheet with crests along `v`.
fn project(grid: Option<SupportGridSpec>) -> pv_model::Project {
    let mut p = ref_b_east_west();
    let snaps = catalogue();
    let system = snaps
        .iter()
        .find(|s| s.component.model == MODEL)
        .expect("system")
        .component
        .id;
    for s in snaps {
        if p.component(s.component.id).is_none() {
            p.components.push(s);
        }
    }
    p.components.sort_by_key(|s| s.component.id);
    for f in &mut p.roof_faces {
        f.covering = Some(pv_model::RoofCovering::TrapezoidalSheet);
        f.support_grid = grid;
    }
    for a in &mut p.arrays {
        a.mounting = Some(system);
    }
    p
}

fn crests() -> Option<SupportGridSpec> {
    Some(SupportGridSpec {
        kind: SupportGridKind::Rafters,
        origin_m: 0.0,
        spacing_m: CRESTS_M,
        direction: SupportDirection::UpSlope,
        crest_spacing_m: None,
    })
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
fn clipped_d_dome_quantities_follow_the_orbe_rules() {
    let p = project(crests());
    let mut g = graph_for(&p);
    let (a, b) = (array(0, &p), array(1, &p));
    // No ballast on either half.
    for i in [a, b] {
        assert!(g.get::<Ballast>(i).unwrap().as_ref().is_none());
    }
    let ca = (*g.get::<FieldCountsNode>(a).unwrap()).clone();
    let cb = (*g.get::<FieldCountsNode>(b).unwrap()).clone();
    // Rails on one half only, in pairs (two per row).
    let counts = if ca.bottom_rails.is_empty() { &cb } else { &ca };
    let rails = &counts.bottom_rails;
    assert!(!rails.is_empty());
    assert_eq!(rails.len() % 2, 0);
    for pair in rails.chunks(2) {
        assert!((pair[0] - pair[1]).abs() < 1e-9);
    }
    let on_crests = pv_bom::east_west::crest_clips(rails, CRESTS_M, 4);
    assert!(on_crests > 0);
    assert_eq!(counts.fixations, on_crests);

    let active = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active)
        .count() as u64;
    let bom = (*g.get::<ProjectBom>(pv_graph::Instance::Project).unwrap()).clone();
    assert_eq!(qty(&bom, "2004125"), 2 * active, "Peak");
    assert_eq!(qty(&bom, "2003243"), 2 * active, "SD");
    assert_eq!(qty(&bom, "2004564"), 4 * active, "EC");
    assert_eq!(qty(&bom, "2002609"), 0, "no MC");
    assert_eq!(qty(&bom, "1001643"), 4 * active, "MK2");
    assert_eq!(qty(&bom, "2001729"), 4 * active, "M8x20");
    assert_eq!(qty(&bom, "2002570"), 0, "no concrete screw");
    let joints: u64 = rails.iter().map(|&l| pv_bom::cutting::joints(l, 4.8)).sum();
    assert_eq!(qty(&bom, "1006039"), joints, "FlatConnector");
    assert_eq!(qty(&bom, "1003558"), rails.len() as u64, "BasicLock");
    let clips = u64::from(on_crests) + joints;
    assert_eq!(qty(&bom, "1001164"), clips, "BasicClip");
    assert_eq!(qty(&bom, "2003525"), 2 * clips, "screws 6x38");
    println!("{active} modules, rails {rails:?}: {clips} BasicClips, {joints} FlatConnectors");
}

#[test]
fn without_crests_no_clip_is_counted() {
    let p = project(None);
    let mut g = graph_for(&p);
    let bom = (*g.get::<ProjectBom>(pv_graph::Instance::Project).unwrap()).clone();
    assert!(qty(&bom, "2004125") > 0);
    let joints = qty(&bom, "1006039");
    // Only the joint clips remain.
    assert_eq!(qty(&bom, "1001164"), joints);
}
