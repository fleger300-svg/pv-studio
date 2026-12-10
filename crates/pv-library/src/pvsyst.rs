//! PVsyst component files: `.PAN` (module) and `.OND` (inverter).
//!
//! The files are `key=value` lines in nested blocks: `PVObject_X=pvY`, `Converter=TConverter`
//! or `Remarks, Count=5` open a block, `End of …` closes it. PVsyst units: dimensions in m,
//! `muISC` in mA/K, `muVocSpec` in mV/K, `muPmpReq` in %/K, inverter powers in kW. Older files
//! are Latin-1, PVsyst 8 writes UTF-8 with a byte-order mark.
//!
//! Port of the colleague's `stringforge/core/io/pvsyst.py`, with one difference: a value the
//! file does not hold (the maximum series fuse, a short-circuit current) is left empty and
//! reported, never assumed. The component is created unverified: the user checks it against
//! the datasheet.

use std::collections::BTreeMap;

use pv_model::command::keys;
use pv_model::component::{
    ComponentSource, Descriptions, EquipmentDetails, InverterAc, InverterDc, InverterKind,
    InverterSpec, ModuleDetails, ModuleElectrical, ModuleSpec, Tracker,
};
use pv_model::{CommandError, Component, ComponentId, ComponentSpec, ErrorParam};
use serde::{Deserialize, Serialize};
use specta::Type;

/// A block of a PVsyst file: its values and its child blocks, in file order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    pub kind: String,
    pub values: Vec<(String, String)>,
    pub children: Vec<(String, Block)>,
}

impl Block {
    /// First value of `key` in this block or below (depth first).
    #[must_use]
    pub fn find(&self, key: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
            .or_else(|| self.children.iter().find_map(|(_, c)| c.find(key)))
    }

    /// First of `keys` found, as a number (`,` accepted as decimal separator).
    #[must_use]
    pub fn num(&self, keys: &[&str]) -> Option<f64> {
        keys.iter().find_map(|k| {
            self.find(k).and_then(|v| {
                v.split_whitespace()
                    .next()?
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
            })
        })
    }

    #[must_use]
    pub fn text(&self, key: &str) -> Option<&str> {
        self.find(key).map(str::trim).filter(|s| !s.is_empty())
    }
}

fn opens_block(key: &str, value: &str) -> bool {
    key.starts_with("PVObject_")
        || key.contains(", list of")
        || key.contains(", Count")
        || (value.len() > 1
            && value.starts_with('T')
            && value[1..].starts_with(|c: char| c.is_ascii_uppercase())
            && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// The file's text: UTF-8 (with or without byte-order mark), else Latin-1.
#[must_use]
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// Parses a PVsyst file into its root block.
#[must_use]
pub fn parse(text: &str) -> Block {
    let mut stack: Vec<(String, Block)> = vec![(String::new(), Block::default())];
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        if line.to_ascii_lowercase().starts_with("end of") {
            if stack.len() > 1 {
                if let Some((key, block)) = stack.pop() {
                    if let Some(parent) = stack.last_mut() {
                        parent.1.children.push((key, block));
                    }
                }
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if opens_block(key, value) {
            let name = key.trim_start_matches("PVObject_").to_owned();
            stack.push((
                name,
                Block {
                    kind: value.to_owned(),
                    ..Block::default()
                },
            ));
        } else if let Some(top) = stack.last_mut() {
            top.1.values.push((key.to_owned(), value.to_owned()));
        }
    }
    // Unclosed blocks (truncated file): fold them back.
    while stack.len() > 1 {
        if let Some((key, block)) = stack.pop() {
            if let Some(parent) = stack.last_mut() {
                parent.1.children.push((key, block));
            }
        }
    }
    stack.pop().map(|(_, b)| b).unwrap_or_default()
}

/// A point to check after the import: an i18n key (`library.pvsyst.notes.…`) and its values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PvsystNote {
    pub key: String,
    pub params: BTreeMap<String, ErrorParam>,
}

impl PvsystNote {
    fn new(name: &str) -> Self {
        Self {
            key: format!("library.pvsyst.notes.{name}"),
            params: BTreeMap::new(),
        }
    }

    fn num(mut self, name: &str, v: f64) -> Self {
        self.params.insert(
            name.into(),
            ErrorParam::Number((v * 1000.0).round() / 1000.0),
        );
        self
    }
}

/// What kind of file it is, from its root object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Module,
    Inverter,
}

fn kind_of(root: &Block, file_name: &str) -> Option<FileKind> {
    let k = root
        .children
        .first()
        .map(|(_, b)| b.kind.to_ascii_lowercase())
        .unwrap_or_default();
    if k.contains("pvmodule") {
        return Some(FileKind::Module);
    }
    if k.contains("inverter") {
        return Some(FileKind::Inverter);
    }
    let ext = file_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "pan" => Some(FileKind::Module),
        "ond" => Some(FileKind::Inverter),
        _ => None,
    }
}

fn missing(file: &str, what: &str) -> CommandError {
    CommandError::new(keys::PVSYST_INVALID)
        .with_text("file", file)
        .with_text("field", what)
}

fn round(v: f64, digits: i32) -> f64 {
    let f = 10f64.powi(digits);
    (v * f).round() / f
}

/// The component a PVsyst file describes (new id, revision 1, unverified) and the points to
/// check.
///
/// # Errors
/// [`keys::PVSYST_INVALID`] when the file is neither a module nor an inverter or lacks a
/// value the component cannot do without.
pub fn to_component(
    bytes: &[u8],
    file_name: &str,
) -> Result<(Component, Vec<PvsystNote>), CommandError> {
    let root = parse(&decode(bytes));
    let kind = kind_of(&root, file_name).ok_or_else(|| missing(file_name, "PVObject_"))?;
    let manufacturer = root.text("Manufacturer").unwrap_or("?").to_owned();
    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name, |(s, _)| s)
        .to_owned();
    let model = root.text("Model").map_or(stem, str::to_owned);
    let mut notes = Vec::new();
    let spec = match kind {
        FileKind::Module => module_spec(&root, file_name, &mut notes)?,
        FileKind::Inverter => inverter_spec(&root, file_name, &mut notes)?,
    };
    notes.push(PvsystNote::new("verify"));
    let component = Component {
        id: ComponentId::new(),
        revision: 1,
        label: format!("{manufacturer} {model}"),
        manufacturer,
        model,
        article_no: String::new(),
        descriptions: Descriptions::default(),
        source: ComponentSource::Import,
        verified: false,
        datasheet: None,
        spec,
    };
    component.validate()?;
    Ok((component, notes))
}

fn module_spec(
    t: &Block,
    file: &str,
    notes: &mut Vec<PvsystNote>,
) -> Result<ComponentSpec, CommandError> {
    let need = |k: &str| t.num(&[k]).ok_or_else(|| missing(file, k));
    let (voc, isc, vmp, imp, pnom) = (
        need("Voc")?,
        need("Isc")?,
        need("Vmp")?,
        need("Imp")?,
        need("PNom")?,
    );
    let mu_voc = need("muVocSpec")?;
    let (h, w) = (need("Height")?, need("Width")?);
    let isc_coeff = match t.num(&["muISC"]) {
        Some(mu) => mu / 1000.0 / isc * 100.0,
        None => {
            notes.push(PvsystNote::new("noIscCoefficient"));
            0.05
        }
    };
    let gamma = match t.num(&["muPmpReq"]) {
        Some(g) => g,
        None => {
            notes.push(PvsystNote::new("noPmaxCoefficient"));
            -0.35
        }
    };
    let vmax = match t.num(&["VMaxIEC", "VMaxUL"]) {
        Some(v) => v,
        None => {
            notes.push(PvsystNote::new("noMaxVoltage"));
            1000.0
        }
    };
    let fuse = t.num(&["IMaxFuse", "IFuse"]);
    if fuse.is_none() {
        notes.push(PvsystNote::new("noFuse"));
    }
    let mass = t.num(&["Weight"]).unwrap_or_else(|| {
        notes.push(PvsystNote::new("noMass"));
        0.0
    });
    let bif = t
        .num(&["BifacialityFactor", "Bifaciality"])
        .filter(|b| *b > 0.0);
    let cells = match (t.num(&["NCelS"]), t.num(&["NCelP"])) {
        (Some(s), Some(p)) => Some((s * p).round() as u32),
        (Some(s), None) => Some(s.round() as u32),
        _ => None,
    };
    let (length, width) = (h.max(w), h.min(w));
    let technology = t.text("Technol").map(|s| {
        match s {
            "mtSiMono" => "mono c-Si",
            "mtSiPoly" => "poly c-Si",
            "mtCdTe" => "CdTe",
            "mtCIS" => "CIS",
            "mtHIT" => "HJT",
            other => other,
        }
        .to_owned()
    });
    let mut details = ModuleDetails {
        cell_type: technology,
        cell_count: cells,
        bifacial: Some(bif.is_some()),
        efficiency_pct: Some(round(pnom / (length * width * 1000.0) * 100.0, 2)),
        max_series_fuse_a: fuse,
        datasheet_ref: t.text("DataSource").map(str::to_owned),
        ..ModuleDetails::default()
    };
    details.notes.push(format!("PVsyst {file}"));
    if let Some(v) = t.text("Version") {
        details.notes.push(format!("PVsyst version {v}"));
    }
    Ok(ComponentSpec::Module(ModuleSpec {
        length_m: length,
        width_m: width,
        thickness_m: t.num(&["Depth"]).unwrap_or(0.035),
        mass_kg: mass,
        electrical: Some(ModuleElectrical {
            pmax_w: pnom,
            voc_v: voc,
            isc_a: isc,
            vmpp_v: vmp,
            impp_a: imp,
            temp_coeff_pmax_pct_per_k: gamma,
            temp_coeff_voc_pct_per_k: round(mu_voc / 1000.0 / voc * 100.0, 4),
            temp_coeff_isc_pct_per_k: round(isc_coeff.max(0.0), 4),
            max_system_voltage_v: vmax,
            bifaciality: bif,
        }),
        details: Box::new(details),
    }))
}

fn inverter_spec(
    t: &Block,
    file: &str,
    notes: &mut Vec<PvsystNote>,
) -> Result<ComponentSpec, CommandError> {
    let need = |keys: &[&str]| t.num(keys).ok_or_else(|| missing(file, keys[0]));
    let p_ac_kw = need(&["PNomConv"])?;
    let vmin = need(&["VMppMin"])?;
    let vmax = need(&["VMPPMax", "VMppMax"])?;
    let vabs = need(&["VAbsMax"])?;
    let n_mppt = t.num(&["NbMPPT"]).map_or(1, |n| n.round().max(1.0) as u32);
    let n_inputs = t
        .num(&["NbInputs"])
        .map_or(n_mppt, |n| n.round().max(1.0) as u32);
    let i_max = t.num(&["IMaxDC"]);
    let i_sc = t.num(&["ISCMax", "IscMax"]);
    if i_max.is_none() {
        notes.push(PvsystNote::new("noMaxCurrent"));
    }
    if i_sc.is_none() {
        notes.push(PvsystNote::new("noShortCircuitCurrent"));
    }
    if !n_inputs.is_multiple_of(n_mppt) {
        notes.push(
            PvsystNote::new("unevenInputs")
                .num("inputs", f64::from(n_inputs))
                .num("mppt", f64::from(n_mppt)),
        );
    }
    let per = |total: Option<f64>| total.map(|x| round(x / f64::from(n_mppt), 2));
    let base = n_inputs / n_mppt;
    let extra = n_inputs % n_mppt;
    let trackers = (0..n_mppt)
        .map(|i| Tracker {
            inputs: (base + u32::from(i < extra)).max(1),
            max_current_a: per(i_max),
            max_short_circuit_current_a: per(i_sc),
            max_power_w: None,
        })
        .collect();
    let phases = match t.text("MonoTri").map(str::to_ascii_lowercase).as_deref() {
        Some("mono") => 1,
        Some("bi") => 2,
        Some("tri") => 3,
        _ => {
            let phases = if p_ac_kw > 6.0 { 3 } else { 1 };
            notes.push(PvsystNote::new("phasesAssumed").num("phases", f64::from(phases)));
            phases
        }
    };
    let kw = |keys: &[&str]| t.num(keys).map(|x| x * 1000.0);
    let mut details = EquipmentDetails {
        mass_kg: t.num(&["Weight"]),
        ..EquipmentDetails::default()
    };
    details.notes.push(format!("PVsyst {file}"));
    if t.num(&["NbMPPT"]).is_none() {
        notes.push(PvsystNote::new("oneTrackerAssumed"));
    }
    Ok(ComponentSpec::Inverter(Box::new(InverterSpec {
        kind: InverterKind::String,
        ac: InverterAc {
            phases,
            nominal_power_w: p_ac_kw * 1000.0,
            max_apparent_power_va: None,
            max_active_power_w: kw(&["PMaxOUT"]),
            nominal_voltage_v: t.num(&["VOutConv"]),
            max_current_a: t.num(&["IMaxAC"]),
        },
        dc: InverterDc {
            max_voltage_v: vabs,
            start_voltage_v: t.num(&["VMppStart", "VStart"]),
            min_voltage_v: t.num(&["VMinMpp", "VMinDC"]),
            nominal_voltage_v: t.num(&["VNomEff"]),
            mppt_min_v: vmin,
            mppt_max_v: vmax,
            full_power_mppt_min_v: t.num(&["VmppMinPNom", "VMppMinPNom"]),
            full_power_mppt_max_v: None,
            max_power_w: kw(&["PMaxDC", "PNomDC"]),
            max_power_basis: None,
            max_current_total_a: i_max,
            max_short_circuit_current_total_a: i_sc,
            trackers,
        },
        battery: None,
        backup: None,
        optimizer_required: false,
        compatible_optimizers: Vec::new(),
        max_efficiency_pct: t.num(&["EfficMax"]),
        euro_efficiency_pct: t.num(&["EfficEuro"]),
        afci: None,
        spd_dc: None,
        spd_ac: None,
        details,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colleague's OND test case (stringforge `tests/unit/test_library.py`).
    const OND: &str = "PVObject_=pvGInverter
  PVObject_Commercial=pvCommercial
    Manufacturer=Huawei Technologies
    Model=SUN2000-50KTL-M3
  End of PVObject pvCommercial
  Converter=TConverter
    PNomConv=50.000
    PMaxOUT=55.000
    VMppMin=200
    VMPPMax=1000
    VAbsMax=1100
    VNomEff=600
    IMaxDC=120.0
    ISCMax=160.0
    NbInputs=8
    NbMPPT=4
  End of TConverter
End of PVObject pvGInverter
";

    /// Excerpt of a PVsyst 8 PAN file (Trina TSM-650NEG19RC.20Q), with its byte-order mark.
    const PAN: &str = "\u{feff}PVObject_=pvModule
  Version=8.0.15
  PVObject_Commercial=pvCommercial
    Manufacturer=Trina Solar
    Model=TSM-650NEG19RC.20Q
    DataSource=TUV SUD 2026 06
    Width=1.134
    Height=2.382
    Depth=0.030
    Weight=32.100
    Remarks, Count=2
      Str_1=Frame: Anodized aluminium
      Str_2
    End of Remarks
  End of PVObject pvCommercial
  Technol=mtSiMono
  NCelS=66
  NCelP=4
  PNom=650.0
  BifacialityFactor=0.850
  Isc=16.430
  Voc=50.00
  Imp=15.690
  Vmp=41.43
  muISC=7.62
  muVocSpec=-119.9
  muPmpReq=-0.264
  VMaxIEC=1500
  PVObject_IAM=pvIAM
    IAMMode=UserProfile
    IAMProfile=TCubicProfile
      Point_1=0.0,1.00000
    End of TCubicProfile
  End of PVObject pvIAM
End of PVObject pvModule
";

    #[test]
    fn nested_blocks() {
        let root = parse(OND);
        let inv = &root.children[0].1;
        assert_eq!(inv.kind, "pvGInverter");
        let conv = inv.children.iter().find(|(k, _)| k == "Converter").unwrap();
        assert_eq!(conv.1.kind, "TConverter");
        assert_eq!(root.num(&["PNomConv"]), Some(50.0));
        assert_eq!(root.text("Model"), Some("SUN2000-50KTL-M3"));
    }

    #[test]
    fn inverter_from_ond() {
        let (c, notes) = to_component(OND.as_bytes(), "huawei.OND").unwrap();
        assert_eq!(c.manufacturer, "Huawei Technologies");
        assert_eq!(c.model, "SUN2000-50KTL-M3");
        assert!(!c.verified);
        let ComponentSpec::Inverter(i) = c.spec else {
            panic!()
        };
        assert_eq!(i.ac.nominal_power_w, 50_000.0);
        assert_eq!(i.ac.phases, 3);
        assert_eq!(i.ac.max_active_power_w, Some(55_000.0));
        assert_eq!(i.dc.max_voltage_v, 1100.0);
        assert_eq!((i.dc.mppt_min_v, i.dc.mppt_max_v), (200.0, 1000.0));
        assert_eq!(i.dc.trackers.len(), 4);
        for t in &i.dc.trackers {
            assert_eq!(t.inputs, 2);
            assert_eq!(t.max_current_a, Some(30.0));
            assert_eq!(t.max_short_circuit_current_a, Some(40.0));
        }
        assert!(notes.iter().any(|n| n.key.ends_with("verify")));
    }

    #[test]
    fn module_from_pan() {
        let (c, notes) = to_component(PAN.as_bytes(), "trina.PAN").unwrap();
        assert_eq!(c.label, "Trina Solar TSM-650NEG19RC.20Q");
        let ComponentSpec::Module(m) = c.spec else {
            panic!()
        };
        assert_eq!((m.length_m, m.width_m), (2.382, 1.134));
        assert_eq!(m.mass_kg, 32.1);
        let e = m.electrical.unwrap();
        assert_eq!(e.pmax_w, 650.0);
        // −119.9 mV/K on 50 V: −0.2398 %/K; 7.62 mA/K on 16.43 A: 0.0464 %/K.
        assert!((e.temp_coeff_voc_pct_per_k + 0.2398).abs() < 1e-4);
        assert!((e.temp_coeff_isc_pct_per_k - 0.0464).abs() < 1e-4);
        assert_eq!(e.temp_coeff_pmax_pct_per_k, -0.264);
        assert_eq!(e.max_system_voltage_v, 1500.0);
        assert_eq!(e.bifaciality, Some(0.85));
        assert_eq!(m.details.cell_count, Some(264));
        assert_eq!(m.details.max_series_fuse_a, None);
        assert!(notes.iter().any(|n| n.key.ends_with("noFuse")));
    }

    #[test]
    fn latin1_and_errors() {
        let latin: Vec<u8> = OND
            .replace("Huawei Technologies", "Société")
            .chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap())
            .collect();
        let (c, _) = to_component(&latin, "x.OND").unwrap();
        assert_eq!(c.manufacturer, "Société");
        let err = to_component(
            b"PVObject_=pvModule\nVoc=40\nEnd of PVObject pvModule\n",
            "m.PAN",
        )
        .unwrap_err();
        assert_eq!(err.key, keys::PVSYST_INVALID);
        assert!(to_component(b"hello", "x.txt").is_err());
    }
}

#[cfg(test)]
mod real_file {
    /// A whole PAN file given by `PV_STUDIO_PAN` (not in the repository): it must import.
    #[test]
    fn imports_a_real_pan_when_given() {
        let Ok(path) = std::env::var("PV_STUDIO_PAN") else {
            return;
        };
        let bytes = std::fs::read(&path).unwrap();
        let (c, notes) = super::to_component(&bytes, &path).unwrap();
        println!(
            "{} — {:?}",
            c.label,
            notes.iter().map(|n| &n.key).collect::<Vec<_>>()
        );
        println!("{:?}", c.spec);
    }
}
