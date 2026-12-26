//! The scenario (docs/OVERSIGHT.md §4): its fragments joined by
//! `include` and merged, `${…}` resolved, checked (fatal or warning, §4.7),
//! and the domain's catalog built from it. Only files are read.
mod definition;
mod doc;
mod interp;
mod merge;
mod places;
mod summary;
mod view;
mod yaml;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use oversight_domain::catalog::place;
use oversight_domain::{
    About, Catalog, Crossing, Layer, License, Node, NodeId, Order, Relation, Service, Site, Stage,
    Text, VolumeUse,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

pub use interp::{expand, fill, known_placeholder, placeholders};
pub use places::{NetworkInfo, VolumeInfo};
pub use summary::{Definition, PlatformInfo, SourceInfo, StageInfo};
pub use view::{ViewSource, parse_view, read_view, valid_name as valid_view_name};
pub use yaml::parse as parse_yaml;

/// The scenario's format this code reads.
pub const VERSION: u64 = 1;

/// The permissions a credential can be given (§11.2).
pub const PERMISSIONS: [&str; 8] = [
    "read",
    "control",
    "scale",
    "logs",
    "telemetry",
    "access",
    "layout",
    "admin",
];

const SECTIONS: [&str; 19] = [
    "version",
    "include",
    "vars",
    "instance",
    "platforms",
    "observability",
    "auth",
    "peers",
    "extensions",
    "defaults",
    "services",
    "nodes",
    "layers",
    "sites",
    "stages",
    "order",
    "volumes",
    "volumeMappings",
    "networks",
];

const DEFAULTS: [&str; 7] = [
    "platform",
    "workload",
    "scale",
    "links",
    "observability",
    "layer",
    "attributes",
];

/// What the caller knows how to build: names of adapters and extensions. None
/// = not checked.
#[derive(Default)]
pub struct Options {
    /// Where fragments are looked for after the including file's directory.
    pub fragment_dirs: Vec<PathBuf>,
    pub platform_adapters: Option<Vec<String>>,
    pub telemetry_adapters: Option<Vec<String>>,
    pub credential_adapters: Option<Vec<String>>,
    pub extensions: Option<Vec<String>>,
    /// The stage to load (§4.9), instead of the one the scenario says.
    pub stage: Option<String>,
}

/// A problem in the scenario, with the key it is at.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.path.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.path, self.message)
        }
    }
}

/// It can't be used: the fatal errors, and the warnings found until then.
#[derive(Debug)]
pub struct Failed {
    pub errors: Vec<Problem>,
    pub warnings: Vec<Problem>,
}

#[derive(Debug, Serialize)]
pub struct Instance {
    pub name: String,
    pub description: Text,
    pub site: String,
    pub stages: Vec<String>,
    pub socket: Option<String>,
    pub socket_group: Option<String>,
    pub http_listen: Option<String>,
    #[serde(with = "secs")]
    pub poll_interval: Duration,
    #[serde(with = "secs")]
    pub status_cache_ttl: Duration,
    pub state_dir: Option<String>,
    pub initial_state: Option<String>,
    pub initial_stopped: Vec<NodeId>,
    pub port_forward: bool,
    pub port_forward_max: u32,
    #[serde(with = "secs")]
    pub port_forward_idle: Duration,
    pub console: bool,
    pub shells: Vec<String>,
}

mod secs {
    use std::time::Duration;
    pub fn serialize<S: serde::Serializer>(d: &Duration, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_f64(d.as_secs_f64())
    }
}

#[derive(Debug, Serialize)]
pub struct Platform {
    pub adapter: String,
    pub default: bool,
    pub settings: Map<String, Value>,
}

#[derive(Debug, Serialize)]
pub struct Peer {
    pub url: String,
    pub token: Option<String>,
    pub site: String,
    #[serde(with = "secs")]
    pub timeout: Duration,
}

#[derive(Debug, Serialize)]
pub struct Scenario {
    pub instance: Instance,
    pub platforms: BTreeMap<String, Platform>,
    /// As written: each telemetry adapter checks its own block.
    pub observability: Value,
    pub auth: Value,
    pub peers: BTreeMap<String, Peer>,
    pub extensions: BTreeMap<String, Value>,
    pub catalog: Catalog,
    /// The stage it was loaded with, if it has any.
    pub stage: Option<String>,
    /// Every stage it has.
    pub stages: Vec<String>,
    /// What it defines besides its services and views, to be told.
    pub definition: Definition,
    /// The views, in their order. `default` is what is shown at first.
    pub views: Vec<ViewSource>,
}

#[derive(Debug)]
pub struct Loaded {
    pub scenario: Scenario,
    pub warnings: Vec<Problem>,
    /// The merged document as it is in its stage, `${…}` resolved.
    pub merged: Value,
    /// Key path → the file it came from.
    pub origins: BTreeMap<String, String>,
}

/// Loads a scenario with the process's environment.
pub fn load(path: &Path, options: &Options) -> Result<Loaded, Failed> {
    load_with(path, options, &|name| std::env::var(name).ok())
}

/// Loads a scenario over a given environment.
pub fn load_with(
    path: &Path,
    options: &Options,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Loaded, Failed> {
    let mut p = Problems::default();
    let mut merged = Value::Object(Map::new());
    let mut origins = BTreeMap::new();
    let mut dirs = options.fragment_dirs.clone();
    // The top file may add where fragments are (instance.fragmentPath).
    if let Ok(text) = std::fs::read_to_string(path)
        && let Ok(top) = yaml::parse(&text)
        && let Some(extra) = top
            .pointer("/instance/fragmentPath")
            .and_then(Value::as_array)
    {
        let base = path.parent().unwrap_or(Path::new("."));
        dirs.extend(extra.iter().filter_map(Value::as_str).map(|d| base.join(d)));
    }
    let mut seen = Vec::new();
    let mut notes = definition::Notes::default();
    read(
        path,
        &dirs,
        &mut seen,
        &mut merged,
        &mut origins,
        &mut notes,
        &mut p,
    );
    if p.failed() {
        p.rename(|path| notes.written(path));
        return Err(p.into_failed());
    }
    if let Some(o) = merged.as_object_mut() {
        o.remove("include");
    }
    // before `${…}`: what the other stages need isn't asked for
    let (stage, views) =
        definition::lower(&mut merged, options.stage.as_deref(), &mut notes, &mut p);
    if p.failed() {
        p.rename(|path| notes.written(path));
        return Err(p.into_failed());
    }
    resolve_vars(&mut merged, env, &mut p);
    if p.failed() {
        p.rename(|path| notes.written(path));
        return Err(p.into_failed());
    }
    let scenario = build(&merged, options, &mut p).map(|mut s| {
        s.stages = notes.stages.clone();
        for name in s.catalog.stages.keys() {
            if !s.stages.contains(name) {
                s.stages.push(name.clone());
            }
        }
        s.stage = stage.or_else(|| s.instance.stages.first().cloned());
        let (volumes, networks) = places::attach(&merged, &mut s.catalog, &mut p);
        s.definition = summary::definition(&s, std::mem::take(&mut notes.declared));
        s.definition.volumes = volumes;
        s.definition.networks = networks;
        s.views = read_views(&views, &notes.views, &s.catalog, env, &mut p);
        s
    });
    p.rename(|path| notes.written(path));
    match scenario {
        Some(scenario) if !p.failed() => Ok(Loaded {
            scenario,
            warnings: p.warnings,
            merged,
            origins,
        }),
        _ => Err(p.into_failed()),
    }
}

/// The merged document with the values of secret-looking keys hidden.
pub fn masked(v: &Value) -> Value {
    fn secret(k: &str) -> bool {
        let k = k.to_ascii_lowercase();
        [
            "token",
            "password",
            "secret",
            "apikey",
            "api_key",
            "headers",
            "credential",
        ]
        .iter()
        .any(|s| k.contains(s))
    }
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, v)| {
                    let v = if secret(k) && !v.is_null() {
                        Value::String("***".into())
                    } else {
                        masked(v)
                    };
                    (k.clone(), v)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(masked).collect()),
        other => other.clone(),
    }
}

#[derive(Default)]
struct Problems {
    errors: Vec<Problem>,
    warnings: Vec<Problem>,
}

impl Problems {
    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.errors.push(Problem {
            path: path.into(),
            message: message.into(),
        });
    }
    fn warn(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.warnings.push(Problem {
            path: path.into(),
            message: message.into(),
        });
    }
    fn rename(&mut self, written: impl Fn(&str) -> String) {
        for p in self.errors.iter_mut().chain(&mut self.warnings) {
            p.path = written(&p.path);
        }
    }
    fn failed(&self) -> bool {
        !self.errors.is_empty()
    }
    fn into_failed(self) -> Failed {
        Failed {
            errors: self.errors,
            warnings: self.warnings,
        }
    }
}

/// Reads a file and its includes, depth first, each include below the file
/// that names it.
fn read(
    path: &Path,
    dirs: &[PathBuf],
    seen: &mut Vec<PathBuf>,
    merged: &mut Value,
    origins: &mut BTreeMap<String, String>,
    notes: &mut definition::Notes,
    p: &mut Problems,
) {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if seen.contains(&canonical) {
        p.error(
            "include",
            format!("{} includes itself (a cycle)", path.display()),
        );
        return;
    }
    let shown = path.display().to_string();
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return p.error("include", format!("{shown}: {e}")),
    };
    let doc = match yaml::parse(&text) {
        Ok(Value::Null) => Value::Object(Map::new()),
        Ok(v @ Value::Object(_)) => v,
        Ok(_) => return p.error("", format!("{shown}: not a map")),
        Err(e) => return p.error("", format!("{shown}: {e}")),
    };
    seen.push(canonical);
    let includes: Vec<String> = match doc.get("include") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        Some(_) => {
            p.error("include", format!("{shown}: include is a list of files"));
            vec![]
        }
    };
    let base = path.parent().unwrap_or(Path::new("."));
    for inc in includes {
        match find(&inc, base, dirs) {
            Some(f) => read(&f, dirs, seen, merged, origins, notes, p),
            None => p.error(
                "include",
                format!("{shown}: `{inc}` not found here nor in the fragment paths"),
            ),
        }
    }
    seen.pop();
    let doc = definition::normalize(doc, base, &shown, notes, p);
    merge::merge(merged, doc, &shown, origins, "");
}

/// The views, each from its file or its block. One that is wrong is left out with a warning (§4.7).
fn read_views(
    views: &Map<String, Value>,
    order: &[String],
    catalog: &Catalog,
    env: &dyn Fn(&str) -> Option<String>,
    p: &mut Problems,
) -> Vec<ViewSource> {
    let mut out = vec![];
    for name in order {
        let Some(block) = views.get(name) else {
            continue;
        };
        let path = format!("infrastructure.views.{name}");
        if !view::valid_name(name) {
            p.warn(
                path,
                "a name is letters, digits, - _ . (at most 64): left out",
            );
            continue;
        }
        let read = match block.get("file") {
            None => parse_view(name, block),
            Some(Value::String(file)) => {
                if block.as_object().is_some_and(|b| b.len() > 1) {
                    Err("with a file, the rest goes in it".into())
                } else {
                    interp::expand(file, env).and_then(|f| read_view(name, Path::new(&f)))
                }
            }
            Some(_) => Err("file: the path of its file".into()),
        };
        match read {
            Ok(v) => {
                if v.view.shown(catalog).is_empty() {
                    p.warn(path, "it shows nothing of this stage");
                }
                out.push(v);
            }
            Err(e) => p.warn(path, format!("{e}: left out")),
        }
    }
    out
}

fn find(name: &str, base: &Path, dirs: &[PathBuf]) -> Option<PathBuf> {
    let here = base.join(name);
    if here.is_file() {
        return Some(here);
    }
    dirs.iter().map(|d| d.join(name)).find(|f| f.is_file())
}

/// `${…}` everywhere. A var may name another var (in any order) or the
/// environment; a cycle is an error.
fn resolve_vars(doc: &mut Value, env: &dyn Fn(&str) -> Option<String>, p: &mut Problems) {
    let raw: BTreeMap<String, String> = match doc.get("vars") {
        Some(Value::Object(v)) => v
            .iter()
            .map(|(k, v)| {
                let text = match v {
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                (k.clone(), text)
            })
            .collect(),
        _ => BTreeMap::new(),
    };
    let resolver = Vars {
        raw: &raw,
        env,
        done: std::cell::RefCell::new(BTreeMap::new()),
        visiting: std::cell::RefCell::new(Vec::new()),
        cycle: std::cell::RefCell::new(None),
    };
    let mut vars = BTreeMap::new();
    for k in raw.keys() {
        match resolver.var(k) {
            Ok(v) => {
                vars.insert(k.clone(), v);
            }
            Err(e) => p.error(format!("vars.{k}"), e),
        }
    }
    let lookup = |name: &str| vars.get(name).cloned().or_else(|| env(name));
    walk_strings(doc, "", &mut |path, s| match interp::expand(s, &lookup) {
        Ok(t) => *s = t,
        Err(e) => p.error(path, e),
    });
    if let Some(o) = doc.as_object_mut() {
        o.insert(
            "vars".into(),
            Value::Object(
                vars.into_iter()
                    .map(|(k, v)| (k, Value::String(v)))
                    .collect(),
            ),
        );
    }
}

struct Vars<'a> {
    raw: &'a BTreeMap<String, String>,
    env: &'a dyn Fn(&str) -> Option<String>,
    done: std::cell::RefCell<BTreeMap<String, Result<String, String>>>,
    visiting: std::cell::RefCell<Vec<String>>,
    /// The error of a var named from inside another (a cycle, a missing value).
    cycle: std::cell::RefCell<Option<String>>,
}

impl Vars<'_> {
    fn var(&self, name: &str) -> Result<String, String> {
        if let Some(r) = self.done.borrow().get(name) {
            return r.clone();
        }
        if self.visiting.borrow().iter().any(|v| v == name) {
            let chain = self.visiting.borrow().join(" → ");
            return Err(format!("a cycle of vars: {chain} → {name}"));
        }
        self.visiting.borrow_mut().push(name.to_owned());
        let text = self.raw.get(name).cloned().unwrap_or_default();
        let r = interp::expand(&text, &|n| self.lookup(n));
        // A cycle found below is reported as an error of this var.
        let r = match self.cycle.take() {
            Some(e) => Err(e),
            None => r,
        };
        self.visiting.borrow_mut().pop();
        self.done.borrow_mut().insert(name.to_owned(), r.clone());
        r
    }

    fn lookup(&self, name: &str) -> Option<String> {
        if self.raw.contains_key(name) {
            return match self.var(name) {
                Ok(v) => Some(v),
                Err(e) => {
                    self.cycle.replace(Some(e));
                    None
                }
            };
        }
        (self.env)(name)
    }
}

fn walk_strings(v: &mut Value, path: &str, f: &mut dyn FnMut(&str, &mut String)) {
    match v {
        Value::String(s) => f(path, s),
        Value::Array(a) => {
            for (i, x) in a.iter_mut().enumerate() {
                walk_strings(x, &format!("{path}[{i}]"), f);
            }
        }
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                if p != "vars" {
                    walk_strings(x, &p, f);
                }
            }
        }
        _ => {}
    }
}

fn section<T: DeserializeOwned>(doc: &Value, key: &str, p: &mut Problems) -> Option<T> {
    let v = doc.get(key).cloned().unwrap_or(Value::Null);
    let v = if v.is_null() {
        Value::Object(Map::new())
    } else {
        v
    };
    serde_json::from_value(v)
        .map_err(|e| p.error(key, e.to_string()))
        .ok()
}

fn entries<T: DeserializeOwned>(doc: &Value, key: &str, p: &mut Problems) -> Vec<(String, T)> {
    let Some(Value::Object(m)) = doc.get(key) else {
        if doc.get(key).is_some_and(|v| !v.is_null()) {
            p.error(key, "a map");
        }
        return vec![];
    };
    m.iter()
        .filter_map(|(k, v)| {
            let v = if v.is_null() {
                Value::Object(Map::new())
            } else {
                v.clone()
            };
            serde_json::from_value(v)
                .map(|t| (k.clone(), t))
                .map_err(|e| p.error(format!("{key}.{k}"), e.to_string()))
                .ok()
        })
        .collect()
}

/// `15s`, `500ms`, `2m`, `1h`, or a number of seconds.
pub fn duration(text: &str) -> Option<Duration> {
    let t = text.trim();
    let (n, unit) = t
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or((t, "s"), |i| (&t[..i], &t[i..]));
    let n: f64 = n.parse().ok()?;
    let secs = match unit {
        "ms" => n / 1000.0,
        "s" => n,
        "m" => n * 60.0,
        "h" => n * 3600.0,
        _ => return None,
    };
    (secs >= 0.0).then(|| Duration::from_secs_f64(secs))
}

fn dur(text: Option<&String>, default: u64, path: &str, p: &mut Problems) -> Duration {
    match text {
        None => Duration::from_secs(default),
        Some(t) => duration(t).unwrap_or_else(|| {
            p.error(path, format!("`{t}` isn't a duration (15s, 500ms, 2m)"));
            Duration::from_secs(default)
        }),
    }
}

/// Checks every `{{…}}` of a part: unknown ones are fatal or a warning.
fn check_placeholders(v: &Value, path: &str, fatal: bool, in_auth: bool, p: &mut Problems) {
    let mut v = v.clone();
    walk_strings(&mut v, path, &mut |at, s| {
        for name in interp::placeholders(s) {
            if !interp::known_placeholder(name, in_auth) {
                let msg = format!("unknown placeholder {{{{{name}}}}}");
                if fatal {
                    p.error(at, msg);
                } else {
                    p.warn(at, msg);
                }
            }
        }
    });
}

#[allow(clippy::too_many_lines)]
fn build(doc: &Value, options: &Options, p: &mut Problems) -> Option<Scenario> {
    if let Some(o) = doc.as_object() {
        for k in o.keys() {
            if !SECTIONS.contains(&k.as_str()) {
                p.error(k.as_str(), "unknown section");
            }
        }
    }
    match doc.get("version").and_then(Value::as_u64) {
        Some(VERSION) => {}
        Some(v) => p.error(
            "version",
            format!("version {v}: this oversight reads version {VERSION}"),
        ),
        None => p.error("version", format!("missing (version: {VERSION})")),
    }
    if doc.get("instance").is_none() {
        p.error("instance", "missing");
        return None;
    }
    let inst: doc::InstanceDoc = section(doc, "instance", p)?;
    for key in ["instance", "platforms"] {
        if let Some(v) = doc.get(key) {
            check_placeholders(v, key, true, false, p);
        }
    }
    if let Some(v) = doc.get("auth") {
        check_placeholders(v, "auth", true, true, p);
    }
    for key in [
        "observability",
        "defaults",
        "services",
        "nodes",
        "peers",
        "extensions",
    ] {
        if let Some(v) = doc.get(key) {
            check_placeholders(v, key, false, false, p);
        }
    }
    if !NodeId::valid_part(&inst.site) {
        p.error(
            "instance.site",
            format!("`{}` isn't a site id (lower case, digits, -)", inst.site),
        );
    }

    // Platforms.
    let mut platforms = BTreeMap::new();
    for (name, pd) in entries::<doc::PlatformDoc>(doc, "platforms", p) {
        if let Some(known) = &options.platform_adapters
            && !known.contains(&pd.adapter)
        {
            p.error(
                format!("platforms.{name}.adapter"),
                format!("no platform adapter `{}`", pd.adapter),
            );
        }
        platforms.insert(
            name,
            Platform {
                adapter: pd.adapter,
                default: pd.default,
                settings: pd.settings,
            },
        );
    }
    let defaults: Vec<&String> = platforms
        .iter()
        .filter(|(_, x)| x.default)
        .map(|(k, _)| k)
        .collect();
    if defaults.len() > 1 {
        p.error("platforms", "more than one platform is `default: true`");
    }
    let default_platform = defaults.first().map(|s| (*s).clone()).or_else(|| {
        (platforms.len() == 1)
            .then(|| platforms.keys().next().cloned())
            .flatten()
    });

    // Sites and stages.
    let mut sites = BTreeMap::new();
    for (id, sd) in entries::<doc::SiteDoc>(doc, "sites", p) {
        if !NodeId::valid_part(&id) {
            p.error(
                format!("sites.{id}"),
                "not a site id (lower case, digits, -)",
            );
        }
        sites.insert(
            id.clone(),
            Site {
                name: sd.name.unwrap_or_else(|| Text::Plain(id.clone())),
                description: sd.description,
                id,
            },
        );
    }
    if sites.is_empty() {
        sites.insert(
            inst.site.clone(),
            Site {
                id: inst.site.clone(),
                name: Text::Plain(inst.site.clone()),
                description: Text::default(),
            },
        );
    } else if !sites.contains_key(&inst.site) {
        p.error(
            "instance.site",
            format!("`{}` isn't one of `sites`", inst.site),
        );
    }
    let mut stage_docs = BTreeMap::new();
    for (id, sd) in entries::<doc::StageDoc>(doc, "stages", p) {
        for (k, site) in sd.placement.groups.iter().chain(&sd.placement.services) {
            if !sites.contains_key(site) {
                p.error(
                    format!("stages.{id}.placement.{k}"),
                    format!("unknown site `{site}`"),
                );
            }
        }
        stage_docs.insert(id, sd);
    }
    for s in &inst.stages {
        if !stage_docs.contains_key(s) {
            p.error("instance.stages", format!("unknown stage `{s}`"));
        }
    }
    let mut stages: BTreeMap<String, Stage> = stage_docs
        .iter()
        .map(|(id, sd)| {
            (
                id.clone(),
                Stage {
                    id: id.clone(),
                    name: sd.name.clone().unwrap_or_else(|| Text::Plain(id.clone())),
                    description: sd.description.clone(),
                    groups: sd.placement.groups.clone(),
                    services: sd.placement.services.clone(),
                    crossings: vec![],
                },
            )
        })
        .collect();
    let active: Vec<&Stage> = inst.stages.iter().filter_map(|s| stages.get(s)).collect();

    // Defaults, merged under each service.
    let defaults_v = doc.get("defaults").cloned().unwrap_or(Value::Null);
    if let Some(o) = defaults_v.as_object() {
        for k in o.keys() {
            if !DEFAULTS.contains(&k.as_str()) {
                p.error(format!("defaults.{k}"), "unknown key");
            }
        }
    }

    // Services.
    let mut services = BTreeMap::new();
    let mut relation_docs: Vec<(NodeId, Vec<doc::RelationDoc>)> = vec![];
    if let Some(Value::Object(m)) = doc.get("services") {
        for (key, raw) in m {
            let path = format!("services.{key}");
            let mut v = defaults_v.clone();
            if !v.is_object() {
                v = Value::Object(Map::new());
            }
            let mut ignore = BTreeMap::new();
            merge::merge(
                &mut v,
                if raw.is_null() {
                    Value::Object(Map::new())
                } else {
                    raw.clone()
                },
                "",
                &mut ignore,
                "",
            );
            let sd: doc::ServiceDoc = match serde_json::from_value(v) {
                Ok(s) => s,
                Err(e) => {
                    p.error(path, e.to_string());
                    continue;
                }
            };
            let (key_site, name) = NodeId::split(key);
            if !NodeId::valid_part(name) || key_site.is_some_and(|s| !NodeId::valid_part(s)) {
                p.error(
                    &path,
                    "not a service id (name or site/name: lower case, digits, -)",
                );
                continue;
            }
            let own = key_site.or(sd.site.as_deref());
            let site = place(name, sd.group.as_deref(), own, &active, &inst.site).to_owned();
            if !sites.contains_key(&site) {
                p.error(&path, format!("unknown site `{site}`"));
            }
            let id = NodeId::new(&site, name);
            if services.contains_key(&id) {
                p.error(&path, format!("`{id}` is declared twice"));
                continue;
            }
            let supervised = site == inst.site;
            let platform = sd.platform.clone().or_else(|| default_platform.clone());
            if supervised {
                match &platform {
                    None => p.error(&path, "no platform (and no default one)"),
                    Some(pl) if !platforms.contains_key(pl) => {
                        p.error(
                            format!("{path}.platform"),
                            format!("unknown platform `{pl}`"),
                        );
                    }
                    _ => {}
                }
            }
            let values = |n: &str| match n {
                "name" => Some(name.to_owned()),
                "id" => Some(id.to_string()),
                "site" => Some(site.clone()),
                _ => n
                    .strip_prefix("attributes.")
                    .and_then(|a| sd.attributes.get(a))
                    .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)),
            };
            let workload = interp::fill(sd.workload.as_deref().unwrap_or("{{name}}"), &values);
            let wl = workload.clone();
            let with_workload = |n: &str| {
                if n == "workload" {
                    Some(wl.clone())
                } else {
                    values(n)
                }
            };
            let links = sd
                .links
                .iter()
                .map(|(k, u)| (k.clone(), interp::fill(u, &with_workload)))
                .collect();
            let mut page = |key: &str, url: Option<String>| {
                let url = interp::fill(&url?, &with_workload);
                if url.starts_with("https://") || url.starts_with("http://") {
                    return Some(url);
                }
                p.warn(
                    format!("{path}.{key}"),
                    format!("`{url}` isn't an http(s) URL: left out"),
                );
                None
            };
            let mut about = About {
                repository_url: page("repositoryUrl", sd.repository_url),
                site_url: page("siteUrl", sd.site_url),
                wiki_url: page("wikiUrl", sd.wiki_url),
                license: sd.license.map(|l| License {
                    url: page("license.url", l.url),
                    name: l.name,
                }),
                protocols: sd.protocols,
            };
            if about.protocols.is_empty() {
                for protocol in sd.ports.values().filter_map(|n| n.protocol.as_ref()) {
                    if !about.protocols.contains(protocol) {
                        about.protocols.push(protocol.clone());
                    }
                }
            }
            if sd.scale.min > sd.scale.max {
                p.error(format!("{path}.scale"), "min is above max");
            }
            relation_docs.push((id.clone(), sd.relations));
            services.insert(
                id.clone(),
                Service {
                    id,
                    description: sd.description,
                    group: sd.group,
                    layer: sd.layer,
                    icon: sd.icon,
                    criticality: sd.criticality,
                    tags: sd.tags,
                    attributes: sd.attributes,
                    protected: sd.protected,
                    optional: sd.optional,
                    platform,
                    workload,
                    scale: sd.scale,
                    ports: sd.ports,
                    endpoints: sd.endpoints,
                    health: sd.health,
                    requires: sd.requires,
                    links,
                    about,
                    volumes: sd
                        .volumes
                        .into_iter()
                        .map(|v| match v {
                            doc::VolumeUseDoc::Name(name) => VolumeUse {
                                name,
                                path: None,
                                read_only: false,
                                mapped: None,
                            },
                            doc::VolumeUseDoc::Whole(v) => VolumeUse {
                                name: v.name,
                                path: v.path,
                                read_only: v.read_only,
                                mapped: None,
                            },
                        })
                        .collect(),
                    networks: vec![],
                    relations: vec![],
                    observability: sd.observability,
                    expose: sd.expose,
                    supervised,
                },
            );
        }
    } else if doc.get("services").is_some_and(|v| !v.is_null()) {
        p.error("services", "a map");
    }

    // Nodes.
    let mut nodes = BTreeMap::new();
    let mut node_links: Vec<(NodeId, Vec<doc::RelationDoc>, Option<String>)> = vec![];
    for (key, nd) in entries::<doc::NodeDoc>(doc, "nodes", p) {
        let (key_site, name) = NodeId::split(&key);
        let site = key_site
            .or(nd.site.as_deref())
            .unwrap_or(&inst.site)
            .to_owned();
        if !NodeId::valid_part(name) || !sites.contains_key(&site) {
            p.error(
                format!("nodes.{key}"),
                format!("not a node id, or unknown site `{site}`"),
            );
            continue;
        }
        let id = NodeId::new(&site, name);
        if services.contains_key(&id) || nodes.contains_key(&id) {
            p.error(format!("nodes.{key}"), format!("`{id}` is declared twice"));
            continue;
        }
        node_links.push((id.clone(), nd.relations, nd.derives_from));
        nodes.insert(
            id.clone(),
            Node {
                name: nd.name.unwrap_or_else(|| Text::Plain(name.to_owned())),
                id,
                kind: nd.kind,
                description: nd.description,
                layer: nd.layer,
                icon: nd.icon,
                links: nd.links,
                relations: vec![],
                derives_from: None,
            },
        );
    }

    // Layers.
    let mut layers: Vec<Layer> = entries::<doc::LayerDoc>(doc, "layers", p)
        .into_iter()
        .map(|(id, l)| Layer {
            name: l.name.unwrap_or_else(|| Text::Plain(id.clone())),
            id,
            order: l.order,
            groups: l.groups,
            description: l.description,
        })
        .collect();
    if layers.is_empty() {
        layers = layers_of_groups(doc);
    }
    layers.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));

    let order_doc: doc::OrderDoc = section(doc, "order", p).unwrap_or_default();
    let mut catalog = Catalog {
        site: inst.site.clone(),
        stages_active: inst.stages.clone(),
        services,
        nodes,
        layers,
        sites,
        stages: BTreeMap::new(),
        order: Order {
            start: order_doc.start,
            stop: order_doc.stop,
        },
    };

    // References: relations, derivesFrom, crossings, layers, order.
    let resolve = |c: &Catalog, r: &str, from: &str, path: &str, p: &mut Problems| {
        let id = c.resolve(r, from);
        if id.is_none() {
            p.error(
                path,
                format!("`{r}` isn't a node (or names more than one: say site/name)"),
            );
        }
        id
    };
    let mut rels: Vec<(NodeId, Vec<Relation>)> = vec![];
    for (id, docs) in &relation_docs {
        let list = docs
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let path = format!("services.{}.relations[{i}].to", id.name);
                resolve(&catalog, &r.to, &id.site, &path, p).map(|to| Relation {
                    to,
                    label: r.label.clone(),
                    kind: r.kind,
                    required: r.required,
                })
            })
            .collect();
        rels.push((id.clone(), list));
    }
    let mut node_rels: Vec<(NodeId, Vec<Relation>, Option<NodeId>)> = vec![];
    for (id, docs, derives) in &node_links {
        let list = docs
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let path = format!("nodes.{}.relations[{i}].to", id.name);
                resolve(&catalog, &r.to, &id.site, &path, p).map(|to| Relation {
                    to,
                    label: r.label.clone(),
                    kind: r.kind,
                    required: r.required,
                })
            })
            .collect();
        let derives = derives.as_deref().and_then(|d| {
            resolve(
                &catalog,
                d,
                &id.site,
                &format!("nodes.{}.derivesFrom", id.name),
                p,
            )
        });
        node_rels.push((id.clone(), list, derives));
    }
    for (id, list) in rels {
        if let Some(s) = catalog.services.get_mut(&id) {
            s.relations = list;
        }
    }
    for (id, list, derives) in node_rels {
        if let Some(n) = catalog.nodes.get_mut(&id) {
            n.relations = list;
            n.derives_from = derives;
        }
    }
    for (sid, sd) in &stage_docs {
        let crossings = sd
            .crossings
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let path = format!("stages.{sid}.crossings[{i}]");
                // An inactive stage places nodes elsewhere: only its form is checked.
                let (from, to) = if inst.stages.contains(sid) {
                    (
                        resolve(&catalog, &c.from, &inst.site, &path, p)?,
                        resolve(&catalog, &c.to, &inst.site, &path, p)?,
                    )
                } else {
                    (
                        qualified(&c.from, &catalog, &path, p)?,
                        qualified(&c.to, &catalog, &path, p)?,
                    )
                };
                Some(Crossing {
                    from,
                    to,
                    via: c.via.clone(),
                })
            })
            .collect();
        if let Some(st) = stages.get_mut(sid) {
            st.crossings = crossings;
        }
    }
    catalog.stages = stages;
    let groups: BTreeSet<&str> = catalog
        .services
        .values()
        .filter_map(|s| s.group.as_deref())
        .collect();
    let layer_ids: BTreeSet<&str> = catalog.layers.iter().map(|l| l.id.as_str()).collect();
    for s in catalog.services.values() {
        if let Some(l) = &s.layer
            && !layer_ids.contains(l.as_str())
        {
            p.warn(
                format!("services.{}.layer", s.id.name),
                format!("unknown layer `{l}`"),
            );
        }
    }
    for n in catalog.nodes.values() {
        if let Some(l) = &n.layer
            && !layer_ids.contains(l.as_str())
        {
            p.warn(
                format!("nodes.{}.layer", n.id.name),
                format!("unknown layer `{l}`"),
            );
        }
    }
    for (key, list) in [
        ("order.start", &catalog.order.start),
        ("order.stop", &catalog.order.stop),
    ] {
        for x in list {
            let known = groups.contains(x.as_str())
                || catalog
                    .services
                    .keys()
                    .any(|id| id.name == *x || id.to_string() == *x);
            if !known {
                p.error(key, format!("`{x}` is neither a group nor a service"));
            }
        }
    }

    // The instance.
    let mut initial_stopped = vec![];
    for s in &inst.initial.stopped {
        match catalog.resolve(s, &inst.site) {
            Some(id) if catalog.services.get(&id).is_some_and(|x| x.supervised) => {
                initial_stopped.push(id)
            }
            _ => p.error(
                "instance.initial.stopped",
                format!("`{s}` isn't a supervised service"),
            ),
        }
    }
    if let Some(state) = &inst.initial.state
        && !matches!(state.as_str(), "running" | "stopped" | "maintenance")
    {
        p.error(
            "instance.initial.state",
            format!("`{state}`: running, stopped or maintenance"),
        );
    }
    let instance = Instance {
        poll_interval: dur(inst.poll_interval.as_ref(), 15, "instance.pollInterval", p),
        status_cache_ttl: dur(
            inst.status_cache_ttl.as_ref(),
            2,
            "instance.statusCacheTtl",
            p,
        ),
        port_forward_idle: dur(
            inst.access.port_forward.idle_timeout.as_ref(),
            900,
            "instance.access.portForward.idleTimeout",
            p,
        ),
        name: inst.name,
        description: inst.description,
        site: inst.site,
        stages: inst.stages,
        socket: inst.api.socket,
        socket_group: inst.api.socket_group,
        http_listen: inst.api.http.map(|h| h.listen),
        state_dir: inst.state_dir,
        initial_state: inst.initial.state,
        initial_stopped,
        port_forward: inst.access.port_forward.enabled,
        port_forward_max: inst.access.port_forward.max_active,
        console: inst.access.console.enabled,
        shells: inst.access.console.shells,
    };

    let observability = doc.get("observability").cloned().unwrap_or(Value::Null);
    check_observability(&observability, &catalog, options, p);
    let auth = doc.get("auth").cloned().unwrap_or(Value::Null);
    check_auth(&auth, options, p);
    let mut peers = BTreeMap::new();
    for (name, pd) in entries::<doc::PeerDoc>(doc, "peers", p) {
        let path = format!("peers.{name}");
        let (Some(url), Some(site)) = (pd.url.filter(|u| !u.is_empty()), pd.site) else {
            p.warn(&path, "needs url and site: left out");
            continue;
        };
        if !catalog.sites.contains_key(&site) {
            p.warn(&path, format!("unknown site `{site}`: left out"));
            continue;
        }
        let timeout = pd
            .timeout
            .as_deref()
            .and_then(duration)
            .unwrap_or(Duration::from_secs(3));
        peers.insert(
            name,
            Peer {
                url,
                token: pd.token,
                site,
                timeout,
            },
        );
    }
    let mut extensions = BTreeMap::new();
    if let Some(Value::Object(m)) = doc.get("extensions") {
        for (name, v) in m {
            if let Some(known) = &options.extensions
                && !known.contains(name)
            {
                p.warn(format!("extensions.{name}"), "no such extension: left out");
                continue;
            }
            extensions.insert(name.clone(), v.clone());
        }
    }
    Some(Scenario {
        instance,
        platforms,
        observability,
        auth,
        peers,
        extensions,
        catalog,
        stage: None,
        stages: vec![],
        definition: Definition::default(),
        views: vec![],
    })
}

/// A `site/name` of a known site, without asking whether it exists.
fn qualified(text: &str, catalog: &Catalog, path: &str, p: &mut Problems) -> Option<NodeId> {
    match NodeId::split(text) {
        (Some(site), name) if catalog.sites.contains_key(site) && NodeId::valid_part(name) => {
            Some(NodeId::new(site, name))
        }
        _ => {
            p.error(
                path,
                format!("`{text}`: a crossing of another stage names site/name"),
            );
            None
        }
    }
}

/// Telemetry never stops supervision: everything here is a warning.
fn check_observability(obs: &Value, catalog: &Catalog, options: &Options, p: &mut Problems) {
    let mut sources: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for signal in ["metrics", "logs", "traces", "errors", "ui"] {
        let Some(Value::Object(m)) = obs.get(signal) else {
            continue;
        };
        for (name, src) in m {
            let path = format!("observability.{signal}.{name}");
            match src.get("adapter").and_then(Value::as_str) {
                None => p.warn(&path, "no adapter: left out"),
                Some(a) => {
                    if let Some(known) = &options.telemetry_adapters
                        && !known.iter().any(|k| k == a)
                    {
                        p.warn(&path, format!("no telemetry adapter `{a}`: left out"));
                        continue;
                    }
                    sources.entry(signal).or_default().insert(name.as_str());
                }
            }
        }
    }
    for s in catalog.services.values() {
        let Some(o) = s.observability.as_object() else {
            continue;
        };
        for signal in ["metrics", "logs", "traces", "errors"] {
            if let Some(Value::String(src)) = o.get(signal)
                && !sources
                    .get(signal)
                    .is_some_and(|x| x.contains(src.as_str()))
            {
                p.warn(
                    format!("services.{}.observability.{signal}", s.id.name),
                    format!("unknown {signal} source `{src}`"),
                );
            }
        }
    }
}

/// Credentials and their permissions: an error here is fatal (it decides
/// who may do what).
fn check_auth(auth: &Value, options: &Options, p: &mut Problems) {
    let Some(o) = auth.as_object() else {
        if !auth.is_null() {
            p.error("auth", "a map");
        }
        return;
    };
    for k in o.keys() {
        if !matches!(k.as_str(), "socket" | "credentials" | "metrics") {
            p.error(format!("auth.{k}"), "unknown key");
        }
    }
    let grants = |v: Option<&Value>, path: &str, p: &mut Problems| {
        for g in v.and_then(Value::as_array).into_iter().flatten() {
            if !g.as_str().is_some_and(|g| PERMISSIONS.contains(&g)) {
                p.error(
                    path,
                    format!("unknown permission {g} ({})", PERMISSIONS.join(", ")),
                );
            }
        }
    };
    let Some(Value::Object(creds)) = o.get("credentials") else {
        return;
    };
    for (name, c) in creds {
        let path = format!("auth.credentials.{name}");
        let adapter = c.get("adapter").and_then(Value::as_str).unwrap_or_default();
        let known = options.credential_adapters.as_ref().map_or_else(
            || ["jwt", "token", "none"].contains(&adapter),
            |k| k.iter().any(|x| x == adapter),
        );
        if !known {
            p.error(
                format!("{path}.adapter"),
                format!("no credential adapter `{adapter}`"),
            );
        }
        grants(c.get("grant"), &format!("{path}.grant"), p);
        for (i, rule) in c
            .get("permissions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            grants(
                rule.get("grant"),
                &format!("{path}.permissions[{i}].grant"),
                p,
            );
        }
        if adapter == "token"
            && c.get("token")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
        {
            p.error(
                format!("{path}.token"),
                "a token credential needs its token",
            );
        }
    }
}

/// The layers of a scenario that declares none: one for each group, by their names.
fn layers_of_groups(doc: &Value) -> Vec<Layer> {
    let services = doc.get("services").and_then(Value::as_object);
    let groups: BTreeSet<&str> = services
        .into_iter()
        .flat_map(Map::values)
        .filter_map(|s| s.get("group").and_then(Value::as_str))
        .collect();
    let layer = |group: &str| Layer {
        id: group.to_owned(),
        name: Text::Plain(group.to_owned()),
        order: 0,
        groups: vec![group.to_owned()],
        description: Text::default(),
    };
    groups.into_iter().map(layer).collect()
}

#[cfg(test)]
mod tests;
