//! DC wiring of a project: inverters (frozen inverter components, where they hang, how far
//! their AC line runs), strings (ordered module positions on one tracker of one inverter),
//! the design settings of the checks and those of the cabling (`pv-electrical::cabling`).
//!
//! Strings refer to module *positions* (array, row, col), not to module ids: ids are
//! renumbered when an array is laid out again, positions survive as long as the grid does.
//! A string whose positions no longer hold an active module is reported by the checks
//! (`pv-electrical`), never silently repaired.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::command::{keys, CommandError};
use crate::component::ComponentSpec;
use crate::geometry::Vec3;
use crate::ids::{ArrayId, ComponentId, InverterId, StringId};
use crate::project::Project;

/// Position of a module in its array's grid.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "camelCase")]
pub struct ModuleRef {
    pub array: ArrayId,
    pub row: u32,
    pub col: u32,
}

/// One inverter of the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InverterUnit {
    pub id: InverterId,
    /// Shown on plans and reports (« WR1 », « Onduleur garage »).
    pub name: String,
    /// Frozen inverter component.
    pub component: ComponentId,
    /// Where it hangs (world ENU, m); `None`: not placed, the cabling assumes
    /// [`CablingSettings::default_dc_run_m`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub position: Option<Vec3>,
    /// Length of its AC line to the connection point (main board) [m]; `None`:
    /// [`CablingSettings::default_ac_length_m`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub ac_length_m: Option<f64>,
}

/// A series string of modules on one tracker (MPPT) of an inverter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PvString {
    pub id: StringId,
    pub inverter: InverterId,
    /// Index of the tracker in the inverter's `dc.trackers`.
    pub tracker: u32,
    /// Modules in wiring order (first = plus pole).
    pub modules: Vec<ModuleRef>,
    /// Locked strings are never changed by the automatic stringing.
    #[serde(default)]
    pub locked: bool,
    /// Module optimizer (frozen optimizer component) fitted to the modules at `optimized`,
    /// one per module: each of them works at its own maximum power point.
    #[serde(default)]
    #[specta(optional)]
    pub optimizer: Option<ComponentId>,
    /// Positions in `modules` that carry the optimizer (all of them for a fully optimised
    /// string, some for a partly optimised one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional)]
    pub optimized: Vec<u32>,
    /// Modules in parallel on each optimizer input (PV*SOL's `ModuleInParallel`); `None`:
    /// one module per optimizer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub optimizer_parallel: Option<u32>,
}

impl PvString {
    /// Whether the module at position `i` of the string carries an optimizer.
    #[must_use]
    pub fn is_optimized(&self, i: usize) -> bool {
        self.optimizer.is_some() && self.optimized.iter().any(|&k| k as usize == i)
    }
}

/// Design settings of the electrical checks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WiringSettings {
    /// Lowest cell temperature (open-circuit voltage check) [°C]; −10 °C is the usual Swiss
    /// value of PV*SOL.
    pub min_cell_temp_c: f64,
    /// Highest cell temperature (lower MPP voltage check) [°C].
    pub max_cell_temp_c: f64,
    /// Acceptable DC/AC power ratio of an inverter (installed Wp / AC W).
    pub dc_ac_min: f64,
    pub dc_ac_max: f64,
    /// Voltage factor of the string plan table (`Voc × kT`, 1.15 on the reference plan).
    pub voc_factor: f64,
}

impl Default for WiringSettings {
    fn default() -> Self {
        Self {
            min_cell_temp_c: -10.0,
            max_cell_temp_c: 70.0,
            dc_ac_min: 0.9,
            dc_ac_max: 1.3,
            voc_factor: 1.15,
        }
    }
}

/// How the solar cables run on the roof (KBE Solar DB+ / EN 50618 capacity columns).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DcInstall {
    /// Single cable in free air.
    Air,
    /// Single cable on a surface.
    Surface,
    /// The two loaded cables touching, on a surface.
    #[default]
    Touching,
    /// In a duct in the ground.
    Soil,
}

/// Insulation of the AC cable (sets its capacity column and its resistance).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Insulation {
    /// Halogen free, 70 °C.
    Hf70,
    /// Halogen free, 90 °C (FG16M16, Younergy's AC cable).
    #[default]
    Hf90,
    Xlpe,
    Pvc,
    Rubber70,
    Rubber85,
}

/// What the loss limits of the cables apply to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LossBasis {
    /// Loss at STC (DC: `I_MPP` at STC; AC: the line's maximum current).
    #[default]
    Stc,
    /// Real loss over the year: the STC loss times the annual factor (the loss grows with
    /// the square of the current, which is mostly well below STC).
    Annual,
}

/// What carries the DC cables of an inverter from the roof to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Containment {
    /// Corrugated PE tube in the building.
    #[default]
    Tube,
    /// Corrugated PE tube buried in a trench.
    TubeInGround,
    /// Open mesh tray (Lanz).
    MeshTray,
    /// Closed cable duct (Bettermann RKSM / MKSM).
    Duct,
}

/// Design settings of the cabling (cable lengths, sections, protections).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct CablingSettings {
    /// DC (solar cable) sections offered, smallest first [mm²].
    pub dc_sections_mm2: Vec<f64>,
    /// Highest loss of a string cable [%] on the [`Self::loss_basis`] (Younergy: 3 %).
    pub max_dc_drop_pct: f64,
    /// Highest loss of an inverter's AC line [%] on the [`Self::loss_basis`] (Younergy: 4 %).
    pub max_ac_drop_pct: f64,
    /// Highest loss on a string's whole path, its cable and its inverter's AC line [%]
    /// (default: the two limits added, so not binding).
    pub max_total_drop_pct: f64,
    /// What the loss limits apply to: STC or the real loss over the year.
    pub loss_basis: LossBasis,
    /// Real (annual) loss over the STC loss [-] (PVsyst rule of thumb: 0.5).
    pub annual_loss_factor: f64,
    /// Added to every routed length (bends, slack, vertical runs not modelled) [%].
    pub routing_reserve_pct: f64,
    /// One-way run from a string to an inverter that is not placed [m].
    pub default_dc_run_m: f64,
    /// AC line of an inverter whose length is not given [m].
    pub default_ac_length_m: f64,
    /// Highest series fuse of the modules (reverse current rating) when the datasheet gives
    /// none [A].
    pub module_max_fuse_a: f64,
    /// The building has an external lightning protection system (surge protection type 1,
    /// larger bonding conductor).
    pub lightning_protection: bool,
    /// How the solar cables run on the roof.
    pub dc_install: DcInstall,
    /// Air temperature around the solar cables on the roof [°C].
    pub dc_ambient_c: f64,
    /// What carries an inverter's DC cables from the roof to it.
    pub containment: Containment,
    /// Air (ground for a buried tube) temperature along the containment [°C].
    pub containment_ambient_c: f64,
    /// Insulation of the AC cables (their installation method, temperature and grouping are
    /// the NIBT site facts).
    pub ac_insulation: Insulation,
    /// Where the main distribution board hangs (world ENU, m): the end of the proposed AC
    /// routes. `None`: not placed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub board_position: Option<Vec3>,
}

impl Default for CablingSettings {
    fn default() -> Self {
        Self {
            dc_sections_mm2: vec![4.0, 6.0, 10.0, 16.0],
            max_dc_drop_pct: 3.0,
            max_ac_drop_pct: 4.0,
            max_total_drop_pct: 7.0,
            loss_basis: LossBasis::Stc,
            annual_loss_factor: 0.5,
            routing_reserve_pct: 15.0,
            default_dc_run_m: 15.0,
            default_ac_length_m: 10.0,
            module_max_fuse_a: 20.0,
            lightning_protection: false,
            dc_install: DcInstall::Touching,
            dc_ambient_c: 55.0,
            containment: Containment::Tube,
            containment_ambient_c: 30.0,
            ac_insulation: Insulation::Hf90,
            board_position: None,
        }
    }
}

impl CablingSettings {
    fn valid(&self) -> bool {
        let positive = |x: f64| x.is_finite() && x > 0.0;
        !self.dc_sections_mm2.is_empty()
            && self
                .dc_sections_mm2
                .iter()
                .all(|&a| positive(a) && a <= 240.0)
            && self.dc_sections_mm2.windows(2).all(|w| w[0] < w[1])
            && positive(self.max_dc_drop_pct)
            && self.max_dc_drop_pct <= 10.0
            && positive(self.max_ac_drop_pct)
            && self.max_ac_drop_pct <= 10.0
            && positive(self.max_total_drop_pct)
            && self.max_total_drop_pct <= 20.0
            && positive(self.annual_loss_factor)
            && self.annual_loss_factor <= 1.0
            && self.routing_reserve_pct.is_finite()
            && (0.0..=100.0).contains(&self.routing_reserve_pct)
            && self.default_dc_run_m.is_finite()
            && (0.0..=1000.0).contains(&self.default_dc_run_m)
            && self.default_ac_length_m.is_finite()
            && (0.0..=1000.0).contains(&self.default_ac_length_m)
            && positive(self.module_max_fuse_a)
            && self.dc_ambient_c.is_finite()
            && (-30.0..=90.0).contains(&self.dc_ambient_c)
            && self.containment_ambient_c.is_finite()
            && (-30.0..=90.0).contains(&self.containment_ambient_c)
            && self
                .board_position
                .is_none_or(|p| p.iter().all(|x| x.is_finite()))
    }
}

/// What a cable route carries.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "camelCase")]
pub enum RouteKind {
    /// The DC cables of an inverter's strings, from the modules' field to the inverter.
    Dc,
    /// The AC line of an inverter, from the inverter to the main board.
    Ac,
}

/// A cable route drawn by hand (cable tray, tube): the path the cables of one inverter
/// follow. An inverter without a drawn route gets the proposed one (`pv-electrical`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CableRoute {
    pub inverter: InverterId,
    pub kind: RouteKind,
    /// Polyline (world ENU, m). DC: from the far end of the field to the inverter; AC:
    /// from the inverter to the main board.
    pub points: Vec<Vec3>,
}

/// Inverters, strings and settings of a project.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Wiring {
    pub inverters: Vec<InverterUnit>,
    pub strings: Vec<PvString>,
    #[serde(default)]
    pub settings: WiringSettings,
    #[serde(default)]
    pub cabling: CablingSettings,
    /// Site facts for the NIBT protections and the single-line diagram.
    #[serde(default)]
    pub nibt: crate::nibt::NibtSettings,
    /// Cable routes drawn by hand, at most one per inverter and kind (a route of an inverter
    /// that no longer exists is ignored).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional)]
    pub routes: Vec<CableRoute>,
}

impl Wiring {
    /// The route of `kind` drawn for `inverter`.
    #[must_use]
    pub fn route(&self, inverter: InverterId, kind: RouteKind) -> Option<&CableRoute> {
        self.routes
            .iter()
            .find(|r| r.inverter == inverter && r.kind == kind)
    }

    /// Components the wiring refers to.
    #[must_use]
    pub fn component_ids(&self) -> Vec<ComponentId> {
        let mut ids: Vec<ComponentId> = self
            .inverters
            .iter()
            .map(|i| i.component)
            .chain(self.strings.iter().filter_map(|s| s.optimizer))
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// Structural validity against `project` (dangling module positions are allowed: the
    /// checks report them).
    ///
    /// # Errors
    /// [`keys::ENTITY_INVALID`] / [`keys::ENTITY_REFERENCE`] / component errors, with the
    /// offending field.
    pub fn validate(&self, project: &Project) -> Result<(), CommandError> {
        let invalid =
            |field: &str| CommandError::new(keys::ENTITY_INVALID).with_text("field", field);
        let s = &self.settings;
        if ![
            s.min_cell_temp_c,
            s.max_cell_temp_c,
            s.dc_ac_min,
            s.dc_ac_max,
            s.voc_factor,
        ]
        .iter()
        .all(|x| x.is_finite())
            || s.min_cell_temp_c >= s.max_cell_temp_c
            || !(-60.0..=40.0).contains(&s.min_cell_temp_c)
            || !(0.0..=120.0).contains(&s.max_cell_temp_c)
            || s.dc_ac_min <= 0.0
            || s.dc_ac_min >= s.dc_ac_max
            || !(1.0..=1.5).contains(&s.voc_factor)
        {
            return Err(invalid("settings"));
        }
        if !self.cabling.valid() {
            return Err(invalid("cabling"));
        }
        if let Some(field) = self.nibt.invalid_field() {
            return Err(invalid(field));
        }
        let mut ids = Vec::new();
        for inv in &self.inverters {
            if ids.contains(&inv.id) {
                return Err(invalid("inverter"));
            }
            if inv
                .position
                .is_some_and(|p| p.iter().any(|x| !x.is_finite()))
                || inv
                    .ac_length_m
                    .is_some_and(|l| !l.is_finite() || !(0.0..=1000.0).contains(&l))
            {
                return Err(invalid("inverter"));
            }
            ids.push(inv.id);
            let Some(snap) = project.component(inv.component) else {
                return Err(CommandError::new(keys::COMPONENT_UNKNOWN)
                    .with_text("id", inv.component.to_string()));
            };
            if !matches!(snap.component.spec, ComponentSpec::Inverter(_)) {
                return Err(CommandError::new(keys::COMPONENT_WRONG_FAMILY)
                    .with_text("id", inv.component.to_string()));
            }
        }
        let mut kinds = Vec::new();
        for r in &self.routes {
            if r.points.len() < 2
                || r.points.iter().flatten().any(|x| !x.is_finite())
                || kinds.contains(&(r.inverter, r.kind))
            {
                return Err(invalid("route"));
            }
            kinds.push((r.inverter, r.kind));
        }
        let mut string_ids = Vec::new();
        let mut used = std::collections::HashSet::new();
        for s in &self.strings {
            if string_ids.contains(&s.id) || s.modules.is_empty() {
                return Err(invalid("string"));
            }
            string_ids.push(s.id);
            let Some(inv) = self.inverters.iter().find(|i| i.id == s.inverter) else {
                return Err(CommandError::new(keys::ENTITY_REFERENCE).with_text("kind", "inverter"));
            };
            let trackers = project
                .component(inv.component)
                .and_then(|c| match &c.component.spec {
                    ComponentSpec::Inverter(i) => Some(i.dc.trackers.len()),
                    _ => None,
                })
                .unwrap_or(0);
            if s.tracker as usize >= trackers {
                return Err(invalid("tracker"));
            }
            for m in &s.modules {
                if !used.insert(*m) {
                    return Err(invalid("modules"));
                }
            }
            match s.optimizer {
                Some(o) => {
                    let Some(snap) = project.component(o) else {
                        return Err(CommandError::new(keys::COMPONENT_UNKNOWN)
                            .with_text("id", o.to_string()));
                    };
                    if !matches!(snap.component.spec, ComponentSpec::Optimizer(_)) {
                        return Err(CommandError::new(keys::COMPONENT_WRONG_FAMILY)
                            .with_text("id", o.to_string()));
                    }
                    let mut seen = std::collections::HashSet::new();
                    if s.optimized.is_empty()
                        || s.optimized
                            .iter()
                            .any(|&k| k as usize >= s.modules.len() || !seen.insert(k))
                    {
                        return Err(invalid("optimized"));
                    }
                }
                None if !s.optimized.is_empty() => return Err(invalid("optimized")),
                None => {}
            }
        }
        Ok(())
    }
}
