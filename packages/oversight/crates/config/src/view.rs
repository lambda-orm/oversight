//! A view as it is written (§6.8): in a file of its own that the scenario names, or in the scenario. Its `layout` is how it is
//! drawn; the UI writes it there.
use std::path::{Path, PathBuf};

use oversight_domain::{Selector, Text, View, ViewLayer};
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
