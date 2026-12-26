//! The views (docs/OVERSIGHT.md §6.8): which services each one shows, in which layers, and how it is drawn. A view with a
//! file is read again on every request, as the layouts are: an edit by hand shows at the next load. What the UI arranges is
//! written in the view's file, under `layout`, and nothing else of it is touched.
//!
//! A view is a way of seeing, never a permission: what a credential may read is said by its permissions.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use oversight_config::{Definition, ViewSource, parse_view, parse_yaml, read_view};
use oversight_domain::{Catalog, Text, View};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};
use crate::layouts::{LayoutStore, emit_layout};
use crate::oversight::{AllStats, Topology, TopologyLayer};
use crate::status::{Caller, Status};

/// The view shown at first. There is always one: if the scenario doesn't declare it, it is everything by its layers.
pub const DEFAULT: &str = "default";

/// What `default` was called when it couldn't be declared: whoever asks for it gets that one.
const BEFORE: &str = "layers";

/// A view, as the list has it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ViewInfo {
    pub name: String,
    pub title: Text,
    pub description: Text,
    /// The one shown at first.
    pub default: bool,
}

pub struct Views {
    catalog: Catalog,
    declared: Vec<ViewSource>,
    definition: Definition,
}

/// What a view shows of the catalog: each node and its layer in it.
struct Shown {
    nodes: BTreeMap<String, Option<String>>,
    view: View,
}

impl Views {
    pub fn new(catalog: Catalog, declared: Vec<ViewSource>) -> Self {
        Self {
            catalog,
            declared,
            definition: Definition::default(),
        }
    }

    /// With what else the scenario defines.
    #[must_use]
    pub fn with_definition(mut self, definition: Definition) -> Self {
        self.definition = definition;
        self
    }

    /// The stage and its sources, where each signal is, the networks and the volumes. Where a signal is, only to who may read the telemetry.
    pub fn definition(&self, caller: &Caller) -> AppResult<Definition> {
        may(caller)?;
        let mut definition = self.definition.clone();
        if !(caller.local || caller.may("telemetry")) {
            for source in &mut definition.observability {
                source.url = None;
            }
        }
        Ok(definition)
    }

    pub fn list(&self, caller: &Caller) -> AppResult<Vec<ViewInfo>> {
        may(caller)?;
        let everything = self.declared(DEFAULT).is_none().then(|| ViewInfo {
            name: DEFAULT.into(),
            title: Text::ByLanguage(BTreeMap::from([
                ("en".into(), "Everything".into()),
                ("es".into(), "Todo".into()),
            ])),
            description: Text::default(),
            default: true,
        });
        let declared = self.declared.iter().map(|declared| {
            // broken since it was loaded: as it was
            let now = self.read(&declared.view.name);
            let view = now.map_or_else(|_| declared.view.clone(), |v| v.view);
            ViewInfo {
                default: view.name == DEFAULT,
                name: view.name,
                title: view.title,
                description: view.description,
            }
        });
        Ok(everything.into_iter().chain(declared).collect())
    }

    /// Only what a view shows, with its layers in the place of the ones of the scenario.
    pub fn topology(&self, view: &str, mut t: Topology) -> AppResult<Topology> {
        let shown = self.shown(view)?;
        t.nodes.retain_mut(|n| match shown.nodes.get(&n.id) {
            Some(group) => {
                if shown.layered() {
                    n.layer.clone_from(group);
                }
                true
            }
            None => false,
        });
        t.relations
            .retain(|r| shown.nodes.contains_key(&r.from) && shown.nodes.contains_key(&r.to));
        if shown.layered() {
            t.layers = self.layers(&shown.view);
        }
        if !shown.everything() || shown.layered() {
            t.layers
                .retain(|l| t.nodes.iter().any(|n| n.layer.as_ref() == Some(&l.id)));
        }
        Ok(t)
    }

    /// The same of the status. What the platform has and the scenario doesn't declare is only of a view of everything.
    pub fn status(&self, view: &str, mut s: Status) -> AppResult<Status> {
        let shown = self.shown(view)?;
        let named = self.layers(&shown.view);
        s.services.retain_mut(|x| match shown.nodes.get(&x.id) {
            Some(group) => {
                if shown.layered() {
                    x.layer.clone_from(group);
                    x.layer_name = named
                        .iter()
                        .find(|l| Some(&l.id) == group.as_ref())
                        .map(|l| l.name.clone());
                }
                true
            }
            None => false,
        });
        if shown.layered() {
            // in the order of the layers, what is in none of them last
            let layers = &shown.view.layers;
            s.services.sort_by_key(|x| {
                let of = |name: &String| layers.iter().position(|g| g.name == *name);
                x.layer.as_ref().and_then(of).unwrap_or(usize::MAX)
            });
        }
        if !shown.everything() {
            s.undeclared.clear();
        }
        Ok(s)
    }

    pub fn stats(&self, view: &str, (mut stats, mut errors): AllStats) -> AppResult<AllStats> {
        let shown = self.shown(view)?;
        stats.retain(|id, _| shown.nodes.contains_key(id));
        errors.retain(|id, _| shown.nodes.contains_key(id));
        Ok((stats, errors))
    }

    fn layers(&self, view: &View) -> Vec<TopologyLayer> {
        let layer = |name: &str| self.catalog.layers.iter().find(|l| l.id == name);
        view.layers
            .iter()
            .zip(1..)
            .map(|(g, order)| TopologyLayer {
                id: g.name.clone(),
                name: g
                    .title
                    .clone()
                    .or_else(|| layer(&g.name).map(|l| l.name.clone()))
                    .unwrap_or_else(|| Text::Plain(g.name.clone())),
                order,
                description: g.description.clone(),
            })
            .collect()
    }

    fn shown(&self, name: &str) -> AppResult<Shown> {
        let view = self.read(name)?.view;
        let nodes = view
            .shown(&self.catalog)
            .into_iter()
            .map(|(id, group)| (id.to_string(), group.map(|g| g.name.clone())))
            .collect();
        Ok(Shown { nodes, view })
    }

    /// `layers` is `default`, unless the scenario has a view called so.
    fn name_of<'a>(&self, name: &'a str) -> &'a str {
        if name == BEFORE && self.declared(BEFORE).is_none() {
            DEFAULT
        } else {
            name
        }
    }

    fn declared(&self, name: &str) -> Option<&ViewSource> {
        self.declared.iter().find(|v| v.view.name == name)
    }

    /// A view as it is now.
    fn read(&self, name: &str) -> AppResult<ViewSource> {
        let name = self.name_of(name);
        match self.declared(name) {
            Some(ViewSource {
                file: Some(file), ..
            }) => read_view(name, file).map_err(AppError::Storage),
            Some(v) => Ok(v.clone()),
            None if name == DEFAULT => parse_view(name, &Value::Null).map_err(AppError::Storage),
            None => Err(AppError::NotFound(format!("view `{name}`"))),
        }
    }
}

impl Shown {
    fn everything(&self) -> bool {
        self.view.services.is_empty()
    }

    fn layered(&self) -> bool {
        !self.view.layers.is_empty()
    }
}

fn may(caller: &Caller) -> AppResult<()> {
    if caller.local || caller.may("read") {
        Ok(())
    } else {
        Err(AppError::Forbidden("views: permission `read`".into()))
    }
}

/// The layouts of the views with a file, in it; the ones of the rest, in another store. What a view of the scenario says in its
/// `layout` holds until somebody saves another.
pub struct ViewLayoutStore {
    views: Arc<Views>,
    rest: Box<dyn LayoutStore>,
    lock: Mutex<()>,
}

impl ViewLayoutStore {
    pub fn new(views: Arc<Views>, rest: Box<dyn LayoutStore>) -> Self {
        Self {
            views,
            rest,
            lock: Mutex::new(()),
        }
    }

    fn file(&self, view: &str) -> Option<&Path> {
        self.views.declared(view)?.file.as_deref()
    }

    fn write(&self, view: &str, file: &Path, layout: Option<&Map<String, Value>>) -> AppResult<()> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::Storage("layouts".into()))?;
        let err = |e: String| AppError::Storage(format!("{}: {e}", file.display()));
        let before = std::fs::read_to_string(file).map_err(|e| err(e.to_string()))?;
        let after = with_layout(&before, layout).map_err(err)?;
        if after == before {
            return Ok(());
        }
        // it has to be the same view
        let block = parse_yaml(&after).map_err(err)?;
        parse_view(view, &block).map_err(err)?;
        // in its place: the file is of who writes it by hand, and stays theirs
        std::fs::write(file, &after).map_err(|e| {
            let _ = std::fs::write(file, &before);
            err(e.to_string())
        })
    }
}

impl LayoutStore for ViewLayoutStore {
    fn get(&self, view: &str) -> AppResult<Option<Value>> {
        let view = self.views.name_of(view);
        match self.views.declared(view) {
            Some(v) if v.file.is_some() => {
                let _guard = self
                    .lock
                    .lock()
                    .map_err(|_| AppError::Storage("layouts".into()))?;
                Ok(self.views.read(view)?.layout)
            }
            Some(v) => Ok(self.rest.get(view)?.or_else(|| v.layout.clone())),
            // what was saved when it was called `layers`
            None if view == DEFAULT => match self.rest.get(view)? {
                None => self.rest.get(BEFORE),
                saved => Ok(saved),
            },
            None => self.rest.get(view),
        }
    }

    fn put(&self, view: &str, layout: &Value) -> AppResult<()> {
        let view = self.views.name_of(view);
        match self.file(view) {
            Some(file) => self.write(view, file, layout.as_object()),
            None => self.rest.put(view, layout),
        }
    }

    fn delete(&self, view: &str) -> AppResult<()> {
        let view = self.views.name_of(view);
        match self.file(view) {
            Some(file) => self.write(view, file, None),
            None if view == DEFAULT => {
                self.rest.delete(BEFORE)?;
                self.rest.delete(view)
            }
            None => self.rest.delete(view),
        }
    }
}

/// The text of a view with another `layout`, or without it: the rest stays as it is written, its comments too. An error if
/// it can't be so (a view written in one line).
fn with_layout(text: &str, layout: Option<&Map<String, Value>>) -> Result<String, String> {
    let block = layout.map(emit_layout).unwrap_or_default();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len() + block.len());
    match lines.iter().position(|l| l.starts_with("layout:")) {
        None => {
            out.push_str(text);
            if !block.is_empty() && !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&block);
        }
        Some(at) => {
            let mut end = lines[at + 1..]
                .iter()
                .position(|l| !l.starts_with([' ', '\t', '#', '\n', '\r']))
                .map_or(lines.len(), |n| at + 1 + n);
            // the comments and blank lines before what follows are of it
            while end > at + 1 && lines[end - 1].starts_with(['#', '\n', '\r']) {
                end -= 1;
            }
            out.extend(lines[..at].iter().copied());
            out.push_str(&block);
            out.extend(lines[end..].iter().copied());
        }
    }
    let rest = |text: &str| -> Result<(Value, Option<Value>), String> {
        let mut v = parse_yaml(text)?;
        let layout = v.as_object_mut().and_then(|m| m.remove("layout"));
        Ok((v, layout))
    };
    let (before, after) = (rest(text)?, rest(&out));
    match after {
        Ok((view, written)) if view == before.0 && same(written.as_ref(), layout) => Ok(out),
        _ => Err("its `layout` can't be written: put it in a block of its own (layout: at the start of a line)".into()),
    }
}

/// Whether the layout read is the one written (1.0 and 1 are the same number).
fn same(read: Option<&Value>, written: Option<&Map<String, Value>>) -> bool {
    fn eq(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
            (Value::Array(a), Value::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| eq(a, b))
            }
            (Value::Object(a), Value::Object(b)) => {
                a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| eq(a, b)))
            }
            _ => a == b,
        }
    }
    match (read, written) {
        (None, None) => true,
        (Some(Value::Object(a)), Some(b)) => {
            a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| eq(a, b)))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::layouts::MemoryLayoutStore;

    const VIEW: &str = "# what the team sees\nname: team   # its name\nservices: [api, db]\n";

    fn layout() -> Map<String, Value> {
        json!({ "grid": { "apps": { "x": 0, "y": 0, "w": 6.0, "direction": "vertical" } }, "nodes": { "a/api": [1, 2.5] } })
            .as_object()
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn only_the_layout_of_a_file_changes() {
        let l = layout();
        let added = with_layout(VIEW, Some(&l)).unwrap_or_default();
        assert!(added.starts_with(VIEW), "{added}");
        assert!(
            added.contains("\nlayout:\n  grid:\n    apps: { direction: vertical,"),
            "{added}"
        );
        assert_eq!(with_layout(&added, None).as_deref(), Ok(VIEW));
        // in the middle, with what follows and its comment
        let middle = format!(
            "layout:\n  direction: down\n  # of the layout\n\n# of the groups\ngroups: [apps]\n{VIEW}"
        );
        let changed = with_layout(&middle, Some(&l)).unwrap_or_default();
        assert!(
            changed.ends_with(&format!("\n# of the groups\ngroups: [apps]\n{VIEW}")),
            "{changed}"
        );
        assert!(!changed.contains("direction: down"));
        // without a last newline
        let bare = with_layout("services: [api]", Some(&l)).unwrap_or_default();
        assert!(bare.starts_with("services: [api]\nlayout:\n"), "{bare}");
    }

    #[test]
    fn what_cant_be_written_is_refused() {
        let l = layout();
        for text in [
            "{ services: [api] }",
            "\"layout\": { direction: down }\nservices: [api]\n",
            "services: [api",
        ] {
            assert!(with_layout(text, Some(&l)).is_err(), "{text}");
        }
    }

    #[test]
    fn there_is_always_a_default_view() {
        let names = |declared: &[&str]| -> Vec<(String, bool)> {
            let declared = declared.iter().map(|n| parse_view(n, &Value::Null));
            let views = Views::new(
                Catalog::default(),
                declared.filter_map(Result::ok).collect(),
            );
            let list = views.list(&Caller::local()).unwrap_or_default();
            assert!(views.read(DEFAULT).is_ok() && views.read(BEFORE).is_ok());
            list.into_iter().map(|v| (v.name, v.default)).collect()
        };
        let of = |name: &str, default: bool| (name.to_owned(), default);
        assert_eq!(names(&[]), [of(DEFAULT, true)]);
        assert_eq!(names(&["team"]), [of(DEFAULT, true), of("team", false)]);
        assert_eq!(
            names(&["team", DEFAULT]),
            [of("team", false), of(DEFAULT, true)]
        );
    }

    #[test]
    fn each_layout_goes_to_its_place() {
        let dir = std::env::temp_dir().join(format!("oversight-views-{}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let file = dir.join("team.yaml");
        assert!(std::fs::write(&file, VIEW).is_ok());
        let read = |name: &str, block: Value| parse_view(name, &block);
        let declared = [
            read_view("team", &file),
            read("inline", json!({ "layout": { "direction": "down" } })),
        ];
        let views = Views::new(
            Catalog::default(),
            declared.into_iter().filter_map(Result::ok).collect(),
        );
        let store = ViewLayoutStore::new(Arc::new(views), Box::new(MemoryLayoutStore::default()));
        let l = Value::Object(layout());
        assert_eq!(store.get("team").ok().flatten(), None);
        assert!(store.put("team", &l).is_ok());
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(
            text.starts_with(VIEW) && text.contains("a/api: [1, 2.5]"),
            "{text}"
        );
        assert!(same(
            store.get("team").ok().flatten().as_ref(),
            Some(&layout())
        ));
        assert!(store.delete("team").is_ok());
        assert_eq!(std::fs::read_to_string(&file).unwrap_or_default(), VIEW);
        // one of the scenario has its own until another is saved
        let own = json!({ "direction": "down" });
        assert_eq!(store.get("inline").ok().flatten(), Some(own.clone()));
        assert!(store.put("inline", &l).is_ok());
        assert_eq!(store.get("inline").ok().flatten(), Some(l.clone()));
        assert!(store.delete("inline").is_ok());
        assert_eq!(store.get("inline").ok().flatten(), Some(own));
        assert!(store.put(BEFORE, &l).is_ok());
        assert_eq!(store.get(DEFAULT).ok().flatten(), Some(l));
        assert!(store.delete(DEFAULT).is_ok());
        assert_eq!(store.get(BEFORE).ok().flatten(), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
