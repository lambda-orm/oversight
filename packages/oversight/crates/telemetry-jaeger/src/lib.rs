//! Traces by the HTTP API of Jaeger (docs/OVERSIGHT.md §7.3): `jaeger`, for Jaeger itself and for the stores that speak it, as
//! Quickwit (`url: http://quickwit:7280/api/v1/<index>/jaeger`) and GreptimeDB (`url: http://greptimedb:4000/v1/jaeger`).
//! It is an API without a language, so it doesn't go through λORM.
//!
//! There are two forms of it: the classic one (`/api/traces`), and v3 (`/api/v3/traces`), the only one Jaeger 2 searches
//! with. The first answer says which one there is.
//!
//! The keys of its block: `url` (default `http://jaeger:16686`), `headers` (an empty value is left out) and `timeout` (default 10 s).
mod read;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oversight_application::{
    AppError, AppResult, Span, TelemetryFactory, Trace, TraceQuery, TraceSource, TraceSummary,
};
use serde_json::{Map, Value};

use read::{Found, Traces};

/// The API doesn't say the latest first: how many traces are asked for, by each one wanted, and at the least and the most.
const LOOKED: (u32, u32, u32) = (5, 200, 1000);
/// How many traces are read whole at once.
const AT_ONCE: usize = 8;

#[derive(Default)]
pub struct JaegerFactory;

impl TelemetryFactory for JaegerFactory {
    fn adapter(&self) -> &'static str {
        "jaeger"
    }

    fn traces(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn TraceSource>, String>> {
        Some(Jaeger::from(name, s).map(|j| Box::new(j) as Box<dyn TraceSource>))
    }
}

struct Jaeger {
    name: String,
    url: String,
    headers: Vec<(String, String)>,
    agent: ureq::Agent,
    /// It only has v3.
    v3: AtomicBool,
}

enum Answer {
    Json(Vec<Value>),
    /// It has no such trace.
    None,
    /// The API doesn't have that path.
    NoPath,
}

impl Jaeger {
    fn from(name: &str, s: &Map<String, Value>) -> Result<Self, String> {
        for key in s.keys() {
            if !["adapter", "url", "headers", "timeout", "default"].contains(&key.as_str()) {
                return Err(format!("`{key}`: it has url, headers and timeout"));
            }
        }
        let url = s
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("http://jaeger:16686");
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(format!("url `{url}`: http://host:port"));
        }
        let timeout = match s.get("timeout") {
            None => Duration::from_secs(10),
            Some(v) => oversight_application::duration(v)
                .ok_or_else(|| format!("timeout `{v}`: 10s, 1m"))?,
        };
        let headers = s
            .get("headers")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        Ok(Self {
            name: name.to_owned(),
            url: url.trim_end_matches('/').to_owned(),
            headers,
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(timeout))
                .http_status_as_error(false)
                .build()
                .into(),
            v3: AtomicBool::new(false),
        })
    }

    fn failed(&self, why: &str) -> AppError {
        let why: String = why.chars().take(300).collect();
        AppError::Platform(format!("{}: {}", self.name, why.trim()))
    }

    fn get(&self, path: &str, query: &[(&str, String)]) -> AppResult<Answer> {
        let mut request = self.agent.get(format!("{}{path}", self.url));
        for (k, v) in &self.headers {
            request = request.header(k, v);
        }
        for (k, v) in query {
            request = request.query(k, v);
        }
        let mut answer = request.call().map_err(|e| self.failed(&e.to_string()))?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(256 << 20)
            .read_to_string()
            .map_err(|e| self.failed(&e.to_string()))?;
        // v3 may answer in several parts
        let parts: Result<Vec<Value>, _> = serde_json::Deserializer::from_str(&body)
            .into_iter()
            .collect();
        match (status, parts) {
            (200, Ok(parts)) => Ok(Answer::Json(parts)),
            (404, Ok(parts)) if parts.iter().any(Value::is_object) => Ok(Answer::None),
            (404, _) => Ok(Answer::NoPath),
            _ => Err(self.failed(&format!("{status} {body}"))),
        }
    }

    /// By the form it has: the classic one, and v3 if it isn't there. None: it has no such trace.
    fn ask(
        &self,
        path: &str,
        classic: &[(&str, String)],
        v3: &[(&str, String)],
    ) -> AppResult<Option<Traces>> {
        if !self.v3.load(Ordering::Relaxed) {
            match self.get(&format!("/api/traces{path}"), classic)? {
                Answer::Json(parts) => {
                    return Ok(Some(parts.iter().flat_map(read::classic).collect()));
                }
                Answer::None => return Ok(None),
                Answer::NoPath => {}
            }
        }
        match self.get(&format!("/api/v3/traces{path}"), v3)? {
            Answer::Json(parts) => {
                self.v3.store(true, Ordering::Relaxed);
                Ok(Some(read::otlp(parts.iter())))
            }
            Answer::None => Ok(None),
            Answer::NoPath => {
                Err(self.failed("it isn't the API of Jaeger: no /api/traces nor /api/v3/traces"))
            }
        }
    }

    fn whole(&self, id: &str) -> AppResult<Option<Vec<Found>>> {
        let found = self.ask(&format!("/{id:0>32}"), &[], &[])?;
        let spans: Vec<Found> = found.into_iter().flatten().flat_map(|(_, s)| s).collect();
        Ok(Some(spans).filter(|s| !s.is_empty()))
    }

    /// The spans of a trace that was found: all of them, if the search didn't say them.
    fn completed(&self, id: String, spans: Vec<Found>, wanted: &Wanted) -> (String, Vec<Found>) {
        let spans = match wanted.partial(&spans).then(|| self.whole(&id)) {
            Some(Ok(Some(whole))) => whole,
            _ => spans,
        };
        (id, spans)
    }
}

/// What a search looks for.
struct Wanted<'a> {
    service: &'a str,
    /// The rest of its identity.
    resource: Vec<(&'a String, &'a String)>,
    operation: Option<String>,
    query: &'a TraceQuery,
}

impl<'a> Wanted<'a> {
    fn from(q: &'a TraceQuery) -> Self {
        let all = &q.selector.attributes;
        Self {
            service: all.get("service.name").map_or("", String::as_str),
            resource: all.iter().filter(|(k, _)| *k != "service.name").collect(),
            operation: q.operation.as_ref().map(|o| o.to_lowercase()),
            query: q,
        }
    }

    /// Whether the search may have said less than there is: Quickwit's, only the root of each trace, that may be of another service,
    /// and GreptimeDB's, not the resource of each one.
    fn partial(&self, spans: &[Found]) -> bool {
        let mut its_own = spans.iter().filter(|f| f.span.service == self.service);
        let Some(first) = its_own.next() else {
            return true;
        };
        spans.iter().all(|f| f.span.service == self.service)
            || (!self.resource.is_empty()
                && (first.resource.is_empty() || its_own.any(|f| f.resource.is_empty())))
    }

    /// Whether a span of the service has what is asked for.
    fn is(&self, f: &Found) -> bool {
        let q = self.query;
        f.span.service == self.service
            && (!q.errors_only || f.span.error)
            && q.min_duration_ms
                .is_none_or(|ms| f.span.duration_ms >= ms as f64)
            && self
                .operation
                .as_ref()
                .is_none_or(|o| f.span.name.to_lowercase().contains(o.as_str()))
    }

    /// Whether the service is the one, and not another of the same name. What isn't said isn't known to be another's.
    fn is_the_one(&self, f: &Found) -> bool {
        self.resource
            .iter()
            .all(|(k, v)| f.resource.get(*k).is_none_or(|has| has == *v))
    }
}

fn ordered(spans: Vec<Found>) -> Vec<Span> {
    let mut spans: Vec<Span> = spans.into_iter().map(|f| f.span).collect();
    spans.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
    spans
}

impl TraceSource for Jaeger {
    fn search(&self, q: &TraceQuery) -> AppResult<Vec<TraceSummary>> {
        let wanted = Wanted::from(q);
        let to = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let from = to.saturating_sub(Duration::from_secs(q.since_secs));
        let (each, least, most) = LOOKED;
        let depth = q.limit.saturating_mul(each).clamp(least, most).to_string();
        let mut classic = vec![
            ("service", wanted.service.to_owned()),
            ("start", from.as_micros().to_string()),
            ("end", to.as_micros().to_string()),
            ("limit", depth.clone()),
        ];
        let mut v3 = vec![
            ("query.service_name", wanted.service.to_owned()),
            ("query.start_time_min", instant(from)),
            ("query.start_time_max", instant(to)),
            ("query.search_depth", depth),
        ];
        if let Some(ms) = q.min_duration_ms {
            classic.push(("minDuration", format!("{ms}ms")));
            v3.push(("query.duration_min", format!("{ms}ms")));
        }
        if q.errors_only {
            let error = r#"{"error":"true"}"#.to_owned();
            classic.push(("tags", error.clone()));
            v3.push(("query.attributes", error));
        }
        let start = |spans: &[Found]| {
            let starts = spans.iter().map(|f| f.span.start_ms);
            starts.fold(f64::MAX, f64::min)
        };
        let mut found = self.ask("", &classic, &v3)?.unwrap_or_default();
        // the ones that aren't said whole, once they are read
        found.retain(|(_, spans)| wanted.partial(spans) || spans.iter().any(|f| wanted.is(f)));
        found.sort_by(|a, b| start(&b.1).total_cmp(&start(&a.1)));
        let limit = q.limit as usize;
        let wanted = &wanted;
        let mut out = vec![];
        let mut found = found.into_iter().peekable();
        while found.peek().is_some() && out.len() < limit {
            let some: Vec<_> = found.by_ref().take(AT_ONCE).collect();
            let read: Vec<_> = std::thread::scope(|scope| {
                let asked: Vec<_> = some
                    .into_iter()
                    .map(|(id, spans)| scope.spawn(move || self.completed(id, spans, wanted)))
                    .collect();
                asked.into_iter().filter_map(|a| a.join().ok()).collect()
            });
            out.extend(
                read.into_iter()
                    .filter(|(_, spans)| spans.iter().any(|f| wanted.is(f) && wanted.is_the_one(f)))
                    .filter_map(|(id, spans)| TraceSummary::of(&id, &ordered(spans)))
                    .filter(|t| !(q.skip_health && t.is_health())),
            );
        }
        out.truncate(limit);
        Ok(out)
    }

    fn trace(&self, id: &str) -> AppResult<Trace> {
        let spans = self
            .whole(id)?
            .ok_or_else(|| AppError::NotFound(format!("trace `{id}`")))?;
        Ok(Trace {
            trace_id: id.to_owned(),
            spans: ordered(spans),
        })
    }
}

/// RFC 3339, to the microsecond.
fn instant(since_epoch: Duration) -> String {
    i64::try_from(since_epoch.as_micros())
        .ok()
        .and_then(|us| jiff::Timestamp::from_microsecond(us).ok())
        .map(|t| format!("{t:.6}"))
        .unwrap_or_default()
}
