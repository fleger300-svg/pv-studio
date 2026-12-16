//! Bill of materials: the counters of each field (from its layout), then the project's
//! tables (`pv-bom`).
//!
//! Cut-off: rail lengths are rounded to the millimetre (as K2 prints them), so a module moved
//! inside its block leaves the counters unchanged and the bill of materials is not
//! recomputed.

use pv_bom::east_west::{crest_clips, pair_runs, rail_pieces, row_rail_pieces, PairCell};
use pv_bom::{compute_with, Bom, FaceRef, FieldCounts, TopRail};
use pv_graph::{Ctx, Derived, GraphError, Instance};
use pv_model::{Driver, ModuleState};

use super::ballast::Ballast;
use super::components::MountingNode;
use super::layout::{Hardware, StructureNode};
use super::{array_of, kind};
use crate::error::bom_error;
use crate::inputs::{ArrayIn, BuildingIn, CablesIn, FaceIn, ModulesIn, PricingIn, ProjectIndexIn};

fn mm(length_m: f64) -> f64 {
    (length_m * 1000.0).round() / 1000.0
}

kind!(
    /// Counters of a field for its bill of materials.
    FieldCountsNode,
    "array.bom_counts",
    FieldCounts
);

impl Derived for FieldCountsNode {
    fn compute(ctx: &mut Ctx<'_>, i: Instance) -> Result<FieldCounts, GraphError> {
        array_of(i)?;
        let array = ctx.get::<ArrayIn>(i)?;
        let face = ctx.get::<FaceIn>(Instance::Face(array.roof_face_id))?;
        // Tab title as K2 names it: building and roof face (« Bât 9A Toiture Sud »).
        let building = ctx.get::<BuildingIn>(Instance::Building(face.building_id))?;
        let mounting = ctx.get::<MountingNode>(i)?;
        let parts = mounting
            .as_ref()
            .as_ref()
            // Rails in the bar length the field chose.
            .map(|m| m.parts_for_rail_length(array.layout.rail_stock_length_m))
            .unwrap_or_default();
        let mut counts = FieldCounts {
            face: FaceRef {
                id: face.id.0.to_string(),
                name: format!("{} · {}", building.name, face.name),
            },
            modules: 0,
            top_rails: Vec::new(),
            clamp_rails: Vec::new(),
            bottom_rails: Vec::new(),
            climbers: 0,
            fixations: 0,
            ballast_blocks: 0,
            pair_runs: Vec::new(),
            parts,
        };
        // Read only what the rules count (dynamic dependencies): a field without parts does
        // not depend on its layout at all.
        let uses = |f: fn(&Driver) -> bool| counts.parts.iter().any(|p| f(&p.driver));
        let rails = uses(|d| {
            matches!(
                d,
                Driver::Fixation
                    | Driver::Climber
                    | Driver::TopRailEnd
                    | Driver::TopRailInnerJoint
                    | Driver::RailBars { .. }
                    | Driver::RailJoint { .. }
                    | Driver::RailPiece { .. }
            )
        });
        let modules = uses(|d| matches!(d, Driver::Module));
        let blocks = uses(|d| matches!(d, Driver::BallastBlock));
        let runs = uses(|d| matches!(d, Driver::PairRun { .. }));
        // East-west fields: no rails from the hardware, the rail lines follow the pairs.
        let paired = array.layout.paired_with.is_some();
        if rails && !paired {
            if let Some(hw) = ctx.get::<Hardware>(i)?.as_ref() {
                counts.top_rails = hw
                    .rails
                    .top
                    .iter()
                    .zip(&hw.rails.top_modules)
                    .map(|(r, &n)| TopRail {
                        length_m: mm(r.length()),
                        modules: n,
                    })
                    .collect();
                // One-layer systems carry the modules on the bottom rails.
                counts.clamp_rails = if hw.rails.bottom_modules.is_empty() {
                    hw.rails.top_modules.clone()
                } else {
                    hw.rails.bottom_modules.clone()
                };
                // Bottom rails as fixed: possibly lengthened to reach a support line.
                let bottom = hw
                    .fixations
                    .as_ref()
                    .map_or(&hw.rails.bottom, |f| &f.bottom);
                counts.bottom_rails = bottom.iter().map(|r| mm(r.length())).collect();
                counts.climbers = u32::try_from(hw.rails.climbers.len()).unwrap_or(u32::MAX);
                counts.fixations = hw
                    .fixations
                    .as_ref()
                    .map_or(0, |f| u32::try_from(f.count()).unwrap_or(u32::MAX));
            }
        }
        if modules {
            let ms = ctx.get::<ModulesIn>(i)?;
            counts.modules =
                u32::try_from(ms.iter().filter(|m| m.state == ModuleState::Active).count())
                    .unwrap_or(u32::MAX);
        }
        if paired && (runs || rails) {
            if let Some(cells) = paired_cells(ctx, i, &array)? {
                if runs {
                    counts.pair_runs = pair_runs(&cells);
                }
                if rails {
                    // A pair: two modules and the gap at the peak; the pitch holds it.
                    let (hu, _) = array.half_footprint();
                    let pair = 4.0 * hu + array.layout.module_gap_u_m;
                    let pitch = array.layout.row_pitch_m.unwrap_or(pair).max(pair);
                    let clipped = mounting
                        .as_ref()
                        .as_ref()
                        .and_then(|m| m.crest_clips.clone());
                    let pieces = if clipped.is_some() {
                        row_rail_pieces(&cells, pitch, pair)
                    } else {
                        rail_pieces(&cells, pitch, pair)
                    };
                    counts.bottom_rails = pieces.into_iter().map(mm).collect();
                    // Clipped to the sheet: the rails (along `u`) cross the crests, lines
                    // of the face's support grid up the slope. No such grid: no clip
                    // counted (the compatibility check asks for one).
                    if let Some(c) = clipped {
                        let crest = face
                            .support_grid
                            .filter(|g| g.direction == pv_model::SupportDirection::UpSlope)
                            .map_or(0.0, |g| g.spacing_m);
                        counts.fixations = crest_clips(&counts.bottom_rails, crest, c.every_crests);
                    }
                }
            }
        }
        if blocks {
            counts.ballast_blocks = ctx
                .get::<Ballast>(i)?
                .as_ref()
                .as_ref()
                .map_or(0, |b| b.total_blocks);
        }
        Ok(counts)
    }
}

/// The pairs of a paired (east-west) field, read on the half with the smaller id (like the
/// ballast; the other half counts none): cells of either half, with the mounting block of
/// the field (`None` for a cell only the other half has). `None`: not paired, or the other
/// half.
fn paired_cells(
    ctx: &mut Ctx<'_>,
    i: Instance,
    array: &pv_model::PanelArray,
) -> Result<Option<Vec<PairCell>>, GraphError> {
    use std::collections::{BTreeMap, HashMap};
    let Some(partner) = array.layout.paired_with else {
        return Ok(None);
    };
    if partner < array.id {
        return Ok(None);
    }
    let own = ctx.get::<ModulesIn>(i)?;
    let other = ctx.get::<ModulesIn>(Instance::Array(partner))?;
    let field = ctx.get::<StructureNode>(i)?;
    let block_of: HashMap<pv_model::ModuleId, usize> = field
        .module_ids
        .iter()
        .zip(&field.structure.block_of)
        .map(|(id, &b)| (*id, b))
        .collect();
    let mut cells: BTreeMap<(u32, u32), Option<usize>> = BTreeMap::new();
    for m in own.iter().filter(|m| m.state == ModuleState::Active) {
        cells.insert((m.row, m.col), block_of.get(&m.id).copied());
    }
    for m in other.iter().filter(|m| m.state == ModuleState::Active) {
        cells.entry((m.row, m.col)).or_insert(None);
    }
    Ok(Some(
        cells
            .into_iter()
            .map(|((row, col), block)| PairCell { row, col, block })
            .collect(),
    ))
}
kind!(
    /// Bill of materials of the project (watched: recomputed automatically).
    ProjectBom,
    "project.bom",
    Bom
);

impl Derived for ProjectBom {
    fn compute(ctx: &mut Ctx<'_>, _: Instance) -> Result<Bom, GraphError> {
        let index = ctx.get::<ProjectIndexIn>(Instance::Project)?;
        let pricing = ctx.get::<PricingIn>(Instance::Project)?;
        let mut fields = Vec::with_capacity(index.arrays.len());
        for (a, _) in &index.arrays {
            fields.push((*ctx.get::<FieldCountsNode>(Instance::Array(*a))?).clone());
        }
        // Cables: none until a batch sets them (a project without strings has none).
        let cables = ctx
            .get::<CablesIn>(Instance::Project)
            .map(|c| pv_bom::cable_lines(&c))
            .unwrap_or_default();
        // The Total tab's title is translated by the front end.
        compute_with(&fields, &cables, &pricing, "total").map_err(|e| bom_error(&e).into())
    }
}
