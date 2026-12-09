//! Quick design: the PV fields of a project typed in by hand (peak power, tilt, azimuth),
//! for a production estimate before any 3-D layout. Replaced as a whole by `SetQuick`.
//!
//! The yield simulation uses these fields only while the project has no module laid out in
//! 3-D: once modules exist, they are the design.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::command::keys;
use crate::CommandError;

/// One PV field typed in by hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QuickArray {
    pub name: String,
    /// Peak power [kWp].
    pub peak_kw: f64,
    /// Tilt from horizontal [°].
    pub tilt_deg: f64,
    /// Compass azimuth the modules face [°] (180 = south).
    pub azimuth_deg: f64,
    /// Free-standing rows (flat roof, ground): better ventilated than modules on a pitched
    /// roof.
    #[serde(default)]
    pub free_standing: bool,
}

/// The PV fields typed in by hand and the few figures the estimate needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct QuickDesign {
    pub arrays: Vec<QuickArray>,
    /// Temperature coefficient of the module power [%/K] (negative).
    pub temp_coeff_pct_per_k: f64,
    /// Inverter (European) efficiency [%].
    pub inverter_efficiency_pct: f64,
    /// Total inverter AC power [kW]; `None`: no clipping.
    #[specta(optional)]
    pub inverter_ac_kw: Option<f64>,
}

impl Default for QuickDesign {
    fn default() -> Self {
        Self {
            arrays: Vec::new(),
            // Current monocrystalline (TOPCon) modules: −0.29 to −0.32 %/K.
            temp_coeff_pct_per_k: -0.30,
            inverter_efficiency_pct: 97.5,
            inverter_ac_kw: None,
        }
    }
}

impl QuickDesign {
    /// Total peak power [kWp].
    #[must_use]
    pub fn peak_kw(&self) -> f64 {
        self.arrays.iter().map(|a| a.peak_kw).sum()
    }
}

/// Checks the figures of a quick design.
///
/// # Errors
/// [`keys::QUICK_INVALID`] naming the first bad field.
pub fn validate_quick(q: &QuickDesign) -> Result<(), CommandError> {
    let bad = |field: &str| Err(CommandError::new(keys::QUICK_INVALID).with_text("field", field));
    if q.arrays.len() > 64 {
        return bad("arrays");
    }
    for a in &q.arrays {
        if !(a.peak_kw.is_finite() && a.peak_kw > 0.0 && a.peak_kw <= 100_000.0) {
            return bad("peakKw");
        }
        if !(a.tilt_deg.is_finite() && (0.0..=90.0).contains(&a.tilt_deg)) {
            return bad("tiltDeg");
        }
        if !(a.azimuth_deg.is_finite() && (0.0..=360.0).contains(&a.azimuth_deg)) {
            return bad("azimuthDeg");
        }
        if a.name.chars().count() > 80 {
            return bad("name");
        }
    }
    if !(q.temp_coeff_pct_per_k.is_finite() && (-1.0..=0.0).contains(&q.temp_coeff_pct_per_k)) {
        return bad("tempCoeffPctPerK");
    }
    if !(q.inverter_efficiency_pct.is_finite()
        && (50.0..=100.0).contains(&q.inverter_efficiency_pct))
    {
        return bad("inverterEfficiencyPct");
    }
    if q.inverter_ac_kw
        .is_some_and(|p| !(p.is_finite() && p > 0.0))
    {
        return bad("inverterAcKw");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn south(kw: f64) -> QuickArray {
        QuickArray {
            name: "South".into(),
            peak_kw: kw,
            tilt_deg: 30.0,
            azimuth_deg: 180.0,
            free_standing: false,
        }
    }

    #[test]
    fn validates() {
        let mut q = QuickDesign {
            arrays: vec![south(10.0), south(5.0)],
            ..QuickDesign::default()
        };
        assert!(validate_quick(&q).is_ok());
        assert!((q.peak_kw() - 15.0).abs() < 1e-9);
        q.arrays[1].tilt_deg = 95.0;
        assert!(validate_quick(&q).is_err());
        q.arrays[1].tilt_deg = 10.0;
        q.arrays[0].peak_kw = 0.0;
        assert!(validate_quick(&q).is_err());
        q.arrays[0].peak_kw = 3.0;
        q.inverter_ac_kw = Some(-1.0);
        assert!(validate_quick(&q).is_err());
    }

    #[test]
    fn old_files_read_defaults() {
        let q: QuickDesign = serde_json::from_str("{}").expect("json");
        assert_eq!(q, QuickDesign::default());
    }
}
