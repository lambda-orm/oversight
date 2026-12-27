//! The known services: what people commonly run, described once, so that a service of the scenario starts from one of them
//! (docs/OVERSIGHT.md §5.4). Where they come from is behind a port.
use std::collections::BTreeMap;

use oversight_domain::{Health, License, NodeId, PortNote, Text};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::status::Caller;

/// The most services one page has.
const MAX_PAGE: usize = 100;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KnownCategory {
    pub name: String,
    pub title: Text,
}

/// A service as its official image is by default.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownService {
    pub name: String,
    pub title: String,
    pub category: String,
    pub description: Text,
    pub license: License,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository_url: Option<String>,
    pub tags: Vec<String>,
    pub protocols: Vec<String>,
    pub ports: BTreeMap<u16, PortNote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health: Option<Health>,
    /// Where it keeps its data: what a volume is mounted on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// Its logo, an SVG.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// The catalogue, wherever it is kept.
pub trait KnownServices: Send + Sync {
    fn categories(&self) -> &[KnownCategory];
    fn services(&self) -> &[KnownService];
}

/// What is asked of the catalogue; what isn't said doesn't filter.
#[derive(Clone, Debug, Default)]
pub struct KnownFilter {
    /// In its name, title, description, tags or protocols (case ignored).
    pub text: Option<String>,
    pub category: Option<String>,
    pub offset: usize,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct KnownPage {
    /// How many there are, before the page is cut.
    pub total: usize,
    pub categories: Vec<KnownCategory>,
    pub services: Vec<KnownService>,
}

/// The use cases over the catalogue.
pub struct Known {
    catalogue: Box<dyn KnownServices>,
}

impl Known {
    pub fn new(catalogue: Box<dyn KnownServices>) -> Self {
        Self { catalogue }
    }

    /// A page of the ones that pass the filter, in the order of the catalogue.
    pub fn list(&self, filter: &KnownFilter, caller: &Caller) -> AppResult<KnownPage> {
        readable(caller)?;
        let categories = self.catalogue.categories();
        if let Some(asked) = &filter.category
            && !categories.iter().any(|c| c.name == *asked)
        {
            return Err(AppError::NotFound(format!("the category `{asked}`")));
        }
        let text = filter.text.as_deref().unwrap_or_default().to_lowercase();
        let found: Vec<&KnownService> = self
            .catalogue
            .services()
            .iter()
            .filter(|s| filter.category.as_ref().is_none_or(|c| s.category == *c))
            .filter(|s| s.has(&text))
            .collect();
        Ok(KnownPage {
            total: found.len(),
            categories: categories.to_vec(),
            services: found
                .into_iter()
                .skip(filter.offset)
                .take(filter.limit.unwrap_or(MAX_PAGE).min(MAX_PAGE))
                .cloned()
                .collect(),
        })
    }

    /// One of them, and `definition`: what goes in `domain.services` for a service called `called` (by default, as it is known).
    pub fn get(&self, name: &str, called: Option<&str>, caller: &Caller) -> AppResult<Value> {
        readable(caller)?;
        let service = self
            .catalogue
            .services()
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| AppError::NotFound(format!("the known service `{name}`")))?;
        let called = called.unwrap_or(name);
        if !NodeId::valid_part(called) {
            return Err(AppError::Invalid(format!("`{called}` isn't a name")));
        }
        Ok(json!({ "service": service, "definition": service.definition(called) }))
    }
}

fn readable(caller: &Caller) -> AppResult<()> {
    if caller.may("read") {
        Ok(())
    } else {
        Err(AppError::Forbidden("this credential may not read".into()))
    }
}

impl KnownService {
    fn has(&self, text: &str) -> bool {
        let described = match &self.description {
            Text::Plain(t) => vec![t.as_str()],
            Text::ByLanguage(all) => all.values().map(String::as_str).collect(),
        };
        text.is_empty()
            || [self.name.as_str(), self.title.as_str()]
                .into_iter()
                .chain(described)
                .chain(self.tags.iter().map(String::as_str))
                .chain(self.protocols.iter().map(String::as_str))
                .any(|t| t.to_lowercase().contains(text))
    }

    /// As it is written in the scenario. Its volume isn't there: a volume is declared apart, with a name of its own.
    fn definition(&self, called: &str) -> Value {
        let mut out = json!({
            "name": called,
            "description": self.description,
            "license": self.license,
            "protocols": self.protocols,
            "ports": self.ports,
        });
        let endpoints = self.endpoints(called);
        for (key, value) in [
            ("siteUrl", json!(self.site_url)),
            ("repositoryUrl", json!(self.repository_url)),
            ("tags", json!(self.tags)),
            ("health", json!(self.health)),
            ("endpoints", json!(endpoints)),
        ] {
            if !value.is_null() && value != json!([]) {
                out[key] = value;
            }
        }
        out
    }

    /// The ports a browser may open, by the name of the service in its network.
    fn endpoints(&self, called: &str) -> Vec<Value> {
        self.ports
            .iter()
            .filter_map(|(port, note)| {
                let scheme = note
                    .protocol
                    .as_deref()
                    .filter(|p| matches!(*p, "http" | "https"))?;
                let name = note.name.as_deref().unwrap_or(scheme);
                let (scheme, protocol) = match name {
                    "websocket" => ("ws", "websocket"),
                    _ => (scheme, "http"),
                };
                Some(json!({
                    "name": name,
                    "url": format!("{scheme}://{called}:{port}"),
                    "protocol": protocol,
                }))
            })
            .collect()
    }
}
