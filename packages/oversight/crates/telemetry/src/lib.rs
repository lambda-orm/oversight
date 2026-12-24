//! Telemetry adapters (docs/OVERSIGHT.md §7.3): each speaks one backend's HTTP query API, never links its code.
//! Built so far: `loki` (logs), `prometheus` (metrics; VictoriaMetrics, Mimir and Thanos answer the same API, so
//! `victoriametrics` is the same adapter) and `tempo` (traces: TraceQL search, a trace by id). A source's block (§7.1):
//!
//! - `url`: `http://host:port[/prefix]` (no TLS: the environment's internal network, §8);
//! - `headers`: sent with each query (an empty value is left out: `X-Scope-OrgID: "${tenant:}"`);
//! - `timeout`: `10s`, `1m` (default 10 s);
//! - `fields`: what each OpenTelemetry attribute is called in the backend (`service.name: service_name`); an attribute
//!   not listed goes with its dots as underscores;
//! - `scope`: labels always added to the filter;
//! - logs: `maxLines`; metrics: `presets`, the name of a set in `observability.presets` (`promql`) whose queries take
//!   `{{matchers}}` and `{{window}}` (four steps, never under `minWindow`, default `5m`: a rate needs two samples, and
//!   metrics pushed by OTLP come once a minute); `hostPresets`, the same of a host (OpenTelemetry's `system.*` metrics,
//!   found by `host.name`).
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oversight_application::{
    AppError, AppResult, LogQuery, LogSource, MetricModel, MetricQuery, MetricSource, Selector,
    Series, Span, TelemetryFactory, TelemetryLog, Trace, TraceQuery, TraceSource, TraceSummary,
};
use oversight_http::{self as http, Endpoint};
use serde_json::{Map, Value};

/// Where a backend answers and how it's asked.
#[derive(Clone, Debug)]
struct Backend {
    name: String,
    endpoint: Endpoint,
    prefix: String,
    headers: Vec<(String, String)>,
    timeout: Duration,
    fields: BTreeMap<String, String>,
    scope: BTreeMap<String, String>,
}

impl Backend {
    fn from(name: &str, s: &Map<String, Value>, default_url: &str) -> Result<Self, String> {
        let url = s.get("url").and_then(Value::as_str).unwrap_or(default_url);
        let (endpoint, prefix) = split_url(url)?;
        let strings = |key: &str| -> BTreeMap<String, String> {
            s.get(key)
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| {
                            let v = match v {
                                Value::String(t) => t.clone(),
                                Value::Null => return None,
                                other => other.to_string(),
                            };
                            Some((k.clone(), v))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let timeout = match s.get("timeout") {
            None => Duration::from_secs(10),
            Some(v) => duration(v).ok_or_else(|| format!("timeout `{v}`: 10s, 1m, 500ms"))?,
        };
        Ok(Self {
            name: name.to_owned(),
            endpoint,
            prefix,
            headers: strings("headers").into_iter().collect(),
            timeout,
            fields: strings("fields"),
            scope: strings("scope"),
        })
    }

    /// The labels a selector becomes in this backend, plus the scope.
    fn labels(&self, sel: &Selector) -> BTreeMap<String, String> {
        let mut out: BTreeMap<String, String> = sel
            .attributes
            .iter()
            .map(|(k, v)| {
                let label = self
                    .fields
                    .get(k)
                    .cloned()
                    .unwrap_or_else(|| k.replace('.', "_"));
                (label, v.clone())
            })
            .collect();
        out.extend(self.scope.clone());
        out
    }

    fn get(&self, path: &str) -> AppResult<Value> {
        let headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let full = format!("{}{path}", self.prefix);
        let r = http::request_with(&self.endpoint, "GET", &full, &headers, self.timeout)
            .map_err(|e| AppError::Platform(format!("{}: {e}", self.name)))?;
        if r.status != 200 {
            let body = String::from_utf8_lossy(&r.body);
            return Err(AppError::Platform(format!(
                "{}: {} {}",
                self.name,
                r.status,
                body.chars().take(300).collect::<String>().trim()
            )));
        }
        serde_json::from_slice(&r.body)
            .map_err(|e| AppError::Platform(format!("{}: {e}", self.name)))
    }
}

/// `http://host:port/prefix` → the endpoint and `/prefix`.
fn split_url(url: &str) -> Result<(Endpoint, String), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("url `{url}`: http://host:port (no TLS inside the environment)"))?;
    let (host, prefix) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
    if host.is_empty() {
        return Err(format!("url `{url}`: no host"));
    }
    let prefix = prefix.trim_end_matches('/');
    let prefix = if prefix.is_empty() {
        String::new()
    } else {
        format!("/{prefix}")
    };
    Ok((Endpoint::Tcp(host.to_owned()), prefix))
}

/// `10s`, `1m`, `500ms`, `2h`, or a number of seconds.
fn duration(v: &Value) -> Option<Duration> {
    if let Some(n) = v.as_u64() {
        return Some(Duration::from_secs(n));
    }
    let t = v.as_str()?.trim();
    let (num, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
    let n: u64 = num.parse().ok()?;
    match unit {
        "ms" => Some(Duration::from_millis(n)),
        "s" => Some(Duration::from_secs(n)),
        "m" => Some(Duration::from_secs(n * 60)),
        "h" => Some(Duration::from_secs(n * 3600)),
        _ => None,
    }
}

/// A label value inside double quotes (LogQL, PromQL).
fn quoted(v: &str) -> String {
    format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
}

fn now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

// ---------------------------------------------------------------- loki

pub struct LokiFactory;

impl TelemetryFactory for LokiFactory {
    fn adapter(&self) -> &'static str {
        "loki"
    }

    fn logs(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn LogSource>, String>> {
        let max = s.get("maxLines").and_then(Value::as_u64).unwrap_or(5000);
        Some(Backend::from(name, s, "http://loki:3100").map(|b| {
            Box::new(Loki {
                severity: b.fields.get("severity").cloned(),
                trace: b.fields.get("trace.id").cloned(),
                max: u32::try_from(max).unwrap_or(5000),
                backend: b,
            }) as Box<dyn LogSource>
        }))
    }
}

struct Loki {
    backend: Backend,
    /// The labels that are the line's severity and trace id (`fields`).
    severity: Option<String>,
    trace: Option<String>,
    max: u32,
}

impl Loki {
    /// `{service_name="x", …} |= "text"`. Only the selector's own attributes are stream labels; the severity and
    /// trace fields are read from each line, never filtered on.
    fn logql(&self, q: &LogQuery) -> String {
        let mut labels = self.backend.labels(&q.selector);
        for skip in [&self.severity, &self.trace].into_iter().flatten() {
            labels.remove(skip);
        }
        let matchers: Vec<String> = labels
            .iter()
            .map(|(k, v)| format!("{k}={}", quoted(v)))
            .collect();
        let mut out = format!("{{{}}}", matchers.join(", "));
        if let Some(c) = &q.contains {
            out.push_str(&format!(" |= {}", quoted(c)));
        }
        out
    }
}

impl LogSource for Loki {
    fn logs(&self, q: &LogQuery) -> AppResult<Vec<TelemetryLog>> {
        let end = now();
        let start = end.saturating_sub(Duration::from_secs(q.since_secs));
        let limit = q.limit.min(self.max);
        let v = self.backend.get(&format!(
            "/loki/api/v1/query_range?query={}&start={}&end={}&limit={limit}&direction=backward",
            http::encode(&self.logql(q)),
            start.as_nanos(),
            end.as_nanos(),
        ))?;
        Ok(loki_lines(
            &v,
            self.severity.as_deref(),
            self.trace.as_deref(),
            limit,
        ))
    }
}

/// The streams of a `query_range` answer as lines, oldest first, the newest `limit`.
fn loki_lines(
    v: &Value,
    severity: Option<&str>,
    trace: Option<&str>,
    limit: u32,
) -> Vec<TelemetryLog> {
    let mut out: Vec<(u128, TelemetryLog)> = vec![];
    for stream in v
        .pointer("/data/result")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let labels: BTreeMap<String, String> = stream
            .get("stream")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        for value in stream
            .get("values")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(ns) = value
                .get(0)
                .and_then(Value::as_str)
                .and_then(|t| t.parse::<u128>().ok())
            else {
                continue;
            };
            let text = value
                .get(1)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            // structured metadata (Loki 3) next to the line
            let mut all = labels.clone();
            if let Some(Value::Object(meta)) = value.get(2) {
                for (k, v) in meta {
                    if let Some(v) = v.as_str() {
                        all.insert(k.clone(), v.to_owned());
                    }
                }
            }
            let pick = |name: Option<&str>, all: &mut BTreeMap<String, String>| {
                name.and_then(|n| all.remove(n))
            };
            let severity = pick(severity, &mut all);
            let trace_id = pick(trace, &mut all);
            out.push((
                ns,
                TelemetryLog {
                    time: rfc3339(ns),
                    severity,
                    trace_id,
                    text,
                    labels: all,
                },
            ));
        }
    }
    out.sort_by_key(|(ns, _)| *ns);
    let skip = out.len().saturating_sub(limit as usize);
    out.into_iter().skip(skip).map(|(_, l)| l).collect()
}

/// Unix nanoseconds as RFC 3339 UTC with milliseconds.
fn rfc3339(ns: u128) -> String {
    let secs = i64::try_from(ns / 1_000_000_000).unwrap_or(0);
    let ms = (ns / 1_000_000) % 1000;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil from days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

// ---------------------------------------------------------------- prometheus

pub struct PrometheusFactory {
    adapter: &'static str,
}

impl PrometheusFactory {
    pub fn prometheus() -> Self {
        Self {
            adapter: "prometheus",
        }
    }

    /// VictoriaMetrics answers Prometheus' query API.
    pub fn victoriametrics() -> Self {
        Self {
            adapter: "victoriametrics",
        }
    }
}

impl TelemetryFactory for PrometheusFactory {
    fn adapter(&self) -> &'static str {
        self.adapter
    }

    fn metrics(
        &self,
        name: &str,
        s: &Map<String, Value>,
        model: &MetricModel,
    ) -> Option<Result<Box<dyn MetricSource>, String>> {
        let presets = &model.presets;
        let default_url = if self.adapter == "victoriametrics" {
            "http://victoriametrics:8428"
        } else {
            "http://prometheus:9090"
        };
        let set = match preset_set(s, "presets", presets) {
            Ok(set) => set,
            Err(e) => return Some(Err(e)),
        };
        let host_set = match preset_set(s, "hostPresets", presets) {
            Ok(set) => set,
            Err(e) => return Some(Err(e)),
        };
        let min_window = match s.get("minWindow") {
            None => 300,
            Some(v) => match duration(v) {
                Some(d) => d.as_secs().max(1),
                None => return Some(Err(format!("minWindow `{v}`: 5m, 120s"))),
            },
        };
        Some(Backend::from(name, s, default_url).map(|b| {
            Box::new(Prometheus {
                backend: b,
                presets: set,
                host_presets: host_set,
                min_window,
            }) as Box<dyn MetricSource>
        }))
    }
}

/// A source's set of presets (`presets`, `hostPresets`): a set's name in `observability.presets`, or the map itself.
fn preset_set(
    s: &Map<String, Value>,
    key: &str,
    presets: &Map<String, Value>,
) -> Result<BTreeMap<String, String>, String> {
    let strings = |m: &Map<String, Value>| {
        m.iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .collect()
    };
    match s.get(key) {
        None => Ok(BTreeMap::new()),
        Some(Value::String(set)) => presets
            .get(set)
            .and_then(Value::as_object)
            .map(strings)
            .ok_or_else(|| format!("{key} `{set}` isn't in observability.presets")),
        Some(Value::Object(m)) => Ok(strings(m)),
        Some(other) => Err(format!("{key} `{other}`: a set's name or a map")),
    }
}

struct Prometheus {
    backend: Backend,
    presets: BTreeMap<String, String>,
    host_presets: BTreeMap<String, String>,
    /// Seconds.
    min_window: u64,
}

impl Prometheus {
    /// The preset with `{{matchers}}` (`service_name="x", …`) and `{{window}}` (four steps, at least `minWindow`) in
    /// place.
    fn promql(&self, template: &str, q: &MetricQuery) -> String {
        let matchers: Vec<String> = self
            .backend
            .labels(&q.selector)
            .iter()
            .map(|(k, v)| format!("{k}={}", quoted(v)))
            .collect();
        let window = format!("{}s", (q.step_secs * 4).max(self.min_window));
        template
            .replace("{{matchers}}", &matchers.join(", "))
            .replace("{{window}}", &window)
    }
}

impl MetricSource for Prometheus {
    fn presets(&self) -> Vec<String> {
        self.presets.keys().cloned().collect()
    }

    fn host_presets(&self) -> Vec<String> {
        self.host_presets.keys().cloned().collect()
    }

    fn query(&self, q: &MetricQuery) -> AppResult<Vec<Series>> {
        let set = if q.host {
            &self.host_presets
        } else {
            &self.presets
        };
        let template = set
            .get(&q.preset)
            .ok_or_else(|| AppError::NotFound(format!("preset `{}`", q.preset)))?;
        let end = now().as_secs();
        let start = end.saturating_sub(q.range_secs);
        let v = self.backend.get(&format!(
            "/api/v1/query_range?query={}&start={start}&end={end}&step={}",
            http::encode(&self.promql(template, q)),
            q.step_secs
        ))?;
        Ok(prometheus_series(&v))
    }
}

/// A `matrix` answer as series (a value that isn't a number — NaN, Inf — is left out).
fn prometheus_series(v: &Value) -> Vec<Series> {
    v.pointer("/data/result")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|r| Series {
            labels: r
                .get("metric")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                        .collect()
                })
                .unwrap_or_default(),
            points: r
                .get("values")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let t = p.get(0)?.as_f64()?;
                    let v: f64 = p.get(1)?.as_str()?.parse().ok()?;
                    v.is_finite().then_some((t, v))
                })
                .collect(),
        })
        .collect()
}

// ---------------------------------------------------------------- tempo

pub struct TempoFactory;

impl TelemetryFactory for TempoFactory {
    fn adapter(&self) -> &'static str {
        "tempo"
    }

    fn traces(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn TraceSource>, String>> {
        Some(
            Backend::from(name, s, "http://tempo:3200")
                .map(|backend| Box::new(Tempo { backend }) as Box<dyn TraceSource>),
        )
    }
}

struct Tempo {
    backend: Backend,
}

impl Tempo {
    /// The TraceQL of a search: the service's attributes (`fields`: `service.name: resource.service.name`), and the
    /// filters asked for.
    fn traceql(&self, q: &TraceQuery) -> String {
        let mut conditions: Vec<String> = self
            .backend
            .labels(&q.selector)
            .iter()
            .map(|(k, v)| format!("{k}={}", quoted(v)))
            .collect();
        if q.errors_only {
            conditions.push("status = error".into());
        }
        if let Some(ms) = q.min_duration_ms {
            conditions.push(format!("duration >= {ms}ms"));
        }
        if let Some(op) = &q.operation {
            conditions.push(format!(
                "name =~ {}",
                quoted(&format!("(?i).*{}.*", regex_escape(op)))
            ));
        }
        if q.skip_health {
            // the root span's name says what was asked: health checks out
            conditions
                .push(r#"trace:rootName !~ "(?i).*(/health|/ready|/live|healthcheck).*""#.into());
        }
        format!("{{ {} }}", conditions.join(" && "))
    }
}

impl TraceSource for Tempo {
    fn search(&self, q: &TraceQuery) -> AppResult<Vec<TraceSummary>> {
        let end = now().as_secs();
        let start = end.saturating_sub(q.since_secs);
        let v = self.backend.get(&format!(
            "/api/search?q={}&start={start}&end={end}&limit={}&spss=1",
            http::encode(&self.traceql(q)),
            q.limit
        ))?;
        Ok(tempo_summaries(&v))
    }

    fn trace(&self, id: &str) -> AppResult<Trace> {
        let v = self.backend.get(&format!("/api/traces/{id}"))?;
        Ok(tempo_trace(id, &v))
    }
}

fn number_of(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::String(s)) => s.parse().unwrap_or(0.0),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Text as a literal inside a regular expression.
fn regex_escape(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let special = "\\.+*?()|[]{}^$".contains(c);
            special.then_some('\\').into_iter().chain([c])
        })
        .collect()
}

/// Tempo's search answer as summaries (its root, its size, its errors by `serviceStats`).
fn tempo_summaries(v: &Value) -> Vec<TraceSummary> {
    v.get("traces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|t| {
            let stats = t.get("serviceStats").and_then(Value::as_object);
            let sum = |key: &str| {
                stats
                    .into_iter()
                    .flatten()
                    .map(|(_, s)| number_of(s.get(key)) as u32)
                    .sum()
            };
            let text = |key: &str| t.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
            // under a millisecond Tempo leaves durationMs out: the longest span found tells it
            let longest = t
                .get("spanSets")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .chain(t.get("spanSet"))
                .flat_map(|set| {
                    set.get("spans")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                })
                .map(|sp| number_of(sp.get("durationNanos")) / 1e6)
                .fold(0.0, f64::max);
            let duration = number_of(t.get("durationMs"));
            TraceSummary {
                // Tempo drops leading zeros: an id is 32 hex digits
                trace_id: format!("{:0>32}", text("traceID")),
                root_service: text("rootServiceName"),
                root_name: text("rootTraceName"),
                start_ms: number_of(t.get("startTimeUnixNano")) / 1e6,
                duration_ms: if duration > 0.0 { duration } else { longest },
                spans: sum("spanCount"),
                errors: sum("errorCount"),
            }
        })
        .collect()
}

/// An OTLP/JSON trace (Tempo's `batches`, or `resourceSpans`) as spans by start; ids as hex.
fn tempo_trace(id: &str, v: &Value) -> Trace {
    let mut spans = vec![];
    let batches = v
        .get("batches")
        .or_else(|| v.get("resourceSpans"))
        .or_else(|| v.pointer("/trace/resourceSpans"))
        .and_then(Value::as_array);
    for b in batches.into_iter().flatten() {
        let resource = attributes(b.pointer("/resource/attributes"));
        let service = resource.get("service.name").cloned().unwrap_or_default();
        let scopes = b
            .get("scopeSpans")
            .or_else(|| b.get("instrumentationLibrarySpans"))
            .and_then(Value::as_array);
        for scope in scopes.into_iter().flatten() {
            for sp in scope
                .get("spans")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let start = number_of(sp.get("startTimeUnixNano"));
                let end = number_of(sp.get("endTimeUnixNano"));
                let code = sp.pointer("/status/code");
                let error = matches!(code, Some(Value::String(c)) if c.ends_with("ERROR"))
                    || matches!(code, Some(Value::Number(n)) if n.as_u64() == Some(2));
                let kind = sp
                    .get("kind")
                    .map(|k| match k {
                        Value::String(k) => k.trim_start_matches("SPAN_KIND_").to_ascii_lowercase(),
                        Value::Number(n) => match n.as_u64() {
                            Some(2) => "server",
                            Some(3) => "client",
                            Some(4) => "producer",
                            Some(5) => "consumer",
                            _ => "internal",
                        }
                        .to_owned(),
                        _ => String::new(),
                    })
                    .unwrap_or_default();
                spans.push(Span {
                    span_id: hex_id(sp.get("spanId")),
                    parent_id: Some(hex_id(sp.get("parentSpanId"))).filter(|p| !p.is_empty()),
                    service: service.clone(),
                    name: sp
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    kind,
                    start_ms: start / 1e6,
                    duration_ms: (end - start).max(0.0) / 1e6,
                    error,
                    status_message: sp
                        .pointer("/status/message")
                        .and_then(Value::as_str)
                        .filter(|m| !m.is_empty())
                        .map(str::to_owned),
                    attributes: attributes(sp.get("attributes")),
                });
            }
        }
    }
    spans.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
    Trace {
        trace_id: id.to_owned(),
        spans,
    }
}

/// OTLP's `[{key, value: {stringValue|intValue|…}}]` as text.
fn attributes(v: Option<&Value>) -> BTreeMap<String, String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let key = a.get("key")?.as_str()?.to_owned();
            let value = a.get("value")?.as_object()?.values().next()?;
            let text = match value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            Some((key, text))
        })
        .collect()
}

/// An OTLP/JSON id: hex as it is, else base64 (Tempo's) as hex.
fn hex_id(v: Option<&Value>) -> String {
    let Some(text) = v.and_then(Value::as_str) else {
        return String::new();
    };
    if (text.len() == 16 || text.len() == 32) && text.chars().all(|c| c.is_ascii_hexdigit()) {
        return text.to_ascii_lowercase();
    }
    base64(text)
        .map(|bytes| bytes.iter().map(|b| format!("{b:02x}")).collect())
        .unwrap_or_else(|| text.to_owned())
}

/// Standard base64 (with or without padding) to bytes.
fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = vec![];
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes().filter(|c| *c != b'=') {
        acc = (acc << 6) | value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn selector() -> Selector {
        Selector {
            attributes: [
                ("service.name".to_owned(), "api".to_owned()),
                ("service.namespace".to_owned(), "shop".to_owned()),
            ]
            .into(),
        }
    }

    fn settings(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn urls_and_durations() {
        assert_eq!(
            split_url("http://loki:3100/"),
            Ok((Endpoint::Tcp("loki:3100".into()), String::new()))
        );
        assert_eq!(
            split_url("http://gw:80/loki").map(|(_, p)| p),
            Ok("/loki".to_owned())
        );
        assert!(split_url("https://x").is_err());
        assert_eq!(duration(&json!("10s")), Some(Duration::from_secs(10)));
        assert_eq!(duration(&json!("1m")), Some(Duration::from_secs(60)));
        assert_eq!(duration(&json!(5)), Some(Duration::from_secs(5)));
        assert_eq!(duration(&json!("x")), None);
    }

    #[test]
    fn logql_from_fields_and_scope() {
        let b = Backend::from(
            "loki",
            &settings(json!({
                "fields": { "service.name": "service_name", "severity": "detected_level" },
                "scope": { "tenant": "t1" }
            })),
            "http://loki:3100",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let loki = Loki {
            severity: Some("detected_level".into()),
            trace: None,
            max: 100,
            backend: b,
        };
        let q = LogQuery {
            selector: selector(),
            since_secs: 60,
            limit: 10,
            contains: Some("a \"b\"".into()),
        };
        assert_eq!(
            loki.logql(&q),
            r#"{service_name="api", service_namespace="shop", tenant="t1"} |= "a \"b\"""#
        );
    }

    #[test]
    fn loki_answer_as_lines() {
        let v = json!({ "data": { "result": [
            { "stream": { "service_name": "api", "detected_level": "error" },
              "values": [ ["1766300000000000000", "boom", { "trace_id": "abc" }] ] },
            { "stream": { "service_name": "api", "detected_level": "info" },
              "values": [ ["1766300001000000000", "two"], ["1766299999000000000", "zero"] ] }
        ] } });
        let lines = loki_lines(&v, Some("detected_level"), Some("trace_id"), 2);
        assert_eq!(
            lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["boom", "two"]
        );
        assert_eq!(lines[0].severity.as_deref(), Some("error"));
        assert_eq!(lines[0].trace_id.as_deref(), Some("abc"));
        assert_eq!(lines[0].time, "2025-12-21T06:53:20.000Z");
        assert_eq!(
            lines[1].labels.get("service_name").map(String::as_str),
            Some("api")
        );
    }

    #[test]
    fn promql_presets() {
        let presets = MetricModel {
            presets: settings(
                json!({ "promql": { "up": "up{ {{matchers}} }", "rate": "rate(x{ {{matchers}} }[{{window}}])" } }),
            ),
            ..MetricModel::default()
        };
        let f = PrometheusFactory::prometheus();
        let source = match f.metrics("prom", &settings(json!({ "presets": "promql" })), &presets) {
            Some(Ok(s)) => s,
            _ => panic!("no source"),
        };
        assert_eq!(source.presets(), ["rate", "up"]);
        let p = Prometheus {
            backend: Backend::from("p", &Map::new(), "http://prometheus:9090")
                .unwrap_or_else(|e| panic!("{e}")),
            presets: BTreeMap::new(),
            host_presets: BTreeMap::new(),
            min_window: 60,
        };
        let q = MetricQuery {
            selector: selector(),
            preset: "rate".into(),
            host: false,
            range_secs: 3600,
            step_secs: 30,
        };
        assert_eq!(
            p.promql("rate(x{ {{matchers}} }[{{window}}])", &q),
            r#"rate(x{ service_name="api", service_namespace="shop" }[120s])"#
        );
        assert!(matches!(
            f.metrics("prom", &settings(json!({ "presets": "nope" })), &presets),
            Some(Err(_))
        ));
        let with_host = match f.metrics(
            "prom",
            &settings(
                json!({ "presets": "promql", "hostPresets": { "load": "x{ {{matchers}} }" } }),
            ),
            &presets,
        ) {
            Some(Ok(s)) => s,
            _ => panic!("no source"),
        };
        assert_eq!(with_host.host_presets(), ["load"]);
        assert!(source.host_presets().is_empty());
    }

    #[test]
    fn prometheus_answer_as_series() {
        let v = json!({ "data": { "resultType": "matrix", "result": [
            { "metric": { "service_name": "api" }, "values": [[1.0, "2.5"], [2.0, "NaN"], [3.0, "4"]] }
        ] } });
        let s = prometheus_series(&v);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].points, [(1.0, 2.5), (3.0, 4.0)]);
    }

    #[test]
    fn tempo_search_and_trace() {
        let f = TempoFactory;
        let src = f.traces(
            "t",
            &settings(json!({ "fields": { "service.name": "resource.service.name" } })),
        );
        assert!(matches!(src, Some(Ok(_))));
        let t = Tempo {
            backend: Backend::from(
                "t",
                &settings(json!({ "fields": { "service.name": "resource.service.name" } })),
                "http://tempo:3200",
            )
            .unwrap_or_else(|e| panic!("{e}")),
        };
        let q = TraceQuery {
            selector: Selector {
                attributes: BTreeMap::from([("service.name".into(), "api".into())]),
            },
            since_secs: 3600,
            limit: 20,
            errors_only: true,
            min_duration_ms: Some(50),
            operation: None,
            skip_health: false,
        };
        assert_eq!(
            t.traceql(&q),
            r#"{ resource.service.name="api" && status = error && duration >= 50ms }"#
        );
        let q = TraceQuery {
            errors_only: false,
            min_duration_ms: None,
            operation: Some("GET /a.b".into()),
            skip_health: true,
            ..q
        };
        assert_eq!(
            t.traceql(&q),
            r#"{ resource.service.name="api" && name =~ "(?i).*GET /a\\.b.*" && trace:rootName !~ "(?i).*(/health|/ready|/live|healthcheck).*" }"#
        );
        let found = tempo_summaries(&json!({ "traces": [{
            "traceID": "5a38", "rootServiceName": "api", "rootTraceName": "GET /x",
            "startTimeUnixNano": "1797874341645759055", "durationMs": 3,
            "serviceStats": { "api": { "spanCount": 2, "errorCount": 1 }, "db": { "spanCount": 1 } }
        }] }));
        assert_eq!(
            (found[0].spans, found[0].errors, found[0].duration_ms),
            (3, 1, 3.0)
        );
        let trace = tempo_trace(
            "5a38",
            &json!({ "batches": [{
            "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "api" } }] },
            "scopeSpans": [{ "spans": [
                { "spanId": "zQKoohbGihM=", "name": "GET", "kind": "SPAN_KIND_SERVER",
                  "startTimeUnixNano": "2000000", "endTimeUnixNano": "5000000",
                  "status": { "code": "STATUS_CODE_ERROR", "message": "boom" },
                  "attributes": [{ "key": "http.response.status_code", "value": { "intValue": "500" } }] },
                { "spanId": "aaaaaaaaaaaaaaaa", "parentSpanId": "zQKoohbGihM=", "name": "SELECT", "kind": 3,
                  "startTimeUnixNano": "1000000", "endTimeUnixNano": "1500000" }
            ] }]
        }] }),
        );
        assert_eq!(trace.spans.len(), 2);
        let root = &trace.spans[1];
        assert_eq!(root.span_id, "cd02a8a216c68a13");
        assert_eq!(
            (root.kind.as_str(), root.error, root.duration_ms),
            ("server", true, 3.0)
        );
        assert_eq!(
            root.attributes
                .get("http.response.status_code")
                .map(String::as_str),
            Some("500")
        );
        assert_eq!(
            trace.spans[0].parent_id.as_deref(),
            Some("cd02a8a216c68a13")
        );
        assert_eq!(trace.spans[0].kind, "client");
    }
}
