//! Hand retouches of the house plans (string plan, ballast plan): notes drawn on a sheet
//! and generated items moved or hidden, kept with the project so every computer and every
//! export sees them. Replaced as a whole by `SetPlanRetouches`.
//!
//! A generated item is named by a key the front end builds from its kind, layer, position
//! and text (`stringPlan/edits.ts`); when the design changes and the item is drawn
//! elsewhere, its retouch no longer applies (the view says so).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::command::{keys, CommandError};

/// What a note is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum NoteKind {
    Text,
    /// Open polyline.
    Line,
    /// Rectangle from two corners.
    Rect,
    /// Dimension between two points, its text the length measured at the plan's scale.
    Dim,
}

/// A note drawn by hand on a sheet (sheet millimetres, y down).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanNote {
    pub id: String,
    pub kind: NoteKind,
    pub points: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub text: Option<String>,
    /// Text height, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub size: Option<f64>,
    /// `#RRGGBB`.
    pub color: String,
}

/// Retouches of one sheet.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetRetouch {
    pub notes: Vec<PlanNote>,
    /// Generated items moved (key → offset, mm).
    pub moved: BTreeMap<String, [f64; 2]>,
    /// Generated items hidden (keys).
    pub hidden: Vec<String>,
}

impl SheetRetouch {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.moved.is_empty() && self.hidden.is_empty()
    }
}

/// Retouches of the project's plans, by sheet: `strings.0`, `strings.1`, `ballast.0`…
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanRetouches {
    pub sheets: BTreeMap<String, SheetRetouch>,
}

/// Most notes, moves or hides on one sheet; longest note text and key.
const MAX_ITEMS: usize = 5000;
const MAX_TEXT: usize = 2000;
/// A sheet is at most A0 (1189 mm); notes stay within a few sheets of it.
const MAX_MM: f64 = 20_000.0;

pub fn validate_retouches(r: &PlanRetouches) -> Result<(), CommandError> {
    let invalid = |field: &str| CommandError::new(keys::ENTITY_INVALID).with_text("field", field);
    let mm = |p: &[f64; 2]| p.iter().all(|x| x.is_finite() && x.abs() <= MAX_MM);
    for (sheet, s) in &r.sheets {
        if sheet.len() > 64
            || s.notes.len() > MAX_ITEMS
            || s.moved.len() > MAX_ITEMS
            || s.hidden.len() > MAX_ITEMS
            || s.hidden.iter().any(|k| k.len() > MAX_TEXT)
            || s.moved.iter().any(|(k, d)| k.len() > MAX_TEXT || !mm(d))
        {
            return Err(invalid("planRetouches"));
        }
        for n in &s.notes {
            let points_ok = match n.kind {
                NoteKind::Text => n.points.len() == 1,
                NoteKind::Rect | NoteKind::Dim => n.points.len() == 2,
                NoteKind::Line => (2..=MAX_ITEMS).contains(&n.points.len()),
            };
            let color_ok = n.color.len() == 7
                && n.color.starts_with('#')
                && n.color[1..].chars().all(|c| c.is_ascii_hexdigit());
            if !points_ok
                || !n.points.iter().all(mm)
                || !color_ok
                || n.id.is_empty()
                || n.id.len() > 64
                || n.text.as_ref().is_some_and(|t| t.len() > MAX_TEXT)
                || n.size.is_some_and(|s| !(0.5..=50.0).contains(&s))
            {
                return Err(invalid("planNote"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(kind: NoteKind, points: Vec<[f64; 2]>) -> PlanNote {
        PlanNote {
            id: "n".into(),
            kind,
            points,
            text: Some("Passage".into()),
            size: Some(3.5),
            color: "#d32f2f".into(),
        }
    }

    #[test]
    fn checks_the_notes() {
        let mut r = PlanRetouches::default();
        let sheet = r.sheets.entry("strings.0".into()).or_default();
        sheet.notes.push(note(NoteKind::Text, vec![[10.0, 20.0]]));
        sheet
            .moved
            .insert("text|PV-TEXT|1.0,2.0|x".into(), [5.0, -2.0]);
        assert!(validate_retouches(&r).is_ok());
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<PlanRetouches>(&json).unwrap(), r);
        assert_eq!(
            serde_json::from_str::<PlanRetouches>("{}").unwrap(),
            PlanRetouches::default()
        );
        for bad in [
            note(NoteKind::Rect, vec![[0.0, 0.0]]),
            note(NoteKind::Dim, vec![[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]),
            note(NoteKind::Line, vec![[0.0, f64::NAN], [1.0, 1.0]]),
            PlanNote {
                color: "red".into(),
                ..note(NoteKind::Text, vec![[0.0, 0.0]])
            },
        ] {
            let mut r = PlanRetouches::default();
            r.sheets
                .entry("ballast.0".into())
                .or_default()
                .notes
                .push(bad);
            assert!(validate_retouches(&r).is_err());
        }
    }
}
