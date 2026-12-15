//! House string plan of project A roof 1, auto-strung on a Huawei SUN2000-30KTL-M3: every
//! active module coloured by its string, one wire and two terminals per string, the
//! inverter table and the title block.

#![allow(dead_code)]

mod common;

use common::*;
use pv_cad::strings::{layer, string_plan, PlanItem, PlanText, PlanTitle};
use pv_electrical::auto::auto_string;
use pv_model::component::ComponentSnapshot;
use pv_model::{Command, InverterId, InverterUnit, ModuleState, Wiring};

#[test]
fn string_plan_of_project_a() {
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
    Command::SetWiring {
        wiring: Box::new(Wiring {
            inverters: vec![InverterUnit {
                id: InverterId::new(),
                name: "WR1".into(),
                component: id,
                position: None,
                ac_length_m: None,
            }],
            ..Wiring::default()
        }),
    }
    .apply(&mut p)
    .unwrap();
    let wiring = auto_string(&p);
    Command::SetWiring {
        wiring: Box::new(wiring),
    }
    .apply(&mut p)
    .unwrap();
    assert!(!p.wiring.strings.is_empty());

    let plan = string_plan(
        &p,
        &PlanTitle {
            date: "10.12.2026".into(),
            author: "Test".into(),
            ..PlanTitle::default()
        },
    );
    let on = |l: &str| {
        plan.items
            .iter()
            .filter(|i| match i {
                PlanItem::Poly { layer, .. }
                | PlanItem::Circle { layer, .. }
                | PlanItem::Text { layer, .. }
                | PlanItem::Shape { layer, .. } => layer == l,
            })
            .count()
    };
    let strung: usize = p.wiring.strings.iter().map(|s| s.modules.len()).sum();
    let active = p
        .modules
        .iter()
        .filter(|m| m.state == ModuleState::Active)
        .count();
    let polys = |l: &str| {
        plan.items
            .iter()
            .filter(|i| matches!(i, PlanItem::Poly { layer, .. } if layer == l))
            .count()
    };
    assert_eq!(polys(layer::STRING_COLOR), strung);
    assert_eq!(polys(layer::UNUSED), active - strung);
    assert_eq!(plan.unstrung as usize, active - strung);
    assert_eq!(polys(layer::WIRING), p.wiring.strings.len());
    let terminals = plan
        .items
        .iter()
        .filter(|i| matches!(i, PlanItem::Circle { layer, .. } if layer == layer::POLARITY))
        .count();
    // Two per string plus the two legend symbols.
    assert_eq!(terminals, 2 * p.wiring.strings.len() + 2);
    assert_eq!(plan.strings.len(), p.wiring.strings.len());
    assert_eq!(plan.strings[0].label, "1.1.1");
    assert!(on(layer::TABLE) > 0 && on(layer::ROOF) > 0 && on(layer::NORTH) > 0);
    assert_eq!(on(layer::LOGO), 1);
    // Everything on the A3 sheet.
    for i in &plan.items {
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
    // The inverter table names the model; the title block the DC power.
    let has_key = |k: &str| {
        plan.items.iter().any(
            |i| matches!(i, PlanItem::Text { text: PlanText::Key { key, .. }, .. } if key == k),
        )
    };
    assert!(has_key("stringPlan.inverter"));
    assert!(has_key("stringPlan.kwp"));
    assert!(has_key("stringPlan.scale"));
    assert_eq!(polys(layer::OPTIMIZER), 0, "no optimizer, no marker");
    assert_eq!(polys(pv_cad::annot::layer::OBSTACLES), 0, "no obstacle yet");

    // A chimney on the roof drawn (a roof fixture in the middle of the first face), and a
    // tree beside the building: the chimney only.
    let face = p
        .roof_faces
        .iter()
        .find(|f| p.arrays.iter().any(|a| a.roof_face_id == f.id))
        .unwrap();
    let fr = face.frame();
    let at = |u: f64, v: f64| {
        [
            fr.origin[0] + u * fr.axis_u[0] + v * fr.axis_v[0],
            fr.origin[1] + u * fr.axis_u[1] + v * fr.axis_v[1],
            fr.origin[2] + u * fr.axis_u[2] + v * fr.axis_v[2],
        ]
    };
    let (cu, cv) = (face.width_m / 2.0, face.height_m / 2.0);
    let square = |u: f64, v: f64, r: f64| {
        vec![
            at(u - r, v - r),
            at(u + r, v - r),
            at(u + r, v + r),
            at(u - r, v + r),
        ]
    };
    let mut with = p.clone();
    with.site.objects.push(pv_model::ShadingObject {
        name: "Cheminée".into(),
        kind: pv_model::ShadingObjectKind::RoofFixture,
        outline: square(cu, cv, 0.3),
        height_m: 1.0,
        opacity_by_month: Vec::new(),
    });
    with.site.objects.push(pv_model::ShadingObject {
        name: "Arbre".into(),
        kind: pv_model::ShadingObjectKind::Tree,
        outline: square(cu, cv + 50.0, 2.0),
        height_m: 8.0,
        opacity_by_month: Vec::new(),
    });
    let plan2 = string_plan(&with, &PlanTitle::default());
    let obstacles = plan2
        .items
        .iter()
        .filter(|i| matches!(i, PlanItem::Poly { layer, .. } if layer == pv_cad::annot::layer::OBSTACLES))
        .count();
    assert_eq!(obstacles, 1);

    // Optimizers on the first three modules of the first string: one square each, plus the
    // legend's.
    // (The plan only reads the strings: any component id stands for the optimizer.)
    p.wiring.strings[0].optimizer = Some(id);
    p.wiring.strings[0].optimized = vec![0, 1, 2];
    let plan = string_plan(&p, &PlanTitle::default());
    let squares = plan
        .items
        .iter()
        .filter(|i| matches!(i, PlanItem::Poly { layer, .. } if layer == layer::OPTIMIZER))
        .count();
    assert_eq!(squares, 3 + 1);
    assert!(plan.items.iter().any(|i| matches!(
        i,
        PlanItem::Text { text: PlanText::Plain { value }, .. } if value.ends_with("· 3 opt.")
    )));
}
