//! Mounting systems: statics data, layout defaults and the parts they are made of, by
//! reference to [`super::PartSpec`] components.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{non_negative, positive, LengthRange};
use crate::ids::ComponentId;
use crate::layout::{ArrayLayoutParams, SupportGridKind};
use crate::mounting::{BallastSpec, CpSpec, CrestClipSpec, Driver};
use crate::project::RoofCovering;

/// Statics data common to all families.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatics {
    /// Mounting system mass per module, without ballast [kg].
    pub system_mass_per_module_kg: f64,
    /// Loaded area for the pressure coefficients [m²].
    pub loaded_area_m2: f64,
    /// Combination factor ψ₀ for snow, when the manufacturer's tool deviates from SIA 260.
    #[specta(optional)]
    pub psi0_snow: Option<f64>,
    pub cp: CpSpec,
}

/// Structural family, with the data that only exists in that family (a cross-rail system has
/// rails and no ballast, a ballasted system the reverse).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum MountingStructure {
    /// Top rails on bottom rails, fixed to the roof (coplanar fields).
    CrossRail {
        /// Rail parts ([`super::PartKind::Rail`]) of each layer.
        top_rail: ComponentId,
        bottom_rail: ComponentId,
        /// Fixation part checked by the statics; `None`: fixations not checked (e.g. K2
        /// standing-seam clamps, one on every seam).
        #[specta(optional)]
        checked_fixation: Option<ComponentId>,
    },
    /// Aerodynamic ballasted system (east-west on flat roofs).
    Ballasted { ballast: BallastSpec },
    /// East-west system screwed to a trapezoidal sheet: no ballast, clips on the crests.
    CrestClipped { clips: CrestClipSpec },
}

/// One part of a system: a part component, counted by `driver`, `per` pieces each time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PartRuleRef {
    pub part: ComponentId,
    pub driver: Driver,
    /// Pieces per counted item (ignored for rail bars).
    pub per: u32,
}

/// What a system can be mounted on and with.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SystemCompatibility {
    /// Roof support grids the system fixes to; empty = no fixation (ballasted).
    pub supports: Vec<SupportGridKind>,
    /// Accepted module long side / short side; `None` = no limit.
    #[specta(optional)]
    pub module_length: Option<LengthRange>,
    #[specta(optional)]
    pub module_width: Option<LengthRange>,
    /// Roof coverings the system is made for (K2 BasicClip: trapezoidal sheets); empty = any
    /// covering on its support grids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(optional)]
    pub coverings: Vec<RoofCovering>,
}

/// Type approval or technical assessment of a system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    /// Document reference (e.g. ETA, abZ, test report number).
    pub reference: String,
    pub issued_by: String,
}

/// A mounting system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MountingSystemSpec {
    pub structure: MountingStructure,
    /// Layout parameters a new array starts with (gaps, setbacks, rail geometry…).
    pub defaults: ArrayLayoutParams,
    pub statics: SystemStatics,
    /// Bill-of-materials rules, in report order.
    pub parts: Vec<PartRuleRef>,
    pub compatibility: SystemCompatibility,
    #[specta(optional)]
    pub approval: Option<Approval>,
    /// The system's rail in other bar lengths (rail parts), offered to each field.
    #[serde(default)]
    pub rail_options: Vec<ComponentId>,
    /// Side view drawn in the plan sections; `None`: generic heights, or the K2 product
    /// recognised by its name ([`SectionProfile::for_model`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub section: Option<SectionProfile>,
}

/// Heights of a tilted flat-roof system seen from the side, from the manufacturer's data
/// sheet: what the plan sections draw under each line of modules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SectionProfile {
    /// Base the supports stand on (rail or profile, on the roof) [m].
    pub base_height_m: f64,
    /// Underside of the module at its low edge, above the roof [m].
    pub low_edge_m: f64,
    /// Data sheet the values come from.
    pub source: String,
}

impl SectionProfile {
    /// Generic heights, when the system gives none.
    #[must_use]
    pub fn generic() -> Self {
        Self {
            base_height_m: 0.04,
            low_edge_m: 0.12,
            source: String::new(),
        }
    }

    /// K2 D-Dome 6.10 Classic (east-west): Peak and SD on BasicRail 22, low module edge
    /// 68 mm above the roof (K2 data sheet 07-481-08, 05.05.2023).
    #[must_use]
    pub fn k2_d_dome() -> Self {
        Self {
            base_height_m: 0.022,
            low_edge_m: 0.068,
            source: "K2 data sheet D-Dome 6.10 Classic 07-481-08".into(),
        }
    }

    /// K2 S-Dome 6.10 Classic (south): same supports as the D-Dome, low edge 68 mm
    /// (K2 data sheet 07-482-05, 05.05.2023).
    #[must_use]
    pub fn k2_s_dome() -> Self {
        Self {
            base_height_m: 0.022,
            low_edge_m: 0.068,
            source: "K2 data sheet S-Dome 6.10 Classic 07-482-05".into(),
        }
    }

    /// K2 Dome Zero (modules flat): Dome Zero Peak on BasicRail, module underside 93 mm
    /// above the roof (K2 data sheet 07-350-04, 19.04.2023).
    #[must_use]
    pub fn k2_dome_zero() -> Self {
        Self {
            base_height_m: 0.022,
            low_edge_m: 0.093,
            source: "K2 data sheet Dome Zero 07-350-04".into(),
        }
    }

    /// The K2 Dome system a model or label names (`D-Dome`, `S-Dome`, `Dome Zero`), for
    /// systems frozen before profiles existed or entered without one.
    #[must_use]
    pub fn for_model(name: &str) -> Option<Self> {
        let n = name.to_lowercase().replace(['.', '_'], "-");
        if n.contains("dome zero") || n.contains("dome-zero") {
            Some(Self::k2_dome_zero())
        } else if n.contains("s-dome") {
            Some(Self::k2_s_dome())
        } else if n.contains("d-dome") {
            Some(Self::k2_d_dome())
        } else {
            None
        }
    }

    fn valid(&self) -> bool {
        positive(self.low_edge_m)
            && non_negative(self.base_height_m)
            && self.base_height_m < self.low_edge_m
    }
}

impl MountingSystemSpec {
    /// Every part component the system refers to (rules, rails, checked fixation), in order,
    /// without duplicates: the closure to freeze into a project, besides the module.
    #[must_use]
    pub fn part_ids(&self) -> Vec<ComponentId> {
        let mut ids: Vec<ComponentId> = Vec::new();
        let mut push = |id: ComponentId| {
            if !ids.contains(&id) {
                ids.push(id);
            }
        };
        if let MountingStructure::CrossRail {
            top_rail,
            bottom_rail,
            checked_fixation,
        } = &self.structure
        {
            push(*top_rail);
            push(*bottom_rail);
            if let Some(f) = checked_fixation {
                push(*f);
            }
        }
        for rule in &self.parts {
            push(rule.part);
        }
        for &id in &self.rail_options {
            push(id);
        }
        ids
    }

    pub(crate) fn invalid_field(&self) -> Option<&'static str> {
        let s = &self.statics;
        if !non_negative(s.system_mass_per_module_kg) {
            Some("systemMassPerModuleKg")
        } else if !positive(s.loaded_area_m2) {
            Some("loadedAreaM2")
        } else if s.psi0_snow.is_some_and(|p| !(non_negative(p) && p <= 1.0)) {
            Some("psi0Snow")
        } else if !self.defaults.boundary_uv.is_empty() || self.defaults.paired_with.is_some() {
            // Defaults are field-independent: no outline, no partner array.
            Some("defaults")
        } else if self
            .parts
            .iter()
            .any(|r| r.per == 0 && !matches!(r.driver, Driver::RailBars { .. }))
        {
            Some("per")
        } else if self.section.as_ref().is_some_and(|p| !p.valid()) {
            Some("section")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SectionProfile;

    #[test]
    fn k2_dome_profiles_follow_the_data_sheets() {
        for p in [
            SectionProfile::generic(),
            SectionProfile::k2_d_dome(),
            SectionProfile::k2_s_dome(),
            SectionProfile::k2_dome_zero(),
        ] {
            assert!(p.valid(), "{p:?}");
        }
        assert_eq!(SectionProfile::k2_d_dome().low_edge_m, 0.068);
        assert_eq!(SectionProfile::k2_dome_zero().low_edge_m, 0.093);
        // Names as they come from K2 lists, legacy projects and the library.
        assert_eq!(
            SectionProfile::for_model("K2 D-Dome 6.10"),
            Some(SectionProfile::k2_d_dome())
        );
        assert_eq!(
            SectionProfile::for_model("S.Dome 6.10 Classic"),
            Some(SectionProfile::k2_s_dome())
        );
        assert_eq!(
            SectionProfile::for_model("Dome Zero"),
            Some(SectionProfile::k2_dome_zero())
        );
        assert_eq!(SectionProfile::for_model("SingleRail"), None);
    }
}
