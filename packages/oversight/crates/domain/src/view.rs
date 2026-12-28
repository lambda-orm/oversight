//! The views (§6.8): which services and nodes one shows, in which layers, and which of them each of its roles sees. Also how a
//! network says which services it has.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog::{Catalog, Node, Service};
use crate::id::NodeId;
use crate::text::Text;

/// What may be seen of a service besides that it is there and how it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Aspect {
    Logs,
    Metrics,
    Traces,
    Alerts,
    /// What it uses now: its processor, its memory…
    Resources,
}

pub type Aspects = BTreeSet<Aspect>;

impl Aspect {
    pub const ALL: [Self; 5] = [
        Self::Logs,
        Self::Metrics,
        Self::Traces,
        Self::Alerts,
        Self::Resources,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Logs => "logs",
            Self::Metrics => "metrics",
            Self::Traces => "traces",
            Self::Alerts => "alerts",
            Self::Resources => "resources",
        }
    }

    pub fn all() -> Aspects {
        Self::ALL.into()
    }

    /// `see: [logs, metrics]`. An empty one is an answer: only its state.
    pub fn list(v: &Value) -> Result<Aspects, String> {
        let known = Self::ALL.map(Self::name).join(", ");
        let wrong = || format!("see: a list of {known}");
        let find = |v: &Value| Self::ALL.into_iter().find(|a| v.as_str() == Some(a.name()));
        let items = v.as_array().ok_or_else(wrong)?;
        items.iter().map(|v| find(v).ok_or_else(wrong)).collect()
    }
}

/// What a node is chosen by: every key given has to match. `*` in a value stands for any text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selector {
    /// Its name, or `site/name`.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub site: Option<String>,
    /// `service`, or what kind of node it is.
    #[serde(default)]
    pub kind: Option<String>,
    /// Leaves out what it matches.
    #[serde(default)]
    pub exclude: bool,
}

/// What is known of a node when it is chosen.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    pub site: &'a str,
    pub name: &'a str,
    pub group: Option<&'a str>,
    pub layer: Option<&'a str>,
    pub tags: &'a [String],
    pub kind: &'a str,
}

impl Selector {
    /// By name.
    pub fn named(name: &str) -> Self {
        Self {
            name: Some(name.to_owned()),
            ..Self::default()
        }
    }

    /// A list as it is written: each item a name, or a map of what it is chosen by.
    pub fn list(v: &Value) -> Result<Vec<Self>, String> {
        let items = match v {
            Value::Null => return Ok(vec![]),
            Value::Array(items) => items,
            _ => return Err("a list".into()),
        };
        items.iter().map(Self::parse).collect()
    }

    fn parse(v: &Value) -> Result<Self, String> {
        if let Some(name) = v.as_str() {
            return Ok(Self::named(name));
        }
        let s: Self = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        if s.keys().iter().all(|k| k.is_none()) {
            return Err("an item without name, group, layer, tag, site or kind".into());
        }
        Ok(s)
    }

    fn keys(&self) -> [Option<&str>; 6] {
        [
            self.name.as_deref(),
            self.group.as_deref(),
            self.layer.as_deref(),
            self.tag.as_deref(),
            self.site.as_deref(),
            self.kind.as_deref(),
        ]
    }

    pub fn matches(&self, f: &Facts) -> bool {
        let is = |wanted: &Option<String>, got: Option<&str>| {
            wanted
                .as_ref()
                .is_none_or(|w| got.is_some_and(|g| like(w, g)))
        };
        let name = self.name.as_ref().is_none_or(|w| match w.split_once('/') {
            Some((site, name)) => like(site, f.site) && like(name, f.name),
            None => like(w, f.name),
        });
        let tag = self
            .tag
            .as_ref()
            .is_none_or(|w| f.tags.iter().any(|t| like(w, t)));
        name && tag
            && is(&self.group, f.group)
            && is(&self.layer, f.layer)
            && is(&self.site, Some(f.site))
            && is(&self.kind, Some(f.kind))
    }
}

impl std::fmt::Display for Selector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = ["name", "group", "layer", "tag", "site", "kind"];
        let said: Vec<String> = names
            .iter()
            .zip(self.keys())
            .filter_map(|(k, v)| v.map(|v| format!("{k}: {v}")))
            .collect();
        f.write_str(&said.join(", "))
    }
}

/// Whether a list chooses a node: some item matches it and none leaves it out. Without items that choose, everything is
/// chosen.
pub fn chosen<'a>(list: impl IntoIterator<Item = &'a Selector> + Clone, f: &Facts) -> bool {
    let mut choosing = list.clone().into_iter().filter(|s| !s.exclude).peekable();
    let is_in = choosing.peek().is_none() || choosing.any(|s| s.matches(f));
    is_in && !list.into_iter().any(|s| s.exclude && s.matches(f))
}

/// A text with `*` for any text, against another.
fn like(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// A layer of a view: what is drawn together.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ViewLayer {
    pub name: String,
    pub title: Option<Text>,
    pub description: Text,
    /// What it has. Empty: the group, or the layer of the scenario, of its name.
    pub services: Vec<Selector>,
}

/// Some of the services of a role, and what it sees of them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoleItem {
    #[serde(flatten)]
    pub chosen: Selector,
    /// None: what the role says.
    pub see: Option<Aspects>,
}

impl RoleItem {
    /// As the items of a selector, that may have `see`.
    pub fn list(v: &Value) -> Result<Vec<Self>, String> {
        let items = v.as_array().ok_or("a list")?;
        items.iter().map(Self::parse).collect()
    }

    fn parse(v: &Value) -> Result<Self, String> {
        let mut v = v.clone();
        let see = v.as_object_mut().and_then(|m| m.remove("see"));
        let see = see.map(|see| Aspect::list(&see)).transpose()?;
        let chosen = Selector::parse(&v)?;
        if chosen.exclude && see.is_some() {
            return Err(format!("{chosen}: `see` of what is left out"));
        }
        Ok(Self { chosen, see })
    }
}

/// Who looks at a view: which of what it shows is seen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ViewRole {
    pub name: String,
    pub title: Text,
    pub description: Text,
    /// What it sees of its services, unless one of them says something else. None: everything.
    pub see: Option<Aspects>,
    /// Of what the view shows. Empty: all of it.
    pub services: Vec<RoleItem>,
}

impl ViewRole {
    fn has(&self, f: &Facts) -> bool {
        chosen(self.services.iter().map(|i| &i.chosen), f)
    }

    /// What it sees of one: what the last item that chooses it says, or else the role.
    fn sees(&self, f: &Facts) -> Aspects {
        let mut items = self.services.iter().rev();
        let said = items.find_map(|i| i.see.as_ref().filter(|_| i.chosen.matches(f)));
        let said = said.or(self.see.as_ref());
        said.cloned().unwrap_or_else(Aspect::all)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct View {
    pub name: String,
    pub title: Text,
    pub description: Text,
    /// What it shows. Empty: everything.
    pub services: Vec<Selector>,
    /// In their order. Empty: the ones of the scenario.
    pub layers: Vec<ViewLayer>,
    pub roles: Vec<ViewRole>,
}

impl View {
    pub fn role(&self, name: &str) -> Option<&ViewRole> {
        self.roles.iter().find(|r| r.name == name)
    }

    /// What a role sees, and what of each: only of what the view shows.
    pub fn seen_by(&self, role: &ViewRole, catalog: &Catalog) -> BTreeMap<NodeId, Aspects> {
        let facts = catalog.facts();
        facts
            .filter(|(_, f)| chosen(&self.services, f) && role.has(f))
            .map(|(id, f)| (id.clone(), role.sees(&f)))
            .collect()
    }

    /// The first of its layers that has a node.
    pub fn layer_of(&self, f: &Facts) -> Option<&ViewLayer> {
        self.layers.iter().find(|g| {
            if g.services.is_empty() {
                f.layer == Some(&g.name) || f.group == Some(&g.name)
            } else {
                chosen(&g.services, f)
            }
        })
    }

    /// The nodes it shows and, if it has layers, the one of each.
    pub fn shown<'a>(&'a self, catalog: &'a Catalog) -> Vec<(&'a NodeId, Option<&'a ViewLayer>)> {
        catalog
            .facts()
            .filter(|(_, f)| chosen(&self.services, f))
            .map(|(id, f)| (id, self.layer_of(&f)))
            .collect()
    }
}

impl Catalog {
    /// Every service and node, with what it can be chosen by.
    pub fn facts(&self) -> impl Iterator<Item = (&NodeId, Facts<'_>)> {
        let layer = |l: Option<&str>, g: Option<&str>| self.layer_of(l, g).map(|l| l.id.as_str());
        let service = move |s: &Service| layer(s.layer.as_deref(), s.group.as_deref());
        let node = move |n: &Node| layer(n.layer.as_deref(), None);
        let services = self.services.values().map(move |s| {
            let facts = Facts {
                site: &s.id.site,
                name: &s.id.name,
                group: s.group.as_deref(),
                layer: service(s),
                tags: &s.tags,
                kind: "service",
            };
            (&s.id, facts)
        });
        let nodes = self.nodes.values().map(move |n| {
            let facts = Facts {
                site: &n.id.site,
                name: &n.id.name,
                group: None,
                layer: node(n),
                tags: &[],
                kind: n.kind.name(),
            };
            (&n.id, facts)
        });
        services.chain(nodes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facts<'a>(name: &'a str, group: &'a str) -> Facts<'a> {
        Facts {
            site: "home",
            name,
            group: Some(group),
            layer: None,
            tags: &[],
            kind: "service",
        }
    }

    #[test]
    fn patterns() {
        for (pattern, text, fits) in [
            ("*", "", true),
            ("*", "any", true),
            ("api", "api", true),
            ("api", "api2", false),
            ("api*", "api2", true),
            ("*-db", "shop-db", true),
            ("*-db", "db", false),
            ("a*b*c", "a-b-b-c", true),
            ("a*a", "a", false),
            ("", "a", false),
        ] {
            assert_eq!(like(pattern, text), fits, "{pattern} {text}");
        }
    }

    #[test]
    fn a_list_chooses_and_leaves_out() {
        let list = |v: Value| Selector::list(&v).unwrap();
        let api = facts("api", "apps");
        assert!(chosen(&[], &api));
        assert!(chosen(&list(json!(["a*"])), &api));
        assert!(!chosen(&list(json!([{ "group": "data" }])), &api));
        assert!(!chosen(
            &list(json!(["*", { "name": "api", "exclude": true }])),
            &api
        ));
        // only what it leaves out: the rest is in
        let without = list(json!([{ "group": "data", "exclude": true }]));
        assert!(chosen(&without, &api) && !chosen(&without, &facts("db", "data")));
        // every key has to match
        assert!(!chosen(
            &list(json!([{ "group": "apps", "name": "web" }])),
            &api
        ));
        assert!(chosen(&list(json!(["home/api"])), &api));
        assert!(!chosen(&list(json!(["cloud/api"])), &api));
        assert!(Selector::list(&json!([{ "exclude": true }])).is_err());
        assert!(Selector::list(&json!([{ "names": "x" }])).is_err());
    }
}
