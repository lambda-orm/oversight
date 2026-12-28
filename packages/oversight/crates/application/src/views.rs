//! The views (docs/OVERSIGHT.md §6.8): which services each one shows, in which layers, and how it is drawn. A view with a
//! file is read again on every request, as the layouts are: an edit by hand shows at the next load. What the UI arranges is
//! written in the view's file, under `layout`, and nothing else of it is touched.
//!
//! A view is a way of seeing. Its **roles** say which of its services each one sees: whoever may read everything looks as one of
//! them (`Look`), and a credential that has some sees only that, in every request (`Views::limit`).
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use oversight_config::{Definition, ViewSource, parse_view, parse_yaml, read_view};
use oversight_domain::{Aspect, Aspects, Catalog, Text, View};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};
use crate::layouts::{LayoutStore, emit_layout};
use crate::oversight::{AllStats, Topology, TopologyLayer};
use crate::status::{Caller, Seen, ServiceStatus, Status};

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
    pub roles: Vec<RoleInfo>,
}

/// Who may look at a view, as the list has it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoleInfo {
    pub name: String,
    pub title: Text,
    pub description: Text,
}

/// What is looked at: a view, as one of its roles or whole.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    pub view: &'a str,
    pub role: Option<&'a str>,
}

impl<'a> Look<'a> {
    /// The one a request asks for. A role is of a view: without it, it would be taken for everything.
    pub fn asked(view: Option<&'a str>, role: Option<&'a str>) -> AppResult<Option<Self>> {
        match (view, role) {
            (None, Some(_)) => Err(AppError::Invalid("a role is of a view: `view` too".into())),
            (view, role) => Ok(view.map(|view| Self { view, role })),
        }
    }
}

pub struct Views {
    catalog: Catalog,
    declared: Vec<ViewSource>,
    definition: Definition,
}

/// What a view shows of the catalog: each node and its layer in it.
struct Shown {
    /// Only what a role sees of it.
    part: bool,
    nodes: BTreeMap<String, Option<String>>,
    /// What the role it is looked at as sees of each one.
    role: Option<BTreeMap<String, Aspects>>,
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
        if caller.seen.is_some() {
            let sees = |all: &mut Vec<String>| {
                all.retain(|id| caller.sees(id));
                !all.is_empty()
            };
            definition.networks.retain_mut(|n| sees(&mut n.services));
            definition.volumes.retain_mut(|v| sees(&mut v.services));
            for all in definition
                .sources
                .iter_mut()
                .filter_map(|s| s.services.as_mut())
            {
                sees(all);
            }
        }
        Ok(definition)
    }

    /// A caller with what its roles (`view.role`) let it see, as the views say it now. A role that isn't there any more, or a view
    /// that can't be read, is an error: what may be seen isn't known, so nothing is.
    pub fn limit(&self, caller: Caller, roles: &[String]) -> AppResult<Caller> {
        if roles.is_empty() {
            return Ok(caller);
        }
        let mut seen = Seen {
            roles: roles.to_vec(),
            views: BTreeMap::new(),
        };
        for name in roles {
            let unknown = || AppError::Forbidden(format!("no view has the role `{name}`"));
            let (view, role) = oversight_config::role_name(name).ok_or_else(unknown)?;
            let ids = self.ids(view, role).map_err(|_| unknown())?;
            let all = seen.views.entry(view.to_owned()).or_default();
            for (id, aspects) in ids {
                all.entry(id).or_default().extend(aspects);
            }
        }
        Ok(caller.limited(seen))
    }

    /// What a role of a view sees, and what of each.
    fn ids(&self, view: &str, role: &str) -> AppResult<BTreeMap<String, Aspects>> {
        let read = self.read(view)?.view;
        let found = read.role(role);
        let role = found.ok_or_else(|| AppError::NotFound(format!("role `{role}` of `{view}`")))?;
        let ids = read.seen_by(role, &self.catalog);
        Ok(ids.into_iter().map(|(id, a)| (id.to_string(), a)).collect())
    }

    pub fn list(&self, caller: &Caller) -> AppResult<Vec<ViewInfo>> {
        may(caller)?;
        let everything = self.declared(DEFAULT).is_none() && caller.seen.is_none();
        let everything = everything.then(|| ViewInfo {
            name: DEFAULT.into(),
            title: Text::ByLanguage(BTreeMap::from([
                ("en".into(), "Everything".into()),
                ("es".into(), "Todo".into()),
            ])),
            description: Text::default(),
            default: true,
            roles: vec![],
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
                roles: view
                    .roles
                    .into_iter()
                    .map(|r| RoleInfo {
                        name: r.name,
                        title: r.title,
                        description: r.description,
                    })
                    .collect(),
            }
        });
        let mut all: Vec<ViewInfo> = everything.into_iter().chain(declared).collect();
        if let Some(seen) = &caller.seen {
            all.retain(|v| seen.views.contains_key(&v.name));
            for v in &mut all {
                v.roles
                    .retain(|r| seen.roles.contains(&format!("{}.{}", v.name, r.name)));
            }
            // there is always one shown at first
            if !all.iter().any(|v| v.default)
                && let Some(first) = all.first_mut()
            {
                first.default = true;
            }
        }
        Ok(all)
    }

    /// Only what a view shows, with its layers in the place of the ones of the scenario.
    pub fn topology(&self, look: Look, mut t: Topology, caller: &Caller) -> AppResult<Topology> {
        let shown = self.shown(look, caller)?;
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
    pub fn status(&self, look: Look, mut s: Status, caller: &Caller) -> AppResult<Status> {
        let shown = self.shown(look, caller)?;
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
                shown.limit(x);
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

    /// One service as a role of a view sees it.
    pub fn service(
        &self,
        look: Look,
        mut s: ServiceStatus,
        caller: &Caller,
    ) -> AppResult<ServiceStatus> {
        let shown = self.shown(look, caller)?;
        if !shown.nodes.contains_key(&s.id) {
            return Err(AppError::NotFound(s.id));
        }
        shown.limit(&mut s);
        Ok(s)
    }

    pub fn stats(
        &self,
        look: Look,
        (mut stats, mut errors): AllStats,
        caller: &Caller,
    ) -> AppResult<AllStats> {
        let shown = self.shown(look, caller)?;
        stats.retain(|id, _| shown.has(id, Aspect::Resources));
        errors.retain(|id, _| shown.has(id, Aspect::Resources));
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

    fn shown(&self, look: Look, caller: &Caller) -> AppResult<Shown> {
        let name = self.name_of(look.view);
        let mine = caller.seen.as_ref().map(|s| s.views.get(name));
        // one that isn't of its roles is as if it weren't there; the default one has what it sees in any of them
        if mine == Some(None) && name != DEFAULT {
            return Err(AppError::NotFound(format!("view `{}`", look.view)));
        }
        let role = look.role.map(|role| self.ids(name, role)).transpose()?;
        let is_in = |id: &String| {
            role.as_ref().is_none_or(|ids| ids.contains_key(id))
                && match mine {
                    Some(Some(ids)) => ids.contains_key(id),
                    _ => caller.sees(id),
                }
        };
        let view = self.read(name)?.view;
        let nodes = view
            .shown(&self.catalog)
            .into_iter()
            .map(|(id, group)| (id.to_string(), group.map(|g| g.name.clone())))
            .filter(|(id, _)| is_in(id))
            .collect();
        Ok(Shown {
            part: role.is_some() || mine.is_some(),
            nodes,
            view,
            role,
        })
    }

    /// The layout of a view as this caller may have it: without the names of what it doesn't see.
    pub(crate) fn drawn(&self, view: &str, layout: Value, caller: &Caller) -> AppResult<Value> {
        if caller.seen.is_none() {
            return Ok(layout);
        }
        let shown = self.shown(Look { view, role: None }, caller)?;
        let sees = |id: &str| shown.nodes.contains_key(id);
        let Value::Object(mut all) = layout else {
            return Ok(Value::Null);
        };
        // what is by layer is kept; the rest is by node, or of two
        all.retain(|key, _| matches!(key.as_str(), "grid" | "layers" | "nodes" | "links"));
        if let Some(Value::Object(nodes)) = all.get_mut("nodes") {
            nodes.retain(|id, _| sees(id));
        }
        if let Some(Value::Object(links)) = all.get_mut("links") {
            links.retain(|ends, _| {
                ends.split_once('>')
                    .is_some_and(|(a, b)| sees(a) && sees(b))
            });
        }
        Ok(Value::Object(all))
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
    /// Whether it shows this of a service.
    fn has(&self, id: &str, aspect: Aspect) -> bool {
        let role = self.role.as_ref();
        let sees =
            |ids: &BTreeMap<String, Aspects>| ids.get(id).is_some_and(|a| a.contains(&aspect));
        self.nodes.contains_key(id) && role.is_none_or(sees)
    }

    fn limit(&self, s: &mut ServiceStatus) {
        s.sees.retain(|a| self.has(&s.id, *a));
    }

    fn everything(&self) -> bool {
        !self.part && self.view.services.is_empty()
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
    fn seen(&self, view: &str, layout: Value, caller: &Caller) -> AppResult<Value> {
        self.views.drawn(self.views.name_of(view), layout, caller)
    }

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
            added.contains(
                "\nlayout:\n  grid:\n    apps: { x: 0, \"y\": 0, w: 6.0, direction: vertical }"
            ),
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
