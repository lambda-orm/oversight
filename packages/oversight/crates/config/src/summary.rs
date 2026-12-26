//! What the scenario defines besides its services and views (§4.9): the tool that deploys them, where their telemetry is, the
//! networks and the volumes, as they are told to who asks. Nothing of a credential is here.
use serde::Serialize;
use serde_json::Value;

use crate::places::{NetworkInfo, VolumeInfo};
use crate::{SIGNALS, Scenario};

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    pub site: String,
    /// What runs the services; none, of an oversight that supervises nothing.
    pub deploy_tool: Option<DeployToolInfo>,
    pub observability: Vec<SignalInfo>,
    pub networks: Vec<NetworkInfo>,
    pub volumes: Vec<VolumeInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeployToolInfo {
    pub name: String,
    /// `docker`, `kubernetes`.
    pub adapter: String,
}

/// Where a signal is read from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SignalInfo {
    /// `logs`, `metrics`, `traces`, `errors` or `ui`.
    pub signal: &'static str,
    pub name: String,
    pub adapter: String,
    /// Where it is, without credentials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

pub fn definition(s: &Scenario) -> Definition {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let tool = s
        .platforms
        .iter()
        .find(|(_, p)| p.default)
        .or_else(|| s.platforms.iter().next());
    let mut observability = vec![];
    for signal in SIGNALS {
        let all = s.observability.get(signal).and_then(Value::as_object);
        for (name, store) in all.into_iter().flatten() {
            if let Some(adapter) = text(store, "adapter") {
                observability.push(SignalInfo {
                    signal,
                    name: name.clone(),
                    adapter,
                    url: text(store, "url").map(|u| open_url(&u)),
                });
            }
        }
    }
    Definition {
        site: s.instance.site.clone(),
        deploy_tool: tool.map(|(name, p)| DeployToolInfo {
            name: name.clone(),
            adapter: p.adapter.clone(),
        }),
        observability,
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
