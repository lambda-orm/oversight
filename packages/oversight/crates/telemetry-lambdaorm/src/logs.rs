//! Logs: `quickwit` (`index`, default `otel-logs-v0_9`), `greptimedb` (`table`, default `opentelemetry_logs`), `openobserve` (`stream`,
//! default `default`; `organization`), `loki`, `victorialogs`, `elasticsearch` (`index`, default `telemetry-logs`), `opensearch`
//! (`index`, default `ss4o_logs-*`: what the Collector's `opensearch` exporter writes) and `influxdb` (`table`, default `logs`).
//! The keys of its block: `maxLines` (default 5000); `fields` also says the fields of the
//! line that are its severity and its trace (`severity`, `trace.id`).
use std::collections::BTreeMap;

use h3lp::Value;
use oversight_application::{AppResult, LogQuery, LogSource, TelemetryFactory, TelemetryLog};
use serde_json::{Map, Value as Json, json};

use crate::{
    Entity, Naming, Property, ROW, Source, ago, ago_text, apart, is_of, text, texts, time_column,
};

pub struct LogsFactory {
    adapter: &'static str,
    dialect: &'static str,
    url: &'static str,
    line: &'static str,
    naming: Naming,
    /// In a store of rows: the key of its block that says its table, and the table by default.
    table: Option<(&'static str, &'static str)>,
    /// The column with the labels of a line, if it has one.
    labels: Option<&'static str>,
    /// The column with the resource, if a filter can't look inside of it: it is seen here.
    resource: Option<&'static str>,
}

/// What a text is looked for with. What the store finds of more is left out here.
#[derive(Clone, Copy, PartialEq)]
enum Search {
    /// The text as it is.
    Whole,
    /// SQL's LIKE has its own characters: the longest part without them.
    Like,
    /// By words.
    Words,
}

impl LogsFactory {
    pub fn loki() -> Self {
        Self {
            adapter: "loki",
            dialect: "Loki",
            url: "http://loki:3100",
            line: "line",
            naming: Naming::Underscores,
            table: None,
            labels: Some("labels"),
            resource: None,
        }
    }

    pub fn victorialogs() -> Self {
        Self {
            adapter: "victorialogs",
            dialect: "VictoriaLogs",
            url: "http://victorialogs:9428",
            line: "_msg",
            naming: Naming::Same,
            table: None,
            labels: Some("labels"),
            resource: None,
        }
    }

    pub fn elasticsearch() -> Self {
        Self {
            adapter: "elasticsearch",
            dialect: "Elasticsearch",
            url: "http://elasticsearch:9200",
            line: "Body",
            naming: Naming::Exported,
            table: Some(("index", "telemetry-logs")),
            labels: None,
            resource: None,
        }
    }

    pub fn opensearch() -> Self {
        Self {
            adapter: "opensearch",
            dialect: "OpenSearch",
            url: "http://opensearch:9200",
            line: "body",
            naming: Naming::Resource,
            table: Some(("index", "ss4o_logs-*")),
            labels: None,
            resource: None,
        }
    }

    /// Quickwit, by its API of Elasticsearch.
    pub fn quickwit() -> Self {
        Self {
            adapter: "quickwit",
            dialect: "Quickwit",
            url: "http://quickwit:7280/api/v1/_elastic",
            line: "body.message",
            naming: Naming::Apart,
            table: Some(("index", "otel-logs-v0_9")),
            labels: Some("attributes"),
            resource: None,
        }
    }

    pub fn greptimedb() -> Self {
        Self {
            adapter: "greptimedb",
            dialect: "GreptimeDBHttp",
            url: "http://greptimedb:4000",
            line: "body",
            naming: Naming::Apart,
            table: Some(("table", "opentelemetry_logs")),
            labels: Some("log_attributes"),
            resource: Some("resource_attributes"),
        }
    }

    pub fn openobserve() -> Self {
        Self {
            adapter: "openobserve",
            dialect: "OpenObserve",
            url: "http://openobserve:5080",
            line: "body",
            naming: Naming::Underscores,
            table: Some(("stream", "default")),
            labels: None,
            resource: None,
        }
    }

    pub fn influxdb() -> Self {
        Self {
            adapter: "influxdb",
            dialect: "InfluxDB",
            url: "http://influxdb:8181",
            line: "body",
            naming: Naming::Same,
            table: Some(("table", "logs")),
            labels: Some("attributes"),
            resource: Some("attributes"),
        }
    }

    fn build(&self, name: &str, s: &Map<String, Json>) -> Result<Logs, String> {
        let max = s.get("maxLines").and_then(Json::as_u64).unwrap_or(5000);
        let mut source = Source::from(name, s, self.dialect, self.url, self.naming)?;
        let severity = source.fields.get("severity").cloned();
        let trace = source.fields.get("trace.id").cloned();
        let mut properties = vec![
            match self.table {
                None => Property::known("time", "dateTime"),
                Some(_) => Property::new("time", "dateTime", time_column(self.dialect)),
            },
            Property::new("text", "string", self.line),
        ];
        let mut columns = vec!["text: p.text".to_owned()];
        // in a store of rows they are columns, not labels
        if self.table.is_some() {
            for (name, column) in [("severity", &severity), ("trace", &trace)] {
                if let Some(column) = column {
                    properties.push(Property::new(name, "string", column));
                    columns.push(format!("{name}: p.{name}"));
                }
            }
        }
        let mut key = vec![];
        if self.table.is_some() {
            properties.push(Property::row());
            key.push(ROW);
        }
        if let Some(column) = self.labels {
            properties.push(Property::new("labels", "json", column));
            columns.push("labels: p.labels".into());
        }
        if let Some(column) = self.resource {
            properties.push(Property::new("resource", "json", column));
            columns.push("resource: p.resource".into());
        }
        source.entities = vec![Entity {
            name: "Logs".into(),
            mapping: self
                .table
                .map(|(key, default)| s.get(key).and_then(Json::as_str).unwrap_or(default).into()),
            key,
            properties,
            fields: BTreeMap::new(),
        }];
        Ok(Logs {
            source,
            columns: columns.join(", "),
            stored: self.table.is_some(),
            search: match self.dialect {
                "InfluxDB" | "GreptimeDBHttp" | "OpenObserve" => Search::Like,
                "Quickwit" => Search::Words,
                _ => Search::Whole,
            },
            inside: self.resource.is_some(),
            severity,
            trace,
            max: u32::try_from(max).unwrap_or(5000),
        })
    }
}

impl TelemetryFactory for LogsFactory {
    fn adapter(&self) -> &'static str {
        self.adapter
    }

    fn logs(
        &self,
        name: &str,
        s: &Map<String, Json>,
    ) -> Option<Result<Box<dyn LogSource>, String>> {
        Some(
            self.build(name, s)
                .map(|l| Box::new(l) as Box<dyn LogSource>),
        )
    }
}

struct Logs {
    source: Source,
    columns: String,
    /// In a store of rows.
    stored: bool,
    search: Search,
    /// Its resource is seen here, but for the service.
    inside: bool,
    /// The fields of a line that are its severity and its trace.
    severity: Option<String>,
    trace: Option<String>,
    max: u32,
}

impl LogSource for Logs {
    fn logs(&self, q: &LogQuery) -> AppResult<Vec<TelemetryLog>> {
        let (selector, rest) = if self.inside {
            apart(&q.selector)
        } else {
            (q.selector.clone(), BTreeMap::new())
        };
        let mut identity = self.source.identity(&selector);
        let from = if self.stored {
            json!(ago_text(q.since_secs))
        } else {
            json!(ago(q.since_secs))
        };
        identity.data.insert("from".into(), from);
        let contains = q.contains.as_deref().filter(|c| !c.is_empty());
        let asked = contains.map(|c| match self.search {
            Search::Whole => c,
            Search::Like => {
                let parts = c.split(['\\', '%', '_']);
                parts.max_by_key(|p| p.len()).unwrap_or_default()
            }
            Search::Words if c.chars().any(char::is_alphanumeric) => c,
            Search::Words => "",
        });
        let words = self.search == Search::Words && contains.is_some();
        let partly = asked != contains || words || !rest.is_empty();
        let contains = match asked {
            Some(c) if !c.is_empty() => {
                identity.data.insert("contains".into(), json!(c));
                if words {
                    " && search(p.text, contains)"
                } else {
                    " && includes(p.text, contains)"
                }
            }
            _ => "",
        };
        let limit = q.limit.min(self.max);
        let query = format!(
            "Logs.filter(p => {} && p.time >= from{contains}).map(p => {{ time: p.time, {} }}).sort(p => desc(p.time)).page(1, {})",
            identity.filter,
            self.columns,
            if partly { self.max } else { limit },
        );
        let rows = self.source.read(&selector, &query, identity.data)?;
        // the latest ones, oldest first
        let mut lines: Vec<TelemetryLog> = rows
            .iter()
            .filter(|r| is_of(r, "resource", &rest))
            .map(|r| self.line(r))
            .filter(|l| {
                !partly
                    || q.contains
                        .as_ref()
                        .is_none_or(|c| l.text.contains(c.as_str()))
            })
            .take(limit as usize)
            .collect();
        lines.reverse();
        Ok(lines)
    }
}

impl Logs {
    fn line(&self, row: &Value) -> TelemetryLog {
        let mut labels = texts(row, "labels");
        let mut take = |name: &Option<String>| name.as_ref().and_then(|n| labels.remove(n));
        let severity = take(&self.severity).or_else(|| text(row, "severity"));
        let trace_id = take(&self.trace).or_else(|| text(row, "trace"));
        TelemetryLog {
            time: text(row, "time")
                .map(|t| if t.ends_with('Z') { t } else { t + "Z" })
                .unwrap_or_default(),
            severity,
            trace_id,
            text: text(row, "text").unwrap_or_default(),
            labels,
        }
    }
}
