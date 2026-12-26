//! The way to another machine by SSH (docs/OVERSIGHT.md §8), for the platforms: runs a command there, or speaks with one of its
//! unix sockets (Docker's). In Rust, so the image needs no `ssh` program nor a user of its own.
//!
//! The machine has to be known before a credential is given to it: its key is in `knownHosts` or its `fingerprint` is said. One
//! that isn't is refused, and the error tells its fingerprint, to be compared with the machine's own.
//!
//! One connection is kept open and shared. While a machine doesn't answer it isn't asked again for some seconds, so it doesn't
//! make every reading wait.
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use russh::client::{self, Handle};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key};
use russh::{Channel, ChannelMsg};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::Runtime;

const CONNECT: Duration = Duration::from_secs(8);
const RETRY: Duration = Duration::from_secs(10);
/// The most an answer may weigh.
const MAX_ANSWER: usize = 64 * 1024 * 1024;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Settings {
    pub host: String,
    #[serde(default = "port", deserialize_with = "number")]
    pub port: u16,
    pub user: String,
    /// The path of its private key, where oversight runs.
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub passphrase: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    /// Where the keys of the machines are; by default `~/.ssh/known_hosts`.
    #[serde(default)]
    pub known_hosts: Option<String>,
    /// The key of this machine: `SHA256:…`.
    #[serde(default)]
    pub fingerprint: Option<String>,
}

fn port() -> u16 {
    22
}

/// A port, that may be the text a variable has.
fn number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Port {
        Number(u16),
        Text(String),
    }
    match Port::deserialize(d)? {
        Port::Number(n) => Ok(n),
        Port::Text(t) if t.trim().is_empty() => Ok(port()),
        Port::Text(t) => t
            .trim()
            .parse()
            .map_err(|_| serde::de::Error::custom(format!("port: `{t}` isn't one"))),
    }
}

/// How a command ended.
#[derive(Debug)]
pub struct Output {
    pub code: u32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// A machine. Its copies share the connection.
#[derive(Clone)]
pub struct Ssh(Arc<Inner>);

struct Inner {
    settings: Settings,
    open: tokio::sync::Mutex<Option<Arc<Handle<Client>>>>,
    failed: Mutex<Option<(Instant, String)>>,
}

struct Client {
    settings: Settings,
    /// Why the machine was refused.
    refused: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, russh::Error> {
        let why = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => {
                let shown = key.fingerprint(HashAlg::Sha256).to_string();
                self.settings.known(&shown, |host, port, path| {
                    russh::keys::check_known_hosts_path(host, port, key, path)
                        .map_err(|e| e.to_string())
                })
            }
            PublicKeyOrCertificate::Certificate(_) => {
                Err("it shows a certificate: only its key can be checked".into())
            }
        };
        match why {
            Ok(()) => Ok(true),
            Err(e) => {
                *self.refused.lock().unwrap_or_else(PoisonError::into_inner) = Some(e);
                Ok(false)
            }
        }
    }
}

impl Settings {
    fn known(
        &self,
        shown: &str,
        recorded: impl Fn(&str, u16, &PathBuf) -> Result<bool, String>,
    ) -> Result<(), String> {
        if let Some(own) = self.fingerprint.as_deref().filter(|f| !f.is_empty()) {
            return if own.trim() == shown {
                Ok(())
            } else {
                Err(format!(
                    "its key is {shown}, and not the one of `fingerprint`: another machine may be answering"
                ))
            };
        }
        let file = path(self.known_hosts.as_deref().unwrap_or("~/.ssh/known_hosts"));
        let known = if file.exists() {
            recorded(&self.host, self.port, &file)
                .map_err(|e| format!("its key is {shown}: {}: {e}", file.display()))?
        } else {
            false
        };
        if known {
            Ok(())
        } else {
            Err(format!(
                "its key isn't known: {shown}. If it is the one of that machine (ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub there), it goes in `fingerprint`"
            ))
        }
    }
}

/// A path that may begin with `~`.
fn path(text: &str) -> PathBuf {
    match (text.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(text),
    }
}

/// The threads of every connection: one is enough, what is sent is little.
fn runtime() -> Result<&'static Runtime, String> {
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("ssh")
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

impl Ssh {
    pub fn new(settings: Settings) -> Result<Self, String> {
        let filled = |t: &Option<String>| t.as_deref().is_some_and(|t| !t.is_empty());
        if settings.host.is_empty() || settings.user.is_empty() {
            return Err("ssh: its host and its user".into());
        }
        if !filled(&settings.key) && !filled(&settings.password) {
            return Err("ssh: a `key` (the path of the private key) or a `password`".into());
        }
        Ok(Self(Arc::new(Inner {
            settings,
            open: tokio::sync::Mutex::new(None),
            failed: Mutex::new(None),
        })))
    }

    /// Runs a command, that the shell of the user reads: what goes in it has to be `quoted`.
    pub fn run(&self, command: &str, timeout: Duration) -> Result<Output, String> {
        self.within(timeout, async {
            let mut channel = self
                .channel(|h| async move { h.channel_open_session().await })
                .await?;
            channel
                .exec(true, command)
                .await
                .map_err(|e| e.to_string())?;
            let (mut stdout, mut stderr, mut code) = (vec![], vec![], None);
            while let Some(m) = channel.wait().await {
                match m {
                    ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                    ChannelMsg::ExtendedData { data, .. } => stderr.extend_from_slice(&data),
                    ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                    ChannelMsg::Failure => return Err("the command was refused".into()),
                    _ => {}
                }
                if stdout.len() + stderr.len() > MAX_ANSWER {
                    return Err("too long an answer".into());
                }
            }
            Ok(Output {
                code: code.ok_or("it ended without telling how")?,
                stdout,
                stderr: String::from_utf8_lossy(&stderr).trim().to_owned(),
            })
        })
    }

    /// Sends a request to a unix socket of the machine and reads until it is closed.
    pub fn exchange(
        &self,
        socket: &str,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, String> {
        self.within(timeout, async {
            let open = |h: Arc<Handle<Client>>| async move {
                h.channel_open_direct_streamlocal(socket).await
            };
            let channel = self.channel(open).await?;
            let mut stream = channel.into_stream();
            stream.write_all(request).await.map_err(|e| e.to_string())?;
            let mut out = vec![];
            stream
                .take(MAX_ANSWER as u64)
                .read_to_end(&mut out)
                .await
                .map_err(|e| e.to_string())?;
            Ok(out)
        })
    }

    fn within<T>(
        &self,
        timeout: Duration,
        work: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        let s = &self.0.settings;
        runtime()?
            .block_on(async { tokio::time::timeout(CONNECT + timeout, work).await })
            .unwrap_or_else(|_| Err("it took too long".into()))
            .map_err(|e| format!("ssh {}@{}:{}: {e}", s.user, s.host, s.port))
    }

    /// Opens a channel in the connection there is, or in a new one if that one is over. Nothing was asked yet: it can be tried
    /// twice.
    async fn channel<F>(
        &self,
        open: impl Fn(Arc<Handle<Client>>) -> F,
    ) -> Result<Channel<client::Msg>, String>
    where
        F: Future<Output = Result<Channel<client::Msg>, russh::Error>>,
    {
        let (handle, new) = self.connection().await?;
        match open(Arc::clone(&handle)).await {
            Ok(c) => Ok(c),
            // the machine says no: another connection would say the same
            Err(e @ russh::Error::ChannelOpenFailure(_)) => {
                Err(format!("it let us in, and not to what was asked: {e}"))
            }
            Err(e) => {
                let mut kept = self.0.open.lock().await;
                if kept.as_ref().is_some_and(|k| Arc::ptr_eq(k, &handle)) {
                    *kept = None;
                }
                drop(kept);
                if new {
                    return Err(e.to_string());
                }
                let (handle, _) = self.connection().await?;
                open(handle).await.map_err(|e| e.to_string())
            }
        }
    }

    /// The connection, and whether it has just been made.
    async fn connection(&self) -> Result<(Arc<Handle<Client>>, bool), String> {
        let mut open = self.0.open.lock().await;
        if let Some(h) = open.as_ref().filter(|h| !h.is_closed()) {
            return Ok((Arc::clone(h), false));
        }
        let failed = || self.0.failed.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, why)) = failed().as_ref()
            && at.elapsed() < RETRY
        {
            return Err(why.clone());
        }
        let connected = tokio::time::timeout(CONNECT, connect(&self.0.settings))
            .await
            .unwrap_or_else(|_| Err("it doesn't answer".into()));
        match connected {
            Ok(h) => {
                let h = Arc::new(h);
                *open = Some(Arc::clone(&h));
                *failed() = None;
                Ok((h, true))
            }
            Err(e) => {
                *failed() = Some((Instant::now(), e.clone()));
                Err(e)
            }
        }
    }
}

async fn connect(s: &Settings) -> Result<Handle<Client>, String> {
    let filled = |t: &Option<String>| t.clone().filter(|t| !t.is_empty());
    let key = match filled(&s.key) {
        Some(key) => {
            let key = path(&key);
            let passphrase = filled(&s.passphrase);
            let read = load_secret_key(&key, passphrase.as_deref());
            Some(read.map_err(|e| format!("{}: {e}", key.display()))?)
        }
        None => None,
    };
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(20));
    config.keepalive_max = 2;
    config.nodelay = true;
    let refused = Arc::new(Mutex::new(None));
    let client = Client {
        settings: s.clone(),
        refused: Arc::clone(&refused),
    };
    let connected = client::connect(Arc::new(config), (s.host.as_str(), s.port), client).await;
    let mut handle = connected.map_err(|e| {
        let why = refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        why.unwrap_or_else(|| e.to_string())
    })?;
    if let Some(key) = key {
        let hash = handle
            .best_supported_rsa_hash()
            .await
            .map_err(|e| e.to_string())?;
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash.flatten());
        let done = handle.authenticate_publickey(&s.user, key).await;
        if done.map_err(|e| e.to_string())?.success() {
            return Ok(handle);
        }
    }
    if let Some(password) = filled(&s.password) {
        let done = handle.authenticate_password(&s.user, password).await;
        if done.map_err(|e| e.to_string())?.success() {
            return Ok(handle);
        }
    }
    Err(format!(
        "it doesn't let `{}` in with that credential",
        s.user
    ))
}

/// A text as one word of a shell.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn settings(fingerprint: Option<&str>) -> Settings {
        Settings {
            host: "node".into(),
            port: 22,
            user: "u".into(),
            key: Some("/nope".into()),
            passphrase: None,
            password: None,
            known_hosts: Some("/".into()),
            fingerprint: fingerprint.map(str::to_owned),
        }
    }

    #[test]
    fn a_machine_is_known_before_it_is_given_a_credential() {
        let recorded = |known: bool| move |_: &str, _: u16, _: &PathBuf| Ok(known);
        let s = settings(None);
        assert!(s.known("SHA256:a", recorded(true)).is_ok());
        let e = s.known("SHA256:a", recorded(false)).unwrap_err();
        assert!(e.contains("SHA256:a") && e.contains("fingerprint"), "{e}");
        assert!(
            s.known("SHA256:a", |_, _, _| Err("changed".into()))
                .is_err()
        );
        // what is said is what counts
        let s = settings(Some("SHA256:b"));
        assert!(s.known("SHA256:a", recorded(true)).is_err());
        assert!(s.known("SHA256:b", recorded(false)).is_ok());
    }

    #[test]
    fn it_needs_a_credential_and_a_word_is_quoted() {
        let mut s = settings(None);
        s.key = Some(String::new());
        assert!(Ssh::new(s).is_err());
        assert_eq!(quoted("a'b; c"), r"'a'\''b; c'");
    }

    #[test]
    fn one_that_does_not_answer_is_not_asked_again_at_once() {
        let mut s = settings(None);
        (s.host, s.port, s.key, s.password) = ("127.0.0.1".into(), 1, None, Some("x".into()));
        let ssh = Ssh::new(s).unwrap();
        let ask = || ssh.run("true", Duration::from_secs(1)).unwrap_err();
        let first = ask();
        assert!(first.starts_with("ssh u@127.0.0.1:1: "), "{first}");
        assert!(ssh.0.failed.lock().unwrap().is_some());
        assert_eq!(ask(), first);
    }
}
