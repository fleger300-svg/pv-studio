//! Translated messages: an i18n key (`nibt.…`) and its parameters.

use std::collections::BTreeMap;

use pv_model::ErrorParam;
use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Msg {
    pub key: String,
    pub params: BTreeMap<String, ErrorParam>,
}

impl Msg {
    /// Message `nibt.<name>`.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            key: format!("nibt.{name}"),
            params: BTreeMap::new(),
        }
    }

    /// Adds a number, rounded to 2 decimals.
    #[must_use]
    pub fn num(mut self, name: &str, v: f64) -> Self {
        let r = (v * 100.0).round() / 100.0;
        self.params.insert(name.into(), ErrorParam::Number(r));
        self
    }

    #[must_use]
    pub fn text(mut self, name: &str, v: impl Into<String>) -> Self {
        self.params.insert(name.into(), ErrorParam::Text(v.into()));
        self
    }

    /// The key without its `nibt.` prefix (tests).
    #[must_use]
    pub fn name(&self) -> &str {
        self.key.strip_prefix("nibt.").unwrap_or(&self.key)
    }
}
