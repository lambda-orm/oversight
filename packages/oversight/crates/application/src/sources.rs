//! Where the services run, as the definition has it (§4.9): the use cases that read a source, try it and save it. What they need
//! of the outside is asked by a port: the files (`SourceFiles`), the variables (`Variables`), the platforms (`PlatformProbe`) and
//! the supervision that has to go on with what was saved (`Supervision`).
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use oversight_config::{Loaded, SourceDoc, StageInfo, emit_yaml};
use oversight_domain::{Catalog, Service};
use serde_json::{Map, Value, json};

use crate::{AppError, AppResult, Caller, Reached, Registry};

/// The files the sources are in.
pub trait SourceFiles: Send + Sync {
    /// Its text; none, of one that isn't there.
    fn read(&self, file: &Path) -> AppResult<Option<Vec<u8>>>;
    fn write(&self, file: &Path, text: &[u8]) -> AppResult<()>;
    fn remove(&self, file: &Path) -> AppResult<()>;
    /// Whether it can be written, there or not.
    fn writable(&self, file: &Path) -> bool;
}

/// The variables of the environment.
pub trait Variables: Send + Sync {
    fn get(&self, name: &str) -> Option<String>;
}

/// Tries the connection to what an adapter reaches.
pub trait PlatformProbe: Send + Sync {
    fn check(&self, adapter: &str, settings: &Map<String, Value>) -> Result<Reached, String>;
}

impl PlatformProbe for Registry {
    fn check(&self, adapter: &str, settings: &Map<String, Value>) -> Result<Reached, String> {
        Registry::check(self, adapter, settings)
    }
}

/// What supervises with the sources.
pub trait Supervision {
    /// Goes on with the definition as it is now; if it can't, it stays as it was and says why.
    fn reload(&self) -> Result<(), Vec<String>>;
}

/// What a stage was loaded with, of the sources.
pub struct StageSources {
    /// Every one, of this stage or not, as written.
    all: BTreeMap<String, SourceDoc>,
    mappings: Map<String, Value>,
    stages: Vec<StageInfo>,
    /// The vars of the scenario, resolved: a source may name them.
    vars: Value,
}

impl StageSources {
    pub fn of(loaded: &Loaded) -> Self {
        Self {
            all: loaded.sources.clone(),
            mappings: loaded.mappings.clone(),
            stages: loaded.stages.clone(),
            vars: loaded.merged.get("vars").cloned().unwrap_or(Value::Null),
        }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.all.keys().map(String::as_str)
    }

    fn found(&self, name: &str) -> AppResult<&SourceDoc> {
        let source = self.all.get(name);
        source.ok_or_else(|| AppError::NotFound(format!("source `{name}`")))
    }

    fn stages_of(&self, source: &str) -> Vec<&str> {
        let has = |s: &&StageInfo| s.sources.iter().any(|n| n == source);
        let all = self.stages.iter().filter(has);
        all.map(|s| s.name.as_str()).collect()
    }
}

/// Who asks about the sources. One is of every stage, so `admin` in only some of them isn't enough.
pub struct SourceAdmin<'a> {
    pub caller: &'a Caller,
    /// It has `admin` in every stage.
    pub everywhere: bool,
}

impl SourceAdmin<'_> {
    pub(crate) fn allowed(&self) -> AppResult<()> {
        if self.caller.local || self.everywhere {
            Ok(())
        } else {
            Err(AppError::Forbidden(
                "the definition: permission `admin`, in every stage".into(),
            ))
        }
    }
}

pub struct Sources {
    files: Box<dyn SourceFiles>,
    variables: Box<dyn Variables>,
    platforms: Box<dyn PlatformProbe>,
    read_only: bool,
    /// One change at a time.
    changing: Mutex<()>,
}

/// A source is a few keys and its mapping.
const MAX_BYTES: usize = 64 * 1024;

const HEADER: &str = "# Where services run (docs/OVERSIGHT.md §4.9). The IDE of oversight writes it; it can be edited by hand too, and then\n# oversight is restarted. ${NAME} and ${NAME:default} are variables of the scenario or of the environment of oversight.\n";
const NO_FILE: &str = "the definition has it among the rest: with `{ name: …, file: sources/NAME.yaml }`, it is saved in that file";

impl Sources {
    pub fn new(
        files: Box<dyn SourceFiles>,
        variables: Box<dyn Variables>,
        platforms: Box<dyn PlatformProbe>,
        read_only: bool,
    ) -> Self {
        Self {
            files,
            variables,
            platforms,
            read_only,
            changing: Mutex::new(()),
        }
    }

    /// Why a source can't be saved.
    fn fixed(&self, source: &SourceDoc) -> Option<&'static str> {
        if self.read_only {
            Some("this oversight is read-only")
        } else if source.file.is_none() {
            Some(NO_FILE)
        } else {
            None
        }
    }

    /// Every source, of any stage, in short.
    pub fn list(&self, stage: &StageSources, who: &SourceAdmin) -> AppResult<Value> {
        who.allowed()?;
        let all = stage.all.iter().map(|(name, s)| {
            let of = |key: &str| s.written.as_ref().and_then(|w| w.get(key)).cloned();
            json!({
                "name": name,
                "title": of("title"),
                "adapter": of("adapter"),
                "editable": self.fixed(s).is_none(),
                "stages": stage.stages_of(name),
            })
        });
        Ok(json!({ "sources": all.collect::<Vec<_>>() }))
    }

    /// A source as it is written, and whether it can be saved.
    pub fn get(&self, stage: &StageSources, name: &str, who: &SourceAdmin) -> AppResult<Value> {
        who.allowed()?;
        let source = stage.found(name)?;
        let why = self.fixed(source);
        let mappings: BTreeMap<&String, _> = stage
            .mappings
            .iter()
            .filter(|(_, m)| m.get("services").is_some())
            .filter_map(|(name, m)| {
                Some((
                    name,
                    oversight_config::services_of(Some(m), &stage.mappings).ok()?,
                ))
            })
            .collect();
        Ok(json!({
            "name": name,
            "source": source.written,
            "file": source.file,
            "editable": why.is_none(),
            "why": why,
            "stages": stage.stages_of(name),
            "mappings": mappings,
        }))
    }

    /// Tries the connection of a source, saved or not, with the variables of a stage, changing nothing.
    pub fn test(
        &self,
        stage: &StageSources,
        catalog: &Catalog,
        name: &str,
        source: &Value,
        who: &SourceAdmin,
    ) -> AppResult<Value> {
        who.allowed()?;
        stage.found(name)?;
        checked(source)?;
        let mut used = BTreeMap::new();
        let env = |name: &str| self.variables.get(name);
        let whole = json!({ "source": source, "mappings": stage.mappings });
        let tried = oversight_config::expand_settings(source, &stage.vars, &env, &mut used)
            .and_then(|resolved| {
                let (adapter, settings) = checked(&resolved).map_err(|e| e.to_string())?;
                self.platforms.check(&adapter, &settings)
            })
            .and_then(|reached| {
                let whole =
                    oversight_config::expand_settings(&whole, &stage.vars, &env, &mut used)?;
                let mappings = whole["mappings"].as_object().cloned().unwrap_or_default();
                let has = oversight_config::services_of(whole["source"].get("mapping"), &mappings)?;
                Ok((reached, has))
            })
            // what a variable has isn't told
            .map_err(|e| hidden(e, &used));
        let (mut reached, has) = match tried {
            Ok(r) => r,
            Err(e) => return Ok(told(false, Some(e), Reached::default(), 0, &[])),
        };
        let expected = expected(catalog, name, has, &mut reached.notes);
        let missing: Vec<&str> = expected
            .iter()
            .filter(|(_, workload)| !reached.workloads.contains(workload))
            .map(|(service, _)| service.as_str())
            .collect();
        Ok(told(true, None, reached, expected.len(), &missing))
    }

    /// Saves a source in its file and supervises with it. If that can't be done, the file is left as it was.
    pub fn save(
        &self,
        stage: &StageSources,
        name: &str,
        source: &Value,
        who: &SourceAdmin,
        supervision: &dyn Supervision,
    ) -> AppResult<()> {
        who.allowed()?;
        checked(source)?;
        let _guard = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let doc = stage.found(name)?;
        if let Some(why) = self.fixed(doc) {
            return Err(AppError::Conflict(why.into()));
        }
        let Some(file) = &doc.file else {
            return Err(AppError::Conflict(NO_FILE.into()));
        };
        let before = self.files.read(file)?;
        let restore = || match &before {
            Some(text) => self.files.write(file, text),
            None => self.files.remove(file),
        };
        let empty = Map::new();
        let text = format!(
            "{HEADER}{}",
            emit_yaml(source.as_object().unwrap_or(&empty))
        );
        if let Err(e) = self.files.write(file, text.as_bytes()) {
            let _ = restore();
            return Err(e);
        }
        supervision.reload().map_err(|errors| {
            let mut said = errors.join("; ");
            if let Err(e) = restore() {
                said.push_str(&format!(" (and {} wasn't restored: {e})", file.display()));
            }
            AppError::Invalid(said)
        })
    }
}

/// The services a source should have, each with what it calls it: the ones of its mapping or, without one, the ones that no
/// other source of the stage has.
fn expected(
    catalog: &Catalog,
    name: &str,
    mapping: Option<BTreeMap<String, Option<String>>>,
    notes: &mut Vec<String>,
) -> Vec<(String, String)> {
    let services = catalog.services.values();
    let Some(mapping) = mapping else {
        let own =
            |s: &&Service| s.runs.is_empty() || s.runs.iter().any(|r| r.source == name && !r.found);
        return services
            .filter(own)
            .map(|s| (s.id.to_string(), s.workload.clone()))
            .collect();
    };
    let mut out = vec![];
    for (service, called) in mapping {
        let known = services
            .clone()
            .find(|s| s.id.name == service || s.id.to_string() == service);
        match known {
            Some(s) => out.push((
                s.id.to_string(),
                called.unwrap_or_else(|| s.workload.clone()),
            )),
            None => notes.push(format!("`{service}` isn't a service of the domain")),
        }
    }
    out
}

/// How a test ended, always with every field.
fn told(ok: bool, error: Option<String>, r: Reached, services: usize, missing: &[&str]) -> Value {
    json!({
        "ok": ok,
        "error": error,
        "version": r.version,
        "hosts": r.hosts,
        "workloads": r.workloads,
        "services": services,
        "missing": missing,
        "notes": r.notes
    })
}

/// The adapter and the settings of a source.
fn checked(source: &Value) -> AppResult<(String, Map<String, Value>)> {
    let wrong = |e: &str| AppError::Invalid(format!("the source: {e}"));
    let mut settings = source
        .as_object()
        .cloned()
        .ok_or_else(|| wrong("a map with its adapter"))?;
    if source.to_string().len() > MAX_BYTES {
        return Err(wrong("too big"));
    }
    for key in ["file", "name"] {
        if settings.contains_key(key) {
            return Err(wrong(&format!("`{key}` is of the definition")));
        }
    }
    settings.remove("title");
    settings.remove("mapping");
    let adapter = settings.remove("adapter");
    match adapter.as_ref().and_then(Value::as_str) {
        Some(a) if !a.is_empty() => Ok((a.to_owned(), settings)),
        _ => Err(wrong("without its adapter")),
    }
}

/// An error with the name of each variable in the place of its value, the longest first.
fn hidden(mut error: String, used: &BTreeMap<String, String>) -> String {
    let mut all: Vec<_> = used.iter().filter(|(_, v)| v.len() > 2).collect();
    all.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    for (name, value) in all {
        error = error.replace(value.as_str(), &format!("${{{name}}}"));
    }
    error
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_error_says_the_variable_and_not_what_it_has() {
        let used = [("HOST", "10.0.0.1"), ("PORT", "10.0.0.1:2375"), ("N", "1")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()));
        let e = hidden(
            "10.0.0.1:2375 and 10.0.0.1: refused (1)".into(),
            &used.into(),
        );
        assert_eq!(e, "${PORT} and ${HOST}: refused (1)");
    }
}
