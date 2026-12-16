//! Combiner boxes (GAK) Younergy buys, from their data sheets (`data/gak.json`, unverified, no
//! prices), and the choice of one for an inverter's generator.
//!
//! A box either passes each string through (as many outputs as inputs) or puts the inputs of
//! one MPPT in parallel (one output per MPPT). A string's short-circuit current must stay
//! within the rated current per input, and with the 1.25 margin of NIBT 7.12 if possible (a
//! box that fits only without it is still proposed, with a warning). Voltage: the string's
//! open-circuit voltage at the lowest temperature. Fuses: only a box with fuse holders when
//! they are mandatory.

use std::sync::OnceLock;

use serde::Deserialize;

/// One combiner box model.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GakModel {
    pub maker: String,
    pub model: String,
    pub order_no: String,
    pub mppt: u32,
    pub inputs_per_mppt: u32,
    /// 1: the inputs of an MPPT in parallel; equal to the inputs: passed through.
    pub outputs_per_mppt: u32,
    pub rated_voltage_v: f64,
    /// Rated current per input [A].
    pub input_current_a: f64,
    /// Rated current per MPPT (parallel boxes) [A].
    #[serde(default)]
    pub mppt_current_a: Option<f64>,
    pub fuses: bool,
    pub protection: String,
    pub source: String,
}

impl GakModel {
    /// Inputs put in parallel on one output.
    #[must_use]
    pub fn combines(&self) -> bool {
        self.outputs_per_mppt < self.inputs_per_mppt
    }

    /// Display name: maker and model.
    #[must_use]
    pub fn name(&self) -> String {
        format!("{} {}", self.maker, self.model)
    }
}

/// The models of `data/gak.json`.
#[must_use]
pub fn models() -> &'static [GakModel] {
    static LIST: OnceLock<Vec<GakModel>> = OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str(include_str!("../data/gak.json")).unwrap_or_default())
}

/// What the box of one inverter must take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GakNeed {
    pub n_strings: u32,
    /// Most strings in parallel on one MPPT.
    pub strings_per_mppt: u32,
    /// Short-circuit current of one string [A].
    pub isc_a: f64,
    /// Open-circuit voltage of a string at the lowest temperature [V].
    pub u_oc_cold_v: f64,
    pub fuses: bool,
}

/// The chosen box.
#[derive(Debug, Clone, PartialEq)]
pub struct GakChoice {
    pub model: &'static GakModel,
    /// Boxes for this inverter.
    pub quantity: u32,
    /// Strings it puts in parallel on one output (1: none).
    pub parallel: u32,
    /// The currents fit only without the 1.25 margin.
    pub without_margin: bool,
}

/// Boxes of `m` needed for `need`, and the strings each output carries; `None`: it does not
/// fit (voltage, fuses, inputs, currents with `factor` on the short-circuit current).
fn fit(m: &GakModel, need: &GakNeed, factor: f64) -> Option<(u32, u32)> {
    if need.u_oc_cold_v > m.rated_voltage_v + 1e-9 || (need.fuses && !m.fuses) {
        return None;
    }
    if factor * need.isc_a > m.input_current_a + 1e-9 {
        return None;
    }
    let spm = need.strings_per_mppt.max(1);
    if m.combines() {
        if spm > m.inputs_per_mppt {
            return None;
        }
        if m.mppt_current_a
            .is_some_and(|max| factor * need.isc_a * f64::from(spm) > max + 1e-9)
        {
            return None;
        }
        let groups = need.n_strings.div_ceil(spm);
        Some((groups.div_ceil(m.mppt.max(1)), spm))
    } else {
        let ways = (m.mppt * m.inputs_per_mppt).max(1);
        Some((need.n_strings.div_ceil(ways), 1))
    }
}

/// The box for `need`: the fewest boxes, then one that keeps the strings apart (the cables to
/// the inverter are sized for one string), then the fewest unused inputs; with the 1.25
/// margin if any model allows it. `None`: no model fits.
#[must_use]
pub fn choose(need: &GakNeed) -> Option<GakChoice> {
    if need.n_strings == 0 {
        return None;
    }
    for (factor, without_margin) in [(1.25, false), (1.0, true)] {
        let best = models()
            .iter()
            .filter_map(|m| fit(m, need, factor).map(|(q, p)| (m, q, p)))
            .min_by_key(|&(m, q, p)| {
                let spare = (q * m.mppt * m.inputs_per_mppt).saturating_sub(need.n_strings);
                (q, p > 1, spare)
            });
        if let Some((model, quantity, parallel)) = best {
            return Some(GakChoice {
                model,
                quantity,
                parallel,
                without_margin,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(n: u32, spm: u32, isc: f64) -> GakNeed {
        GakNeed {
            n_strings: n,
            strings_per_mppt: spm,
            isc_a: isc,
            u_oc_cold_v: 800.0,
            fuses: false,
        }
    }

    #[test]
    fn the_list_reads() {
        let m = models();
        assert_eq!(m.len(), 5);
        assert_eq!(m.iter().filter(|m| m.fuses).count(), 1);
        assert_eq!(m.iter().filter(|m| m.combines()).count(), 3);
    }

    #[test]
    fn small_currents_take_the_smallest_box() {
        // Two strings of 11 A (× 1.25 = 13.75 A): one box of 2 MPPT (the fewest spare inputs).
        let c = choose(&need(2, 1, 11.0)).unwrap();
        assert_eq!(c.model.order_no, "2866360000");
        // Five strings: the 3 × 3 pass-through box.
        let c = choose(&need(5, 1, 11.0)).unwrap();
        assert_eq!(c.model.order_no, "2882770000");
        assert_eq!((c.quantity, c.parallel, c.without_margin), (1, 1, false));
    }

    #[test]
    fn modern_modules_need_30_a_inputs() {
        // 13.9 A × 1.25 = 17.4 A > 15 A: the 30 A boxes; two strings on one MPPT each.
        let c = choose(&need(2, 1, 13.9)).unwrap();
        assert!(c.model.input_current_a >= 17.4, "{}", c.model.model);
        assert_eq!(c.quantity, 1);
        assert!(!c.without_margin);
        // Two strings in parallel per MPPT: 2 × 1.25 × 13.9 = 34.8 A > 30 A per MPPT, the
        // pass-through 22 A box (TARU) takes them apart.
        let c = choose(&need(4, 2, 13.9)).unwrap();
        assert_eq!(c.model.order_no, "94043");
        assert_eq!(c.parallel, 1);
    }

    #[test]
    fn fuses_and_voltage_restrict_the_choice() {
        let mut n = need(3, 1, 13.0);
        n.fuses = true;
        assert_eq!(choose(&n).unwrap().model.maker, "TARU");
        n.u_oc_cold_v = 1050.0;
        // TARU is rated 1000 V: no box with fuses for 1050 V.
        assert!(choose(&n).is_none());
        n.fuses = false;
        assert!(choose(&n).unwrap().model.rated_voltage_v >= 1050.0);
    }

    #[test]
    fn without_margin_as_a_last_resort() {
        // 20 A strings: 25 A with the margin fits the 30 A boxes; 26 A: 32.5 A fits none,
        // 26 A fits the 30 A boxes without the margin.
        assert!(!choose(&need(2, 1, 20.0)).unwrap().without_margin);
        let c = choose(&need(2, 1, 26.0)).unwrap();
        assert!(c.without_margin);
        assert!(choose(&need(2, 1, 31.0)).is_none());
    }
}
