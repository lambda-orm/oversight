//! What the daemon serves, as its scenario says, and its change without a restart: the deploy tool is read, tried and saved in
//! its own file (`infrastructure.deployTool: { file: … }`, docs/OVERSIGHT.md §4.9), and the scenario is loaded again with it.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use oversight_application::{
    AppError, AppResult, Caller, FileStateStore, LayoutStore, Layouts, MemoryStateStore, Oversight,
    Reached, StateStore, ViewLayoutStore, Views, emit_yaml,
};
use oversight_config::DeployToolSource;
use serde_json::{Map, Value, json};

use crate::auth::Auth;
use crate::serve::audit;

/// What one load of the scenario gives.
pub struct App {
    pub oversight: Oversight,
    pub views: Arc<Views>,
    pub layouts: Layouts,
    pub auth: Auth,
    tool: DeployToolSource,
    /// The vars of the scenario, resolved: a deploy tool may name them.
    vars: Value,
}

pub struct Live {
    config: PathBuf,
    read_only: bool,
    state: Option<PathBuf>,
    layouts: Arc<dyn LayoutStore>,
    app: RwLock<Arc<App>>,
    /// One change at a time.
    changing: Mutex<()>,
}

/// A deploy tool is a few keys.
const MAX_BYTES: usize = 16 * 1024;

const HEADER: &str = "# What runs the services (docs/OVERSIGHT.md §4.9). The IDE of oversight writes it; it can be edited by hand too, and then\n# oversight is restarted. ${NAME} and ${NAME:default} are variables of the scenario or of the environment of oversight.\n";

impl Live {
    pub fn open(
        config: &Path,
        read_only: bool,
        state: Option<&Path>,
        layouts: Arc<dyn LayoutStore>,
    ) -> Result<Self, Vec<String>> {
        let store: Box<dyn StateStore> = match state {
            Some(dir) => Box::new(FileStateStore::new(dir)),
            None => Box::new(MemoryStateStore::default()),
        };
        let app = load(config, read_only, store, &layouts)?;
        Ok(Self {
            config: config.to_owned(),
            read_only,
            state: state.map(Path::to_owned),
            layouts,
            app: RwLock::new(Arc::new(app)),
            changing: Mutex::new(()),
        })
    }

    /// What is served now: a request keeps the one it started with.
    pub fn app(&self) -> Arc<App> {
        Arc::clone(&self.app.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Loads the scenario again. What the person asked of the services is kept.
    fn reload(&self) -> Result<(), Vec<String>> {
        let store: Box<dyn StateStore> = match &self.state {
            Some(dir) => Box::new(FileStateStore::new(dir)),
            None => {
                let store = MemoryStateStore::default();
                let desired = self.app().oversight.desired();
                store.save(&desired).map_err(|e| vec![e.to_string()])?;
                Box::new(store)
            }
        };
        let app = Arc::new(load(&self.config, self.read_only, store, &self.layouts)?);
        *self.app.write().unwrap_or_else(PoisonError::into_inner) = app;
        Ok(())
    }

    /// The deploy tool as it is written, and whether it can be saved.
    pub fn deploy_tool(&self, caller: &Caller) -> AppResult<Value> {
        may(caller)?;
        let tool = &self.app().tool;
        let why = if self.read_only {
            Some("this oversight is read-only")
        } else if tool.file.is_none() {
            Some(
                "the definition has it among the rest: with `deployTool: { file: deploy-tool.yaml }`, it is saved in that file",
            )
        } else {
            None
        };
        Ok(json!({
            "deployTool": tool.written,
            "file": tool.file,
            "editable": why.is_none(),
            "why": why
        }))
    }

    /// Tries the connection of a deploy tool, saved or not, changing nothing.
    pub fn test(&self, tool: &Value, caller: &Caller) -> AppResult<Value> {
        may(caller)?;
        let app = self.app();
        checked(tool)?;
        let mut used = BTreeMap::new();
        let env = |name: &str| std::env::var(name).ok();
        let reached = oversight_config::expand_settings(tool, &app.vars, &env, &mut used)
            .and_then(|resolved| {
                let (adapter, settings) = checked(&resolved).map_err(|e| e.to_string())?;
                crate::registry().check(&adapter, &settings)
            })
            // what a variable has isn't told
            .map_err(|e| hidden(e, &used));
        let reached = match reached {
            Ok(r) => r,
            Err(e) => return Ok(told(false, Some(e), Reached::default(), 0, vec![])),
        };
        let mut services: Vec<&str> = app
            .oversight
            .catalog()
            .supervised()
            .map(|s| s.workload.as_str())
            .collect();
        services.sort_unstable();
        let missing = services
            .iter()
            .filter(|s| !reached.workloads.iter().any(|w| w == *s))
            .map(|s| (*s).to_owned())
            .collect();
        Ok(told(true, None, reached, services.len(), missing))
    }

    /// Saves the deploy tool in its file and supervises with it. If the scenario can't be loaded so, the file is left as it was.
    pub fn save(&self, tool: &Value, caller: &Caller, via: &str) -> AppResult<Value> {
        let done = self.write(tool, caller);
        let adapter = tool.get("adapter").and_then(Value::as_str);
        audit(
            "deploy_tool_save",
            adapter.unwrap_or_default(),
            caller,
            via,
            &done,
        );
        done.map(|()| json!({ "ok": true }))
    }

    fn write(&self, tool: &Value, caller: &Caller) -> AppResult<()> {
        may(caller)?;
        checked(tool)?;
        let _guard = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        if self.read_only {
            return Err(AppError::Conflict(
                "read-only: the deploy tool isn't saved".into(),
            ));
        }
        let Some(file) = self.app().tool.file.clone() else {
            return Err(AppError::Conflict(
                "the definition has the deploy tool among the rest: with `deployTool: { file: deploy-tool.yaml }`, it is saved in that file".into(),
            ));
        };
        let failed = |e: std::io::Error| AppError::Storage(format!("{}: {e}", file.display()));
        let before = match std::fs::read(&file) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(failed(e)),
        };
        let restore = || match &before {
            Some(text) => std::fs::write(&file, text),
            None => std::fs::remove_file(&file),
        };
        let empty = Map::new();
        let text = format!("{HEADER}{}", emit_yaml(tool.as_object().unwrap_or(&empty)));
        // in its place: its owner and its permissions stay
        if let Err(e) = std::fs::write(&file, text) {
            let _ = restore();
            return Err(failed(e));
        }
        self.reload().map_err(|errors| {
            let mut said = errors.join("; ");
            if let Err(e) = restore() {
                said.push_str(&format!(" (and {} wasn't restored: {e})", file.display()));
            }
            AppError::Invalid(said)
        })
    }
}

fn load(
    config: &Path,
    read_only: bool,
    store: Box<dyn StateStore>,
    layouts: &Arc<dyn LayoutStore>,
) -> Result<App, Vec<String>> {
    let built = crate::assemble(config, read_only, store)?;
    let views = Arc::new(built.views);
    let layouts = ViewLayoutStore::new(Arc::clone(&views), Box::new(Arc::clone(layouts)));
    Ok(App {
        oversight: built.oversight,
        layouts: Layouts::new(Box::new(layouts), read_only),
        views,
        auth: Auth::from(&built.auth).map_err(|e| vec![e.to_string()])?,
        tool: built.tool,
        vars: built.vars,
    })
}

/// How a test ended, always with every field.
fn told(
    ok: bool,
    error: Option<String>,
    r: Reached,
    services: usize,
    missing: Vec<String>,
) -> Value {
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

fn may(caller: &Caller) -> AppResult<()> {
    if caller.local || caller.may("admin") {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "the deploy tool: permission `admin`".into(),
        ))
    }
}

/// The adapter and the settings of a deploy tool.
fn checked(tool: &Value) -> AppResult<(String, Map<String, Value>)> {
    let wrong = |e: &str| AppError::Invalid(format!("the deploy tool: {e}"));
    let mut settings = tool
        .as_object()
        .cloned()
        .ok_or_else(|| wrong("a map with its adapter"))?;
    if tool.to_string().len() > MAX_BYTES {
        return Err(wrong("too big"));
    }
    if settings.contains_key("file") {
        return Err(wrong("`file` is of the definition"));
    }
    let adapter = settings.remove("adapter");
    settings.remove("name");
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
    use oversight_application::MemoryLayoutStore;

    use super::*;

    const MAIN: &str = "version: 1\ninstance: { name: t, site: main }\nvars: { project: shop }\ndomain: { services: [web, db] }\ninfrastructure: { deployTool: { file: tool.yaml } }\n";

    fn live(dir: &Path, main: &str, read_only: bool) -> Live {
        let config = dir.join("main.yaml");
        std::fs::write(&config, main).unwrap();
        let layouts: Arc<dyn LayoutStore> = Arc::new(MemoryLayoutStore::default());
        Live::open(&config, read_only, None, layouts).unwrap()
    }

    #[test]
    fn it_is_tried_saved_and_supervises_without_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let live = live(dir.path(), MAIN, false);
        let admin = Caller::remote(&["read", "admin"]);
        // there is none yet
        let told = live.deploy_tool(&admin).unwrap();
        assert_eq!(told["deployTool"], Value::Null);
        assert_eq!(told["editable"], true);
        let state = || {
            let status = live.app().oversight.status(&Caller::local());
            format!("{:?}", status.services[0].workload.state)
        };
        assert_ne!(state(), "Running");

        let fake = json!({ "adapter": "fake" });
        assert_eq!(live.test(&fake, &admin).unwrap()["ok"], true);
        live.save(&fake, &admin, "test").unwrap();
        assert_eq!(state(), "Running");
        let file = dir.path().join("tool.yaml");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .ends_with("adapter: fake\n")
        );

        // variables are kept as written
        let docker = json!({ "adapter": "docker", "endpoint": "${NOT_THERE_ENDPOINT:unix:///nope.sock}", "compose": { "project": "${project}" } });
        live.save(&docker, &admin, "test").unwrap();
        assert_eq!(live.deploy_tool(&admin).unwrap()["deployTool"], docker);

        // what can't be loaded leaves it as it was
        let kept = std::fs::read(&file).unwrap();
        for wrong in [
            json!({ "adapter": "docker" }),
            json!({ "adapter": "docker", "compose": { "project": "${NOT_THERE}" } }),
            json!({ "adapter": "kubernetes" }),
            json!({ "adapter": "nope" }),
        ] {
            let e = live.save(&wrong, &admin, "test").unwrap_err();
            assert!(matches!(e, AppError::Invalid(_)), "{wrong}: {e}");
            assert_eq!(std::fs::read(&file).unwrap(), kept);
            assert_eq!(live.deploy_tool(&admin).unwrap()["deployTool"], docker);
        }
        // what a variable has isn't told
        let e = live.test(&docker, &admin).unwrap();
        assert_eq!(e["ok"], false);
        let missing = json!({ "adapter": "docker", "endpoint": "${NOT_THERE}" });
        let e = live.test(&missing, &admin).unwrap();
        assert!(e["error"].as_str().unwrap().contains("NOT_THERE"), "{e}");
    }

    #[test]
    fn only_an_admin_and_only_in_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let inline = MAIN.replace("{ file: tool.yaml }", "{ adapter: fake }");
        let of_definition = live(dir.path(), &inline, false);
        let admin = Caller::remote(&["read", "admin"]);
        let fake = json!({ "adapter": "fake" });
        let told = of_definition.deploy_tool(&admin).unwrap();
        assert_eq!(
            (&told["editable"], &told["deployTool"]),
            (&json!(false), &fake)
        );
        assert!(of_definition.save(&fake, &admin, "test").is_err());
        assert!(
            live(dir.path(), MAIN, true)
                .save(&fake, &admin, "test")
                .is_err()
        );
        let other = Caller::remote(&["read", "control", "layout"]);
        let live = live(dir.path(), MAIN, false);
        assert!(live.deploy_tool(&other).is_err());
        assert!(live.test(&fake, &other).is_err());
        assert!(live.save(&fake, &other, "test").is_err());
    }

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
