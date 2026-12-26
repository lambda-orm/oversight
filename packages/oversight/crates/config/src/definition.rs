//! The definition by `domain` and `infrastructure` (§4.9), as λORM's schema has it: the services and how they relate; and
//! the sources, of deployment (where they run) and of observability (where their telemetry is, with their mappings), the configurations (stages) and the
//! views. Each file is taken to the sections the rest of this crate reads before it is merged (`normalize`), so a file of
//! either form includes the other; what the chosen stage has is worked out once they are all together (`lower`).
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use oversight_domain::{Facts, NodeId, Selector, chosen};
use serde_json::{Map, Value, json};

use crate::summary::Declared;
use crate::{Problems, merge};

/// The stage used when none is asked for.
const DEFAULT: &str = "default";

const DOMAIN: [&str; 7] = [
    "services", "volumes", "nodes", "layers", "sites", "order", "defaults",
];
const INFRASTRUCTURE: [&str; 7] = [
    "platforms",
    "networks",
    "volumeMappings",
    "mappings",
    "sources",
    "stages",
    "views",
];
const STAGE: [&str; 10] = [
    "networks",
    "volumeMappings",
    "name",
    "description",
    "sources",
    "platform",
    "vars",
    "services",
    "placement",
    "crossings",
];
const MAPPING: [&str; 3] = ["entities", "presets", "hostPresets"];
const SIGNALS: [&str; 5] = ["metrics", "logs", "traces", "errors", "ui"];

/// The adapters of the sources of deployment: where the services run. The rest are of observability.
pub const DEPLOYMENT: [&str; 3] = ["docker", "kubernetes", "fake"];

/// What an adapter gives, when its source doesn't say it.
fn signals_of(adapter: &str) -> &'static [&'static str] {
    match adapter {
        "victoriametrics" | "prometheus" => &["metrics"],
        "victorialogs" | "loki" | "platform" => &["logs"],
        "victoriatraces" | "jaeger" | "tempo" | "zipkin" => &["traces"],
        "elasticsearch" | "opensearch" | "influxdb" => &["metrics", "logs", "traces"],
        "sentry" => &["errors"],
        "grafana"
        | "vmui"
        | "victorialogs-ui"
        | "jaeger-ui"
        | "kibana"
        | "opensearch-dashboards"
        | "sentry-ui" => &["ui"],
        _ => &[],
    }
}

/// What isn't in the merged document: the order in which things were declared, and which form was used.
#[derive(Default)]
pub struct Notes {
    pub stages: Vec<String>,
    pub views: Vec<String>,
    domain: bool,
    infrastructure: bool,
    /// What the infrastructure declares, used or not.
    pub declared: Declared,
    /// `observability.<signal>.<source>` → the source.
    sources: BTreeMap<String, String>,
}

impl Notes {
    /// The path of a problem as the person wrote it.
    pub fn written(&self, path: &str) -> String {
        if let Some((at, source)) = self
            .sources
            .iter()
            .find(|(at, _)| path == *at || path.starts_with(&format!("{at}.")))
        {
            return format!("infrastructure.sources.{source}{}", &path[at.len()..]);
        }
        let section = path.split(['.', '[']).next().unwrap_or_default();
        if self.domain && DOMAIN.contains(&section) {
            format!("domain.{path}")
        } else if self.infrastructure
            && matches!(
                section,
                "stages" | "platforms" | "networks" | "volumeMappings"
            )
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
                if !INFRASTRUCTURE.contains(&key.as_str()) {
                    let known = INFRASTRUCTURE.join(", ");
                    p.error(path, format!("unknown key ({known})"));
                    continue;
                }
                let (mut m, names) = named(v, &path, p);
                match key.as_str() {
                    "platforms" => {
                        hoisted.push((key, path, Value::Object(m)));
                        continue;
                    }
                    "networks" => titled(&mut m),
                    "stages" => {
                        titled(&mut m);
                        first(&mut notes.stages, names);
                    }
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

/// The names of a file go before the ones of what it includes, that was read first.
fn first(all: &mut Vec<String>, mut names: Vec<String>) {
    all.retain(|n| !names.contains(n));
    names.append(all);
    *all = names;
}

/// What the document says of the chosen stage, in the sections `build` reads. Returns the stage and the views, as written.
pub fn lower(
    doc: &mut Value,
    asked: Option<&str>,
    notes: &mut Notes,
    p: &mut Problems,
) -> (Option<String>, Map<String, Value>) {
    let mut infrastructure = match doc.as_object_mut().and_then(|d| d.remove("infrastructure")) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let mut part = |key: &str| match infrastructure.remove(key) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let (networks, volumes) = (part("networks"), part("volumeMappings"));
    let (mappings, mut sources, stages, views) = (
        part("mappings"),
        part("sources"),
        part("stages"),
        part("views"),
    );

    for (name, stage) in &stages {
        for key in stage.as_object().into_iter().flat_map(Map::keys) {
            if !STAGE.contains(&key.as_str()) {
                p.error(format!("infrastructure.stages.{name}.{key}"), "unknown key");
            }
        }
    }
    // the sources of deployment go to `platforms`; what `platforms` says goes over them
    let deployment: Map<String, Value> = sources
        .iter()
        .filter(|(_, s)| {
            let adapter = s.get("adapter").and_then(Value::as_str);
            adapter.is_some_and(|a| DEPLOYMENT.contains(&a))
        })
        .map(|(name, s)| (name.clone(), s.clone()))
        .collect();
    sources.retain(|name, _| !deployment.contains_key(name));
    if !deployment.is_empty() {
        for name in deployment.keys() {
            notes
                .sources
                .insert(format!("platforms.{name}"), name.clone());
        }
        let own = doc.as_object_mut().and_then(|d| d.remove("platforms"));
        put(doc, "platforms", Value::Object(deployment));
        if let Some(own) = own.filter(|v| !v.is_null()) {
            put(doc, "platforms", own);
        }
    }
    let mut all = sources.clone();
    all.extend(
        doc.get("platforms")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    );
    notes.declared = Declared::of(
        &all,
        &stages,
        &|adapter, source| match source.get("signals") {
            Some(Value::Array(all)) => all
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            Some(Value::Object(all)) => all.keys().cloned().collect(),
            _ => signals_of(adapter)
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
        },
    );
    let name = choose(doc, asked, &stages, notes, p);
    let mut stage = name
        .as_ref()
        .and_then(|n| stages.get(n))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    place(doc, stages, p);
    let at = format!(
        "infrastructure.stages.{}",
        name.as_deref().unwrap_or("default")
    );

    match stage.remove("vars") {
        None | Some(Value::Null) => {}
        Some(vars @ Value::Object(_)) => put(doc, "vars", vars),
        Some(_) => p.error(format!("{at}.vars"), "a map"),
    }
    match stage.remove("platform") {
        None | Some(Value::Null) => {}
        Some(Value::String(chosen)) => {
            let platforms = doc.get_mut("platforms").and_then(Value::as_object_mut);
            match platforms {
                Some(all) if all.contains_key(&chosen) => {
                    for (name, v) in all.iter_mut() {
                        if let Some(v) = v.as_object_mut() {
                            v.insert("default".into(), json!(*name == chosen));
                        }
                    }
                }
                _ => p.error(
                    format!("{at}.platform"),
                    format!("unknown platform `{chosen}`"),
                ),
            }
        }
        Some(_) => p.error(format!("{at}.platform"), "the name of a platform"),
    }
    for (key, all) in [("networks", networks), ("volumeMappings", volumes)] {
        let its = match stage.remove(key) {
            None | Some(Value::Null) => all,
            Some(list) => {
                let at = format!("{at}.{key}");
                let mut its = Map::new();
                for name in named(list, &at, p).1 {
                    match all.get(&name) {
                        Some(v) => {
                            its.insert(name, v.clone());
                        }
                        None => p.warn(&at, format!("unknown `{name}`: left out")),
                    }
                }
                its
            }
        };
        if !its.is_empty() {
            put(doc, key, Value::Object(its));
        }
    }
    relations_of(doc, name.as_deref(), &notes.stages, p);
    match Selector::list(stage.get("services").unwrap_or(&Value::Null)) {
        Ok(list) if !list.is_empty() => keep_services(doc, &list),
        Ok(_) => {}
        Err(e) => p.error(format!("{at}.services"), e),
    }

    let used = match stage.remove("sources") {
        None | Some(Value::Null) => None,
        Some(v) => Some(deployed(doc, v)),
    };
    let lowered = observability(&sources, &mappings, used, &at, notes, p);
    if let Some(lowered) = lowered {
        // what `observability` says goes over it
        let own = doc.as_object_mut().and_then(|d| d.remove("observability"));
        put(doc, "observability", lowered);
        if let Some(own) = own.filter(|v| !v.is_null()) {
            put(doc, "observability", own);
        }
    }
    (name, views)
}

/// Takes out of the sources of a stage the ones of deployment: only those are left, the first one as the default. A stage that
/// names none has the ones there are.
fn deployed(doc: &mut Value, used: Value) -> Value {
    let Some(platforms) = doc.get_mut("platforms").and_then(Value::as_object_mut) else {
        return used;
    };
    let mut chosen: Vec<String> = vec![];
    let mut is_one = |name: Option<&str>| {
        let one = name.filter(|n| platforms.contains_key(*n));
        chosen.extend(one.map(str::to_owned));
        one.is_some()
    };
    let rest = match used {
        Value::Array(mut list) => {
            list.retain(|v| !is_one(v.as_str().or_else(|| v.get("name").and_then(Value::as_str))));
            Value::Array(list)
        }
        Value::Object(mut m) => {
            m.retain(|name, _| !is_one(Some(name)));
            Value::Object(m)
        }
        other => other,
    };
    if let Some(first) = chosen.first() {
        platforms.retain(|name, _| chosen.contains(name));
        for (name, v) in platforms.iter_mut() {
            if let Some(v) = v.as_object_mut() {
                v.insert("default".into(), json!(name == first));
            }
        }
    }
    rest
}

/// Merges a value over a section.
fn put(doc: &mut Value, key: &str, v: Value) {
    let mut top = Map::new();
    top.insert(key.to_owned(), v);
    merge::merge(doc, Value::Object(top), "", &mut BTreeMap::new(), "");
}

/// The stage: the one asked for, else the one of the instance, else the first declared.
fn choose(
    doc: &mut Value,
    asked: Option<&str>,
    stages: &Map<String, Value>,
    notes: &mut Notes,
    p: &mut Problems,
) -> Option<String> {
    let of_instance: Vec<String> = doc
        .pointer("/instance/stages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let filled = |v: Option<&Value>| v.and_then(Value::as_object).is_some_and(|m| !m.is_empty());
    if stages.is_empty() && of_instance.is_empty() && !filled(doc.get("stages")) {
        // none is declared: `default`, with everything
        if let Some(doc) = doc.as_object_mut() {
            doc.insert("stages".into(), json!({ DEFAULT: {} }));
        }
        notes.stages = vec![DEFAULT.to_owned()];
    }
    let declared = |name: &str| {
        stages.contains_key(name) || doc.get("stages").and_then(|s| s.get(name)).is_some()
    };
    // `default` always is: without one, the first
    let asked = asked.filter(|name| *name != DEFAULT || declared(name));
    let name = match asked {
        Some(name) => {
            if !declared(name) {
                let known = if notes.stages.is_empty() {
                    "none is declared".to_owned()
                } else {
                    notes.stages.join(", ")
                };
                p.error("stage", format!("unknown stage `{name}` ({known})"));
                return None;
            }
            name.to_owned()
        }
        None => match of_instance.first() {
            Some(name) => name.clone(),
            None if declared(DEFAULT) => DEFAULT.to_owned(),
            None => {
                let first = notes.stages.iter().find(|n| stages.contains_key(*n))?;
                p.warn(
                    "infrastructure.stages",
                    format!("without a `{DEFAULT}`: it is the first one, `{first}`"),
                );
                first.clone()
            }
        },
    };
    if (asked.is_some() || of_instance.is_empty())
        && let Some(instance) = doc.get_mut("instance").and_then(Value::as_object_mut)
    {
        instance.insert("stages".into(), json!([name]));
    }
    Some(name)
}

/// Where each stage puts the services goes to `stages`.
fn place(doc: &mut Value, stages: Map<String, Value>, p: &mut Problems) {
    let mut placed = Map::new();
    for (name, stage) in stages {
        if doc.get("stages").and_then(|s| s.get(&name)).is_some() {
            p.error(format!("stages.{name}"), "declared twice");
            continue;
        }
        let kept: Map<String, Value> = match stage {
            Value::Object(m) => m
                .into_iter()
                .filter(|(k, v)| {
                    ["name", "description", "placement", "crossings"].contains(&k.as_str())
                        && !v.is_null()
                })
                .collect(),
            Value::Null => Map::new(),
            _ => {
                p.error(format!("infrastructure.stages.{name}"), "a map");
                continue;
            }
        };
        placed.insert(name, Value::Object(kept));
    }
    if !placed.is_empty() {
        put(doc, "stages", Value::Object(placed));
    }
}

/// Leaves out the relations of other stages (`stages: [...]` in a relation).
fn relations_of(doc: &mut Value, stage: Option<&str>, known: &[String], p: &mut Problems) {
    for section in ["services", "nodes"] {
        let all = doc.get_mut(section).and_then(Value::as_object_mut);
        for (name, v) in all.into_iter().flatten() {
            let Some(Value::Array(relations)) = v.get_mut("relations") else {
                continue;
            };
            relations.retain_mut(|r| {
                let Some(stages) = r.as_object_mut().and_then(|r| r.remove("stages")) else {
                    return true;
                };
                let stages = strings(Some(&stages));
                for s in stages.iter().filter(|s| !known.contains(s)) {
                    p.error(
                        format!("{section}.{name}.relations"),
                        format!("unknown stage `{s}`"),
                    );
                }
                stage.is_some_and(|s| stages.iter().any(|x| x == s))
            });
        }
    }
}

/// Leaves only the services a stage has. What names one that isn't there (a relation, the order) goes with it.
fn keep_services(doc: &mut Value, list: &[Selector]) {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    let layers: Vec<(String, Vec<String>)> = doc
        .get("layers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(id, l)| (id.clone(), strings(l.get("groups"))))
        .collect();
    let site = doc
        .pointer("/instance/site")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let default_layer = doc.get("defaults").and_then(|d| text(d, "layer"));
    let Some(services) = doc.get_mut("services").and_then(Value::as_object_mut) else {
        return;
    };
    let mut gone = BTreeSet::new();
    let mut groups_before = BTreeSet::new();
    for (key, s) in services.iter() {
        let (own, name) = NodeId::split(key);
        let group = text(s, "group");
        let layer = text(s, "layer")
            .or_else(|| default_layer.clone())
            .or_else(|| {
                let g = group.as_ref()?;
                layers
                    .iter()
                    .find(|(_, gs)| gs.contains(g))
                    .map(|l| l.0.clone())
            });
        let own = own.map(str::to_owned).or_else(|| text(s, "site"));
        let facts = Facts {
            site: own.as_deref().unwrap_or(&site),
            name,
            group: group.as_deref(),
            layer: layer.as_deref(),
            tags: &strings(s.get("tags")),
            kind: "service",
        };
        if !chosen(list, &facts) {
            gone.insert(key.clone());
        }
        groups_before.extend(group);
    }
    services.retain(|k, _| !gone.contains(k));
    let names = |services: &Map<String, Value>| -> BTreeSet<String> {
        let bare = services.keys().map(|k| NodeId::split(k).1.to_owned());
        services.keys().cloned().chain(bare).collect()
    };
    let left = names(services);
    let groups_left: BTreeSet<String> =
        services.values().filter_map(|s| text(s, "group")).collect();
    // a name of what left, and of nothing that stays
    let lost = |name: &str| {
        let is = |set: &BTreeSet<String>| set.contains(name) || set.contains(NodeId::split(name).1);
        let was = gone
            .iter()
            .any(|k| k == name || NodeId::split(k).1 == NodeId::split(name).1);
        was && !is(&left)
    };
    for section in ["services", "nodes"] {
        for (_, v) in doc
            .get_mut(section)
            .and_then(Value::as_object_mut)
            .into_iter()
            .flatten()
        {
            if let Some(Value::Array(relations)) = v.get_mut("relations") {
                relations.retain(|r| !text(r, "to").is_some_and(|to| lost(&to)));
            }
            if text(v, "derivesFrom").is_some_and(|d| lost(&d))
                && let Some(v) = v.as_object_mut()
            {
                v.remove("derivesFrom");
            }
        }
    }
    let empty = |x: &str| groups_before.contains(x) && !groups_left.contains(x);
    for list in ["/order/start", "/order/stop", "/instance/initial/stopped"] {
        if let Some(Value::Array(items)) = doc.pointer_mut(list) {
            items.retain(|v| {
                !v.as_str()
                    .is_some_and(|x| lost(x) || (empty(x) && !left.contains(x)))
            });
        }
    }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect()
}

/// The sources a stage uses (all of them if it doesn't say) as `observability` has them: by signal, the first of each one
/// being the default. A source or a mapping that is wrong is left out with a warning: telemetry never stops the rest.
fn observability(
    sources: &Map<String, Value>,
    mappings: &Map<String, Value>,
    used: Option<Value>,
    at: &str,
    notes: &mut Notes,
    p: &mut Problems,
) -> Option<Value> {
    if sources.is_empty() && mappings.is_empty() && used.is_none() {
        return None;
    }
    // (source, its signals here if the stage says them)
    let mut wanted: Vec<(String, Option<Vec<String>>)> = vec![];
    let explicit = used.is_some();
    match used {
        None => wanted.extend(sources.keys().map(|k| (k.clone(), None))),
        Some(v) => {
            let at = format!("{at}.sources");
            let (m, names) = named(v, &at, p);
            for name in names {
                let body = m.get(&name).and_then(Value::as_object);
                for key in body
                    .into_iter()
                    .flat_map(Map::keys)
                    .filter(|k| *k != "signals")
                {
                    p.warn(format!("{at}.{name}.{key}"), "unknown key (signals)");
                }
                if !sources.contains_key(&name) {
                    p.warn(&at, format!("unknown source `{name}`: left out"));
                    continue;
                }
                let signals = body.and_then(|b| b.get("signals"));
                wanted.push((name, signals.map(|s| strings(Some(s)))));
            }
        }
    }
    let mut out: BTreeMap<&str, Map<String, Value>> = BTreeMap::new();
    let mut defaults: BTreeSet<&str> = BTreeSet::new();
    let mut mapped: Vec<(String, String)> = vec![];
    for (name, only) in wanted {
        let path = format!("infrastructure.sources.{name}");
        let Some(mut common) = sources.get(&name).and_then(Value::as_object).cloned() else {
            p.warn(path, "a map with its adapter: left out");
            continue;
        };
        let adapter = common
            .get("adapter")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let own: Vec<(String, Map<String, Value>)> = match common.remove("signals") {
            None | Some(Value::Null) => {
                let of_adapter = signals_of(&adapter).iter();
                of_adapter.map(|s| ((*s).to_owned(), Map::new())).collect()
            }
            Some(Value::Object(m)) => m
                .into_iter()
                .map(|(k, v)| (k, v.as_object().cloned().unwrap_or_default()))
                .collect(),
            Some(list) => strings(Some(&list))
                .into_iter()
                .map(|s| (s, Map::new()))
                .collect(),
        };
        if own.is_empty() {
            p.warn(path, "no adapter, or no signals: left out");
            continue;
        }
        let mapping = common
            .remove("mapping")
            .and_then(|v| v.as_str().map(str::to_owned));
        for (signal, settings) in own {
            if only.as_ref().is_some_and(|o| !o.contains(&signal)) {
                continue;
            }
            let Some(signal) = SIGNALS.iter().find(|s| **s == signal) else {
                p.warn(
                    &path,
                    format!("unknown signal `{signal}` ({})", SIGNALS.join(", ")),
                );
                continue;
            };
            let mut block = common.clone();
            block.extend(settings);
            if explicit {
                block.remove("default");
                if defaults.insert(signal) {
                    block.insert("default".into(), json!(true));
                }
            }
            if *signal == "metrics" {
                let mapping = block
                    .remove("mapping")
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .or_else(|| mapping.clone());
                if let Some(mapping) = mapping {
                    match mappings.get(&mapping).and_then(Value::as_object) {
                        Some(m) => {
                            for (key, set) in sets(&mapping) {
                                if m.contains_key(key) && !block.contains_key(key) {
                                    block.insert(key.into(), json!(set));
                                }
                            }
                            mapped.push((name.clone(), mapping));
                        }
                        None => p.warn(&path, format!("unknown mapping `{mapping}`")),
                    }
                }
            }
            notes
                .sources
                .insert(format!("observability.{signal}.{name}"), name.clone());
            out.entry(signal)
                .or_default()
                .insert(name.clone(), Value::Object(block));
        }
    }

    let mut result: Map<String, Value> = Map::new();
    let mut presets = Map::new();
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
        if mapped.iter().any(|(_, used)| used == name) {
            for (key, set) in sets(name) {
                if let Some(v) = m.get(key) {
                    presets.insert(set, v.clone());
                }
            }
        }
    }
    if !presets.is_empty() {
        result.insert("presets".into(), Value::Object(presets));
    }
    // one mapping is everybody's; with more, each source has the entities of its own
    let different: BTreeSet<&str> = mapped.iter().map(|(_, m)| m.as_str()).collect();
    for (source, mapping) in &mapped {
        let Some(entities) = mappings.get(mapping).and_then(|m| m.get("entities")) else {
            continue;
        };
        if different.len() == 1 {
            result.insert("entities".into(), entities.clone());
        } else if let Some(Value::Object(block)) =
            out.get_mut("metrics").and_then(|m| m.get_mut(source))
        {
            block.insert("entities".into(), entities.clone());
        }
    }
    for (signal, of_signal) in out {
        result.insert(signal.into(), Value::Object(of_signal));
    }
    Some(Value::Object(result))
}

/// The sets of presets of a mapping, by the key a source names them with.
fn sets(mapping: &str) -> [(&'static str, String); 2] {
    [
        ("presets", mapping.to_owned()),
        ("hostPresets", format!("{mapping}-host")),
    ]
}
