//! The volumes a service keeps its data in (`domain.volumes`, §4.9), what each one is on the platform
//! (`infrastructure.volumeMappings`) and the networks the services belong to (`infrastructure.networks`).
use std::collections::BTreeMap;

use oversight_domain::{Catalog, NodeId, Selector, Text, VolumeTarget, chosen};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Problems, entries};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeInfo {
    pub name: String,
    pub title: Text,
    pub description: Text,
    /// What it is on the platform, if `volumeMappings` says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mapped: Option<VolumeTarget>,
    /// The services that use it.
    pub services: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NetworkInfo {
    pub name: String,
    pub title: Text,
    pub description: Text,
    /// What the platform calls it.
    pub network: String,
    /// The services that belong to it.
    pub services: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeDoc {
    #[serde(default)]
    name: Option<Text>,
    #[serde(default)]
    description: Text,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NetworkDoc {
    #[serde(default)]
    name: Option<Text>,
    #[serde(default)]
    description: Text,
    #[serde(default)]
    network: Option<String>,
    /// Chosen as in a view; without them, all.
    #[serde(default)]
    services: Value,
}

/// What a volume is: its source, or a map with its type too.
#[derive(Deserialize)]
#[serde(untagged)]
enum TargetDoc {
    Source(String),
    Whole(VolumeTarget),
}

/// Joins the volumes, their mappings and the networks to the services of the catalog.
pub(crate) fn attach(
    doc: &Value,
    catalog: &mut Catalog,
    p: &mut Problems,
) -> (Vec<VolumeInfo>, Vec<NetworkInfo>) {
    let mut volumes: BTreeMap<String, VolumeInfo> = entries::<VolumeDoc>(doc, "volumes", p)
        .into_iter()
        .map(|(name, v)| {
            let info = VolumeInfo {
                title: v.name.unwrap_or_else(|| Text::Plain(name.clone())),
                description: v.description,
                mapped: None,
                services: vec![],
                name: name.clone(),
            };
            (name, info)
        })
        .collect();
    for (name, target) in entries::<TargetDoc>(doc, "volumeMappings", p) {
        match volumes.get_mut(&name) {
            Some(volume) => {
                volume.mapped = Some(match target {
                    TargetDoc::Source(source) => VolumeTarget { kind: None, source },
                    TargetDoc::Whole(whole) => whole,
                });
            }
            None => p.warn(
                format!("volumeMappings.{name}"),
                "no volume of the domain is called so: left out",
            ),
        }
    }
    for s in catalog.services.values_mut() {
        let id = s.id.to_string();
        s.volumes.retain_mut(|used| {
            let Some(volume) = volumes.get_mut(&used.name) else {
                p.warn(
                    format!("services.{}.volumes", s.id.name),
                    format!("unknown volume `{}`: left out", used.name),
                );
                return false;
            };
            used.mapped.clone_from(&volume.mapped);
            if !volume.services.contains(&id) {
                volume.services.push(id.clone());
            }
            true
        });
    }
    let mut networks = vec![];
    for (name, n) in entries::<NetworkDoc>(doc, "networks", p) {
        let list = match Selector::list(&n.services) {
            Ok(list) => list,
            Err(e) => {
                p.warn(
                    format!("networks.{name}.services"),
                    format!("{e}: left out"),
                );
                continue;
            }
        };
        let its: Vec<NodeId> = catalog
            .facts()
            .filter(|(id, f)| catalog.services.contains_key(*id) && chosen(&list, f))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &its {
            if let Some(s) = catalog.services.get_mut(id) {
                s.networks.push(name.clone());
            }
        }
        networks.push(NetworkInfo {
            title: n.name.unwrap_or_else(|| Text::Plain(name.clone())),
            description: n.description,
            network: n.network.unwrap_or_else(|| name.clone()),
            services: its.iter().map(ToString::to_string).collect(),
            name,
        });
    }
    (volumes.into_values().collect(), networks)
}
