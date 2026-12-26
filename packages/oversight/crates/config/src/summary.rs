//! What the scenario defines besides its services and views (§4.9): the stages, the sources and the platforms, as
//! they are told to who asks. Nothing of a credential is here.
use oversight_domain::Text;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::Scenario;
use crate::definition::DEPLOYMENT;
use crate::places::{NetworkInfo, VolumeInfo};

const SIGNALS: [&str; 5] = ["metrics", "logs", "traces", "errors", "ui"];

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Definition {
    pub site: String,
    pub stages: Vec<StageInfo>,
    pub sources: Vec<SourceInfo>,
    pub platforms: Vec<PlatformInfo>,
    pub networks: Vec<NetworkInfo>,
    pub volumes: Vec<VolumeInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StageInfo {
    pub name: String,
    pub title: Text,
    pub description: Text,
    /// The one it runs with.
    pub active: bool,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceInfo {
    pub name: String,
    pub adapter: String,
    /// `deployment` (where the services run) or `observability` (where their telemetry is).
    pub kind: &'static str,
    /// What it has: metrics, logs, traces, errors, ui.
    pub signals: Vec<String>,
    /// The signals it is the default source of.
    pub defaults: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mapping: Option<String>,
    /// Where it is, without credentials: only known of the ones in use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Whether the active stage uses it.
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlatformInfo {
    pub name: String,
    pub adapter: String,
    pub default: bool,
}

fn kind_of(adapter: &str) -> &'static str {
    if DEPLOYMENT.contains(&adapter) {
        "deployment"
    } else {
        "observability"
    }
}

/// What was declared in `infrastructure`, before a stage was chosen.
#[derive(Default)]
pub struct Declared {
    pub sources: Vec<SourceInfo>,
    /// Stage → its sources, by name.
    pub stages: Vec<(String, Vec<String>)>,
}

impl Declared {
    pub fn of(
        sources: &Map<String, Value>,
        stages: &Map<String, Value>,
        signals_of: &dyn Fn(&str, &Value) -> Vec<String>,
    ) -> Self {
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let all = sources.iter().map(|(name, s)| {
            let adapter = text(s, "adapter").unwrap_or_default();
            SourceInfo {
                name: name.clone(),
                signals: signals_of(&adapter, s),
                defaults: vec![],
                mapping: text(s, "mapping").or_else(|| {
                    s.pointer("/signals/metrics/mapping")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                }),
                url: None,
                active: false,
                kind: kind_of(&adapter),
                adapter,
            }
        });
        let of_stage = |stage: &Value| match stage.get("sources").and_then(Value::as_array) {
            None => sources.keys().cloned().collect(),
            Some(list) => {
                let own = text(stage, "platform");
                let names = list
                    .iter()
                    .filter_map(|s| s.as_str().or_else(|| s.get("name").and_then(Value::as_str)))
                    .map(str::to_owned);
                own.into_iter().chain(names).collect::<Vec<_>>()
            }
        };
        Self {
            sources: all.collect(),
            stages: stages
                .iter()
                .map(|(name, s)| (name.clone(), of_stage(s)))
                .collect(),
        }
    }
}

/// The definition as the scenario runs, and what it declares and doesn't use.
pub fn definition(s: &Scenario, declared: Declared) -> Definition {
    let mut sources = declared.sources;
    for signal in SIGNALS {
        let of_signal = s.observability.get(signal).and_then(Value::as_object);
        for (name, source) in of_signal.into_iter().flatten() {
            let Some(adapter) = source.get("adapter").and_then(Value::as_str) else {
                continue;
            };
            let at = sources
                .iter()
                .position(|x| x.name == *name)
                .unwrap_or_else(|| {
                    sources.push(SourceInfo {
                        name: name.clone(),
                        adapter: adapter.to_owned(),
                        kind: kind_of(adapter),
                        signals: vec![],
                        defaults: vec![],
                        mapping: None,
                        url: None,
                        active: true,
                    });
                    sources.len() - 1
                });
            let known = &mut sources[at];
            known.active = true;
            if !known.signals.iter().any(|x| x == signal) {
                known.signals.push(signal.to_owned());
            }
            if source.get("default").and_then(Value::as_bool) == Some(true) {
                known.defaults.push(signal.to_owned());
            }
            if known.url.is_none() {
                known.url = source.get("url").and_then(Value::as_str).map(open_url);
            }
        }
    }
    for (name, platform) in &s.platforms {
        if let Some(known) = sources.iter_mut().find(|x| x.name == *name) {
            known.active = true;
            known.url = platform
                .settings
                .get("endpoint")
                .and_then(Value::as_str)
                .map(open_url);
        }
    }
    sources.sort_by(|a, b| a.name.cmp(&b.name));
    let in_use: Vec<String> = sources
        .iter()
        .filter(|x| x.active)
        .map(|x| x.name.clone())
        .collect();
    let stage = |name: &String| {
        let known = s.catalog.stages.get(name);
        let active = s.stage.as_ref() == Some(name) || s.instance.stages.contains(name);
        let its = declared.stages.iter().find(|(n, _)| n == name);
        StageInfo {
            title: known.map_or_else(|| Text::Plain(name.clone()), |k| k.name.clone()),
            description: known.map(|k| k.description.clone()).unwrap_or_default(),
            sources: match its {
                Some((_, its)) => its.clone(),
                None if active => in_use.clone(),
                None => vec![],
            },
            name: name.clone(),
            active,
        }
    };
    Definition {
        site: s.instance.site.clone(),
        stages: s.stages.iter().map(stage).collect(),
        platforms: s
            .platforms
            .iter()
            .map(|(name, p)| PlatformInfo {
                name: name.clone(),
                adapter: p.adapter.clone(),
                default: p.default,
            })
            .collect(),
        sources,
        networks: vec![],
        volumes: vec![],
    }
}

/// A URL without what may be a secret in it: its user and its query.
fn open_url(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let host = host.rsplit('@').next().unwrap_or_default();
            format!("{scheme}://{host}{path}")
        }
        None => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::open_url;

    #[test]
    fn a_url_is_told_without_secrets() {
        for (url, told) in [
            ("http://loki:3100", "http://loki:3100"),
            ("https://u:p@w@host/a?token=x#y", "https://host/a"),
            ("https://host/a@b", "https://host/a@b"),
        ] {
            assert_eq!(open_url(url), told);
        }
    }
}
