//! Telemetry adapters (docs/OVERSIGHT.md §7.3): each speaks one backend's HTTP query API, never links its code.
//! Built so far: `loki` (logs) and `prometheus` (metrics; VictoriaMetrics, Mimir and Thanos answer the same API, so
//! `victoriametrics` is the same adapter). A source's block (§7.1):
//!
//! - `url`: `http://host:port[/prefix]` (no TLS: the environment's internal network, §8);
//! - `headers`: sent with each query (an empty value is left out: `X-Scope-OrgID: "${tenant:}"`);
//! - `timeout`: `10s`, `1m` (default 10 s);
//! - `fields`: what each OpenTelemetry attribute is called in the backend (`service.name: service_name`); an attribute
//!   not listed goes with its dots as underscores;
//! - `scope`: labels always added to the filter;
//! - logs: `maxLines`; metrics: `presets`, the name of a set in `observability.presets` (`promql`) whose queries take
//!   `{{matchers}}` and `{{window}}` (four steps, never under `minWindow`, default `5m`: a rate needs two samples, and
//!   metrics pushed by OTLP come once a minute).
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oversight_application::{
    AppError, AppResult, LogQuery, LogSource, MetricQuery, MetricSource, Selector, Series,
    TelemetryFactory, TelemetryLog,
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
        presets: &Map<String, Value>,
    ) -> Option<Result<Box<dyn MetricSource>, String>> {
        let default_url = if self.adapter == "victoriametrics" {
            "http://victoriametrics:8428"
        } else {
            "http://prometheus:9090"
        };
        let set = match s.get("presets") {
            None => BTreeMap::new(),
            Some(Value::String(set)) => match presets.get(set).and_then(Value::as_object) {
                Some(m) => m
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect(),
                None => {
                    return Some(Err(format!(
                        "presets `{set}` isn't in observability.presets"
                    )));
                }
            },
            Some(Value::Object(m)) => m
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect(),
            Some(other) => return Some(Err(format!("presets `{other}`: a set's name or a map"))),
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
                min_window,
            }) as Box<dyn MetricSource>
        }))
    }
}

struct Prometheus {
    backend: Backend,
    presets: BTreeMap<String, String>,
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

    fn query(&self, q: &MetricQuery) -> AppResult<Vec<Series>> {
        let template = self
            .presets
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
        let presets = settings(
            json!({ "promql": { "up": "up{ {{matchers}} }", "rate": "rate(x{ {{matchers}} }[{{window}}])" } }),
        );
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
            min_window: 60,
        };
        let q = MetricQuery {
            selector: selector(),
            preset: "rate".into(),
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
}
