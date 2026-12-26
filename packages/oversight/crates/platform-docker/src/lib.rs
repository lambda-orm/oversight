//! `docker`: Docker Engine as a platform (docs/OVERSIGHT.md §8, A1). The
//! containers of a compose project are the workloads, grouped by their
//! `com.docker.compose.service` label; control acts on every container of a
//! workload; the host is the engine's. Talks to the Engine API (unix socket or
//! TCP) and never runs the compose CLI: a workload with no container yet is
//! reported missing, and creating it is the deployment's job.
use oversight_http as http;
use oversight_ssh::Ssh;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use oversight_application::{
    AppError, AppResult, Host, HostReader, Instance, InstanceStats, LogLine, LogReader,
    NetworkAddress, Platform, PlatformFactory, PlatformSnapshot, ServiceRef, StatsReader, Workload,
    WorkloadControl, WorkloadReader,
};
use serde::Deserialize;
use serde_json::{Map, Value};

pub use http::Endpoint;

const PROJECT: &str = "com.docker.compose.project";
const SERVICE: &str = "com.docker.compose.service";
/// The oldest Engine API version asked for (Docker 25); a newer engine is
/// asked in its own version (`GET /version`), an engine that has dropped
/// this one answers which it needs.
const MIN_API: (u32, u32) = (1, 44);

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Settings {
    #[serde(default = "default_endpoint")]
    endpoint: String,
    /// The machine whose engine it is, if it isn't this one: `endpoint` is a socket of it.
    #[serde(default)]
    ssh: Option<oversight_ssh::Settings>,
    #[serde(default)]
    compose: Option<Compose>,
    /// The label that names a container's network zone (§8).
    #[serde(default)]
    zone_label: Option<String>,
    /// Live events (A1 reads on each request for now).
    #[serde(default)]
    events: Option<bool>,
    #[serde(default)]
    default: Option<bool>,
    /// Seconds a stop waits before killing.
    #[serde(default)]
    stop_timeout: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Compose {
    project: String,
    #[serde(default)]
    dir: Option<String>,
}

fn default_endpoint() -> String {
    "unix:///var/run/docker.sock".into()
}

pub struct DockerFactory;

impl PlatformFactory for DockerFactory {
    fn adapter(&self) -> &'static str {
        "docker"
    }

    fn build(
        &self,
        name: &str,
        settings: &Map<String, Value>,
        _services: &[ServiceRef],
    ) -> Result<Platform, String> {
        let s: Settings =
            serde_json::from_value(Value::Object(settings.clone())).map_err(|e| e.to_string())?;
        let _ = (
            s.events,
            s.default,
            s.compose.as_ref().and_then(|c| c.dir.as_ref()),
        );
        let project = s
            .compose
            .map(|c| c.project)
            .filter(|p| !p.is_empty())
            .ok_or("compose.project: the compose project whose containers are the workloads")?;
        let endpoint = Endpoint::parse(&s.endpoint)?;
        let transport: Arc<dyn Transport> = match (s.ssh, endpoint) {
            (None, endpoint) => Arc::new(endpoint),
            (Some(ssh), Endpoint::Unix(socket)) => Arc::new(Remote {
                ssh: Ssh::new(ssh)?,
                socket,
            }),
            (Some(_), Endpoint::Tcp(_)) => {
                return Err("endpoint: with `ssh`, a socket of that machine (unix://PATH)".into());
            }
        };
        let engine = Engine {
            api: Arc::new(OnceLock::new()),
            samples: Arc::default(),
            sampling: Arc::default(),
            transport,
            project,
            zone_label: s.zone_label,
            stop_timeout: s.stop_timeout.unwrap_or(10),
        };
        let docker = || Box::new(Docker(engine.clone()));
        Ok(Platform {
            name: name.to_owned(),
            adapter: "docker".into(),
            reader: docker(),
            control: Some(docker()),
            scaler: None,
            hosts: Some(docker()),
            logs: Some(docker()),
            stats: Some(docker()),
        })
    }
}

#[derive(Clone)]
struct Engine {
    /// The version prefix (`/v1.47`), asked once of the engine.
    api: Arc<OnceLock<String>>,
    /// The CPU counters read last of each container.
    samples: Arc<Mutex<Samples>>,
    /// Whether they are being read ahead (`Docker::sample_ahead`).
    sampling: Arc<AtomicBool>,
    transport: Arc<dyn Transport>,
    project: String,
    zone_label: Option<String>,
    stop_timeout: u32,
}

/// How the engine is reached.
trait Transport: Send + Sync {
    fn request(&self, method: &str, path: &str) -> Result<http::Response, String>;
}

impl Transport for Endpoint {
    fn request(&self, method: &str, path: &str) -> Result<http::Response, String> {
        http::request(self, method, path)
    }
}

/// A socket of another machine.
struct Remote {
    ssh: Ssh,
    socket: String,
}

/// A stop waits for the containers.
const TIMEOUT: Duration = Duration::from_secs(60);

impl Transport for Remote {
    fn request(&self, method: &str, path: &str) -> Result<http::Response, String> {
        http::request_over(method, path, |request| {
            self.ssh.exchange(&self.socket, request, TIMEOUT)
        })
    }
}

#[derive(Clone)]
struct Docker(Engine);

/// Two samples closer than this say little of the CPU.
const SAMPLE_MIN: Duration = Duration::from_secs(1);
/// A rate since longer ago isn't what is used now.
const SAMPLE_MAX: Duration = Duration::from_secs(60);

/// The CPU counters (`cpu_stats`) of each container, to have its CPU as a rate
/// without waiting for the engine to take two samples.
#[derive(Default)]
struct Samples(HashMap<String, Sample>);

struct Sample {
    at: Instant,
    cpu: Value,
    /// The one before, for a reading that comes too soon after this one.
    before: Option<Value>,
}

impl Samples {
    /// Keeps the counters of a container and gives the ones to compare them
    /// with; none when it wasn't read in the last minute.
    fn swap(&mut self, id: &str, cpu: &Value, now: Instant) -> Option<Value> {
        self.0
            .retain(|_, s| now.saturating_duration_since(s.at) <= SAMPLE_MAX);
        let last = self.0.get(id);
        if let Some(s) = last
            && now.saturating_duration_since(s.at) < SAMPLE_MIN
        {
            return s.before.clone();
        }
        let before = last.map(|s| s.cpu.clone());
        let sample = Sample {
            at: now,
            cpu: cpu.clone(),
            before: before.clone(),
        };
        self.0.insert(id.to_owned(), sample);
        before
    }
}

/// One container of `GET /containers/json`, what is read of it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Container {
    id: String,
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    state: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    labels: BTreeMap<String, String>,
    #[serde(default)]
    network_settings: Option<NetworkSettings>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct NetworkSettings {
    #[serde(default)]
    networks: BTreeMap<String, Network>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Network {
    #[serde(default, rename = "IPAddress")]
    ip_address: String,
}

impl Docker {
    fn ask(&self, method: &str, path: &str) -> AppResult<http::Response> {
        let r = self.0.transport.request(method, path);
        r.map_err(|e| AppError::Platform(format!("docker: {e}")))
    }

    /// The engine's API version (never above what it says it speaks, never
    /// below MIN_API), asked the first time it's needed.
    fn api(&self) -> AppResult<&str> {
        if let Some(v) = self.0.api.get() {
            return Ok(v);
        }
        let r = self.ask("GET", "/version")?;
        let v: Value = serde_json::from_slice(&r.body)
            .map_err(|e| AppError::Platform(format!("docker: /version: {e}")))?;
        let version = v
            .get("ApiVersion")
            .and_then(Value::as_str)
            .and_then(parse_version)
            .map_or(MIN_API, |v| v.max(MIN_API));
        Ok(self
            .0
            .api
            .get_or_init(|| format!("/v{}.{}", version.0, version.1)))
    }

    fn call(&self, method: &str, path: &str) -> AppResult<http::Response> {
        let api = self.api()?.to_owned();
        self.ask(method, &format!("{api}{path}"))
    }

    fn json(&self, path: &str) -> AppResult<Value> {
        let r = self.call("GET", path)?;
        if r.status != 200 {
            return Err(AppError::Platform(format!(
                "docker: GET {path}: {} {}",
                r.status,
                message(&r.body)
            )));
        }
        serde_json::from_slice(&r.body).map_err(|e| AppError::Platform(format!("docker: {e}")))
    }

    /// The project's containers, running or not.
    fn containers(&self) -> AppResult<Vec<Container>> {
        let filters = format!(r#"{{"label":["{PROJECT}={}"]}}"#, self.0.project);
        let v = self.json(&format!(
            "/containers/json?all=1&filters={}",
            http::encode(&filters)
        ))?;
        serde_json::from_value(v).map_err(|e| AppError::Platform(format!("docker: {e}")))
    }

    fn of(&self, s: &ServiceRef) -> AppResult<Vec<Container>> {
        Ok(self
            .containers()?
            .into_iter()
            .filter(|c| c.labels.get(SERVICE).is_some_and(|n| n == &s.workload))
            .collect())
    }

    /// The containers of a workload, or why there are none.
    fn existing(&self, s: &ServiceRef, op: &str) -> AppResult<Vec<Container>> {
        let cs = self.of(s)?;
        if cs.is_empty() {
            return Err(AppError::Unsupported {
                op: op.into(),
                reason: format!(
                    "`{}` has no container in project `{}`: create it with the deployment (docker compose up)",
                    s.workload, self.0.project
                ),
            });
        }
        Ok(cs)
    }

    fn post(&self, path: &str) -> AppResult<()> {
        let r = self.call("POST", path)?;
        // 304: already started / already stopped.
        if matches!(r.status, 200 | 204 | 304) {
            Ok(())
        } else {
            Err(AppError::Platform(format!(
                "docker: POST {path}: {} {}",
                r.status,
                message(&r.body)
            )))
        }
    }

    fn restarts(&self, id: &str) -> u32 {
        self.json(&format!("/containers/{id}/json"))
            .ok()
            .and_then(|v| v.get("RestartCount").and_then(Value::as_u64))
            .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
    }
}

fn parse_version(v: &str) -> Option<(u32, u32)> {
    let (major, minor) = v.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn message(body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| String::from_utf8_lossy(body).trim().to_owned())
}

/// The health the engine writes in `Status`: `Up 3 hours (healthy)`.
fn health(status: &str) -> Option<String> {
    ["healthy", "unhealthy", "health: starting"]
        .iter()
        .find(|h| status.contains(&format!("({h})")))
        .map(|h| {
            if *h == "health: starting" {
                "starting".to_owned()
            } else {
                (*h).to_owned()
            }
        })
}

fn instance(c: &Container, zone_label: Option<&str>, restarts: u32) -> Instance {
    let zone = zone_label.and_then(|l| c.labels.get(l)).cloned();
    Instance {
        id: c.id.chars().take(12).collect(),
        name: c.names.first().map_or_else(
            || c.id.chars().take(12).collect(),
            |n| n.trim_start_matches('/').to_owned(),
        ),
        state: c.state.clone(),
        source: None,
        health: health(&c.status),
        restarts,
        host: None,
        networks: c
            .network_settings
            .as_ref()
            .map(|n| {
                n.networks
                    .iter()
                    .map(|(name, net)| NetworkAddress {
                        name: name.clone(),
                        zone: zone.clone(),
                        address: Some(net.ip_address.clone()).filter(|a| !a.is_empty()),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// The project's containers grouped into workloads.
fn workloads(
    containers: &[Container],
    zone_label: Option<&str>,
    restarts: impl Fn(&str) -> u32,
) -> Vec<Workload> {
    let mut by: BTreeMap<&str, Vec<&Container>> = BTreeMap::new();
    for c in containers {
        if let Some(s) = c.labels.get(SERVICE) {
            by.entry(s).or_default().push(c);
        }
    }
    by.into_iter()
        .map(|(name, cs)| {
            let instances: Vec<Instance> = cs
                .iter()
                .map(|c| instance(c, zone_label, restarts(&c.id)))
                .collect();
            let running = |i: &&Instance| i.state == "running";
            let ready = instances
                .iter()
                .filter(running)
                .filter(|i| i.health.as_deref().is_none_or(|h| h == "healthy"))
                .count();
            let starting = instances.iter().any(|i| {
                i.state == "restarting"
                    || i.state == "created"
                    || (i.state == "running" && i.health.as_deref() == Some("starting"))
            });
            let health = if instances
                .iter()
                .any(|i| i.health.as_deref() == Some("unhealthy"))
            {
                Some("unhealthy".to_owned())
            } else if instances
                .iter()
                .filter(running)
                .all(|i| i.health.as_deref() == Some("healthy"))
                && instances.iter().any(|i| i.health.is_some())
            {
                Some("healthy".to_owned())
            } else {
                instances.iter().find_map(|i| i.health.clone())
            };
            // What is running is what is wanted: a stopped container counts
            // only as a container that exists.
            let desired = instances
                .iter()
                .filter(running)
                .count()
                .max(usize::from(starting));
            Workload {
                name: name.to_owned(),
                kind: "compose-service".into(),
                desired: u32::try_from(desired).unwrap_or(u32::MAX),
                ready: u32::try_from(ready).unwrap_or(u32::MAX),
                starting,
                health,
                instances,
                unscalable: Some("docker: replicas are the deployment's (A5)".into()),
            }
        })
        .collect()
}

impl WorkloadReader for Docker {
    fn snapshot(&self) -> AppResult<PlatformSnapshot> {
        let cs = self.containers()?;
        self.sample_ahead(&cs);
        Ok(PlatformSnapshot {
            workloads: workloads(&cs, self.0.zone_label.as_deref(), |id| self.restarts(id)),
        })
    }
}

impl WorkloadControl for Docker {
    fn start(&self, s: &ServiceRef) -> AppResult<()> {
        for c in self.existing(s, "start")? {
            self.post(&format!("/containers/{}/start", c.id))?;
        }
        Ok(())
    }

    fn stop(&self, s: &ServiceRef) -> AppResult<()> {
        for c in self.existing(s, "stop")? {
            self.post(&format!(
                "/containers/{}/stop?t={}",
                c.id, self.0.stop_timeout
            ))?;
        }
        Ok(())
    }

    fn restart(&self, s: &ServiceRef) -> AppResult<()> {
        for c in self.existing(s, "restart")? {
            self.post(&format!(
                "/containers/{}/restart?t={}",
                c.id, self.0.stop_timeout
            ))?;
        }
        Ok(())
    }
}

impl HostReader for Docker {
    fn hosts(&self) -> AppResult<Vec<Host>> {
        let v = self.json("/info")?;
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let mut labels = BTreeMap::new();
        for l in v
            .get("Labels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some((k, val)) = l.as_str().and_then(|l| l.split_once('=')) {
                labels.insert(k.to_owned(), val.to_owned());
            }
        }
        Ok(vec![Host {
            name: text("Name").unwrap_or_else(|| "docker".into()),
            os: text("OperatingSystem"),
            kernel: text("KernelVersion"),
            architecture: text("Architecture"),
            cpus: v
                .get("NCPU")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok()),
            memory_bytes: v.get("MemTotal").and_then(Value::as_u64),
            runtime: text("ServerVersion").map(|s| format!("docker {s}")),
            state: "ready".into(),
            conditions: vec![],
            cordoned: false,
            labels,
        }])
    }
}

impl Docker {
    /// `GET /containers/{id}/stats?one-shot=true`: the engine answers at once
    /// with one sample (with two it takes a second), and the one read before
    /// here goes in as `precpu_stats`.
    fn sample(&self, id: &str) -> AppResult<Value> {
        let mut v = self.json(&format!(
            "/containers/{id}/stats?stream=false&one-shot=true"
        ))?;
        if let Some(cpu) = v.get("cpu_stats").cloned() {
            let before = self
                .0
                .samples
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .swap(id, &cpu, Instant::now());
            if let Some(o) = v.as_object_mut() {
                o.insert("precpu_stats".into(), before.unwrap_or(Value::Null));
            }
        }
        Ok(v)
    }

    /// Reads the CPU counters of the running containers in the background, so
    /// whoever looks at the services finds their CPU ready. One at a time.
    fn sample_ahead(&self, containers: &[Container]) {
        let ids: Vec<String> = containers
            .iter()
            .filter(|c| c.state == "running")
            .map(|c| c.id.clone())
            .collect();
        if ids.is_empty() || self.0.sampling.swap(true, Ordering::AcqRel) {
            return;
        }
        let docker = self.clone();
        std::thread::spawn(move || {
            for id in ids {
                // one that stopped meanwhile has nothing to read
                let _ = docker.sample(&id);
            }
            docker.0.sampling.store(false, Ordering::Release);
        });
    }
}

/// The containers of a service are asked at once. The first reading of a
/// container has no CPU: there is nothing to compare it with.
impl StatsReader for Docker {
    fn stats(&self, s: &ServiceRef) -> AppResult<Vec<InstanceStats>> {
        let running: Vec<Container> = self
            .of(s)?
            .into_iter()
            .filter(|c| c.state == "running")
            .collect();
        std::thread::scope(|scope| {
            let handles: Vec<_> = running
                .iter()
                .map(|c| {
                    scope.spawn(move || {
                        let name = c
                            .names
                            .first()
                            .map_or(c.id.as_str(), |n| n.trim_start_matches('/'))
                            .to_owned();
                        self.sample(&c.id).map(|v| stats_of(name, &v))
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(AppError::Platform("docker: stats".into())))
                })
                .collect()
        })
    }
}

/// One answer of the stats endpoint as `InstanceStats` (Linux cgroups v1/v2).
fn stats_of(instance: String, v: &Value) -> InstanceStats {
    let n = |path: &[&str]| -> Option<f64> {
        let mut cur = v;
        for k in path {
            cur = cur.get(*k)?;
        }
        cur.as_f64()
    };
    let cpu = match (
        n(&["cpu_stats", "cpu_usage", "total_usage"]),
        n(&["precpu_stats", "cpu_usage", "total_usage"]),
        n(&["cpu_stats", "system_cpu_usage"]),
        n(&["precpu_stats", "system_cpu_usage"]),
    ) {
        (Some(c), Some(pc), Some(sys), Some(psys)) if sys > psys => {
            let online = n(&["cpu_stats", "online_cpus"]).unwrap_or(1.0).max(1.0);
            Some(((c - pc).max(0.0) / (sys - psys)) * online * 100.0)
        }
        _ => None,
    };
    // what the kernel could take back (the page cache) isn't the container's
    let cache = n(&["memory_stats", "stats", "inactive_file"])
        .or_else(|| n(&["memory_stats", "stats", "total_inactive_file"]))
        .unwrap_or(0.0);
    let memory = n(&["memory_stats", "usage"]).map(|u| (u - cache).max(0.0));
    let (mut rx, mut tx, mut net) = (0.0, 0.0, false);
    if let Some(Value::Object(nets)) = v.get("networks") {
        for i in nets.values() {
            net = true;
            rx += i.get("rx_bytes").and_then(Value::as_f64).unwrap_or(0.0);
            tx += i.get("tx_bytes").and_then(Value::as_f64).unwrap_or(0.0);
        }
    }
    let (mut read, mut write, mut blk) = (0.0, 0.0, false);
    if let Some(Value::Array(io)) = v.pointer("/blkio_stats/io_service_bytes_recursive") {
        for e in io {
            let bytes = e.get("value").and_then(Value::as_f64).unwrap_or(0.0);
            match e
                .get("op")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("read") => (read, blk) = (read + bytes, true),
                Some("write") => (write, blk) = (write + bytes, true),
                _ => {}
            }
        }
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let bytes = |x: f64| x as u64;
    InstanceStats {
        instance,
        host: None,
        cpu_percent: cpu.map(|c| (c * 10.0).round() / 10.0),
        memory_bytes: memory.map(bytes),
        memory_limit_bytes: n(&["memory_stats", "limit"]).map(bytes),
        network_rx_bytes: net.then(|| bytes(rx)),
        network_tx_bytes: net.then(|| bytes(tx)),
        block_read_bytes: blk.then(|| bytes(read)),
        block_write_bytes: blk.then(|| bytes(write)),
        pids: n(&["pids_stats", "current"]).map(bytes),
    }
}

impl LogReader for Docker {
    fn logs(&self, s: &ServiceRef, tail: u32) -> AppResult<Vec<LogLine>> {
        let mut out = vec![];
        for c in self.of(s)? {
            let name = c
                .names
                .first()
                .map_or(c.id.as_str(), |n| n.trim_start_matches('/'))
                .to_owned();
            let r = self.call(
                "GET",
                &format!(
                    "/containers/{}/logs?stdout=1&stderr=1&timestamps=1&tail={tail}",
                    c.id
                ),
            )?;
            if r.status != 200 {
                return Err(AppError::Platform(format!(
                    "docker: logs {name}: {} {}",
                    r.status,
                    message(&r.body)
                )));
            }
            out.extend(demux(&r.body).into_iter().map(|(stream, line)| {
                let (time, text) = match line.split_once(' ') {
                    Some((t, rest)) if t.len() >= 20 && t.as_bytes().get(4) == Some(&b'-') => {
                        (Some(t.to_owned()), rest.to_owned())
                    }
                    _ => (None, line),
                };
                LogLine {
                    instance: name.clone(),
                    stream,
                    time,
                    text,
                }
            }));
        }
        out.sort_by(|a, b| a.time.cmp(&b.time));
        Ok(out)
    }
}

/// Splits the engine's log stream into lines: multiplexed (8-byte frame
/// headers) when the container has no TTY, raw text when it has one.
fn demux(body: &[u8]) -> Vec<(String, String)> {
    let framed = body.len() >= 8 && matches!(body[0], 0..=2) && body[1..4] == [0, 0, 0];
    let mut chunks: Vec<(String, Vec<u8>)> = vec![];
    if framed {
        let mut b = body;
        while b.len() >= 8 {
            let stream = if b[0] == 2 { "stderr" } else { "stdout" };
            let len = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize;
            let end = (8 + len).min(b.len());
            match chunks.last_mut() {
                Some((s, data)) if s == stream => data.extend_from_slice(&b[8..end]),
                _ => chunks.push((stream.to_owned(), b[8..end].to_vec())),
            }
            b = &b[end..];
        }
    } else {
        chunks.push(("stdout".into(), body.to_vec()));
    }
    chunks
        .into_iter()
        .flat_map(|(stream, data)| {
            String::from_utf8_lossy(&data)
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| (stream.clone(), l.to_owned()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(service: &str, name: &str, state: &str, status: &str) -> Container {
        Container {
            id: format!("{name}0123456789abcdef"),
            names: vec![format!("/{name}")],
            state: state.into(),
            status: status.into(),
            labels: BTreeMap::from([
                (SERVICE.to_owned(), service.to_owned()),
                ("zone".into(), "apps".into()),
            ]),
            network_settings: Some(NetworkSettings {
                networks: BTreeMap::from([(
                    "p_apps".into(),
                    Network {
                        ip_address: "172.30.98.5".into(),
                    },
                )]),
            }),
        }
    }

    #[test]
    fn containers_become_workloads() {
        let cs = vec![
            container("api", "p-api-1", "running", "Up 2 hours (healthy)"),
            container(
                "api",
                "p-api-2",
                "running",
                "Up 1 second (health: starting)",
            ),
            container("db", "p-db", "exited", "Exited (0) 3 minutes ago"),
            container("web", "p-web", "running", "Up 5 minutes"),
        ];
        let ws = workloads(&cs, Some("zone"), |_| 2);
        let api = &ws[0];
        assert_eq!(
            (api.name.as_str(), api.desired, api.ready, api.starting),
            ("api", 2, 1, true)
        );
        assert_eq!(api.instances[0].name, "p-api-1");
        assert_eq!(api.instances[0].restarts, 2);
        assert_eq!(api.instances[0].networks[0].zone.as_deref(), Some("apps"));
        let db = &ws[1];
        assert_eq!((db.desired, db.ready, db.starting), (0, 0, false));
        let web = &ws[2];
        assert_eq!((web.desired, web.ready, web.health.clone()), (1, 1, None));
    }

    #[test]
    fn stats_from_the_engine() {
        let v = serde_json::json!({
            "cpu_stats": { "cpu_usage": { "total_usage": 3_000_000_u64 }, "system_cpu_usage": 20_000_000_u64, "online_cpus": 4 },
            "precpu_stats": { "cpu_usage": { "total_usage": 1_000_000_u64 }, "system_cpu_usage": 10_000_000_u64 },
            "memory_stats": { "usage": 300, "limit": 1000, "stats": { "inactive_file": 100 } },
            "networks": { "eth0": { "rx_bytes": 10, "tx_bytes": 20 }, "eth1": { "rx_bytes": 1, "tx_bytes": 2 } },
            "blkio_stats": { "io_service_bytes_recursive": [ { "op": "read", "value": 5 }, { "op": "Write", "value": 7 } ] },
            "pids_stats": { "current": 9 }
        });
        let s = stats_of("api-1".into(), &v);
        assert_eq!(s.cpu_percent, Some(80.0));
        assert_eq!(
            (s.memory_bytes, s.memory_limit_bytes),
            (Some(200), Some(1000))
        );
        assert_eq!(
            (s.network_rx_bytes, s.network_tx_bytes),
            (Some(11), Some(22))
        );
        assert_eq!(
            (s.block_read_bytes, s.block_write_bytes, s.pids),
            (Some(5), Some(7), Some(9))
        );
        // a stopped container's answer: nothing to say
        let empty = stats_of("x".into(), &serde_json::json!({}));
        assert_eq!(
            (
                empty.cpu_percent,
                empty.memory_bytes,
                empty.network_rx_bytes
            ),
            (None, None, None)
        );
    }

    #[test]
    fn cpu_against_the_sample_before() {
        let cpu = |n: u64| serde_json::json!({ "cpu_usage": { "total_usage": n } });
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut s = Samples::default();
        assert_eq!(s.swap("a", &cpu(1), at(0)), None);
        // too soon and nothing before it: still unknown
        assert_eq!(s.swap("a", &cpu(2), at(500)), None);
        assert_eq!(s.swap("a", &cpu(3), at(1000)), Some(cpu(1)));
        // too soon: against the one before, and the last one stays
        assert_eq!(s.swap("a", &cpu(4), at(1100)), Some(cpu(1)));
        assert_eq!(s.swap("a", &cpu(5), at(11_000)), Some(cpu(3)));
        assert_eq!(s.swap("b", &cpu(9), at(11_000)), None);
        // over a minute ago: forgotten
        assert_eq!(s.swap("a", &cpu(6), at(72_000)), None);
        assert_eq!(s.0.len(), 1);
    }

    #[test]
    fn api_versions() {
        assert_eq!(parse_version("1.47"), Some((1, 47)));
        assert_eq!(parse_version("x"), None);
        assert!((1, 43).max(MIN_API) == MIN_API && (1, 51).max(MIN_API) == (1, 51));
    }

    #[test]
    fn health_from_status() {
        assert_eq!(health("Up 3 hours (healthy)").as_deref(), Some("healthy"));
        assert_eq!(
            health("Up 1 second (health: starting)").as_deref(),
            Some("starting")
        );
        assert_eq!(
            health("Up 3 hours (unhealthy)").as_deref(),
            Some("unhealthy")
        );
        assert_eq!(health("Up 3 hours"), None);
    }

    #[test]
    fn log_streams() {
        let mut framed = vec![1, 0, 0, 0, 0, 0, 0, 6];
        framed.extend_from_slice(b"a\nb\nc\n");
        framed.truncate(14);
        framed.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 4]);
        framed.extend_from_slice(b"err\n");
        let lines = demux(&framed);
        assert_eq!(lines[0], ("stdout".into(), "a".into()));
        assert_eq!(lines.last().cloned(), Some(("stderr".into(), "err".into())));
        assert_eq!(
            demux(b"tty line\n"),
            vec![("stdout".into(), "tty line".into())]
        );
    }

    #[test]
    fn settings_need_the_project() {
        let f = DockerFactory;
        assert!(f.build("d", &Map::new(), &[]).is_err());
        let s = serde_json::json!({"endpoint": "tcp://127.0.0.1:1", "compose": {"project": "p"}});
        let p = f.build("d", s.as_object().unwrap(), &[]).unwrap();
        assert!(p.control.is_some() && p.scaler.is_none());
        assert!(p.reader.snapshot().is_err());
    }
}
