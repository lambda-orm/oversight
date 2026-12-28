//! What the status use cases answer (docs/OVERSIGHT.md §5.2, §6.7).
use std::collections::{BTreeMap, BTreeSet};

use oversight_domain::{About, Aspect, Aspects, Endpoint, PortNote, State, Text, VolumeUse};
use serde::Serialize;
use serde_json::Value;

use crate::ports::Instance;

/// Who asks: the local operator (socket: everything, protected included) or
/// a credential with its permissions (§11.2).
#[derive(Clone, Debug)]
pub struct Caller {
    pub local: bool,
    pub permissions: BTreeSet<String>,
    /// What its roles let it see; none, of one without them: everything.
    pub seen: Option<Seen>,
}

/// What the roles of a credential see (§6.8): in each of their views, which services and nodes, by id, and what of each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// `view.role`.
    pub roles: Vec<String>,
    pub views: BTreeMap<String, BTreeMap<String, Aspects>>,
}

impl Caller {
    pub fn local() -> Self {
        Self {
            local: true,
            permissions: oversight_config::PERMISSIONS
                .iter()
                .map(|p| (*p).to_owned())
                .collect(),
            seen: None,
        }
    }

    pub fn remote(permissions: &[&str]) -> Self {
        Self {
            local: false,
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            seen: None,
        }
    }

    /// Only what its roles see. What is of the whole (the configuration, how a view is drawn) isn't for who sees a part.
    #[must_use]
    pub fn limited(mut self, seen: Seen) -> Self {
        for whole in ["admin", "layout"] {
            self.permissions.remove(whole);
        }
        self.seen = Some(seen);
        self
    }

    /// Whether it may know of a machine: one that is a node it sees, by its name. With an aspect, if it sees that of it.
    pub fn sees_host(
        &self,
        catalog: &oversight_domain::Catalog,
        host: &str,
        aspect: Option<Aspect>,
    ) -> bool {
        let sees = |id: &str| aspect.map_or_else(|| self.sees(id), |a| self.sees_its(id, a));
        let mut nodes = catalog.nodes.keys();
        self.seen.is_none() || nodes.any(|n| n.name == host && sees(&n.to_string()))
    }

    /// Whether it may know of a service or node, by its id.
    pub fn sees(&self, id: &str) -> bool {
        let seen = self.seen.as_ref();
        seen.is_none_or(|s| s.views.values().any(|ids| ids.contains_key(id)))
    }

    /// What it may see of a service or node: what any of its roles sees.
    pub fn aspects(&self, id: &str) -> Aspects {
        match &self.seen {
            None => Aspect::all(),
            Some(seen) => {
                let of = seen.views.values().filter_map(|ids| ids.get(id));
                of.flatten().copied().collect()
            }
        }
    }

    pub fn sees_its(&self, id: &str, aspect: Aspect) -> bool {
        self.aspects(id).contains(&aspect)
    }

    /// Of a service it knows of: that its roles don't let it see something of it is said.
    pub fn check(&self, id: &str, aspect: Aspect) -> crate::error::AppResult<()> {
        if self.sees_its(id, aspect) {
            Ok(())
        } else {
            let why = format!(
                "{} {id}: no role of this credential sees them",
                aspect.name()
            );
            Err(crate::error::AppError::Forbidden(why))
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
    /// What this caller may see of it (§6.8): its logs, its metrics…
    pub sees: Aspects,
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
