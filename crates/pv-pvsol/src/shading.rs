//! PV*SOL's own shading per module, as its 3-D shading analysis left it in the archive:
//!
//! - `Visu3D/DirektAbschattungsgrade.bin`: `i32` module count, `i32` time step [min] (60),
//!   `i32` step count (8760), then step-major `[step][module][3 thirds]` bytes: the share of
//!   the third's beam irradiance shaded [%] (0–100), or one of the [`NIGHT`],
//!   [`BEHIND_HORIZON`], [`BEHIND_PLANE`] codes.
//! - `Visu3D/DiffusAbschattungsgrade.bin`: `i32` module count, then one `i32` per module: the
//!   share of its diffuse irradiance masked [%].
//!
//! The module order is the one of [`ordered_modules`]; PV*SOL's step `h + 1` is PV Studio's
//! weather hour `h`. Both files are caches of PV*SOL's
//! analysis: a missing or malformed one is left out rather than failing the import.

use std::collections::HashMap;

use pv_model::{ModuleId, ModuleRef};
use pv_solar::module_shading::{ExternalBeam, ExternalShading};

use crate::geometry::Scene;
use crate::{ImportOutcome, PvsolFile};

/// The sun is down.
pub const NIGHT: u8 = 254;
/// The sun is behind PV*SOL's horizon profile.
pub const BEHIND_HORIZON: u8 = 253;
/// The sun is behind the module plane.
pub const BEHIND_PLANE: u8 = 252;

/// PV*SOL's shading per module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PvsolModuleShading {
    /// Number of modules.
    pub modules: usize,
    /// Number of hourly steps (8760).
    pub steps: usize,
    /// `[step][module][third]` beam shading [%] or a code.
    direct: Vec<u8>,
    /// Diffuse masked per module [%].
    pub diffuse_pct: Vec<u8>,
}

impl PvsolModuleShading {
    /// Beam shading of the three thirds of `module` at `step`: [%] or a code.
    #[must_use]
    pub fn direct(&self, step: usize, module: usize) -> [u8; 3] {
        let i = (step * self.modules + module) * 3;
        [self.direct[i], self.direct[i + 1], self.direct[i + 2]]
    }
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Reads both files; `None` when one is missing, malformed, or they disagree.
#[must_use]
pub fn parse(direct: &[u8], diffuse: &[u8]) -> Option<PvsolModuleShading> {
    let n = usize::try_from(i32_at(direct, 0)?).ok()?;
    let step_min = i32_at(direct, 4)?;
    let steps = usize::try_from(i32_at(direct, 8)?).ok()?;
    if n == 0 || step_min != 60 || steps != 8760 || direct.len() != 12 + steps * n * 3 {
        return None;
    }
    if usize::try_from(i32_at(diffuse, 0)?).ok()? != n || diffuse.len() != 4 + 4 * n {
        return None;
    }
    let diffuse_pct = (0..n)
        .map(|k| {
            let v = i32_at(diffuse, 4 + 4 * k)?;
            u8::try_from(v).ok().filter(|v| *v <= 100)
        })
        .collect::<Option<Vec<u8>>>()?;
    Some(PvsolModuleShading {
        modules: n,
        steps,
        direct: direct[12..].to_vec(),
        diffuse_pct,
    })
}

/// GUIDs of the scene's modules in PV*SOL's shading order.
#[must_use]
pub fn ordered_modules(scene: &Scene) -> Vec<String> {
    let mut out: Vec<String> = scene
        .formations
        .iter()
        .flat_map(|f| f.modules.iter().map(|m| m.id.clone()))
        .collect();
    for r in &scene.row_formations {
        for row in &r.rows {
            for h in &row.halves {
                out.extend(h.modules.iter().map(|m| m.id.clone()));
            }
        }
    }
    out
}

/// PV*SOL's shading attached to the modules of the imported project.
#[derive(Debug, Clone)]
pub struct ImportedShading<'a> {
    data: &'a PvsolModuleShading,
    index: HashMap<ModuleId, usize>,
    /// Hours added to PV Studio's hour to read PV*SOL's step.
    pub shift: isize,
}

impl ImportedShading<'_> {
    /// Number of imported modules that have a PV*SOL shading.
    #[must_use]
    pub fn matched(&self) -> usize {
        self.index.len()
    }

    /// PV*SOL's index of an imported module.
    #[must_use]
    pub fn index_of(&self, module: ModuleId) -> Option<usize> {
        self.index.get(&module).copied()
    }
}

/// Attaches PV*SOL's shading of `file` to the modules of its import; `None` when the file
/// holds no shading or its module count differs from the scene's.
#[must_use]
pub fn attach<'a>(file: &'a PvsolFile, outcome: &ImportOutcome) -> Option<ImportedShading<'a>> {
    let data = file.module_shading.as_ref()?;
    let order = ordered_modules(file.scene.as_ref()?);
    if order.len() != data.modules {
        return None;
    }
    let by_ref: HashMap<ModuleRef, ModuleId> = outcome
        .project
        .modules
        .iter()
        .map(|m| {
            (
                ModuleRef {
                    array: m.array_id,
                    row: m.row,
                    col: m.col,
                },
                m.id,
            )
        })
        .collect();
    let index = order
        .iter()
        .enumerate()
        .filter_map(|(k, guid)| Some((*by_ref.get(outcome.module_refs.get(guid)?)?, k)))
        .collect();
    Some(ImportedShading {
        data,
        index,
        // PV*SOL's night matches PV Studio's sun one step later (verified on Augsburger: no
        // night hour with the sun above 3°, against 201 without the shift).
        shift: 1,
    })
}

impl ExternalShading for ImportedShading<'_> {
    fn beam(&self, module: ModuleId, hour: usize) -> ExternalBeam {
        let Some(&k) = self.index.get(&module) else {
            return ExternalBeam::Shaded(0.0);
        };
        let Some(step) = hour
            .checked_add_signed(self.shift)
            .filter(|s| *s < self.data.steps)
        else {
            return ExternalBeam::Shaded(0.0);
        };
        let thirds = self.data.direct(step, k);
        if thirds.iter().filter(|&&x| x == BEHIND_HORIZON).count() >= 2 {
            return ExternalBeam::BehindHorizon;
        }
        let shaded: f64 = thirds
            .iter()
            .map(|&x| if x <= 100 { f64::from(x) / 100.0 } else { 0.0 })
            .sum();
        ExternalBeam::Shaded(shaded / 3.0)
    }

    fn diffuse(&self, module: ModuleId) -> f64 {
        self.index
            .get(&module)
            .map_or(0.0, |&k| f64::from(self.data.diffuse_pct[k]) / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(n: i32, values: &[u8], diffuse: &[i32]) -> (Vec<u8>, Vec<u8>) {
        let mut d = Vec::new();
        for x in [n, 60, 8760] {
            d.extend(x.to_le_bytes());
        }
        for _ in 0..8760 {
            d.extend(values);
        }
        let mut f = n.to_le_bytes().to_vec();
        for x in diffuse {
            f.extend(x.to_le_bytes());
        }
        (d, f)
    }

    #[test]
    fn reads_both_files() {
        let (d, f) = files(2, &[0, 50, 100, NIGHT, NIGHT, NIGHT], &[6, 36]);
        let s = parse(&d, &f).unwrap();
        assert_eq!(s.modules, 2);
        assert_eq!(s.direct(17, 0), [0, 50, 100]);
        assert_eq!(s.direct(8759, 1), [NIGHT; 3]);
        assert_eq!(s.diffuse_pct, vec![6, 36]);
    }

    #[test]
    fn refuses_inconsistent_files() {
        let (d, f) = files(2, &[0; 6], &[6, 36]);
        assert!(parse(&d[..d.len() - 1], &f).is_none());
        let (_, f1) = files(1, &[0; 3], &[6]);
        assert!(parse(&d, &f1).is_none());
        let (_, bad) = files(2, &[0; 6], &[6, 140]);
        assert!(parse(&d, &bad).is_none());
    }
}
