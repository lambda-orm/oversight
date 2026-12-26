//! The alerts that fire now, by the API v2 of Alertmanager: its own (`url: http://alertmanager:9093`), and the ones of whoever speaks
//! it: Grafana (`url: http://grafana:3000/api/alertmanager/grafana`), Mimir (`…/alertmanager`).
use std::collections::BTreeMap;

use oversight_application::{AlertSource, AppResult, Fired, TelemetryFactory};
use serde_json::{Map, Value};

use crate::rest::Rest;

pub struct AlertmanagerFactory;

impl TelemetryFactory for AlertmanagerFactory {
    fn adapter(&self) -> &'static str {
        "alertmanager"
    }

    fn alerts(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn AlertSource>, String>> {
        let rest = Rest::from(name, s, "http://alertmanager:9093", &[]);
        Some(rest.map(|r| Box::new(Alertmanager(r)) as Box<dyn AlertSource>))
    }
}

struct Alertmanager(Rest);

impl AlertSource for Alertmanager {
    fn alerts(&self) -> AppResult<Vec<Fired>> {
        let answer = self.0.json(self.0.get("/api/v2/alerts", &[])?)?;
        let list = answer
            .as_array()
            .ok_or_else(|| self.0.failed("it isn't the API of Alertmanager"))?;
        Ok(list.iter().map(fired).collect())
    }
}

fn texts(v: &Value, key: &str) -> BTreeMap<String, String> {
    v.get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
}

pub(crate) fn fired(v: &Value) -> Fired {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut labels = texts(v, "labels");
    let annotations = texts(v, "annotations");
    let state = v.pointer("/status/state").and_then(Value::as_str);
    Fired {
        id: text(v, "fingerprint").unwrap_or_default(),
        name: labels.remove("alertname").unwrap_or_default(),
        severity: labels.remove("severity"),
        silenced: state == Some("suppressed"),
        since: text(v, "startsAt").unwrap_or_default(),
        summary: ["summary", "message", "description"]
            .iter()
            .find_map(|k| annotations.get(*k).cloned()),
        // where it is explained, and if not, what gave it
        url: ["runbook_url", "dashboard_url"]
            .iter()
            .find_map(|k| annotations.get(*k).cloned())
            .or_else(|| text(v, "generatorURL"))
            .filter(|u| u.starts_with("http://") || u.starts_with("https://")),
        labels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_alert_with_its_annotations() {
        let a = fired(&json!({
            "annotations": { "description": "more", "runbook_url": "javascript:alert(1)", "summary": "5% of errors" },
            "fingerprint": "c5", "startsAt": "2026-12-26T20:58:46.000Z", "status": { "state": "suppressed" },
            "generatorURL": "http://prom/graph", "labels": { "alertname": "HighErrors", "service_name": "orders", "severity": "critical" }
        }));
        assert_eq!(
            (a.name.as_str(), a.severity.as_deref()),
            ("HighErrors", Some("critical"))
        );
        assert_eq!(a.summary.as_deref(), Some("5% of errors"));
        assert!(a.silenced);
        assert_eq!(a.url, None, "only a link of the web");
        assert_eq!(a.labels.len(), 1);
    }
}
