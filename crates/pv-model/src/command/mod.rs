//! Commands: the only way to change a [`Project`]. Every command is serialisable, validated
//! atomically (nothing changes on error) and has an inverse computed *before* it is applied.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::component::ComponentSnapshot;
use crate::ids::{ArrayId, BuildingId, ComponentId, ModuleId, RoofFaceId};
use crate::project::{Building, ModuleState, PanelArray, Project, RoofFace};

mod batch;
mod components;
mod entities;
mod modules;
mod pricing;
pub mod site;
mod structure;
mod wiring;

/// i18n keys of every error the back-end can return. The front-end translates them; never
/// show raw keys. A test checks that each key exists in `packages/locales/en.json`.
pub mod keys {
    pub const OUT_OF_ROOF: &str = "errors.module.outOfRoof";
    pub const UNKNOWN_MODULE: &str = "errors.module.unknown";
    pub const INVALID_NUMBER: &str = "errors.command.invalidNumber";
    pub const INVALID_DISCOUNT: &str = "errors.command.invalidDiscount";
    pub const MISMATCHED_LENGTHS: &str = "errors.command.mismatchedLengths";
    pub const NOTHING_TO_UNDO: &str = "errors.history.nothingToUndo";
    pub const NOTHING_TO_REDO: &str = "errors.history.nothingToRedo";
    pub const PROJECT_NOT_OPEN: &str = "errors.project.notOpen";
    pub const STORE_ALREADY_EXISTS: &str = "errors.store.alreadyExists";
    pub const STORE_NEWER_SCHEMA: &str = "errors.store.newerSchema";
    pub const STORE_FAILURE: &str = "errors.store.failure";
    pub const INVALID_REPORT: &str = "errors.bench.invalidReport";
    /// Layout validation (pv-layout).
    pub const LAYOUT_EDGE_SETBACK: &str = "errors.layout.edgeSetback";
    pub const LAYOUT_OBSTACLE_OVERLAP: &str = "errors.layout.obstacleOverlap";
    pub const LAYOUT_OBSTACLE_CLEARANCE: &str = "errors.layout.obstacleClearance";
    pub const LAYOUT_MODULE_OVERLAP: &str = "errors.layout.moduleOverlap";
    pub const LAYOUT_ARRAY_DISTANCE: &str = "errors.layout.arrayDistance";
    pub const LAYOUT_INVALID_OUTLINE: &str = "errors.layout.invalidOutline";
    pub const LAYOUT_INVALID_PARAMETERS: &str = "errors.layout.invalidParameters";
    /// Statics (pv-pipeline / pv-statics).
    pub const STATICS_SITE_MISSING: &str = "errors.statics.siteMissing";
    pub const STATICS_MOUNTING_MISSING: &str = "errors.statics.mountingMissing";
    pub const STATICS_OUT_OF_RANGE: &str = "errors.statics.outOfRange";
    pub const STATICS_MISSING_COEFFICIENT: &str = "errors.statics.missingCoefficient";
    pub const STATICS_UNSUPPORTED: &str = "errors.statics.unsupported";
    pub const STATICS_NO_SUPPORT_GRID: &str = "errors.statics.noSupportGrid";
    pub const STATICS_EAST_WEST_UNPAIRED: &str = "errors.statics.eastWestUnpaired";
    pub const STATICS_INTERNAL: &str = "errors.statics.internal";
    /// Bill of materials (pv-bom).
    pub const BOM_ZERO_PACK: &str = "errors.bom.zeroPack";
    pub const BOM_INVALID_PIECE: &str = "errors.bom.invalidPiece";
    pub const BOM_INVALID_STOCK: &str = "errors.bom.invalidStock";
    pub const BOM_INVALID_DISCOUNT: &str = "errors.bom.invalidDiscount";
    pub const BOM_STALE: &str = "errors.bom.stale";
    /// Entity commands (buildings, roof faces, arrays).
    pub const ENTITY_UNKNOWN: &str = "errors.entity.unknown";
    pub const ENTITY_REFERENCE: &str = "errors.entity.reference";
    pub const ENTITY_INVALID: &str = "errors.entity.invalid";
    /// Roof generation (pv-roof).
    pub const ROOF_REENTRANT_CORNER: &str = "errors.roof.reentrantCorner";
    /// Component library (pv-model `component`, pv-library).
    pub const COMPONENT_INVALID: &str = "errors.component.invalid";
    pub const COMPONENT_UNKNOWN: &str = "errors.component.unknown";
    pub const COMPONENT_WRONG_FAMILY: &str = "errors.component.wrongFamily";
    pub const COMPONENT_DRIVER_MISMATCH: &str = "errors.component.driverMismatch";
    pub const COMPONENT_STOCK_MISMATCH: &str = "errors.component.stockMismatch";
    pub const COMPONENT_INVALID_DATE: &str = "errors.component.invalidDate";
    pub const COMPAT_FRAME_HEIGHT: &str = "errors.component.frameHeight";
    pub const COMPAT_SUPPORT: &str = "errors.component.support";
    pub const COMPAT_COVERING: &str = "errors.component.covering";
    pub const COMPAT_MODULE_SIZE: &str = "errors.component.moduleSize";
    pub const COMPONENT_STALE_REVISION: &str = "errors.component.staleRevision";
    pub const COMPONENT_EXISTS: &str = "errors.component.exists";
    /// Copilot (pv-copilot): datasheet extraction.
    pub const COPILOT_NO_KEY: &str = "errors.copilot.noKey";
    pub const COPILOT_NO_OLLAMA_KEY: &str = "errors.copilot.noOllamaKey";
    pub const COPILOT_NETWORK: &str = "errors.copilot.network";
    pub const COPILOT_HTTP: &str = "errors.copilot.http";
    pub const COPILOT_REFUSED: &str = "errors.copilot.refused";
    pub const COPILOT_TRUNCATED: &str = "errors.copilot.truncated";
    pub const COPILOT_INVALID: &str = "errors.copilot.invalid";
    pub const COPILOT_INCOMPLETE: &str = "errors.copilot.incomplete";
    pub const COPILOT_TOO_LARGE: &str = "errors.copilot.tooLarge";
    /// A PVsyst file (`.PAN` / `.OND`) that cannot be read.
    pub const PVSYST_INVALID: &str = "errors.pvsyst.invalid";
    /// Project variants.
    pub const VARIANT_UNKNOWN: &str = "errors.variant.unknown";
    pub const VARIANT_ACTIVE: &str = "errors.variant.active";
    pub const VARIANT_NAME_EMPTY: &str = "errors.variant.nameEmpty";
    /// Site data (geo.admin.ch, MeteoSwiss).
    pub const SITE_NETWORK: &str = "errors.site.network";
    pub const SITE_NO_LOCATION: &str = "errors.site.noLocation";
    pub const SITE_NO_WEATHER: &str = "errors.site.noWeather";
    pub const SITE_NO_BUILDING: &str = "errors.site.noBuilding";
    pub const SITE_NO_SURVEY: &str = "errors.site.noSurvey";
    pub const SITE_NO_ROOF: &str = "errors.site.noRoof";
    pub const SITE_NOT_REGISTERED: &str = "errors.site.notRegistered";
    pub const TARIFF_NONE: &str = "errors.tariff.none";
    pub const OPTIMIZERS_NO_STRINGS: &str = "errors.optimizers.noStrings";
    pub const SITE_MODEL_UNREADABLE: &str = "errors.site.modelUnreadable";
    pub const SITE_MODEL_NOT_PLACED: &str = "errors.site.modelNotPlaced";
    /// Drone photogrammetry (pv-survey, external tools).
    pub const DRONE_NO_TOOLS: &str = "errors.drone.noTools";
    pub const DRONE_NO_PHOTOS: &str = "errors.drone.noPhotos";
    pub const DRONE_FAILED: &str = "errors.drone.failed";
    pub const DRONE_NOT_REGISTERED: &str = "errors.drone.notRegistered";
    pub const DRONE_BUSY: &str = "errors.drone.busy";
    pub const DRONE_CANCELLED: &str = "errors.drone.cancelled";
    pub const DRONE_DOWNLOAD: &str = "errors.drone.download";
    /// Yield simulation (pv-solar).
    pub const YIELD_NO_WEATHER: &str = "errors.yield.noWeather";
    pub const YIELD_NO_MODULES: &str = "errors.yield.noModules";
    /// Consumption study (pv-storage).
    pub const CONSUMPTION_NO_PROFILE: &str = "errors.consumption.noProfile";
    pub const CONSUMPTION_NO_DATA: &str = "errors.consumption.noData";
    pub const CONSUMPTION_TOO_SHORT: &str = "errors.consumption.tooShort";
    pub const CONSUMPTION_NOT_BATTERY: &str = "errors.consumption.notBattery";
    /// Quote (pv-quote).
    pub const QUOTE_INVALID: &str = "errors.quote.invalid";
    pub const QUOTE_NO_CATALOG: &str = "errors.quote.noCatalog";
    pub const QUOTE_WORKBOOK: &str = "errors.quote.workbook";
    /// Quick design (fields typed in by hand).
    pub const QUICK_INVALID: &str = "errors.quick.invalid";
    /// Simulation assumptions.
    pub const ASSUMPTIONS_INVALID: &str = "errors.assumptions.invalid";
    /// API key (pv-secrets).
    pub const SECRETS_FORMAT: &str = "errors.secrets.format";
    pub const SECRETS_UNAVAILABLE: &str = "errors.secrets.unavailable";

    /// All keys, for the locale consistency test.
    pub const ALL: &[&str] = &[
        OUT_OF_ROOF,
        UNKNOWN_MODULE,
        INVALID_NUMBER,
        INVALID_DISCOUNT,
        MISMATCHED_LENGTHS,
        NOTHING_TO_UNDO,
        NOTHING_TO_REDO,
        PROJECT_NOT_OPEN,
        STORE_ALREADY_EXISTS,
        STORE_NEWER_SCHEMA,
        STORE_FAILURE,
        INVALID_REPORT,
        LAYOUT_EDGE_SETBACK,
        LAYOUT_OBSTACLE_OVERLAP,
        LAYOUT_OBSTACLE_CLEARANCE,
        LAYOUT_MODULE_OVERLAP,
        LAYOUT_ARRAY_DISTANCE,
        LAYOUT_INVALID_OUTLINE,
        LAYOUT_INVALID_PARAMETERS,
        STATICS_SITE_MISSING,
        STATICS_MOUNTING_MISSING,
        STATICS_OUT_OF_RANGE,
        STATICS_MISSING_COEFFICIENT,
        STATICS_UNSUPPORTED,
        STATICS_NO_SUPPORT_GRID,
        STATICS_EAST_WEST_UNPAIRED,
        STATICS_INTERNAL,
        BOM_ZERO_PACK,
        BOM_INVALID_PIECE,
        BOM_INVALID_STOCK,
        BOM_INVALID_DISCOUNT,
        BOM_STALE,
        ENTITY_UNKNOWN,
        ENTITY_REFERENCE,
        ENTITY_INVALID,
        ROOF_REENTRANT_CORNER,
        COMPONENT_INVALID,
        COMPONENT_UNKNOWN,
        COMPONENT_WRONG_FAMILY,
        COMPONENT_DRIVER_MISMATCH,
        COMPONENT_STOCK_MISMATCH,
        COMPONENT_INVALID_DATE,
        COMPAT_FRAME_HEIGHT,
        COMPAT_SUPPORT,
        COMPAT_COVERING,
        COMPAT_MODULE_SIZE,
        COMPONENT_STALE_REVISION,
        COMPONENT_EXISTS,
        COPILOT_NO_KEY,
        COPILOT_NO_OLLAMA_KEY,
        COPILOT_NETWORK,
        COPILOT_HTTP,
        COPILOT_REFUSED,
        COPILOT_TRUNCATED,
        COPILOT_INVALID,
        COPILOT_INCOMPLETE,
        COPILOT_TOO_LARGE,
        PVSYST_INVALID,
        VARIANT_UNKNOWN,
        VARIANT_ACTIVE,
        VARIANT_NAME_EMPTY,
        SECRETS_FORMAT,
        SECRETS_UNAVAILABLE,
        SITE_NETWORK,
        TARIFF_NONE,
        OPTIMIZERS_NO_STRINGS,
        SITE_NO_LOCATION,
        SITE_NO_WEATHER,
        SITE_NO_BUILDING,
        SITE_NO_SURVEY,
        SITE_NO_ROOF,
        SITE_NOT_REGISTERED,
        DRONE_NO_TOOLS,
        DRONE_NO_PHOTOS,
        DRONE_FAILED,
        DRONE_NOT_REGISTERED,
        DRONE_BUSY,
        DRONE_CANCELLED,
        DRONE_DOWNLOAD,
        YIELD_NO_WEATHER,
        YIELD_NO_MODULES,
        CONSUMPTION_NO_PROFILE,
        CONSUMPTION_NO_DATA,
        CONSUMPTION_TOO_SHORT,
        CONSUMPTION_NOT_BATTERY,
        QUOTE_INVALID,
        QUOTE_NO_CATALOG,
        QUOTE_WORKBOOK,
        QUICK_INVALID,
        ASSUMPTIONS_INVALID,
    ];
}

/// Exact position of one module, used by [`Command::SetModulePositions`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct ModulePosition {
    pub id: ModuleId,
    pub u: f64,
    pub v: f64,
}

/// One module of an array, without its id (ids are assigned canonically, see
/// [`Project::compact_modules`]). Used by [`Command::SetArrayModules`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModuleSlot {
    pub row: u32,
    pub col: u32,
    pub u: f64,
    pub v: f64,
    pub state: ModuleState,
    pub string_index: u32,
}

/// A serialisable model change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type")]
pub enum Command {
    /// Translates modules in their roof's `(u, v)` frame, metres.
    MoveModules {
        ids: Vec<ModuleId>,
        du: f64,
        dv: f64,
    },
    /// Marks modules as removed (they keep their slot and GPU instance index).
    RemoveModules { ids: Vec<ModuleId> },
    /// Marks removed modules as active again.
    RestoreModules { ids: Vec<ModuleId> },
    /// Sets exact module positions. Used as the inverse of `MoveModules` so that undo
    /// restores the original coordinates bit for bit (`(u + du) - du != u` in floating point).
    SetModulePositions { positions: Vec<ModulePosition> },
    /// Sets (`Some`) or removes (`None`) the discount of a manufacturer on the whole project.
    SetDiscount {
        manufacturer: String,
        rate: Option<f64>,
    },
    /// Replaces the building with the same id, or inserts it at `at` (clamped; `None`: last).
    UpsertBuilding {
        building: Box<Building>,
        at: Option<u32>,
    },
    /// Removes a building with its roof faces, arrays and modules.
    RemoveBuilding { id: BuildingId },
    /// Replaces the roof face with the same id, or inserts it at `at`.
    UpsertRoofFace {
        face: Box<RoofFace>,
        at: Option<u32>,
    },
    /// Removes a roof face with its arrays and modules.
    RemoveRoofFace { id: RoofFaceId },
    /// Replaces the array with the same id (its modules are kept), or inserts it at `at`.
    UpsertArray {
        array: Box<PanelArray>,
        at: Option<u32>,
    },
    /// Removes an array with its modules; arrays paired with it are unpaired.
    RemoveArray { id: ArrayId },
    /// Replaces all modules of an array. Structural: module ids are renumbered.
    SetArrayModules {
        array_id: ArrayId,
        modules: Vec<ModuleSlot>,
    },
    /// Freezes library components into the project (identical copies already there are
    /// skipped; a different copy with the same id is refused: use `UpdateComponents`).
    AdoptComponents { snapshots: Vec<ComponentSnapshot> },
    /// Removes frozen components no array or system refers to.
    ForgetComponents { ids: Vec<ComponentId> },
    /// Replaces frozen components (accepted update proposals); arrays using an updated
    /// module get its dimensions.
    UpdateComponents { snapshots: Vec<ComponentSnapshot> },
    /// Sets the module and mounting system of an array (checked for compatibility; the
    /// module's dimensions are copied, a newly chosen system brings its rail geometry).
    SetArrayComponents {
        array_id: ArrayId,
        module: Option<ComponentId>,
        mounting: Option<ComponentId>,
    },
    /// Replaces the project's location and weather.
    SetSite {
        site: Box<crate::weather::ProjectSite>,
    },
    /// Replaces the inverters, strings and electrical settings of the project.
    SetWiring { wiring: Box<crate::wiring::Wiring> },
    /// Sets (or, with `None`, removes) the site's load profile.
    SetLoadProfile {
        profile: Option<Box<crate::consumption::LoadProfile>>,
    },
    /// Sets (or removes) the battery.
    SetBattery {
        battery: Option<Box<crate::consumption::Battery>>,
    },
    /// Replaces the economic parameters.
    SetEconomics {
        economics: Box<crate::consumption::Economics>,
    },
    /// Sets (or removes) the imported hourly purchase prices.
    SetPriceCurve {
        curve: Option<Box<crate::consumption::PriceCurve>>,
    },
    /// Sets (or removes) the imported hourly feed-in remuneration.
    SetFeedInCurve {
        curve: Option<Box<crate::consumption::PriceCurve>>,
    },
    /// Replaces the quote settings.
    SetQuote {
        quote: Box<crate::quote::QuoteSettings>,
    },
    /// Replaces the PV fields typed in by hand.
    SetQuick {
        quick: Box<crate::quick::QuickDesign>,
    },
    /// Replaces the assumptions of the yield simulation.
    SetAssumptions {
        assumptions: Box<crate::assumptions::Assumptions>,
    },
    /// Replaces what the project is for.
    SetGoal { goal: crate::goal::Goal },
    /// Replaces the hand retouches of the plans.
    SetPlanRetouches {
        retouches: Box<crate::plans::PlanRetouches>,
    },
    /// Several commands applied as one, all or nothing.
    Batch { commands: Vec<Command> },
}

/// What a command changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSet {
    /// Modules whose position or state changed. Sorted, unique; empty when `structure`.
    pub module_ids: Vec<ModuleId>,
    /// The project's pricing (discounts) changed.
    pub pricing: bool,
    /// The frozen components changed (adopted, updated or forgotten).
    #[serde(default)]
    pub components: bool,
    /// The wiring (inverters, strings, electrical settings) changed.
    #[serde(default)]
    pub wiring: bool,
    /// The project's location or weather changed.
    #[serde(default)]
    pub site: bool,
    /// The consumption, battery or economics changed.
    #[serde(default)]
    pub consumption: bool,
    /// The quote settings changed.
    #[serde(default)]
    pub quote: bool,
    /// The quick design (fields typed in by hand) changed.
    #[serde(default)]
    pub quick: bool,
    /// The simulation assumptions changed.
    #[serde(default)]
    pub assumptions: bool,
    /// What the project is for changed.
    #[serde(default)]
    pub goal: bool,
    /// The hand retouches of the plans changed.
    #[serde(default)]
    pub plans: bool,
    /// Buildings added, changed or removed. Sorted, unique.
    pub buildings: Vec<BuildingId>,
    /// Roof faces added, changed or removed. Sorted, unique.
    pub faces: Vec<RoofFaceId>,
    /// Arrays added, changed or removed. Sorted, unique.
    pub arrays: Vec<ArrayId>,
    /// Modules were added or removed for good: ids were renumbered, every module-indexed
    /// view (GPU buffers, selections) must be rebuilt.
    pub structure: bool,
}

/// Replaces one part of the consumption; the change set says whether it differed.
fn consumption_changed<T: PartialEq>(slot: &mut T, next: T) -> ChangeSet {
    let changed = *slot != next;
    if changed {
        *slot = next;
    }
    ChangeSet {
        consumption: changed,
        ..ChangeSet::default()
    }
}

fn union<T: Ord + Copy>(a: &mut Vec<T>, b: &[T]) {
    a.extend_from_slice(b);
    a.sort_unstable();
    a.dedup();
}

impl ChangeSet {
    /// Module changes only.
    #[must_use]
    pub fn modules(module_ids: Vec<ModuleId>) -> Self {
        Self {
            module_ids,
            ..Self::default()
        }
    }

    /// Whether only module positions / states (and pricing) changed: no entity, no structure.
    #[must_use]
    pub fn modules_only(&self) -> bool {
        !self.structure
            && self.buildings.is_empty()
            && self.faces.is_empty()
            && self.arrays.is_empty()
    }

    /// Accumulates `other` (applied after `self`).
    pub fn merge(&mut self, other: ChangeSet) {
        self.pricing |= other.pricing;
        self.components |= other.components;
        self.wiring |= other.wiring;
        self.site |= other.site;
        self.consumption |= other.consumption;
        self.quote |= other.quote;
        self.quick |= other.quick;
        self.assumptions |= other.assumptions;
        self.goal |= other.goal;
        self.plans |= other.plans;
        self.structure |= other.structure;
        union(&mut self.buildings, &other.buildings);
        union(&mut self.faces, &other.faces);
        union(&mut self.arrays, &other.arrays);
        if self.structure {
            // Ids before a renumbering mean nothing after it: everything is reloaded.
            self.module_ids.clear();
        } else {
            union(&mut self.module_ids, &other.module_ids);
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.module_ids.is_empty()
            && !self.pricing
            && !self.components
            && !self.wiring
            && !self.site
            && !self.consumption
            && !self.quote
            && !self.quick
            && !self.assumptions
            && !self.goal
            && !self.plans
            && self.modules_only()
    }
}

/// A parameter of a translated error message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum ErrorParam {
    Number(f64),
    Text(String),
}

/// A command failure, expressed as an i18n key plus ICU parameters — never as prose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, thiserror::Error)]
#[error("{key}")]
pub struct CommandError {
    pub key: String,
    pub params: BTreeMap<String, ErrorParam>,
}

impl CommandError {
    #[must_use]
    pub fn new(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            params: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn with_number(mut self, name: &str, value: f64) -> Self {
        self.params
            .insert(name.to_owned(), ErrorParam::Number(value));
        self
    }

    #[must_use]
    pub fn with_text(mut self, name: &str, value: impl Into<String>) -> Self {
        self.params
            .insert(name.to_owned(), ErrorParam::Text(value.into()));
        self
    }
}

impl Command {
    /// The command that undoes `self`, computed against the state *before* `apply`.
    #[must_use]
    pub fn inverse(&self, project: &Project) -> Command {
        match self {
            Command::MoveModules { ids, .. } => modules::inverse_move(project, ids),
            Command::SetModulePositions { positions } => {
                modules::inverse_set_positions(project, positions)
            }
            Command::RemoveModules { ids } => modules::inverse_remove(project, ids),
            Command::RestoreModules { ids } => modules::inverse_restore(project, ids),
            Command::SetDiscount { manufacturer, .. } => {
                pricing::inverse_discount(project, manufacturer)
            }
            Command::UpsertBuilding { building, .. } => {
                entities::inverse_upsert_building(project, building)
            }
            Command::RemoveBuilding { id } => entities::inverse_remove_building(project, *id),
            Command::UpsertRoofFace { face, .. } => entities::inverse_upsert_face(project, face),
            Command::RemoveRoofFace { id } => entities::inverse_remove_face(project, *id),
            Command::UpsertArray { array, .. } => entities::inverse_upsert_array(project, array),
            Command::RemoveArray { id } => entities::inverse_remove_array(project, *id),
            Command::SetArrayModules { array_id, .. } => {
                structure::inverse_set_modules(project, *array_id)
            }
            Command::AdoptComponents { snapshots } => components::inverse_adopt(project, snapshots),
            Command::ForgetComponents { ids } => components::inverse_forget(project, ids),
            Command::UpdateComponents { snapshots } => {
                components::inverse_update(project, snapshots)
            }
            Command::SetArrayComponents { array_id, .. } => {
                components::inverse_set_array(project, *array_id)
            }
            Command::SetSite { .. } => Command::SetSite {
                site: Box::new(project.site.clone()),
            },
            Command::SetWiring { .. } => Command::SetWiring {
                wiring: Box::new(project.wiring.clone()),
            },
            Command::SetLoadProfile { .. } => Command::SetLoadProfile {
                profile: project.consumption.profile.clone().map(Box::new),
            },
            Command::SetBattery { .. } => Command::SetBattery {
                battery: project.consumption.battery.clone().map(Box::new),
            },
            Command::SetEconomics { .. } => Command::SetEconomics {
                economics: Box::new(project.consumption.economics.clone()),
            },
            Command::SetPriceCurve { .. } => Command::SetPriceCurve {
                curve: project.consumption.price_curve.clone().map(Box::new),
            },
            Command::SetFeedInCurve { .. } => Command::SetFeedInCurve {
                curve: project.consumption.feed_in_curve.clone().map(Box::new),
            },
            Command::SetQuote { .. } => Command::SetQuote {
                quote: Box::new(project.quote.clone()),
            },
            Command::SetQuick { .. } => Command::SetQuick {
                quick: Box::new(project.quick.clone()),
            },
            Command::SetAssumptions { .. } => Command::SetAssumptions {
                assumptions: Box::new(project.assumptions),
            },
            Command::SetGoal { .. } => Command::SetGoal { goal: project.goal },
            Command::SetPlanRetouches { .. } => Command::SetPlanRetouches {
                retouches: Box::new(project.plans.clone()),
            },
            Command::Batch { commands } => batch::inverse_batch(project, commands),
        }
    }

    /// Validates and applies the command. On error the project is left untouched.
    ///
    /// # Errors
    /// A [`CommandError`] with an i18n key (see [`keys`]).
    pub fn apply(&self, project: &mut Project) -> Result<ChangeSet, CommandError> {
        match self {
            Command::MoveModules { ids, du, dv } => modules::apply_move(project, ids, *du, *dv),
            Command::SetModulePositions { positions } => {
                modules::apply_set_positions(project, positions)
            }
            Command::RemoveModules { ids } => {
                modules::apply_state(project, ids, ModuleState::Active, ModuleState::Removed)
            }
            Command::RestoreModules { ids } => {
                modules::apply_state(project, ids, ModuleState::Removed, ModuleState::Active)
            }
            Command::SetDiscount { manufacturer, rate } => {
                pricing::apply_discount(project, manufacturer, *rate)
            }
            Command::UpsertBuilding { building, at } => {
                entities::apply_upsert_building(project, building, *at)
            }
            Command::RemoveBuilding { id } => entities::apply_remove_building(project, *id),
            Command::UpsertRoofFace { face, at } => entities::apply_upsert_face(project, face, *at),
            Command::RemoveRoofFace { id } => entities::apply_remove_face(project, *id),
            Command::UpsertArray { array, at } => entities::apply_upsert_array(project, array, *at),
            Command::RemoveArray { id } => entities::apply_remove_array(project, *id),
            Command::SetArrayModules { array_id, modules } => {
                structure::apply_set_modules(project, *array_id, modules)
            }
            Command::AdoptComponents { snapshots } => components::apply_adopt(project, snapshots),
            Command::ForgetComponents { ids } => components::apply_forget(project, ids),
            Command::UpdateComponents { snapshots } => components::apply_update(project, snapshots),
            Command::SetArrayComponents {
                array_id,
                module,
                mounting,
            } => components::apply_set_array(project, *array_id, *module, *mounting),
            Command::SetWiring { wiring } => wiring::apply_set_wiring(project, wiring),
            Command::SetLoadProfile { profile } => {
                if let Some(p) = profile {
                    crate::consumption::validate_profile(p)?;
                }
                let next = profile.as_deref().cloned();
                Ok(consumption_changed(&mut project.consumption.profile, next))
            }
            Command::SetBattery { battery } => {
                if let Some(b) = battery {
                    crate::consumption::validate_battery(b)?;
                }
                let next = battery.as_deref().cloned();
                Ok(consumption_changed(&mut project.consumption.battery, next))
            }
            Command::SetEconomics { economics } => {
                crate::consumption::validate_economics(economics)?;
                Ok(consumption_changed(
                    &mut project.consumption.economics,
                    (**economics).clone(),
                ))
            }
            Command::SetPriceCurve { curve } => {
                if let Some(c) = curve {
                    crate::consumption::validate_price_curve(c)?;
                }
                let next = curve.as_deref().cloned();
                Ok(consumption_changed(
                    &mut project.consumption.price_curve,
                    next,
                ))
            }
            Command::SetFeedInCurve { curve } => {
                if let Some(c) = curve {
                    crate::consumption::validate_price_curve(c)?;
                }
                let next = curve.as_deref().cloned();
                Ok(consumption_changed(
                    &mut project.consumption.feed_in_curve,
                    next,
                ))
            }
            Command::SetPlanRetouches { retouches } => {
                crate::plans::validate_retouches(retouches)?;
                let changed = project.plans != **retouches;
                if changed {
                    project.plans = (**retouches).clone();
                }
                Ok(ChangeSet {
                    plans: changed,
                    ..ChangeSet::default()
                })
            }
            Command::SetGoal { goal } => {
                let changed = project.goal != *goal;
                project.goal = *goal;
                Ok(ChangeSet {
                    goal: changed,
                    ..ChangeSet::default()
                })
            }
            Command::SetAssumptions { assumptions } => {
                crate::assumptions::validate_assumptions(assumptions)?;
                let changed = project.assumptions != **assumptions;
                if changed {
                    project.assumptions = **assumptions;
                }
                Ok(ChangeSet {
                    assumptions: changed,
                    ..ChangeSet::default()
                })
            }
            Command::SetQuick { quick } => {
                crate::quick::validate_quick(quick)?;
                let changed = project.quick != **quick;
                if changed {
                    project.quick = (**quick).clone();
                }
                Ok(ChangeSet {
                    quick: changed,
                    ..ChangeSet::default()
                })
            }
            Command::SetQuote { quote } => {
                crate::quote::validate_quote(quote)?;
                let changed = project.quote != **quote;
                if changed {
                    project.quote = (**quote).clone();
                }
                Ok(ChangeSet {
                    quote: changed,
                    ..ChangeSet::default()
                })
            }
            Command::SetSite { site } => {
                site.validate()?;
                let changed = project.site != **site;
                if changed {
                    project.site = (**site).clone();
                }
                Ok(ChangeSet {
                    site: changed,
                    ..ChangeSet::default()
                })
            }
            Command::Batch { commands } => batch::apply_batch(project, commands),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixtures::small_project;

    fn ids(v: &[u32]) -> Vec<ModuleId> {
        v.iter().map(|&i| ModuleId(i)).collect()
    }

    #[test]
    fn move_then_inverse_restores_exact_state() {
        let mut p = small_project();
        let original = p.clone();
        // Values chosen so that (u + du) - du != u in floating point.
        let cmd = Command::MoveModules {
            ids: ids(&[0, 1, 1, 4]),
            du: 0.1,
            dv: 0.2,
        };
        let inv = cmd.inverse(&p);
        let cs = cmd.apply(&mut p).expect("move applies");
        assert_eq!(cs.module_ids, ids(&[0, 1, 4]), "duplicates moved once");
        assert!((p.modules[0].u - original.modules[0].u - 0.1).abs() < 1e-12);
        inv.apply(&mut p).expect("inverse applies");
        assert_eq!(p, original, "bit-exact original state");
        for (a, b) in p.modules.iter().zip(&original.modules) {
            assert_eq!(a.u.to_bits(), b.u.to_bits());
            assert_eq!(a.v.to_bits(), b.v.to_bits());
        }
    }

    #[test]
    fn out_of_roof_move_is_rejected_with_i18n_key() {
        let mut p = small_project();
        let before = p.clone();
        let cmd = Command::MoveModules {
            ids: ids(&[0, 3, 5]),
            du: 0.0,
            dv: 2.5,
        };
        let err = cmd.apply(&mut p).expect_err("must be rejected");
        assert_eq!(err.key, "errors.module.outOfRoof");
        // Row 1 modules (3, 5) leave the 6 m face; row 0 module (0) still fits.
        assert_eq!(err.params.get("count"), Some(&ErrorParam::Number(2.0)));
        assert_eq!(p, before, "nothing changed on error");
    }

    #[test]
    fn unknown_module_is_rejected() {
        let mut p = small_project();
        let err = Command::RemoveModules { ids: ids(&[2, 99]) }
            .apply(&mut p)
            .expect_err("unknown");
        assert_eq!(err.key, keys::UNKNOWN_MODULE);
        assert!(p.modules.iter().all(|m| m.state == ModuleState::Active));
    }

    #[test]
    fn non_finite_delta_is_rejected() {
        let mut p = small_project();
        let err = Command::MoveModules {
            ids: ids(&[0]),
            du: f64::NAN,
            dv: 0.0,
        }
        .apply(&mut p)
        .expect_err("nan");
        assert_eq!(err.key, keys::INVALID_NUMBER);
    }

    #[test]
    fn remove_restore_round_trip() {
        let mut p = small_project();
        Command::RemoveModules { ids: ids(&[1]) }
            .apply(&mut p)
            .expect("pre-remove");
        let original = p.clone();
        let cmd = Command::RemoveModules {
            ids: ids(&[0, 1, 2]),
        };
        let inv = cmd.inverse(&p);
        assert_eq!(
            inv,
            Command::RestoreModules { ids: ids(&[0, 2]) },
            "only active ones"
        );
        let cs = cmd.apply(&mut p).expect("remove");
        assert_eq!(cs.module_ids, ids(&[0, 2]));
        inv.apply(&mut p).expect("restore");
        assert_eq!(p, original);
    }

    #[test]
    fn every_error_key_is_translated() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packages/locales/en.json"
        );
        let en: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("read en.json"))
                .expect("json");
        for key in keys::ALL {
            let found = key.split('.').try_fold(&en, |node, part| node.get(part));
            assert!(
                found.is_some_and(serde_json::Value::is_string),
                "missing translation for {key}"
            );
        }
    }

    #[test]
    fn command_json_round_trip() {
        let cmd = Command::MoveModules {
            ids: ids(&[3, 7]),
            du: -0.5,
            dv: 1.25,
        };
        let json = serde_json::to_string(&cmd).expect("serialise");
        assert_eq!(
            json,
            r#"{"type":"MoveModules","ids":[3,7],"du":-0.5,"dv":1.25}"#
        );
        let back: Command = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back, cmd);
    }

    fn set_discount(rate: Option<f64>) -> Command {
        Command::SetDiscount {
            manufacturer: "K2 Systems".into(),
            rate,
        }
    }

    #[test]
    fn set_discount_applies_and_undoes_exactly() {
        let mut p = small_project();
        let before = p.clone();
        let inverse = set_discount(Some(0.35)).inverse(&p);
        assert_eq!(inverse, set_discount(None));
        let c = set_discount(Some(0.35)).apply(&mut p).expect("apply");
        assert!(c.pricing && c.module_ids.is_empty());
        assert!((p.pricing.rate_for("K2 Systems") - 0.35).abs() < 1e-12);
        // Changing it: the inverse restores the previous rate.
        assert_eq!(
            set_discount(Some(0.4)).inverse(&p),
            set_discount(Some(0.35))
        );
        // The same rate again changes nothing (the store does not journal it).
        assert!(set_discount(Some(0.35))
            .apply(&mut p)
            .expect("same")
            .is_empty());
        inverse.apply(&mut p).expect("undo");
        assert_eq!(p, before);
        // Removing a discount that does not exist changes nothing.
        assert!(set_discount(None).apply(&mut p).expect("none").is_empty());
    }

    #[test]
    fn set_discount_rejects_invalid_rates() {
        let mut p = small_project();
        for rate in [1.0, -0.1, f64::NAN] {
            let e = set_discount(Some(rate)).apply(&mut p).unwrap_err();
            assert_eq!(e.key, keys::INVALID_DISCOUNT);
        }
        assert!(p.pricing.discounts.is_empty());
    }
}
