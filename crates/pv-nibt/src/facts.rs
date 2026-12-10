//! What the protections need to know of an inverter: the datasheet facts of the project's
//! component, completed from the Younergy inverter list (energyswitCH single-line tool,
//! `data/inverter_facts.json`: built-in DC switch and surge protections, recommended RCD,
//! compatible batteries, each read from the datasheet). A fact neither source gives stays
//! unknown: the engine never assumes it.

use std::sync::OnceLock;

use pv_model::component::InverterSpec;
use pv_model::{ComponentSpec, RcdType};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Surge protection built into an inverter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum BuiltinSpd {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "I")]
    T1,
    #[serde(rename = "II")]
    T2,
    #[serde(rename = "I+II")]
    T12,
}

/// RCD the manufacturer recommends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecommendedRcd {
    #[specta(optional)]
    #[serde(rename = "type")]
    pub rcd_type: Option<RcdType>,
    #[specta(optional)]
    pub ma: Option<u32>,
    #[specta(optional)]
    pub text: Option<String>,
}

/// The facts of one inverter.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct InverterFacts {
    pub brand: String,
    pub model: String,
    #[specta(optional)]
    pub u_dc_max_v: Option<f64>,
    #[specta(optional)]
    pub mppt_count: Option<u32>,
    #[specta(optional)]
    pub i_max_per_mppt_a: Option<f64>,
    #[specta(optional)]
    pub i_ac_max_a: Option<f64>,
    #[specta(optional)]
    pub dc_switch_integrated: Option<bool>,
    #[specta(optional)]
    pub dc_spd: Option<BuiltinSpd>,
    #[specta(optional)]
    pub ac_spd: Option<BuiltinSpd>,
    #[specta(optional)]
    pub rcd: Option<RecommendedRcd>,
    /// Built-in 6 mA DC fault detection, or no DC fault current possible.
    #[specta(optional)]
    pub rdc_dd: Option<bool>,
    /// Compatible batteries (models); `None`: the datasheet does not say, empty: no battery
    /// port.
    #[specta(optional)]
    pub batteries: Option<Vec<String>>,
    /// The facts come (partly) from the Younergy list.
    pub from_list: bool,
}

fn list() -> &'static [InverterFacts] {
    static LIST: OnceLock<Vec<InverterFacts>> = OnceLock::new();
    LIST.get_or_init(|| {
        serde_json::from_str(include_str!("../data/inverter_facts.json")).unwrap_or_default()
    })
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// The list's entry for `model`, if any (letters and digits compared, case ignored).
#[must_use]
pub fn listed(model: &str) -> Option<&'static InverterFacts> {
    let m = norm(model);
    if m.is_empty() {
        return None;
    }
    list()
        .iter()
        .find(|f| norm(&f.model) == m)
        .or_else(|| list().iter().find(|f| m.contains(&norm(&f.model))))
}

/// Reads a surge protection type out of a datasheet text (« Type II », « I+II », « none »).
#[must_use]
pub fn parse_spd(text: &str) -> Option<BuiltinSpd> {
    let t = text.to_ascii_uppercase().replace(' ', "");
    if t.is_empty() {
        return None;
    }
    if t.contains("NO") || t == "-" || t.contains("NONE") || t.contains("NEIN") || t.contains("NON")
    {
        return Some(BuiltinSpd::None);
    }
    if t.contains("I+II") || t.contains("1+2") || t.contains("T1+T2") {
        return Some(BuiltinSpd::T12);
    }
    if t.contains("III") {
        return None;
    }
    if t.contains("II") || t.contains("TYPE2") || t.contains("T2") {
        return Some(BuiltinSpd::T2);
    }
    if t.contains("TYPEI") || t.contains("TYPE1") || t.contains("T1") {
        return Some(BuiltinSpd::T1);
    }
    None
}

/// Facts of an inverter component: its datasheet, completed from the list.
#[must_use]
pub fn of_inverter(brand: &str, model: &str, spec: &InverterSpec) -> InverterFacts {
    let mut f = InverterFacts {
        brand: brand.to_owned(),
        model: model.to_owned(),
        u_dc_max_v: Some(spec.dc.max_voltage_v),
        mppt_count: u32::try_from(spec.dc.trackers.len()).ok(),
        i_max_per_mppt_a: spec
            .dc
            .trackers
            .iter()
            .filter_map(|t| t.max_current_a)
            .reduce(f64::max),
        i_ac_max_a: spec.ac.max_current_a,
        dc_switch_integrated: None,
        dc_spd: spec.spd_dc.as_deref().and_then(parse_spd),
        ac_spd: spec.spd_ac.as_deref().and_then(parse_spd),
        rcd: None,
        rdc_dd: None,
        batteries: if spec.battery.is_none() {
            Some(Vec::new())
        } else {
            None
        },
        from_list: false,
    };
    if let Some(l) = listed(model) {
        let mut used = false;
        let mut fill = |taken: bool| used |= taken;
        if f.i_ac_max_a.is_none() {
            f.i_ac_max_a = l.i_ac_max_a;
            fill(l.i_ac_max_a.is_some());
        }
        if f.dc_switch_integrated.is_none() {
            f.dc_switch_integrated = l.dc_switch_integrated;
            fill(l.dc_switch_integrated.is_some());
        }
        if f.dc_spd.is_none() {
            f.dc_spd = l.dc_spd;
            fill(l.dc_spd.is_some());
        }
        if f.ac_spd.is_none() {
            f.ac_spd = l.ac_spd;
            fill(l.ac_spd.is_some());
        }
        if f.rcd.is_none() {
            f.rcd.clone_from(&l.rcd);
            fill(l.rcd.is_some());
        }
        if f.rdc_dd.is_none() {
            f.rdc_dd = l.rdc_dd;
            fill(l.rdc_dd.is_some());
        }
        if l.batteries.as_ref().is_some_and(|b| !b.is_empty()) || f.batteries.is_none() {
            f.batteries.clone_from(&l.batteries);
            fill(l.batteries.is_some());
        }
        f.from_list = used;
    }
    f
}

/// Facts of a component of the project (inverters only).
#[must_use]
pub fn of_component(c: &pv_model::Component) -> Option<InverterFacts> {
    match &c.spec {
        ComponentSpec::Inverter(i) => Some(of_inverter(&c.manufacturer, &c.model, i)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read() {
        let f = listed("SUN2000-30KTL-M3").unwrap();
        assert_eq!(f.dc_switch_integrated, Some(true));
        assert_eq!(f.dc_spd, Some(BuiltinSpd::T2));
        assert!(listed("Huawei SUN2000-10K-MAP0").is_some());
        assert!(listed("").is_none());
        let se = listed("SE10K-RWB48").unwrap();
        assert_eq!(se.rcd.as_ref().and_then(|r| r.ma), Some(100));
    }

    #[test]
    fn datasheet_spd_texts() {
        assert_eq!(parse_spd("Type II"), Some(BuiltinSpd::T2));
        assert_eq!(parse_spd("Type I+II"), Some(BuiltinSpd::T12));
        assert_eq!(parse_spd("no"), Some(BuiltinSpd::None));
        assert_eq!(parse_spd("DC Type 2"), Some(BuiltinSpd::T2));
        assert_eq!(parse_spd(""), None);
    }
}
