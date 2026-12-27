//! The MCP (Model Context Protocol) of oversight: `POST /mcp` of `serve` (supervision.rs) and of `ops serve`
//! (telemetry.rs), docs/OVERSIGHT.md §11.5. Another transport of the same use cases: each tool checks the permissions
//! the HTTP API asks for, with the same credentials.
//!
//! Streamable HTTP, stateless: a JSON-RPC 2.0 message in, its answer in JSON (no session, no stream; a notification is
//! 202). What a server offers is data (`Tool`, `Resource`, the prompt files); this module speaks the protocol.
mod args;
mod prompts;
pub mod supervision;
pub mod telemetry;

use std::collections::BTreeSet;

use oversight_application::{AppError, AppResult, Caller};
use serde_json::{Value, json};

use crate::auth::Auth;
use crate::serve::{audit, code};
pub use args::Args;
use prompts::Prompt;

const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The most messages of one batch (2025-03-26).
const MAX_BATCH: usize = 50;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const RESOURCE_NOT_FOUND: i64 = -32002;

/// What `/mcp` offers (`--mcp`, `OVERSIGHT_MCP`), whatever the credential may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// No `/mcp`.
    Off,
    /// Only the tools that read.
    Read,
    /// Every tool the credential may use.
    Write,
}

impl Mode {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "off" => Ok(Self::Off),
            "read" => Ok(Self::Read),
            "write" | "" => Ok(Self::Write),
            other => Err(format!("--mcp `{other}`: off, read or write")),
        }
    }

    pub fn from_env() -> String {
        std::env::var("OVERSIGHT_MCP").unwrap_or_default()
    }
}

/// What a tool does to the world, for the client's hints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Reads,
    /// Changes something, with nothing lost.
    Changes,
    /// Interrupts a service or loses what was kept.
    Destroys,
}

pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// What the caller needs to see it and to call it (none: any credential).
    pub permission: Option<&'static str>,
    pub effect: Effect,
    /// The JSON Schema of each argument.
    pub properties: Value,
    pub required: &'static [&'static str],
    /// The JSON Schema of each field of the answer.
    pub output: Value,
    /// A call, as a sample.
    pub example: Value,
}

/// Something to read by its URI: it is the answer of a tool.
pub struct Resource {
    /// A URI, or a template when it has `{…}`.
    pub uri: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub mime: &'static str,
    /// The tool that answers it: it is offered to whoever has the tool.
    pub tool: &'static str,
}

/// What each of the two processes offers.
pub trait Server {
    fn name(&self) -> &'static str;
    fn instructions(&self) -> &'static str;
    fn guide(&self) -> &'static str;
    /// Whether the tools that change something are offered.
    fn writes(&self) -> bool;
    fn tools(&self) -> Vec<Tool>;
    fn call(&self, tool: &str, args: &Args, caller: &Caller) -> AppResult<Value>;
    fn resources(&self) -> Vec<Resource>;
    /// The tool and the arguments that answer a URI.
    fn locate(&self, uri: &str) -> Option<(&'static str, Value)>;
    fn prompts(&self) -> &'static [(&'static str, &'static str)];
    /// The ids of the services, so that no prompt makes an agent guess one.
    fn services(&self) -> Vec<String>;
}

/// The page of the guide, in both servers.
fn guide_output() -> Value {
    json!({ "guide": { "type": "string", "description": "The guide, in Markdown" } })
}

fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn integer(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

fn flag(description: &str) -> Value {
    json!({ "type": "boolean", "description": description })
}

fn list(description: &str, items: &str) -> Value {
    json!({ "type": "array", "items": { "type": items }, "description": description })
}

fn map(description: &str) -> Value {
    json!({ "type": "object", "description": description })
}

fn service_arg() -> Value {
    text("The id of the service, `site/name`; its bare name is enough when no other has it")
}

/// Answers a request to `/mcp`: its status and its body (null: none).
pub fn http(
    server: &dyn Server,
    auth: &Auth,
    needs: Option<&str>,
    method: &tiny_http::Method,
    authorization: Option<&str>,
    body: &[u8],
) -> (u16, Value) {
    if *method != tiny_http::Method::Post {
        // stateless: no stream to open (GET), no session to end (DELETE)
        return (
            405,
            json!({ "error": "/mcp is stateless: POST a JSON-RPC message" }),
        );
    }
    let caller = match auth.caller(authorization) {
        Ok(c) => c,
        Err(r) => return (r.0, json!({ "error": r.1 })),
    };
    if let Some(p) = needs.filter(|p| !caller.may(p)) {
        return (
            403,
            json!({ "error": format!("this credential has no permission `{p}`") }),
        );
    }
    let message: Value = match serde_json::from_slice(body) {
        Ok(m) => m,
        Err(e) => {
            let answer = failure(&Value::Null, PARSE_ERROR, &format!("not JSON: {e}"));
            return (400, answer);
        }
    };
    let one = |m: &Value| handle(server, &caller, m);
    match message {
        Value::Array(batch) if batch.is_empty() || batch.len() > MAX_BATCH => {
            let why = format!("a batch has 1 to {MAX_BATCH} messages");
            (400, failure(&Value::Null, INVALID_REQUEST, &why))
        }
        Value::Array(batch) => match batch.iter().filter_map(one).collect::<Vec<_>>() {
            answers if answers.is_empty() => (202, Value::Null),
            answers => (200, Value::Array(answers)),
        },
        message => one(&message).map_or((202, Value::Null), |answer| (200, answer)),
    }
}

/// One JSON-RPC message: its answer, or none for a notification or a response.
pub fn handle(server: &dyn Server, caller: &Caller, message: &Value) -> Option<Value> {
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // a response of the client is taken and let go; anything else isn't a message
        let response = message.get("result").is_some() || message.get("error").is_some();
        return (!response)
            .then(|| failure(&Value::Null, INVALID_REQUEST, "not a JSON-RPC message"));
    };
    let id = message.get("id")?;
    let params = message.get("params").unwrap_or(&Value::Null);
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let tools = || offered(server, caller);
    let result = match method {
        "initialize" => Ok(initialize(server, params)),
        "ping" | "logging/setLevel" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools().iter().map(described).collect::<Vec<_>>() })),
        "tools/call" => call(server, caller, name, params.get("arguments")),
        "resources/list" => Ok(json!({ "resources": resources(server, &tools(), false) })),
        "resources/templates/list" => {
            Ok(json!({ "resourceTemplates": resources(server, &tools(), true) }))
        }
        "resources/read" => read(server, caller, params),
        "prompts/list" => {
            let listed: Vec<Value> = Prompt::all(server.prompts())
                .iter()
                .filter(|p| p.lacking(&tools()).is_empty())
                .map(Prompt::described)
                .collect();
            Ok(json!({ "prompts": listed }))
        }
        "prompts/get" => prompts::get(
            server,
            &tools(),
            caller,
            name,
            params.get("arguments").unwrap_or(&Value::Null),
        )
        .map_err(|e| (INVALID_PARAMS, e)),
        other => Err((METHOD_NOT_FOUND, format!("no method `{other}`"))),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, why)) => failure(id, code, &why),
    })
}

fn failure(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn initialize(server: &dyn Server, params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked
        .filter(|v| PROTOCOL_VERSIONS.contains(v))
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {
            "tools": { "listChanged": false },
            "resources": { "listChanged": false },
            "prompts": { "listChanged": false }
        },
        "serverInfo": { "name": server.name(), "version": env!("CARGO_PKG_VERSION") },
        "instructions": server.instructions()
    })
}

/// The tools this caller may use here.
fn offered(server: &dyn Server, caller: &Caller) -> Vec<Tool> {
    let mut tools = server.tools();
    tools.retain(|t| {
        t.permission.is_none_or(|p| caller.may(p)) && (t.effect == Effect::Reads || server.writes())
    });
    // the samples name services: only ones it knows of
    if caller.seen.is_some() {
        let mine = seen(server, caller);
        let sample = mine.first().map_or("site/name", String::as_str);
        let hidden: BTreeSet<String> = server.services().into_iter().collect();
        for t in &mut tools {
            for given in t
                .example
                .as_object_mut()
                .into_iter()
                .flat_map(|o| o.values_mut())
            {
                let named = match given {
                    Value::Array(items) => items.first_mut(),
                    other => Some(other),
                };
                let named = named.filter(|v| v.as_str().is_some_and(|v| hidden.contains(v)));
                if let Some(v) = named {
                    *v = sample.into();
                }
            }
        }
    }
    tools
}

/// The services this caller may know of.
fn seen(server: &dyn Server, caller: &Caller) -> Vec<String> {
    let mut all = server.services();
    all.retain(|id| caller.sees(id));
    all
}

fn described(t: &Tool) -> Value {
    json!({
        "name": t.name,
        "title": t.title,
        "description": t.description,
        "inputSchema": {
            "type": "object",
            "properties": t.properties,
            "required": t.required,
            "additionalProperties": false,
            "examples": [t.example]
        },
        "outputSchema": { "type": "object", "properties": t.output },
        "annotations": {
            "title": t.title,
            "readOnlyHint": t.effect == Effect::Reads,
            "destructiveHint": t.effect == Effect::Destroys,
            "idempotentHint": t.effect != Effect::Destroys,
            "openWorldHint": false
        }
    })
}

type Rpc = Result<Value, (i64, String)>;

/// `tools/call`: what the tool refuses is its answer (`isError`), so that the agent reads why.
fn call(server: &dyn Server, caller: &Caller, name: &str, arguments: Option<&Value>) -> Rpc {
    let empty = json!({});
    let given = arguments.filter(|a| !a.is_null()).unwrap_or(&empty);
    Ok(match run(server, caller, name, given)? {
        Ok(value) => json!({
            "content": [{ "type": "text", "text": value.to_string() }],
            "structuredContent": value,
            "isError": false
        }),
        Err(e) => json!({
            "content": [{ "type": "text", "text": e.to_string() }],
            "isError": true,
            "_meta": { "status": code(&e) }
        }),
    })
}

/// Runs a tool after every check: it exists, this process offers it, the caller may, its arguments are right.
fn run(
    server: &dyn Server,
    caller: &Caller,
    name: &str,
    given: &Value,
) -> Result<AppResult<Value>, (i64, String)> {
    let Some(tool) = server.tools().into_iter().find(|t| t.name == name) else {
        return Err((INVALID_PARAMS, format!("no tool `{name}`")));
    };
    let refusal = if tool.effect != Effect::Reads && !server.writes() {
        Some("this oversight changes nothing over MCP (--read-only or --mcp read)".to_owned())
    } else {
        let lacking = tool.permission.filter(|p| !caller.may(p));
        lacking.map(|p| format!("permission `{p}`"))
    };
    if let Some(why) = refusal {
        let refused = Err(AppError::Forbidden(format!("{name}: {why}")));
        if tool.effect != Effect::Reads {
            // who tries what it may not is in the audit too, as over HTTP
            let on = given.get("service").or_else(|| given.get("view"));
            let on = on.and_then(Value::as_str).unwrap_or_default();
            audit(name, on, caller, "mcp", &refused);
        }
        return Ok(refused.map(|()| Value::Null));
    }
    Ok(Args::checked(&tool, given).and_then(|args| server.call(name, &args, caller)))
}

fn resources(server: &dyn Server, tools: &[Tool], templates: bool) -> Vec<Value> {
    server
        .resources()
        .iter()
        .filter(|r| r.uri.contains('{') == templates)
        .filter(|r| tools.iter().any(|t| t.name == r.tool))
        .map(|r| {
            let key = if templates { "uriTemplate" } else { "uri" };
            json!({ key: r.uri, "name": r.name, "description": r.description, "mimeType": r.mime })
        })
        .collect()
}

fn read(server: &dyn Server, caller: &Caller, params: &Value) -> Rpc {
    let uri = params
        .get("uri")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let unknown = |why: String| (RESOURCE_NOT_FOUND, why);
    let (tool, args) = server
        .locate(uri)
        .ok_or_else(|| unknown(format!("no resource `{uri}`")))?;
    let value = run(server, caller, tool, &args)?.map_err(|e| match e {
        AppError::NotFound(_) => unknown(e.to_string()),
        e => (INVALID_PARAMS, e.to_string()),
    })?;
    // the guide is a text; the rest, JSON
    let (mime, text) = match value.get("guide").and_then(Value::as_str) {
        Some(guide) => ("text/markdown", guide.to_owned()),
        None => ("application/json", value.to_string()),
    };
    Ok(json!({ "contents": [{ "uri": uri, "mimeType": mime, "text": text }] }))
}

/// Whether a page may call `/mcp`, as MCP asks of a server over HTTP: a request with an `Origin` comes from a browser,
/// and only one of the same origin is answered. `hosts`: `Host` and `X-Forwarded-Host`.
pub fn same_origin(origin: Option<&str>, hosts: [Option<&str>; 2]) -> bool {
    let Some(origin) = origin else {
        return true;
    };
    let authority = origin.split_once("://").map(|(_, a)| a);
    authority.is_some_and(|a| {
        hosts
            .into_iter()
            .flatten()
            .any(|h| h.eq_ignore_ascii_case(a))
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn rpc(server: &dyn Server, caller: &Caller, method: &str, params: Value) -> Value {
        let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        handle(server, caller, &message).unwrap()
    }

    pub fn names(answer: &Value, list: &str) -> Vec<String> {
        answer["result"][list]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].as_str().unwrap().to_owned())
            .collect()
    }

    pub fn tool(server: &dyn Server, caller: &Caller, name: &str, args: Value) -> Value {
        rpc(
            server,
            caller,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        )["result"]
            .clone()
    }

    /// What every server has to keep: names, samples that fit, resources and prompts over tools that exist.
    pub fn check_server(server: &dyn Server) {
        let tools = server.tools();
        let mut seen = std::collections::BTreeSet::new();
        for t in &tools {
            assert!(seen.insert(t.name), "{} twice", t.name);
            assert!(
                Args::checked(t, &t.example).is_ok(),
                "{}: its example doesn't fit",
                t.name
            );
            for r in t.required {
                assert!(t.properties.get(r).is_some(), "{}: {r}", t.name);
            }
            assert!(t.output.is_object(), "{}: output", t.name);
        }
        for r in server.resources() {
            assert!(seen.contains(r.tool), "{}: no tool {}", r.uri, r.tool);
            let sample = r.uri.replace(['{', '}'], "");
            let (tool, args) = server.locate(&sample).unwrap_or_else(|| panic!("{sample}"));
            assert_eq!(tool, r.tool, "{sample}");
            let tool = tools.iter().find(|t| t.name == tool).unwrap();
            assert!(Args::checked(tool, &args).is_ok(), "{sample}: {args}");
        }
        let prompts = Prompt::all(server.prompts());
        assert_eq!(
            prompts.len(),
            server.prompts().len(),
            "a prompt isn't right"
        );
        for p in &prompts {
            assert!(p.lacking(&tools).is_empty(), "{}: unknown tool", p.name);
            let full = p.sample();
            for args in [
                full.clone(),
                json!({ "service": "s/x", "goal": "g", "services": "a,b" }),
            ] {
                let got = prompts::get(server, &tools, &Caller::local(), p.name, &args).unwrap();
                let text = got["messages"][0]["content"]["text"].as_str().unwrap();
                assert!(!text.contains("{{") && !text.is_empty(), "{}", p.name);
            }
            // the tools a prompt names between backquotes are the ones of a server
            for word in p.body.split('`').skip(1).step_by(2) {
                let is_name =
                    word.contains('_') && word.chars().all(|c| c.is_ascii_lowercase() || c == '_');
                assert!(!is_name || known(word), "{}: `{word}`", p.name);
            }
        }
        for word in server.guide().split('`').skip(1).step_by(2) {
            let is_name =
                word.contains('_') && word.chars().all(|c| c.is_ascii_lowercase() || c == '_');
            assert!(!is_name || known(word), "guide: `{word}`");
        }
    }

    fn known(tool: &str) -> bool {
        supervision::NAMES.contains(&tool) || telemetry::NAMES.contains(&tool)
    }

    #[test]
    fn origins() {
        let host = [Some("ops.example:9480"), None];
        assert!(same_origin(None, host));
        assert!(same_origin(Some("http://ops.example:9480"), host));
        assert!(same_origin(
            Some("https://p.example"),
            [Some("in:1"), Some("p.example")]
        ));
        assert!(!same_origin(Some("https://evil.example"), host));
        assert!(!same_origin(Some("null"), host));
    }

    #[test]
    fn modes() {
        assert_eq!(Mode::parse(""), Ok(Mode::Write));
        assert_eq!(Mode::parse("read"), Ok(Mode::Read));
        assert_eq!(Mode::parse("off"), Ok(Mode::Off));
        assert!(Mode::parse("yes").is_err());
    }
}
