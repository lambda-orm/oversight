//! Traces: `tempo` and `victoriatraces`, with the same entities: a row of `Traces` is a trace (with a span of it that
//! meets the filter), one of `Spans` a span.
use std::collections::BTreeMap;

use oversight_application::{
    AppError, AppResult, Selector, Span, TelemetryFactory, Trace, TraceQuery, TraceSource,
    TraceSummary,
};
use serde_json::{Map, Value as Json, json};

use crate::{Entity, Naming, Property, Source, ago, number, text, texts};

pub struct TracesFactory {
    adapter: &'static str,
    dialect: &'static str,
    url: &'static str,
}

impl TracesFactory {
    pub fn tempo() -> Self {
        Self {
            adapter: "tempo",
            dialect: "Tempo",
            url: "http://tempo:3200",
        }
    }

    pub fn victoriatraces() -> Self {
        Self {
            adapter: "victoriatraces",
            dialect: "VictoriaTraces",
            url: "http://victoriatraces:10428",
        }
    }

    fn build(&self, name: &str, s: &Map<String, Json>) -> Result<Traces, String> {
        let mut source = Source::from(name, s, self.dialect, self.url, Naming::Resource)?;
        source.entities = vec![
            Entity {
                name: "Traces".into(),
                mapping: None,
                key: vec!["traceId"],
                fields: BTreeMap::default(),
                properties: vec![
                    Property::new("traceId", "string", "trace:id"),
                    Property::new("start", "dateTime", "trace:start"),
                    // a dateTime has milliseconds: a span's place in its trace needs the rest
                    Property::new("startNano", "integer", "trace:startNano"),
                    Property::new("rootService", "string", "trace:rootService"),
                    Property::new("rootName", "string", "trace:rootName"),
                    Property::new("traceMs", "number", "trace:duration"),
                    Property::new("spans", "integer", "trace:spans"),
                    Property::new("errors", "integer", "trace:errors"),
                    Property::new("name", "string", "span:name"),
                    Property::new("ms", "number", "span:duration"),
                    Property::new("status", "string", "span:status"),
                ],
            },
            Entity {
                name: "Spans".into(),
                mapping: None,
                key: vec!["traceId", "spanId"],
                fields: BTreeMap::default(),
                properties: vec![
                    Property::new("traceId", "string", "trace:id"),
                    Property::new("spanId", "string", "span:id"),
                    Property::new("parentId", "string", "span:parentID"),
                    Property::new("start", "dateTime", "span:start"),
                    Property::new("startNano", "integer", "span:startNano"),
                    Property::new("service", "string", "resource.service.name"),
                    Property::new("name", "string", "span:name"),
                    Property::new("kind", "string", "span:kind"),
                    Property::new("ms", "number", "span:duration"),
                    Property::new("status", "string", "span:status"),
                    Property::new("message", "string", "span:statusMessage"),
                    Property::new("attributes", "json", "span:attributes"),
                ],
            },
        ];
        Ok(Traces { source })
    }
}

impl TelemetryFactory for TracesFactory {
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

struct Traces {
    source: Source,
}

/// What the root of a health check's trace has in its name.
pub(crate) const HEALTH: [&str; 4] = ["/health", "/ready", "/live", "healthcheck"];

impl TraceSource for Traces {
    fn search(&self, q: &TraceQuery) -> AppResult<Vec<TraceSummary>> {
        let mut identity = self.source.identity(&q.selector);
        identity
            .data
            .insert("from".into(), json!(ago(q.since_secs)));
        let mut filter = vec![identity.filter, "p.start >= from".into()];
        if q.errors_only {
            filter.push("p.status == 'error'".into());
        }
        if let Some(ms) = q.min_duration_ms {
            identity.data.insert("least".into(), json!(ms));
            filter.push("p.ms >= least".into());
        }
        if let Some(op) = &q.operation {
            identity
                .data
                .insert("operation".into(), json!(op.to_lowercase()));
            filter.push("includes(lower(p.name), operation)".into());
        }
        if q.skip_health {
            for h in HEALTH {
                filter.push(format!("!includes(lower(p.rootName), '{h}')"));
            }
        }
        let query = format!(
            "Traces.filter(p => {}).map(p => {{ traceId: p.traceId, rootService: p.rootService, rootName: p.rootName, startNano: p.startNano, traceMs: p.traceMs, spans: p.spans, errors: p.errors }}).sort(p => desc(p.start)).page(1, {})",
            filter.join(" && "),
            q.limit,
        );
        let rows = self.source.read(&q.selector, &query, identity.data)?;
        Ok(rows
            .iter()
            .map(|r| TraceSummary {
                trace_id: text(r, "traceId").unwrap_or_default(),
                root_service: text(r, "rootService").unwrap_or_default(),
                root_name: text(r, "rootName").unwrap_or_default(),
                start_ms: number(r, "startNano").unwrap_or_default() / 1e6,
                duration_ms: number(r, "traceMs").unwrap_or_default(),
                spans: number(r, "spans").unwrap_or_default() as u32,
                errors: number(r, "errors").unwrap_or_default() as u32,
            })
            .collect())
    }

    fn trace(&self, id: &str) -> AppResult<Trace> {
        let query = "Spans.filter(p => p.traceId == id).map(p => { spanId: p.spanId, parentId: p.parentId, service: p.service, name: p.name, kind: p.kind, startNano: p.startNano, ms: p.ms, status: p.status, message: p.message, attributes: p.attributes }).sort(p => p.startNano)";
        // an id is 32 hex digits: a search may give it without its leading zeros
        let data = Map::from_iter([("id".to_owned(), json!(format!("{id:0>32}")))]);
        let rows = self.source.read(&Selector::default(), query, data)?;
        if rows.is_empty() {
            return Err(AppError::NotFound(format!("trace `{id}`")));
        }
        Ok(Trace {
            trace_id: id.to_owned(),
            spans: rows
                .iter()
                .map(|r| Span {
                    span_id: text(r, "spanId").unwrap_or_default(),
                    parent_id: text(r, "parentId"),
                    service: text(r, "service").unwrap_or_default(),
                    name: text(r, "name").unwrap_or_default(),
                    kind: text(r, "kind").unwrap_or_default(),
                    start_ms: number(r, "startNano").unwrap_or_default() / 1e6,
                    duration_ms: number(r, "ms").unwrap_or_default(),
                    error: text(r, "status").as_deref() == Some("error"),
                    status_message: text(r, "message"),
                    attributes: texts(r, "attributes"),
                })
                .collect(),
        })
    }
}
