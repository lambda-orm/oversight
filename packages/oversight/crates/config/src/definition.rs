//! The definition by `domain` and `infrastructure` (§4.9): the services, how they relate and their volumes; and the tool that
//! deploys them, where their logs, metrics and traces are (with the mappings of the metrics), the networks and the views. Each
//! file is taken to the sections the rest of this crate reads before it is merged (`normalize`), so a file of either form
//! includes the other; what needs all the files is worked out once they are together (`lower`).
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::{Problems, SIGNALS, merge, yaml};

const DOMAIN: [&str; 7] = [
    "services", "volumes", "nodes", "layers", "sites", "order", "defaults",
];
const INFRASTRUCTURE: [&str; 7] = [
    "deployTool",
    "observability",
    "mappings",
    "networks",
    "volumeMappings",
    "views",
    "placement",
];
pub const NO_STAGES: &str =
    "there are none any more: a file for each configuration, that includes what they share";
/// What 0.7.0 had there, and where it went.
const GONE: [(&str, &str); 3] = [
    ("platforms", "it is `deployTool` now: one, with its adapter"),
    (
        "sources",
        "they are `deployTool` (docker, kubernetes) and `observability` (logs, metrics, traces) now",
    ),
    ("stages", NO_STAGES),
];
const MAPPING: [&str; 3] = ["entities", "presets", "hostPresets"];
/// What isn't in the merged document: the order in which things were declared, and which form was used.
#[derive(Default)]
pub struct Notes {
    pub views: Vec<String>,
    domain: bool,
    infrastructure: bool,
    /// The file of the deploy tool, if it is all in one: it can be changed there.
    pub tool_file: Option<PathBuf>,
    /// The deploy tool as written, with its `${…}`.
    pub tool: Option<Value>,
    /// The path of a section → where it was written.
    moved: BTreeMap<String, String>,
}

impl Notes {
    /// The path of a problem as the person wrote it.
    pub fn written(&self, path: &str) -> String {
        if let Some((at, to)) = self
            .moved
            .iter()
            .find(|(at, _)| path == *at || path.starts_with(&format!("{at}.")))
        {
            return format!("{to}{}", &path[at.len()..]);
        }
        let section = path.split(['.', '[']).next().unwrap_or_default();
        if self.domain && DOMAIN.contains(&section) {
            format!("domain.{path}")
        } else if self.infrastructure
            && matches!(section, "networks" | "volumeMappings" | "placement")
        {
            format!("infrastructure.{path}")
        } else {
            path.to_owned()
        }
    }
}

/// Things with a name, as a list (`- name: …`) or as a map by name → the map, and the names in their order.
fn named(v: Value, path: &str, p: &mut Problems) -> (Map<String, Value>, Vec<String>) {
    let mut out = Map::new();
    let mut names = vec![];
    match v {
        Value::Null => {}
        Value::Object(m) => {
            names = m.keys().cloned().collect();
            out = m;
        }
        Value::Array(items) => {
            for (i, item) in items.into_iter().enumerate() {
                let (name, body) = match item {
                    Value::String(name) => (name, Map::new()),
                    Value::Object(mut m) => match m.remove("name") {
                        Some(Value::String(name)) => (name, m),
                        _ => {
                            p.error(format!("{path}[{i}]"), "without its name");
                            continue;
                        }
                    },
                    _ => {
                        p.error(format!("{path}[{i}]"), "a name, or a map with it");
                        continue;
                    }
                };
                if out.contains_key(&name) {
                    p.error(format!("{path}.{name}"), "declared twice");
                    continue;
                }
                names.push(name.clone());
                out.insert(name, Value::Object(body));
            }
        }
        _ => p.error(path, "a list of things with their name, or a map by name"),
    }
    (out, names)
}

/// What is shown is `title` here (`name` is what the rest names it by) and `name` in the older sections.
fn titled(m: &mut Map<String, Value>) {
    for v in m.values_mut().filter_map(Value::as_object_mut) {
        if let Some(title) = v.remove("title") {
            v.insert("name".into(), title);
        }
    }
}

/// A file with `domain` and `infrastructure` → the same with the sections the merge joins.
pub fn normalize(
    doc: Value,
    base: &Path,
    shown: &str,
    notes: &mut Notes,
    p: &mut Problems,
) -> Value {
    let Value::Object(mut doc) = doc else {
        return doc;
    };
    let mut hoisted: Vec<(String, String, Value)> = vec![];
    match doc.remove("domain") {
        None | Some(Value::Null) => {}
        Some(Value::Object(domain)) => {
            notes.domain = true;
            for (key, v) in domain {
                let path = format!("domain.{key}");
                let v = match key.as_str() {
                    "order" | "defaults" => v,
                    "services" => Value::Object(named(v, &path, p).0),
                    "nodes" | "layers" | "sites" | "volumes" => {
                        let listed = v.is_array();
                        let (mut m, names) = named(v, &path, p);
                        titled(&mut m);
                        // the layers of a list go as they are listed
                        if listed && key == "layers" {
                            for (i, name) in names.iter().enumerate() {
                                if let Some(Value::Object(l)) = m.get_mut(name) {
                                    l.entry("order").or_insert_with(|| json!(i + 1));
                                }
                            }
                        }
                        Value::Object(m)
                    }
                    _ => {
                        p.error(path, format!("unknown key ({})", DOMAIN.join(", ")));
                        continue;
                    }
                };
                hoisted.push((key.clone(), path, v));
            }
        }
        Some(_) => p.error("domain", format!("{shown}: a map")),
    }
    match doc.remove("infrastructure") {
        None | Some(Value::Null) => {}
        Some(Value::Object(infrastructure)) => {
            notes.infrastructure = true;
            let mut kept = Map::new();
            for (key, v) in infrastructure {
                let path = format!("infrastructure.{key}");
                if let Some((_, why)) = GONE.iter().find(|(k, _)| *k == key) {
                    p.error(path, *why);
                    continue;
                }
                if !INFRASTRUCTURE.contains(&key.as_str()) {
                    let known = INFRASTRUCTURE.join(", ");
                    p.error(path, format!("unknown key ({known})"));
                    continue;
                }
                let v = if key == "deployTool" {
                    match tool_of(v, base, notes, p) {
                        Some(v) => v,
                        None => continue,
                    }
                } else {
                    v
                };
                if matches!(key.as_str(), "deployTool" | "observability" | "placement") {
                    match v {
                        Value::Object(_) => {
                            kept.insert(key, v);
                        }
                        Value::Null => {}
                        _ => p.error(path, "a map"),
                    }
                    continue;
                }
                let (mut m, names) = named(v, &path, p);
                match key.as_str() {
                    "networks" => titled(&mut m),
                    "views" => {
                        for v in m.values_mut().filter_map(Value::as_object_mut) {
                            if let Some(Value::String(file)) = v.get_mut("file") {
                                *file = base.join(&*file).display().to_string();
                            }
                        }
                        first(&mut notes.views, names);
                    }
                    _ => {}
                }
                kept.insert(key, Value::Object(m));
            }
            doc.insert("infrastructure".into(), Value::Object(kept));
        }
        Some(_) => p.error("infrastructure", format!("{shown}: a map")),
    }
    for (key, path, v) in hoisted {
        if doc.contains_key(&key) {
            p.error(path, format!("{shown}: `{key}` is out of it too"));
        } else {
            doc.insert(key, v);
        }
    }
    Value::Object(doc)
}

/// The deploy tool of a file: what it says, or what the file it names has.
fn tool_of(v: Value, base: &Path, notes: &mut Notes, p: &mut Problems) -> Option<Value> {
    notes.tool_file = None;
    let Some(file) = v.get("file") else {
        return Some(v);
    };
    let at = "infrastructure.deployTool";
    let file = match file {
        Value::String(file) if v.as_object().is_some_and(|m| m.len() == 1) => base.join(file),
        _ => {
            p.error(at, "file: its path, and the rest goes in it");
            return None;
        }
    };
    notes.tool_file = Some(file.clone());
    // nothing of what was included stays under it
    let none = json!({ "adapter": null });
    match std::fs::read_to_string(&file) {
        Ok(text) => match yaml::parse(&text) {
            Ok(Value::Null) => Some(none),
            Ok(v @ Value::Object(_)) => Some(v),
            Ok(_) => {
                p.error(at, format!("{}: not a map", file.display()));
                None
            }
            Err(e) => {
                p.error(at, format!("{}: {e}", file.display()));
                None
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            p.warn(
                at,
                format!("{} isn't there yet: nothing is supervised", file.display()),
            );
            Some(none)
        }
        Err(e) => {
            p.error(at, format!("{}: {e}", file.display()));
            None
        }
    }
}

/// The names of a file go before the ones of what it includes, that was read first.
fn first(all: &mut Vec<String>, mut names: Vec<String>) {
    all.retain(|n| !names.contains(n));
    names.append(all);
    *all = names;
}

/// Takes out of what was read before a tool or a signal that this file changes for one of another adapter: the settings of one
/// aren't the ones of the other.
pub fn replace(merged: &mut Value, doc: &Value, notes: &Notes) {
    let adapter = |v: Option<&Value>| {
        v.and_then(|v| v.get("adapter"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let signals = SIGNALS
        .iter()
        .map(|s| ("/infrastructure/observability", *s));
    for (parent, key) in std::iter::once(("/infrastructure", "deployTool")).chain(signals) {
        let at = format!("{parent}/{key}");
        let new = adapter(doc.pointer(&at));
        // the file of the tool has all of it
        let whole = key == "deployTool" && notes.tool_file.is_some() && doc.pointer(&at).is_some();
        if (whole || (new.is_some() && new != adapter(merged.pointer(&at))))
            && let Some(before) = merged.pointer_mut(parent).and_then(Value::as_object_mut)
        {
            before.remove(key);
        }
    }
}

/// What `infrastructure` says, in the sections `build` reads. Returns the views, as written.
pub fn lower(doc: &mut Value, notes: &mut Notes, p: &mut Problems) -> Map<String, Value> {
    let mut infrastructure = match doc.as_object_mut().and_then(|d| d.remove("infrastructure")) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let mut part = |key: &str| match infrastructure.remove(key) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let mut tool = part("deployTool");
    if tool.get("adapter").is_some_and(Value::is_null) {
        tool.clear();
    }
    if !tool.is_empty() {
        notes.tool = Some(Value::Object(tool.clone()));
        let (name, mut tool) = called(tool);
        let at = "infrastructure.deployTool";
        match name {
            None => p.error(at, "without its adapter: docker or kubernetes"),
            Some(name) => {
                tool.insert("default".into(), json!(true));
                notes.moved.insert(format!("platforms.{name}"), at.into());
                over(doc, "platforms", json!({ name: tool }));
            }
        }
    }
    for key in ["networks", "volumeMappings", "placement"] {
        let all = part(key);
        if !all.is_empty() {
            put(doc, key, Value::Object(all));
        }
    }
    let (signals, mappings) = (part("observability"), part("mappings"));
    if !(signals.is_empty() && mappings.is_empty()) {
        let lowered = observability(signals, &mappings, notes, p);
        over(doc, "observability", lowered);
    }
    part("views")
}

/// The name of a tool or a store, its adapter's if it has none of its own, and the rest of what it says.
fn called(mut m: Map<String, Value>) -> (Option<String>, Map<String, Value>) {
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_owned);
    let adapter = text(m.get("adapter")).filter(|a| !a.is_empty());
    let own = text(m.remove("name").as_ref());
    (adapter.map(|a| own.unwrap_or(a)), m)
}

/// Puts a section under what the document already says of it.
fn over(doc: &mut Value, key: &str, v: Value) {
    let own = doc.as_object_mut().and_then(|d| d.remove(key));
    put(doc, key, v);
    if let Some(own) = own.filter(|v| !v.is_null()) {
        put(doc, key, own);
    }
}

/// Merges a value over a section.
fn put(doc: &mut Value, key: &str, v: Value) {
    let mut top = Map::new();
    top.insert(key.to_owned(), v);
    merge::merge(doc, Value::Object(top), "", &mut BTreeMap::new(), "");
}

/// Where each signal is, as the section `observability` has it: by signal and by name. One that is wrong is left out with a
/// warning: telemetry never stops the rest.
fn observability(
    signals: Map<String, Value>,
    mappings: &Map<String, Value>,
    notes: &mut Notes,
    p: &mut Problems,
) -> Value {
    let mut out = Map::new();
    let mut mapped = None;
    for (signal, body) in signals {
        let path = format!("infrastructure.observability.{signal}");
        if !SIGNALS.contains(&signal.as_str()) {
            p.warn(
                path,
                format!("unknown signal ({}): left out", SIGNALS.join(", ")),
            );
            continue;
        }
        let body = match body {
            Value::Null => continue,
            Value::Object(m) => m,
            _ => {
                p.warn(path, "a map with its adapter: left out");
                continue;
            }
        };
        let (Some(name), mut block) = called(body) else {
            p.warn(path, "without its adapter: left out");
            continue;
        };
        block.insert("default".into(), json!(true));
        if signal == "metrics"
            && let Some(mapping) = block
                .remove("mapping")
                .and_then(|v| v.as_str().map(str::to_owned))
        {
            match mappings.get(&mapping).and_then(Value::as_object) {
                Some(m) => {
                    for (key, set) in sets(&mapping) {
                        if m.contains_key(key) && !block.contains_key(key) {
                            block.insert(key.into(), json!(set));
                        }
                    }
                    mapped = Some(mapping);
                }
                None => p.warn(&path, format!("unknown mapping `{mapping}`")),
            }
        }
        notes
            .moved
            .insert(format!("observability.{signal}.{name}"), path);
        out.insert(signal, json!({ name: block }));
    }
    for (name, m) in mappings {
        let Some(m) = m.as_object() else {
            p.warn(format!("infrastructure.mappings.{name}"), "a map: left out");
            continue;
        };
        for key in m.keys().filter(|k| !MAPPING.contains(&k.as_str())) {
            p.warn(
                format!("infrastructure.mappings.{name}.{key}"),
                "unknown key",
            );
        }
        if mapped.as_ref() != Some(name) {
            continue;
        }
        let presets: Map<String, Value> = sets(name)
            .into_iter()
            .filter_map(|(key, set)| Some((set, m.get(key)?.clone())))
            .collect();
        if !presets.is_empty() {
            out.insert("presets".into(), Value::Object(presets));
        }
        if let Some(entities) = m.get("entities") {
            out.insert("entities".into(), entities.clone());
        }
    }
    Value::Object(out)
}

/// The sets of presets of a mapping, by the key a source names them with.
fn sets(mapping: &str) -> [(&'static str, String); 2] {
    [
        ("presets", mapping.to_owned()),
        ("hostPresets", format!("{mapping}-host")),
    ]
}
