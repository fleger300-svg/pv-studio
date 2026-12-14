//! Fixed assumptions of the yield simulation, adjustable per project (albedo, soiling,
//! mismatch, cables, module temperature, incidence and low-light models). Replaced as a whole
//! by `SetAssumptions`; the defaults are PV Studio's, calibrated on PV*SOL.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::command::keys;
use crate::CommandError;

/// Assumptions of the yield simulation. Losses are fractions (0.02 = 2 %).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Assumptions {
    /// Ground reflectance [-].
    pub albedo: f64,
    /// ASHRAE incidence angle modifier coefficient b₀ [-].
    pub iam_b0: f64,
    /// Incidence modifier applied to sky and ground diffuse [-].
    pub iam_diffuse: f64,
    /// Soiling loss [-].
    pub soiling_loss: f64,
    /// Module mismatch loss [-].
    pub mismatch_loss: f64,
    /// DC cable loss of modules without a computed cable (no inverter), and of every module
    /// when `computed_cables` is off [-].
    pub dc_cable_loss: f64,
    /// Use the cabling: each inverter's cable loss at STC, scaled with the square of its
    /// hourly DC power. Off: the fixed `dc_cable_loss` everywhere.
    pub computed_cables: bool,
    /// Heat loss factor of modules on a pitched roof [W/(m²·K)].
    pub u_roof: f64,
    /// Heat loss factor of free-standing rows [W/(m²·K)].
    pub u_free: f64,
    /// Low-light coefficient: relative efficiency `1 + a·ln(G/1000)` [-].
    pub low_light_a: f64,
    /// Efficiency of the generic inverter (modules in no string) [-].
    pub default_inverter_efficiency: f64,
}

impl Default for Assumptions {
    fn default() -> Self {
        Self {
            albedo: 0.2,
            // Calibrated on PV*SOL over the 119 completely imported projects of the corpus
            // (same weather, M10): median reflection gap 0.0 pt, temperature −0.05 pt, low
            // light 0.0 pt (`iam_b0`, `iam_diffuse`, `u_roof`, `low_light_a`).
            iam_b0: 0.03,
            iam_diffuse: 0.97,
            soiling_loss: 0.02,
            mismatch_loss: 0.01,
            dc_cable_loss: 0.01,
            computed_cables: true,
            u_roof: 27.5,
            u_free: 29.0,
            low_light_a: 0.0275,
            default_inverter_efficiency: 0.96,
        }
    }
}

/// Checks the assumptions: every figure finite and in a physical range.
///
/// # Errors
/// [`keys::ASSUMPTIONS_INVALID`] naming the first bad field.
pub fn validate_assumptions(a: &Assumptions) -> Result<(), CommandError> {
    let fields = [
        ("albedo", a.albedo, 0.0, 1.0),
        ("iamB0", a.iam_b0, 0.0, 0.2),
        ("iamDiffuse", a.iam_diffuse, 0.5, 1.0),
        ("soilingLoss", a.soiling_loss, 0.0, 0.5),
        ("mismatchLoss", a.mismatch_loss, 0.0, 0.2),
        ("dcCableLoss", a.dc_cable_loss, 0.0, 0.2),
        ("uRoof", a.u_roof, 5.0, 100.0),
        ("uFree", a.u_free, 5.0, 100.0),
        ("lowLightA", a.low_light_a, -0.1, 0.1),
        (
            "defaultInverterEfficiency",
            a.default_inverter_efficiency,
            0.5,
            1.0,
        ),
    ];
    for (field, v, lo, hi) in fields {
        if !(v.is_finite() && (lo..=hi).contains(&v)) {
            return Err(CommandError::new(keys::ASSUMPTIONS_INVALID).with_text("field", field));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_old_files_read_them() {
        assert!(validate_assumptions(&Assumptions::default()).is_ok());
        let partial: Assumptions = serde_json::from_str(r#"{"albedo":0.5}"#).unwrap();
        assert!((partial.albedo - 0.5).abs() < 1e-12);
        assert!((partial.soiling_loss - 0.02).abs() < 1e-12);
        let bad = Assumptions {
            soiling_loss: 0.9,
            ..Assumptions::default()
        };
        assert!(validate_assumptions(&bad).is_err());
    }
}
