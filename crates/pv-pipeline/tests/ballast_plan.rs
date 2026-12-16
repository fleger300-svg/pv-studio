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
            corner_m: zg.corner_length(),
        });
    }
    assert_eq!(fields.len(), 1, "one computed half");
    assert!(expected > 0);

    let sheet = ballast_plan(&p, &fields, &zones, &PlanTitle::default());
    assert_eq!(sheet.total_blocks, expected);
    // The assistant's before/after figures read the same total.
    assert_eq!(
        pv_pipeline::nodes::ballast::total_blocks(&p),
        Some(expected)
    );
    assert_eq!(
        pv_pipeline::nodes::ballast::total_blocks(&pv_model::StressPreset::Residential1k.build()),
        None,
        "no ballasted field"
    );
    assert!((sheet.total_mass_kg - f64::from(expected) * 12.5).abs() < 1e-9);
    let positions = fields[0].positions.len();
    assert!(
        fields[0].positions.iter().any(|q| q.blocks == 0),
        "some positions need no extra block"
    );
    let markers = sheet
        .items
        .iter()
        .filter(
            |i| matches!(i, PlanItem::Poly { layer: l, fill: Some(_), .. } if l == layer::BALLAST),
        )
        .count();
    // One square per position, those without extra block too (white « 0 »), plus four
    // legend squares.
    assert_eq!(markers, positions + 4);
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
    // Pairs 2.46 m apart: the gutter between pairs (about 13 cm) is no passage.
    assert!(passage_texts(&sheet.items).is_empty());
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

fn passage_texts(items: &[PlanItem]) -> Vec<f64> {
    // Passages come first on the dimensions layer, before the 4 roof edges (24 m, 12 m).
    let dims: Vec<f64> = items
        .iter()
        .filter_map(|i| match i {
            PlanItem::Text {
                layer,
                text: PlanText::Plain { value },
                ..
            } if layer == pv_cad::annot::layer::DIMENSIONS => value.parse().ok(),
            _ => None,
        })
        .collect();
    let edges = dims.iter().position(|d| *d == 2400.0).unwrap_or(dims.len());
    dims[..edges].to_vec()
}

#[test]
fn a_passage_between_pairs_is_dimensioned() {
    let mut p = ref_b_east_west();
    // A maintenance passage: the modules past the middle of the roof moved 50 cm east.
    for m in &mut p.modules {
        if m.u > 12.0 {
            m.u += 0.5;
        }
    }
    let sheet = ballast_plan(&p, &[], &[], &PlanTitle::default());
    let gaps = passage_texts(&sheet.items);
    // One passage of 50 cm plus the gap it opened (ridge 8 cm or gutter 13 cm); the
    // gutters between the other pairs stay undimensioned.
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert!((57.0..=64.0).contains(&gaps[0]), "{gaps:?}");
}

/// A roof edge marked « guardrail »: the rail drawn just inside it with its posts (24 m edge,
/// a post every 2 m), and a legend line; nothing without guardrail.
#[test]
fn guardrail_edges_are_drawn() {
    let on = |sheet: &pv_cad::ballast::BallastSheet| {
        sheet
            .items
            .iter()
            .filter(|i| match i {
                PlanItem::Poly { layer, .. } | PlanItem::Circle { layer, .. } => {
                    layer == pv_cad::annot::layer::GUARDRAIL
                }
                _ => false,
            })
            .count()
    };
    let mut p = ref_b_east_west();
    assert_eq!(on(&ballast_plan(&p, &[], &[], &PlanTitle::default())), 0);
    let outline = p.roof_faces[0].outline.as_mut().unwrap();
    outline.edge_kinds[0] = pv_model::RoofEdgeKind::Guardrail;
    let sheet = ballast_plan(&p, &[], &[], &PlanTitle::default());
    // Rail + 13 posts on the roof, rail + 2 posts in the legend.
    assert_eq!(on(&sheet), 1 + 13 + 3);
    assert!(sheet.items.iter().any(|i| matches!(
        i,
        PlanItem::Text { text: PlanText::Key { key, .. }, .. } if key == "stringPlan.guardrail"
    )));
}
