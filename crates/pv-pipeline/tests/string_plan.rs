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

    // Inverter and board placed: the DC route and the AC line on PV-CABLE-ROUTES with their
    // legend, one + and one − run per string from its end module to the route.
    let routes = pv_cad::annot::layer::ROUTES;
    assert_eq!(polys(routes), 0);
    p.wiring.inverters[0].position = Some([0.0, -5.0, 0.0]);
    p.wiring.cabling.board_position = Some([5.0, -8.0, -2.0]);
    let plan = string_plan(&p, &PlanTitle::default());
    let count = |l: &str| {
        plan.items
            .iter()
            .filter(|i| matches!(i, PlanItem::Poly { layer, .. } if layer == l))
            .count()
    };
    // DC route, AC route, board, two legend lines.
    assert_eq!(count(routes), 5);
    assert_eq!(
        count(pv_cad::annot::layer::DC_CABLES),
        2 * p.wiring.strings.len()
    );
    // A lifeline on the roof: the rope, its posts and its words on PV-LIFELINE, and the
    // legend.
    let face = &mut p.roof_faces[0];
    let (w, h, flat) = (face.width_m, face.height_m, face.tilt_deg.abs() < 10.0);
    let outline = face
        .outline
        .get_or_insert_with(|| pv_model::RoofOutlineSpec {
            lifeline: None,
            vertices_uv: vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]],
            edge_kinds: vec![pv_model::RoofEdgeKind::Eave; 4],
            obstacles: Vec::new(),
        });
    outline.lifeline = Some(pv_model::Lifeline::proposal(flat));
    let lines = pv_layout::lifeline::lifelines(&p);
    assert!(
        lines[0].issue.is_none() && !lines[0].lines.is_empty(),
        "{lines:?}"
    );
    let with_rope = string_plan(&p, &PlanTitle::default());
    let rope = with_rope
        .items
        .iter()
        .filter(|i| matches!(i, PlanItem::Poly { layer, .. } if layer == pv_cad::annot::layer::LIFELINE))
        .count();
    assert!(rope > lines[0].posts.len(), "{rope}");
    assert!(with_rope.items.iter().any(
        |i| matches!(i, PlanItem::Text { text: PlanText::Key { key, .. }, .. } if key == "stringPlan.lifeline")
    ));
    for key in ["dcRoute", "acRoute", "boardShort"] {
        assert!(plan.items.iter().any(
            |i| matches!(i, PlanItem::Text { text: PlanText::Key { key: k, .. }, .. } if *k == format!("stringPlan.{key}"))
        ));
    }
}

/// Many inverters: the tables no longer fit beside the plan and go on to continuation
/// sheets, each with its frame and title block « k | N »; an inverter cut by a column is
/// repeated « continued »; every string is listed once.
#[test]
fn many_inverters_go_on_to_more_pages() {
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
    let unit = |n: usize| InverterUnit {
        id: InverterId::new(),
        name: format!("WR{n}"),
        component: id,
        position: None,
        ac_length_m: None,
    };
    Command::SetWiring {
        wiring: Box::new(Wiring {
            inverters: vec![unit(1)],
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
    // 40 inverters with the same strings each (a layout test: the modules repeat).
    let template = p.wiring.strings.clone();
    let mut wiring = p.wiring.clone();
    wiring.inverters = (1..=40).map(unit).collect();
    wiring.strings = wiring
        .inverters
        .iter()
        .flat_map(|u| {
            template.iter().map(move |s| {
                let mut s = s.clone();
                s.id = pv_model::StringId::new();
                s.inverter = u.id;
                s
            })
        })
        .collect();
    let strings = wiring.strings.len();
    p.wiring = wiring;

    let plan = string_plan(&p, &PlanTitle::default());
    if let Ok(out) = std::env::var("PV_DUMP_PLAN") {
        std::fs::write(out, serde_json::to_string(&plan).unwrap()).unwrap();
    }
    let pages = plan.more_pages.len() + 1;
    assert!(pages >= 2, "{pages} pages for {strings} strings");
    let texts = |items: &[PlanItem]| -> Vec<String> {
        items
            .iter()
            .filter_map(|i| match i {
                PlanItem::Text {
                    text: PlanText::Plain { value },
                    ..
                } => Some(value.clone()),
                _ => None,
            })
            .collect()
    };
    let page_no = format!("1 | {pages}");
    assert!(texts(&plan.items).contains(&page_no));
    for (k, items) in plan.more_pages.iter().enumerate() {
        assert!(texts(items).contains(&format!("{} | {pages}", k + 2)));
        for i in items {
            if let PlanItem::Text { at, .. } = i {
                assert!(
                    (0.0..=420.0).contains(&at[0]) && (0.0..=297.0).contains(&at[1]),
                    "{at:?}"
                );
            }
        }
    }
    // Every string once, on whichever page: its "1 x N" cell.
    let cells = std::iter::once(&plan.items)
        .chain(plan.more_pages.iter())
        .flat_map(|items| texts(items))
        .filter(|t| t.starts_with("1 x "))
        .count();
    assert_eq!(cells, strings);
    // The first page's table stays above the legend and the title block.
    for i in &plan.items {
        if let PlanItem::Text { layer: l, at, .. } = i {
            if l == layer::TABLE {
                assert!(at[1] <= 220.0, "{at:?}");
            }
        }
    }
}

/// « Align on the roof »: a roof turned 20° from south lies square on the sheet (module
/// edges horizontal or vertical), the north arrow turns with it; north up otherwise.
#[test]
fn the_plan_turns_to_lie_square_with_the_roof() {
    let mut p = ref_a_roof1();
    for f in &mut p.roof_faces {
        f.azimuth_deg = 200.0;
    }
    let skew = |align_roof: bool| {
        let plan = string_plan(
            &p,
            &PlanTitle {
                align_roof,
                ..PlanTitle::default()
            },
        );
        if let (true, Ok(out)) = (align_roof, std::env::var("PV_DUMP_TURNED")) {
            std::fs::write(out, serde_json::to_string(&plan).unwrap()).unwrap();
        }
        let module = plan
            .items
            .iter()
            .find_map(|i| match i {
                PlanItem::Poly {
                    layer: l, points, ..
                } if l == layer::UNUSED || l == layer::STRING_COLOR => Some(points.clone()),
                _ => None,
            })
            .expect("a module drawn");
        let (a, b) = (module[0], module[1]);
        let deg = (b[1] - a[1])
            .atan2(b[0] - a[0])
            .to_degrees()
            .rem_euclid(90.0);
        let module_skew = deg.min(90.0 - deg);
        let arrow = plan
            .items
            .iter()
            .find_map(|i| match i {
                PlanItem::Poly {
                    layer: l, points, ..
                } if l == layer::NORTH => Some(points.clone()),
                _ => None,
            })
            .expect("north arrow");
        // Tip to the notch: straight up when north is up.
        let arrow_deg = (arrow[0][0] - arrow[2][0])
            .atan2(arrow[2][1] - arrow[0][1])
            .to_degrees();
        (module_skew, arrow_deg)
    };
    let (m, a) = skew(false);
    assert!((m - 20.0).abs() < 0.5, "north up: modules 20° off ({m})");
    assert!(a.abs() < 1e-6);
    let (m, a) = skew(true);
    assert!(m < 0.5, "aligned: modules square ({m})");
    assert!((a.abs() - 20.0).abs() < 0.5, "arrow turned 20° ({a})");
}
