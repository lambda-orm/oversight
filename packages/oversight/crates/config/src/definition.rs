//! The definition by `domain`, `application` and `infrastructure` (§4.9): the services, how they relate and their volumes; nothing
//! yet; and what is around them, `in` (who looks: the views, with their roles) and `out` (what oversight reaches): the sources where
//! they run (each with the mapping that says which ones it has, and how it calls them), where their logs, metrics and traces are,
//! the stages, each one with some of the sources, and the networks. Each file is taken to the sections the rest of
//! this crate reads before it is merged (`normalize`), so a file of either form includes the other; what needs all the files is
//! worked out once they are together, for one stage (`lower`).
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use oversight_domain::Text;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::{Problems, SIGNALS, merge, yaml};

const DOMAIN: [&str; 7] = [
    "services", "volumes", "nodes", "layers", "sites", "order", "defaults",
];
/// Its two sides.
const IN: [&str; 1] = ["views"];
/// What each side has. Until 0.10 it was all straight in `infrastructure`: it is still read.
const INFRASTRUCTURE: [&str; 8] = [
    "sources",
    "stages",
    "observability",
    "mappings",
    "networks",
    "volumeMappings",
    "views",
    "placement",
];
/// What 0.7.0 had there, and where it went.
const GONE: [(&str, &str); 1] = [(
    "platforms",
    "they are `sources` now, each with its adapter and its mapping",
)];
pub const NO_STAGES: &str = "they are of the definition: `infrastructure.stages`";
const MAPPING: [&str; 4] = ["services", "entities", "presets", "hostPresets"];
const STAGE: [&str; 5] = ["title", "description", "sources", "observability", "vars"];
/// The side of `infrastructure` a section is in.
pub fn side(section: &str) -> &'static str {
    if IN.contains(&section) { "in" } else { "out" }
}

/// The stage there always is, and the set of observability that is taken when a stage names none.
pub const DEFAULT: &str = "default";

/// A stage, as it is told.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StageInfo {
    pub name: String,
    pub title: Text,
    pub description: Text,
    /// Its sources, by name.
    pub sources: Vec<String>,
    /// The one that is taken when none is asked for.
    pub default: bool,
}

/// A source as it is written, to be changed (§4.9).
#[derive(Clone, Debug, Default)]
pub struct SourceDoc {
    /// Its adapter, its mapping and its settings, with their `${…}`; none, of a file that isn't there yet.
    pub written: Option<Value>,
    /// The file it is all in (`{ name: …, file: … }`), there or not.
    pub file: Option<PathBuf>,
}
/// A file of the definition, as it is.
#[derive(Clone, Debug)]
pub struct DefinitionFile {
    pub path: PathBuf,
    /// It comes with oversight: it isn't of this scenario.
    pub shared: bool,
    pub text: String,
    pub doc: Value,
}

/// What isn't in the merged document: the order in which things were declared, and which form was used.
#[derive(Default)]
pub struct Notes {
    /// The files, the first one that was asked for, and then what it includes.
    pub files: Vec<DefinitionFile>,
    /// Where what comes with oversight is.
    pub fragments: Vec<PathBuf>,
    pub views: Vec<String>,
    domain: bool,
    infrastructure: bool,
    /// The sections written in `in` or in `out`.
    sided: BTreeSet<String>,
    /// The sources in a file of their own.
    source_files: BTreeMap<String, PathBuf>,
    source_names: Vec<String>,
    stage_names: Vec<String>,
    /// The sets of observability.
    set_names: Vec<String>,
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
            return self.with_side(&format!("{to}{}", &path[at.len()..]));
        }
        let section = path.split(['.', '[']).next().unwrap_or_default();
        if self.domain && DOMAIN.contains(&section) {
            format!("domain.{path}")
        } else if self.infrastructure
            && matches!(section, "networks" | "volumeMappings" | "placement")
        {
            self.with_side(&format!("infrastructure.{path}"))
        } else {
            self.with_side(path)
        }
    }

    /// `infrastructure.views.x` → `infrastructure.in.views.x`, if it is written so.
    fn with_side(&self, path: &str) -> String {
        let within = path.strip_prefix("infrastructure.").and_then(|rest| {
            let section = rest.split(['.', '[']).next()?;
            let sided = self.sided.contains(section);
            sided.then(|| format!("infrastructure.{}.{rest}", side(section)))
        });
        within.unwrap_or_else(|| path.to_owned())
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

/// `infrastructure` with what its two sides have, straight in it.
fn joined(written: Map<String, Value>, notes: &mut Notes, p: &mut Problems) -> Map<String, Value> {
    let (sides, mut all): (Map<_, _>, Map<_, _>) = written
        .into_iter()
        .partition(|(key, _)| matches!(key.as_str(), "in" | "out"));
    for (name, sections) in sides {
        let at = format!("infrastructure.{name}");
        let sections = match sections {
            Value::Null => continue,
            Value::Object(m) => m,
            _ => {
                p.error(at, "a map");
                continue;
            }
        };
        for (key, v) in sections {
            let at = format!("{at}.{key}");
            if !INFRASTRUCTURE.contains(&key.as_str()) || side(&key) != name {
                let here = INFRASTRUCTURE.iter().filter(|k| side(k) == name);
                let here: Vec<&str> = here.copied().collect();
                p.error(at, format!("unknown key ({})", here.join(", ")));
            } else if all.contains_key(&key) {
                p.error(at, format!("`infrastructure.{key}` is there too"));
            } else {
                notes.sided.insert(key.clone());
                all.insert(key, v);
            }
        }
    }
    all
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
    match doc.remove("application") {
        None | Some(Value::Null) => {}
        Some(Value::Object(m)) if m.is_empty() => {}
        Some(_) => p.error("application", "nothing goes in it yet"),
    }
    match doc.remove("infrastructure") {
        None | Some(Value::Null) => {}
        Some(Value::Object(infrastructure)) => {
            notes.infrastructure = true;
            let mut kept = Map::new();
            for (key, v) in joined(infrastructure, notes, p) {
                let path = format!("infrastructure.{key}");
                if let Some((_, why)) = GONE.iter().find(|(k, _)| *k == key) {
                    p.error(path, *why);
                    continue;
                }
                if !INFRASTRUCTURE.contains(&key.as_str()) {
                    p.error(path, "unknown key (in, out)");
                    continue;
                }
                if key == "placement" {
                    match v {
                        Value::Object(_) => {
                            kept.insert(key, v);
                        }
                        Value::Null => {}
                        _ => p.error(path, "a map"),
                    }
                    continue;
                }
                // one set, without its name
                let v = match v {
                    Value::Object(m)
                        if key == "observability"
                            && m.keys().any(|k| SIGNALS.contains(&k.as_str())) =>
                    {
                        json!({ DEFAULT: m })
                    }
                    v => v,
                };
                let (mut m, names) = named(v, &path, p);
                match key.as_str() {
                    "networks" => titled(&mut m),
                    "sources" => {
                        for name in &names {
                            from_file(name, &mut m, base, notes, p);
                        }
                        first(&mut notes.source_names, names);
                    }
                    "stages" => first(&mut notes.stage_names, names),
                    "observability" => first(&mut notes.set_names, names),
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

/// A source with `file`: what that file has, in its place.
fn from_file(
    name: &str,
    sources: &mut Map<String, Value>,
    base: &Path,
    notes: &mut Notes,
    p: &mut Problems,
) {
    let Some(file) = sources.get(name).and_then(|s| s.get("file")) else {
        return;
    };
    let at = format!("infrastructure.sources.{name}");
    let file = match file {
        Value::String(file) if sources[name].as_object().is_some_and(|m| m.len() == 1) => {
            base.join(file)
        }
        _ => return p.error(at, "file: its path, and the rest goes in it"),
    };
    let read = match std::fs::read_to_string(&file) {
        Ok(text) => match yaml::parse(&text) {
            Ok(Value::Null) => json!({}),
            Ok(v @ Value::Object(_)) => v,
            Ok(_) => return p.error(at, format!("{}: not a map", file.display())),
            Err(e) => return p.error(at, format!("{}: {e}", file.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let missing = format!("{} isn't there yet: it has no services", file.display());
            p.warn(at, missing);
            json!({})
        }
        Err(e) => return p.error(at, format!("{}: {e}", file.display())),
    };
    notes.source_files.insert(name.to_owned(), file);
    sources.insert(name.to_owned(), read);
}

/// The names of a file go before the ones of what it includes, that was read first.
fn first(all: &mut Vec<String>, mut names: Vec<String>) {
    all.retain(|n| !names.contains(n));
    names.append(all);
    *all = names;
}

/// Takes out of what was read before a source or a signal that this file changes for one of another adapter: the settings of one
/// aren't the ones of the other. Nor does a source with a file of its own keep anything of before.
pub fn replace(merged: &mut Value, doc: &Value, notes: &Notes) {
    let adapter = |v: Option<&Value>| {
        v.and_then(|v| v.get("adapter"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let section = |key: &str| {
        let m = doc.pointer(&format!("/infrastructure/{key}"));
        m.and_then(Value::as_object).cloned().unwrap_or_default()
    };
    let mut all: Vec<(Vec<String>, String, bool)> = vec![];
    for name in section("sources").keys() {
        let whole = notes.source_files.contains_key(name);
        all.push((vec!["sources".into()], name.clone(), whole));
    }
    for (set, signals) in section("observability") {
        for signal in signals.as_object().into_iter().flat_map(Map::keys) {
            let parent = vec!["observability".into(), set.clone()];
            all.push((parent, signal.clone(), false));
        }
    }
    for (parent, key, whole) in all {
        let of = |v: &Value| {
            let mut v = v.get("infrastructure")?;
            for part in parent.iter().chain([&key]) {
                v = v.get(part)?;
            }
            Some(v.clone())
        };
        let new = adapter(of(doc).as_ref());
        if whole || (new.is_some() && new != adapter(of(merged).as_ref())) {
            let mut v = merged.get_mut("infrastructure");
            for part in &parent {
                v = v.and_then(|v| v.get_mut(part));
            }
            if let Some(before) = v.and_then(Value::as_object_mut) {
                before.remove(&key);
            }
        }
    }
}

/// What `infrastructure` says for one stage.
pub struct Lowered {
    /// The views, as written.
    pub views: Map<String, Value>,
    pub stage: StageInfo,
    pub stages: Vec<StageInfo>,
    pub sources: BTreeMap<String, SourceDoc>,
    pub mappings: Map<String, Value>,
}

/// The stages, without anything of them being checked but their names: there is always one.
pub fn stages(doc: &Value, notes: &Notes) -> Vec<StageInfo> {
    let declared = doc.pointer("/infrastructure/stages");
    let text = |s: &Value, key: &str| {
        s.get(key)
            .and_then(|v| serde_json::from_value::<Text>(v.clone()).ok())
    };
    let mut out: Vec<StageInfo> = notes
        .stage_names
        .iter()
        .filter_map(|name| {
            let s = declared?.get(name)?;
            Some(StageInfo {
                title: text(s, "title").unwrap_or_else(|| Text::Plain(name.clone())),
                description: text(s, "description").unwrap_or_default(),
                sources: match s.get("sources") {
                    Some(Value::Array(all)) => {
                        let all = all.iter().filter_map(Value::as_str);
                        all.map(str::to_owned).collect()
                    }
                    _ => notes.source_names.clone(),
                },
                default: false,
                name: name.clone(),
            })
        })
        .collect();
    if out.is_empty() {
        // the platforms of the older form are its sources too
        let platforms = doc.get("platforms").and_then(Value::as_object);
        let mut sources = notes.source_names.clone();
        for name in platforms.into_iter().flat_map(Map::keys) {
            if !sources.contains(name) {
                sources.push(name.clone());
            }
        }
        out.push(StageInfo {
            name: DEFAULT.into(),
            title: Text::Plain(DEFAULT.into()),
            description: Text::default(),
            sources,
            default: true,
        });
    }
    let default = out.iter().position(|s| s.name == DEFAULT).unwrap_or(0);
    out[default].default = true;
    out
}

/// What `infrastructure` says, in the sections `build` reads, as a stage has it (the default one, if none is asked for).
pub fn lower(
    doc: &mut Value,
    asked: Option<&str>,
    notes: &mut Notes,
    p: &mut Problems,
) -> Option<Lowered> {
    let stages = stages(doc, notes);
    let names: Vec<&str> = stages.iter().map(|s| s.name.as_str()).collect();
    let found = match asked {
        Some(name) => stages.iter().find(|s| s.name == name),
        None => stages.iter().find(|s| s.default),
    };
    let Some(stage) = found.cloned() else {
        let asked = asked.unwrap_or_default();
        p.error(
            "infrastructure.stages",
            format!("no stage `{asked}` ({})", names.join(", ")),
        );
        return None;
    };
    grants(doc, &stage.name, &names, p);
    let mut infrastructure = match doc.as_object_mut().and_then(|d| d.remove("infrastructure")) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let mut part = |key: &str| match infrastructure.remove(key) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let (sources, mappings, declared) = (part("sources"), part("mappings"), part("stages"));
    for (name, s) in &declared {
        let path = format!("infrastructure.stages.{name}");
        if !crate::view::valid_name(name) {
            p.error(&path, "a name is letters, digits, - _ . (at most 64)");
        }
        let keys = s.as_object().into_iter().flat_map(Map::keys);
        for key in keys.filter(|k| !STAGE.contains(&k.as_str())) {
            let known = STAGE.join(", ");
            p.error(format!("{path}.{key}"), format!("unknown key ({known})"));
        }
        if s.get("sources").is_some_and(|v| !v.is_array()) {
            p.error(format!("{path}.sources"), "a list of sources, by name");
        }
    }
    let at = format!("infrastructure.stages.{}", stage.name);
    let own = declared.get(&stage.name).cloned().unwrap_or(Value::Null);
    if let Some(vars) = own.get("vars").filter(|v| !v.is_null()) {
        if vars.is_object() {
            put(doc, "vars", vars.clone());
        } else {
            p.error(format!("{at}.vars"), "a map");
        }
    }

    let mut older = Map::new();
    for name in &stage.sources {
        let Some(Value::Object(source)) = sources.get(name) else {
            if let Some(platform) = doc.pointer(&format!("/platforms/{name}")) {
                older.insert(name.clone(), platform.clone());
                continue;
            }
            p.error(format!("{at}.sources"), format!("unknown source `{name}`"));
            continue;
        };
        // a file that isn't there yet
        if source.is_empty() {
            continue;
        }
        let path = format!("infrastructure.sources.{name}");
        notes
            .moved
            .insert(format!("platforms.{name}"), path.clone());
        if let Some(e) = literal_secret(&Value::Object(source.clone())) {
            p.error(&path, e);
            continue;
        }
        let mut source = source.clone();
        source.remove("title");
        if source
            .get("adapter")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            p.error(path, "without its adapter: docker, kubernetes or host");
            continue;
        }
        if let Some(services) = mapped(source.remove("mapping"), &mappings, &path, p) {
            source.insert("services".into(), services);
        }
        over(doc, "platforms", json!({ name: source }));
    }
    for key in ["networks", "volumeMappings", "placement"] {
        let all = part(key);
        if !all.is_empty() {
            put(doc, key, Value::Object(all));
        }
    }

    let mut sets = part("observability");
    let set = match own.get("observability") {
        None | Some(Value::Null) => sets
            .contains_key(DEFAULT)
            .then(|| DEFAULT.to_owned())
            .or_else(|| notes.set_names.first().cloned()),
        Some(Value::String(name)) if sets.contains_key(name) => Some(name.clone()),
        Some(v) => {
            let known = notes.set_names.join(", ");
            p.warn(
                format!("{at}.observability"),
                format!("unknown {v} ({known}): it has none"),
            );
            None
        }
    };
    let signals = set.map(|set| {
        // where it is written: without its name, when it has none
        let path = if notes.set_names.len() == 1 && set == DEFAULT {
            "infrastructure.observability".to_owned()
        } else {
            format!("infrastructure.observability.{set}")
        };
        match sets.remove(&set) {
            Some(Value::Object(m)) => (m, path),
            _ => (Map::new(), path),
        }
    });
    let (signals, path) = signals.unwrap_or_default();
    if !(signals.is_empty() && mappings.is_empty()) {
        let lowered = observability(signals, &path, &mappings, notes, p);
        over(doc, "observability", lowered);
    }
    let sources = sources
        .into_iter()
        .chain(older)
        .map(|(name, written)| {
            let there = written.as_object().is_some_and(|m| !m.is_empty());
            let source = SourceDoc {
                written: there.then_some(written),
                file: notes.source_files.get(&name).cloned(),
            };
            (name, source)
        })
        .collect();
    Some(Lowered {
        views: part("views"),
        stage,
        stages,
        sources,
        mappings,
    })
}

/// The services a mapping says a source has, each with what the source calls it; none, without a mapping.
pub fn services_of(
    mapping: Option<&Value>,
    mappings: &Map<String, Value>,
) -> Result<Option<BTreeMap<String, Option<String>>>, String> {
    let mut p = Problems::default();
    let services = mapped(mapping.cloned(), mappings, "source", &mut p);
    if p.failed() {
        let errors = p.into_failed().errors;
        let said: Vec<String> = errors.iter().map(ToString::to_string).collect();
        return Err(said.join("; "));
    }
    let Some(Value::Object(services)) = services else {
        return Ok(None);
    };
    let text = |v: &Value| v.as_str().map(str::to_owned);
    Ok(Some(
        services.iter().map(|(s, v)| (s.clone(), text(v))).collect(),
    ))
}

/// The key of a source that has a secret written in it, and not the variable that has it: the file may be anywhere.
pub fn literal_secret(source: &Value) -> Option<String> {
    for key in ["password", "passphrase"] {
        let Some(value) = source.get("ssh").and_then(|s| s.get(key)) else {
            continue;
        };
        let text = value
            .as_str()
            .unwrap_or(if value.is_null() { "" } else { "?" });
        let variable = text
            .strip_prefix("${")
            .and_then(|t| t.strip_suffix('}'))
            .is_some_and(|name| !name.trim_end_matches(':').contains([':', '$', '{', '}']));
        if !(text.is_empty() || variable) {
            return Some(format!(
                "ssh.{key}: a variable that has it (${{NAME}}), and not what it is"
            ));
        }
    }
    None
}

/// The services a source has, by name, each with what the source calls it: the ones of its mapping, by its name or in place.
/// None, of a source without one: it has the ones it is found with.
fn mapped(
    mapping: Option<Value>,
    mappings: &Map<String, Value>,
    path: &str,
    p: &mut Problems,
) -> Option<Value> {
    let path = format!("{path}.mapping");
    let mapping = match mapping {
        None | Some(Value::Null) => return None,
        Some(Value::String(name)) => match mappings.get(&name) {
            Some(m) => m.clone(),
            None => {
                p.error(path, format!("unknown mapping `{name}`"));
                return None;
            }
        },
        Some(v @ Value::Object(_)) => v,
        Some(_) => {
            p.error(path, "the name of a mapping, or a map with its `services`");
            return None;
        }
    };
    let mut out = Map::new();
    match mapping.get("services") {
        Some(Value::Object(all)) => {
            for (service, workload) in all {
                match workload {
                    Value::String(_) | Value::Null => {
                        out.insert(service.clone(), workload.clone());
                    }
                    _ => p.error(
                        format!("{path}.services.{service}"),
                        "what the source calls it",
                    ),
                }
            }
        }
        // the ones it calls the same
        Some(Value::Array(all)) => {
            for service in all {
                match service {
                    Value::String(name) => {
                        out.insert(name.clone(), Value::Null);
                    }
                    _ => p.error(format!("{path}.services"), "the names of the services"),
                }
            }
        }
        _ => {
            p.error(
                path,
                "without its `services`: each one with what the source calls it",
            );
            return None;
        }
    }
    Some(Value::Object(out))
}

/// What each credential may do in a stage: what its `stages` says of it, in the place of its `grant`. The rules of a credential
/// that says something of the stage only count if they name it too.
fn grants(doc: &mut Value, stage: &str, names: &[&str], p: &mut Problems) {
    let credentials = doc
        .pointer_mut("/auth/credentials")
        .and_then(Value::as_object_mut);
    for (name, c) in credentials.into_iter().flatten() {
        let path = format!("auth.credentials.{name}");
        let own = take_stage(c, stage, names, &path, p);
        if let Some(Value::Array(rules)) = c.get_mut("permissions") {
            let mut kept = vec![];
            for (i, mut rule) in rules.drain(..).enumerate() {
                let path = format!("{path}.permissions[{i}]");
                let its = take_stage(&mut rule, stage, names, &path, p);
                if own.is_none() || its.is_some() {
                    if let Some(grant) = its {
                        rule["grant"] = grant;
                    }
                    kept.push(rule);
                }
            }
            *rules = kept;
        }
        if let Some(grant) = own {
            c["grant"] = grant;
        }
    }
}

/// What `stages` of a credential or a rule says of a stage. An unknown name is fatal: it would be a permission nobody meant.
fn take_stage(
    v: &mut Value,
    stage: &str,
    names: &[&str],
    path: &str,
    p: &mut Problems,
) -> Option<Value> {
    match v.as_object_mut()?.remove("stages")? {
        Value::Object(mut m) => {
            for (name, grant) in &m {
                if !names.contains(&name.as_str()) {
                    p.error(format!("{path}.stages.{name}"), "unknown stage");
                }
                if !grant.is_array() {
                    p.error(format!("{path}.stages.{name}"), "a list of permissions");
                }
            }
            m.remove(stage)
        }
        _ => {
            p.error(format!("{path}.stages"), "stage → its permissions");
            None
        }
    }
}

/// The name of a store, its adapter's if it has none of its own, and the rest of what it says.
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
    at: &str,
    mappings: &Map<String, Value>,
    notes: &mut Notes,
    p: &mut Problems,
) -> Value {
    let mut out = Map::new();
    let mut mapped = None;
    for (signal, body) in signals {
        let path = format!("{at}.{signal}");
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
