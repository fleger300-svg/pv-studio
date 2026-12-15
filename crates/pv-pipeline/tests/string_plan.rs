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
