//! Input batches: what a command changed, extracted on the caller's thread (which owns the
//! project) and applied on the compute thread (which owns the graph).
//!
//! Extraction is proportional to the change: after a module command, only the module lists
//! of the touched arrays are copied.

use std::collections::BTreeSet;

use pv_graph::{Graph, GraphError, Instance};
use pv_model::{
    ArrayId, Building, ChangeSet, ComponentSnapshot, ModuleInstance, PanelArray, Pricing, Project,
    RoofFace,
};

use crate::inputs::{
    ArrayComponentsIn, ArrayIn, BuildingIn, CablesIn, ComponentsIn, FaceIn, ModulesIn, PricingIn,
    ProjectIndex, ProjectIndexIn, SiteIn,
};
use crate::nodes::bom::ProjectBom;
use crate::nodes::summary::FieldStatics;

/// Inputs to set on the graph.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputBatch {
    /// Full syncs only: entities missing from it are forgotten.
    pub index: Option<ProjectIndex>,
    pub buildings: Vec<Building>,
    pub faces: Vec<RoofFace>,
    pub arrays: Vec<PanelArray>,
    pub modules: Vec<(ArrayId, Vec<ModuleInstance>)>,
    /// Full syncs, and commands that changed the pricing.
    pub pricing: Option<Pricing>,
    /// Full syncs, and commands that changed the frozen components.
    pub components: Option<Vec<ComponentSnapshot>>,
    /// Cable to order: every batch of a project with strings (module moves change the
    /// lengths), full syncs always.
    pub cables: Option<Vec<pv_bom::CableRun>>,
}

/// What applying a batch changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Inputs whose value changed.
    pub inputs_changed: usize,
    /// Entities forgotten (deleted from the project).
    pub forgotten: usize,
    /// Arrays among them (their results must disappear from the UI).
    pub forgotten_arrays: Vec<ArrayId>,
}

fn modules_of(project: &Project, array: ArrayId) -> Vec<ModuleInstance> {
    // Modules of one array are contiguous (project invariant).
    project
        .modules
        .iter()
        .skip_while(|m| m.array_id != array)
        .take_while(|m| m.array_id == array)
        .cloned()
        .collect()
}

/// Every input of the project.
#[must_use]
pub fn batch_for_project(project: &Project) -> InputBatch {
    InputBatch {
        index: Some(ProjectIndex {
            buildings: project.buildings.iter().map(|b| b.id).collect(),
            faces: project
                .roof_faces
                .iter()
                .map(|f| (f.id, f.building_id))
                .collect(),
            arrays: project
                .arrays
                .iter()
                .map(|a| (a.id, a.roof_face_id))
                .collect(),
        }),
        buildings: project.buildings.clone(),
        faces: project.roof_faces.clone(),
        arrays: project.arrays.clone(),
        modules: project
            .arrays
            .iter()
            .map(|a| (a.id, modules_of(project, a.id)))
            .collect(),
        pricing: Some(project.pricing.clone()),
        components: Some(project.components.clone()),
        cables: Some(cables_of(project)),
    }
}

/// The cable to order of the project (none without strings).
#[must_use]
pub fn cables_of(project: &Project) -> Vec<pv_bom::CableRun> {
    if project.wiring.strings.is_empty() {
        return Vec::new();
    }
    pv_electrical::cabling::cabling(project)
        .totals
        .into_iter()
        .map(|t| pv_bom::CableRun {
            kind: t.kind,
            cores: t.cores,
            section_mm2: t.section_mm2,
            length_m: t.length_m,
        })
        .collect()
}

/// After a command: the module lists of the arrays it touched. A command that changed
/// entities or renumbered modules sends every input instead (unchanged ones are no-ops, and
/// the index forgets what was removed).
#[must_use]
pub fn batch_for_changes(project: &Project, changes: &ChangeSet) -> InputBatch {
    if !changes.modules_only() {
        return batch_for_project(project);
    }
    let arrays: BTreeSet<ArrayId> = changes
        .module_ids
        .iter()
        .filter_map(|id| project.module(*id))
        .map(|m| m.array_id)
        .collect();
    InputBatch {
        modules: arrays
            .into_iter()
            .map(|a| (a, modules_of(project, a)))
            .collect(),
        pricing: changes.pricing.then(|| project.pricing.clone()),
        components: changes.components.then(|| project.components.clone()),
        cables: (!project.wiring.strings.is_empty()).then(|| cables_of(project)),
        ..InputBatch::default()
    }
}

/// Sets the batch's inputs (unchanged values are no-ops: same fingerprint), forgets deleted
/// entities on a full batch and watches the statics of the batch's arrays.
///
/// # Errors
/// Only if the pipeline kinds are not registered in `graph` (see [`crate::register`]).
pub fn apply_batch(graph: &mut Graph, batch: InputBatch) -> Result<SyncReport, GraphError> {
    let mut report = SyncReport::default();
    if let Some(index) = batch.index {
        let previous = graph
            .get::<ProjectIndexIn>(Instance::Project)
            .map(|p| p.instances())
            .unwrap_or_default();
        let current: BTreeSet<Instance> = index.instances().into_iter().collect();
        for gone in previous.into_iter().filter(|i| !current.contains(i)) {
            report.forgotten += 1;
            if let Instance::Array(a) = gone {
                report.forgotten_arrays.push(a);
            }
            graph.forget(gone);
        }
        report.inputs_changed +=
            usize::from(graph.set_input::<ProjectIndexIn>(Instance::Project, index)?);
        graph.watch::<ProjectBom>(Instance::Project)?;
    }
    let mut changed = 0;
    if let Some(p) = batch.pricing {
        changed += usize::from(graph.set_input::<PricingIn>(Instance::Project, p)?);
    }
    for mut b in batch.buildings {
        let i = Instance::Building(b.id);
        let site = b.site.take();
        changed += usize::from(graph.set_input::<BuildingIn>(i, b)?);
        changed += usize::from(graph.set_input::<SiteIn>(i, site)?);
    }
    for f in batch.faces {
        changed += usize::from(graph.set_input::<FaceIn>(Instance::Face(f.id), f)?);
    }
    if let Some(c) = batch.cables {
        changed += usize::from(graph.set_input::<CablesIn>(Instance::Project, c)?);
    }
    if let Some(c) = batch.components {
        changed += usize::from(graph.set_input::<ComponentsIn>(Instance::Project, c)?);
    }
    for mut a in batch.arrays {
        let i = Instance::Array(a.id);
        let refs = (a.module.take(), a.mounting.take());
        changed += usize::from(graph.set_input::<ArrayIn>(i, a)?);
        changed += usize::from(graph.set_input::<ArrayComponentsIn>(i, refs)?);
        graph.watch::<FieldStatics>(i)?;
    }
    for (a, modules) in batch.modules {
        changed += usize::from(graph.set_input::<ModulesIn>(Instance::Array(a), modules)?);
    }
    report.inputs_changed += changed;
    Ok(report)
}
