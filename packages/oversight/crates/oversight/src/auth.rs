//! Credentials → permissions (docs/OVERSIGHT.md §11.2). oversight
//! authenticates nobody: it verifies the credential a request carries and
//! translates it into permissions.
//!
//! - `token`: a fixed bearer token (a peer, a script) with its `grant`.
//! - `jwt`: a portal's token, verified with its issuer's JWKS (kept in memory,
//!   refreshed; a JWKS that is down doesn't invalidate the keys already
//!   known). Its claims give the permissions: every rule of `permissions`
//!   whose `when` matches adds its `grant` (`when: { claim: value }` matches
//!   a claim equal to the value or a list that contains it), plus `grant` for
//!   any valid token. `jwksHost: issuer` asks the JWKS as the issuer's public
//!   origin (`Host`, `X-Forwarded-Host`, `X-Forwarded-Proto` from `issuer`), for
//!   an issuer reached on an internal address that only answers for its own
//!   origin; any other value is the `Host` to send.
//! - `none`: what a request with no credential may do.
//!
//! A credential that doesn't verify is 401; when it can't be verified (no
//! JWKS) the request is refused too: it fails closed. `access` is never
//! granted over HTTP. A credential, or a rule of it, may have `roles` (`view.role`, §6.8): then it sees only what they see, and
//! nothing at all if that can't be known. With no `auth.credentials` at all, HTTP may only read
//! (the A0 behaviour).
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{DecodingKey, Validation, decode, decode_header};
use oversight_application::{AppResult, Caller, Views};
use serde_json::{Map, Value};

/// Keys are fetched again after this long, or when a token names a key that
/// isn't known (at most once a minute).
const JWKS_REFRESH: Duration = Duration::from_secs(600);
const JWKS_RETRY: Duration = Duration::from_secs(60);

/// Who knows what the roles of a credential see.
pub trait Roles: Send + Sync {
    fn limit(&self, caller: Caller, roles: &[String]) -> AppResult<Caller>;
}

impl Roles for Views {
    fn limit(&self, caller: Caller, roles: &[String]) -> AppResult<Caller> {
        Self::limit(self, caller, roles)
    }
}

pub struct Auth {
    /// None: a credential with roles is refused.
    roles: Option<Arc<dyn Roles>>,
    credentials: Vec<Credential>,
    /// No credentials configured: HTTP only reads.
    open: bool,
}

enum Kind {
    Token(String),
    Jwt(Box<Jwt>),
    None,
}

struct Credential {
    name: String,
    kind: Kind,
    grant: Vec<String>,
    roles: Vec<String>,
}

/// A rule: the claims it is for, and what it gives.
struct Rule {
    when: Map<String, Value>,
    grant: Vec<String>,
    roles: Vec<String>,
}

struct Jwt {
    issuer: Option<String>,
    jwks: String,
    /// The `Host` (and its scheme) the JWKS is asked with, if not the URL's.
    jwks_host: Option<(String, String)>,
    audience: Option<String>,
    rules: Vec<Rule>,
    keys: Mutex<Keys>,
}

#[derive(Default)]
struct Keys {
    set: Option<JwkSet>,
    fetched: Option<Instant>,
    tried: Option<Instant>,
}

/// Why a request is refused: the HTTP code and a message for the caller.
pub struct Refused(pub u16, pub String);

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|p| *p != "access")
        .map(str::to_owned)
        .collect()
}

impl Auth {
    /// From the scenario's `auth` block (already checked by `config check`).
    pub fn from(auth: &Value) -> Result<Self, String> {
        let creds = auth.get("credentials").and_then(Value::as_object);
        let mut credentials = vec![];
        for (name, c) in creds.into_iter().flatten() {
            let text = |k: &str| {
                c.get(k)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            };
            let kind = match c.get("adapter").and_then(Value::as_str).unwrap_or_default() {
                "token" => {
                    Kind::Token(text("token").ok_or(format!("auth.credentials.{name}: no token"))?)
                }
                "jwt" => {
                    let jwks = text("jwks").ok_or(format!(
                        "auth.credentials.{name}.jwks: the issuer's JWKS URL"
                    ))?;
                    if !jwks.starts_with("http://") {
                        return Err(format!(
                            "auth.credentials.{name}.jwks: only http:// (the issuer's internal address; TLS is the gateway's, §11.3)"
                        ));
                    }
                    let rules = c
                        .get("permissions")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .map(|r| {
                            let when = r
                                .get("when")
                                .and_then(Value::as_object)
                                .cloned()
                                .unwrap_or_default();
                            Rule {
                                when,
                                grant: strings(r.get("grant")),
                                roles: strings(r.get("roles")),
                            }
                        })
                        .collect();
                    let jwks_host = match text("jwksHost").as_deref() {
                        None => None,
                        Some("issuer") => {
                            let issuer = text("issuer").ok_or(format!(
                                "auth.credentials.{name}.jwksHost: issuer needs the credential's issuer"
                            ))?;
                            Some(origin(&issuer).ok_or(format!(
                                "auth.credentials.{name}.issuer: `{issuer}` isn't an http(s) URL"
                            ))?)
                        }
                        Some(h) => Some((h.to_owned(), "http".to_owned())),
                    };
                    Kind::Jwt(Box::new(Jwt {
                        issuer: text("issuer"),
                        jwks,
                        jwks_host,
                        audience: text("audience"),
                        rules,
                        keys: Mutex::new(Keys::default()),
                    }))
                }
                "none" => Kind::None,
                other => {
                    return Err(format!(
                        "auth.credentials.{name}: no credential adapter `{other}`"
                    ));
                }
            };
            credentials.push(Credential {
                name: name.clone(),
                kind,
                grant: strings(c.get("grant")),
                roles: strings(c.get("roles")),
            });
        }
        Ok(Self {
            roles: None,
            open: credentials.is_empty(),
            credentials,
        })
    }

    /// With who knows what each role sees.
    #[must_use]
    pub fn with_roles(mut self, roles: Arc<dyn Roles>) -> Self {
        self.roles = Some(roles);
        self
    }

    fn known(&self, grant: &[String], roles: &[String]) -> Result<Caller, Refused> {
        let caller = caller(grant);
        if roles.is_empty() {
            return Ok(caller);
        }
        let unknown = || {
            Refused(
                403,
                "what this credential may see can't be known now".into(),
            )
        };
        let limited = self.roles.as_ref().ok_or_else(unknown)?;
        limited.limit(caller, roles).map_err(|e| {
            eprintln!("oversight: {e}");
            unknown()
        })
    }

    /// Who is asking, from the request's `Authorization` header.
    pub fn caller(&self, authorization: Option<&str>) -> Result<Caller, Refused> {
        if self.open {
            return Ok(Caller::remote(&["read"]));
        }
        let bearer = authorization
            .and_then(|h| {
                h.strip_prefix("Bearer ")
                    .or_else(|| h.strip_prefix("bearer "))
            })
            .map(str::trim)
            .filter(|t| !t.is_empty());
        let Some(token) = bearer else {
            return self
                .credentials
                .iter()
                .find(|c| matches!(c.kind, Kind::None))
                .map(|c| self.known(&c.grant, &c.roles))
                .unwrap_or_else(|| {
                    Err(Refused(
                        401,
                        "a credential is needed (Authorization: Bearer …)".into(),
                    ))
                });
        };
        let mut why = "the credential isn't valid".to_owned();
        for c in &self.credentials {
            match &c.kind {
                Kind::Token(t) if same(t.as_bytes(), token.as_bytes()) => {
                    return self.known(&c.grant, &c.roles);
                }
                Kind::Jwt(j) if looks_like_jwt(token) => match j.verify(token) {
                    Ok(claims) => {
                        let mut grant = c.grant.clone();
                        // with a role in any of what applies it is limited: what adds up is what its roles see
                        let mut roles = c.roles.clone();
                        for rule in j.rules.iter().filter(|r| matches(&claims, &r.when)) {
                            grant.extend(rule.grant.iter().cloned());
                            roles.extend(rule.roles.iter().cloned());
                        }
                        return self.known(&grant, &roles);
                    }
                    Err(e) => why = format!("{}: {e}", c.name),
                },
                _ => {}
            }
        }
        Err(Refused(401, why))
    }
}

fn caller(grant: &[String]) -> Caller {
    let set: BTreeSet<&str> = grant.iter().map(String::as_str).collect();
    Caller::remote(&set.into_iter().collect::<Vec<_>>())
}

/// Constant-time comparison of two secrets.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn looks_like_jwt(t: &str) -> bool {
    t.split('.').count() == 3
}

/// Every key of `when` matches: the claim equals the value, or is a list
/// that contains it.
fn matches(claims: &Value, when: &Map<String, Value>) -> bool {
    !when.is_empty()
        && when.iter().all(|(k, want)| match claims.get(k) {
            Some(Value::Array(items)) => items.contains(want),
            Some(v) => v == want,
            None => false,
        })
}

impl Jwt {
    fn verify(&self, token: &str) -> Result<Value, String> {
        let header = decode_header(token).map_err(|e| e.to_string())?;
        let key = self.key(header.kid.as_deref())?;
        let mut v = Validation::new(header.alg);
        match &self.issuer {
            Some(i) => v.set_issuer(&[i]),
            None => v.iss = None,
        }
        match &self.audience {
            Some(a) => v.set_audience(&[a]),
            None => v.validate_aud = false,
        }
        decode::<Value>(token, &key, &v)
            .map(|d| d.claims)
            .map_err(|e| e.to_string())
    }

    fn key(&self, kid: Option<&str>) -> Result<DecodingKey, String> {
        let mut keys = self.keys.lock().map_err(|_| "keys: poisoned".to_owned())?;
        let find = |set: &JwkSet| match kid {
            Some(k) => set.find(k).cloned(),
            None => set.keys.first().cloned(),
        };
        let stale = keys.fetched.is_none_or(|t| t.elapsed() > JWKS_REFRESH);
        let unknown = keys.set.as_ref().and_then(find).is_none();
        let may_try = keys.tried.is_none_or(|t| t.elapsed() > JWKS_RETRY);
        if (stale || unknown) && may_try {
            keys.tried = Some(Instant::now());
            match fetch(&self.jwks, self.jwks_host.as_ref()) {
                Ok(set) => {
                    keys.set = Some(set);
                    keys.fetched = Some(Instant::now());
                }
                Err(e) => eprintln!("oversight: JWKS {}: {e}", self.jwks),
            }
        }
        let jwk =
            keys.set.as_ref().and_then(find).ok_or_else(|| {
                format!("no key {} in the issuer's JWKS", kid.unwrap_or("(none)"))
            })?;
        DecodingKey::from_jwk(&jwk).map_err(|e| e.to_string())
    }
}

/// An http(s) URL's host (with its port) and scheme.
fn origin(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = rest.split('/').next().filter(|h| !h.is_empty())?;
    Some((host.to_owned(), scheme.to_owned()))
}

/// GET of an `http://` URL (the issuer's internal address), asked as `host`
/// when given.
fn fetch(url: &str, host_as: Option<&(String, String)>) -> Result<JwkSet, String> {
    let rest = url.strip_prefix("http://").ok_or("only http://")?;
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
    let addr = if host.contains(':') {
        host.to_owned()
    } else {
        format!("{host}:80")
    };
    let sock = std::net::ToSocketAddrs::to_socket_addrs(&addr)
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("no address")?;
    let mut s = std::net::TcpStream::connect_timeout(&sock, Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let forwarded = host_as.map_or_else(String::new, |(h, proto)| {
        format!("X-Forwarded-Host: {h}\r\nX-Forwarded-Proto: {proto}\r\n")
    });
    let host_header = host_as.map_or(host, |(h, _)| h.as_str());
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\n{forwarded}Accept: application/json\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| e.to_string())?;
    let mut raw = vec![];
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("no headers")?;
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    if !head.starts_with("http/1.1 200") && !head.starts_with("http/1.0 200") {
        return Err(head.lines().next().unwrap_or_default().to_owned());
    }
    let mut body = raw[end + 4..].to_vec();
    if head.contains("transfer-encoding: chunked") {
        body = dechunk(&body)?;
    }
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

fn dechunk(mut b: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    loop {
        let eol = b.windows(2).position(|w| w == b"\r\n").ok_or("bad chunk")?;
        let size = usize::from_str_radix(String::from_utf8_lossy(&b[..eol]).trim(), 16)
            .map_err(|e| e.to_string())?;
        b = &b[eol + 2..];
        if size == 0 || b.len() < size {
            return Ok(out);
        }
        out.extend_from_slice(&b[..size]);
        b = b.get(size + 2..).unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tokens_none_and_open() {
        let a = Auth::from(&json!({"credentials": {
            "ops": {"adapter": "token", "token": "s3cret", "grant": ["read", "control", "access"]},
            "anon": {"adapter": "none", "grant": ["read"]}
        }}))
        .unwrap();
        let ops = a.caller(Some("Bearer s3cret")).ok().unwrap();
        assert!(ops.may("control") && !ops.may("access"));
        let anon = a.caller(None).ok().unwrap();
        assert!(anon.may("read") && !anon.may("control"));
        assert_eq!(a.caller(Some("Bearer nope")).err().map(|r| r.0), Some(401));
        let open = Auth::from(&Value::Null).unwrap();
        assert!(open.caller(None).ok().unwrap().may("read"));
        let closed =
            Auth::from(&json!({"credentials": {"ops": {"adapter": "token", "token": "x"}}}))
                .unwrap();
        assert_eq!(closed.caller(None).err().map(|r| r.0), Some(401));
    }

    #[test]
    fn claims_give_permissions() {
        let claims = json!({"roles": ["ilusor_admin", "x"], "tier": "gold"});
        let when = |v: Value| v.as_object().cloned().unwrap();
        assert!(matches(&claims, &when(json!({"roles": "ilusor_admin"}))));
        assert!(matches(
            &claims,
            &when(json!({"roles": "x", "tier": "gold"}))
        ));
        assert!(!matches(&claims, &when(json!({"roles": "customer"}))));
        assert!(!matches(&claims, &when(json!({}))));
    }

    #[test]
    fn a_jwt_that_cant_be_verified_is_refused() {
        let a = Auth::from(&json!({"credentials": {"portal": {
            "adapter": "jwt", "jwks": "http://127.0.0.1:1/jwks", "grant": ["read"]
        }}}))
        .unwrap();
        let r = a
            .caller(Some("Bearer eyJhbGciOiJSUzI1NiIsImtpZCI6ImsifQ.e30.c2ln"))
            .err()
            .unwrap();
        assert_eq!(r.0, 401);
        assert!(
            Auth::from(&json!({"credentials": {"p": {"adapter": "jwt", "jwks": "https://x/j"}}}))
                .is_err()
        );
    }
}
