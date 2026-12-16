//! PV Studio domain model.
//!
//! Conventions (see also [`units`]):
//! - SI units everywhere (metres). Angles are stored in degrees, as documented on each field,
//!   and converted to radians only inside computations.
//! - World frame: local ENU (x = east, y = north, z = up), centred on the project origin.
//! - Compass azimuth: 0° = north, 90° = east, 180° = south, 270° = west.
//!
//! This crate has no dependency on Tauri or on storage.

pub mod article;
pub mod assumptions;
pub mod command;
pub mod component;
pub mod consumption;
pub mod fingerprint;
pub mod geometry;
pub mod goal;
pub mod ids;
pub mod layout;
pub mod mounting;
pub mod nibt;
pub mod plans;
pub mod pricing;
pub mod project;
pub mod quick;
pub mod quote;
pub mod roof;
pub mod site;
pub mod stress;
pub mod summary;
pub mod units;
pub mod weather;
pub mod wiring;

pub use article::Article;
pub use assumptions::Assumptions;
pub use command::{ChangeSet, Command, CommandError, ErrorParam, ModulePosition, ModuleSlot};
pub use component::{Component, ComponentSnapshot, ComponentSpec};
pub use consumption::{
    Battery, Consumption, ConsumptionSummary, Economics, FeedInTariff, LoadProfile,
    LoadProfileKind, LoadProfileSummary, PriceCurve, PriceCurveSummary, PurchaseTariff,
    QUARTERS_PER_YEAR,
};
pub use fingerprint::fingerprint;
pub use geometry::{Quat, RoofFrame, Vec3};
pub use goal::{Goal, Purpose};
pub use ids::{
    ArrayId, BlobId, BuildingId, ComponentId, InverterId, ModuleId, ProjectId, RoofFaceId, StringId,
};
pub use layout::{
    ArrayLayoutParams, BlockParams, CrossRailSpec, EdgeSetback, ExpansionJointSpec, JointAxis,
    LayoutAnchor, Lifeline, ObstacleKind, RailLayers, RoofEdgeKind, RoofObstacle, RoofOutlineSpec,
    SupportDirection, SupportGridKind, SupportGridSpec,
};
pub use mounting::{
    AeroZoneSpec, BallastSpec, CpEntrySpec, CpSpec, CrestClipSpec, Driver, FixationSpec,
    MembraneKind, MountingSystem, PairCoefficientsSpec, PartRule, RailLayerKind, RailOption,
    RailSectionSpec, RailStatics, WindZone,
};
pub use nibt::{
    AlpsSide, BatteryCoupling, BuildingCategory, Earthing, EvCharger, InstallMethod,
    LightningProtection, NibtSettings, RcdType, SpdType,
};
pub use plans::{NoteKind, PlanNote, PlanRetouches, SheetRetouch};
pub use pricing::{ManufacturerDiscount, Pricing};
pub use project::{
    ArrayGrid, Building, ModuleInstance, ModuleState, Orientation, PanelArray, Project,
    RoofCovering, RoofFace, RoofKind, MODULES_PER_STRING, MODULE_MOUNT_GAP_M, MODULE_THICKNESS_M,
};
pub use quick::{QuickArray, QuickDesign};
pub use quote::{AcBoard, ExtraLine, Lifting, LineOverride, QuoteSettings, StructurePricing};
pub use roof::{rectangle_footprint, EdgeRoof, RoofSpec};
pub use site::{ConsequenceClass, ServiceLifeModel, SiteParams, SnowExposure, TerrainCategory};
pub use stress::StressPreset;
pub use summary::{ArraySummary, ProjectSummary, RoofFaceSummary, WallSummary};
pub use weather::{
    wgs84_to_lv95, DroneSurvey, GeoLocation, Horizon, ProjectSite, ShadingObject,
    ShadingObjectKind, Surroundings, WeatherYear, HOURS_PER_YEAR,
};
pub use wiring::{
    CableRoute, CablingSettings, Containment, DcInstall, Insulation, InverterUnit, LossBasis,
    ModuleRef, PvString, RouteKind, Wiring, WiringSettings,
};
