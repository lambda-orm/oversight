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
//! - `GET /v1/views`: the views (§6.8, `read`). `?view=NAME` in `/v1/status`, `/v1/stats` and `/v1/topology`: only what that view
//!   shows, by its layers. The layout of a view with a file is kept in it.
//!
//! - `GET /v1/definition`: the stage, its sources, where each signal is, the networks and the volumes (§4.9, `read`; the URL of a
//!   signal, `telemetry`).
//!
//! - `GET /v1/stages`: the stages the credential may read. Everything here is of the default one, and of another one under
//!   `/stages/{stage}` (`/stages/{stage}/v1/status`, `/stages/{stage}/mcp`; src/stages.rs).
//!
//! - `GET /v1/config/sources`, `GET|PUT /v1/config/sources/{name}`, `POST /v1/config/sources/{name}/test`: where the services run,
//!   read, saved in its file and tried (src/live.rs, `admin` in every stage).
//!
//! - `POST /mcp`: the same by MCP (src/mcp/, §11.5), unless `--mcp off`.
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

use oversight_application::{
    AppError, Caller, Change, Known, KnownFilter, Layouts, Look, Oversight, SourceAdmin, Views,
};
use serde_json::{Value, json};

use crate::auth::Auth;
use crate::live::{App, Live};
use crate::mcp::{self, Mode, supervision::Supervision};
use crate::stages;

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
    let mut mode = Mode::from_env();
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
            "--mcp" => match it.next() {
                Some(m) => mode = m.clone(),
                None => return super::usage("--mcp needs off, read or write"),
            },
            "--read-only" => read_only = true,
            other => return super::usage(&format!("unknown option {other}")),
        }
    }
    let mode = match Mode::parse(&mode) {
        Ok(m) => m,
        Err(e) => return super::usage(&e),
    };
    let store: Arc<dyn oversight_application::LayoutStore> = match (&layout, &state) {
        (Some(file), _) => Arc::new(oversight_application::FileLayoutStore::at(file)),
        (None, Some(dir)) => Arc::new(oversight_application::FileLayoutStore::new(dir)),
        (None, None) => Arc::new(oversight_application::MemoryLayoutStore::default()),
    };
    let live = match Live::open(&config, read_only, state.as_deref(), store) {
        Ok(live) => live,
        Err(errors) => return super::failed(&errors),
    };
    eprintln!(
        "oversight: {} on http://{listen}{}",
        config.display(),
        if read_only { " (read-only)" } else { "" }
    );
    listen_on(&listen, move |method, url, authorization, body| {
        let (stage, url) = stages::split(url);
        let path = url.split('?').next().unwrap_or(url);
        if path == "/v1/stages" {
            return if *method == tiny_http::Method::Get {
                live.stages().told(authorization)
            } else {
                (405, json!({ "error": "method not allowed" }))
            };
        }
        // whether the process answers isn't of a stage
        if stage.is_none() && path.starts_with("/health/") {
            return health_route(path, method);
        }
        let all = live.stages();
        let app = match all.get(stage.as_deref()) {
            Ok(app) => app,
            Err(answer) => return answer,
        };
        if is_mcp(url) && mode != Mode::Off {
            let server = Supervision {
                live: &live,
                app: &app,
                admin: all.admin(authorization),
                stages: all.told(authorization).1,
                writes: mode == Mode::Write && !read_only,
            };
            mcp::http(
                &server,
                &app.auth,
                Some("read"),
                method,
                authorization,
                body,
            )
        } else {
            answered(&live, &app, method, url, authorization, body)
        }
    })
}

/// The answer to a request of a stage, but the MCP's.
pub fn answered(
    live: &Live,
    app: &App,
    method: &tiny_http::Method,
    url: &str,
    authorization: Option<&str>,
    body: &[u8],
) -> (u16, Value) {
    if url.starts_with("/v1/layouts/") {
        layout_route(&app.layouts, &app.auth, method, url, authorization, body)
    } else if url.starts_with("/v1/config/") {
        let admin = live.stages().admin(authorization);
        config_route(live, app, admin, method, url, authorization, body)
    } else if url.split('?').next().is_some_and(|p| {
        p.strip_prefix("/v1/known-services")
            .is_some_and(|r| r.is_empty() || r.starts_with('/'))
    }) {
        known_route(live.known(), &app.auth, method, url, authorization)
    } else {
        let (o, views) = (&app.oversight, &app.views);
        route(o, views, &app.auth, method, url, authorization)
    }
}

/// Whether a request is for the MCP.
pub fn is_mcp(url: &str) -> bool {
    stages::split(url).1.split('?').next() == Some("/mcp")
}

/// What answers a request: (method, url, Authorization) → status and body.
pub type Handler =
    dyn Fn(&tiny_http::Method, &str, Option<&str>, &[u8]) -> (u16, Value) + Send + Sync;

/// The most a request's body may weigh (a layout, alone or in a message of MCP).
const MAX_BODY: usize = oversight_application::MAX_LAYOUT_BYTES + 4096;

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

/// `GET /health/live`, `GET /health/ready`.
pub fn health_route(path: &str, method: &tiny_http::Method) -> (u16, Value) {
    match path.trim_end_matches('/') {
        _ if *method != tiny_http::Method::Get => (405, json!({ "error": "only GET" })),
        "/health/live" => (200, json!({ "status": "live" })),
        "/health/ready" => (200, json!({ "status": "ready" })),
        _ => (404, json!({ "error": "not found" })),
    }
}

/// What a request gets: its status code and its JSON body.
fn route(
    oversight: &Oversight,
    views: &Views,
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
    let view = param(query, "view").map(decode).filter(|v| !v.is_empty());
    let role = param(query, "role").map(decode).filter(|v| !v.is_empty());
    let look = match Look::asked(view.as_deref(), role.as_deref()) {
        Ok(look) => look,
        Err(e) => return (code(&e), json!({ "error": e.to_string() })),
    };
    let result = match parts.as_slice() {
        ["v1", "whoami"] if get => Ok(whoami(&caller)),
        ["v1", "status"] if get => status(oversight, views, look, &caller),
        ["v1", "topology"] if get => topology(oversight, views, look, &caller),
        ["v1", "views"] if get => views.list(&caller).map(|v| json!({ "views": v })),
        ["v1", "definition"] if get => views.definition(&caller).and_then(|d| to_json(&d)),
        ["v1", "hosts"] if get => Ok(hosts(oversight, &caller)),
        ["v1", "stats"] if get => stats(oversight, views, look, &caller),
        ["v1", "services", id] if get => oversight.service(id, &caller).and_then(|s| match look {
            Some(look) => to_json(&views.service(look, s, &caller)?),
            None => to_json(&s),
        }),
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
            control(oversight, op, id, &caller, "http")
        }
        [
            "v1",
            "whoami" | "status" | "hosts" | "stats" | "topology" | "views" | "definition",
        ]
        | ["v1", "services", ..] => {
            return (405, json!({ "error": "method not allowed" }));
        }
        _ => return (404, json!({ "error": "not found" })),
    };
    match result {
        Ok(v) => (200, v),
        Err(e) => (code(&e), json!({ "error": e.to_string() })),
    }
}

/// What a credential may do and, if it sees only a part, by which roles.
pub fn whoami(caller: &Caller) -> Value {
    let mut told = json!({ "permissions": caller.permissions });
    if let Some(seen) = &caller.seen {
        told["roles"] = json!(seen.roles);
    }
    told
}

/// The hosts of every platform, and why some couldn't be read.
pub fn hosts(oversight: &Oversight, caller: &Caller) -> Value {
    let (hosts, errors) = oversight.hosts(caller);
    json!({
        "hosts": hosts.into_iter().map(|(p, h)| json!({ "platform": p, "host": h })).collect::<Vec<_>>(),
        "platformErrors": errors,
    })
}

/// The status, of everything or of what a view shows.
pub fn status(
    oversight: &Oversight,
    views: &Views,
    look: Option<Look>,
    caller: &Caller,
) -> Result<Value, AppError> {
    let status = oversight.status(caller);
    match look {
        Some(look) => to_json(&views.status(look, status, caller)?),
        None => to_json(&status),
    }
}

/// The topology, of everything or of what a view shows.
pub fn topology(
    oversight: &Oversight,
    views: &Views,
    look: Option<Look>,
    caller: &Caller,
) -> Result<Value, AppError> {
    let topology = oversight.topology(caller)?;
    match look {
        Some(look) => to_json(&views.topology(look, topology, caller)?),
        None => to_json(&topology),
    }
}

/// What every service uses now, and why some couldn't be read.
pub fn stats(
    oversight: &Oversight,
    views: &Views,
    look: Option<Look>,
    caller: &Caller,
) -> Result<Value, AppError> {
    oversight
        .all_stats(caller)
        .and_then(|all| match look {
            Some(look) => views.stats(look, all, caller),
            None => Ok(all),
        })
        .map(|(stats, errors)| json!({ "services": stats, "errors": errors }))
}

/// Starts, stops or restarts a service, audited.
pub fn control(
    oversight: &Oversight,
    op: &str,
    id: &str,
    caller: &Caller,
    via: &str,
) -> Result<Value, AppError> {
    let done = match op {
        "start" => oversight.start(id, caller),
        "stop" => oversight.stop(id, caller),
        _ => oversight.restart(id, caller),
    };
    audit(op, id, caller, via, &done);
    done.map(|()| json!({ "ok": true, "action": op, "service": id }))
}

/// One line of the audit trail: what was done, on what, with which permissions, by which way and how it ended.
pub fn audit<T>(op: &str, id: &str, caller: &Caller, via: &str, done: &Result<T, AppError>) {
    let permissions: Vec<&str> = caller.permissions.iter().map(String::as_str).collect();
    let end = done
        .as_ref()
        .map_or_else(ToString::to_string, |_| "ok".into());
    // what a request brings can't break the line
    eprintln!(
        "oversight: audit {op} {} by [{}] over {via}: {}",
        id.escape_debug(),
        permissions.join(","),
        end.escape_debug()
    );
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

/// `GET /v1/config/sources`, `GET|PUT /v1/config/sources/{name}` and `POST /v1/config/sources/{name}/test`: where the services run,
/// read, saved and tried (`admin` in every stage).
/// The known services: a page of them, or one with what is written for it in the scenario.
fn known_route(
    known: &Known,
    auth: &Auth,
    method: &tiny_http::Method,
    url: &str,
    authorization: Option<&str>,
) -> (u16, Value) {
    if *method != tiny_http::Method::Get {
        return (405, json!({ "error": "only GET" }));
    }
    let caller = match auth.caller(authorization) {
        Ok(c) => c,
        Err(r) => return (r.0, json!({ "error": r.1 })),
    };
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let asked = |name: &str| param(query, name).map(plain).filter(|v| !v.is_empty());
    let number = |name: &str| {
        asked(name)
            .map(|v| {
                v.parse::<usize>()
                    .map_err(|_| AppError::Invalid(format!("`{name}` isn't a number")))
            })
            .transpose()
    };
    let name = path
        .trim_start_matches("/v1/known-services")
        .trim_matches('/');
    let result = if name.is_empty() {
        number("offset").and_then(|offset| {
            let filter = KnownFilter {
                text: asked("q"),
                category: asked("category"),
                offset: offset.unwrap_or(0),
                limit: number("limit")?,
            };
            known.list(&filter, &caller).and_then(|p| to_json(&p))
        })
    } else {
        known.get(&decode(name), asked("as").as_deref(), &caller)
    };
    match result {
        Ok(v) => (200, v),
        Err(e) => (code(&e), json!({ "error": e.to_string() })),
    }
}

/// A value of a query: as a form writes it, a `+` is a space.
fn plain(value: &str) -> String {
    decode(&value.replace('+', " "))
}

fn config_route(
    live: &Live,
    app: &App,
    admin: bool,
    method: &tiny_http::Method,
    url: &str,
    authorization: Option<&str>,
    body: &[u8],
) -> (u16, Value) {
    use tiny_http::Method::{Delete, Get, Post, Put};
    let caller = match app.auth.caller(authorization) {
        Ok(c) => c,
        Err(r) => return (r.0, json!({ "error": r.1 })),
    };
    let who = SourceAdmin {
        caller: &caller,
        everywhere: admin,
    };
    let source = || {
        serde_json::from_slice::<Value>(body)
            .map_err(|e| AppError::Invalid(format!("the source isn't JSON: {e}")))
    };
    let path = url.split('?').next().unwrap_or(url);
    let parts: Vec<String> = path
        .trim_matches('/')
        .split('/')
        .skip(2)
        .map(decode)
        .collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let sent = || {
        serde_json::from_slice::<Value>(body)
            .map_err(|e| AppError::Invalid(format!("what is sent isn't JSON: {e}")))
    };
    let query = url.split_once('?').map_or("", |(_, q)| q);
    let result = match (parts.as_slice(), method) {
        (["definition"], Get) => live.definitions().list(&who),
        // from the form of a thing to its YAML, and back: nothing is saved
        (["yaml"], Post) => sent().and_then(|s| oversight_application::converted(&s)),
        (["definition", section, name], Get) => live.definitions().get(section, name, &who),
        (["definition", section, name], Put) => sent()
            .and_then(|s| change(&s))
            .and_then(|c| live.define((section, name), &c, &who, "http")),
        (["definition", section, name], Delete) => {
            let file = param(query, "file").map(plain);
            live.undefine((section, name), file.as_deref(), &who, "http")
        }
        (["definition"] | ["definition", _, _] | ["yaml"], _) => {
            return (405, json!({ "error": "method not allowed" }));
        }
        (["sources"], Get) => live.sources().list(&app.sources, &who),
        (["sources", name], Get) => live.sources().get(&app.sources, name, &who),
        (["sources", name], Put) => source().and_then(|s| live.save(app, name, &s, &who, "http")),
        (["sources", name, "test"], Post) => source().and_then(|s| live.test(app, name, &s, &who)),
        (["sources"] | ["sources", _] | ["sources", _, "test"], _) => {
            return (405, json!({ "error": "method not allowed" }));
        }
        _ => return (404, json!({ "error": "not found" })),
    };
    match result {
        Ok(v) => (200, v),
        Err(e) => (code(&e), json!({ "error": e.to_string() })),
    }
}

/// What is asked to be written of a thing: its `value` or its `yaml` and, if it is told, in which file and what it had.
pub fn change(sent: &Value) -> Result<Change, AppError> {
    let text = |key: &str| sent.get(key).and_then(Value::as_str).map(str::to_owned);
    Ok(Change {
        value: oversight_application::asked_value(sent)?,
        file: text("file"),
        revision: text("revision"),
    })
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
    let header = |name: &'static str| {
        let mut all = request.headers().iter();
        all.find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str().to_owned())
    };
    let authorization = header("Authorization");
    let is_mcp = is_mcp(request.url());
    let (origin, host, forwarded) = (header("Origin"), header("Host"), header("X-Forwarded-Host"));
    let foreign =
        is_mcp && !mcp::same_origin(origin.as_deref(), [host.as_deref(), forwarded.as_deref()]);
    let mut input = Vec::new();
    let read = request
        .as_reader()
        .take(MAX_BODY as u64 + 1)
        .read_to_end(&mut input);
    let (code, body) = match read {
        Err(e) => (400, json!({ "error": format!("body: {e}") })),
        Ok(_) if input.len() > MAX_BODY => (413, json!({ "error": "body too large" })),
        Ok(_) if foreign => (403, json!({ "error": "a page of another origin" })),
        Ok(_) => handler(
            request.method(),
            request.url(),
            authorization.as_deref(),
            &input,
        ),
    };
    // null: an answer without a body (202)
    let text = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let mut response = tiny_http::Response::from_string(text).with_status_code(code);
    let allow = (is_mcp && code == 405).then_some(("Allow", "POST"));
    for (k, v) in [
        ("Content-Type", "application/json"),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
    ]
    .into_iter()
    .chain(allow)
    {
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

    fn plant(read_only: bool) -> (Oversight, Views) {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plant/scenario-plant.yaml");
        let store = Box::new(oversight_application::MemoryStateStore::default());
        let built = crate::assemble(&path, None, read_only, store).ok().unwrap();
        let (oversight, views) = (built.oversight, built.views);
        (oversight, views)
    }

    #[test]
    fn the_known_services_are_told() {
        let known = Known::new(Box::new(oversight_known::Embedded::open().unwrap()));
        let auth = Auth::from(&Value::Null).unwrap();
        let get = |url| known_route(&known, &auth, &tiny_http::Method::Get, url, None);
        let (status, page) = get("/v1/known-services?q=time+series&limit=2");
        assert_eq!(
            (status, page["services"].as_array().unwrap().len()),
            (200, 2)
        );
        assert!(page["total"].as_u64().unwrap() > 2);
        let (status, one) = get("/v1/known-services/redis?as=sessions");
        assert_eq!(
            (status, &one["definition"]["name"]),
            (200, &json!("sessions"))
        );
        assert_eq!(get("/v1/known-services/nope").0, 404);
        assert_eq!(get("/v1/known-services?limit=x").0, 400);
        let post = tiny_http::Method::Post;
        assert_eq!(
            known_route(&known, &auth, &post, "/v1/known-services", None).0,
            405
        );
    }

    #[test]
    fn answers_health_status_and_refuses_the_rest() {
        let (o, v) = plant(true);
        let open = Auth::from(&Value::Null).unwrap();
        let get = tiny_http::Method::Get;
        assert_eq!(route(&o, &v, &open, &get, "/health/live", None).0, 200);
        let (code, body) = route(&o, &v, &open, &get, "/v1/status", None);
        assert_eq!(code, 200);
        assert_eq!(body["site"], "plant");
        assert!(body["services"].as_array().is_some_and(|s| !s.is_empty()));
        assert_eq!(
            route(&o, &v, &open, &tiny_http::Method::Post, "/v1/status", None).0,
            405
        );
        assert_eq!(route(&o, &v, &open, &get, "/v1/nope", None).0, 404);
        assert_eq!(route(&o, &v, &open, &get, "/elsewhere", None).0, 404);
    }

    #[test]
    fn control_needs_its_permission() {
        let (o, v) = plant(false);
        let auth = Auth::from(&json!({"credentials": {
            "ops": {"adapter": "token", "token": "ops", "grant": ["read", "control", "logs"]},
            "viewer": {"adapter": "token", "token": "viewer", "grant": ["read"]}
        }}))
        .unwrap();
        let get = tiny_http::Method::Get;
        let post = tiny_http::Method::Post;
        assert_eq!(route(&o, &v, &auth, &get, "/v1/status", None).0, 401);
        let (_, status) = route(&o, &v, &auth, &get, "/v1/status", Some("Bearer viewer"));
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
                &v,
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
            &v,
            &auth,
            &post,
            &format!("/v1/services/{id}/restart"),
            Some("Bearer ops"),
        );
        assert_eq!((code, body["ok"].as_bool()), (200, Some(true)), "{body}");
        let (code, logs) = route(
            &o,
            &v,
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
                &v,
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
                &v,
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
                &v,
                &auth,
                &get,
                &format!("/v1/services/{plain}/logs"),
                Some("Bearer ops")
            )
            .0,
            200
        );
        let (code, who) = route(&o, &v, &auth, &get, "/v1/whoami", Some("Bearer ops"));
        assert_eq!(
            (code, who["permissions"].as_array().map(Vec::len)),
            (200, Some(3))
        );
    }

    #[test]
    fn views_filter_and_group() {
        let file =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/definition/oversight.yaml");
        let store = Box::new(oversight_application::MemoryStateStore::default());
        let built = crate::assemble(&file, None, true, store).ok().unwrap();
        let (o, v) = (built.oversight, built.views);
        let open = Auth::from(&Value::Null).unwrap();
        let get = |url: &str| route(&o, &v, &open, &tiny_http::Method::Get, url, None);
        let (code, views) = get("/v1/views");
        assert_eq!(code, 200);
        assert_eq!(views["views"][0]["name"], "default");
        assert_eq!(views["views"][0]["default"], true);
        assert_eq!(views["views"][1]["default"], false);
        let ids = |v: &Value, of: &str, key: &str| -> Vec<String> {
            let all = v[of].as_array().unwrap().iter();
            all.map(|x| x[key].as_str().unwrap().to_owned()).collect()
        };
        let (_, all) = get("/v1/topology");
        let (_, by_default) = get("/v1/topology?view=default");
        assert_eq!(by_default["nodes"], all["nodes"]);
        assert_eq!(
            ids(&by_default, "layers", "id"),
            ["front", "back", "data", "telemetry"]
        );
        let (_, sales) = get("/v1/topology?view=sales");
        assert_eq!(
            ids(&sales, "nodes", "id"),
            ["main/database", "main/orders", "main/web"]
        );
        assert_eq!(ids(&sales, "layers", "id"), ["people", "orders"]);
        assert_eq!(sales["relations"].as_array().map(Vec::len), Some(2));
        let (_, status) = get("/v1/status?view=sales");
        assert_eq!(
            ids(&status, "services", "layer"),
            ["people", "orders", "orders"]
        );
        let (_, stats) = get("/v1/stats?view=sales");
        let known = |o: &Value| o.as_object().unwrap().len();
        assert!(known(&stats["services"]) + known(&stats["errors"]) <= 3);
        assert_eq!(get("/v1/status?view=nope").0, 404);
        let (code, d) = get("/v1/definition");
        assert_eq!(code, 200);
        assert_eq!(
            (
                &d["stage"],
                &d["sources"][0]["name"],
                &d["sources"][0]["adapter"]
            ),
            (&json!("default"), &json!("local"), &json!("fake"))
        );
        assert_eq!(
            ids(&d, "observability", "signal"),
            ["logs", "metrics", "traces", "ui"]
        );
        assert_eq!(d["observability"][1]["name"], "victoriametrics");
        // it isn't a caller of the telemetry
        assert_eq!(d["observability"][1]["url"], Value::Null);
        // what `default` was called
        assert_eq!(get("/v1/topology?view=layers").0, 200);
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
