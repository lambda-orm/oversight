//! What the use cases need from a platform and from storage
//! (docs/OVERSIGHT.md §9.2). An adapter implements what it can;
//! what it can't is `Unsupported` with its reason, never a `match` on the
//! adapter's kind.
use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::desired::Desired;
use crate::error::AppResult;
use crate::links::{Signal, Store};

/// A supervised service as a platform sees it: the catalog's id and its name
/// on the platform.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ServiceRef {
    pub id: String,
    pub workload: String,
}

/// One read of a platform: its workloads (declared or not) and its hosts.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlatformSnapshot {
    pub workloads: Vec<Workload>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workload {
    pub name: String,
    /// `compose-service`, `deployment`, `statefulset`…
    pub kind: String,
    pub desired: u32,
    pub ready: u32,
    #[serde(default)]
    pub starting: bool,
    /// The platform's own health (healthcheck, readiness), if it has one.
    #[serde(default)]
    pub health: Option<String>,
    #[serde(default)]
    pub instances: Vec<Instance>,
    /// Why it can't be scaled on this platform (a fixed container name…).
    #[serde(default)]
    pub unscalable: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub state: String,
    /// The source it runs in; the use cases say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default)]
    pub health: Option<String>,
    #[serde(default)]
    pub restarts: u32,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub networks: Vec<NetworkAddress>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetworkAddress {
    pub name: String,
    #[serde(default)]
    pub zone: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
}

/// A host (docker) or a node (kubernetes), §6.6.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Host {
    pub name: String,
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub kernel: Option<String>,
    #[serde(default)]
    pub architecture: Option<String>,
    #[serde(default)]
    pub cpus: Option<u32>,
    #[serde(default)]
    pub memory_bytes: Option<u64>,
    #[serde(default)]
    pub runtime: Option<String>,
    /// `ready`, `notReady`, `unknown`.
    pub state: String,
    #[serde(default)]
    pub conditions: Vec<String>,
    #[serde(default)]
    pub cordoned: bool,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
}

pub trait WorkloadReader: Send + Sync {
    /// One read of everything the platform has in its scope (declared or not).
    fn snapshot(&self) -> AppResult<PlatformSnapshot>;
}

pub trait WorkloadControl: Send + Sync {
    fn start(&self, s: &ServiceRef) -> AppResult<()>;
    fn stop(&self, s: &ServiceRef) -> AppResult<()>;
    fn restart(&self, s: &ServiceRef) -> AppResult<()>;
}

pub trait Scaler: Send + Sync {
    fn scale(&self, s: &ServiceRef, replicas: u32) -> AppResult<()>;
}

pub trait HostReader: Send + Sync {
    fn hosts(&self) -> AppResult<Vec<Host>>;
}

/// One line of a workload's log, as the platform keeps it (§6.5).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LogLine {
    /// The instance (container, pod) that wrote it.
    pub instance: String,
    /// `stdout` or `stderr`.
    pub stream: String,
    /// RFC 3339, if the platform gives it.
    #[serde(default)]
    pub time: Option<String>,
    pub text: String,
}

/// The platform's own logs of a workload: the last `tail` lines of each
/// instance, oldest first.
pub trait LogReader: Send + Sync {
    fn logs(&self, s: &ServiceRef, tail: u32) -> AppResult<Vec<LogLine>>;
}

/// What one instance uses now (§6.5: the platform's stats). What the
/// platform doesn't give is `None`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceStats {
    pub instance: String,
    #[serde(default)]
    pub host: Option<String>,
    /// Of one CPU: 250 = two and a half.
    #[serde(default)]
    pub cpu_percent: Option<f64>,
    #[serde(default)]
    pub memory_bytes: Option<u64>,
    #[serde(default)]
    pub memory_limit_bytes: Option<u64>,
    #[serde(default)]
    pub network_rx_bytes: Option<u64>,
    #[serde(default)]
    pub network_tx_bytes: Option<u64>,
    #[serde(default)]
    pub block_read_bytes: Option<u64>,
    #[serde(default)]
    pub block_write_bytes: Option<u64>,
    #[serde(default)]
    pub pids: Option<u64>,
}

/// The platform's stats of a workload's running instances.
pub trait StatsReader: Send + Sync {
    fn stats(&self, s: &ServiceRef) -> AppResult<Vec<InstanceStats>>;
}

/// A platform as the use cases see it: what its adapter offers.
pub struct Platform {
    pub name: String,
    pub adapter: String,
    pub reader: Box<dyn WorkloadReader>,
    pub control: Option<Box<dyn WorkloadControl>>,
    pub scaler: Option<Box<dyn Scaler>>,
    pub hosts: Option<Box<dyn HostReader>>,
    pub logs: Option<Box<dyn LogReader>>,
    pub stats: Option<Box<dyn StatsReader>>,
}

/// Builds a platform from its block of the scenario (§9.3): it checks its own
/// keys.
pub trait PlatformFactory: Send + Sync {
    fn adapter(&self) -> &'static str;
    fn build(
        &self,
        name: &str,
        settings: &Map<String, Value>,
        services: &[ServiceRef],
    ) -> Result<Platform, String>;
    /// Tries its connection: builds it and reads it once, changing nothing.
    fn check(&self, settings: &Map<String, Value>) -> Result<Reached, String> {
        let platform = self.build("check", settings, &[])?;
        let read = platform.reader.snapshot().map_err(|e| e.to_string())?;
        let hosts = match &platform.hosts {
            Some(h) => h.hosts().map_err(|e| e.to_string())?,
            None => vec![],
        };
        Ok(Reached {
            version: hosts.iter().find_map(|h| h.runtime.clone()),
            hosts: hosts.into_iter().map(|h| h.name).collect(),
            workloads: read.workloads.into_iter().map(|w| w.name).collect(),
            notes: vec![],
        })
    }
}

/// What a platform answered when its connection was tried.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Reached {
    pub version: Option<String>,
    pub hosts: Vec<String>,
    pub workloads: Vec<String>,
    /// What it doesn't let read.
    pub notes: Vec<String>,
}

/// The desired state, kept across restarts (§10.1).
pub trait StateStore: Send + Sync {
    fn load(&self) -> AppResult<Option<Desired>>;
    fn save(&self, desired: &Desired) -> AppResult<()>;
}

/// Whether the external conditions of a service are there (`requires`, §5.1).
pub trait Devices: Send + Sync {
    fn present(&self, path: &str) -> bool;
}

/// The devices of this machine's file system.
pub struct HostDevices;

impl Devices for HostDevices {
    fn present(&self, path: &str) -> bool {
        std::path::Path::new(path).exists()
    }
}

/// Which entries of a telemetry backend are a service's (§7.1, §7.2): its
/// OpenTelemetry identity, each attribute named as the backend calls it
/// (`fields`), plus the source's `scope`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selector {
    /// OpenTelemetry attribute → value (`service.name` → `catalog-service`).
    pub attributes: BTreeMap<String, String>,
}

/// A query of a service's logs in a telemetry backend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogQuery {
    pub selector: Selector,
    /// Seconds back from now.
    pub since_secs: u64,
    pub limit: u32,
    /// Lines that contain this text (as the backend matches it).
    pub contains: Option<String>,
}

/// One entry of a telemetry backend's logs, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryLog {
    /// RFC 3339.
    pub time: String,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub trace_id: Option<String>,
    pub text: String,
    /// The rest of the entry's labels, as the backend names them.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
}

pub trait LogSource: Send + Sync {
    fn logs(&self, q: &LogQuery) -> AppResult<Vec<TelemetryLog>>;
}

/// A query of a service's metrics (or a host's, `host`): a named preset of the
/// source (`cpu`, `httpRate`, …) over a range ending now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetricQuery {
    pub selector: Selector,
    pub preset: String,
    /// A host's preset (`hostPresets`), the selector naming the host (`host.name`).
    pub host: bool,
    pub range_secs: u64,
    pub step_secs: u64,
}

/// One series of an answer: its labels and its points (unix seconds, value).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Series {
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    pub points: Vec<(f64, f64)>,
}

pub trait MetricSource: Send + Sync {
    /// The presets it can answer.
    fn presets(&self) -> Vec<String>;
    /// The presets it can answer of a host (OpenTelemetry's `system.*` metrics, §6.6).
    fn host_presets(&self) -> Vec<String> {
        vec![]
    }
    fn query(&self, q: &MetricQuery) -> AppResult<Vec<Series>>;
}

/// A query of a service's traces in a telemetry backend: the latest ones it took part in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraceQuery {
    pub selector: Selector,
    /// Seconds back from now.
    pub since_secs: u64,
    pub limit: u32,
    /// Only traces with an error.
    pub errors_only: bool,
    /// Only traces at least this long.
    pub min_duration_ms: Option<u64>,
    /// Only traces with a span whose name has this text (case ignored).
    pub operation: Option<String>,
    /// Leave out traces whose root is a health check (`/health…`, `/ready`, `/live`).
    pub skip_health: bool,
}

/// One trace of a search: its root and its size.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceSummary {
    pub trace_id: String,
    pub root_service: String,
    pub root_name: String,
    /// Unix milliseconds.
    pub start_ms: f64,
    pub duration_ms: f64,
    pub spans: u32,
    pub errors: u32,
}

/// What the root of a health check's trace has in its name.
pub const HEALTH: [&str; 4] = ["/health", "/ready", "/live", "healthcheck"];

impl TraceSummary {
    /// A trace by its spans: the root is the one without a parent, or the first.
    pub fn of(id: &str, spans: &[Span]) -> Option<Self> {
        let root = spans
            .iter()
            .find(|s| s.parent_id.is_none())
            .or_else(|| spans.first())?;
        let start = spans.iter().map(|s| s.start_ms).fold(f64::MAX, f64::min);
        let end = spans
            .iter()
            .map(|s| s.start_ms + s.duration_ms)
            .fold(f64::MIN, f64::max);
        Some(Self {
            trace_id: id.to_owned(),
            root_service: root.service.clone(),
            root_name: root.name.clone(),
            start_ms: start,
            duration_ms: end - start,
            spans: u32::try_from(spans.len()).unwrap_or(u32::MAX),
            errors: u32::try_from(spans.iter().filter(|s| s.error).count()).unwrap_or(u32::MAX),
        })
    }

    pub fn is_health(&self) -> bool {
        let name = self.root_name.to_lowercase();
        HEALTH.iter().any(|h| name.contains(h))
    }
}

/// One span of a trace.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub span_id: String,
    pub parent_id: Option<String>,
    pub service: String,
    pub name: String,
    /// server, client, internal, producer, consumer.
    pub kind: String,
    /// Unix milliseconds.
    pub start_ms: f64,
    pub duration_ms: f64,
    pub error: bool,
    pub status_message: Option<String>,
    pub attributes: BTreeMap<String, String>,
}

/// A whole trace, its spans by start.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trace {
    pub trace_id: String,
    pub spans: Vec<Span>,
}

/// A telemetry backend's traces (Tempo, Jaeger…).
pub trait TraceSource: Send + Sync {
    /// The latest traces of a service.
    fn search(&self, q: &TraceQuery) -> AppResult<Vec<TraceSummary>>;
    /// One trace by its id (hex).
    fn trace(&self, id: &str) -> AppResult<Trace>;
}

/// An alert that fires now, as its tool says it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fired {
    pub id: String,
    pub name: String,
    /// As its tool calls it.
    pub severity: Option<String>,
    /// Somebody silenced it, or another one keeps it quiet.
    pub silenced: bool,
    /// RFC 3339.
    pub since: String,
    pub summary: Option<String>,
    /// Where it is explained.
    pub url: Option<String>,
    pub labels: BTreeMap<String, String>,
}

/// Who gives the alerts (Alertmanager, Grafana…).
pub trait AlertSource: Send + Sync {
    fn alerts(&self) -> AppResult<Vec<Fired>>;
}

/// What a tool is opened on: a signal of a service, in the store it is in.
#[derive(Clone, Copy, Debug)]
pub struct LinkQuery<'a> {
    pub signal: Signal,
    pub store: &'a Store,
    pub selector: &'a Selector,
    /// Seconds back from now.
    pub since_secs: u64,
}

/// A tool people look at the telemetry with (Grafana, Kibana…). It works addresses out: it asks the tool for nothing.
pub trait UiLinks: Send + Sync {
    /// What it is called.
    fn title(&self) -> &str;
    /// None: it doesn't show that signal, or not of that store.
    fn service(&self, q: &LinkQuery) -> Option<String>;
    fn trace(&self, store: &Store, trace_id: &str) -> Option<String>;
}

/// What the scenario says of its metrics, for every source: the named query sets
/// (`observability.presets`) and what they read (`observability.entities`).
#[derive(Clone, Debug, Default)]
pub struct MetricModel {
    pub presets: Map<String, Value>,
    pub entities: Map<String, Value>,
}

/// Builds a telemetry source from its block of `observability` (§7.1): it
/// checks its own keys.
pub trait TelemetryFactory: Send + Sync {
    fn adapter(&self) -> &'static str;
    fn logs(
        &self,
        _name: &str,
        _settings: &Map<String, Value>,
    ) -> Option<Result<Box<dyn LogSource>, String>> {
        None
    }
    fn traces(
        &self,
        _name: &str,
        _settings: &Map<String, Value>,
    ) -> Option<Result<Box<dyn TraceSource>, String>> {
        None
    }
    fn alerts(
        &self,
        _name: &str,
        _settings: &Map<String, Value>,
    ) -> Option<Result<Box<dyn AlertSource>, String>> {
        None
    }
    fn ui(
        &self,
        _name: &str,
        _settings: &Map<String, Value>,
    ) -> Option<Result<Box<dyn UiLinks>, String>> {
        None
    }
    fn metrics(
        &self,
        _name: &str,
        _settings: &Map<String, Value>,
        _model: &MetricModel,
    ) -> Option<Result<Box<dyn MetricSource>, String>> {
        None
    }
}

/// A time in the settings of an adapter: `10s`, `1m`, `500ms`, `2h`, or a number of seconds.
pub fn duration(v: &Value) -> Option<Duration> {
    if let Some(n) = v.as_u64() {
        return Some(Duration::from_secs(n));
    }
    let t = v.as_str()?.trim();
    let (num, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
    let n: u64 = num.parse().ok()?;
    match unit {
        "ms" => Some(Duration::from_millis(n)),
        "s" => Some(Duration::from_secs(n)),
        "m" => Some(Duration::from_secs(n * 60)),
        "h" => Some(Duration::from_secs(n * 3600)),
        _ => None,
    }
}
