//! The alerts that fire now in the environment's tools, each with the service it is of (docs/OVERSIGHT.md §7.6). oversight reads them: the
//! rules, the silences and who is told stay in each tool.
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::ports::Fired;
use crate::traces::Directory;

/// How serious one is, whatever its tool calls it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Critical,
    Warning,
    Info,
}

impl Level {
    /// What isn't known, or isn't said, is a warning: neither hidden nor shouted.
    fn of(severity: Option<&str>) -> Self {
        match severity.map(str::to_lowercase).as_deref() {
            Some(
                "critical" | "crit" | "page" | "fatal" | "emergency" | "error" | "high"
                | "disaster" | "major" | "p1" | "sev1",
            ) => Self::Critical,
            Some("info" | "information" | "informational" | "none" | "low" | "p4" | "p5") => {
                Self::Info
            }
            _ => Self::Warning,
        }
    }
}

/// An alert, and what it is of.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    #[serde(flatten)]
    pub fired: Fired,
    pub level: Level,
    /// The source it comes from.
    pub source: String,
    /// The service of the domain it is of.
    pub service_id: Option<String>,
    pub host: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Alerts {
    pub alerts: Vec<Alert>,
    /// The sources that couldn't be read, and why.
    pub errors: BTreeMap<String, String>,
}

/// The labels that say the service by its identity, and the ones that say it by another name it has.
const SERVICE: [&str; 2] = ["service.name", "service_name"];
const CALLED: [&str; 5] = ["service", "job", "container", "app", "deployment"];
const HOST: [&str; 4] = ["host.name", "host_name", "host", "instance"];

fn alert(source: &str, fired: Fired, directory: &Directory) -> Alert {
    let label = |name: &&str| fired.labels.get(*name).filter(|v| !v.is_empty());
    let service_id = SERVICE
        .iter()
        .filter_map(label)
        .find_map(|v| directory.sender(v))
        .or_else(|| {
            // `job` may have the namespace before: `shop/orders`
            let mut names = CALLED.iter().filter_map(label);
            names.find_map(|v| directory.address(v.rsplit('/').next().unwrap_or(v)))
        });
    // `instance` has its port
    let host = HOST.iter().filter_map(label).next();
    let host = host.map(|h| h.split(':').next().unwrap_or(h).to_owned());
    Alert {
        level: Level::of(fired.severity.as_deref()),
        source: source.to_owned(),
        service_id,
        host,
        fired,
    }
}

/// The ones of several sources, the most serious first and, of the same, the latest. `only`: the ones of these services.
pub(crate) fn told(
    found: Vec<(String, Vec<Fired>)>,
    directory: &Directory,
    only: Option<&BTreeSet<String>>,
) -> Vec<Alert> {
    let mut out: Vec<Alert> = found
        .into_iter()
        .flat_map(|(source, list)| list.into_iter().map(move |f| (source.clone(), f)))
        .map(|(source, f)| alert(&source, f, directory))
        .filter(|a| only.is_none_or(|ids| a.service_id.as_ref().is_some_and(|id| ids.contains(id))))
        .collect();
    out.sort_by(|a, b| {
        let seen = |a: &Alert| (a.fired.silenced, a.level);
        seen(a)
            .cmp(&seen(b))
            .then_with(|| b.fired.since.cmp(&a.fired.since))
            .then_with(|| a.fired.name.cmp(&b.fired.name))
    });
    out
}
