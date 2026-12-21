//! What the use cases need from a platform and from storage
//! (docs/OVERSIGHT.md §9.2). An adapter implements what it can;
//! what it can't is `Unsupported` with its reason, never a `match` on the
//! adapter's kind.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::desired::Desired;
use crate::error::AppResult;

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

/// A platform as the use cases see it: what its adapter offers.
pub struct Platform {
    pub name: String,
    pub adapter: String,
    pub reader: Box<dyn WorkloadReader>,
    pub control: Option<Box<dyn WorkloadControl>>,
    pub scaler: Option<Box<dyn Scaler>>,
    pub hosts: Option<Box<dyn HostReader>>,
    pub logs: Option<Box<dyn LogReader>>,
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
