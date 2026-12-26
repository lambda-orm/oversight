//! What the status use cases answer (docs/OVERSIGHT.md §5.2, §6.7).
use std::collections::{BTreeMap, BTreeSet};

use oversight_domain::{About, Endpoint, PortNote, State, Text, VolumeUse};
use serde::Serialize;
use serde_json::Value;

use crate::ports::Instance;

/// Who asks: the local operator (socket: everything, protected included) or
/// a credential with its permissions (§11.2).
#[derive(Clone, Debug)]
pub struct Caller {
    pub local: bool,
    pub permissions: BTreeSet<String>,
}

impl Caller {
    pub fn local() -> Self {
        Self {
            local: true,
            permissions: oversight_config::PERMISSIONS
                .iter()
                .map(|p| (*p).to_owned())
                .collect(),
        }
    }

    pub fn remote(permissions: &[&str]) -> Self {
        Self {
            local: false,
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    pub fn may(&self, permission: &str) -> bool {
        self.permissions.contains(permission) || self.permissions.contains("admin")
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub site: String,
    /// Always empty: the UI up to 0.6 reads it.
    pub stages: Vec<String>,
    pub state: crate::desired::InstanceState,
    pub services: Vec<ServiceStatus>,
    /// What the platforms have and the catalog doesn't declare: reported,
    /// never touched.
    pub undeclared: Vec<Undeclared>,
    /// Platform → why it couldn't be read.
    pub platform_errors: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceStatus {
    pub id: String,
    pub name: String,
    pub description: Text,
    pub site: String,
    pub layer: Option<String>,
    /// What the layer is called.
    pub layer_name: Option<Text>,
    pub group: Option<String>,
    pub criticality: Option<String>,
    pub tags: Vec<String>,
    pub attributes: BTreeMap<String, Value>,
    pub protected: bool,
    pub optional: bool,
    pub supervised: bool,
    /// False, when no source of the stage has it: its state isn't known, and that isn't a fault.
    pub in_stage: bool,
    /// The first of its `sources`, as the UI up to 0.6 reads it.
    pub platform: Option<PlatformRef>,
    /// Where it runs, each with what is seen there.
    pub sources: Vec<SourceStatus>,
    pub workload: WorkloadStatus,
    pub instances: Vec<Instance>,
    pub ports: Vec<PortStatus>,
    pub endpoints: Vec<Endpoint>,
    pub links: BTreeMap<String, String>,
    #[serde(flatten)]
    pub about: About,
    pub volumes: Vec<VolumeUse>,
    /// The networks of the scenario it belongs to; the ones it is in now are of its instances.
    pub networks: Vec<String>,
    pub dependencies: Vec<Dependency>,
    /// Stopped on purpose (desired state).
    pub stopped_on_purpose: bool,
    /// What this caller can do with this node.
    pub capabilities: Vec<String>,
    /// Why not the rest.
    pub unavailable: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlatformRef {
    pub name: String,
    pub adapter: String,
}

/// A service in one of its sources.
#[derive(Clone, Debug, Serialize)]
pub struct SourceStatus {
    pub name: String,
    pub adapter: String,
    /// What the source calls it.
    pub workload: String,
    pub state: State,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkloadStatus {
    pub kind: Option<String>,
    pub name: String,
    pub replicas: Replicas,
    pub state: State,
    pub health: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Replicas {
    pub current: u32,
    pub ready: u32,
    pub min: u32,
    pub max: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortStatus {
    pub port: u16,
    #[serde(flatten)]
    pub note: PortNote,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Dependency {
    pub id: String,
    pub state: State,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Undeclared {
    pub platform: String,
    pub workload: String,
    pub kind: String,
}
