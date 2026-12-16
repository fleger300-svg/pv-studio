//! `Visu3D/Modul_Verschaltung.xml`: which module of the 3-D scene is on which string, MPP
//! tracker and inverter.
//!
//! `Verschaltung / TeilAnlage / WechselRichter / MPP_Tracker / Strang / Modul`: an inverter
//! names its PV*SOL database record in `AllgDaten/GUID_XML`, a string its module area, a
//! module its scene object (`Zugehoerigkeit/GUID_Modul`), in wiring order.

use crate::guid;
use crate::xml::Node;
use crate::ReadError;

/// A string: modules in wiring order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WiredString {
    /// Module area (normalised GUID).
    pub area: String,
    /// Scene module ids (normalised GUIDs).
    pub modules: Vec<String>,
    /// Module optimizer: its database record (normalised GUID, key into `DB.json`) and the
    /// positions in `modules` it is fitted to.
    pub optimizer: Option<String>,
    pub optimized: Vec<usize>,
    /// Modules in parallel on each optimizer input (`ModuleInParallel`, 1 when absent).
    pub optimizer_parallel: u32,
}

/// One MPP tracker of an inverter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WiredTracker {
    /// 0-based tracker index (from PV*SOL's 1-based `Nummer`).
    pub index: u32,
    pub strings: Vec<WiredString>,
}

/// One inverter of the wiring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WiredInverter {
    /// PV*SOL label (« OND 1: Huawei Technologies | SUN2000-30K-MC0 »).
    pub label: String,
    /// Database record (normalised GUID, key into `DB.json`).
    pub component: String,
    pub trackers: Vec<WiredTracker>,
}

/// Reads the wiring file.
///
/// # Errors
/// [`ReadError::Format`] when the root element is not the wiring.
pub fn parse(doc: &Node) -> Result<Vec<WiredInverter>, ReadError> {
    if doc.name != "Modulverschaltung_PVSol" {
        return Err(ReadError::Format {
            file: "Visu3D/Modul_Verschaltung.xml".into(),
            what: "Modulverschaltung_PVSol".into(),
        });
    }
    let mut out = Vec::new();
    for inv in doc.descendants("WechselRichter") {
        let mut trackers = Vec::new();
        for (k, t) in inv.children("MPP_Tracker").enumerate() {
            let index = t
                .f64_at("AllgDaten/Nummer")
                .filter(|n| *n >= 1.0)
                .map_or(u32::try_from(k).unwrap_or(0), |n| n.round() as u32 - 1);
            // A string spanning several module areas (« poly-string ») holds its modules in
            // `SubStrang` parts, in wiring order: take every module below the string. An
            // `Optimizer` in the string, or in one of its parts, is fitted to the modules there.
            let strings = t
                .children("Strang")
                .map(|s| {
                    let mut w = WiredString {
                        area: guid::normalise(
                            s.child("SubStrang")
                                .unwrap_or(s)
                                .text_at("AllgDaten/GUID_XML")
                                .unwrap_or_default(),
                        ),
                        modules: Vec::new(),
                        optimizer: None,
                        optimized: Vec::new(),
                        optimizer_parallel: 1,
                    };
                    let parts: Vec<&Node> = if s.child("SubStrang").is_some() {
                        s.children("SubStrang").collect()
                    } else {
                        vec![s]
                    };
                    let whole = s.child("Optimizer");
                    for part in parts {
                        let start = w.modules.len();
                        w.modules.extend(
                            part.descendants("Modul")
                                .into_iter()
                                .filter_map(|m| m.text_at("Zugehoerigkeit/GUID_Modul"))
                                .map(guid::normalise),
                        );
                        let fitted = part.child("Optimizer").or(whole);
                        if let Some(id) = fitted.and_then(|o| o.text_at("PO_GUID")) {
                            w.optimizer.get_or_insert_with(|| guid::normalise(id));
                            w.optimized.extend(start..w.modules.len());
                            if let Some(n) = fitted
                                .and_then(|o| o.text_at("ModuleInParallel"))
                                .and_then(|n| n.trim().parse::<u32>().ok())
                                .filter(|n| (1..=8).contains(n))
                            {
                                w.optimizer_parallel = n;
                            }
                        }
                    }
                    w
                })
                .filter(|s| !s.modules.is_empty())
                .collect::<Vec<_>>();
            trackers.push(WiredTracker { index, strings });
        }
        out.push(WiredInverter {
            label: inv
                .text_at("AllgDaten/Bezeichnung_XML")
                .unwrap_or_default()
                .to_owned(),
            component: guid::normalise(inv.text_at("AllgDaten/GUID_XML").unwrap_or_default()),
            trackers,
        });
    }
    Ok(out)
}

/// Module area of every formation (and of every half row of a row formation): the
/// `ReferenzModul` entries list them under their area (`FormsList`). Keys and values are
/// normalised GUIDs.
#[must_use]
pub fn form_areas(doc: &Node) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for r in doc.children("ReferenzModul") {
        let area = guid::normalise(r.text_at("GUID_XML").unwrap_or_default());
        for f in r.children("FormsList") {
            out.insert(guid::normalise(&f.text), area.clone());
        }
    }
    out
}
