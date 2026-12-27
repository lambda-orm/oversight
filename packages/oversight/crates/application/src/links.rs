//! The links to the tools people look at the telemetry with (Grafana, Kibana…), each already on what is looked at (docs/OVERSIGHT.md §7.7).
//! Nothing is asked of a tool: its address is worked out from the block of `ui` and the one of the store it reads.
use std::collections::BTreeMap;

use oversight_domain::Aspect;
use serde::Serialize;
use serde_json::{Map, Value};

/// What a tool shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Signal {
    Metrics,
    Logs,
    Traces,
}

impl Signal {
    pub const ALL: [Self; 3] = [Self::Metrics, Self::Logs, Self::Traces];

    pub fn name(self) -> &'static str {
        match self {
            Self::Metrics => "metrics",
            Self::Logs => "logs",
            Self::Traces => "traces",
        }
    }

    pub fn aspect(self) -> Aspect {
        match self {
            Self::Metrics => Aspect::Metrics,
            Self::Logs => Aspect::Logs,
            Self::Traces => Aspect::Traces,
        }
    }
}

/// The store a tool reads: what of its block says how it is asked, never its credentials.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    pub adapter: String,
    /// What each OpenTelemetry attribute is called in it.
    pub fields: BTreeMap<String, String>,
    /// Its table, index or stream, if the block says it.
    pub table: Option<String>,
}

impl Store {
    pub(crate) fn of(settings: &Map<String, Value>) -> Self {
        let text = |key: &str| settings.get(key).and_then(Value::as_str);
        let fields = settings.get("fields").and_then(Value::as_object);
        Self {
            adapter: text("adapter").unwrap_or_default().to_owned(),
            fields: fields
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect(),
            table: ["table", "index", "stream"]
                .iter()
                .find_map(|k| text(k))
                .map(str::to_owned),
        }
    }
}

/// A link to a tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Link {
    pub signal: Signal,
    /// What the tool is called: `Grafana`.
    pub tool: String,
    pub url: String,
}
