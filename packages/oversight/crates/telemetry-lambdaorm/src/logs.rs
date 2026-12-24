//! Logs: `loki` and `victorialogs`. The keys of its block: `maxLines` (default 5000); `fields` also says the fields of the
//! line that are its severity and its trace (`severity`, `trace.id`).
use h3lp::Value;
use oversight_application::{AppResult, LogQuery, LogSource, TelemetryFactory, TelemetryLog};
use serde_json::{Map, Value as Json, json};

use crate::{Entity, Naming, Property, Source, ago, text, texts};

pub struct LogsFactory {
    adapter: &'static str,
    dialect: &'static str,
    url: &'static str,
    line: &'static str,
    naming: Naming,
}

impl LogsFactory {
    pub fn loki() -> Self {
        Self {
            adapter: "loki",
            dialect: "Loki",
            url: "http://loki:3100",
            line: "line",
            naming: Naming::Underscores,
        }
    }

    pub fn victorialogs() -> Self {
        Self {
            adapter: "victorialogs",
            dialect: "VictoriaLogs",
            url: "http://victorialogs:9428",
            line: "_msg",
            naming: Naming::Same,
        }
    }

    fn build(&self, name: &str, s: &Map<String, Json>) -> Result<Logs, String> {
        let max = s.get("maxLines").and_then(Json::as_u64).unwrap_or(5000);
        let mut source = Source::from(name, s, self.dialect, self.url, self.naming)?;
        let severity = source.fields.get("severity").cloned();
        let trace = source.fields.get("trace.id").cloned();
        source.entities = vec![Entity {
            name: "Logs".into(),
            mapping: None,
            key: vec![],
            properties: vec![
                Property::known("time", "dateTime"),
                Property::new("text", "string", self.line),
                Property::new("labels", "json", "labels"),
            ],
        }];
        Ok(Logs {
            source,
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
    /// The fields of a line that are its severity and its trace.
    severity: Option<String>,
    trace: Option<String>,
    max: u32,
}

impl LogSource for Logs {
    fn logs(&self, q: &LogQuery) -> AppResult<Vec<TelemetryLog>> {
        let mut identity = self.source.identity(&q.selector);
        identity
            .data
            .insert("from".into(), json!(ago(q.since_secs)));
        let contains = match &q.contains {
            Some(c) => {
                identity.data.insert("contains".into(), json!(c));
                " && includes(p.text, contains)"
            }
            None => "",
        };
        let query = format!(
            "Logs.filter(p => {} && p.time >= from{contains}).map(p => {{ time: p.time, text: p.text, labels: p.labels }}).sort(p => desc(p.time)).page(1, {})",
            identity.filter,
            q.limit.min(self.max),
        );
        let rows = self.source.read(&q.selector, &query, identity.data)?;
        // the latest ones, oldest first
        Ok(rows.iter().rev().map(|r| self.line(r)).collect())
    }
}

impl Logs {
    fn line(&self, row: &Value) -> TelemetryLog {
        let mut labels = texts(row, "labels");
        let mut take = |name: &Option<String>| name.as_ref().and_then(|n| labels.remove(n));
        let severity = take(&self.severity);
        let trace_id = take(&self.trace);
        TelemetryLog {
            time: text(row, "time").unwrap_or_default(),
            severity,
            trace_id,
            text: text(row, "text").unwrap_or_default(),
            labels,
        }
    }
}
