//! The definition, changed one thing at a time (docs/OVERSIGHT.md §4.10): what there is and in which file, what is written of a thing,
//! and saving it or taking it out. What is saved is supervised with at once; if it can't be loaded, every file stays as it was.
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use oversight_config::{DefinitionFile, Options, emit_yaml, items, parse_yaml, rewrite};
use serde_json::{Map, Value, json};

use crate::{AppError, AppResult, SourceAdmin, SourceFiles, Supervision};

/// The most one thing may weigh.
const MAX_BYTES: usize = 64 * 1024;
/// The sections whose things may have a file each, and its folder.
const OWN: [&str; 2] = ["sources", "views"];
/// What a view's file has besides what is edited here.
const OF_VIEW: [&str; 2] = ["name", "layout"];

/// What is asked to be written of a thing.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub value: Value,
    /// Its file, as it was told; without it, the one it is in or, if it is new, where such things go.
    pub file: Option<String>,
    /// The file as whoever changes it saw it: if it is another one now, nothing is changed.
    pub revision: Option<String>,
}

pub struct Definitions {
    config: PathBuf,
    options: Options,
    files: Box<dyn SourceFiles>,
    read_only: bool,
    /// One change at a time.
    changing: Mutex<()>,
}

/// What a file says of a thing.
struct Part {
    /// Where it is written: a file of its own, or one of the definition.
    file: PathBuf,
    own: bool,
    shared: bool,
    value: Value,
    text: String,
}

/// A file and what it has to have; none, that it isn't there.
type Write = (PathBuf, Option<String>);

impl Definitions {
    pub fn new(
        config: &Path,
        options: Options,
        files: Box<dyn SourceFiles>,
        read_only: bool,
    ) -> Self {
        Self {
            config: config.to_owned(),
            options,
            files,
            read_only,
            changing: Mutex::new(()),
        }
    }

    fn read(&self) -> AppResult<Vec<DefinitionFile>> {
        oversight_config::files(&self.config, &self.options).map_err(|f| {
            let all: Vec<String> = f.errors.iter().map(ToString::to_string).collect();
            AppError::Conflict(format!("the definition can't be read: {}", all.join("; ")))
        })
    }

    fn folder(&self) -> &Path {
        self.config.parent().unwrap_or(Path::new("."))
    }

    /// A file as it is told: from the folder of the definition.
    fn shown(&self, file: &Path) -> String {
        file.strip_prefix(self.folder())
            .unwrap_or(file)
            .display()
            .to_string()
    }

    /// Why a file can't be written.
    fn fixed(&self, file: &Path, shared: bool) -> Option<&'static str> {
        if self.read_only {
            Some("this oversight is read-only")
        } else if shared {
            Some("it comes with oversight")
        } else if !self.files.writable(file) {
            Some("oversight can't write this file")
        } else {
            None
        }
    }

    /// The files, and the things of each section with the files they are in.
    pub fn list(&self, who: &SourceAdmin) -> AppResult<Value> {
        who.allowed()?;
        let files = self.read()?;
        let mut sections = Map::new();
        for (_, section) in items::SECTIONS.iter().chain(&items::WHOLE) {
            let mut all: Vec<(String, Vec<String>)> = vec![];
            for f in &files {
                for (name, _) in items::items(&f.doc, section) {
                    let file = self.shown(&f.path);
                    match all.iter_mut().find(|(n, _)| *n == name) {
                        Some((_, files)) => files.push(file),
                        None => all.push((name, vec![file])),
                    }
                }
            }
            let all = all
                .into_iter()
                .map(|(name, files)| json!({ "name": name, "files": files }));
            sections.insert((*section).to_owned(), all.collect());
        }
        let files = files.iter().map(|f| {
            let why = self.fixed(&f.path, f.shared);
            json!({ "file": self.shown(&f.path), "editable": why.is_none(), "why": why })
        });
        Ok(json!({ "files": files.collect::<Vec<_>>(), "sections": sections }))
    }

    /// What is written of a thing, in each file that says something of it. Where two say the same key, the first one is right.
    pub fn get(&self, section: &str, name: &str, who: &SourceAdmin) -> AppResult<Value> {
        who.allowed()?;
        items::valid(section, name).map_err(AppError::Invalid)?;
        let parts = self.parts(&self.read()?, section, name)?;
        if parts.is_empty() {
            return Err(missing(section, name));
        }
        let parts = parts.iter().map(|p| {
            let why = self.fixed(&p.file, p.shared);
            json!({
                "file": self.shown(&p.file),
                "own": p.own,
                "editable": why.is_none(),
                "why": why,
                "value": p.value,
                "yaml": yaml_of(&p.value),
                "revision": revision(&p.text),
            })
        });
        Ok(json!({ "section": section, "name": name, "parts": parts.collect::<Vec<_>>() }))
    }

    fn parts(&self, files: &[DefinitionFile], section: &str, name: &str) -> AppResult<Vec<Part>> {
        let mut out = vec![];
        for f in files {
            let Some(value) = items::item(&f.doc, section, name) else {
                continue;
            };
            let part = match own_file(section, &value) {
                Some(file) if file.contains("${") => {
                    return Err(AppError::Conflict(format!(
                        "its file is `{file}`, with a variable: edit it by hand"
                    )));
                }
                Some(file) => {
                    let file = f.path.parent().unwrap_or(Path::new(".")).join(file);
                    let text = self.text(&file)?.unwrap_or_default();
                    let value = parse_yaml(&text).map_err(|e| {
                        AppError::Conflict(format!("{} can't be read: {e}", self.shown(&file)))
                    })?;
                    Part {
                        value,
                        own: true,
                        shared: f.shared,
                        text,
                        file,
                    }
                }
                None => Part {
                    value,
                    own: false,
                    shared: f.shared,
                    text: f.text.clone(),
                    file: f.path.clone(),
                },
            };
            out.push(Part {
                value: edited(section, part.value.clone()),
                ..part
            });
        }
        Ok(out)
    }

    fn text(&self, file: &Path) -> AppResult<Option<String>> {
        let text = self.files.read(file)?.map(String::from_utf8).transpose();
        text.map_err(|_| AppError::Conflict(format!("{} isn't text", self.shown(file))))
    }

    /// Saves a thing, there or new, and supervises with it. It answers with the file and the warnings that weren't there before.
    pub fn save(
        &self,
        section: &str,
        name: &str,
        change: &Change,
        who: &SourceAdmin,
        supervision: &dyn Supervision,
    ) -> AppResult<Value> {
        who.allowed()?;
        items::valid(section, name).map_err(AppError::Invalid)?;
        let value = checked(section, &change.value)?;
        let _guard = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let files = self.read()?;
        let parts = self.parts(&files, section, name)?;
        let (file, writes) = if parts.is_empty() {
            self.new_one(&files, section, name, value, change)?
        } else {
            self.changed(&files, &parts, section, name, value, change)?
        };
        let warnings = self.apply(&writes, supervision)?;
        Ok(json!({ "ok": true, "file": self.shown(&file), "warnings": warnings }))
    }

    fn changed(
        &self,
        files: &[DefinitionFile],
        parts: &[Part],
        section: &str,
        name: &str,
        value: Value,
        change: &Change,
    ) -> AppResult<(PathBuf, Vec<Write>)> {
        let part = match &change.file {
            Some(file) => parts.iter().find(|p| self.shown(&p.file) == *file),
            None => parts
                .iter()
                .find(|p| self.fixed(&p.file, p.shared).is_none())
                .or(parts.first()),
        };
        let Some(part) = part else {
            // a file more that says something of it
            return self.new_one(files, section, name, value, change);
        };
        if let Some(why) = self.fixed(&part.file, part.shared) {
            return Err(AppError::Conflict(format!(
                "{}: {why}",
                self.shown(&part.file)
            )));
        }
        if change
            .revision
            .as_ref()
            .is_some_and(|r| *r != revision(&part.text))
        {
            return Err(AppError::Conflict(format!(
                "{} has changed since it was read: read it again",
                self.shown(&part.file)
            )));
        }
        let text = if part.own {
            let before = parse_yaml(&part.text).map_err(AppError::Conflict)?;
            self.rewritten(&part.file, &part.text, &whole(section, &before, value))?
        } else {
            let mut doc = parse_yaml(&part.text).map_err(AppError::Conflict)?;
            let before = items::item(&doc, section, name).unwrap_or_default();
            let new = whole(section, &before, value);
            items::set(&mut doc, section, name, Some(new)).map_err(AppError::Invalid)?;
            self.rewritten(&part.file, &part.text, &doc)?
        };
        Ok((part.file.clone(), vec![(part.file.clone(), Some(text))]))
    }

    /// A thing that a file didn't have: in one of the definition or, a source or a view, in one of its own.
    fn new_one(
        &self,
        files: &[DefinitionFile],
        section: &str,
        name: &str,
        value: Value,
        change: &Change,
    ) -> AppResult<(PathBuf, Vec<Write>)> {
        let asked = change.file.clone().or_else(|| {
            OWN.contains(&section)
                .then(|| format!("{section}/{name}.yaml"))
        });
        let there = |file: &String| files.iter().find(|f| self.shown(&f.path) == *file);
        let good = |f: &&DefinitionFile| self.fixed(&f.path, f.shared).is_none();
        let own = asked.as_ref().filter(|f| there(f).is_none());
        let into = match (&asked, own) {
            (Some(file), None) => there(file),
            _ => files.iter().find(good).or(files.first()),
        };
        let Some(into) = into else {
            return Err(AppError::Conflict("no file to write it in".into()));
        };
        if let Some(why) = self.fixed(&into.path, into.shared) {
            return Err(AppError::Conflict(format!(
                "{}: {why}",
                self.shown(&into.path)
            )));
        }
        let mut writes = vec![];
        let written = match own {
            None => value,
            Some(file) => {
                if !OWN.contains(&section) {
                    return Err(AppError::Invalid(format!(
                        "`{file}` isn't a file of the definition"
                    )));
                }
                let path = into
                    .path
                    .parent()
                    .unwrap_or(Path::new("."))
                    .join(relative(file)?);
                if self.files.read(&path)?.is_some() {
                    return Err(AppError::Conflict(format!("`{file}` is already there")));
                }
                let mut whole = Map::new();
                if section == "views" {
                    whole.insert("name".into(), json!(name));
                }
                whole.extend(value.as_object().cloned().unwrap_or_default());
                writes.push((path, Some(emit(&Value::Object(whole)))));
                json!({ "file": file })
            }
        };
        let mut doc = into.doc.clone();
        items::set(&mut doc, section, name, Some(written)).map_err(AppError::Invalid)?;
        let text = self.rewritten(&into.path, &into.text, &doc)?;
        writes.push((into.path.clone(), Some(text)));
        let file = writes.first().map_or(&into.path, |(f, _)| f).clone();
        Ok((file, writes))
    }

    /// Takes a thing out: of the file that is asked for or, without one, of every one that says something of it.
    pub fn remove(
        &self,
        section: &str,
        name: &str,
        file: Option<&str>,
        who: &SourceAdmin,
        supervision: &dyn Supervision,
    ) -> AppResult<Value> {
        who.allowed()?;
        items::valid(section, name).map_err(AppError::Invalid)?;
        let _guard = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let files = self.read()?;
        let mut writes = vec![];
        for f in &files {
            let Some(value) = items::item(&f.doc, section, name) else {
                continue;
            };
            let folder = f.path.parent().unwrap_or(Path::new("."));
            let own = own_file(section, &value).map(|file| folder.join(file));
            let at = own.as_ref().unwrap_or(&f.path);
            if file.is_some_and(|file| self.shown(at) != file) {
                continue;
            }
            for path in own.iter().chain([&f.path]) {
                // one that isn't there yet has nothing to be taken out
                if self.files.read(path)?.is_none() {
                    continue;
                }
                if let Some(why) = self.fixed(path, f.shared) {
                    return Err(AppError::Conflict(format!("{}: {why}", self.shown(path))));
                }
            }
            let mut doc = f.doc.clone();
            items::set(&mut doc, section, name, None).map_err(AppError::Invalid)?;
            writes.push((
                f.path.clone(),
                Some(self.rewritten(&f.path, &f.text, &doc)?),
            ));
            if let Some(own) = own {
                writes.push((own, None));
            }
        }
        if writes.is_empty() {
            return Err(missing(section, name));
        }
        let warnings = self.apply(&writes, supervision)?;
        Ok(json!({ "ok": true, "warnings": warnings }))
    }

    fn rewritten(&self, file: &Path, text: &str, new: &Value) -> AppResult<String> {
        rewrite(text, new).map_err(|e| AppError::Conflict(format!("{}: {e}", self.shown(file))))
    }

    /// The warnings of the definition as it is.
    fn warnings(&self) -> Vec<String> {
        let read = oversight_config::load(&self.config, &self.options);
        let all = read.map_or_else(|f| f.warnings, |l| l.warnings);
        all.iter().map(ToString::to_string).collect()
    }

    /// Writes the files and goes on with them, or leaves every one as it was.
    fn apply(&self, writes: &[Write], supervision: &dyn Supervision) -> AppResult<Vec<String>> {
        let known = self.warnings();
        let mut before = vec![];
        for (file, _) in writes {
            before.push((file, self.files.read(file)?));
        }
        let restore = |mut said: String| {
            for (file, text) in &before {
                let back = match text {
                    Some(text) => self.files.write(file, text),
                    None if matches!(self.files.read(file), Ok(None)) => Ok(()),
                    None => self.files.remove(file),
                };
                if let Err(e) = back {
                    said.push_str(&format!(" (and {} wasn't restored: {e})", self.shown(file)));
                }
            }
            said
        };
        for (file, text) in writes {
            let done = match text {
                Some(text) => self.files.write(file, text.as_bytes()),
                None if matches!(self.files.read(file), Ok(None)) => Ok(()),
                None => self.files.remove(file),
            };
            if let Err(e) = done {
                return Err(AppError::Storage(restore(e.to_string())));
            }
        }
        if let Err(errors) = supervision.reload() {
            return Err(AppError::Invalid(restore(errors.join("; "))));
        }
        let mut new = self.warnings();
        new.retain(|w| !known.contains(w));
        Ok(new)
    }
}

/// A thing as YAML and as a value, from either: whoever edits it goes from one to the other.
pub fn converted(asked: &Value) -> AppResult<Value> {
    let value = asked_value(asked)?;
    Ok(json!({ "yaml": yaml_of(&value), "value": value }))
}

/// What is sent of a thing: its `value`, or its `yaml`.
pub fn asked_value(asked: &Value) -> AppResult<Value> {
    match (asked.get("yaml"), asked.get("value")) {
        (Some(Value::String(yaml)), None) if yaml.len() <= MAX_BYTES => {
            parse_yaml(yaml).map_err(|e| AppError::Invalid(format!("the YAML: {e}")))
        }
        (None, Some(value)) => Ok(value.clone()),
        _ => Err(AppError::Invalid(format!(
            "its `value`, or its `yaml` (at most {MAX_BYTES} bytes)"
        ))),
    }
}

fn missing(section: &str, name: &str) -> AppError {
    AppError::NotFound(format!("`{name}` in `{section}`"))
}

fn revision(text: &str) -> String {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn emit(v: &Value) -> String {
    format!("{}\n", oversight_config::document(v))
}

/// As it is shown to be edited: a key by line.
fn yaml_of(v: &Value) -> String {
    match v {
        Value::Object(m) if m.is_empty() => String::new(),
        Value::Object(m) if m.values().all(|v| !v.is_object() && !v.is_array()) => emit_yaml(m),
        Value::Null => String::new(),
        _ => emit(v),
    }
}

/// The file of its own a source or a view has.
fn own_file<'a>(section: &str, value: &'a Value) -> Option<&'a str> {
    let one = value.as_object().is_some_and(|m| m.len() == 1);
    (OWN.contains(&section) && one).then(|| value["file"].as_str())?
}

/// Without what isn't edited here.
fn edited(section: &str, mut value: Value) -> Value {
    if section == "views"
        && let Some(m) = value.as_object_mut()
    {
        OF_VIEW.iter().for_each(|k| drop(m.shift_remove(*k)));
    }
    value
}

/// What was edited, with what wasn't told that there is besides.
fn whole(section: &str, before: &Value, value: Value) -> Value {
    if section != "views" {
        return value;
    }
    let mut out = Map::new();
    for key in OF_VIEW {
        if let Some(v) = before.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    out.extend(value.as_object().cloned().unwrap_or_default());
    Value::Object(out)
}

fn checked(section: &str, value: &Value) -> AppResult<Value> {
    let wrong = |e: &str| Err(AppError::Invalid(e.into()));
    if value.to_string().len() > MAX_BYTES {
        return wrong("too big");
    }
    let value = match value {
        Value::Null => json!({}),
        // what a volume is on the platform may be its name alone
        Value::String(_) if section == "volumeMappings" => value.clone(),
        Value::Object(_) => value.clone(),
        _ => return wrong("a map: a key by line"),
    };
    if value.get("name").is_some() && section != "layers" {
        return wrong("`name`: a thing keeps its name; what is shown is its `title`");
    }
    if OWN.contains(&section) && value.get("file").is_some() {
        return wrong("`file` is of the definition");
    }
    if section == "views" && value.get("layout").is_some() {
        return wrong("`layout`: it is saved from the diagram");
    }
    Ok(value)
}

/// A file of the folder of the definition, never out of it.
fn relative(file: &str) -> AppResult<&Path> {
    let path = Path::new(file);
    let inside = path.components().all(|c| matches!(c, Component::Normal(_)));
    let yaml = path.extension().is_some_and(|e| e == "yaml" || e == "yml");
    let plain = file
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
    if inside && yaml && plain {
        Ok(path)
    } else {
        Err(AppError::Invalid(format!(
            "`{file}`: a .yaml in the folder of the definition"
        )))
    }
}
