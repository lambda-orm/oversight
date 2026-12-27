//! Grafana: Explore over the data source that reads each store. `datasources` has their uids by type: `prometheus`, `loki`, `tempo`,
//! `jaeger`, `influxdb`, `victoriametrics-logs-datasource`. Without the uid of the type a store needs, there is no link to it.
//! `orgId` (default 1).
use std::collections::BTreeMap;

use oversight_application::{LinkQuery, Signal, Store};
use serde_json::{Value, json};

use crate::text::{conditions, encoded, labels, logsql, quoted, range, sql};
use crate::{Block, Tool};

const VICTORIALOGS: &str = "victoriametrics-logs-datasource";
/// How far back the trace of a link is looked for, by the ones that need to know.
const TRACE_RANGE: &str = "7d";

struct Grafana {
    url: String,
    org: String,
    datasources: BTreeMap<String, String>,
}

pub fn build(b: &Block) -> Result<Box<dyn Tool>, String> {
    let org = b.0.get("orgId");
    let org = org.map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned));
    let org = org.unwrap_or_else(|| "1".into());
    if !org.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("orgId `{org}`: a number"));
    }
    Ok(Box::new(Grafana {
        url: b.url()?,
        org,
        datasources: b.texts("datasources"),
    }))
}

impl Grafana {
    fn explore(&self, kind: &str, query: Value, since: &str) -> Option<String> {
        let uid = self.datasources.get(kind).filter(|u| !u.is_empty())?;
        let mut asked = json!({ "refId": "A", "datasource": { "type": kind, "uid": uid } });
        if let (Some(asked), Value::Object(query)) = (asked.as_object_mut(), query) {
            asked.extend(query);
        }
        let panes = json!({ "oversight": {
            "datasource": uid,
            "queries": [asked],
            "range": { "from": format!("now-{since}"), "to": "now" }
        } });
        Some(format!(
            "{}/explore?schemaVersion=1&orgId={}&panes={}",
            self.url,
            self.org,
            encoded(&panes.to_string())
        ))
    }
}

fn rows(table: &str, condition: &str) -> Value {
    let text = format!(
        "SELECT * FROM \"{}\" WHERE {condition} AND $__timeFilter(time) ORDER BY time DESC LIMIT 1000",
        table.replace('"', "\"\"")
    );
    json!({ "rawSql": text, "rawQuery": true, "format": "table" })
}

impl Tool for Grafana {
    fn service(&self, q: &LinkQuery) -> Option<String> {
        let (store, of) = (q.store, q.selector);
        let name = of.attributes.get("service.name")?;
        let since = range(q.since_secs);
        let (kind, query) = match (q.signal, store.adapter.as_str()) {
            (Signal::Metrics, "prometheus" | "victoriametrics") => {
                ("prometheus", json!({ "expr": labels(store, of) }))
            }
            (Signal::Logs, "loki") => ("loki", json!({ "expr": labels(store, of) })),
            (Signal::Logs, "victorialogs") => (VICTORIALOGS, json!({ "expr": logsql(store, of) })),
            (Signal::Traces, "tempo" | "victoriatraces") => {
                let found = conditions(
                    store,
                    of,
                    |a| format!("resource.{a}"),
                    |k, v| format!("{k}={}", quoted(v)),
                );
                let query = format!("{{{}}}", found.join(" && "));
                ("tempo", json!({ "queryType": "traceql", "query": query }))
            }
            (Signal::Traces, "jaeger") => (
                "jaeger",
                json!({ "queryType": "search", "service": name, "limit": 20 }),
            ),
            // its other attributes are inside of a column
            (Signal::Logs | Signal::Traces, "influxdb") => {
                let default = if q.signal == Signal::Logs {
                    "logs"
                } else {
                    "spans"
                };
                let table = store.table.as_deref().unwrap_or(default);
                let condition = format!("\"service.name\" = {}", sql(name));
                ("influxdb", rows(table, &condition))
            }
            _ => return None,
        };
        self.explore(kind, query, &since)
    }

    fn trace(&self, store: &Store, id: &str) -> Option<String> {
        let (kind, query) = match store.adapter.as_str() {
            "tempo" | "victoriatraces" => ("tempo", json!({ "queryType": "traceql", "query": id })),
            "jaeger" => ("jaeger", json!({ "query": id })),
            "influxdb" => {
                let table = store.table.as_deref().unwrap_or("spans");
                ("influxdb", rows(table, &format!("trace_id = {}", sql(id))))
            }
            _ => return None,
        };
        self.explore(kind, query, TRACE_RANGE)
    }
}
