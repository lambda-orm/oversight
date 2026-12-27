//! The known services, embedded in the binary: a YAML per category in `catalog/`, with its logos (docs/OVERSIGHT.md §5.4).
use std::collections::BTreeMap;

use oversight_application::{KnownCategory, KnownService, KnownServices};
use oversight_domain::{Health, License, PortNote, Text};
use serde::Deserialize;

/// Each category, in the order they are shown.
const CATALOG: &[(&str, &str)] = &[
    ("databases", include_str!("../catalog/databases.yaml")),
    ("cache", include_str!("../catalog/cache.yaml")),
    ("search", include_str!("../catalog/search.yaml")),
    ("messaging", include_str!("../catalog/messaging.yaml")),
    ("gateways", include_str!("../catalog/gateways.yaml")),
    ("identity", include_str!("../catalog/identity.yaml")),
    ("secrets", include_str!("../catalog/secrets.yaml")),
    (
        "observability",
        include_str!("../catalog/observability.yaml"),
    ),
    ("storage", include_str!("../catalog/storage.yaml")),
    ("automation", include_str!("../catalog/automation.yaml")),
    ("analytics", include_str!("../catalog/analytics.yaml")),
    ("devops", include_str!("../catalog/devops.yaml")),
    ("platform", include_str!("../catalog/platform.yaml")),
    ("ai", include_str!("../catalog/ai.yaml")),
    ("applications", include_str!("../catalog/applications.yaml")),
    ("iot", include_str!("../catalog/iot.yaml")),
    ("lambdaorm", include_str!("../catalog/lambdaorm.yaml")),
];

const ICONS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/icons.rs"));

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CategoryFile {
    category: String,
    title: Text,
    services: Vec<ServiceEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ServiceEntry {
    name: String,
    title: String,
    description: Text,
    license: String,
    #[serde(default)]
    site_url: Option<String>,
    #[serde(default)]
    repository_url: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    protocols: Vec<String>,
    ports: BTreeMap<u16, PortNote>,
    #[serde(default)]
    health: Option<Health>,
    #[serde(default)]
    data: Option<String>,
}

/// The catalogue this version of oversight comes with.
pub struct Embedded {
    categories: Vec<KnownCategory>,
    services: Vec<KnownService>,
}

impl Embedded {
    pub fn open() -> Result<Self, String> {
        let icons: BTreeMap<&str, &str> = ICONS.iter().copied().collect();
        let mut out = Self {
            categories: vec![],
            services: vec![],
        };
        for (file, text) in CATALOG {
            let read: CategoryFile =
                serde_saphyr::from_str(text).map_err(|e| format!("known services, {file}: {e}"))?;
            let category = read.category;
            out.services
                .extend(read.services.into_iter().map(|s| KnownService {
                    category: category.clone(),
                    icon: icons.get(s.name.as_str()).map(|i| (*i).to_owned()),
                    name: s.name,
                    title: s.title,
                    description: s.description,
                    license: License {
                        name: s.license,
                        url: None,
                    },
                    site_url: s.site_url,
                    repository_url: s.repository_url,
                    tags: s.tags,
                    protocols: s.protocols,
                    ports: s.ports,
                    health: s.health,
                    data: s.data,
                }));
            out.categories.push(KnownCategory {
                name: category,
                title: read.title,
            });
        }
        Ok(out)
    }
}

impl KnownServices for Embedded {
    fn categories(&self) -> &[KnownCategory] {
        &self.categories
    }

    fn services(&self) -> &[KnownService] {
        &self.services
    }
}
