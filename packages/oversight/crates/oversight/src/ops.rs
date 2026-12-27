//! `oversight ops`: the telemetry of the services (docs/OVERSIGHT.md §3, §7, §11.1) — their logs and metrics as the
//! scenario's backends (Loki, Prometheus…) keep them. A process of its own: it reads the scenario, never a platform,
//! so it needs no Docker socket nor cluster role and keeps answering with the daemon down.
//!
//! - `GET /health/live`, `GET /health/ready`: open.
//! - `GET /v1/whoami`: the caller's permissions.
//! - `GET /v1/telemetry/{signal}/{name}/test`: whether a source answers (logs, metrics, traces).
//! - `GET /v1/telemetry`: the sources, the presets of each metrics source and the defaults.
//! - `GET /v1/services/{id}/logs?since=SECS&limit=N&contains=TEXT`: the service's logs, oldest first.
//! - `GET /v1/services/{id}/metrics`: the presets its metrics source answers.
//! - `GET /v1/services/{id}/metrics/{preset}?range=SECS&step=SECS`: one preset over the last `range`.
//! - `GET /v1/services/{id}/traces?since=SECS&limit=N&errors=true&minDurationMs=MS&operation=TEXT&health=false`: the
//!   latest traces a service took part in, newest first (its traces source: `tempo`); `health=false` leaves out health
//!   checks.
//! - `GET /v1/traces?services=A,B&…&between=true`: the same of several services, each trace with who calls whom, and the calls of all
//!   together; `between`: only the ones where a service calls another.
//! - `GET /v1/alerts[?services=A,B]`: the alerts that fire now in the tools of `observability.alerts`, each with its service.
//! - `GET /v1/traces/{traceId}`: one trace, whole (spans by start, ids in hex), with who calls whom.
//! - `GET /v1/metrics/{preset}?services=ID,ID&range=SECS&step=SECS`: one preset of several services, to compare them
//!   (each asked of its own source, in parallel; each series labelled `service`; `errors`: who couldn't answer).
//! - `GET /v1/hosts/{id}/metrics`, `GET /v1/hosts/{id}/metrics/{preset}?range=SECS&step=SECS`: the same of a host
//!   (`hostPresets` of the default metrics source; the host's `system.*` metrics, by `host.name` = the host's id).
//! - `GET /v1/stages`, and all of this of another stage under `/stages/{stage}`, as in `serve`.
//! - `POST /mcp`: the same by MCP (src/mcp/, §11.5), unless `--mcp off`.
//!
//! Permission `telemetry` (§6.3); the credentials are the scenario's `auth`, as for `serve`.
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use oversight_application::{AppError, Telemetry, TelemetryRegistry, TraceFilter, Views};
use oversight_telemetry_lambdaorm::{
    LogsFactory, MetricsFactory, OpenObserveFactory, StoreFactory, TracesFactory,
};
use oversight_telemetry_links::UiFactory;
use oversight_telemetry_rest::{
    AlertmanagerFactory, JaegerFactory, NetdataFactory, SignozFactory, ZabbixFactory,
};
use serde_json::{Value, json};

use crate::auth::Auth;
use crate::mcp::{self, Mode, telemetry::TelemetryMcp};
use crate::serve::{code, decode, health_route, is_mcp, listen_on, param, to_json};
use crate::stages::{self, Broken, Guarded, Stages};

const DEFAULT_LISTEN: &str = "127.0.0.1:9481";

pub fn registry() -> TelemetryRegistry {
    TelemetryRegistry::default()
        .with(Box::new(LogsFactory::loki()))
        .with(Box::new(LogsFactory::victorialogs()))
        .with(Box::new(LogsFactory::quickwit()))
        .with(Box::new(LogsFactory::greptimedb()))
        .with(Box::new(OpenObserveFactory::default()))
        .with(Box::new(TracesFactory::tempo()))
        .with(Box::new(TracesFactory::victoriatraces()))
        .with(Box::new(JaegerFactory))
        .with(Box::new(AlertmanagerFactory))
        .with(Box::new(NetdataFactory))
        .with(Box::new(ZabbixFactory))
        .with(Box::new(SignozFactory))
        .with(Box::new(MetricsFactory::prometheus()))
        .with(Box::new(MetricsFactory::victoriametrics()))
        .with(Box::new(StoreFactory::elasticsearch()))
        .with(Box::new(StoreFactory::opensearch()))
        .with(Box::new(StoreFactory::influxdb()))
        .with(Box::new(UiFactory::grafana()))
        .with(Box::new(UiFactory::vmui()))
        .with(Box::new(UiFactory::jaeger()))
        .with(Box::new(UiFactory::kibana()))
        .with(Box::new(UiFactory::opensearch_dashboards()))
        .with(Box::new(UiFactory::openobserve()))
        .with(Box::new(UiFactory::signoz()))
        .with(Box::new(UiFactory::web()))
}

/// The telemetry of a stage.
pub struct Ops {
    pub telemetry: Telemetry,
    auth: Auth,
}

/// How often the definition is looked at, at most.
const LOOK_EVERY: Duration = Duration::from_secs(2);

impl Guarded for Ops {
    fn auth(&self) -> &Auth {
        &self.auth
    }
}

/// Loads a stage and builds its telemetry sources.
pub fn build(config: &std::path::Path, stage: Option<&str>) -> Result<(Ops, Vec<String>), Broken> {
    let loaded = oversight_config::load(config, &super::of_stage(stage))?;
    let mut warnings: Vec<String> = loaded.warnings.iter().map(ToString::to_string).collect();
    let (telemetry, more) = Telemetry::new(&loaded.scenario, &registry());
    warnings.extend(more.iter().map(ToString::to_string));
    let views = Views::new(
        loaded.scenario.catalog.clone(),
        loaded.scenario.views.clone(),
    );
    let auth = Auth::from(&loaded.scenario.auth)
        .map_err(|e| Broken::from(vec![e]))?
        .with_roles(Arc::new(views));
    Ok((Ops { telemetry, auth }, warnings))
}

/// Tries a source of the telemetry: that it doesn't answer is what is told, not an error of the request.
pub fn tested(
    telemetry: &Telemetry,
    signal: &str,
    name: &str,
    caller: &oversight_application::Caller,
) -> Result<Value, AppError> {
    let start = std::time::Instant::now();
    match telemetry.check(signal, name, caller) {
        Ok(found) => Ok(
            json!({ "ok": true, "error": null, "found": found, "ms": start.elapsed().as_millis() as u64 }),
        ),
        Err(e @ (AppError::Forbidden(_) | AppError::NotFound(_))) => Err(e),
        Err(e) => Ok(
            json!({ "ok": false, "error": e.to_string(), "found": 0, "ms": start.elapsed().as_millis() as u64 }),
        ),
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!("{message}\n{}", super::OPS_USAGE);
    ExitCode::from(2)
}

pub fn run(args: &[String]) -> ExitCode {
    let mut config = super::default_config();
    let mut listen =
        std::env::var("OVERSIGHT_OPS_LISTEN").unwrap_or_else(|_| DEFAULT_LISTEN.to_owned());
    let mut mode = Mode::from_env();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => match it.next() {
                Some(f) => config = PathBuf::from(f),
                None => return usage("--config needs a file"),
            },
            "--listen" => match it.next() {
                Some(l) => listen = l.clone(),
                None => return usage("--listen needs an address"),
            },
            "--mcp" => match it.next() {
                Some(m) => mode = m.clone(),
                None => return usage("--mcp needs off, read or write"),
            },
            other => return usage(&format!("unknown option {other}")),
        }
    }
    let mode = match Mode::parse(&mode) {
        Ok(m) => m,
        Err(e) => return usage(&e),
    };
    let served = match Served::open(&config) {
        Ok(served) => served,
        Err(errors) => return super::failed(&errors),
    };
    eprintln!("oversight ops: {} on http://{listen}", config.display());
    listen_on(&listen, move |method, url, authorization, body| {
        let stages = served.now();
        let (stage, url) = stages::split(url);
        let path = url.split('?').next().unwrap_or(url);
        if path == "/v1/stages" && *method == tiny_http::Method::Get {
            return stages.told(authorization);
        }
        if stage.is_none() && path.starts_with("/health/") {
            return health_route(path, method);
        }
        let ops = match stages.get(stage.as_deref()) {
            Ok(ops) => ops,
            Err(answer) => return answer,
        };
        if is_mcp(url) && mode != Mode::Off {
            let server = TelemetryMcp(&ops.telemetry);
            return mcp::http(&server, &ops.auth, None, method, authorization, body);
        }
        route(&ops.telemetry, &ops.auth, method, url, authorization)
    })
}

/// The stages as the definition says now. The daemon saves it, or somebody by hand: this process looks whether it is another one when
/// it is asked for something, and goes on with it.
struct Served {
    config: PathBuf,
    stages: RwLock<Arc<Stages<Ops>>>,
    /// When it was looked at, and what it was.
    seen: Mutex<(Instant, Option<u64>)>,
}

impl Served {
    fn open(config: &std::path::Path) -> Result<Self, Vec<String>> {
        Ok(Self {
            stages: RwLock::new(Arc::new(Self::load(config)?)),
            seen: Mutex::new((Instant::now(), Self::print(config))),
            config: config.to_owned(),
        })
    }

    fn load(config: &std::path::Path) -> Result<Stages<Ops>, Vec<String>> {
        Stages::load(config, |stage| build(config, Some(&stage.name)))
    }

    fn print(config: &std::path::Path) -> Option<u64> {
        oversight_config::fingerprint(config, &super::options())
    }

    fn now(&self) -> Arc<Stages<Ops>> {
        // one looks; the others go on with what there is
        if let Ok(mut seen) = self.seen.try_lock()
            && seen.0.elapsed() >= LOOK_EVERY
        {
            self.look(&mut seen);
        }
        Arc::clone(&self.stages.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn look(&self, seen: &mut (Instant, Option<u64>)) {
        let print = Self::print(&self.config);
        // one that is being written can't be read: it is looked at again
        if print.is_some() && print != seen.1 {
            seen.1 = print;
            match Self::load(&self.config) {
                Ok(new) => {
                    eprintln!("oversight ops: the definition has changed: read again");
                    *self.stages.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(new);
                }
                Err(errors) => eprintln!(
                    "error: the definition has changed and can't be loaded, the one before stays: {}",
                    errors.join("; ")
                ),
            }
        }
        seen.0 = Instant::now();
    }
}

/// `services=a,b`.
fn services(query: &str) -> Vec<String> {
    param(query, "services")
        .map(decode)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn trace_filter(query: &str) -> TraceFilter {
    let is =
        |name: &str, values: [&str; 2]| param(query, name).is_some_and(|v| values.contains(&v));
    TraceFilter {
        errors_only: is("errors", ["true", "1"]),
        min_duration_ms: param(query, "minDurationMs").and_then(|v| v.parse().ok()),
        operation: param(query, "operation").map(decode),
        skip_health: is("health", ["false", "0"]),
        between: is("between", ["true", "1"]),
    }
}

fn route(
    telemetry: &Telemetry,
    auth: &Auth,
    method: &tiny_http::Method,
    url: &str,
    authorization: Option<&str>,
) -> (u16, Value) {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut decoded: Vec<String> = path.trim_matches('/').split('/').map(decode).collect();
    // the id `<site>/<name>` may come decoded: what lies between `services/` and the operation
    if decoded.len() > 3 && decoded[0] == "v1" && decoded[1] == "services" {
        let n = decoded.len();
        let end = if ["logs", "metrics", "traces", "links"].contains(&decoded[n - 1].as_str()) {
            n - 1
        } else if decoded[n - 2] == "metrics" {
            n - 2
        } else {
            n
        };
        if end > 3 {
            let id = decoded[2..end].join("/");
            decoded.splice(2..end, [id]);
        }
    }
    let parts: Vec<&str> = decoded.iter().map(String::as_str).collect();
    let get = *method == tiny_http::Method::Get;
    match parts.as_slice() {
        ["health", "live"] if get => return (200, json!({ "status": "live" })),
        ["health", "ready"] if get => return (200, json!({ "status": "ready" })),
        ["health", _] => return (405, json!({ "error": "only GET" })),
        ["v1", ..] if !get => return (405, json!({ "error": "only GET" })),
        ["v1", ..] => {}
        _ => return (404, json!({ "error": "not found" })),
    }
    let caller = match auth.caller(authorization) {
        Ok(c) => c,
        Err(r) => return (r.0, json!({ "error": r.1 })),
    };
    let number = |name: &str| param(query, name).and_then(|v| v.parse::<u64>().ok());
    let since = number("since").unwrap_or(3600);
    let traces = number("limit")
        .and_then(|l| u32::try_from(l).ok())
        .unwrap_or(40);
    let result: Result<Value, AppError> = match parts.as_slice() {
        ["v1", "whoami"] => Ok(crate::serve::whoami(&caller)),
        ["v1", "telemetry"] => telemetry.sources(&caller).and_then(|s| to_json(&s)),
        ["v1", "telemetry", signal, name, "test"] => tested(telemetry, signal, name, &caller),
        ["v1", "services", id, "logs"] => {
            let contains = param(query, "contains").map(|c| decode(&c.replace('+', " ")));
            telemetry
                .logs(
                    id,
                    since,
                    number("limit")
                        .and_then(|l| u32::try_from(l).ok())
                        .unwrap_or(500),
                    contains.as_deref(),
                    &caller,
                )
                .map(|l| json!({ "lines": l }))
        }
        ["v1", "services", id, "metrics"] => telemetry
            .presets(id, &caller)
            .map(|p| json!({ "presets": p })),
        ["v1", "services", id, "metrics", preset] => telemetry
            .metrics(
                id,
                preset,
                number("range").unwrap_or(3600),
                number("step"),
                &caller,
            )
            .map(|s| json!({ "series": s })),
        ["v1", "services", id, "traces"] => telemetry
            .traces(&decode(id), since, traces, trace_filter(query), &caller)
            .map(|list| json!({ "traces": list })),
        ["v1", "services", id, "links"] => telemetry
            .links(id, since, &caller)
            .map(|l| json!({ "links": l })),
        ["v1", "traces", trace, "links"] => telemetry
            .trace_links(trace, &caller)
            .map(|l| json!({ "links": l })),
        ["v1", "traces"] => telemetry
            .traces_of(
                &services(query),
                since,
                traces,
                &trace_filter(query),
                &caller,
            )
            .and_then(|t| to_json(&t)),
        ["v1", "alerts"] => {
            // without `services`, all: also the ones that are of none
            let only = param(query, "services").map(|_| services(query));
            telemetry
                .alerts(only.as_deref(), &caller)
                .and_then(|a| to_json(&a))
        }
        ["v1", "traces", trace] => telemetry.trace(trace, &caller).and_then(|t| to_json(&t)),
        ["v1", "metrics", preset] => telemetry
            .compare(
                &services(query),
                preset,
                number("range").unwrap_or(3600),
                number("step"),
                &caller,
            )
            .map(|(series, errors)| json!({ "series": series, "errors": errors })),
        ["v1", "hosts", _, "metrics"] => telemetry
            .sources(&caller)
            .map(|s| json!({ "presets": s.host_presets })),
        ["v1", "hosts", host, "metrics", preset] => telemetry
            .host_metrics(
                host,
                preset,
                number("range").unwrap_or(3600),
                number("step"),
                &caller,
            )
            .map(|s| json!({ "series": s })),
        _ => return (404, json!({ "error": "not found" })),
    };
    match result {
        Ok(v) => (200, v),
        Err(e) => (code(&e), json!({ "error": e.to_string() })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn plant() -> Telemetry {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plant/scenario-plant.yaml");
        build(&path, None).ok().unwrap().0.telemetry
    }

    /// If not, the configuration leaves out a store that this binary reads.
    #[test]
    fn the_configuration_knows_every_adapter() {
        for adapter in registry().adapters() {
            assert!(crate::TELEMETRY.contains(&adapter), "{adapter}");
        }
    }

    #[test]
    fn it_goes_on_with_the_definition_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("main.yaml");
        let of = |service: &str| {
            format!(
                "version: 1\ninstance: {{ name: t, site: main }}\ndomain: {{ services: [{service}] }}\ninfrastructure: {{ sources: [{{ name: here, adapter: fake }}] }}\n"
            )
        };
        std::fs::write(&file, of("web")).unwrap();
        let served = Served::open(&file).unwrap();
        let has = |service: &str| {
            served.look(&mut served.seen.lock().unwrap());
            let ops = served.now().get(None).ok().unwrap();
            ops.telemetry
                .catalog()
                .services
                .values()
                .any(|s| s.id.name == service)
        };
        assert!(has("web") && !has("db"));
        std::fs::write(&file, of("db")).unwrap();
        assert!(has("db"));
        // one that is wrong leaves the one there was
        std::fs::write(&file, "version: [").unwrap();
        assert!(has("db"));
        std::fs::write(&file, of("{ name: x, colour: red }")).unwrap();
        assert!(has("db"));
        std::fs::write(&file, of("web")).unwrap();
        assert!(has("web"));
    }

    #[test]
    fn a_source_is_tried() {
        let t = plant();
        let auth = Auth::from(&json!({ "credentials": {
            "o": { "adapter": "token", "token": "o", "grant": ["read", "telemetry"] },
            "v": { "adapter": "token", "token": "v", "grant": ["read"] }
        } }))
        .unwrap();
        let method = tiny_http::Method::Get;
        let get = |url: &str| route(&t, &auth, &method, url, Some("Bearer o"));
        // nobody answers there: it is told, and it isn't an error of the request
        let (code, told) = get("/v1/telemetry/logs/loki/test");
        assert_eq!((code, &told["ok"]), (200, &json!(false)), "{told}");
        assert!(told["error"].is_string());
        assert_eq!(get("/v1/telemetry/logs/nope/test").0, 404);
        assert_eq!(get("/v1/telemetry/ui/grafana/test").0, 404);
        let viewer = Some("Bearer v");
        let url = "/v1/telemetry/logs/loki/test";
        assert_eq!(route(&t, &auth, &method, url, viewer).0, 403);
    }

    #[test]
    fn where_the_tools_show_it() {
        let t = plant();
        let auth = Auth::from(&json!({ "credentials": {
            "o": { "adapter": "token", "token": "o", "grant": ["read", "telemetry"] }
        } }))
        .unwrap();
        let method = tiny_http::Method::Get;
        let get = |url: &str| route(&t, &auth, &method, url, Some("Bearer o"));
        let id = t.catalog().services.keys().next().unwrap().to_string();
        let (code, told) = get(&format!("/v1/services/{id}/links?since=900"));
        assert_eq!(code, 200, "{told}");
        assert!(told["links"].is_array());
        assert_eq!(
            get(&format!("/v1/services/{}/links", id.replace('/', "%2F"))).0,
            200
        );
        assert_eq!(get("/v1/services/s/nope/links").0, 404);
        assert_eq!(get("/v1/traces/ab12/links").0, 200);
        assert_eq!(get("/v1/traces/nothex/links").0, 400);
    }

    #[test]
    fn health_open_the_rest_needs_telemetry() {
        let t = plant();
        let get = tiny_http::Method::Get;
        let open = Auth::from(&Value::Null).unwrap();
        assert_eq!(route(&t, &open, &get, "/health/live", None).0, 200);
        // with no credentials HTTP gets `read`, never `telemetry`
        assert_eq!(route(&t, &open, &get, "/v1/telemetry", None).0, 403);
        assert_eq!(route(&t, &open, &get, "/nope", None).0, 404);
        assert_eq!(
            route(&t, &open, &tiny_http::Method::Post, "/v1/telemetry", None).0,
            405
        );
        let auth = Auth::from(&json!({"credentials": {
            "ops": { "adapter": "token", "token": "t", "grant": ["read", "telemetry"] }
        }}))
        .unwrap();
        let (status, body) = route(&t, &auth, &get, "/v1/telemetry", Some("Bearer t"));
        assert_eq!(status, 200, "{body}");
        assert!(body.get("logs").is_some());
        // an unknown service
        let (status, _) = route(&t, &auth, &get, "/v1/services/nope/logs", Some("Bearer t"));
        assert_eq!(status, 404);
        // a comparison: who can't answer is told apart, the rest go on
        let (status, body) = route(
            &t,
            &auth,
            &get,
            "/v1/metrics/cpu?services=nope%2Cother&range=600",
            Some("Bearer t"),
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["series"].as_array().map(Vec::len), Some(0));
        assert!(body["errors"].get("nope").is_some() && body["errors"].get("other").is_some());
        // a service's traces: the id `site/name` decoded or not reaches the use case (no traces source here)
        for url in [
            "/v1/services/s%2Fnope/traces",
            "/v1/services/s/nope/traces?since=600",
        ] {
            let (status, body) = route(&t, &auth, &get, url, Some("Bearer t"));
            assert_ne!(body["error"], "not found", "{url}");
            assert!(
                status == 404 || status == 501 || status == 409,
                "{url}: {status} {body}"
            );
        }
    }
}
