//! What the API answers, as spans: the classic form (`data`, with `processes`) and the one of v3 (OTLP).
use std::collections::BTreeMap;

use oversight_application::Span;
use serde_json::Value;

/// A span, and what its resource says besides the service.
pub(crate) struct Found {
    pub span: Span,
    pub resource: BTreeMap<String, String>,
}

/// The traces of an answer, each with its id.
pub(crate) type Traces = Vec<(String, Vec<Found>)>;

const KINDS: [&str; 6] = ["", "internal", "server", "client", "producer", "consumer"];

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_owned()
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

/// What a value says: a text without its quotes.
fn plain(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

/// `[{ key, value }]` of the classic form.
fn tags(v: &Value) -> BTreeMap<String, String> {
    list(v, "tags")
        .filter_map(|t| Some((text(t, "key"), plain(t.get("value")?))))
        .collect()
}

pub(crate) fn classic(answer: &Value) -> Traces {
    let mut out = vec![];
    for trace in list(answer, "data") {
        let processes = trace.get("processes");
        let mut spans = vec![];
        for s in list(trace, "spans") {
            let process = processes.and_then(|p| p.get(text(s, "processID")));
            let mut attributes = tags(s);
            let kind = attributes.remove("span.kind").unwrap_or_default();
            let error = attributes.remove("error").is_some_and(|e| e == "true")
                | attributes
                    .remove("otel.status_code")
                    .is_some_and(|c| c.eq_ignore_ascii_case("error"));
            let parent = list(s, "references")
                .find(|r| text(r, "refType") == "CHILD_OF")
                .map(|r| text(r, "spanID"));
            let micros = |key| s.get(key).and_then(Value::as_f64).unwrap_or_default();
            spans.push(Found {
                span: Span {
                    span_id: text(s, "spanID"),
                    parent_id: parent.filter(|p| !p.is_empty()),
                    service: process.map(|p| text(p, "serviceName")).unwrap_or_default(),
                    name: text(s, "operationName"),
                    kind,
                    start_ms: micros("startTime") / 1e3,
                    duration_ms: micros("duration") / 1e3,
                    error,
                    status_message: attributes
                        .remove("otel.status_description")
                        .filter(|m| !m.is_empty()),
                    attributes,
                },
                resource: process.map(tags).unwrap_or_default(),
            });
        }
        out.push((text(trace, "traceID"), spans));
    }
    out
}

/// `[{ key, value: { stringValue | intValue | … } }]` of OTLP.
fn attributes(v: &Value) -> BTreeMap<String, String> {
    list(v, "attributes")
        .filter_map(|a| {
            let value = a.get("value")?.as_object()?.values().next()?;
            Some((text(a, "key"), plain(value)))
        })
        .collect()
}

/// A trace comes in several parts, one by resource, and an answer may have several.
pub(crate) fn otlp<'a>(answers: impl Iterator<Item = &'a Value>) -> Traces {
    let mut out: Traces = vec![];
    for part in answers.flat_map(|a| list(a.get("result").unwrap_or(a), "resourceSpans")) {
        let mut resource = part.get("resource").map(attributes).unwrap_or_default();
        let service = resource.remove("service.name").unwrap_or_default();
        for s in list(part, "scopeSpans").flat_map(|scope| list(scope, "spans")) {
            let nanos = |key| text(s, key).parse::<f64>().unwrap_or_default();
            let start = nanos("startTimeUnixNano");
            let status = s.get("status");
            let span = Span {
                span_id: text(s, "spanId"),
                parent_id: Some(text(s, "parentSpanId")).filter(|p| !p.is_empty()),
                service: service.clone(),
                name: text(s, "name"),
                kind: s
                    .get("kind")
                    .and_then(Value::as_u64)
                    .and_then(|k| KINDS.get(usize::try_from(k).ok()?))
                    .unwrap_or(&"")
                    .to_string(),
                start_ms: start / 1e6,
                duration_ms: (nanos("endTimeUnixNano") - start).max(0.0) / 1e6,
                error: status.and_then(|s| s.get("code")).and_then(Value::as_u64) == Some(2),
                status_message: status.map(|s| text(s, "message")).filter(|m| !m.is_empty()),
                attributes: attributes(s),
            };
            let id = text(s, "traceId");
            let found = Found {
                span,
                resource: resource.clone(),
            };
            match out.iter_mut().find(|(t, _)| *t == id) {
                Some((_, spans)) => spans.push(found),
                None => out.push((id, vec![found])),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_trace_is_the_same_in_both_forms() {
        let a = classic(&json!({ "data": [{ "traceID": "t1", "spans": [
            { "spanID": "a", "operationName": "GET /", "references": [], "startTime": 2_000_000, "duration": 1500, "processID": "p1",
              "tags": [{ "key": "span.kind", "value": "server" }, { "key": "http.response.status_code", "value": 200 }] },
            { "spanID": "b", "operationName": "SELECT", "references": [{ "refType": "CHILD_OF", "spanID": "a" }], "startTime": 2_000_500, "duration": 500, "processID": "p2",
              "tags": [{ "key": "span.kind", "value": "client" }, { "key": "error", "value": true }, { "key": "otel.status_code", "value": "ERROR" }, { "key": "otel.status_description", "value": "boom" }] }],
            "processes": { "p1": { "serviceName": "api", "tags": [{ "key": "service.namespace", "value": "shop" }] }, "p2": { "serviceName": "db", "tags": [] } } }] }));
        let answer = json!({ "result": { "resourceSpans": [
            { "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "api" } }, { "key": "service.namespace", "value": { "stringValue": "shop" } }] },
              "scopeSpans": [{ "spans": [{ "traceId": "t1", "spanId": "a", "name": "GET /", "kind": 2, "startTimeUnixNano": "2000000000", "endTimeUnixNano": "2001500000",
                "attributes": [{ "key": "http.response.status_code", "value": { "intValue": "200" } }], "status": {} }] }] },
            { "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "db" } }] },
              "scopeSpans": [{ "spans": [{ "traceId": "t1", "spanId": "b", "parentSpanId": "a", "name": "SELECT", "kind": 3, "startTimeUnixNano": "2000500000", "endTimeUnixNano": "2001000000",
                "status": { "code": 2, "message": "boom" } }] }] }] } });
        let b = otlp([&answer].into_iter());
        assert_eq!((a.len(), b.len(), a[0].1.len()), (1, 1, 2));
        for (x, y) in a[0].1.iter().zip(&b[0].1) {
            assert_eq!(x.span, y.span);
            assert_eq!(x.resource, y.resource);
        }
        assert_eq!(a[0].1[1].span.parent_id.as_deref(), Some("a"));
        assert!(a[0].1[1].span.error);
    }
}
