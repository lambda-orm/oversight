//! `kubernetes`: a cluster by its kubeconfig, through its REST API (docs/OVERSIGHT.md §8, K1). For now its connection can be
//! tried (`check`); to supervise with it comes with the rest of the adapter.
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use oversight_application::{
    AppError, AppResult, Platform, PlatformFactory, PlatformSnapshot, Reached, ServiceRef,
    WorkloadReader,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use ureq::tls::{Certificate, ClientCert, PemItem, PrivateKey, RootCerts, TlsConfig, parse_pem};

/// The most one request waits.
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Settings {
    #[serde(default = "default_kubeconfig")]
    kubeconfig: String,
    /// Without it, the current one of the kubeconfig.
    #[serde(default)]
    context: Option<String>,
    /// Without it, the one of the context, or `default`.
    #[serde(default)]
    namespace: Option<String>,
    // of the rest of the adapter: accepted, so a definition written for it can be tried
    #[serde(default, rename = "selector")]
    _selector: Option<String>,
    #[serde(default, rename = "kubectl")]
    _kubectl: Option<String>,
    #[serde(default, rename = "watch")]
    _watch: Option<bool>,
    #[serde(default, rename = "allowStop")]
    _allow_stop: Option<bool>,
    #[serde(default, rename = "default")]
    _default: Option<bool>,
}

fn default_kubeconfig() -> String {
    "~/.kube/config".into()
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Kubeconfig {
    #[serde(default)]
    current_context: String,
    #[serde(default)]
    clusters: Vec<Value>,
    #[serde(default)]
    contexts: Vec<Value>,
    #[serde(default)]
    users: Vec<Value>,
}

#[derive(Deserialize)]
struct Context {
    cluster: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    namespace: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Cluster {
    server: String,
    #[serde(default)]
    certificate_authority: Option<PathBuf>,
    #[serde(default)]
    certificate_authority_data: Option<String>,
    #[serde(default)]
    insecure_skip_tls_verify: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct User {
    #[serde(default)]
    token: Option<String>,
    #[serde(default, rename = "tokenFile")]
    token_file: Option<PathBuf>,
    #[serde(default)]
    client_certificate: Option<PathBuf>,
    #[serde(default)]
    client_certificate_data: Option<String>,
    #[serde(default)]
    client_key: Option<PathBuf>,
    #[serde(default)]
    client_key_data: Option<String>,
    #[serde(default)]
    exec: Option<Value>,
    #[serde(default)]
    auth_provider: Option<Value>,
}

/// What a request failed with: the status the cluster answered, if it did.
struct Refused(Option<u16>, String);

struct Client {
    agent: ureq::Agent,
    server: String,
    token: Option<String>,
    namespace: String,
}

/// `clusters: [{ name, cluster: {…} }]`: the one called so.
fn named<T: DeserializeOwned>(list: &[Value], name: &str, kind: &str) -> Result<T, String> {
    let found = list
        .iter()
        .find(|x| x.get("name").and_then(Value::as_str) == Some(name))
        .and_then(|x| x.get(kind))
        .ok_or_else(|| format!("kubeconfig: no {kind} `{name}`"))?;
    serde_json::from_value(found.clone()).map_err(|e| format!("kubeconfig: {kind} `{name}`: {e}"))
}

/// A PEM of the kubeconfig: inline in base64, or in a file (relative to it).
fn pem(data: Option<&str>, file: Option<&Path>, dir: &Path) -> Result<Option<Vec<u8>>, String> {
    if let Some(data) = data.filter(|d| !d.is_empty()) {
        return STANDARD
            .decode(data.trim())
            .map(Some)
            .map_err(|e| format!("kubeconfig: a certificate isn't base64: {e}"));
    }
    let Some(file) = file else { return Ok(None) };
    let file = dir.join(file);
    std::fs::read(&file)
        .map(Some)
        .map_err(|e| format!("{}: {e}", file.display()))
}

fn certificates(pem: &[u8]) -> Vec<Certificate<'static>> {
    parse_pem(pem)
        .filter_map(|item| match item {
            Ok(PemItem::Certificate(c)) => Some(c),
            _ => None,
        })
        .collect()
}

impl Client {
    fn new(s: &Settings) -> Result<Self, String> {
        let path = match s.kubeconfig.strip_prefix("~/") {
            Some(rest) => match std::env::var_os("HOME") {
                Some(home) => PathBuf::from(home).join(rest),
                None => return Err("kubeconfig: `~` without HOME".into()),
            },
            None => PathBuf::from(&s.kubeconfig),
        };
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        // its content never goes in an error: it has credentials
        let config: Kubeconfig = oversight_config::parse_yaml(&text)
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .ok_or_else(|| format!("{}: not a kubeconfig", path.display()))?;
        let dir = path.parent().unwrap_or(Path::new("."));
        let filled = |v: &Option<String>| v.clone().filter(|v| !v.is_empty());
        let name = filled(&s.context).unwrap_or_else(|| config.current_context.clone());
        if name.is_empty() {
            return Err("context: the kubeconfig has no current one".into());
        }
        let context: Context = named(&config.contexts, &name, "context")?;
        let cluster: Cluster = named(&config.clusters, &context.cluster, "cluster")?;
        let user: User = if context.user.is_empty() {
            User::default()
        } else {
            named(&config.users, &context.user, "user")?
        };
        let token = match (&user.token, &user.token_file) {
            (Some(t), _) => Some(t.clone()),
            (None, Some(file)) => {
                let file = dir.join(file);
                let text = std::fs::read_to_string(&file)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                Some(text.trim().to_owned())
            }
            _ => None,
        };
        let cert = pem(
            user.client_certificate_data.as_deref(),
            user.client_certificate.as_deref(),
            dir,
        )?;
        let key = pem(
            user.client_key_data.as_deref(),
            user.client_key.as_deref(),
            dir,
        )?;
        if token.is_none()
            && cert.is_none()
            && (user.exec.is_some() || user.auth_provider.is_some())
        {
            return Err(format!(
                "kubeconfig: user `{}` gets its credential by running a program, and oversight runs none: use a token or a certificate (a service account's)",
                context.user
            ));
        }
        let client = match (cert, key) {
            (Some(cert), Some(key)) => {
                let key = PrivateKey::from_pem(&key)
                    .map_err(|_| "kubeconfig: the key of the user isn't a PEM")?;
                Some(ClientCert::new_with_certs(&certificates(&cert), key))
            }
            _ => None,
        };
        let mut tls = TlsConfig::builder()
            .client_cert(client)
            .disable_verification(cluster.insecure_skip_tls_verify);
        let authority = pem(
            cluster.certificate_authority_data.as_deref(),
            cluster.certificate_authority.as_deref(),
            dir,
        )?;
        if let Some(authority) = authority {
            tls = tls.root_certs(RootCerts::new_with_certs(&certificates(&authority)));
        }
        let agent = ureq::Agent::config_builder()
            .tls_config(tls.build())
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .new_agent();
        Ok(Self {
            agent,
            server: cluster.server.trim_end_matches('/').to_owned(),
            token,
            namespace: filled(&s.namespace)
                .or(context.namespace)
                .unwrap_or_else(|| "default".into()),
        })
    }

    fn get(&self, path: &str) -> Result<Value, Refused> {
        let mut request = self.agent.get(format!("{}{path}", self.server));
        if let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let mut answer = request
            .call()
            .map_err(|e| Refused(None, format!("{}: {e}", self.server)))?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .read_to_string()
            .map_err(|e| Refused(None, format!("{}: {e}", self.server)))?;
        let body: Value = serde_json::from_str(&body).unwrap_or_default();
        if status == 200 {
            return Ok(body);
        }
        let said = body.get("message").and_then(Value::as_str);
        Err(Refused(
            Some(status),
            format!(
                "{}{path}: {status} {}",
                self.server,
                said.unwrap_or_default()
            ),
        ))
    }

    /// The names of a list; without permission to read it, a note.
    fn names(
        &self,
        path: &str,
        what: &str,
        notes: &mut Vec<String>,
    ) -> Result<Vec<String>, String> {
        match self.get(path) {
            Ok(list) => Ok(list
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|x| x.pointer("/metadata/name")?.as_str().map(str::to_owned))
                .collect()),
            Err(Refused(Some(403), _)) => {
                notes.push(format!("without permission to read the {what}"));
                Ok(vec![])
            }
            Err(Refused(_, e)) => Err(e),
        }
    }
}

pub struct KubernetesFactory;

/// This version tries the connection, and doesn't supervise by it: its services are unknown, and the ones of the other sources
/// of the stage are seen all the same.
struct Unread;

impl WorkloadReader for Unread {
    fn snapshot(&self) -> AppResult<PlatformSnapshot> {
        Err(AppError::Platform(
            "this version of oversight tries the connection to kubernetes, and doesn't supervise with it yet".into(),
        ))
    }
}

impl PlatformFactory for KubernetesFactory {
    fn adapter(&self) -> &'static str {
        "kubernetes"
    }

    fn build(
        &self,
        name: &str,
        settings: &Map<String, Value>,
        _services: &[ServiceRef],
    ) -> Result<Platform, String> {
        // its keys are checked, as the ones of any other
        let _: Settings =
            serde_json::from_value(Value::Object(settings.clone())).map_err(|e| e.to_string())?;
        Ok(Platform {
            name: name.to_owned(),
            adapter: "kubernetes".into(),
            reader: Box::new(Unread),
            control: None,
            scaler: None,
            hosts: None,
            logs: None,
            stats: None,
        })
    }

    fn check(&self, settings: &Map<String, Value>) -> Result<Reached, String> {
        let s: Settings =
            serde_json::from_value(Value::Object(settings.clone())).map_err(|e| e.to_string())?;
        let client = Client::new(&s)?;
        let version = client.get("/version").map_err(|e| e.1)?;
        let namespace = &client.namespace;
        if !namespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(format!("namespace: `{namespace}` isn't a name"));
        }
        if let Err(Refused(Some(404), e)) = client.get(&format!("/api/v1/namespaces/{namespace}")) {
            return Err(e);
        }
        let mut notes = vec![];
        let hosts = client.names("/api/v1/nodes", "nodes", &mut notes)?;
        let mut workloads = vec![];
        for kind in ["deployments", "statefulsets", "daemonsets"] {
            let path = format!("/apis/apps/v1/namespaces/{namespace}/{kind}");
            workloads.extend(client.names(&path, kind, &mut notes)?);
        }
        Ok(Reached {
            version: version
                .get("gitVersion")
                .and_then(Value::as_str)
                .map(|v| format!("Kubernetes {v}")),
            hosts,
            workloads,
            notes,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::{Read, Write};

    use serde_json::json;

    use super::*;

    /// A cluster that answers what it is told, `n` times.
    fn cluster(n: usize, answer: fn(&str) -> (u16, Value)) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(n) {
                let mut stream = stream.unwrap();
                let mut buffer = [0; 4096];
                let read = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
                let (status, body) = if request.contains("authorization: bearer secret-token") {
                    answer(request.split(' ').nth(1).unwrap())
                } else {
                    (401, json!({ "message": "Unauthorized" }))
                };
                let body = body.to_string();
                write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        format!("http://{address}")
    }

    fn check(server: &str, user: &str, more: Value) -> Result<Reached, String> {
        let dir = std::env::temp_dir().join(format!(
            "oversight-k8s-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config");
        std::fs::write(&file, format!("current-context: here\nclusters: [{{ name: c, cluster: {{ server: '{server}' }} }}]\ncontexts: [{{ name: here, context: {{ cluster: c, user: u, namespace: shop }} }}]\nusers: [{{ name: u, user: {user} }}]\n")).unwrap();
        let mut settings = json!({ "kubeconfig": file.display().to_string() });
        settings
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let done = KubernetesFactory.check(settings.as_object().unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
        done
    }

    fn healthy(path: &str) -> (u16, Value) {
        match path {
            "/version" => (200, json!({ "gitVersion": "v1.33.0" })),
            "/api/v1/namespaces/shop" => (200, json!({})),
            "/api/v1/nodes" => (403, json!({ "message": "forbidden" })),
            "/apis/apps/v1/namespaces/shop/deployments" => {
                (200, json!({ "items": [{ "metadata": { "name": "web" } }] }))
            }
            p if p.starts_with("/apis/apps/v1/namespaces/shop/") => (200, json!({ "items": [] })),
            _ => (404, json!({ "message": "not found" })),
        }
    }

    #[test]
    fn a_cluster_is_reached_with_what_its_credential_may_read() {
        let reached = check(&cluster(6, healthy), "{ token: secret-token }", json!({})).unwrap();
        assert_eq!(reached.version.as_deref(), Some("Kubernetes v1.33.0"));
        assert_eq!(reached.workloads, ["web"]);
        assert_eq!(reached.notes, ["without permission to read the nodes"]);
    }

    #[test]
    fn why_it_is_not_reached_is_said_without_the_credential() {
        let token = "{ token: other-token }";
        let e = check(&cluster(1, healthy), token, json!({})).unwrap_err();
        assert!(e.contains("401") && !e.contains("other-token"), "{e}");
        let e = check(
            &cluster(2, healthy),
            "{ token: secret-token }",
            json!({ "namespace": "nope" }),
        );
        assert!(e.unwrap_err().contains("404"));
        let e = check("http://127.0.0.1:1", token, json!({})).unwrap_err();
        assert!(e.starts_with("http://127.0.0.1:1"), "{e}");
        let e = check("http://x", token, json!({ "context": "nope" })).unwrap_err();
        assert_eq!(e, "kubeconfig: no context `nope`");
        let e = check("http://x", "{ exec: { command: aws } }", json!({})).unwrap_err();
        assert!(e.contains("running a program"), "{e}");
    }
}
