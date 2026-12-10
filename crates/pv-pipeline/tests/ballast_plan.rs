//! House ballast plan of reference B (east-west field on a flat roof): one marker per
//! position with blocks, totals equal to the statics, hatched edge zone, title block.

#![allow(dead_code)]

mod common;

use common::*;
use pv_cad::ballast::{ballast_plan, layer, BallastField, BallastPosition, EdgeZone};
use pv_cad::strings::{PlanItem, PlanText, PlanTitle};
use pv_graph::Instance;
use pv_pipeline::nodes::ballast::Ballast;
use pv_pipeline::nodes::geometry::ZoneGeom;

#[test]
fn ballast_plan_of_reference_b() {
    let p = ref_b_east_west();
    let mut g = graph_for(&p);
    let mut fields = Vec::new();
    let mut zones = Vec::new();
    let mut expected = 0;
    for a in &p.arrays {
        let plan = g.get::<Ballast>(Instance::Array(a.id)).unwrap();
        let Some(plan) = plan.as_ref() else { continue };
        expected += plan.total_blocks;
        let mut blocks = vec![0; plan.pairs.len()];
        for gr in &plan.groups {
            for &(pos, n) in &gr.blocks_per_position {
                blocks[pos] += n;
            }
        }
        fields.push(BallastField {
            array: a.id,
            product: "Test EW".into(),
            block_name: "Block".into(),
            block_mass_kg: 12.5,
            positions: plan
                .pairs
                .iter()
                .zip(blocks)
                .map(|(pr, blocks)| BallastPosition {
                    modules: std::iter::once(pr.module).chain(pr.partner).collect(),
                    blocks,
                })
                .collect(),
        });
        let zg = g.get::<ZoneGeom>(Instance::Face(a.roof_face_id)).unwrap();
        zones.push(EdgeZone {
            face: a.roof_face_id,
            strip_m: zg.strip(),
        });
    }
    assert_eq!(fields.len(), 1, "one computed half");
    assert!(expected > 0);

    let sheet = ballast_plan(&p, &fields, &zones, &PlanTitle::default());
    assert_eq!(sheet.total_blocks, expected);
    assert!((sheet.total_mass_kg - f64::from(expected) * 12.5).abs() < 1e-9);
    let with_blocks = fields[0].positions.iter().filter(|q| q.blocks > 0).count();
    let markers = sheet
        .items
        .iter()
        .filter(
            |i| matches!(i, PlanItem::Poly { layer: l, fill: Some(_), .. } if l == layer::BALLAST),
        )
        .count();
    // One square per position with blocks, plus three legend squares.
    assert_eq!(markers, with_blocks + 3);
    let hatch = sheet
        .items
        .iter()
        .filter(|i| matches!(i, PlanItem::Poly { layer: l, .. } if l == layer::EDGE_ZONE))
        .count();
    assert!(hatch > 10, "edge zone hatched ({hatch})");
    // Flat roof: a section at the end of every line of modules, with the side it faces;
    // dimensions of the roof and of the field.
    let count = |l: &str| {
        sheet
            .items
            .iter()
            .filter(|i| match i {
                PlanItem::Poly { layer, .. }
                | PlanItem::Circle { layer, .. }
                | PlanItem::Text { layer, .. }
                | PlanItem::Shape { layer, .. } => layer == l,
            })
            .count()
    };
    assert!(count(pv_cad::annot::layer::SECTION) > 0);
    assert!(sheet.items.iter().any(|i| matches!(
        i,
        PlanItem::Text { text: PlanText::Key { key, .. }, .. }
            if key == "stringPlan.cardinal.E" || key == "stringPlan.cardinal.W"
    )));
    assert!(count(pv_cad::annot::layer::DIMENSIONS) > 0);
    assert!(sheet.items.iter().any(|i| matches!(
        i,
        PlanItem::Text { text: PlanText::Key { key, .. }, .. } if key == "stringPlan.ballastPlan"
    )));
    for i in &sheet.items {
        let pts: Vec<[f64; 2]> = match i {
            PlanItem::Poly { points, .. } => points.clone(),
            PlanItem::Circle { c, .. } => vec![*c],
            PlanItem::Text { at, .. } => vec![*at],
            PlanItem::Shape { rings, .. } => rings.concat(),
        };
        for q in pts {
            assert!(
                (0.0..=420.0).contains(&q[0]) && (0.0..=297.0).contains(&q[1]),
                "{q:?}"
            );
        }
    }
}
