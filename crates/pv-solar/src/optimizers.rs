//! Module optimizers against shading (B8): the yield of the project's wiring without any
//! optimizer, with optimizers on the shaded modules only, and on every module, so their
//! gain can be weighed against their price.
//!
//! "Shaded" is a module losing at least [`SHADED_NEAR`] of its yearly irradiation to the near
//! shading (buildings, obstacles, rows): the far horizon shades a whole string alike, which
//! optimizers do not help. The optimizer component must already be in the project
//! (adopted); the wiring is the project's, only the optimizers change.

use std::collections::HashSet;

use pv_model::{ComponentId, ModuleRef, ModuleState, Project, Wiring};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::module_shading::module_shading;

use crate::{simulate, NotSimulated, SimulationAssumptions};

/// Near shading from which a module counts as shaded [-].
pub const SHADED_NEAR: f64 = 0.05;
/// Near shading (mean over the modules) from which optimizers are worth a look [-].
pub const WORTH_A_LOOK: f64 = 0.02;

/// Which modules get an optimizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OptimizerScope {
    /// The modules losing at least [`SHADED_NEAR`] to the near shading.
    Shaded,
    /// Every module of the strings.
    All,
}

/// The project with optimizers on some modules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OptimizerCase {
    pub scope: OptimizerScope,
    pub optimizers: u32,
    pub ac_energy_kwh: f64,
    /// Over the wiring without optimizers [kWh/year].
    pub gain_kwh: f64,
}

/// Yields with and without optimizers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OptimizerYields {
    /// Without any optimizer [kWh/year].
    pub base_ac_kwh: f64,
    /// Near shading, mean over the modules weighted by their irradiation [-].
    pub near_shading: f64,
    /// Modules in strings, and those of them counted as shaded.
    pub modules: u32,
    pub shaded_modules: u32,
    /// Optimizers of the project's wiring now.
    pub current_optimizers: u32,
    /// The shaded modules only (when there are some), then every module.
    pub cases: Vec<OptimizerCase>,
}

/// The wiring without any optimizer.
#[must_use]
pub fn without_optimizers(w: &Wiring) -> Wiring {
    let mut w = w.clone();
    for s in &mut w.strings {
        s.optimizer = None;
        s.optimized.clear();
    }
    w
}

/// The wiring with `optimizer` on the modules `pick` keeps (and on no other).
#[must_use]
pub fn with_optimizers(
    w: &Wiring,
    optimizer: ComponentId,
    pick: &dyn Fn(&ModuleRef) -> bool,
) -> Wiring {
    let mut w = without_optimizers(w);
    for s in &mut w.strings {
        let at: Vec<u32> = s
            .modules
            .iter()
            .enumerate()
            .filter(|(_, m)| pick(m))
            .filter_map(|(i, _)| u32::try_from(i).ok())
            .collect();
        if !at.is_empty() {
            s.optimizer = Some(optimizer);
            s.optimized = at;
        }
    }
    w
}

/// The modules counted as shaded, and the near shading (mean over the modules, weighted by
/// their irradiation).
///
/// # Errors
/// No weather or no module to simulate.
pub fn shaded_modules(
    project: &Project,
    albedo: f64,
) -> Result<(HashSet<ModuleRef>, f64), NotSimulated> {
    let shading = module_shading(project, albedo)?;
    let shaded_ids: HashSet<_> = shading
        .modules
        .iter()
        .filter(|m| m.near >= SHADED_NEAR)
        .map(|m| m.module_id)
        .collect();
    let shaded = project
        .modules
        .iter()
        .filter(|m| m.state == ModuleState::Active && shaded_ids.contains(&m.id))
        .map(|m| ModuleRef {
            array: m.array_id,
            row: m.row,
            col: m.col,
        })
        .collect();
    Ok((shaded, shading.near))
}

/// The project's wiring with `optimizer` on the modules of `scope`.
#[must_use]
pub fn scoped_wiring(
    project: &Project,
    optimizer: ComponentId,
    scope: OptimizerScope,
    shaded: &HashSet<ModuleRef>,
) -> Wiring {
    match scope {
        OptimizerScope::Shaded => {
            with_optimizers(&project.wiring, optimizer, &|m| shaded.contains(m))
        }
        OptimizerScope::All => with_optimizers(&project.wiring, optimizer, &|_| true),
    }
}

/// Optimizers of a wiring.
#[must_use]
pub fn optimizer_count(w: &Wiring) -> u32 {
    w.strings
        .iter()
        .filter(|s| s.optimizer.is_some())
        .map(|s| s.optimized.len() as u32)
        .sum()
}

/// The project's yields without optimizers, with `optimizer` on its shaded modules and on
/// all of them.
///
/// # Errors
/// No weather or no module to simulate.
pub fn optimizer_yields(
    project: &Project,
    optimizer: ComponentId,
    assumptions: &SimulationAssumptions,
) -> Result<OptimizerYields, NotSimulated> {
    let (shaded, near_shading) = shaded_modules(project, assumptions.albedo)?;
    let strung: Vec<ModuleRef> = project
        .wiring
        .strings
        .iter()
        .flat_map(|s| s.modules.iter().copied())
        .collect();
    let run = |wiring: &Wiring| -> Result<f64, NotSimulated> {
        let mut p = project.clone();
        p.wiring = wiring.clone();
        Ok(simulate(&p, assumptions)?.ac_energy_kwh)
    };
    let base = run(&without_optimizers(&project.wiring))?;
    let mut cases = Vec::new();
    let shaded_in_strings = strung.iter().filter(|m| shaded.contains(m)).count() as u32;
    let mut scopes = Vec::new();
    if shaded_in_strings > 0 && (shaded_in_strings as usize) < strung.len() {
        scopes.push(OptimizerScope::Shaded);
    }
    if !strung.is_empty() {
        scopes.push(OptimizerScope::All);
    }
    for scope in scopes {
        let wiring = scoped_wiring(project, optimizer, scope, &shaded);
        let ac = run(&wiring)?;
        cases.push(OptimizerCase {
            scope,
            optimizers: optimizer_count(&wiring),
            ac_energy_kwh: ac,
            gain_kwh: ac - base,
        });
    }
    Ok(OptimizerYields {
        base_ac_kwh: base,
        near_shading,
        modules: strung.len() as u32,
        shaded_modules: shaded_in_strings,
        current_optimizers: optimizer_count(&project.wiring),
        cases,
    })
}
