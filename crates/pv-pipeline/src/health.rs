//! Project health: what is missing or wrong, step by step (site and building, roof, layout,
//! connection, consumption). The checks only read the project and the statics already
//! computed; the wiring and cabling findings are those of `pv-electrical`, passed on as
//! they are.

use std::collections::{BTreeMap, HashMap};

use pv_electrical::Severity;
use pv_model::{ErrorParam, ModuleState, Project};
use serde::Serialize;
use specta::Type;

use crate::report::{FieldOutcome, FieldReport};

/// A step of the workflow (the front end's `Step`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum HealthStep {
    Building,
    Roof,
    Layout,
    Connection,
    Consumption,
}

const STEPS: [HealthStep; 5] = [
    HealthStep::Building,
    HealthStep::Roof,
    HealthStep::Layout,
    HealthStep::Connection,
    HealthStep::Consumption,
];

/// How far a finding stops the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum HealthLevel {
    /// Not done yet.
    Todo,
    /// Done, but to check.
    Warning,
    /// Wrong: results cannot be trusted.
    Error,
}

/// One finding: i18n key (`health.*`, or the `wiring.issues.*` / `errors.*` key of the
/// check that raised it) and its parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HealthItem {
    pub step: HealthStep,
    pub level: HealthLevel,
    pub key: String,
    pub params: BTreeMap<String, ErrorParam>,
}

/// State of a step: `None` when nothing is left to do there.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StepHealth {
    pub step: HealthStep,
    #[specta(optional)]
    pub worst: Option<HealthLevel>,
}

/// The project's health.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProjectHealth {
    /// Every step, in workflow order.
    pub steps: Vec<StepHealth>,
    /// Findings, in workflow order, the most serious first within a step.
    pub items: Vec<HealthItem>,
}

struct Items(Vec<HealthItem>);

impl Items {
    fn add(&mut self, step: HealthStep, level: HealthLevel, name: &str) -> &mut HealthItem {
        self.raw(step, level, format!("health.{name}"), BTreeMap::new())
    }
    fn raw(
        &mut self,
        step: HealthStep,
        level: HealthLevel,
        key: String,
        params: BTreeMap<String, ErrorParam>,
    ) -> &mut HealthItem {
        self.0.push(HealthItem {
            step,
            level,
            key,
            params,
        });
        self.0.last_mut().expect("just pushed")
    }
}

impl HealthItem {
    fn text(&mut self, name: &str, v: impl Into<String>) -> &mut Self {
        self.params.insert(name.into(), ErrorParam::Text(v.into()));
        self
    }
    fn num(&mut self, name: &str, v: f64) -> &mut Self {
        self.params.insert(name.into(), ErrorParam::Number(v));
        self
    }
}

/// Wiring and cabling findings are many and detailed: the step lists at most this many,
/// the most serious first (the connection panel shows them all).
const MAX_WIRING_ITEMS: usize = 5;

/// Checks `project`; `statics` are the latest field reports (any order, possibly stale or
/// missing while a pass runs).
#[must_use]
pub fn health(project: &Project, statics: &[FieldReport]) -> ProjectHealth {
    use HealthLevel::{Error, Todo, Warning};
    use HealthStep::{Building, Connection, Consumption, Layout, Roof};
    let mut items = Items(Vec::new());

    // Site and building.
    let site = &project.site;
    if site.location.is_none() {
        items.add(Building, Todo, "noLocation");
    } else if site.weather.is_none() {
        items.add(Building, Todo, "noWeather");
    }
    if project.buildings.is_empty() {
        items.add(Building, Todo, "noBuilding");
    }
    for b in project.buildings.iter().filter(|b| b.site.is_none()) {
        items
            .add(Building, Warning, "noSiteData")
            .text("building", &b.name);
    }

    // Faces are named per building (« South » on every house): with several buildings, the
    // building's name comes first.
    let several = project.buildings.len() > 1;
    let face_label: HashMap<_, String> = project
        .roof_faces
        .iter()
        .map(|f| {
            let building = project.buildings.iter().find(|b| b.id == f.building_id);
            let label = match building {
                Some(b) if several => format!("{} · {}", b.name, f.name),
                _ => f.name.clone(),
            };
            (f.id, label)
        })
        .collect();

    // Roof.
    if !project.buildings.is_empty() && project.roof_faces.is_empty() {
        items.add(Roof, Todo, "noRoofFace");
    }
    let used_faces: std::collections::HashSet<_> =
        project.arrays.iter().map(|a| a.roof_face_id).collect();
    for f in project
        .roof_faces
        .iter()
        .filter(|f| used_faces.contains(&f.id) && f.covering.is_none())
    {
        items
            .add(Roof, Warning, "noCovering")
            .text("face", face_label[&f.id].as_str());
    }

    // Layout.
    let face_name: HashMap<_, _> = face_label.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let field = |id| {
        project
            .arrays
            .iter()
            .find(|a| a.id == id)
            .and_then(|a| face_name.get(&a.roof_face_id).copied())
            .unwrap_or("?")
            .to_owned()
    };
    let active = project
        .modules
        .iter()
        .filter(|m| m.state == ModuleState::Active)
        .count();
    if !project.roof_faces.is_empty() && active == 0 {
        items.add(Layout, Todo, "noModules");
    }
    for a in &project.arrays {
        let face = face_name.get(&a.roof_face_id).copied().unwrap_or("?");
        if a.module.is_none() {
            items.add(Layout, Error, "noModuleType").text("face", face);
        }
        if a.mounting.is_none() {
            items.add(Layout, Warning, "noMounting").text("face", face);
        }
    }
    let known: std::collections::HashSet<_> = project.arrays.iter().map(|a| a.id).collect();
    for r in statics.iter().filter(|r| known.contains(&r.array_id)) {
        match &r.outcome {
            FieldOutcome::Ok { result } if !result.ok => {
                let item = items.add(Layout, Error, "staticsExceeded");
                item.text("face", field(r.array_id));
                if let Some(u) = result.max_utilisation {
                    item.num("percent", (u * 100.0).round());
                }
            }
            FieldOutcome::Ok { .. } => {}
            FieldOutcome::Failed { error } => {
                items
                    .add(Layout, Error, "staticsFailed")
                    .text("face", field(r.array_id))
                    .text("reason", &error.key);
            }
        }
    }

    // Connection.
    if active > 0 {
        let w = &project.wiring;
        if w.inverters.is_empty() {
            items.add(Connection, Todo, "noInverter");
        } else {
            let report = pv_electrical::check(project);
            if report.unassigned_modules > 0 {
                items
                    .add(Connection, Warning, "unassignedModules")
                    .num("count", f64::from(report.unassigned_modules));
            }
            let mut issues: Vec<_> = report
                .issues
                .iter()
                .chain(report.inverters.iter().flat_map(|i| {
                    i.issues
                        .iter()
                        .chain(i.trackers.iter().flat_map(|t| t.issues.iter()))
                }))
                .chain(pv_electrical::cabling::cabling(project).issues.iter())
                .filter(|i| i.severity >= Severity::Warning)
                .cloned()
                .collect();
            issues.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.key.cmp(&b.key)));
            // The same finding on several strings or trackers is listed once.
            issues.dedup_by(|a, b| a.key == b.key && a.params == b.params);
            let more = issues.len().saturating_sub(MAX_WIRING_ITEMS);
            for i in issues.into_iter().take(MAX_WIRING_ITEMS) {
                let level = if i.severity == Severity::Error {
                    Error
                } else {
                    Warning
                };
                items.raw(Connection, level, i.key, i.params);
            }
            if more > 0 {
                #[allow(clippy::cast_precision_loss)] // A count of findings.
                items
                    .add(Connection, Warning, "moreWiringIssues")
                    .num("count", more as f64);
            }
        }
    }

    // Consumption.
    if active > 0 && project.consumption.profile.is_none() {
        items.add(Consumption, Todo, "noLoadProfile");
    }

    let mut items = items.0;
    // Stable: within a level, the order of the checks above.
    items.sort_by(|a, b| a.step.cmp(&b.step).then(b.level.cmp(&a.level)));
    let steps = STEPS
        .iter()
        .map(|&step| StepHealth {
            step,
            worst: items
                .iter()
                .filter(|i| i.step == step)
                .map(|i| i.level)
                .max(),
        })
        .collect();
    ProjectHealth { steps, items }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pv_model::StressPreset;

    fn keys(h: &ProjectHealth, step: HealthStep) -> Vec<&str> {
        h.items
            .iter()
            .filter(|i| i.step == step)
            .map(|i| i.key.as_str())
            .collect()
    }

    #[test]
    fn empty_project_lists_what_to_do() {
        let h = health(&Project::empty("P"), &[]);
        assert_eq!(
            keys(&h, HealthStep::Building),
            ["health.noLocation", "health.noBuilding"]
        );
        assert!(
            keys(&h, HealthStep::Roof).is_empty(),
            "no roof before a building"
        );
        assert!(keys(&h, HealthStep::Layout).is_empty());
        assert_eq!(h.steps.len(), 5);
        assert_eq!(h.steps[0].worst, Some(HealthLevel::Todo));
        assert_eq!(h.steps[1].worst, None);
    }

    #[test]
    fn laid_out_project_reports_per_step() {
        let p = StressPreset::Residential1k.build();
        let h = health(&p, &[]);
        let roof = keys(&h, HealthStep::Roof);
        // Every face with modules lacks its covering (stress projects never set one).
        assert!(roof.iter().all(|k| *k == "health.noCovering"), "{roof:?}");
        // Several buildings: the face is named with its building.
        assert!(p.buildings.len() > 1);
        let first = h
            .items
            .iter()
            .find(|i| i.key == "health.noCovering")
            .unwrap();
        let Some(ErrorParam::Text(face)) = first.params.get("face") else {
            panic!("face parameter")
        };
        assert!(face.contains(" · "), "{face}");
        assert!(keys(&h, HealthStep::Layout)
            .iter()
            .all(|k| *k != "health.noModules"));
        assert_eq!(
            keys(&h, HealthStep::Consumption),
            ["health.noLoadProfile"],
            "a project with modules asks for a load profile"
        );
        let connection = keys(&h, HealthStep::Connection);
        assert!(
            !connection.is_empty(),
            "connection findings: {connection:?}"
        );
        assert!(connection.len() <= MAX_WIRING_ITEMS + 1);
        // Sorted by step, the most serious first within a step.
        for pair in h.items.windows(2) {
            assert!(
                pair[0].step < pair[1].step
                    || (pair[0].step == pair[1].step && pair[0].level >= pair[1].level)
            );
        }
    }

    #[test]
    fn failed_statics_are_errors_of_the_layout() {
        let p = StressPreset::Residential1k.build();
        let id = p.arrays[0].id;
        let report = FieldReport {
            array_id: id,
            seq: 1,
            input_fingerprint: String::new(),
            outcome: FieldOutcome::Failed {
                error: pv_model::CommandError::new("errors.statics.noSite"),
            },
        };
        let h = health(&p, &[report]);
        let item = h
            .items
            .iter()
            .find(|i| i.key == "health.staticsFailed")
            .expect("statics failure listed");
        assert_eq!(item.level, HealthLevel::Error);
        assert_eq!(
            h.steps
                .iter()
                .find(|s| s.step == HealthStep::Layout)
                .and_then(|s| s.worst),
            Some(HealthLevel::Error)
        );
    }
}
