//! A view as it is written (§6.8): in a file of its own that the scenario names, or in the scenario. Its `layout` is how it is
//! drawn; the UI writes it there.
use std::path::{Path, PathBuf};

use oversight_domain::{Aspect, RoleItem, Selector, Text, View, ViewLayer, ViewRole};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewDoc {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<Text>,
    #[serde(default)]
    description: Text,
    #[serde(default)]
    services: Value,
    /// `groups` is what it was called in 0.7.0.
    #[serde(default, alias = "groups")]
    layers: Vec<Value>,
    #[serde(default)]
    roles: Vec<RoleDoc>,
    #[serde(default)]
    layout: Option<Map<String, Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayerDoc {
    name: String,
    #[serde(default)]
    title: Option<Text>,
    #[serde(default)]
    description: Text,
    #[serde(default)]
    services: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleDoc {
    name: String,
    #[serde(default)]
    title: Option<Text>,
    #[serde(default)]
    description: Text,
    /// None: everything of each service.
    #[serde(default)]
    see: Option<Value>,
    /// None: all that the view shows.
    #[serde(default)]
    services: Option<Value>,
}

/// A view and how it is drawn, if somebody arranged it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ViewSource {
    pub view: View,
    pub layout: Option<Value>,
    /// Its file, if it has one.
    pub file: Option<PathBuf>,
}

/// A view's name: also a segment of a URL.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// What a role is named by: `view.role`.
pub fn role_name(name: &str) -> Option<(&str, &str)> {
    name.rsplit_once('.')
        .filter(|(view, role)| !view.is_empty() && !role.is_empty())
}

fn roles(docs: Vec<RoleDoc>) -> Result<Vec<ViewRole>, String> {
    let mut roles: Vec<ViewRole> = vec![];
    for r in docs {
        // the dot separates it from its view
        if !valid_name(&r.name) || r.name.contains('.') {
            return Err(format!("roles: `{}`: letters, digits, `-` and `_`", r.name));
        }
        if roles.iter().any(|x| x.name == r.name) {
            return Err(format!("roles: `{}` is twice", r.name));
        }
        let at = |e: String| format!("roles.{}.services: {e}", r.name);
        let services = match &r.services {
            None => vec![],
            Some(list) => RoleItem::list(list).map_err(at)?,
        };
        // it says what may be seen: that a list left empty shows everything would be a surprise
        if r.services.is_some() && services.is_empty() {
            return Err(at("it is empty: without the key, all of the view".into()));
        }
        let see = r.see.as_ref().map(Aspect::list).transpose();
        roles.push(ViewRole {
            see: see.map_err(|e| format!("roles.{}.{e}", r.name))?,
            title: r.title.unwrap_or_else(|| Text::Plain(r.name.clone())),
            description: r.description,
            services,
            name: r.name,
        });
    }
    Ok(roles)
}

/// The view `name` from its block. A `name` in it has to be the same.
pub fn parse_view(name: &str, block: &Value) -> Result<ViewSource, String> {
    let doc: ViewDoc = match block {
        Value::Null => ViewDoc::default(),
        v => serde_json::from_value(v.clone()).map_err(|e| e.to_string())?,
    };
    if doc.name.as_deref().is_some_and(|n| n != name) {
        return Err(format!(
            "its name is `{}`, not `{name}`",
            doc.name.unwrap_or_default()
        ));
    }
    let services = Selector::list(&doc.services).map_err(|e| format!("services: {e}"))?;
    let mut layers: Vec<ViewLayer> = vec![];
    for g in &doc.layers {
        let g = match g.as_str() {
            Some(name) => LayerDoc {
                name: name.to_owned(),
                title: None,
                description: Text::default(),
                services: Value::Null,
            },
            None => serde_json::from_value(g.clone()).map_err(|e| format!("layers: {e}"))?,
        };
        if layers.iter().any(|x| x.name == g.name) {
            return Err(format!("layers: `{}` is twice", g.name));
        }
        layers.push(ViewLayer {
            services: Selector::list(&g.services)
                .map_err(|e| format!("layers.{}.services: {e}", g.name))?,
            name: g.name,
            title: g.title,
            description: g.description,
        });
    }
    Ok(ViewSource {
        view: View {
            title: doc.title.unwrap_or_else(|| Text::Plain(name.to_owned())),
            name: name.to_owned(),
            description: doc.description,
            services,
            layers,
            roles: roles(doc.roles)?,
        },
        layout: doc.layout.map(Value::Object),
        file: None,
    })
}

/// The view `name` from its file.
pub fn read_view(name: &str, file: &Path) -> Result<ViewSource, String> {
    let at = |e: String| format!("{}: {e}", file.display());
    let text = std::fs::read_to_string(file).map_err(|e| at(e.to_string()))?;
    let block = crate::yaml::parse(&text).map_err(at)?;
    if !block.is_object() {
        return Err(at("not a map".into()));
    }
    let mut view = parse_view(name, &block).map_err(at)?;
    view.file = Some(file.to_owned());
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_looks_at_it() {
        let of = |roles: &str| {
            let text = format!("name: v\nroles: {roles}\n");
            crate::parse_yaml(&text).and_then(|v| parse_view("v", &v))
        };
        let v = of("[{ name: dev, services: [web] }, { name: all, title: { en: All, es: Todo } }]");
        let v = v.map(|v| v.view.roles).unwrap_or_default();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].services.len(), v[1].services.len()), (1, 0));
        assert_eq!(v[0].title, Text::Plain("dev".into()));
        for wrong in [
            "[{ name: a.b }]",
            "[{ name: dev }, { name: dev }]",
            "[{ name: dev, services: [] }]",
            "[{ name: dev, sees: [web] }]",
            "[{ title: x }]",
        ] {
            assert!(of(wrong).is_err(), "{wrong}");
        }
        assert_eq!(role_name("a.b.dev"), Some(("a.b", "dev")));
        assert_eq!(role_name("dev"), None);
    }
}
