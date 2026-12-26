//! The catalog: every service and node of every site, the layers and sites
//! (§5, §6), and which of them this instance supervises.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::id::NodeId;
use crate::text::Text;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Catalog {
    /// The site this instance supervises.
    pub site: String,
    pub services: BTreeMap<NodeId, Service>,
    pub nodes: BTreeMap<NodeId, Node>,
    /// In their order.
    pub layers: Vec<Layer>,
    pub sites: BTreeMap<String, Site>,
    pub order: Order,
}

impl Catalog {
    /// The services this instance supervises.
    pub fn supervised(&self) -> impl Iterator<Item = &Service> {
        self.services.values().filter(|s| s.supervised)
    }

    /// A node's layer: its own, else the one that lists its group.
    pub fn layer_of(&self, layer: Option<&str>, group: Option<&str>) -> Option<&Layer> {
        if let Some(id) = layer {
            return self.layers.iter().find(|l| l.id == id);
        }
        let group = group?;
        self.layers
            .iter()
            .find(|l| l.groups.iter().any(|g| g == group))
    }

    /// Whether a node (service or not) has this id.
    pub fn has(&self, id: &NodeId) -> bool {
        self.services.contains_key(id) || self.nodes.contains_key(id)
    }

    /// The id a reference names: `site/name` as it is; a bare name, the one in
    /// `from`'s site, else the only one with that name in any site.
    pub fn resolve(&self, reference: &str, from: &str) -> Option<NodeId> {
        match NodeId::split(reference) {
            (Some(site), name) => Some(NodeId::new(site, name)).filter(|id| self.has(id)),
            (None, name) => {
                let local = NodeId::new(from, name);
                if self.has(&local) {
                    return Some(local);
                }
                let mut all = self
                    .services
                    .keys()
                    .chain(self.nodes.keys())
                    .filter(|id| id.name == name);
                let first = all.next()?.clone();
                all.next().is_none().then_some(first)
            }
        }
    }
}

/// Where a service runs: its own `site`, else where the placement
/// puts it (by name, then by group), else the instance's site.
pub fn place<'a>(
    name: &str,
    group: Option<&str>,
    own: Option<&'a str>,
    placement: &'a Placement,
    default: &'a str,
) -> &'a str {
    if let Some(site) = own
        .or_else(|| placement.services.get(name).map(String::as_str))
        .or_else(|| placement.groups.get(group?).map(String::as_str))
    {
        return site;
    }
    default
}

#[derive(Clone, Debug, Serialize)]
pub struct Service {
    pub id: NodeId,
    pub description: Text,
    pub group: Option<String>,
    pub layer: Option<String>,
    pub icon: Option<String>,
    pub criticality: Option<String>,
    pub tags: Vec<String>,
    pub attributes: BTreeMap<String, Value>,
    pub protected: bool,
    pub optional: bool,
    /// Where it runs in this stage: in one source, or in several at once.
    pub runs: Vec<Run>,
    /// Its name on the platform (on the first one, if it runs in several).
    pub workload: String,
    pub scale: Scale,
    pub ports: BTreeMap<u16, PortNote>,
    pub endpoints: Vec<Endpoint>,
    pub health: Option<Health>,
    pub requires: Requires,
    pub links: BTreeMap<String, String>,
    pub about: About,
    pub volumes: Vec<VolumeUse>,
    /// The networks it belongs to, by their name in the scenario.
    pub networks: Vec<String>,
    pub relations: Vec<Relation>,
    /// The telemetry part as written: sources, attributes, ui, queries (§7).
    pub observability: Value,
    /// To which peers its state is exposed (§6.5).
    pub expose: Value,
    /// Whether this instance supervises it: its site is the instance's, and it runs somewhere in this stage.
    pub supervised: bool,
    /// False, of a service of this site that no source of the stage has.
    pub in_stage: bool,
}

/// A source that has a service.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Run {
    /// The source, by its name.
    pub source: String,
    /// What it calls the service.
    pub workload: String,
    /// The source doesn't say which services it has: it has it if it is found there.
    pub found: bool,
}

/// A volume of the domain, as a service uses it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeUse {
    pub name: String,
    /// Where the service sees it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub read_only: bool,
    /// What it is on the platform.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mapped: Option<VolumeTarget>,
}

/// What a volume is on the platform: a volume of docker, a folder of the host, a claim of kubernetes…
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VolumeTarget {
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub source: String,
}

/// Where a service comes from and what it speaks: what a person wants to know of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wiki_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<License>,
    /// What it speaks: the ones declared, else the ones of its ports.
    pub protocols: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct License {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scale {
    #[serde(default = "one")]
    pub min: u32,
    #[serde(default = "one")]
    pub max: u32,
}

fn one() -> u32 {
    1
}

impl Default for Scale {
    fn default() -> Self {
        Self { min: 1, max: 1 }
    }
}

impl Scale {
    pub fn scalable(&self) -> bool {
        self.max > 1
    }

    pub fn allows(&self, replicas: u32) -> bool {
        replicas >= self.min && replicas <= self.max
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortNote {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub name: String,
    /// As who opens it reaches it: the backend of the IDE.
    pub url: String,
    #[serde(default)]
    pub audience: Option<String>,
    /// http, sse, websocket or mcp: with what the IDE opens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    /// Its OpenAPI, a URL or a path of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health {
    pub path: String,
    pub port: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requires {
    #[serde(default)]
    pub devices: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Relation {
    pub to: NodeId,
    pub label: Option<String>,
    pub kind: RelationKind,
    pub required: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RelationKind {
    #[default]
    Calls,
    Reads,
    Writes,
    Publishes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NodeKind {
    Hardware,
    Device,
    Host,
    External,
}

impl NodeKind {
    /// As it is written.
    pub fn name(self) -> &'static str {
        match self {
            Self::Hardware => "hardware",
            Self::Device => "device",
            Self::Host => "host",
            Self::External => "external",
        }
    }
}

/// What is drawn but isn't a service (§6.1).
#[derive(Clone, Debug, Serialize)]
pub struct Node {
    pub id: NodeId,
    pub kind: NodeKind,
    pub name: Text,
    pub description: Text,
    pub layer: Option<String>,
    pub icon: Option<String>,
    pub links: BTreeMap<String, String>,
    pub relations: Vec<Relation>,
    /// Its state is that node's.
    pub derives_from: Option<NodeId>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Layer {
    pub id: String,
    pub name: Text,
    pub order: i64,
    pub groups: Vec<String>,
    pub description: Text,
}

#[derive(Clone, Debug, Serialize)]
pub struct Site {
    pub id: String,
    pub name: Text,
    pub description: Text,
}

/// Which site each thing runs in, when there is more than one.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// group → site.
    #[serde(default)]
    pub groups: BTreeMap<String, String>,
    /// service name → site (wins over its group).
    #[serde(default)]
    pub services: BTreeMap<String, String>,
}

/// Start order: groups or services; what isn't named goes last. Stop: the
/// reverse unless said.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Order {
    pub start: Vec<String>,
    pub stop: Vec<String>,
}

impl Order {
    /// The supervised services in start order: by the position of their name,
    /// else of their group, else last (by name).
    pub fn start_order<'a>(&self, services: &[&'a Service]) -> Vec<&'a Service> {
        let rank = |s: &Service| {
            self.start
                .iter()
                .position(|x| *x == s.id.name || *x == s.id.to_string())
                .or_else(|| {
                    s.group
                        .as_ref()
                        .and_then(|g| self.start.iter().position(|x| x == g))
                })
                .unwrap_or(usize::MAX)
        };
        let mut out = services.to_vec();
        out.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.id.cmp(&b.id)));
        out
    }

    /// The stop order: `stop` if given, else the start order reversed.
    pub fn stop_order<'a>(&self, services: &[&'a Service]) -> Vec<&'a Service> {
        if self.stop.is_empty() {
            let mut out = self.start_order(services);
            out.reverse();
            return out;
        }
        Order {
            start: self.stop.clone(),
            stop: vec![],
        }
        .start_order(services)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(groups: &[(&str, &str)], services: &[(&str, &str)]) -> Placement {
        Placement {
            groups: groups
                .iter()
                .map(|(a, b)| ((*a).into(), (*b).into()))
                .collect(),
            services: services
                .iter()
                .map(|(a, b)| ((*a).into(), (*b).into()))
                .collect(),
        }
    }

    #[test]
    fn placement_own_then_placed_then_default() {
        let s = placement(&[("data", "cloud")], &[("db", "home")]);
        assert_eq!(place("db", Some("data"), None, &s, "home"), "home");
        assert_eq!(place("cache", Some("data"), None, &s, "home"), "cloud");
        assert_eq!(place("web", Some("apps"), None, &s, "home"), "home");
        assert_eq!(place("web", Some("data"), Some("edge"), &s, "home"), "edge");
    }

    fn svc(name: &str, group: Option<&str>) -> Service {
        Service {
            id: NodeId::new("a", name),
            description: Text::default(),
            group: group.map(str::to_owned),
            layer: None,
            icon: None,
            criticality: None,
            tags: vec![],
            attributes: BTreeMap::new(),
            protected: false,
            optional: false,
            runs: vec![],
            in_stage: true,
            workload: name.into(),
            scale: Scale::default(),
            ports: BTreeMap::new(),
            endpoints: vec![],
            health: None,
            requires: Requires::default(),
            links: BTreeMap::new(),
            about: About::default(),
            volumes: vec![],
            networks: vec![],
            relations: vec![],
            observability: Value::Null,
            expose: Value::Null,
            supervised: true,
        }
    }

    #[test]
    fn start_and_stop_order() {
        let (db, web, cache) = (
            svc("db", Some("data")),
            svc("web", None),
            svc("cache", Some("data")),
        );
        let order = Order {
            start: vec!["data".into(), "web".into()],
            stop: vec![],
        };
        let names = |v: Vec<&Service>| v.iter().map(|s| s.id.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(order.start_order(&[&web, &db, &cache])),
            ["cache", "db", "web"]
        );
        assert_eq!(
            names(order.stop_order(&[&web, &db, &cache])),
            ["web", "db", "cache"]
        );
    }

    #[test]
    fn scale_bounds() {
        let s = Scale { min: 1, max: 3 };
        assert!(s.scalable() && s.allows(2) && !s.allows(4) && !s.allows(0));
        assert!(!Scale::default().scalable());
    }
}
