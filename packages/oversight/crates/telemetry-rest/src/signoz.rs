//! SigNoz (docs/OVERSIGHT.md §7.3): logs, traces and alerts, by its API (`/api/v5/query_range` and `/api/v1/alerts`), with
//! `headers: { SIGNOZ-API-KEY: … }`. Its metrics are of the adapter `prometheus`, in `…/prometheus`.
//!
//! What is looked for goes in the variables of the query, never in the text of its filter.
use std::collections::{BTreeMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use oversight_application::{
    AlertSource, AppError, AppResult, Fired, LogQuery, LogSource, Selector, Span, TelemetryFactory,
    TelemetryLog, Trace, TraceQuery, TraceSource, TraceSummary,
};
use serde_json::{Map, Value, json};

use crate::alertmanager::fired;
use crate::rest::Rest;

const URL: &str = "http://signoz:8080";
/// The most rows it answers at once.
const MAX_ROWS: u32 = 10_000;
/// How many of the latest spans of a service a search looks at.
const LOOKED: u32 = 3000;
/// How many traces are read at once.
const AT_ONCE: usize = 50;
/// A trace is looked for by its id in this time.
const KEPT_SECS: u64 = 30 * 24 * 3600;
/// The spans of a trace that began before the one that was found.
const BEFORE_SECS: u64 = 3600;

pub struct SignozFactory;

fn from(name: &str, s: &Map<String, Value>) -> Result<Signoz, String> {
    Rest::from(name, s, URL, &[]).map(Signoz)
}

impl TelemetryFactory for SignozFactory {
    fn adapter(&self) -> &'static str {
        "signoz"
    }

    fn logs(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn LogSource>, String>> {
        Some(from(name, s).map(|z| Box::new(z) as Box<dyn LogSource>))
    }

    fn traces(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn TraceSource>, String>> {
        Some(from(name, s).map(|z| Box::new(z) as Box<dyn TraceSource>))
    }

    fn alerts(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn AlertSource>, String>> {
        Some(from(name, s).map(|z| Box::new(z) as Box<dyn AlertSource>))
    }
}

struct Signoz(Rest);

/// A filter, and the values its variables have.
#[derive(Default)]
struct Filter {
    conditions: Vec<String>,
    variables: Map<String, Value>,
}

impl Filter {
    fn and(mut self, column: &str, operator: &str, value: Value) -> Self {
        let name = format!("v{}", self.variables.len());
        self.conditions.push(format!("{column} {operator} ${name}"));
        self.variables
            .insert(name, json!({ "type": "custom", "value": value }));
        self
    }

    fn of(selector: &Selector) -> Self {
        let mut out = Self::default();
        for (k, v) in &selector.attributes {
            out = out.and(&format!("resource.{k}"), "=", v.as_str().into());
        }
        out
    }

    fn if_some(self, column: &str, operator: &str, value: Option<Value>) -> Self {
        match value {
            Some(v) => self.and(column, operator, v),
            None => self,
        }
    }
}

/// A text as `CONTAINS` takes it, where `%` and `_` are any other.
fn literal(text: &str) -> Value {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\%_".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out.into()
}

impl Signoz {
    fn rows(
        &self,
        signal: &str,
        filter: Filter,
        since_secs: u64,
        limit: u32,
        fields: &[&str],
    ) -> AppResult<Vec<Value>> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut spec = json!({
            "name": "A", "signal": signal, "limit": limit, "filter": { "expression": filter.conditions.join(" AND ") },
            "order": [{ "key": { "name": "timestamp" }, "direction": "desc" }]
        });
        if !fields.is_empty() {
            spec["selectFields"] = fields.iter().map(|f| json!({ "name": f })).collect();
        }
        let body = json!({
            "schemaVersion": "v1", "requestType": "raw", "start": now.saturating_sub(since_secs) * 1000, "end": (now + 1) * 1000,
            "compositeQuery": { "queries": [{ "type": "builder_query", "spec": spec }] }, "variables": filter.variables
        });
        let answer = self
            .0
            .post("/api/v5/query_range", "application/json", &body)?;
        let mut answer = self.0.json(answer)?;
        match answer
            .pointer_mut("/data/data/results/0/rows")
            .map(Value::take)
        {
            Some(Value::Array(rows)) => Ok(rows),
            Some(Value::Null) => Ok(vec![]),
            _ => Err(self.0.failed("it isn't the API v5 of SigNoz")),
        }
    }

    /// The spans of some traces, each by its id.
    fn spans(
        &self,
        ids: &[String],
        since_secs: u64,
        fields: &[&str],
    ) -> AppResult<BTreeMap<String, Vec<Span>>> {
        let filter = Filter::default().and("trace_id", "IN", json!(ids));
        let mut out: BTreeMap<String, Vec<Span>> = BTreeMap::new();
        for row in self.rows("traces", filter, since_secs, MAX_ROWS, fields)? {
            if let Some((id, span)) = span(&row) {
                out.entry(id).or_default().push(span);
            }
        }
        for spans in out.values_mut() {
            spans.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
        }
        Ok(out)
    }
}

fn text(v: &Value, key: &str) -> Option<String> {
    let v = v.get(key)?.as_str()?;
    Some(v.to_owned()).filter(|v| !v.is_empty())
}

fn texts(v: Option<&Value>) -> impl Iterator<Item = (String, String)> + '_ {
    v.and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(k, v)| {
            let v = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
            (k.clone(), v)
        })
}

fn log(row: &Value) -> Option<TelemetryLog> {
    let data = row.get("data")?;
    let mut labels = BTreeMap::new();
    for of in [
        "resources_string",
        "attributes_string",
        "attributes_number",
        "attributes_bool",
    ] {
        labels.extend(texts(data.get(of)));
    }
    Some(TelemetryLog {
        time: text(row, "timestamp")?,
        severity: text(data, "severity_text"),
        trace_id: text(data, "trace_id"),
        text: text(data, "body").unwrap_or_default(),
        labels,
    })
}

const SUMMARY: [&str; 7] = [
    "trace_id",
    "span_id",
    "parent_span_id",
    "name",
    "service.name",
    "duration_nano",
    "has_error",
];

fn span(row: &Value) -> Option<(String, Span)> {
    let data = row.get("data")?;
    let start: jiff::Timestamp = text(row, "timestamp")?.parse().ok()?;
    let service =
        text(data, "service.name").or_else(|| text(data.get("resource")?, "service.name"));
    let nanos = data.get("duration_nano").and_then(Value::as_f64);
    #[allow(clippy::cast_precision_loss)]
    let start_ms = start.as_nanosecond() as f64 / 1e6;
    let span = Span {
        span_id: text(data, "span_id")?,
        parent_id: text(data, "parent_span_id"),
        service: service.unwrap_or_default(),
        name: text(data, "name").unwrap_or_default(),
        kind: text(data, "kind_string").unwrap_or_default().to_lowercase(),
        start_ms,
        duration_ms: nanos.unwrap_or_default() / 1e6,
        error: data.get("has_error").and_then(Value::as_bool) == Some(true),
        status_message: text(data, "status_message"),
        attributes: texts(data.get("attributes")).collect(),
    };
    Some((text(data, "trace_id")?, span))
}

impl LogSource for Signoz {
    fn logs(&self, q: &LogQuery) -> AppResult<Vec<TelemetryLog>> {
        let filter =
            Filter::of(&q.selector).if_some("body", "CONTAINS", q.contains.as_deref().map(literal));
        let limit = q.limit.min(MAX_ROWS);
        let mut rows = self.rows("logs", filter, q.since_secs, limit, &[])?;
        // the latest, told from the oldest
        rows.reverse();
        Ok(rows.iter().filter_map(log).collect())
    }
}

impl TraceSource for Signoz {
    fn search(&self, q: &TraceQuery) -> AppResult<Vec<TraceSummary>> {
        let nanos = q.min_duration_ms.map(|ms| ms.saturating_mul(1_000_000));
        let filter = Filter::of(&q.selector)
            .if_some("has_error", "=", q.errors_only.then_some(Value::Bool(true)))
            .if_some("duration_nano", ">=", nanos.map(Value::from))
            .if_some("name", "CONTAINS", q.operation.as_deref().map(literal));
        let rows = self.rows("traces", filter, q.since_secs, LOOKED, &["trace_id"])?;
        let mut seen = HashSet::new();
        let ids: Vec<String> = rows
            .iter()
            .filter_map(|r| text(r.get("data")?, "trace_id"))
            .filter(|id| seen.insert(id.clone()))
            .collect();
        let mut out = vec![];
        for some in ids.chunks(AT_ONCE) {
            let read = self.spans(some, q.since_secs + BEFORE_SECS, &SUMMARY)?;
            out.extend(
                some.iter()
                    .filter_map(|id| TraceSummary::of(id, read.get(id)?))
                    .filter(|t| !(q.skip_health && t.is_health())),
            );
            if out.len() >= q.limit as usize {
                break;
            }
        }
        out.sort_by(|a, b| b.start_ms.total_cmp(&a.start_ms));
        out.truncate(q.limit as usize);
        Ok(out)
    }

    fn trace(&self, id: &str) -> AppResult<Trace> {
        let id = format!("{id:0>32}");
        let mut read = self.spans(std::slice::from_ref(&id), KEPT_SECS, &[])?;
        let spans = read
            .remove(&id)
            .ok_or_else(|| AppError::NotFound(format!("trace `{id}`")))?;
        Ok(Trace {
            trace_id: id,
            spans,
        })
    }
}

impl AlertSource for Signoz {
    fn alerts(&self) -> AppResult<Vec<Fired>> {
        let answer = self.0.json(self.0.get("/api/v1/alerts", &[])?)?;
        match answer.get("data") {
            Some(Value::Array(list)) => Ok(list.iter().map(fired).collect()),
            Some(Value::Null) => Ok(vec![]),
            _ => Err(self.0.failed("it isn't the API of SigNoz")),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_never_in_the_filter() {
        let selector = Selector {
            attributes: BTreeMap::from([("service.name".into(), "a' OR 1 = 1".into())]),
        };
        let f = Filter::of(&selector).if_some("body", "CONTAINS", Some(literal("50%_\\")));
        assert_eq!(
            f.conditions,
            ["resource.service.name = $v0", "body CONTAINS $v1"]
        );
        assert_eq!(f.variables["v0"]["value"], "a' OR 1 = 1");
        assert_eq!(f.variables["v1"]["value"], "50\\%\\_\\\\");
    }

    #[test]
    fn a_span_whole_or_in_brief() {
        let brief = json!({ "timestamp": "2026-12-26T21:55:20.40001Z", "data": {
            "trace_id": "6b", "span_id": "1", "parent_span_id": "", "name": "GET /", "service.name": "api", "duration_nano": 2_500_000, "has_error": true } });
        let (id, s) = span(&brief).unwrap();
        assert_eq!((id.as_str(), s.service.as_str()), ("6b", "api"));
        assert_eq!((s.parent_id, s.duration_ms, s.error), (None, 2.5, true));
        let whole = json!({ "timestamp": "2026-12-26T21:55:20Z", "data": {
            "trace_id": "6b", "span_id": "2", "parent_span_id": "1", "kind_string": "Client", "resource": { "service.name": "db" }, "attributes": { "n": 5, "s": "x" } } });
        let (_, s) = span(&whole).unwrap();
        assert_eq!((s.service.as_str(), s.kind.as_str()), ("db", "client"));
        assert_eq!(s.attributes["n"], "5");
    }
}
