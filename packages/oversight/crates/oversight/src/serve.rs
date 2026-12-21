//! `oversight serve`: the read-only HTTP API (docs/OVERSIGHT.md §11), the start
//! of stage A2 — enough for the image and the IDE to have something to read.
//!
//! - `GET /health/live`: the process answers.
//! - `GET /health/ready`: the scenario is loaded (this server only starts then).
//! - `GET /v1/status`: the status of the catalog (§5.2, §6.7), with the
//!   capabilities of a remote caller that may only `read` — HTTP never grants
//!   control until A2 brings `auth`.
//!
//! No async runtime (§13): one thread answers, requests are short. It listens
//! on loopback by default; publishing it is the environment's gateway's job
//! (§11.3). SIGTERM/SIGINT stop it between requests.
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use oversight_application::{Caller, Oversight};

const DEFAULT_LISTEN: &str = "127.0.0.1:9480";

pub fn run(args: &[String]) -> ExitCode {
    let mut config = super::default_config();
    let mut listen =
        std::env::var("OVERSIGHT_LISTEN").unwrap_or_else(|_| DEFAULT_LISTEN.to_owned());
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
    let Some(oversight) = super::build(&config) else {
        return ExitCode::FAILURE;
    };
    let server = match tiny_http::Server::http(&listen) {
        Ok(s) => s,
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
    eprintln!("oversight: {} on http://{listen}", config.display());
    while !stop.load(Ordering::Relaxed) {
        match server.recv_timeout(Duration::from_millis(500)) {
            Ok(Some(request)) => answer(&oversight, request),
            Ok(None) => {}
            Err(e) => eprintln!("oversight: {e}"),
        }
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
fn route(oversight: &Oversight, method: &tiny_http::Method, url: &str) -> (u16, serde_json::Value) {
    let path = url.split('?').next().unwrap_or_default();
    let known = matches!(path, "/health/live" | "/health/ready" | "/v1/status");
    if !known {
        return (404, serde_json::json!({ "error": "not found" }));
    }
    if *method != tiny_http::Method::Get {
        return (405, serde_json::json!({ "error": "only GET" }));
    }
    match path {
        "/health/live" => (200, serde_json::json!({ "status": "live" })),
        "/health/ready" => (200, serde_json::json!({ "status": "ready" })),
        _ => match serde_json::to_value(oversight.status(&Caller::remote(&["read"]))) {
            Ok(v) => (200, v),
            Err(e) => (500, serde_json::json!({ "error": e.to_string() })),
        },
    }
}

fn answer(oversight: &Oversight, request: tiny_http::Request) {
    let (code, body) = route(oversight, request.method(), request.url());
    let mut response = tiny_http::Response::from_string(body.to_string()).with_status_code(code);
    for (name, value) in [
        ("Content-Type", "application/json"),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
    ] {
        if let Ok(h) = tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()) {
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

    /// The plant example: one site on the fake platform.
    fn plant() -> Oversight {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plant/scenario-plant.yaml");
        super::super::build(&file).unwrap()
    }

    #[test]
    fn answers_health_status_and_refuses_the_rest() {
        let o = plant();
        let get = tiny_http::Method::Get;
        assert_eq!(route(&o, &get, "/health/live").0, 200);
        assert_eq!(route(&o, &get, "/health/ready").0, 200);
        let (code, status) = route(&o, &get, "/v1/status?x=1");
        assert_eq!(code, 200);
        assert_eq!(status["site"], "plant");
        let services = status["services"].as_array().unwrap();
        assert!(!services.is_empty());
        // read only: no control from HTTP
        for s in services {
            let caps = s["capabilities"].to_string();
            assert!(!caps.contains("start") && !caps.contains("scale"), "{caps}");
        }
        assert_eq!(route(&o, &tiny_http::Method::Post, "/v1/status").0, 405);
        assert_eq!(route(&o, &get, "/v1/nodes").0, 404);
    }
}
