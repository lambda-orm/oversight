//! `oversight ops`: the telemetry of the services (docs/OVERSIGHT.md §3, §7, §11.1) — their logs and metrics as the
//! scenario's backends (Loki, Prometheus…) keep them. A process of its own: it reads the scenario, never a platform,
//! so it needs no Docker socket nor cluster role and keeps answering with the daemon down.
//!
//! - `GET /health/live`, `GET /health/ready`: open.
//! - `GET /v1/whoami`: the caller's permissions.
//! - `GET /v1/telemetry`: the sources, the presets of each metrics source and the defaults.
//! - `GET /v1/services/{id}/logs?since=SECS&limit=N&contains=TEXT`: the service's logs, oldest first.
//! - `GET /v1/services/{id}/metrics`: the presets its metrics source answers.
//! - `GET /v1/services/{id}/metrics/{preset}?range=SECS&step=SECS`: one preset over the last `range`.
//!
//! Permission `telemetry` (§6.3); the credentials are the scenario's `auth`, as for `serve`.
use std::path::PathBuf;
use std::process::ExitCode;

use oversight_application::{AppError, Telemetry, TelemetryRegistry};
use serde_json::{Value, json};

use crate::auth::Auth;
use crate::serve::{code, decode, listen_on, param, to_json};

const DEFAULT_LISTEN: &str = "127.0.0.1:9481";

pub fn registry() -> TelemetryRegistry {
    TelemetryRegistry::default()
        .with(Box::new(oversight_telemetry::LokiFactory))
        .with(Box::new(
            oversight_telemetry::PrometheusFactory::prometheus(),
        ))
        .with(Box::new(
            oversight_telemetry::PrometheusFactory::victoriametrics(),
        ))
}

/// Loads the scenario and builds its telemetry sources.
pub fn build(config: &std::path::Path) -> Option<(Telemetry, Value)> {
    let loaded = match oversight_config::load(config, &super::options()) {
        Ok(l) => l,
        Err(f) => {
            for e in &f.errors {
                eprintln!("error: {e}");
            }
            return None;
        }
    };
    for w in &loaded.warnings {
        eprintln!("warning: {w}");
    }
    let (telemetry, warnings) = Telemetry::new(&loaded.scenario, &registry());
    for w in warnings {
        eprintln!("warning: {w}");
    }
    Some((telemetry, loaded.scenario.auth.clone()))
}

pub fn run(args: &[String]) -> ExitCode {
    let mut config = super::default_config();
    let mut listen =
        std::env::var("OVERSIGHT_OPS_LISTEN").unwrap_or_else(|_| DEFAULT_LISTEN.to_owned());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => match it.next() {
                Some(f) => config = PathBuf::from(f),
                None => return super::usage("--config needs a file"),
            },
            "--listen" => match it.next() {
                Some(l) => listen = l.clone(),
                None => return super::usage("--listen needs an address"),
            },
            other => return super::usage(&format!("unknown option {other}")),
        }
    }
    let Some((telemetry, auth)) = build(&config) else {
        return ExitCode::FAILURE;
    };
    let auth = match Auth::from(&auth) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    eprintln!("oversight ops: {} on http://{listen}", config.display());
    listen_on(&listen, move |method, url, authorization| {
        route(&telemetry, &auth, method, url, authorization)
    })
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
        let end = if decoded[n - 1] == "logs" || decoded[n - 1] == "metrics" {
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
    let result: Result<Value, AppError> = match parts.as_slice() {
        ["v1", "whoami"] => Ok(json!({ "permissions": caller.permissions })),
        ["v1", "telemetry"] => telemetry.sources(&caller).and_then(|s| to_json(&s)),
        ["v1", "services", id, "logs"] => {
            let contains = param(query, "contains").map(|c| decode(&c.replace('+', " ")));
            telemetry
                .logs(
                    id,
                    number("since").unwrap_or(3600),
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
        build(&path).unwrap().0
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
    }
}
