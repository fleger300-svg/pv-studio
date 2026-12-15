//! Project health: what is missing or wrong, step by step (site and building, roof, layout,
//! connection, consumption). The checks only read the project and the statics already
//! computed; the wiring and cabling findings are those of `pv-electrical`, passed on as
//! they are.
//!
//! Only the data the project's purpose needs is asked for ([`pv_model::Purpose`]): a quick
//! offer needs the site and the fields typed in, not a building; the statics need no load
//! profile; and so on. Each check belongs to a [`Topic`]; the purpose says which topics count.

use std::collections::{BTreeMap, HashMap};

use pv_electrical::Severity;
use pv_model::{ErrorParam, ModuleState, Project, Purpose};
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
    /// Whether the purpose needs anything of this step (a quick offer needs no roof).
    pub relevant: bool,
    #[specta(optional)]
    pub worst: Option<HealthLevel>,
}

/// What a check is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Topic {
    /// Address and coordinates.
    Location,
    /// Weather year.
    Weather,
    /// Buildings and their roof faces.
    Building,
    /// SIA data of the buildings (snow, wind) and roof coverings: the statics' inputs.
    StaticsInput,
    /// Modules laid out and their module type.
    Layout,
    /// Mounting system of the arrays.
    Mounting,
    /// Statics results.
    Statics,
    /// Inverters, strings and cabling.
    Wiring,
    /// Load profile.
    Load,
    /// PV fields typed in by hand (no 3-D).
    QuickField,
}

/// Whether `topic` counts for `purpose`; `laid_out`: modules are laid out in 3-D. Without
/// them, a quick offer, a production or a self-consumption study is designed from fields typed
/// in by hand, which stand for the building, roof, layout and wiring.
fn counts(purpose: Purpose, topic: Topic, laid_out: bool) -> bool {
    use Topic::{
        Building, Layout, Load, Location, Mounting, QuickField, Statics, StaticsInput, Weather,
        Wiring,
    };
    let three_d = matches!(topic, Building | StaticsInput | Layout | Mounting | Wiring);
    match purpose {
        Purpose::Full => topic != QuickField,
        Purpose::QuickOffer => {
            matches!(topic, Location | Weather)
                // Modules laid out after all: the quote prices them and their mounting.
                || if laid_out {
                    matches!(topic, Layout | Mounting)
                } else {
                    topic == QuickField
                }
        }
        Purpose::Statics => matches!(
            topic,
            Location | Building | StaticsInput | Layout | Mounting | Statics
        ),
        Purpose::Production | Purpose::SelfConsumption => {
            matches!(topic, Location | Weather)
                || (purpose == Purpose::SelfConsumption && topic == Load)
                || if laid_out {
                    matches!(topic, Building | Layout | Wiring)
                } else {
                    topic == QuickField
                }
        }
        Purpose::Plans => three_d || topic == Statics,
    }
}

/// The project's health.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProjectHealth {
    /// What the project is for: only its data is asked for.
    pub purpose: Purpose,
    /// Every step, in workflow order.
    pub steps: Vec<StepHealth>,
    /// Findings, in workflow order, the most serious first within a step.
    pub items: Vec<HealthItem>,
}

/// Findings, each with its topic (dropped at the end when the purpose does not need it).
struct Items(Vec<(Topic, HealthItem)>);

impl Items {
    fn add(
        &mut self,
        topic: Topic,
        step: HealthStep,
        level: HealthLevel,
        name: &str,
    ) -> &mut HealthItem {
        self.raw(
            topic,
            step,
            level,
            format!("health.{name}"),
            BTreeMap::new(),
        )
    }
    fn raw(
        &mut self,
        topic: Topic,
        step: HealthStep,
        level: HealthLevel,
        key: String,
        params: BTreeMap<String, ErrorParam>,
    ) -> &mut HealthItem {
        self.0.push((
            topic,
            HealthItem {
                step,
                level,
                key,
                params,
            },
        ));
        &mut self.0.last_mut().expect("just pushed").1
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

impl ProjectHealth {
    /// Adds findings checked elsewhere (the quick offer's quote, which needs the price
    /// catalog): kept in workflow order, the most serious first, and counted in their step.
    pub fn extend(&mut self, items: impl IntoIterator<Item = HealthItem>) {
        self.items.extend(items);
        self.items
            .sort_by(|a, b| a.step.cmp(&b.step).then(b.level.cmp(&a.level)));
        for s in &mut self.steps {
            s.worst = self
                .items
                .iter()
                .filter(|i| i.step == s.step)
                .map(|i| i.level)
                .max();
        }
    }
}

impl HealthItem {
    /// A finding `health.<name>` with text parameters.
    #[must_use]
    pub fn new(step: HealthStep, level: HealthLevel, name: &str, texts: &[(&str, String)]) -> Self {
        Self {
            step,
            level,
            key: format!("health.{name}"),
            params: texts
                .iter()
                .map(|(k, v)| ((*k).to_owned(), ErrorParam::Text(v.clone())))
                .collect(),
        }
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
    use Topic::{
        Building as BuildingT, Layout as LayoutT, Load, Location, Mounting, QuickField, Statics,
        StaticsInput, Weather, Wiring,
    };
    let mut items = Items(Vec::new());
    let purpose = project.goal.purpose;

    // Site and building.
    let site = &project.site;
    if site.location.is_none() {
        items.add(Location, Building, Todo, "noLocation");
    } else if site.weather.is_none() {
        items.add(Weather, Building, Todo, "noWeather");
    }
    if project.buildings.is_empty() {
        items.add(BuildingT, Building, Todo, "noBuilding");
    }
    for b in project.buildings.iter().filter(|b| b.site.is_none()) {
        items
            .add(StaticsInput, Building, Warning, "noSiteData")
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
        items.add(BuildingT, Roof, Todo, "noRoofFace");
    }
    let used_faces: std::collections::HashSet<_> =
        project.arrays.iter().map(|a| a.roof_face_id).collect();
    for f in project
        .roof_faces
        .iter()
        .filter(|f| used_faces.contains(&f.id) && f.covering.is_none())
    {
        items
            .add(StaticsInput, Roof, Warning, "noCovering")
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
        items.add(LayoutT, Layout, Todo, "noModules");
    }
    for a in &project.arrays {
        let face = face_name.get(&a.roof_face_id).copied().unwrap_or("?");
        if a.module.is_none() {
            items
                .add(LayoutT, Layout, Error, "noModuleType")
                .text("face", face);
        }
        if a.mounting.is_none() {
            items
                .add(Mounting, Layout, Warning, "noMounting")
                .text("face", face);
        }
    }
    let known: std::collections::HashSet<_> = project.arrays.iter().map(|a| a.id).collect();
    for r in statics.iter().filter(|r| known.contains(&r.array_id)) {
        match &r.outcome {
            FieldOutcome::Ok { result } if !result.ok => {
                let item = items.add(Statics, Layout, Error, "staticsExceeded");
                item.text("face", field(r.array_id));
                if let Some(u) = result.max_utilisation {
                    item.num("percent", (u * 100.0).round());
                }
            }
            FieldOutcome::Ok { .. } => {}
            FieldOutcome::Failed { error } => {
                items
                    .add(Statics, Layout, Error, "staticsFailed")
                    .text("face", field(r.array_id))
                    .text("reason", &error.key);
            }
        }
    }

    // Connection.
    if active > 0 {
        let w = &project.wiring;
        if w.inverters.is_empty() {
            items.add(Wiring, Connection, Todo, "noInverter");
        } else {
            let report = pv_electrical::check(project);
            if report.unassigned_modules > 0 {
                items
                    .add(Wiring, Connection, Warning, "unassignedModules")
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
                items.raw(Wiring, Connection, level, i.key, i.params);
            }
            if more > 0 {
                #[allow(clippy::cast_precision_loss)] // A count of findings.
                items
                    .add(Wiring, Connection, Warning, "moreWiringIssues")
                    .num("count", more as f64);
            }
        }
    }

    // Fields typed in by hand: they replace the 3-D design of a quick offer or a production.
    let laid_out = active > 0;
    let quick = !laid_out && !project.quick.arrays.is_empty();
    if !laid_out && project.quick.arrays.is_empty() {
        items.add(QuickField, Building, Todo, "noQuickField");
    }

    // Consumption.
    if (active > 0 || quick) && project.consumption.profile.is_none() {
        items.add(Load, Consumption, Todo, "noLoadProfile");
    }

    let mut items: Vec<HealthItem> = items
        .0
        .into_iter()
        .filter(|(topic, _)| counts(purpose, *topic, laid_out))
        .map(|(_, item)| item)
        .collect();
    // Stable: within a level, the order of the checks above.
    items.sort_by(|a, b| a.step.cmp(&b.step).then(b.level.cmp(&a.level)));
    let topics_of = |step: HealthStep| -> &'static [Topic] {
        match step {
            Building => &[Location, Weather, BuildingT, StaticsInput, QuickField],
            Roof => &[BuildingT, StaticsInput],
            Layout => &[LayoutT, Mounting, Statics],
            Connection => &[Wiring],
            Consumption => &[Load],
        }
    };
    let steps = STEPS
        .iter()
        .map(|&step| StepHealth {
            step,
            relevant: topics_of(step)
                .iter()
                .any(|t| counts(purpose, *t, laid_out)),
            worst: items
                .iter()
                .filter(|i| i.step == step)
                .map(|i| i.level)
                .max(),
        })
        .collect();
    ProjectHealth {
        purpose,
        steps,
        items,
    }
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

    fn relevant(h: &ProjectHealth) -> Vec<HealthStep> {
        h.steps
            .iter()
            .filter(|s| s.relevant)
            .map(|s| s.step)
            .collect()
    }

    #[test]
    fn a_quick_offer_asks_for_the_site_and_the_fields_only() {
        let mut p = Project::empty("Q");
        p.goal.purpose = Purpose::QuickOffer;
        let h = health(&p, &[]);
        assert_eq!(
            h.items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["health.noLocation", "health.noQuickField"],
            "no building, roof, layout nor load asked for"
        );
        assert_eq!(relevant(&h), [HealthStep::Building]);
        // A field typed in: only the location is left.
        p.quick.arrays.push(pv_model::QuickArray {
            name: "S".into(),
            peak_kw: 10.0,
            tilt_deg: 30.0,
            azimuth_deg: 180.0,
            free_standing: false,
        });
        let h = health(&p, &[]);
        assert_eq!(
            h.items.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["health.noLocation"]
        );
        // Self-consumption from the same fields: the load is asked for, no building.
        p.goal.purpose = Purpose::SelfConsumption;
        let h = health(&p, &[]);
        assert!(h.items.iter().any(|i| i.key == "health.noLoadProfile"));
        assert!(!h.items.iter().any(|i| i.key == "health.noBuilding"));
        assert_eq!(
            relevant(&h),
            [HealthStep::Building, HealthStep::Consumption]
        );
    }

    #[test]
    fn statics_only_needs_no_wiring_nor_load_and_full_is_unchanged() {
        let mut p = StressPreset::Residential1k.build();
        let full = health(&p, &[]);
        assert!(full.steps.iter().all(|s| s.relevant));
        assert!(!full.items.iter().any(|i| i.key == "health.noQuickField"));
        p.goal.purpose = Purpose::Statics;
        let h = health(&p, &[]);
        assert!(keys(&h, HealthStep::Connection).is_empty());
        assert!(keys(&h, HealthStep::Consumption).is_empty());
        assert!(!h.items.iter().any(|i| i.key == "health.noWeather"));
        // The coverings are statics inputs: still asked for.
        assert!(keys(&h, HealthStep::Roof)
            .iter()
            .all(|k| *k == "health.noCovering"));
        assert_eq!(
            relevant(&h),
            [HealthStep::Building, HealthStep::Roof, HealthStep::Layout]
        );
        // Plans: the wiring counts (string plan), the load does not.
        p.goal.purpose = Purpose::Plans;
        let h = health(&p, &[]);
        assert!(!keys(&h, HealthStep::Connection).is_empty());
        assert!(keys(&h, HealthStep::Consumption).is_empty());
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
