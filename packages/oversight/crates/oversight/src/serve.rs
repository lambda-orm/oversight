//! `oversight serve`: the HTTP API (docs/OVERSIGHT.md §11), stage A2 in
//! progress.
//!
//! - `GET /health/live`, `GET /health/ready`: open.
//! - `GET /v1/whoami`: the caller's permissions.
//! - `GET /v1/status`, `GET /v1/services/{id}`: the status (§5.2, §6.7), each
//!   node with what this caller can do with it.
//! - `POST /v1/services/{id}/{start|stop|restart}`: control (permission
//!   `control`; a protected service is never stopped over HTTP).
//! - `GET /v1/services/{id}/logs?tail=N`: the platform's logs (`logs`).
//! - `GET /v1/services/{id}/stats`, `GET /v1/stats`: what the running
//!   instances use now, one service or all (`read`).
//! - `GET /v1/hosts`: the platforms' hosts or nodes (§6.6, `read`).
//! - `GET|PUT|DELETE /v1/layouts/{view}`: the graph's layout of a view (`read` / `layout`), all in one YAML document,
//!   `--layout FILE` (`OVERSIGHT_LAYOUT`), by default `layout.yaml` in `--state DIR`.
//! - `GET /v1/topology`: what the graph draws — the layers in order, the nodes and their relations (`read`).
//!
//! Every request but health carries its credential (`auth`, src/auth.rs).
//! No async runtime (§13): a few threads answer, requests are short. It
//! listens on loopback by default; publishing it is the environment's
//! gateway's job (§11.3). SIGTERM/SIGINT stop it between requests. Each
//! action is written to stderr (the audit trail until §11.4's).
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use oversight_application::{AppError, Layouts, Oversight};
use serde_json::{Value, json};

use crate::auth::Auth;

const DEFAULT_LISTEN: &str = "127.0.0.1:9480";
const THREADS: usize = 4;

pub fn run(args: &[String]) -> ExitCode {
    let mut config = super::default_config();
    let mut listen =
        std::env::var("OVERSIGHT_LISTEN").unwrap_or_else(|_| DEFAULT_LISTEN.to_owned());
    let mut read_only = false;
    let mut state = std::env::var("OVERSIGHT_STATE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mut layout = std::env::var("OVERSIGHT_LAYOUT")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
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
            "--state" => match it.next() {
                Some(f) => state = Some(PathBuf::from(f)),
                None => return super::usage("--state needs a directory"),
            },
            "--layout" => match it.next() {
                Some(f) => layout = Some(PathBuf::from(f)),
                None => return super::usage("--layout needs a file"),
            },
            "--read-only" => read_only = true,
            other => return super::usage(&format!("unknown option {other}")),
        }
    }
    let Some((oversight, auth)) = super::build(&config, read_only, state.as_deref()) else {
        return ExitCode::FAILURE;
    };
    let auth = match Auth::from(&auth) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    eprintln!(
        "oversight: {} on http://{listen}{}",
        config.display(),
        if read_only { " (read-only)" } else { "" }
    );
    let store: Box<dyn oversight_application::LayoutStore> = match (&layout, &state) {
        (Some(file), _) => Box::new(oversight_application::FileLayoutStore::at(file)),
        (None, Some(dir)) => Box::new(oversight_application::FileLayoutStore::new(dir)),
        (None, None) => Box::new(oversight_application::MemoryLayoutStore::default()),
    };
    let layouts = Layouts::new(store, read_only);
    listen_on(&listen, move |method, url, authorization, body| {
        if url.starts_with("/v1/layouts/") {
            layout_route(&layouts, &auth, method, url, authorization, body)
        } else {
            route(&oversight, &auth, method, url, authorization)
        }
    })
}

/// What answers a request: (method, url, Authorization) → status and body.
pub type Handler =
    dyn Fn(&tiny_http::Method, &str, Option<&str>, &[u8]) -> (u16, Value) + Send + Sync;

/// The most a request's body may weigh (a layout).
const MAX_BODY: usize = oversight_application::MAX_LAYOUT_BYTES + 1024;

/// Answers on `listen` with a few threads until SIGTERM/SIGINT: each request
/// is `handler(method, url, Authorization, body)` → status and JSON body.
pub fn listen_on<F>(listen: &str, handler: F) -> ExitCode
where
    F: Fn(&tiny_http::Method, &str, Option<&str>, &[u8]) -> (u16, Value) + Send + Sync + 'static,
{
    let server = match tiny_http::Server::http(listen) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            eprintln!("error: can't listen on {listen}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        if let Err(e) = signal_hook::flag::register(signal, Arc::clone(&stop)) {
            eprintln!("error: can't handle signal {signal}: {e}");
            return ExitCode::FAILURE;
        }
    }
    let handler = Arc::new(handler);
    let workers: Vec<_> = (0..THREADS)
        .map(|_| {
            let (server, stop, handler) =
                (Arc::clone(&server), Arc::clone(&stop), Arc::clone(&handler));
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match server.recv_timeout(Duration::from_millis(500)) {
                        Ok(Some(request)) => answer(&*handler, request),
                        Ok(None) => {}
                        Err(e) => eprintln!("oversight: {e}"),
                    }
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    eprintln!("oversight: stopped");
    ExitCode::SUCCESS
}

/// `oversight health`: asks the local `serve` for `/health/live`, so an image
/// needs no HTTP client of its own for its healthcheck.
pub fn health(args: &[String]) -> ExitCode {
    use std::io::{Read, Write};
    let mut listen =
        std::env::var("OVERSIGHT_LISTEN").unwrap_or_else(|_| DEFAULT_LISTEN.to_owned());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.next()) {
            ("--listen", Some(l)) => listen = l.clone(),
            _ => return super::usage("health takes only --listen ADDR"),
        }
    }
    // a server on every interface is asked on loopback
    let target = listen.replacen("0.0.0.0:", "127.0.0.1:", 1);
    let ask = || -> std::io::Result<String> {
        let addr = std::net::ToSocketAddrs::to_socket_addrs(&target)?
            .next()
            .ok_or_else(|| std::io::Error::other("no address"))?;
        let mut stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        write!(
            stream,
            "GET /health/live HTTP/1.1\r\nHost: {target}\r\nConnection: close\r\n\r\n"
        )?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    };
    match ask() {
        Ok(a) if a.starts_with("HTTP/1.1 200") => ExitCode::SUCCESS,
        Ok(a) => {
            eprintln!("{}", a.lines().next().unwrap_or_default());
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{target}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// What a request gets: its status code and its JSON body.
fn route(
    oversight: &Oversight,
    auth: &Auth,
    method: &tiny_http::Method,
    url: &str,
    authorization: Option<&str>,
) -> (u16, Value) {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    // A node's id is `<site>/<name>`: it travels percent-encoded (%2F), or
    // decoded by a proxy on the way — what lies between `services/` and the
    // operation is the id either way.
    let mut decoded: Vec<String> = path.trim_matches('/').split('/').map(decode).collect();
    if decoded.len() > 3 && decoded[0] == "v1" && decoded[1] == "services" {
        let ops = ["logs", "stats", "start", "stop", "restart"];
        let end = if ops.contains(&decoded[decoded.len() - 1].as_str()) {
            decoded.len() - 1
        } else {
            decoded.len()
        };
        if end > 3 {
            let id = decoded[2..end].join("/");
            decoded.splice(2..end, [id]);
        }
    }
    let parts: Vec<&str> = decoded.iter().map(String::as_str).collect();
    let get = *method == tiny_http::Method::Get;
    let post = *method == tiny_http::Method::Post;
    match parts.as_slice() {
        ["health", "live"] if get => return (200, json!({ "status": "live" })),
        ["health", "ready"] if get => return (200, json!({ "status": "ready" })),
        ["health", _] => return (405, json!({ "error": "only GET" })),
        ["v1", ..] => {}
        _ => return (404, json!({ "error": "not found" })),
    }
    let caller = match auth.caller(authorization) {
        Ok(c) => c,
        Err(r) => return (r.0, json!({ "error": r.1 })),
    };
    if !caller.may("read") {
        return (403, json!({ "error": "this credential may not read" }));
    }
    let result = match parts.as_slice() {
        ["v1", "whoami"] if get => Ok(json!({ "permissions": caller.permissions })),
        ["v1", "status"] if get => to_json(&oversight.status(&caller)),
        ["v1", "topology"] if get => oversight.topology(&caller).and_then(|t| to_json(&t)),
        ["v1", "hosts"] if get => {
            let (hosts, errors) = oversight.hosts();
            Ok(json!({
                "hosts": hosts.into_iter().map(|(p, h)| json!({ "platform": p, "host": h })).collect::<Vec<_>>(),
                "platformErrors": errors,
            }))
        }
        ["v1", "stats"] if get => oversight
            .all_stats(&caller)
            .map(|(stats, errors)| json!({ "services": stats, "errors": errors })),
        ["v1", "services", id] if get => oversight.service(id, &caller).and_then(|s| to_json(&s)),
        ["v1", "services", id, "stats"] if get => oversight
            .stats(id, &caller)
            .map(|s| json!({ "instances": s })),
        ["v1", "services", id, "logs"] if get => {
            let tail = param(query, "tail")
                .and_then(|t| t.parse().ok())
                .unwrap_or(200);
            oversight
                .logs(id, tail, &caller)
                .map(|l| json!({ "lines": l }))
        }
        ["v1", "services", id, op @ ("start" | "stop" | "restart")] if post => {
            let r = match *op {
                "start" => oversight.start(id, &caller),
                "stop" => oversight.stop(id, &caller),
                _ => oversight.restart(id, &caller),
            };
            eprintln!(
                "oversight: audit {op} {id} by [{}]: {}",
                caller
                    .permissions
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(","),
                r.as_ref()
                    .map_or_else(ToString::to_string, |()| "ok".into())
            );
            r.map(|()| json!({ "ok": true, "action": op, "service": id }))
        }
        ["v1", "whoami" | "status" | "hosts" | "stats"] | ["v1", "services", ..] => {
            return (405, json!({ "error": "method not allowed" }));
        }
        _ => return (404, json!({ "error": "not found" })),
    };
    match result {
        Ok(v) => (200, v),
        Err(e) => (code(&e), json!({ "error": e.to_string() })),
    }
}

/// `GET|PUT|DELETE /v1/layouts/{view}`: a view's layout of the graph (`read` / `layout`).
fn layout_route(
    layouts: &Layouts,
    auth: &Auth,
    method: &tiny_http::Method,
    url: &str,
    authorization: Option<&str>,
    body: &[u8],
) -> (u16, Value) {
    let path = url.split_once('?').map_or(url, |(p, _)| p);
    let view = decode(
        path.trim_start_matches("/v1/layouts/")
            .trim_end_matches('/'),
    );
    let caller = match auth.caller(authorization) {
        Ok(c) => c,
        Err(r) => return (r.0, json!({ "error": r.1 })),
    };
    let result = match method {
        tiny_http::Method::Get => layouts
            .get(&view, &caller)
            .map(|l| json!({ "view": view, "layout": l })),
        tiny_http::Method::Put => match serde_json::from_slice::<Value>(body) {
            Ok(layout) => layouts
                .put(&view, &layout, &caller)
                .map(|()| json!({ "ok": true, "view": view })),
            Err(e) => Err(AppError::Invalid(format!("the layout isn't JSON: {e}"))),
        },
        tiny_http::Method::Delete => layouts
            .delete(&view, &caller)
            .map(|()| json!({ "ok": true, "view": view })),
        _ => return (405, json!({ "error": "GET, PUT or DELETE" })),
    };
    match result {
        Ok(v) => (200, v),
        Err(e) => (code(&e), json!({ "error": e.to_string() })),
    }
}

/// Percent-decodes one segment of a path.
pub fn decode(segment: &str) -> String {
    let b = segment.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (
            b[i],
            b.get(i + 1).copied().and_then(hex),
            b.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(h), Some(l)) => {
                out.push(u8::try_from(h * 16 + l).unwrap_or(b'?'));
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn to_json(v: &impl serde::Serialize) -> Result<Value, AppError> {
    serde_json::to_value(v).map_err(|e| AppError::Storage(e.to_string()))
}

pub fn param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| {
        kv.split_once('=')
            .filter(|(k, _)| *k == name)
            .map(|(_, v)| v)
    })
}

pub fn code(e: &AppError) -> u16 {
    match e {
        AppError::NotFound(_) => 404,
        AppError::Forbidden(_) => 403,
        AppError::Unsupported { .. } => 501,
        AppError::Invalid(_) => 400,
        AppError::Conflict(_) => 409,
        AppError::Platform(_) => 502,
        AppError::Storage(_) => 500,
    }
}

fn answer(handler: &Handler, mut request: tiny_http::Request) {
    use std::io::Read;
    let authorization = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Authorization"))
        .map(|h| h.value.as_str().to_owned());
    let mut input = Vec::new();
    let read = request
        .as_reader()
        .take(MAX_BODY as u64 + 1)
        .read_to_end(&mut input);
    let (code, body) = match read {
        Err(e) => (400, json!({ "error": format!("body: {e}") })),
        Ok(_) if input.len() > MAX_BODY => (413, json!({ "error": "body too large" })),
        Ok(_) => handler(
            request.method(),
            request.url(),
            authorization.as_deref(),
            &input,
        ),
    };
    let mut response = tiny_http::Response::from_string(body.to_string()).with_status_code(code);
    for (k, v) in [
        ("Content-Type", "application/json"),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
    ] {
        if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            response.add_header(h);
        }
    }
    if let Err(e) = request.respond(response) {
        eprintln!("oversight: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn plant(read_only: bool) -> Oversight {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plant/scenario-plant.yaml");
        super::super::build(&path, read_only, None).unwrap().0
    }

    #[test]
    fn answers_health_status_and_refuses_the_rest() {
        let o = plant(true);
        let open = Auth::from(&Value::Null).unwrap();
        let get = tiny_http::Method::Get;
        assert_eq!(route(&o, &open, &get, "/health/live", None).0, 200);
        let (code, body) = route(&o, &open, &get, "/v1/status", None);
        assert_eq!(code, 200);
        assert_eq!(body["site"], "plant");
        assert!(body["services"].as_array().is_some_and(|s| !s.is_empty()));
        assert_eq!(
            route(&o, &open, &tiny_http::Method::Post, "/v1/status", None).0,
            405
        );
        assert_eq!(route(&o, &open, &get, "/v1/nope", None).0, 404);
        assert_eq!(route(&o, &open, &get, "/elsewhere", None).0, 404);
    }

    #[test]
    fn control_needs_its_permission() {
        let o = plant(false);
        let auth = Auth::from(&json!({"credentials": {
            "ops": {"adapter": "token", "token": "ops", "grant": ["read", "control", "logs"]},
            "viewer": {"adapter": "token", "token": "viewer", "grant": ["read"]}
        }}))
        .unwrap();
        let get = tiny_http::Method::Get;
        let post = tiny_http::Method::Post;
        assert_eq!(route(&o, &auth, &get, "/v1/status", None).0, 401);
        let (_, status) = route(&o, &auth, &get, "/v1/status", Some("Bearer viewer"));
        let id = status["services"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["supervised"] == true && s["protected"] == false)
            .and_then(|s| s["id"].as_str())
            .unwrap()
            .replace('/', "%2F");
        assert_eq!(
            route(
                &o,
                &auth,
                &post,
                &format!("/v1/services/{id}/restart"),
                Some("Bearer viewer")
            )
            .0,
            403
        );
        let (code, body) = route(
            &o,
            &auth,
            &post,
            &format!("/v1/services/{id}/restart"),
            Some("Bearer ops"),
        );
        assert_eq!((code, body["ok"].as_bool()), (200, Some(true)), "{body}");
        let (code, logs) = route(
            &o,
            &auth,
            &get,
            &format!("/v1/services/{id}/logs?tail=5"),
            Some("Bearer ops"),
        );
        assert_eq!(code, 200, "{logs}");
        assert!(logs["lines"].as_array().is_some_and(|l| !l.is_empty()));
        assert_eq!(
            route(
                &o,
                &auth,
                &get,
                &format!("/v1/services/{id}/logs"),
                Some("Bearer viewer")
            )
            .0,
            403
        );
        let plain = id.replace("%2F", "/");
        assert_eq!(
            route(
                &o,
                &auth,
                &get,
                &format!("/v1/services/{plain}"),
                Some("Bearer ops")
            )
            .0,
            200
        );
        assert_eq!(
            route(
                &o,
                &auth,
                &get,
                &format!("/v1/services/{plain}/logs"),
                Some("Bearer ops")
            )
            .0,
            200
        );
        let (code, who) = route(&o, &auth, &get, "/v1/whoami", Some("Bearer ops"));
        assert_eq!(
            (code, who["permissions"].as_array().map(Vec::len)),
            (200, Some(3))
        );
    }

    #[test]
    fn layouts_by_view() {
        let layouts = Layouts::new(
            Box::new(oversight_application::MemoryLayoutStore::default()),
            false,
        );
        let auth = Auth::from(&json!({"credentials": {
            "editor": {"adapter": "token", "token": "e", "grant": ["read", "layout"]},
            "viewer": {"adapter": "token", "token": "v", "grant": ["read"]}
        }}))
        .unwrap();
        let (get, put) = (tiny_http::Method::Get, tiny_http::Method::Put);
        let body = br#"{"nodes":{"cloud/a":[1,2]}}"#;
        let (code, v) = layout_route(
            &layouts,
            &auth,
            &get,
            "/v1/layouts/layers",
            Some("Bearer v"),
            b"",
        );
        assert_eq!((code, &v["layout"]), (200, &Value::Null));
        assert_eq!(
            layout_route(
                &layouts,
                &auth,
                &put,
                "/v1/layouts/layers",
                Some("Bearer v"),
                body
            )
            .0,
            403
        );
        assert_eq!(
            layout_route(
                &layouts,
                &auth,
                &put,
                "/v1/layouts/layers",
                Some("Bearer e"),
                body
            )
            .0,
            200
        );
        let (_, v) = layout_route(
            &layouts,
            &auth,
            &get,
            "/v1/layouts/layers",
            Some("Bearer v"),
            b"",
        );
        assert_eq!(v["layout"]["nodes"]["cloud/a"][0], 1);
        assert_eq!(
            layout_route(
                &layouts,
                &auth,
                &put,
                "/v1/layouts/layers",
                Some("Bearer e"),
                b"{x"
            )
            .0,
            400
        );
        assert_eq!(
            layout_route(&layouts, &auth, &get, "/v1/layouts/layers", None, b"").0,
            401
        );
    }
}
