//! The sections of the scenario as written (§4). Unknown keys are refused in
//! the sections whose error is fatal (§4.7); the adapter's own keys stay
//! apart, for its factory to check.
use std::collections::BTreeMap;

use oversight_domain::{Endpoint, Health, PortNote, Requires, Scale, Text};
use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct InstanceDoc {
    pub name: String,
    #[serde(default)]
    pub description: Text,
    pub site: String,
    #[serde(default)]
    pub stages: Vec<String>,
    #[serde(default)]
    pub api: ApiDoc,
    #[serde(default)]
    pub poll_interval: Option<String>,
    #[serde(default)]
    pub status_cache_ttl: Option<String>,
    #[serde(default)]
    pub state_dir: Option<String>,
    #[serde(default)]
    pub initial: InitialDoc,
    #[serde(default)]
    pub access: AccessDoc,
    /// Read before the merge (where includes are looked for); kept so the
    /// key is known.
    #[serde(default)]
    #[allow(dead_code)]
    pub fragment_path: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApiDoc {
    #[serde(default)]
    pub socket: Option<String>,
    #[serde(default)]
    pub socket_group: Option<String>,
    #[serde(default)]
    pub http: Option<HttpDoc>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpDoc {
    pub listen: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialDoc {
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub stopped: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AccessDoc {
    #[serde(default)]
    pub port_forward: PortForwardDoc,
    #[serde(default)]
    pub console: ConsoleDoc,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PortForwardDoc {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "eight")]
    pub max_active: u32,
    #[serde(default)]
    pub idle_timeout: Option<String>,
}

impl Default for PortForwardDoc {
    fn default() -> Self {
        Self {
            enabled: true,
            max_active: 8,
            idle_timeout: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsoleDoc {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "shells")]
    pub shells: Vec<String>,
}

impl Default for ConsoleDoc {
    fn default() -> Self {
        Self {
            enabled: true,
            shells: shells(),
        }
    }
}

fn yes() -> bool {
    true
}
fn eight() -> u32 {
    8
}
fn shells() -> Vec<String> {
    vec!["/bin/bash".into(), "/bin/sh".into()]
}

/// A platform: its adapter, whether it's the default, and the adapter's own
/// keys (its factory checks them).
#[derive(Debug, Deserialize)]
pub struct PlatformDoc {
    pub adapter: String,
    #[serde(default)]
    pub default: bool,
    #[serde(flatten)]
    pub settings: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerDoc {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub timeout: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServiceDoc {
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub description: Text,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub criticality: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub attributes: BTreeMap<String, Value>,
    #[serde(default)]
    pub protected: bool,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub workload: Option<String>,
    #[serde(default)]
    pub scale: Scale,
    #[serde(default)]
    pub ports: BTreeMap<u16, PortNote>,
    #[serde(default)]
    pub endpoints: Vec<Endpoint>,
    #[serde(default)]
    pub health: Option<Health>,
    #[serde(default)]
    pub requires: Requires,
    #[serde(default)]
    pub links: BTreeMap<String, String>,
    #[serde(default)]
    pub repository_url: Option<String>,
    #[serde(default)]
    pub site_url: Option<String>,
    #[serde(default)]
    pub wiki_url: Option<String>,
    #[serde(default)]
    pub license: Option<oversight_domain::License>,
    #[serde(default)]
    pub protocols: Vec<String>,
    #[serde(default)]
    pub volumes: Vec<VolumeUseDoc>,
    #[serde(default)]
    pub relations: Vec<RelationDoc>,
    #[serde(default)]
    pub observability: Value,
    #[serde(default)]
    pub expose: Value,
}

/// A volume a service uses: its name, or a map with where the service sees it.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum VolumeUseDoc {
    Name(String),
    Whole(VolumeUseWhole),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct VolumeUseWhole {
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationDoc {
    pub to: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub kind: oversight_domain::RelationKind,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NodeDoc {
    pub kind: oversight_domain::NodeKind,
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub name: Option<Text>,
    #[serde(default)]
    pub description: Text,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub links: BTreeMap<String, String>,
    #[serde(default)]
    pub relations: Vec<RelationDoc>,
    #[serde(default)]
    pub derives_from: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerDoc {
    #[serde(default)]
    pub name: Option<Text>,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub description: Text,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteDoc {
    #[serde(default)]
    pub name: Option<Text>,
    #[serde(default)]
    pub description: Text,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageDoc {
    #[serde(default)]
    pub name: Option<Text>,
    #[serde(default)]
    pub description: Text,
    #[serde(default)]
    pub placement: PlacementDoc,
    #[serde(default)]
    pub crossings: Vec<CrossingDoc>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementDoc {
    #[serde(default)]
    pub groups: BTreeMap<String, String>,
    #[serde(default)]
    pub services: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrossingDoc {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub via: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderDoc {
    #[serde(default)]
    pub start: Vec<String>,
    #[serde(default)]
    pub stop: Vec<String>,
}
