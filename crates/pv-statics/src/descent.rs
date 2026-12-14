//! Load descent: surface load → rails → fixations, rail checks and maximum spacings.
//!
//! The model is the two-layer cross-rail system (K2 SingleRail with climbers): modules sit on
//! top rails, top rails sit on bottom rails, bottom rails are fixed to the roof. A single-layer
//! system is the same chain with only the bottom layer: no top-rail check, the rails carry
//! q = p·w directly (w = module dimension across the rail / rails per module, κ = 1) and are
//! checked as simple spans between fixations (conservative for rails continuous over several
//! hooks).
//!
//! - Top rail: line load q = p·w (w = tributary width of the rail), continuous beam over the
//!   bottom rails: M = q·L²/10, δ = q·L⁴/(185·E·I).
//! - Bottom rail: line load q = κ·p·s_top (κ = support-reaction factor of the continuous top
//!   rail, s_top = spacing of the bottom rails), simple span between fixations: M = q·L²/8,
//!   δ = 5·q·L⁴/(384·E·I).
//! - Fixation force: F = κ·p·s_top·s_fix; on a one-layer system F = κ₁·p·w·s_fix, κ₁ = 1.1
//!   (interior support of a rail continuous over its fixations).
//!
//! κ = 1.05, κ₁ = 1.1, the bending coefficients and the deflection limit of the K2 SingleRail
//! 36 are calibrated on K2 Base reports (references `ref-a` and `ref-c-roof1`; κ₁ on the
//! one-layer reports Petter, Dion and Feller, where force / (load × w × s_fix) = 1.100);
//! they are recorded as assumptions on every result.

use serde::{Deserialize, Serialize};

use crate::trace::{NormRef, Traced, Unit};
use crate::StaticsError;

pub const EN_1999_BENDING: NormRef = NormRef::new("SN EN 1999-1-1", "§6.2.5");
pub const EN_1999_SLS: NormRef = NormRef::new("SN EN 1999-1-1", "§7.2");

/// Reaction factor of a continuous top rail on its supports (bottom rails).
pub const SUPPORT_REACTION_FACTOR: f64 = 1.05;
/// Reaction factor of a one-layer rail on its fixations (continuous over them; K2 Base).
pub const ONE_LAYER_FIXATION_FACTOR: f64 = 1.1;
/// Bending coefficient of a continuous rail (M = q·L²/10).
pub const CONTINUOUS_MOMENT_DIVISOR: f64 = 10.0;
/// Deflection coefficient of a continuous rail (two equal spans, δ_max = q·L⁴/(185·E·I)).
pub const CONTINUOUS_DEFLECTION_DIVISOR: f64 = 185.0;

/// Cross-section and material of a rail profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RailSection {
    pub name: String,
    pub area_cm2: f64,
    pub iy_cm4: f64,
    pub iz_cm4: f64,
    pub wy_cm3: f64,
    pub wz_cm3: f64,
    /// 0.2 % proof strength f₀ [MPa].
    pub f0_mpa: f64,
    pub gamma_m1: f64,
    pub e_mpa: f64,
    /// Admissible deflection under the characteristic combination [m].
    pub deflection_limit_m: f64,
}

impl RailSection {
    /// K2 SingleRail 36 (section values as printed in K2 Base; EN AW-6063 T66).
    #[must_use]
    pub fn k2_single_rail_36() -> Self {
        Self {
            name: "K2 SingleRail 36".into(),
            area_cm2: 2.850,
            iy_cm4: 4.02,
            iz_cm4: 6.37,
            wy_cm3: 2.14,
            wz_cm3: 3.09,
            f0_mpa: 200.0,
            gamma_m1: 1.1,
            e_mpa: 70_000.0,
            // Calibrated: q_k·L⁴ = 6.208 kN·m³ at 100 % on both references.
            deflection_limit_m: 0.011_925,
        }
    }

    /// Design bending resistance M_Rd = W_y·f₀/γ_M1 [kN·m].
    #[must_use]
    pub fn moment_resistance(&self) -> Traced {
        let value = self.wy_cm3 * 1e-6 * self.f0_mpa * 1e3 / self.gamma_m1;
        Traced::new("M_Rd", value, Unit::KiloNewton)
            .formula("M_Rd = W_y·f₀/γ_M1 [kN·m]")
            .reference(EN_1999_BENDING)
            .input("W_y", self.wy_cm3, Unit::Dimensionless)
            .input("f₀", self.f0_mpa, Unit::Dimensionless)
            .input("γ_M1", self.gamma_m1, Unit::Dimensionless)
    }

    /// Bending stiffness E·I [kN·m²].
    #[must_use]
    pub fn stiffness_kn_m2(&self) -> f64 {
        self.e_mpa * 1e3 * self.iy_cm4 * 1e-8
    }
}

/// Static scheme of a rail between its supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeamScheme {
    /// Continuous over several supports (top rail on bottom rails).
    Continuous,
    /// Simple span between supports (bottom rail between fixations).
    SimpleSpan,
}

impl BeamScheme {
    fn moment_divisor(self) -> f64 {
        match self {
            BeamScheme::Continuous => CONTINUOUS_MOMENT_DIVISOR,
            BeamScheme::SimpleSpan => 8.0,
        }
    }
    fn deflection_divisor(self) -> f64 {
        match self {
            BeamScheme::Continuous => CONTINUOUS_DEFLECTION_DIVISOR,
            BeamScheme::SimpleSpan => 384.0 / 5.0,
        }
    }
}

/// Grid on which the roof fixations can be placed; it decides the fixation spacing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum SupportGrid {
    /// One clamp on every seam. K2 Base does not optimise standing-seam clamps: they go on
    /// every seam and their resistance is not checked ("seule la capacité des rails est
    /// éprouvée").
    StandingSeam { seam_spacing_m: f64 },
    /// Fixations on rafters: the spacing is the largest multiple of the rafter spacing that
    /// does not exceed the maximum spacing.
    Rafters { spacing_m: f64 },
    /// Purlins along the eave (K2 hanger bolts on corrugated roofs): the bottom rails run up
    /// the slope and are fixed at every purlin they cross, so the fixation spacing is the
    /// purlin spacing. The free variable is the spacing of the bottom rails (span of the top
    /// rails): the largest multiple of `step_m` (the corrugation pitch: the bolts go through
    /// the crests) that the top rail, the bottom rail and the fixation allow.
    Purlins { spacing_m: f64, step_m: f64 },
    /// Short rails screwed to the sheet under each module clamp (K2 MultiRail, one layer):
    /// one fixation per clamp, `pitch_m` apart (the module dimension along the rails, so
    /// that a fixation carries half a module each side, as K2 Base counts it). The short
    /// rails do not span and are not checked in bending.
    Clamps { pitch_m: f64 },
}

/// Design resistance of one fixation [kN].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixationResistance {
    pub name: String,
    pub uplift_kn: f64,
    pub pressure_kn: f64,
    pub parallel_kn: f64,
    /// Checked as one fastening (DIBt Z-14.4-603, K2 BasicClip): uplift and parallel force
    /// together, F⊥/R⊥ + F∥/R∥ ≤ 1; pressure bears on the sheet (`pressure_kn` unused).
    #[serde(default)]
    pub combined: bool,
}

/// Cross-rail mounting system of one field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrossRailSystem {
    pub top_rail: RailSection,
    pub bottom_rail: RailSection,
    /// Width of roof surface carried by one top rail [m] (module dimension across the rail
    /// divided by the number of top rails per module).
    pub top_rail_tributary_width_m: f64,
    /// Spacing of the bottom rails = span of the top rail [m].
    pub bottom_rail_spacing_m: f64,
    pub support_grid: SupportGrid,
    /// Largest fixation spacing that actually occurs on the bottom rails [m]; defaults to the
    /// spacing chosen from the grid.
    #[serde(default)]
    pub actual_fixation_spacing_m: Option<f64>,
    /// On purlins, the bottom-rail spacing actually laid out (one for the whole field, set
    /// by its most loaded zone); defaults to the spacing chosen for the zone.
    #[serde(default)]
    pub actual_bottom_rail_spacing_m: Option<f64>,
    #[serde(default)]
    pub fixation: Option<FixationResistance>,
    /// One-layer system: the bottom rails carry the modules (`top_rail` and
    /// `bottom_rail_spacing_m` are then ignored).
    #[serde(default)]
    pub single_layer: bool,
}

/// Design surface loads of one zone, ⊥ / ∥ to the roof [kN/m²] (from [`crate::combos`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ZoneSurfaceLoads {
    pub uls_pressure_perp: f64,
    pub uls_pressure_par: f64,
    /// Negative = uplift.
    pub uls_uplift_perp: f64,
    pub uls_uplift_par: f64,
    pub sls_pressure_perp: f64,
    pub sls_pressure_par: f64,
    pub sls_uplift_perp: f64,
    pub sls_uplift_par: f64,
}

impl ZoneSurfaceLoads {
    #[must_use]
    pub fn from_envelopes(uls: &crate::DesignEnvelope, sls: &crate::DesignEnvelope) -> Self {
        Self {
            uls_pressure_perp: uls.pressure_perp.value,
            uls_pressure_par: uls.pressure_par.value,
            uls_uplift_perp: uls.uplift_perp.value,
            uls_uplift_par: uls.uplift_par.value,
            sls_pressure_perp: sls.pressure_perp.value,
            sls_pressure_par: sls.pressure_par.value,
            sls_uplift_perp: sls.uplift_perp.value,
            sls_uplift_par: sls.uplift_par.value,
        }
    }
}

/// Forces on one fixation [kN]; ⊥ negative = uplift.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FixationForces {
    pub tributary_area: Traced,
    pub uls_pressure_perp: f64,
    pub uls_pressure_par: f64,
    pub uls_uplift_perp: f64,
    pub uls_uplift_par: f64,
    pub sls_pressure_perp: f64,
    pub sls_pressure_par: f64,
    pub sls_uplift_perp: f64,
    pub sls_uplift_par: f64,
}

/// Check of one rail layer at its actual span, and its maximum span.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RailCheck {
    pub span_m: f64,
    /// Bending utilisation (max of pressure and uplift), ULS.
    pub bending_utilisation: Traced,
    /// Deflection utilisation, SLS.
    pub deflection_utilisation: Traced,
    /// Maximum span (spacing of the supports of this rail) [m].
    pub max_span: Traced,
}

/// Fixation check.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FixationCheck {
    /// max(F⊥,pressure/R_pressure, F⊥,uplift/R_uplift).
    pub perpendicular_utilisation: Traced,
    /// F∥/R∥, reported separately (K2 Base does not include it in its "Fst F[%]").
    pub parallel_utilisation: Traced,
}

/// Load descent result of one zone.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DescentResult {
    /// `None` for a one-layer system.
    pub top_rail: Option<RailCheck>,
    pub bottom_rail: RailCheck,
    /// Fixation spacing on the bottom rails, chosen from the support grid [m].
    pub fixation_spacing: Traced,
    /// On purlins (two layers), the bottom-rail spacing chosen by the statics [m].
    pub bottom_rail_spacing: Option<Traced>,
    pub fixation_forces: FixationForces,
    pub fixation_check: Option<FixationCheck>,
}

fn rail_check(
    section: &RailSection,
    scheme: BeamScheme,
    width_m: f64,
    span_m: f64,
    loads: &ZoneSurfaceLoads,
    deflection_limits_span: bool,
    extra_span_limit: Option<(f64, &'static str)>,
) -> RailCheck {
    let m_rd = section.moment_resistance().value;
    let ei = section.stiffness_kn_m2();
    let q_d = loads
        .uls_pressure_perp
        .abs()
        .max(loads.uls_uplift_perp.abs())
        * width_m;
    let q_k = loads
        .sls_pressure_perp
        .abs()
        .max(loads.sls_uplift_perp.abs())
        * width_m;
    let (cm, cd) = (scheme.moment_divisor(), scheme.deflection_divisor());

    let bending = q_d * span_m.powi(2) / cm / m_rd;
    let deflection = q_k * span_m.powi(4) / (cd * ei) / section.deflection_limit_m;
    let l_bending = (cm * m_rd / q_d).sqrt();
    let l_deflection = (cd * ei * section.deflection_limit_m / q_k).powf(0.25);

    let mut max_span = l_bending;
    let mut governing = "bending";
    if deflection_limits_span && l_deflection < max_span {
        max_span = l_deflection;
        governing = "deflection";
    }
    if let Some((l, name)) = extra_span_limit {
        if l < max_span {
            max_span = l;
            governing = name;
        }
    }
    let scheme_name = format!("{scheme:?}");
    RailCheck {
        span_m,
        bending_utilisation: Traced::new("η_M", bending, Unit::Dimensionless)
            .formula(format!("η_M = q_d·L²/{cm}/M_Rd"))
            .reference(EN_1999_BENDING)
            .input("q_d", q_d, Unit::KiloNewton)
            .input("L", span_m, Unit::Metre)
            .input("M_Rd", m_rd, Unit::KiloNewton)
            .assume(
                "statics.assumption.descent.scheme",
                format!("{} as {scheme_name} beam", section.name),
            ),
        deflection_utilisation: Traced::new("η_δ", deflection, Unit::Dimensionless)
            .formula(format!("η_δ = q_k·L⁴/({cd:.1}·E·I)/δ_lim"))
            .reference(EN_1999_SLS)
            .input("q_k", q_k, Unit::KiloNewton)
            .input("L", span_m, Unit::Metre)
            .input("E·I", ei, Unit::Dimensionless)
            .input("δ_lim", section.deflection_limit_m, Unit::Metre),
        max_span: Traced::new("L_max", max_span, Unit::Metre)
            .formula("L_max = min(√(c_M·M_Rd/q_d), ⁴√(c_δ·E·I·δ_lim/q_k), R_d/(F per m))")
            .input("L_M", l_bending, Unit::Metre)
            .input("L_δ", l_deflection, Unit::Metre)
            .assume(
                "statics.assumption.descent.governing",
                format!("Governed by {governing}"),
            ),
    }
}

/// Load descent and checks for one zone.
pub fn descend(
    system: &CrossRailSystem,
    loads: &ZoneSurfaceLoads,
) -> Result<DescentResult, StaticsError> {
    StaticsError::check_range(
        "top_rail_tributary_width_m",
        system.top_rail_tributary_width_m,
        0.05,
        5.0,
    )?;
    StaticsError::check_range(
        "bottom_rail_spacing_m",
        system.bottom_rail_spacing_m,
        0.05,
        5.0,
    )?;
    // One layer: the rails carry their own tributary width, without a top-rail reaction;
    // their fixations take the reaction of a rail continuous over them.
    let kappa = if system.single_layer {
        1.0
    } else {
        SUPPORT_REACTION_FACTOR
    };
    let at_clamps = matches!(system.support_grid, SupportGrid::Clamps { .. });
    let kappa_fix = if at_clamps {
        1.0
    } else if system.single_layer {
        ONE_LAYER_FIXATION_FACTOR
    } else {
        kappa
    };
    let bottom_rail_spacing = match system.support_grid {
        SupportGrid::Purlins { spacing_m, step_m } if !system.single_layer => Some(
            purlin_bottom_rail_spacing(system, loads, kappa, spacing_m, step_m)?,
        ),
        _ => None,
    };
    let s_top = if system.single_layer {
        system.top_rail_tributary_width_m
    } else if let Some(chosen) = &bottom_rail_spacing {
        system.actual_bottom_rail_spacing_m.unwrap_or(chosen.value)
    } else {
        system.bottom_rail_spacing_m
    };

    // Top rail: continuous over the bottom rails; its maximum span is the maximum spacing of
    // the bottom rails.
    let top_rail = (!system.single_layer).then(|| {
        rail_check(
            &system.top_rail,
            BeamScheme::Continuous,
            system.top_rail_tributary_width_m,
            s_top,
            loads,
            true,
            None,
        )
    });

    // Bottom rail fixation spacing.
    let bottom_width = kappa * s_top;
    let fixation_limit = system.fixation.as_ref().map(|r| {
        let per_m = |load: f64| kappa_fix * load.abs() * s_top;
        let l = if r.combined {
            // Uplift with its parallel force, and the parallel force under pressure.
            let uplift = 1.0
                / (per_m(loads.uls_uplift_perp) / r.uplift_kn
                    + per_m(loads.uls_uplift_par) / r.parallel_kn);
            uplift.min(r.parallel_kn / per_m(loads.uls_pressure_par))
        } else {
            (r.pressure_kn / per_m(loads.uls_pressure_perp))
                .min(r.uplift_kn / per_m(loads.uls_uplift_perp))
        };
        (l, "fixation resistance")
    });
    let free = rail_check(
        &system.bottom_rail,
        BeamScheme::SimpleSpan,
        bottom_width,
        1.0,
        loads,
        false,
        fixation_limit,
    );
    let (spacing, rule) = match system.support_grid {
        SupportGrid::StandingSeam { seam_spacing_m } => (
            seam_spacing_m,
            "Clamp on every seam (standing-seam clamps are not optimised)".to_string(),
        ),
        SupportGrid::Rafters { spacing_m } => {
            let n = (free.max_span.value / spacing_m + 1e-9).floor().max(1.0);
            (
                n * spacing_m,
                format!("Every {n:.0}. rafter (largest multiple of {spacing_m:.3} m ≤ L_max)"),
            )
        }
        SupportGrid::Purlins { spacing_m, .. } => (
            spacing_m,
            "Hanger bolt at every purlin crossed by the bottom rails".to_string(),
        ),
        SupportGrid::Clamps { pitch_m } => {
            (pitch_m, "Short rail under each module clamp".to_string())
        }
    };
    let fixation_spacing = Traced::new("s_fix", spacing, Unit::Metre)
        .formula("s_fix from support grid and L_max")
        .input_from(&free.max_span)
        .assume("statics.assumption.descent.fixation_grid", rule);
    let s_fix = system.actual_fixation_spacing_m.unwrap_or(spacing);
    // Short rails under the clamps carry no span.
    let mut bottom_rail = rail_check(
        &system.bottom_rail,
        BeamScheme::SimpleSpan,
        bottom_width,
        if at_clamps { 0.0 } else { s_fix },
        loads,
        false,
        fixation_limit,
    );
    if matches!(system.support_grid, SupportGrid::StandingSeam { .. }) {
        bottom_rail.max_span = bottom_rail.max_span.assume(
            "statics.assumption.descent.standing_seam",
            "Not governing: one clamp per seam",
        );
    }
    if at_clamps {
        bottom_rail.max_span = bottom_rail.max_span.assume(
            "statics.assumption.descent.at_clamps",
            "Not governing: a short rail under each clamp, no span",
        );
    }

    let area = kappa_fix * s_top * s_fix;
    let tributary_area = Traced::new("A_fix", area, Unit::SquareMetre)
        .formula("A_fix = κ·s_top·s_fix")
        .input("κ", kappa_fix, Unit::Dimensionless)
        .input("s_top", s_top, Unit::Metre)
        .input("s_fix", s_fix, Unit::Metre)
        .assume(
            "statics.assumption.descent.reaction_factor",
            if at_clamps {
                "κ = 1.0: one short rail per clamp, carrying half a module on each side (K2 Base, MultiRail)"
            } else if system.single_layer {
                "κ = 1.1: one-layer rail continuous over its fixations, s_top = tributary width of the rail, calibrated on K2 Base"
            } else {
                "κ = 1.05: reaction of the continuous top rail, calibrated on K2 Base"
            },
        );
    let fixation_forces = FixationForces {
        uls_pressure_perp: loads.uls_pressure_perp * area,
        uls_pressure_par: loads.uls_pressure_par * area,
        uls_uplift_perp: loads.uls_uplift_perp * area,
        uls_uplift_par: loads.uls_uplift_par * area,
        sls_pressure_perp: loads.sls_pressure_perp * area,
        sls_pressure_par: loads.sls_pressure_par * area,
        sls_uplift_perp: loads.sls_uplift_perp * area,
        sls_uplift_par: loads.sls_uplift_par * area,
        tributary_area,
    };
    let fixation_check = system.fixation.as_ref().map(|r| {
        let f = &fixation_forces;
        let par = f.uls_pressure_par.abs().max(f.uls_uplift_par.abs()) / r.parallel_kn;
        let perpendicular = if r.combined {
            let perp = (f.uls_uplift_perp.abs() / r.uplift_kn
                + f.uls_uplift_par.abs() / r.parallel_kn)
                .max(f.uls_pressure_par.abs() / r.parallel_kn);
            Traced::new("η_F", perp, Unit::Dimensionless)
                .formula("η = max(F⊥,uplift/R_uplift + F∥,uplift/R∥, F∥,pressure/R∥)")
                .input("R_uplift", r.uplift_kn, Unit::KiloNewton)
                .input("R∥", r.parallel_kn, Unit::KiloNewton)
        } else {
            let perp = (f.uls_pressure_perp.abs() / r.pressure_kn)
                .max(f.uls_uplift_perp.abs() / r.uplift_kn);
            Traced::new("η_F⊥", perp, Unit::Dimensionless)
                .formula("η = max(F⊥,pressure/R_pressure, F⊥,uplift/R_uplift)")
                .input("R_pressure", r.pressure_kn, Unit::KiloNewton)
                .input("R_uplift", r.uplift_kn, Unit::KiloNewton)
        };
        FixationCheck {
            perpendicular_utilisation: perpendicular
                .assume("statics.assumption.descent.fixation", r.name.clone()),
            parallel_utilisation: Traced::new("η_F∥", par, Unit::Dimensionless)
                .formula("η = F∥/R∥")
                .input("R∥", r.parallel_kn, Unit::KiloNewton),
        }
    });

    Ok(DescentResult {
        top_rail,
        bottom_rail,
        fixation_spacing,
        bottom_rail_spacing,
        fixation_forces,
        fixation_check,
    })
}

/// Bottom-rail spacing on purlins: the largest multiple of the corrugation pitch that the top
/// rail (its maximum span), the bottom rail (bending over one purlin spacing) and the
/// fixation (pressure, uplift and parallel force at every purlin) allow; at least one pitch.
fn purlin_bottom_rail_spacing(
    system: &CrossRailSystem,
    loads: &ZoneSurfaceLoads,
    kappa: f64,
    purlins_m: f64,
    step_m: f64,
) -> Result<Traced, StaticsError> {
    StaticsError::check_range("purlin spacing", purlins_m, 0.1, 5.0)?;
    StaticsError::check_range("corrugation pitch", step_m, 0.005, 2.0)?;
    let s_fix = system.actual_fixation_spacing_m.unwrap_or(purlins_m);
    let top = rail_check(
        &system.top_rail,
        BeamScheme::Continuous,
        system.top_rail_tributary_width_m,
        1.0,
        loads,
        true,
        None,
    );
    // Bottom rail and fixation per metre of bottom-rail spacing.
    let bottom = rail_check(
        &system.bottom_rail,
        BeamScheme::SimpleSpan,
        kappa,
        s_fix,
        loads,
        false,
        None,
    );
    let l_bottom = 1.0 / bottom.bending_utilisation.value.max(1e-12);
    let l_fixation = system.fixation.as_ref().map_or(f64::INFINITY, |r| {
        let per_m = |load: f64| kappa * load.abs() * s_fix;
        let parallel = per_m(loads.uls_pressure_par).max(per_m(loads.uls_uplift_par));
        if r.combined {
            let uplift = 1.0
                / (per_m(loads.uls_uplift_perp) / r.uplift_kn
                    + per_m(loads.uls_uplift_par) / r.parallel_kn);
            uplift.min(r.parallel_kn / per_m(loads.uls_pressure_par))
        } else {
            (r.pressure_kn / per_m(loads.uls_pressure_perp))
                .min(r.uplift_kn / per_m(loads.uls_uplift_perp))
                .min(r.parallel_kn / parallel)
        }
    });
    let limit = top.max_span.value.min(l_bottom).min(l_fixation);
    let n = (limit / step_m + 1e-9).floor().max(1.0);
    let governing = if limit == top.max_span.value {
        "top rail span"
    } else if limit == l_bottom {
        "bottom rail bending over one purlin spacing"
    } else {
        "fixation (pressure, uplift and parallel force)"
    };
    Ok(Traced::new("s_BR", n * step_m, Unit::Metre)
        .formula("s_BR = n·pitch ≤ min(L_max,top, L_BR, L_fix)")
        .input("pitch", step_m, Unit::Metre)
        .input("s_fix", s_fix, Unit::Metre)
        .input("L_max,top", top.max_span.value, Unit::Metre)
        .input("L_BR", l_bottom, Unit::Metre)
        .input("L_fix", l_fixation, Unit::Metre)
        .assume(
            "statics.assumption.descent.purlins",
            format!(
                "Bottom rails up the slope every {n:.0} corrugation(s), governed by {governing}; the parallel force on the hanger bolt is checked (K2 Schär: one corrugation)"
            ),
        ))
}

// ---------------------------------------------------------------------------------------------
// Fixation counts: geometry, owned by `pv-layout` (re-exported for existing callers).
// ---------------------------------------------------------------------------------------------

pub use pv_layout::supports::{climber_count, supports_on_grid, supports_under_centred_rail};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rafter_grid_picks_largest_multiple() {
        let system = CrossRailSystem {
            top_rail: RailSection::k2_single_rail_36(),
            bottom_rail: RailSection::k2_single_rail_36(),
            top_rail_tributary_width_m: 0.9,
            bottom_rail_spacing_m: 1.0,
            support_grid: SupportGrid::Rafters { spacing_m: 0.4 },
            actual_fixation_spacing_m: None,
            actual_bottom_rail_spacing_m: None,
            fixation: None,
            single_layer: false,
        };
        let loads = ZoneSurfaceLoads {
            uls_pressure_perp: 1.0,
            uls_pressure_par: 0.2,
            uls_uplift_perp: -0.8,
            uls_uplift_par: 0.03,
            sls_pressure_perp: 0.7,
            sls_pressure_par: 0.15,
            sls_uplift_perp: -0.5,
            sls_uplift_par: 0.03,
        };
        let r = descend(&system, &loads).unwrap();
        let s = r.fixation_spacing.value;
        assert!((s / 0.4 - (s / 0.4).round()).abs() < 1e-9);
        assert!(s <= r.bottom_rail.max_span.value + 1e-9);
        assert!(s + 0.4 > r.bottom_rail.max_span.value);
    }

    #[test]
    fn one_layer_skips_the_top_rail() {
        let loads = ZoneSurfaceLoads {
            uls_pressure_perp: 1.0,
            uls_pressure_par: 0.2,
            uls_uplift_perp: -0.8,
            uls_uplift_par: 0.03,
            sls_pressure_perp: 0.7,
            sls_pressure_par: 0.15,
            sls_uplift_perp: -0.5,
            sls_uplift_par: 0.03,
        };
        let system = CrossRailSystem {
            top_rail: RailSection::k2_single_rail_36(),
            bottom_rail: RailSection::k2_single_rail_36(),
            top_rail_tributary_width_m: 0.9,
            bottom_rail_spacing_m: 1.0,
            support_grid: SupportGrid::Rafters { spacing_m: 0.6 },
            actual_fixation_spacing_m: Some(1.2),
            actual_bottom_rail_spacing_m: None,
            fixation: Some(FixationResistance {
                name: "hook".into(),
                uplift_kn: 2.17,
                pressure_kn: 2.67,
                parallel_kn: 2.40,
                combined: false,
            }),
            single_layer: true,
        };
        let r = descend(&system, &loads).unwrap();
        assert!(r.top_rail.is_none());
        // F = κ₁ · p · w · s_fix.
        let f = r.fixation_forces.uls_pressure_perp;
        assert!((f - 1.1 * 1.0 * 0.9 * 1.2).abs() < 1e-9, "{f}");
    }

    /// K2 Base report Feller (Lutry, 04.06.2026): K2 BasicRail 22 on BasicClips, aluminium
    /// trapezoidal sheet 0.50 mm, ribs every 270 mm, 6 modules 1722 × 1134 in landscape on two
    /// rails each. K2: fixation every 0.81 m, 0.584 / 0.370 kN per clip, Fst 76.1 %.
    #[test]
    fn basic_clips_on_trapezoidal_sheet_match_k2_base() {
        let loads = ZoneSurfaceLoads {
            uls_pressure_perp: 1.156,
            uls_pressure_par: 0.101,
            uls_uplift_perp: -0.732,
            uls_uplift_par: 0.009,
            sls_pressure_perp: 0.783,
            sls_pressure_par: 0.068,
            sls_uplift_perp: -0.441,
            sls_uplift_par: 0.010,
        };
        let basic_rail = RailSection {
            name: "K2 BasicRail 22".into(),
            area_cm2: 2.380,
            iy_cm4: 1.52,
            iz_cm4: 7.74,
            wy_cm3: 1.08,
            wz_cm3: 2.46,
            ..RailSection::k2_single_rail_36()
        };
        let system = CrossRailSystem {
            top_rail: basic_rail.clone(),
            bottom_rail: basic_rail,
            top_rail_tributary_width_m: 1.134 / 2.0,
            bottom_rail_spacing_m: 1.0,
            support_grid: SupportGrid::Rafters { spacing_m: 0.27 },
            actual_fixation_spacing_m: None,
            actual_bottom_rail_spacing_m: None,
            fixation: Some(FixationResistance {
                name: "K2 BasicClip".into(),
                uplift_kn: 0.49,
                pressure_kn: 0.49,
                parallel_kn: 1.31,
                combined: true,
            }),
            single_layer: true,
        };
        let r = descend(&system, &loads).unwrap();
        assert!((r.fixation_spacing.value - 0.81).abs() < 1e-9);
        let f = &r.fixation_forces;
        assert!(
            (f.uls_pressure_perp - 0.584).abs() < 5e-4,
            "{}",
            f.uls_pressure_perp
        );
        assert!(
            (f.uls_uplift_perp + 0.370).abs() < 5e-4,
            "{}",
            f.uls_uplift_perp
        );
        let eta = r.fixation_check.unwrap().perpendicular_utilisation.value;
        assert!((eta - 0.761).abs() < 0.005, "{eta}");
    }

    /// K2 Base report Ström (La Chaux-de-Fonds, 27.10.2026): K2 MultiRail 15 under each
    /// clamp, 3 screws 6x25 each (1.11 kN uplift, 0.95 kN shear per screw), steel sheet
    /// 0.80 mm, modules 1722 × 1134 clamped on the long edges, two clamps per edge. K2, per
    /// clamp: 5.948 kN pressure, −2.976 kN uplift in the ridge corner; screws 90.0 % there,
    /// 38.3 % in the interior (−1.259 kN).
    #[test]
    fn multirail_under_each_clamp_matches_k2_base() {
        let loads = |uplift: f64| ZoneSurfaceLoads {
            uls_pressure_perp: 6.092,
            uls_pressure_par: 0.533,
            uls_uplift_perp: uplift,
            uls_uplift_par: 0.009,
            sls_pressure_perp: 4.073,
            sls_pressure_par: 0.356,
            sls_uplift_perp: uplift / 1.5,
            sls_uplift_par: 0.010,
        };
        let multirail = RailSection {
            name: "K2 MultiRail".into(),
            area_cm2: 2.16,
            iy_cm4: 2.66,
            iz_cm4: 4.74,
            wy_cm3: 1.65,
            wz_cm3: 2.43,
            ..RailSection::k2_single_rail_36()
        };
        let system = CrossRailSystem {
            top_rail: multirail.clone(),
            bottom_rail: multirail,
            top_rail_tributary_width_m: 1.722 / 2.0,
            bottom_rail_spacing_m: 1.0,
            support_grid: SupportGrid::Clamps { pitch_m: 1.134 },
            actual_fixation_spacing_m: None,
            actual_bottom_rail_spacing_m: None,
            fixation: Some(FixationResistance {
                name: "3 × screw 6x25".into(),
                uplift_kn: 3.0 * 1.11,
                pressure_kn: 3.0 * 1.11,
                parallel_kn: 3.0 * 0.95,
                combined: true,
            }),
            single_layer: true,
        };
        for (uplift, force, k2) in [(-3.048, -2.976, 0.900), (-1.289, -1.259, 0.383)] {
            let r = descend(&system, &loads(uplift)).unwrap();
            assert!((r.fixation_spacing.value - 1.134).abs() < 1e-9);
            let f = &r.fixation_forces;
            assert!(
                (f.uls_pressure_perp - 5.948).abs() < 2e-3,
                "{}",
                f.uls_pressure_perp
            );
            assert!(
                (f.uls_uplift_perp - force).abs() < 2e-3,
                "{}",
                f.uls_uplift_perp
            );
            let eta = r.fixation_check.unwrap().perpendicular_utilisation.value;
            assert!((eta - k2).abs() < 0.006, "{eta} vs {k2}");
            // The short rails carry no span.
            assert!(r.bottom_rail.bending_utilisation.value.abs() < 1e-12);
        }
    }

    /// K2 Base report Schär (Safenwil, 20.10.2026): corrugated roof on wooden purlins every
    /// 1.40 m, waves every 531 mm, K2 SingleRail 36 in two layers, Stockschraube Climber Set
    /// M10x180 (3.89 / 3.02 / 0.55 kN), modules 1.800 × 1.134 portrait. K2: bottom rails every
    /// 0.531 m, fixations every 1.40 m, 1.219 / 0.299 kN per bolt (pressure ⟂ / ∥), bottom
    /// rail 46.6 %, top rail 11.9 %.
    #[test]
    fn hanger_bolts_on_purlins_match_k2_base() {
        let loads = ZoneSurfaceLoads {
            uls_pressure_perp: 1.562,
            uls_pressure_par: 0.383,
            uls_uplift_perp: -0.539,
            uls_uplift_par: 0.031,
            sls_pressure_perp: 1.054,
            sls_pressure_par: 0.259,
            sls_uplift_perp: -0.307,
            sls_uplift_par: 0.035,
        };
        let system = CrossRailSystem {
            top_rail: RailSection::k2_single_rail_36(),
            bottom_rail: RailSection::k2_single_rail_36(),
            top_rail_tributary_width_m: 0.9,
            bottom_rail_spacing_m: 1.0,
            support_grid: SupportGrid::Purlins {
                spacing_m: 1.4,
                step_m: 0.531,
            },
            actual_fixation_spacing_m: None,
            actual_bottom_rail_spacing_m: None,
            fixation: Some(FixationResistance {
                name: "Stockschraube Climber Set M10x180".into(),
                uplift_kn: 3.89,
                pressure_kn: 3.02,
                parallel_kn: 0.55,
                combined: false,
            }),
            single_layer: false,
        };
        let r = descend(&system, &loads).unwrap();
        let s = r.bottom_rail_spacing.as_ref().unwrap().value;
        assert!((s - 0.531).abs() < 1e-9, "bottom rails every {s}");
        assert!((r.fixation_spacing.value - 1.4).abs() < 1e-9);
        let f = &r.fixation_forces;
        assert!(
            (f.uls_pressure_perp - 1.219).abs() < 0.002,
            "{}",
            f.uls_pressure_perp
        );
        assert!(
            (f.uls_pressure_par - 0.299).abs() < 0.002,
            "{}",
            f.uls_pressure_par
        );
        let br = r.bottom_rail.bending_utilisation.value;
        let tr = r.top_rail.unwrap().bending_utilisation.value;
        // Uniform load over a simple span: on the safe side of K2, which takes the climbers
        // as point loads (46.6 %).
        assert!((0.466..0.56).contains(&br), "bottom rail {br}");
        assert!((tr - 0.119).abs() < 0.02, "top rail {tr}");
        // Two corrugations would overload the bolt in shear (0.598 > 0.55 kN).
        assert!(2.0 * f.uls_pressure_par > 0.55);
    }
}
