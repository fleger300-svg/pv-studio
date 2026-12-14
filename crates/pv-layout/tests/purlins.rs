//! Purlins (support lines along the eave): the two-layer fixing pattern is turned a quarter.
//! Reference: K2 report of the Schär roof (Safenwil), field 1 — 5 × 2 portrait modules
//! 1.134 × 1.800 m on a corrugated roof with wooden purlins every 1.40 m: 12 base rails
//! of 3.188 m up the slope (0.531 m apart, the corrugation pitch), 4 top rails of 5.941 m,
//! 48 climbers, 36 hanger bolts (12 rails × 3 purlins).

use pv_layout::model::hardware;
use pv_model::{
    ArrayGrid, ArrayId, ArrayLayoutParams, BuildingId, CrossRailSpec, ModuleId, ModuleInstance,
    ModuleState, Orientation, PanelArray, RoofFace, RoofFaceId, SupportDirection, SupportGridKind,
    SupportGridSpec,
};

const W: f64 = 1.134;
const L: f64 = 1.8;
const GAP: f64 = 0.02;
/// Lower edge of the field above the eave, m.
const V0: f64 = 0.3;
/// First purlin and purlin spacing, m.
const PURLIN0: f64 = 0.7;
const PURLINS_M: f64 = 1.4;

fn face(direction: SupportDirection) -> RoofFace {
    RoofFace {
        id: RoofFaceId::new(),
        building_id: BuildingId::new(),
        name: "south".into(),
        origin: [0.0, 0.0, 6.0],
        tilt_deg: 20.0,
        azimuth_deg: 180.0,
        width_m: 10.0,
        height_m: 6.0,
        outline: None,
        support_grid: Some(SupportGridSpec {
            kind: SupportGridKind::Rafters,
            origin_m: PURLIN0,
            spacing_m: PURLINS_M,
            direction,
            crest_spacing_m: None,
        }),
        covering: None,
    }
}

fn array(f: &RoofFace) -> PanelArray {
    PanelArray {
        id: ArrayId::new(),
        roof_face_id: f.id,
        module_length_m: L,
        module_width_m: W,
        orientation: Orientation::Portrait,
        tilt_on_roof_deg: 0.0,
        azimuth_offset_deg: 0.0,
        grid: ArrayGrid::regular(0, 0, 0.0, 0.0, 0.0, 0.0),
        module: None,
        mounting: None,
        layout: ArrayLayoutParams {
            module_gap_u_m: GAP,
            module_gap_v_m: GAP,
            rails: Some(CrossRailSpec {
                layers: pv_model::RailLayers::Two,
                per_column: 2,
                top_inset_m: 0.4,
                top_overhang_m: 0.0955,
                bottom_spacing_m: 0.531,
                min_support_overhang_m: 0.04,
                spacing_step_m: 0.001,
                bottom_inset_m: 0.216,
                fixation_edge_m: 0.03,
                max_cantilever_m: Some(0.485),
                at_clamps: false,
            }),
            ..ArrayLayoutParams::default()
        },
    }
}

fn modules(a: &PanelArray) -> Vec<ModuleInstance> {
    let mut out = Vec::new();
    for row in 0..2u32 {
        for col in 0..5u32 {
            out.push(ModuleInstance {
                id: ModuleId(u32::try_from(out.len()).unwrap()),
                array_id: a.id,
                row,
                col,
                u: 1.0 + f64::from(col) * (W + GAP) + W / 2.0,
                v: V0 + f64::from(row) * (L + GAP) + L / 2.0,
                state: ModuleState::Active,
                string_index: 0,
            });
        }
    }
    out
}

#[test]
fn horizontal_purlins_turn_the_fixing_pattern() {
    let f = face(SupportDirection::Horizontal);
    let a = array(&f);
    let ms = modules(&a);
    let hw = hardware(&f, &a, &ms, 1).unwrap().expect("rail rules");

    // Top rails along the eave, two per row, the row's length plus overhangs.
    assert_eq!(hw.rails.top.len(), 4);
    for r in &hw.rails.top {
        assert!((r.start.v - r.end.v).abs() < 1e-9, "top rails run along u");
        assert!(
            (r.length() - 5.941).abs() < 0.005,
            "top rail {}",
            r.length()
        );
    }
    // Base rails up the slope, at the corrugation pitch.
    assert_eq!(hw.rails.bottom.len(), 12);
    let mut us: Vec<f64> = hw.rails.bottom.iter().map(|r| r.start.u).collect();
    us.sort_by(f64::total_cmp);
    for w in us.windows(2) {
        assert!(
            (w[1] - w[0] - 0.531).abs() < 1e-6,
            "base rail spacing {}",
            w[1] - w[0]
        );
    }
    for r in &hw.rails.bottom {
        assert!(
            (r.start.u - r.end.u).abs() < 1e-9,
            "base rails run up the slope"
        );
        assert!(
            (r.length() - 3.188).abs() < 0.005,
            "base rail {}",
            r.length()
        );
    }
    assert_eq!(hw.rails.climbers.len(), 48);
    // Every climber on a top rail and on a base rail.
    for c in &hw.rails.climbers {
        assert!(hw.rails.top.iter().any(|r| (r.start.v - c.v).abs() < 1e-9));
        assert!(hw
            .rails
            .bottom
            .iter()
            .any(|r| (r.start.u - c.u).abs() < 1e-9));
    }

    // Hanger bolts: one per purlin crossed, on the purlin lines.
    let fx = hw.fixations.expect("face has purlins");
    assert_eq!(fx.count(), 36);
    for p in fx.points() {
        let k = (p.v - PURLIN0) / PURLINS_M;
        assert!(
            (k - k.round()).abs() < 1e-9,
            "bolt off-purlin at v = {}",
            p.v
        );
        assert!(fx.bottom.iter().any(|r| (r.start.u - p.u).abs() < 1e-9));
    }
}

#[test]
fn up_slope_lines_keep_the_usual_pattern() {
    let f = face(SupportDirection::UpSlope);
    let a = array(&f);
    let ms = modules(&a);
    let hw = hardware(&f, &a, &ms, 1).unwrap().expect("rail rules");
    for r in &hw.rails.top {
        assert!(
            (r.start.u - r.end.u).abs() < 1e-9,
            "top rails run up the slope"
        );
    }
    for r in &hw.rails.bottom {
        assert!((r.start.v - r.end.v).abs() < 1e-9, "base rails run along u");
    }
    let fx = hw.fixations.expect("face has rafters");
    for p in fx.points() {
        let k = (p.u - PURLIN0) / PURLINS_M;
        assert!(
            (k - k.round()).abs() < 1e-9,
            "fixation off-rafter at u = {}",
            p.u
        );
    }
}
