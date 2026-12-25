//! Traces in a store of rows, a row by span: `elasticsearch` (`index`, default `telemetry-traces`: what the Collector's
//! exporter writes with `mapping: { mode: none, dedot: false }`) and `influxdb` (`table`, default `spans`: Telegraf's
//! `opentelemetry` input). A search finds the latest spans of the service and reads the traces they are of. Elasticsearch
//! has a column by attribute: `attributes` in its block lists the ones a span shows.
use std::collections::{BTreeMap, HashSet};

use h3lp::Value;
use oversight_application::{
    AppError, AppResult, Selector, Span, TelemetryFactory, Trace, TraceQuery, TraceSource,
    TraceSummary,
};
use serde_json::{Map, Value as Json, json};

use crate::traces::HEALTH;
use crate::{Entity, Naming, Property, ROW, Source, ago_text, instant, number, text, texts};

/// The latest spans a search looks at.
const LOOKED: u32 = 3000;
/// The most spans of a trace that are read.
const SPANS: u32 = 5000;

/// What a span is called in each store.
struct Columns {
    trace: &'static str,
    span: &'static str,
    parent: &'static str,
    start: &'static str,
    /// The end in nanoseconds, where the start loses digits.
    end: Option<&'static str>,
    service: &'static str,
    name: &'static str,
    kind: &'static str,
    duration: &'static str,
    /// How many of its units are a millisecond.
    unit: f64,
    status: &'static str,
    /// The condition of a span with an error.
    failed: &'static str,
    message: &'static str,
    /// The column with every attribute.
    attributes: Option<&'static str>,
}

const ELASTICSEARCH: Columns = Columns {
    trace: "TraceId",
    span: "SpanId",
    parent: "ParentSpanId",
    start: "@timestamp",
    end: None,
    service: "Resource.service.name",
    name: "Name",
    kind: "Kind",
    duration: "Duration",
    unit: 1e3,
    status: "TraceStatus",
    failed: "2",
    message: "TraceStatusDescription",
    attributes: None,
};

const INFLUXDB: Columns = Columns {
    trace: "trace_id",
    span: "span_id",
    parent: "parent_span_id",
    start: "time",
    end: Some("end_time_unix_nano"),
    service: "service.name",
    name: "span.name",
    kind: "span.kind",
    duration: "duration_nano",
    unit: 1e6,
    status: "otel.status_code",
    failed: "'Error'",
    message: "otel.status_description",
    attributes: Some("attributes"),
};

pub struct SpansFactory {
    adapter: &'static str,
    dialect: &'static str,
    url: &'static str,
    naming: Naming,
    table: (&'static str, &'static str),
    columns: &'static Columns,
}

impl SpansFactory {
    pub fn elasticsearch() -> Self {
        Self {
            adapter: "elasticsearch",
            dialect: "Elasticsearch",
            url: "http://elasticsearch:9200",
            naming: Naming::Exported,
            table: ("index", "telemetry-traces"),
            columns: &ELASTICSEARCH,
        }
    }

    pub fn influxdb() -> Self {
        Self {
            adapter: "influxdb",
            dialect: "InfluxDB",
            url: "http://influxdb:8181",
            naming: Naming::Same,
            table: ("table", "spans"),
            columns: &INFLUXDB,
        }
    }

    fn build(&self, name: &str, s: &Map<String, Json>) -> Result<Spans, String> {
        let c = self.columns;
        let mut source = Source::from(name, s, self.dialect, self.url, self.naming)?;
        let (key, default) = self.table;
        let table = s.get(key).and_then(Json::as_str).unwrap_or(default);
        let status = if c.failed.starts_with('\'') {
            "string"
        } else {
            "integer"
        };
        let mut properties = vec![
            Property::row(),
            Property::new("traceId", "string", c.trace),
            Property::new("spanId", "string", c.span),
            Property::new("parentId", "string", c.parent),
            Property::new("start", "dateTime", c.start),
            Property::new("service", "string", c.service),
            Property::new("name", "string", c.name),
            Property::new("kind", "string", c.kind),
            Property::new("duration", "number", c.duration),
            Property::new("status", status, c.status),
            Property::new("message", "string", c.message),
        ];
        let mut map = "spanId: p.spanId, parentId: p.parentId, service: p.service, name: p.name, kind: p.kind, start: p.start, duration: p.duration, status: p.status, message: p.message".to_owned();
        match c.end {
            Some(end) => {
                properties.push(Property::new("end", "number", end));
                map.push_str(", end: p.end");
            }
            // the same column as a text keeps the digits a dateTime loses
            None => {
                properties.push(Property::new("startText", "string", c.start));
                map.push_str(", startText: p.startText");
            }
        }
        let mut attributes = BTreeMap::new();
        if let Some(column) = c.attributes {
            properties.push(Property::new("attributes", "json", column));
            map.push_str(", attributes: p.attributes");
        } else {
            let listed = s.get("attributes").and_then(Json::as_array);
            for (i, a) in listed
                .into_iter()
                .flatten()
                .filter_map(Json::as_str)
                .enumerate()
            {
                let name = format!("a{i}");
                properties.push(Property::new(&name, "string", &format!("Attributes.{a}")));
                map.push_str(&format!(", {name}: p.{name}"));
                attributes.insert(name, a.to_owned());
            }
        }
        source.entities = vec![Entity {
            name: "Spans".into(),
            mapping: Some(table.to_owned()),
            key: vec![ROW],
            properties,
            fields: BTreeMap::new(),
        }];
        Ok(Spans {
            source,
            columns: c,
            map,
            attributes,
        })
    }
}

impl TelemetryFactory for SpansFactory {
    fn adapter(&self) -> &'static str {
        self.adapter
    }

    fn traces(
        &self,
        name: &str,
        s: &Map<String, Json>,
    ) -> Option<Result<Box<dyn TraceSource>, String>> {
        Some(
            self.build(name, s)
                .map(|t| Box::new(t) as Box<dyn TraceSource>),
        )
    }
}

struct Spans {
    source: Source,
    columns: &'static Columns,
    map: String,
    /// The attributes that are a column of their own, by their property.
    attributes: BTreeMap<String, String>,
}

impl Spans {
    fn span(&self, row: &Value) -> Span {
        let duration_ms = number(row, "duration").unwrap_or_default() / self.columns.unit;
        let start_ms = number(row, "end")
            .map(|end| end / 1e6 - duration_ms)
            .or_else(|| text(row, "startText").as_deref().and_then(instant))
            .or_else(|| text(row, "start").as_deref().and_then(instant))
            .unwrap_or_default();
        let mut attributes = texts(row, "attributes");
        for (property, name) in &self.attributes {
            if let Some(v) = text(row, property) {
                attributes.insert(name.clone(), v);
            }
        }
        Span {
            span_id: text(row, "spanId").unwrap_or_default(),
            parent_id: text(row, "parentId"),
            service: text(row, "service").unwrap_or_default(),
            name: text(row, "name").unwrap_or_default(),
            kind: text(row, "kind")
                .map(|k| k.trim_start_matches("SPAN_KIND_").to_lowercase())
                .unwrap_or_default(),
            start_ms,
            duration_ms,
            error: text(row, "status").is_some_and(|s| s == self.columns.failed.trim_matches('\'')),
            status_message: text(row, "message"),
            attributes,
        }
    }

    /// The spans of each trace, by their start.
    fn read(&self, ids: &[String]) -> AppResult<Vec<Vec<Span>>> {
        let query = format!(
            "Spans.filter(p => p.traceId == id).map(p => {{ {} }}).sort(p => p.start).page(1, {SPANS})",
            self.map
        );
        let data = ids
            .iter()
            .map(|id| Map::from_iter([("id".to_owned(), json!(id))]))
            .collect();
        let all = self.source.read_all(&Selector::default(), &query, data)?;
        Ok(all
            .iter()
            .map(|rows| {
                let mut spans: Vec<Span> = rows.iter().map(|r| self.span(r)).collect();
                spans.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
                spans
            })
            .collect())
    }
}

/// A trace by its spans: the root is the one without a parent, or the first.
fn summary(id: &str, spans: &[Span]) -> Option<TraceSummary> {
    let root = spans
        .iter()
        .find(|s| s.parent_id.is_none())
        .or_else(|| spans.first())?;
    let start = spans.iter().map(|s| s.start_ms).fold(f64::MAX, f64::min);
    let end = spans
        .iter()
        .map(|s| s.start_ms + s.duration_ms)
        .fold(f64::MIN, f64::max);
    Some(TraceSummary {
        trace_id: id.to_owned(),
        root_service: root.service.clone(),
        root_name: root.name.clone(),
        start_ms: start,
        duration_ms: end - start,
        spans: u32::try_from(spans.len()).unwrap_or(u32::MAX),
        errors: u32::try_from(spans.iter().filter(|s| s.error).count()).unwrap_or(u32::MAX),
    })
}

impl TraceSource for Spans {
    fn search(&self, q: &TraceQuery) -> AppResult<Vec<TraceSummary>> {
        let mut identity = self.source.identity(&q.selector);
        identity
            .data
            .insert("from".into(), json!(ago_text(q.since_secs)));
        let mut filter = vec![identity.filter, "p.start >= from".into()];
        if q.errors_only {
            filter.push(format!("p.status == {}", self.columns.failed));
        }
        if let Some(ms) = q.min_duration_ms {
            let least = ms as f64 * self.columns.unit;
            identity.data.insert("least".into(), json!(least));
            filter.push("p.duration >= least".into());
        }
        let query = format!(
            "Spans.filter(p => {}).map(p => {{ traceId: p.traceId, name: p.name }}).sort(p => desc(p.start)).page(1, {LOOKED})",
            filter.join(" && "),
        );
        let rows = self.source.read(&q.selector, &query, identity.data)?;
        // these stores tell upper from lower case: the operation is looked for here
        let operation = q.operation.as_ref().map(|o| o.to_lowercase());
        let mut seen = HashSet::new();
        let ids: Vec<String> = rows
            .iter()
            .filter(|r| {
                operation.as_ref().is_none_or(|o| {
                    text(r, "name").is_some_and(|n| n.to_lowercase().contains(o.as_str()))
                })
            })
            .filter_map(|r| text(r, "traceId"))
            .filter(|id| seen.insert(id.clone()))
            .collect();
        let limit = q.limit as usize;
        let mut out = vec![];
        for some in ids.chunks(limit.max(1)) {
            for (id, spans) in some.iter().zip(self.read(some)?) {
                let Some(t) = summary(id, &spans) else {
                    continue;
                };
                let name = t.root_name.to_lowercase();
                if !(q.skip_health && HEALTH.iter().any(|h| name.contains(h))) {
                    out.push(t);
                }
            }
            if out.len() >= limit {
                break;
            }
        }
        out.sort_by(|a, b| b.start_ms.total_cmp(&a.start_ms));
        out.truncate(limit);
        Ok(out)
    }

    fn trace(&self, id: &str) -> AppResult<Trace> {
        let spans = self
            .read(&[format!("{id:0>32}")])?
            .pop()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::NotFound(format!("trace `{id}`")))?;
        Ok(Trace {
            trace_id: id.to_owned(),
            spans,
        })
    }
}
