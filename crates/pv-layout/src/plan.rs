//! Automatic layout as an explicit command batch (the journal records the batch, not
//! « lay out », so a later version of the engine never changes an existing history).
//!
//! Every array of the face is laid out again, in project order (east-west pairs together),
//! each seeing the fields already placed as keep-out areas: an array never overlaps its
//! neighbours, and changing one array's settings may move the others. The batch upserts
//! each array with its new grid and replaces its modules: one undo reverts it all.

use pv_model::command::keys;
use pv_model::project::MODULES_PER_STRING;
use pv_model::stress::{EDGE_SETBACK_M, MODULE_GAP_M, MODULE_LENGTH_M, MODULE_WIDTH_M};
use pv_model::{
    ArrayGrid, ArrayId, ArrayLayoutParams, Command, CommandError, CrossRailSpec, ModuleSlot,
    ModuleState, Orientation, PanelArray, Project, RoofFace,
};

use crate::grid::{Cell, Search};
use crate::mixing::{layout_face, FieldLayout, FieldPlan};
use crate::model::ArrayLayout;
use crate::LayoutError;

impl LayoutError {
    /// The error as the user sees it (i18n key and parameters).
    #[must_use]
    pub fn command_error(&self) -> CommandError {
        match self {
            LayoutError::Outline(_)
            | LayoutError::EdgeKindCount { .. }
            | LayoutError::ObstacleOffRoof { .. } => {
                CommandError::new(keys::LAYOUT_INVALID_OUTLINE)
            }
            other => CommandError::new(keys::LAYOUT_INVALID_PARAMETERS)
                .with_text("detail", other.to_string()),
        }
    }
}

/// A new array for a face: the reference module (portrait), 2 cm gaps, 30 cm setbacks,
/// K2 SingleRail rail geometry; no components yet (the shell assigns the library's module and
/// system with `SetArrayComponents`) and no modules (the layout places them).
#[must_use]
pub fn default_array(face: &RoofFace) -> PanelArray {
    PanelArray {
        id: ArrayId::new(),
        roof_face_id: face.id,
        module_length_m: MODULE_LENGTH_M,
        module_width_m: MODULE_WIDTH_M,
        orientation: Orientation::Portrait,
        tilt_on_roof_deg: 0.0,
        azimuth_offset_deg: 0.0,
        grid: ArrayGrid::regular(
            0,
            0,
            EDGE_SETBACK_M,
            EDGE_SETBACK_M,
            MODULE_WIDTH_M + MODULE_GAP_M,
            MODULE_LENGTH_M + MODULE_GAP_M,
        ),
        layout: ArrayLayoutParams {
            module_gap_u_m: MODULE_GAP_M,
            module_gap_v_m: MODULE_GAP_M,
            edge_setback_m: EDGE_SETBACK_M,
            obstacle_clearance_m: EDGE_SETBACK_M,
            min_distance_to_other_arrays_m: 0.5,
            rails: Some(CrossRailSpec::k2_single_rail()),
            ..ArrayLayoutParams::default()
        },
        module: None,
        mounting: None,
    }
}

fn slots(cells: &[Cell]) -> Vec<ModuleSlot> {
    cells
        .iter()
        .enumerate()
        .map(|(k, c)| ModuleSlot {
            row: c.row,
            col: c.col,
            u: c.centre.u,
            v: c.centre.v,
            state: ModuleState::Active,
            string_index: k as u32 / MODULES_PER_STRING,
        })
        .collect()
}

fn place(array: &PanelArray, layout: &ArrayLayout, out: &mut Vec<Command>) {
    out.push(Command::UpsertArray {
        array: Box::new(PanelArray {
            grid: layout.grid,
            ..array.clone()
        }),
        at: None,
    });
    out.push(Command::SetArrayModules {
        array_id: array.id,
        modules: slots(&layout.cells),
    });
}

/// The batch that gives `array` (new or changed) its settings and lays out its whole face.
///
/// # Errors
/// The array's own validation (unknown face…) or the layout engine's (invalid outline,
/// pitch smaller than the module…), as translatable errors.
pub fn plan_layout(
    project: &Project,
    array: &PanelArray,
    search: Search,
) -> Result<Command, CommandError> {
    let mut work = project.clone();
    Command::UpsertArray {
        array: Box::new(array.clone()),
        at: None,
    }
    .apply(&mut work)?;
    // The two halves of an east-west field share their maintenance aisles (blocks): the
    // field is laid out from its +90° half, whichever half was edited.
    if let Some(partner) = array.layout.paired_with {
        if let Some(b) = work.arrays.iter_mut().find(|b| b.id == partner) {
            b.layout.block = array.layout.block;
        }
    }
    // Arrays laid out before their layout parameters were stored (older projects, imports)
    // keep what their grid implies — the batch then stores it explicitly:
    // - the pair pitch of east-west halves is the pitch of their grid;
    // - module gaps are the grid pitch minus the module footprint (unless the user just
    //   entered a gap for this array: an explicit value always wins).
    let stored = project.array_index(array.id).map(|i| &project.arrays[i]);
    for a in &mut work.arrays {
        if a.layout.paired_with.is_some() && a.layout.row_pitch_m.is_none() && a.grid.pitch_u > 0.0
        {
            a.layout.row_pitch_m = Some(a.grid.pitch_u);
        }
        let edited = a.id == array.id;
        let (hu, hv) = a.half_footprint();
        let implied_u = a.grid.pitch_u - 2.0 * hu;
        let implied_v = a.grid.pitch_v - 2.0 * hv;
        let untouched = |now: f64, before: Option<f64>| !edited || before == Some(now);
        if a.layout.module_gap_u_m == 0.0
            && implied_u > 1e-9
            && a.layout.paired_with.is_none()
            && untouched(0.0, stored.map(|s| s.layout.module_gap_u_m))
        {
            a.layout.module_gap_u_m = implied_u;
        }
        if a.layout.module_gap_v_m == 0.0
            && implied_v > 1e-9
            && a.layout.row_pitch_m.is_none()
            && untouched(0.0, stored.map(|s| s.layout.module_gap_v_m))
        {
            a.layout.module_gap_v_m = implied_v;
        }
    }
    let face = work
        .roof_face(array.roof_face_id)
        .ok_or_else(|| CommandError::new(keys::ENTITY_REFERENCE).with_text("kind", "roofFace"))?
        .clone();
    let on_face: Vec<&PanelArray> = work
        .arrays
        .iter()
        .filter(|a| a.roof_face_id == face.id)
        .collect();
    // East-west pairs are laid out together, at the place of their +90° half.
    let mut plans: Vec<FieldPlan<'_>> = Vec::new();
    for a in &on_face {
        let partner = a
            .layout
            .paired_with
            .and_then(|p| on_face.iter().find(|b| b.id == p).copied());
        match partner {
            Some(b) if (a.azimuth_offset_deg - 90.0).abs() < 1e-6 => {
                plans.push(FieldPlan::EastWest(a, b));
            }
            Some(b) if (b.azimuth_offset_deg - 90.0).abs() < 1e-6 => {}
            _ => plans.push(FieldPlan::Single(a)),
        }
    }
    let layouts = layout_face(&face, &plans, search).map_err(|e| e.command_error())?;
    let mut commands = Vec::new();
    for (plan, layout) in plans.iter().zip(&layouts) {
        match (plan, layout) {
            (FieldPlan::Single(a), FieldLayout::Single(l, _)) => place(a, l, &mut commands),
            (
                FieldPlan::EastWest(p, m),
                FieldLayout::EastWest {
                    plus90, minus90, ..
                },
            ) => {
                place(p, plus90, &mut commands);
                place(m, minus90, &mut commands);
            }
            _ => unreachable!("layout_face answers each plan with its own kind"),
        }
    }
    Ok(Command::Batch { commands })
}

/// The batch that turns a face into one east-west system (ballasted, e.g. K2 D-Dome): the
/// face's other arrays are removed, two halves are created from `template` (its module,
/// mounting system and layout parameters) at +90° and −90° azimuth offset, landscape,
/// tilted at `tilt_deg` on the roof, paired, and the face is laid out. Pair pitch: the
/// template's `row_pitch_m`, else two modules and two gaps (pairs touching but for the gap).
/// One batch: one undo step.
///
/// # Errors
/// The arrays' validation (unknown face, components not frozen…) or the layout engine's.
pub fn plan_east_west(
    project: &Project,
    template: &PanelArray,
    tilt_deg: f64,
    search: Search,
) -> Result<Command, CommandError> {
    let mut commands: Vec<Command> = project
        .arrays
        .iter()
        .filter(|a| a.roof_face_id == template.roof_face_id)
        .map(|a| Command::RemoveArray { id: a.id })
        .collect();
    let half = |offset: f64| PanelArray {
        id: ArrayId::new(),
        orientation: Orientation::Landscape,
        tilt_on_roof_deg: tilt_deg,
        azimuth_offset_deg: offset,
        layout: ArrayLayoutParams {
            rails: None,
            paired_with: None,
            ..template.layout.clone()
        },
        ..template.clone()
    };
    let mut minus90 = half(-90.0);
    let mut plus90 = half(90.0);
    if plus90.layout.row_pitch_m.is_none() {
        let (hu, _) = plus90.half_footprint();
        let pitch = 4.0 * hu + 2.0 * plus90.layout.module_gap_u_m;
        plus90.layout.row_pitch_m = Some(pitch);
        minus90.layout.row_pitch_m = Some(pitch);
    }
    commands.push(Command::UpsertArray {
        array: Box::new(minus90.clone()),
        at: None,
    });
    plus90.layout.paired_with = Some(minus90.id);
    commands.push(Command::UpsertArray {
        array: Box::new(plus90.clone()),
        at: None,
    });
    minus90.layout.paired_with = Some(plus90.id);
    commands.push(Command::UpsertArray {
        array: Box::new(minus90),
        at: None,
    });
    let mut work = project.clone();
    Command::Batch {
        commands: commands.clone(),
    }
    .apply(&mut work)?;
    commands.push(plan_layout(&work, &plus90, search)?);
    Ok(Command::Batch { commands })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pv_model::StressPreset;

    fn bits(p: &Project) -> String {
        serde_json::to_string(p).expect("json")
    }

    #[test]
    fn relayout_after_a_setting_change_is_one_exact_undo() {
        let mut p = StressPreset::Residential1k.build();
        let original = bits(&p);
        let mut a = p.arrays[0].clone();
        a.layout.edge_setback_m = 0.8;
        let before = p.modules.iter().filter(|m| m.array_id == a.id).count();
        let cmd = plan_layout(&p, &a, Search::default()).expect("plan");
        let inverse = cmd.inverse(&p);
        cmd.apply(&mut p).expect("apply");
        p.validate().expect("invariants");
        let after = p.modules.iter().filter(|m| m.array_id == a.id).count();
        assert!(
            after > 0 && after < before,
            "{before} → {after}: wider setbacks, fewer modules"
        );
        let ids: Vec<_> = p
            .modules
            .iter()
            .filter(|m| m.array_id == a.id)
            .map(|m| m.id)
            .collect();
        crate::validate_module_positions(&p, &ids).expect("the layout passes the layout rules");
        inverse.apply(&mut p).expect("undo");
        assert_eq!(bits(&p), original);
    }

    #[test]
    fn a_second_array_on_a_face_keeps_its_distance() {
        let mut p = StressPreset::Residential1k.build();
        let face = p.roof_faces[0].clone();
        // Make room: the first array keeps the left half of the face.
        let mut first = p.arrays[0].clone();
        first.layout.boundary_uv = vec![
            [0.0, 0.0],
            [face.width_m / 2.0, 0.0],
            [face.width_m / 2.0, face.height_m],
            [0.0, face.height_m],
        ];
        plan_layout(&p, &first, Search::default())
            .unwrap()
            .apply(&mut p)
            .unwrap();
        let second = default_array(&face);
        let cmd = plan_layout(&p, &second, Search::default()).expect("plan");
        cmd.apply(&mut p).expect("apply");
        p.validate().expect("invariants");
        let new: Vec<_> = p
            .modules
            .iter()
            .filter(|m| m.array_id == second.id)
            .map(|m| m.id)
            .collect();
        assert!(!new.is_empty(), "the second array got modules");
        let all: Vec<_> = p
            .modules
            .iter()
            .filter(|m| m.array_id == second.id || m.array_id == first.id)
            .map(|m| m.id)
            .collect();
        crate::validate_module_positions(&p, &all).expect("no overlap, distance kept");
    }

    #[test]
    fn layout_errors_are_translatable() {
        let p = StressPreset::Residential1k.build();
        let mut a = p.arrays[0].clone();
        a.layout.row_pitch_m = Some(0.5); // smaller than the module
        let e = plan_layout(&p, &a, Search::default()).expect_err("refused");
        assert_eq!(e.key, keys::LAYOUT_INVALID_PARAMETERS);
    }

    #[test]
    fn east_west_pairs_are_laid_out_together() {
        let mut p = StressPreset::Industrial10k.build();
        let original = bits(&p);
        let mut a = p.arrays[0].clone();
        a.layout.edge_setback_m += 0.5;
        let cmd = plan_layout(&p, &a, Search::default()).expect("plan");
        let Command::Batch { commands } = &cmd else {
            panic!()
        };
        let counts: Vec<usize> = commands
            .iter()
            .filter_map(|c| match c {
                Command::SetArrayModules { modules, .. } => Some(modules.len()),
                _ => None,
            })
            .collect();
        assert_eq!(counts.len(), 2, "both halves");
        assert_eq!(counts[0], counts[1], "one +90° module per −90° module");
        let inverse = cmd.inverse(&p);
        cmd.apply(&mut p).expect("apply");
        p.validate().expect("invariants");
        assert!(
            p.arrays.iter().all(|x| x.layout.row_pitch_m.is_some()),
            "pair pitch stored"
        );
        let ids: Vec<_> = p.modules.iter().map(|m| m.id).collect();
        crate::validate_module_positions(&p, &ids).expect("layout rules");
        inverse.apply(&mut p).expect("undo");
        assert_eq!(bits(&p), original);
    }

    #[test]
    fn maintenance_aisles_cut_both_east_west_halves() {
        let mut p = StressPreset::Industrial10k.build();
        let minus = p
            .arrays
            .iter()
            .find(|a| (a.azimuth_offset_deg + 90.0).abs() < 1e-6 && a.layout.paired_with.is_some())
            .expect("a −90° half")
            .clone();
        let before = p.modules.len();
        let mut a = minus.clone();
        a.layout.block = Some(pv_model::BlockParams {
            max_cols: 5,
            max_rows: 10,
            gap_u_m: 1.2,
            gap_v_m: 1.0,
        });
        let cmd = plan_layout(&p, &a, Search::default()).expect("plan");
        cmd.apply(&mut p).expect("apply");
        p.validate().expect("invariants");
        let partner = minus.layout.paired_with.expect("paired");
        for id in [minus.id, partner] {
            let x = &p.arrays[p.array_index(id).expect("half")];
            assert_eq!(
                x.layout.block, a.layout.block,
                "both halves keep the aisles"
            );
            assert_eq!((x.grid.block_cols, x.grid.block_rows), (5, 10));
        }
        assert!(p.modules.len() < before, "aisles take room");
        // Every fifth pair the step along u grows by the aisle (minus the usual corridor).
        let x = &p.arrays[p.array_index(minus.id).expect("half")];
        let mut us: Vec<f64> = p
            .modules
            .iter()
            .filter(|m| m.array_id == minus.id)
            .map(|m| m.u)
            .collect();
        us.sort_by(f64::total_cmp);
        us.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let pitch = x.grid.pitch_u.abs();
        let wide = us.windows(2).filter(|w| w[1] - w[0] > pitch + 0.5).count();
        assert!(wide >= 1, "aisles along u: {wide}");
        let ids: Vec<_> = p.modules.iter().map(|m| m.id).collect();
        crate::validate_module_positions(&p, &ids).expect("layout rules");
    }

    #[test]
    fn a_face_becomes_one_east_west_system() {
        let mut p = StressPreset::Industrial10k.build();
        let original = bits(&p);
        // A plain coplanar template on the flat roof (no pair, rails, no pitch).
        let face = p.roof_faces[0].clone();
        let mut template = default_array(&face);
        template.module_length_m = p.arrays[0].module_length_m;
        template.module_width_m = p.arrays[0].module_width_m;
        template.module = p.arrays[0].module;
        template.mounting = p.arrays[0].mounting;
        let cmd = plan_east_west(&p, &template, 10.0, Search::default()).expect("plan");
        let inverse = cmd.inverse(&p);
        cmd.apply(&mut p).expect("apply");
        p.validate().expect("invariants");
        let on_face: Vec<&PanelArray> = p
            .arrays
            .iter()
            .filter(|a| a.roof_face_id == face.id)
            .collect();
        assert_eq!(on_face.len(), 2, "the old halves replaced by the new pair");
        let (a, b) = (on_face[0], on_face[1]);
        assert_eq!(a.layout.paired_with, Some(b.id));
        assert_eq!(b.layout.paired_with, Some(a.id));
        assert_eq!(a.azimuth_offset_deg + b.azimuth_offset_deg, 0.0);
        assert!(on_face.iter().all(|x| x.tilt_on_roof_deg == 10.0
            && x.orientation == Orientation::Landscape
            && x.layout.rails.is_none()));
        let count = |id| p.modules.iter().filter(|m| m.array_id == id).count();
        assert!(count(a.id) > 1000, "{}", count(a.id));
        assert_eq!(count(a.id), count(b.id));
        let ids: Vec<_> = p.modules.iter().map(|m| m.id).collect();
        crate::validate_module_positions(&p, &ids).expect("layout rules");
        inverse.apply(&mut p).expect("undo");
        assert_eq!(bits(&p), original);
    }

    #[test]
    fn gaps_implied_by_an_older_grid_are_kept() {
        let mut p = StressPreset::Residential1k.build();
        let a = p.arrays[0].clone();
        assert_eq!(
            a.layout.module_gap_u_m, 0.0,
            "preset built without stored gaps"
        );
        let mut changed = a.clone();
        changed.layout.edge_setback_m = 0.5;
        plan_layout(&p, &changed, Search::default())
            .unwrap()
            .apply(&mut p)
            .unwrap();
        let now = &p.arrays[0];
        assert!(
            (now.layout.module_gap_u_m - MODULE_GAP_M).abs() < 1e-9,
            "{}",
            now.layout.module_gap_u_m
        );
        assert!((now.layout.module_gap_v_m - MODULE_GAP_M).abs() < 1e-9);
        // An explicit 0 entered by the user wins.
        let mut zero = now.clone();
        zero.layout.module_gap_u_m = 0.0;
        plan_layout(&p, &zero, Search::default())
            .unwrap()
            .apply(&mut p)
            .unwrap();
        assert_eq!(p.arrays[0].layout.module_gap_u_m, 0.0);
    }
}
