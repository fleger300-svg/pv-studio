//! Checks of the strings that carry module optimizers, against the optimizer's data sheet:
//! module power, voltage and current at each optimizer input, compatibility with the
//! inverter, and the string rules (optimizers per string, power per string) the manufacturer
//! prints per inverter family.
//!
//! The rules name inverter families in free text, as the data sheets do: « SUN2000-12~25K-MB0 »,
//! « SUN2000-5-12K-MAP0 / SUN5000-8K/12K-MAP0 », « SUN2000-12K/15K/17K/20K/25K-MB0 »,
//! « Three Phase 230/400V Grid ». [`family_matches`] reads them; a family it cannot read
//! matches nothing (the check then says that no rule was found, it never guesses).

use pv_model::component::{InverterSpec, ModuleElectrical, OptimizerSpec, OptimizerStringRule};

use crate::{Issue, Severity};

/// An inverter model split as Huawei names them: `SUN2000-15KTL-M5` → (`SUN2000`, 15, `M5`).
fn huawei(model: &str) -> Option<(String, f64, String)> {
    let model = model.trim().to_uppercase();
    let (prefix, rest) = model.split_once('-')?;
    if !prefix.starts_with("SUN") {
        return None;
    }
    let (power, suffix) = rest.split_once('-')?;
    let power = power.trim_end_matches("TL").trim_end_matches('K');
    Some((prefix.to_owned(), power.parse().ok()?, suffix.to_owned()))
}

/// The powers a Huawei family covers: a range `12~25`, `2–6`, `5-12`, or a list `8/10`,
/// `12K/15K/17K`, `3/3.68/4`.
fn powers_match(spec: &str, power: f64) -> bool {
    let spec = spec.replace('K', "").replace("TL", "");
    for sep in ['~', '–', '-'] {
        if let Some((a, b)) = spec.split_once(sep) {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                return power >= a - 1e-9 && power <= b + 1e-9;
            }
        }
    }
    spec.split('/')
        .filter_map(|p| p.trim().parse::<f64>().ok())
        .any(|p| (p - power).abs() < 1e-9)
}

/// One Huawei family `SUN2000-12~25K-MB0`: same prefix, same suffix, power covered.
fn huawei_family(family: &str, model: &str) -> bool {
    let Some((prefix, power, suffix)) = huawei(model) else {
        return false;
    };
    let family = family.trim().to_uppercase();
    let Some((fprefix, rest)) = family.split_once('-') else {
        return false;
    };
    let Some(cut) = rest.rfind('-') else {
        return false;
    };
    let (powers, fsuffix) = (&rest[..cut], &rest[cut + 1..]);
    fprefix == prefix && fsuffix == suffix && powers_match(powers, power)
}

/// SolarEdge families by their printed names, from the inverter's phases and model: a
/// single-phase inverter, a three-phase « short string » (`-RWS`) one, or a plain
/// three-phase 230/400 V one.
fn solaredge_family(family: &str, model: &str, inverter: &InverterSpec) -> bool {
    let f = family.to_lowercase();
    let m = model.to_uppercase();
    if !m.starts_with("SE") {
        return false;
    }
    if inverter.ac.phases == 1 {
        return f.contains("single phase");
    }
    if m.contains("-RWS") {
        return f.contains("short string");
    }
    if m.contains("-RWB") {
        // Home Hub: its string rule is not the plain three-phase one; none printed here.
        return false;
    }
    f.contains("230/400")
}

/// Whether a rule's inverter family (one or several, separated by « / » with spaces)
/// covers `model`.
#[must_use]
pub fn family_matches(family: &str, model: &str, inverter: &InverterSpec) -> bool {
    family
        .split(" / ")
        .any(|f| huawei_family(f, model) || solaredge_family(f, model, inverter))
}

/// The optimizer's string rule for `model`, if one is printed.
fn rule<'a>(
    opt: &'a OptimizerSpec,
    model: &str,
    inverter: &InverterSpec,
) -> Option<&'a OptimizerStringRule> {
    opt.string_rules
        .iter()
        .find(|r| family_matches(&r.inverter, model, inverter))
}

/// One optimised string, as the checks see it.
pub struct OptimizedString<'a> {
    pub module: &'a ModuleElectrical,
    /// Module open-circuit voltage at the lowest cell temperature.
    pub module_voc_cold_v: f64,
    pub modules: usize,
    /// Positions carrying an optimizer.
    pub optimized: usize,
    /// Factor on the module's currents (bifacial module on a flat roof, else 1).
    pub current_gain: f64,
}

/// Findings of one optimised string. `model` is the inverter's model name.
#[must_use]
pub fn check(
    s: &OptimizedString<'_>,
    opt_label: &str,
    opt: &OptimizerSpec,
    model: &str,
    inverter: &InverterSpec,
) -> Vec<Issue> {
    let mut issues = Vec::new();
    let per = opt.modules_per_optimizer.unwrap_or(1).max(1) as usize;
    // Inputs: a module (or the modules of a dual optimizer) at each input.
    let power = s.module.pmax_w * per as f64;
    if power > opt.rated_input_power_w + 1e-9 {
        issues.push(
            Issue::new(Severity::Error, "optimizerPower")
                .text("optimizer", opt_label)
                .num("power", power)
                .num("max", opt.rated_input_power_w),
        );
    }
    if s.module_voc_cold_v > opt.max_input_voltage_v + 1e-9 {
        issues.push(
            Issue::new(Severity::Error, "optimizerVoltage")
                .text("optimizer", opt_label)
                .num("voltage", s.module_voc_cold_v)
                .num("max", opt.max_input_voltage_v),
        );
    }
    if let Some(max) = opt.max_input_short_circuit_current_a {
        let isc = s.module.isc_a * s.current_gain;
        if isc > max + 1e-9 {
            issues.push(
                Issue::new(Severity::Error, "optimizerIsc")
                    .text("optimizer", opt_label)
                    .num("current", isc)
                    .num("max", max),
            );
        } else if crate::ISC_MARGIN * isc > max + 1e-9 {
            issues.push(
                Issue::new(Severity::Warning, "optimizerIscMargin")
                    .text("optimizer", opt_label)
                    .num("current", crate::ISC_MARGIN * isc)
                    .num("max", max),
            );
        }
    }
    let full = s.optimized >= s.modules;
    if inverter.optimizer_required && !full {
        issues.push(
            Issue::new(Severity::Error, "optimizerRequired")
                .num("missing", (s.modules - s.optimized) as f64),
        );
    }
    match rule(opt, model, inverter) {
        Some(r) if full => {
            let n = s.optimized.div_ceil(per) as f64;
            let below = r.min_optimizers.is_some_and(|m| n < f64::from(m));
            let above = r.max_optimizers.is_some_and(|m| n > f64::from(m));
            if below || above {
                issues.push(
                    Issue::new(Severity::Error, "optimizerCount")
                        .text("optimizer", opt_label)
                        .num("count", n)
                        .num("min", f64::from(r.min_optimizers.unwrap_or(0)))
                        .num(
                            "max",
                            f64::from(r.max_optimizers.unwrap_or(u32::MAX).min(999)),
                        ),
                );
            }
            let string_power = s.module.pmax_w * s.modules as f64;
            if let Some(max) = r.max_power_per_string_w {
                if string_power > max + 1e-9 {
                    issues.push(
                        Issue::new(Severity::Error, "optimizerStringPower")
                            .text("optimizer", opt_label)
                            .num("power", string_power)
                            .num("max", max),
                    );
                }
            }
        }
        Some(_) => {}
        None => {
            issues.push(
                Issue::new(Severity::Warning, "optimizerNoRule")
                    .text("optimizer", opt_label)
                    .text("inverter", model),
            );
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inverter(phases: u8) -> InverterSpec {
        serde_json::from_value(serde_json::json!({
            "kind": "string",
            "ac": { "phases": phases, "nominalPowerW": 10000.0 },
            "dc": { "maxVoltageV": 1000.0, "mpptMinV": 160.0, "mpptMaxV": 950.0, "trackers": [] },
            "optimizerRequired": false,
            "compatibleOptimizers": [],
            "details": { "communication": [], "notes": [] }
        }))
        .expect("inverter")
    }

    #[test]
    fn reads_the_printed_families() {
        let three = inverter(3);
        for (family, model, ok) in [
            ("SUN2000-12~25K-MB0", "SUN2000-15K-MB0", true),
            ("SUN2000-12~25K-MB0", "SUN2000-10K-MB0", false),
            ("SUN2000-12~25K-MB0", "SUN2000-15KTL-M5", false),
            ("SUN2000-12~25KTL-M5", "SUN2000-20KTL-M5", true),
            ("SUN2000-12K/15K/17K/20K/25K-MB0", "SUN2000-17K-MB0", true),
            ("SUN2000-30K/36K/40K-M3", "SUN2000-36KTL-M3", true),
            (
                "SUN2000-5-12K-MAP0 / SUN5000-8K/12K-MAP0",
                "SUN2000-10K-MAP0",
                true,
            ),
            (
                "SUN2000-5-12K-MAP0 / SUN5000-8K/12K-MAP0",
                "SUN5000-8K-MAP0",
                true,
            ),
            (
                "SUN2000-3–10KTL-M1 / SUN2000-10KTL-BEM1",
                "SUN2000-6KTL-M1",
                true,
            ),
            ("SUN2000-2~6KTL-L1", "SUN2000-3.68KTL-L1", true),
            ("SUN2000-50KTL-M3", "SUN2000-50KTL-M3", true),
            ("Three Phase 230/400V Grid", "SE10K", true),
            ("Three Phase 230/400V Grid", "SE10K-RWS", false),
            (
                "SolarEdge Home Short String Inverter Three Phase",
                "SE8K-RWS",
                true,
            ),
            ("Three Phase 230/400V Grid", "SE8K-RWB48", false),
            ("anything unreadable", "SUN2000-10K-MAP0", false),
        ] {
            assert_eq!(
                family_matches(family, model, &three),
                ok,
                "{family} / {model}"
            );
        }
        assert!(family_matches(
            "SolarEdge Home Wave Inverter Single Phase",
            "SE3000H",
            &inverter(1)
        ));
    }
}
