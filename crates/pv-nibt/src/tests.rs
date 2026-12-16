//! Acceptance cases of the Younergy single-line tool (spec §8), on a LONGi LR7-54HVH-495M
//! generator (4 strings of 10) and a Huawei SUN2000-30KTL-M3.

use pv_model::{
    BatteryCoupling, BuildingCategory, EvCharger, LightningProtection, NibtSettings, RcdType,
    SpdType,
};

use crate::engine::{
    evaluate, BatteryInputs, CircuitKind, DeviceId, Evaluation, Inputs, InverterInputs, ModuleData,
    Status,
};
use crate::facts::{listed, InverterFacts};

const LONGI_495: ModuleData = ModuleData {
    pmax_w: 495.0,
    voc_v: 40.64,
    isc_a: 15.43,
    vmpp_v: 33.62,
    impp_a: 14.73,
    beta_voc_pct_per_k: Some(-0.2),
    max_series_fuse_a: Some(25.0),
};

fn facts(model: &str) -> InverterFacts {
    listed(model).cloned().unwrap()
}

fn base(settings: NibtSettings) -> Inputs {
    Inputs {
        settings: NibtSettings {
            dc_inside_m: 12.0,
            inverter_to_origin_m: 5.0,
            inverter_rcd: Some((RcdType::A, 300)),
            ..settings
        },
        t_min_c: -10.0,
        inverters: vec![InverterInputs {
            name: "WR1".into(),
            facts: facts("SUN2000-30KTL-M3"),
            module: LONGI_495,
            n_modules: 40,
            n_strings: 4,
            modules_per_string: 10,
            strings_per_mppt: 1,
            string_cable_m: Some(20.0),
            ac_cable_m: Some(15.0),
            string_section_mm2: None,
            ac_section_mm2: None,
            max_dc_vd_pct: None,
            max_ac_vd_pct: None,
        }],
        battery: None,
    }
}

fn site() -> NibtSettings {
    NibtSettings::default()
}

fn status(ev: &Evaluation, id: DeviceId) -> Status {
    let inv = match id {
        DeviceId::AcSpdOrigin | DeviceId::SpdBackup | DeviceId::Rotary | DeviceId::EvRcd => None,
        _ => Some(0),
    };
    ev.device(id, inv).unwrap().status
}

fn names(v: &[crate::Msg]) -> Vec<&str> {
    v.iter().map(crate::Msg::name).collect()
}

#[test]
fn case_1_villa_short_dc_no_lightning_protection() {
    let ev = evaluate(&base(site()));
    assert_eq!(status(&ev, DeviceId::DcSpd), Status::NotRequired);
    let gak = ev.device(DeviceId::CombinerBox, Some(0)).unwrap();
    assert!(gak.status == Status::CompanyStandard && gak.selectable && gak.selected);
    // Only Younergy standard: the DC surge protection I+II (combiner box); the AC surge
    // protection and the rotary isolator follow the NIBT minimum.
    assert_eq!(status(&ev, DeviceId::AcSpdOrigin), Status::NotRequired);
    assert_eq!(status(&ev, DeviceId::Rotary), Status::NotRequired);
    let standard: Vec<DeviceId> = ev
        .devices
        .iter()
        .filter(|d| d.status == Status::CompanyStandard)
        .map(|d| d.id)
        .collect();
    assert_eq!(standard, vec![DeviceId::CombinerBox]);
    assert!(ev.errors.is_empty(), "{:?}", names(&ev.errors));
    assert!(
        ev.earthing_failures.is_empty(),
        "{:?}",
        names(&ev.earthing_failures)
    );
}

#[test]
fn case_2_long_dc_type_2_built_in() {
    let mut inp = base(site());
    inp.settings.dc_inside_m = 35.0;
    let ev = evaluate(&inp);
    let dc = ev.device(DeviceId::DcSpd, Some(0)).unwrap();
    assert!(dc.status == Status::Mandatory && dc.spd == Some(SpdType::T2) && dc.builtin);
    assert_eq!(status(&ev, DeviceId::CombinerBox), Status::CompanyStandard);
    // 35 m > 10 m: a second protection at the DC entry (in the combiner box).
    assert_eq!(status(&ev, DeviceId::DcSpdEntry), Status::Mandatory);
}

#[test]
fn case_3_lightning_protection_separation_not_kept() {
    let inp = base(NibtSettings {
        lightning: LightningProtection::SeparationNotKept,
        ..site()
    });
    let ev = evaluate(&inp);
    assert_eq!(status(&ev, DeviceId::CombinerBox), Status::Mandatory);
    let origin = ev.device(DeviceId::AcSpdOrigin, None).unwrap();
    assert_eq!(origin.status, Status::Mandatory);
    assert_eq!(origin.label.name(), "device.acSpdOriginT1");
    let at_inv = ev.device(DeviceId::AcSpdInverter, Some(0)).unwrap();
    assert!(at_inv.status == Status::Mandatory && at_inv.spd == Some(SpdType::T2));
    let structure = ev
        .earthing
        .nodes
        .iter()
        .find(|n| n.id == "pv_structure")
        .unwrap();
    assert_eq!(structure.pe_mm2, Some(16.0));
}

#[test]
fn case_4_public_building_inverter_15_m_away() {
    let mut inp = base(NibtSettings {
        building: BuildingCategory::Public,
        ..site()
    });
    inp.settings.inverter_to_origin_m = 15.0;
    let ev = evaluate(&inp);
    assert_eq!(status(&ev, DeviceId::AcSpdOrigin), Status::Mandatory);
    let at_inv = ev.device(DeviceId::AcSpdInverter, Some(0)).unwrap();
    assert!(at_inv.status == Status::Mandatory && at_inv.spd == Some(SpdType::T2));
}

#[test]
fn case_5_three_parallel_strings_need_gpv_fuses() {
    let mut inp = base(site());
    let inv = &mut inp.inverters[0];
    inv.n_strings = 6;
    inv.strings_per_mppt = 3;
    inv.n_modules = 60;
    let ev = evaluate(&inp);
    let fuses = ev.device(DeviceId::StringFuses, Some(0)).unwrap();
    // (3 − 1) · 1.25 · 15.43 = 38.6 A > 25 A; 1.5 · 15.43 = 23.1 A ≤ In ≤ min(37.0, 25).
    assert_eq!(fuses.status, Status::Mandatory);
    assert_eq!(fuses.rating_a, Some(25.0));
    assert!((ev.generators[0].reverse_current_a - 38.575).abs() < 1e-9);
    assert_eq!(status(&ev, DeviceId::CombinerBox), Status::Mandatory);
}

#[test]
fn case_6_inverter_without_dc_switch() {
    let mut inp = base(site());
    inp.inverters[0].facts.dc_switch_integrated = Some(false);
    let ev = evaluate(&inp);
    let iso = ev.device(DeviceId::DcIsolator, Some(0)).unwrap();
    assert_eq!(iso.status, Status::Mandatory);
    assert_eq!(iso.label.name(), "device.dcIsolator");
}

#[test]
fn case_7_ev_charger_with_rdc_dd() {
    let mut inp = base(site());
    inp.settings.subscriber_breaker_a = 63;
    inp.settings.service_fuse_a = 80;
    inp.settings.ev = Some(EvCharger {
        model: "Huawei SCharger-22KT-S0".into(),
        power_kw: 22.0,
        phases: 3,
        rdc_dd: Some(true),
        cable_m: Some(20.0),
        rcd_type: None,
    });
    let ev = evaluate(&inp);
    let c = ev
        .circuits
        .iter()
        .find(|c| c.kind == CircuitKind::Ev)
        .unwrap();
    assert_eq!(c.rcd, Some((RcdType::A, 30)));
    assert!(!names(&ev.warnings).contains(&"warn.evTypeBNotNeeded"));
    inp.settings.ev.as_mut().unwrap().rcd_type = Some(RcdType::B);
    let b = evaluate(&inp);
    assert!(names(&b.warnings).contains(&"warn.evTypeBNotNeeded"));
    assert!(!names(&b.errors).contains(&"err.evNeedsTypeB"));
}

#[test]
fn case_8_battery_against_the_inverter_list() {
    let mut inp = base(site());
    inp.inverters[0].facts = facts("SUN2000-10K-MAP0");
    inp.settings.battery_coupling = BatteryCoupling::Dc;
    inp.battery = Some(BatteryInputs {
        model: "SUN2000-15".into(),
        kwh: 15.0,
    });
    let ev = evaluate(&inp);
    assert!(names(&ev.errors).contains(&"err.batteryIsInverter"));
    inp.battery.as_mut().unwrap().model = "LUNA2000-15-S0".into();
    let ok = evaluate(&inp);
    assert!(!names(&ok.errors).iter().any(|e| e.contains("battery")));
    inp.battery.as_mut().unwrap().model = "Other-10".into();
    let bad = evaluate(&inp);
    assert!(names(&bad.errors).contains(&"err.batteryIncompatible"));
}

#[test]
fn case_9_a_surge_protection_without_pe_link_blocks_the_export() {
    let ev = evaluate(&base(site()));
    assert!(ev.export_blockers().is_empty());
    let mut broken = ev.earthing.clone();
    let gak = broken
        .nodes
        .iter_mut()
        .find(|n| n.id.starts_with("gak:"))
        .unwrap();
    gak.pe_linked = false;
    let failures = crate::engine::validate_earthing(&broken);
    assert!(names(&failures).contains(&"earthErr.notLinked"));
}

#[test]
fn no_silent_30_ma_on_the_inverter_rcd() {
    let mut inp = base(site());
    inp.settings.inverter_rcd = None;
    // Huawei gives no RCD value: none drawn, never a silent 30 mA.
    let ev = evaluate(&inp);
    let c = ev
        .circuits
        .iter()
        .find(|c| c.kind == CircuitKind::Inverter(0))
        .unwrap();
    assert_eq!(c.rcd, None);
    assert!(names(&ev.warnings).contains(&"warn.noInverterRcd"));
    inp.settings.inverter_rcd = Some((RcdType::A, 30));
    inp.inverters[0].facts = facts("SE10K-RWB48"); // recommends type A 100 mA
    assert!(names(&evaluate(&inp).warnings).contains(&"warn.rcd30mA"));
}

#[test]
fn selectivity_warning_on_equal_ratings() {
    let ev = evaluate(&base(NibtSettings {
        service_fuse_a: 50,
        subscriber_breaker_a: 50,
        ..site()
    }));
    assert!(names(&ev.warnings).contains(&"warn.selectivityEqual"));
}

#[test]
fn grid_operator_asks_for_an_ac_spd() {
    let mut inp = base(site());
    inp.settings.grid_operator_spd = Some(SpdType::T2);
    let ev = evaluate(&inp);
    let origin = ev.device(DeviceId::AcSpdOrigin, None).unwrap();
    assert!(origin.status == Status::Mandatory && origin.nibt_ref == "GRD" && origin.drawn());
    // Not a NIBT requirement: no 10 m rule at the inverter.
    assert_eq!(status(&ev, DeviceId::AcSpdInverter), Status::NotRequired);
    assert!(ev
        .earthing
        .nodes
        .iter()
        .any(|n| n.id.starts_with("spd:AcSpdOrigin")));
    inp.settings.existing_origin_spd = Some(SpdType::T2);
    let covered = evaluate(&inp);
    assert!(!covered.device(DeviceId::AcSpdOrigin, None).unwrap().drawn());
}

#[test]
fn grid_operator_raises_the_nibt_type() {
    let ev = evaluate(&base(NibtSettings {
        building: BuildingCategory::Public,
        grid_operator_spd: Some(SpdType::T12),
        ..site()
    }));
    let origin = ev.device(DeviceId::AcSpdOrigin, None).unwrap();
    assert_eq!(origin.spd, Some(SpdType::T12));
    assert!(origin.nibt_ref.contains("GRD"));
}

#[test]
fn large_supply_with_parallel_cables() {
    let big = |n| {
        evaluate(&base(NibtSettings {
            service_fuse_a: 2000,
            subscriber_breaker_a: 1600,
            main_cable_mm2: 300.0,
            main_cable_parallel: n,
            ..site()
        }))
    };
    let six = big(6);
    let e = six
        .errors
        .iter()
        .find(|m| m.name() == "err.mainBelowBreaker")
        .unwrap();
    assert_eq!(e.params["iz"], pv_model::ErrorParam::Number(1587.0));
    let seven = big(7);
    assert!(!names(&seven.errors).contains(&"err.mainBelowBreaker"));
    assert_eq!(seven.main_cable.label, "7 × LNPE 5×300 mm²");
}

#[test]
fn untabulated_supply_section_is_refused() {
    let ev = evaluate(&base(NibtSettings {
        main_cable_mm2: 240.0,
        service_fuse_a: 400,
        subscriber_breaker_a: 315,
        install_method: pv_model::InstallMethod::B1,
        ..site()
    }));
    assert!(names(&ev.errors).contains(&"err.mainNotTabulated"));
}

#[test]
fn case_3b_built_in_type_i_ii_with_lightning_protection_not_kept() {
    // Inverter with a built-in DC type I+II: no combiner box required for the protection
    // (Younergy standard only), unless the DC entry is more than 10 m away; its earth link
    // must then be ≥ 16 mm².
    let mut inp = base(NibtSettings {
        lightning: LightningProtection::SeparationNotKept,
        ..site()
    });
    inp.inverters[0].facts = facts("SUN2000-30K-MC0");
    inp.settings.dc_inside_m = 8.0;
    let ev = evaluate(&inp);
    let dc = ev.device(DeviceId::DcSpd, Some(0)).unwrap();
    assert!(dc.spd == Some(SpdType::T1) && dc.builtin);
    assert_eq!(status(&ev, DeviceId::CombinerBox), Status::CompanyStandard);
    let node = ev
        .earthing
        .nodes
        .iter()
        .find(|n| n.id == "inverter:0")
        .unwrap();
    assert_eq!(node.pe_mm2, Some(16.0));
    inp.settings.dc_inside_m = 12.0;
    let far = evaluate(&inp);
    assert_eq!(status(&far, DeviceId::DcSpdEntry), Status::Mandatory);
}

#[test]
fn every_message_key_is_translated() {
    let fr: serde_json::Value =
        serde_json::from_str(include_str!("../../../packages/locales/fr.json")).unwrap();
    let src = [
        include_str!("engine.rs"),
        include_str!("cables.rs"),
        include_str!("sld.rs"),
    ]
    .join("\n");
    let mut missing = Vec::new();
    for part in src.split("Msg::new(").skip(1) {
        // Literal keys, and the two keys of `Msg::new(if … { "a" } else { "b" })`.
        let head: String = part.chars().take(160).collect();
        for lit in head.split('"').skip(1).step_by(2).take(2) {
            if lit.contains(' ')
                || lit.is_empty()
                || !lit.chars().next().unwrap().is_ascii_lowercase()
            {
                continue;
            }
            if !head.trim_start().starts_with('"') && !head.trim_start().starts_with("if") {
                continue;
            }
            let mut v = &fr["nibt"];
            for p in lit.split('.') {
                v = &v[p];
            }
            if !v.is_string() {
                missing.push(lit.to_owned());
            }
            if head.trim_start().starts_with('"') {
                break;
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "missing nibt.* translations: {missing:?}"
    );
}

#[test]
fn the_diagram_stays_on_the_sheet() {
    let mut inp = base(NibtSettings {
        lightning: LightningProtection::SeparationNotKept,
        building: BuildingCategory::Public,
        subscriber_breaker_a: 160,
        service_fuse_a: 200,
        main_cable_mm2: 70.0,
        ev: Some(EvCharger {
            rdc_dd: Some(true),
            ..EvCharger::default()
        }),
        ..site()
    });
    let mut second = inp.inverters[0].clone();
    second.name = "WR2".into();
    inp.inverters.push(second);
    inp.inverters[0].facts.dc_switch_integrated = Some(false);
    inp.battery = Some(BatteryInputs {
        model: "LUNA2000-15-S0".into(),
        kwh: 15.0,
    });
    let ev = evaluate(&inp);
    let title = crate::sld::TitleBlock {
        project: "Test".into(),
        address: "Bern".into(),
        date: "09.12.2026".into(),
    };
    let d = crate::sld::draw(&inp, &ev, &title);
    let inside = |p: [f64; 2]| p[0] >= 0.0 && p[1] >= 0.0 && p[0] <= d.width && p[1] <= d.height;
    for it in &d.items {
        let ok = match it {
            crate::sld::Item::Line { a, b, .. } => inside(*a) && inside(*b),
            crate::sld::Item::Rect { at, size, .. } => {
                inside(*at) && inside([at[0] + size[0], at[1] + size[1]])
            }
            crate::sld::Item::Circle { c, r, .. } => {
                inside([c[0] - r, c[1] - r]) && inside([c[0] + r, c[1] + r])
            }
            crate::sld::Item::Text { at, .. } => inside(*at),
        };
        assert!(ok, "{it:?}");
    }
    // Two inverter rows, the EV charger, every drawn surge protection to the PE.
    let texts: Vec<String> = d
        .items
        .iter()
        .filter_map(|i| match i {
            crate::sld::Item::Text {
                text: crate::sld::Label::Plain(t),
                ..
            } => Some(t.clone()),
            crate::sld::Item::Text {
                text: crate::sld::Label::Msg(m),
                ..
            } => Some(m.key.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "WR2"));
    assert!(texts.iter().any(|t| t == "nibt.sld.ev"));
    assert!(texts.iter().any(|t| t == "nibt.sld.dcIsolator"));
    assert!(
        texts.iter().any(|t| t.starts_with("LS 16 A · DDR A 30 mA")),
        "{texts:?}"
    );
}

/// The combiner box of the base case (4 strings of LR7-54 at 15.43 A, one per MPPT): 1.25 ×
/// 15.43 = 19.3 A needs the 30 A inputs; the 4-MPPT Weidmüller box takes the four strings.
#[test]
fn the_combiner_box_model_is_chosen_from_the_list() {
    let ev = evaluate(&base(site()));
    let gak = ev.device(DeviceId::CombinerBox, Some(0)).unwrap();
    let model = gak
        .reason
        .iter()
        .find(|m| m.name() == "reason.gakModel")
        .expect("model");
    let json = serde_json::to_string(model).unwrap();
    assert!(json.contains("8000109091"), "{json}");
    assert!(!names(&ev.warnings).contains(&"warn.gakMargin"));
    // Mandatory fuses: only the TARU box has fuse holders.
    let mut inp = base(site());
    inp.inverters[0].strings_per_mppt = 2;
    inp.inverters[0].n_strings = 8;
    inp.inverters[0].module.max_series_fuse_a = Some(15.0);
    let ev = evaluate(&inp);
    let gak = ev.device(DeviceId::CombinerBox, Some(0)).unwrap();
    let json = serde_json::to_string(&gak.reason).unwrap();
    assert!(json.contains("94043"), "{json}");
}
