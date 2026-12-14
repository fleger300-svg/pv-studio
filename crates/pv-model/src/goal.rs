//! What the project is for, chosen when it starts: a complete project, or one part only (a
//! quick offer, the statics, the production…). The project health only asks for the data
//! of that part. Replaced as a whole by `SetGoal`.

use serde::{Deserialize, Serialize};
use specta::Type;

/// The purpose of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Purpose {
    /// Everything: site, building, roof, layout, statics, connection, consumption.
    #[default]
    Full,
    /// A priced offer from the PV fields typed in by hand (no 3-D needed).
    QuickOffer,
    /// The statics of a layout only.
    Statics,
    /// The production only (from a layout or from fields typed in by hand).
    Production,
    /// Self-consumption and battery: the production and the site's load.
    SelfConsumption,
    /// The plans only (string plan, ballast plan).
    Plans,
}

/// What the project is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Goal {
    pub purpose: Purpose,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_are_complete_projects() {
        let g: Goal = serde_json::from_str("{}").unwrap();
        assert_eq!(g.purpose, Purpose::Full);
        let q: Goal = serde_json::from_str(r#"{"purpose":"quickOffer"}"#).unwrap();
        assert_eq!(q.purpose, Purpose::QuickOffer);
    }
}
