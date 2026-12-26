//! What the daemon serves, as its scenario says, stage by stage: it puts together the use cases with what they need of this
//! process, and loads them again when the definition changes (docs/OVERSIGHT.md §4.9).
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use oversight_application::{
    AppError, AppResult, FileStateStore, LayoutStore, Layouts, MemoryStateStore, Oversight,
    SourceAdmin, SourceFiles, Sources, StageSources, StateStore, Supervision, Variables,
    ViewLayoutStore, Views,
};
use oversight_config::StageInfo;
use serde_json::{Value, json};

use crate::auth::Auth;
use crate::serve::audit;
use crate::stages::{Broken, Guarded, Stages};

/// What one load of a stage gives.
pub struct App {
    pub oversight: Oversight,
    pub views: Arc<Views>,
    pub layouts: Layouts,
    pub auth: Auth,
    pub sources: StageSources,
}

impl Guarded for App {
    fn auth(&self) -> &Auth {
        &self.auth
    }
}

pub struct Live {
    config: PathBuf,
    read_only: bool,
    state: Option<PathBuf>,
    layouts: Arc<dyn LayoutStore>,
    stages: RwLock<Arc<Stages<App>>>,
    sources: Sources,
}

impl Live {
    pub fn open(
        config: &Path,
        read_only: bool,
        state: Option<&Path>,
        layouts: Arc<dyn LayoutStore>,
    ) -> Result<Self, Vec<String>> {
        let stages = load(config, read_only, state, &layouts, None)?;
        Ok(Self {
            config: config.to_owned(),
            read_only,
            state: state.map(Path::to_owned),
            layouts,
            stages: RwLock::new(Arc::new(stages)),
            sources: Sources::new(
                Box::new(Disk),
                Box::new(Environment),
                Box::new(crate::registry()),
                read_only,
            ),
        })
    }

    /// What is served now: a request keeps the one it started with.
    pub fn stages(&self) -> Arc<Stages<App>> {
        Arc::clone(&self.stages.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn sources(&self) -> &Sources {
        &self.sources
    }

    pub fn test(
        &self,
        app: &App,
        name: &str,
        source: &Value,
        who: &SourceAdmin,
    ) -> AppResult<Value> {
        let catalog = app.oversight.catalog();
        self.sources.test(&app.sources, catalog, name, source, who)
    }

    /// Saves a source, audited.
    pub fn save(
        &self,
        app: &App,
        name: &str,
        source: &Value,
        who: &SourceAdmin,
        via: &str,
    ) -> AppResult<Value> {
        let done = self.sources.save(&app.sources, name, source, who, self);
        audit("source_save", name, who.caller, via, &done);
        done.map(|()| json!({ "ok": true, "source": name }))
    }
}

impl Supervision for Live {
    /// Loads the scenario again, unless a stage that worked doesn't any more. What the person asked of the services is kept.
    fn reload(&self) -> Result<(), Vec<String>> {
        let now = self.stages();
        let new = load(
            &self.config,
            self.read_only,
            self.state.as_deref(),
            &self.layouts,
            Some(&now),
        )?;
        let lost: Vec<String> = new
            .errors()
            .into_iter()
            .filter(|(stage, _)| now.get(Some(stage)).is_ok())
            .map(|(stage, e)| format!("stage {stage}: {e}"))
            .collect();
        if !lost.is_empty() {
            return Err(lost);
        }
        *self.stages.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(new);
        Ok(())
    }
}

/// The files, in this machine.
struct Disk;

impl Disk {
    fn failed(file: &Path, e: &std::io::Error) -> AppError {
        AppError::Storage(format!("{}: {e}", file.display()))
    }
}

impl SourceFiles for Disk {
    fn read(&self, file: &Path) -> AppResult<Option<Vec<u8>>> {
        match std::fs::read(file) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Self::failed(file, &e)),
        }
    }

    /// In its place: its owner and its permissions stay.
    fn write(&self, file: &Path, text: &[u8]) -> AppResult<()> {
        std::fs::write(file, text).map_err(|e| Self::failed(file, &e))
    }

    fn remove(&self, file: &Path) -> AppResult<()> {
        std::fs::remove_file(file).map_err(|e| Self::failed(file, &e))
    }
}

/// The variables, of this process.
struct Environment;

impl Variables for Environment {
    fn get(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
}

/// Where a stage keeps what the person asked of its services: the default one, where it always was.
fn store(
    state: Option<&Path>,
    stage: &StageInfo,
    before: Option<&Stages<App>>,
) -> Result<Box<dyn StateStore>, Vec<String>> {
    if let Some(dir) = state {
        let dir = if stage.default {
            dir.to_owned()
        } else {
            dir.join(&stage.name)
        };
        return Ok(Box::new(FileStateStore::new(dir)));
    }
    let store = MemoryStateStore::default();
    if let Some(Ok(app)) = before.map(|b| b.get(Some(&stage.name))) {
        store
            .save(&app.oversight.desired())
            .map_err(|e| vec![e.to_string()])?;
    }
    Ok(Box::new(store))
}

fn load(
    config: &Path,
    read_only: bool,
    state: Option<&Path>,
    layouts: &Arc<dyn LayoutStore>,
    before: Option<&Stages<App>>,
) -> Result<Stages<App>, Vec<String>> {
    Stages::load(config, |stage| {
        let store = store(state, stage, before)?;
        let built = crate::assemble(config, Some(&stage.name), read_only, store)?;
        let views = Arc::new(built.views);
        let layouts = ViewLayoutStore::new(Arc::clone(&views), Box::new(Arc::clone(layouts)));
        let app = App {
            oversight: built.oversight,
            layouts: Layouts::new(Box::new(layouts), read_only),
            views,
            auth: Auth::from(&built.auth).map_err(|e| Broken::from(vec![e]))?,
            sources: built.sources,
        };
        Ok((app, built.warnings))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use oversight_application::{Caller, MemoryLayoutStore};

    use super::*;

    const MAIN: &str = "version: 1\ninstance: { name: t, site: main }\nvars: { project: shop }\ndomain: { services: [web, db] }\ninfrastructure: { sources: [{ name: here, file: here.yaml }] }\n";
    const TWO: &str = r#"
version: 1
instance: { name: t, site: main }
auth: { credentials: { a: { adapter: token, token: a, grant: [read, admin] }, d: { adapter: token, token: d, grant: [read, admin], stages: { production: [read] } }, p: { adapter: token, token: p, grant: [], stages: { production: [read] } } } }
domain: { services: [web, db] }
infrastructure:
  sources:
    - { name: local, adapter: fake }
    - { name: node1, file: node1.yaml }
    - { name: cloud, adapter: fake, mapping: { services: { web: shop-web } } }
  stages:
    - { name: default, sources: [local] }
    - { name: production, sources: [cloud, node1] }
    - { name: broken, sources: [nope] }
"#;

    fn live(dir: &Path, main: &str, read_only: bool) -> Live {
        let config = dir.join("main.yaml");
        std::fs::write(&config, main).unwrap();
        let layouts: Arc<dyn LayoutStore> = Arc::new(MemoryLayoutStore::default());
        Live::open(&config, read_only, None, layouts).unwrap()
    }

    fn app(live: &Live, stage: Option<&str>) -> Arc<App> {
        live.stages().get(stage).ok().unwrap()
    }

    fn who(caller: &Caller, everywhere: bool) -> SourceAdmin<'_> {
        SourceAdmin { caller, everywhere }
    }

    fn state(live: &Live, stage: Option<&str>, service: &str) -> String {
        let status = app(live, stage).oversight.status(&Caller::local());
        let s = status.services.iter().find(|s| s.id == service).unwrap();
        format!("{:?}", s.workload.state)
    }

    #[test]
    fn it_is_tried_saved_and_supervises_without_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let live = live(dir.path(), MAIN, false);
        let admin = Caller::remote(&["read", "admin"]);
        let admin = who(&admin, true);
        let read = || {
            live.sources()
                .get(&app(&live, None).sources, "here", &admin)
                .unwrap()
        };
        // there is none yet
        assert_eq!(read()["source"], Value::Null);
        assert_eq!(read()["editable"], true);
        assert_ne!(state(&live, None, "main/web"), "Running");

        let fake = json!({ "adapter": "fake" });
        let test = |s: &Value| live.test(&app(&live, None), "here", s, &admin).unwrap();
        let save = |s: &Value| live.save(&app(&live, None), "here", s, &admin, "test");
        assert_eq!(
            (&test(&fake)["ok"], &test(&fake)["services"]),
            (&json!(true), &json!(2))
        );
        save(&fake).unwrap();
        assert_eq!(state(&live, None, "main/web"), "Running");
        let file = dir.path().join("here.yaml");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .ends_with("adapter: fake\n")
        );

        // what isn't of the domain, and what it doesn't have
        let mapped =
            json!({ "adapter": "fake", "mapping": { "services": { "web": "x", "other": null } } });
        let tried = test(&mapped);
        assert_eq!(tried["missing"], json!(["main/web"]), "{tried}");
        assert!(tried["notes"][0].as_str().unwrap().contains("other"));

        // variables are kept as written
        let docker = json!({ "adapter": "docker", "endpoint": "${NOT_THERE_ENDPOINT:unix:///nope.sock}", "compose": { "project": "${project}" } });
        save(&docker).unwrap();
        assert_eq!(read()["source"], docker);

        // what can't be loaded leaves it as it was
        let kept = std::fs::read(&file).unwrap();
        for wrong in [
            json!({ "adapter": "docker" }),
            json!({ "adapter": "docker", "compose": { "project": "${NOT_THERE}" } }),
            json!({ "adapter": "kubernetes", "colour": "red" }),
            json!({ "adapter": "nope" }),
            json!({ "adapter": "host", "ssh": { "host": "h", "user": "u", "password": "x" } }),
        ] {
            let e = save(&wrong).unwrap_err();
            assert!(matches!(e, AppError::Invalid(_)), "{wrong}: {e}");
            assert_eq!(std::fs::read(&file).unwrap(), kept);
            assert_eq!(read()["source"], docker);
        }
        // what a variable has isn't told
        assert_eq!(test(&docker)["ok"], false);
        let missing = json!({ "adapter": "docker", "endpoint": "${NOT_THERE}" });
        let e = test(&missing);
        assert!(e["error"].as_str().unwrap().contains("NOT_THERE"), "{e}");
    }

    #[test]
    fn only_an_admin_and_only_in_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let inline = MAIN.replace("file: here.yaml", "adapter: fake");
        let of_definition = live(dir.path(), &inline, false);
        let admin = Caller::remote(&["read", "admin"]);
        let admin = who(&admin, true);
        let fake = json!({ "adapter": "fake" });
        let served = app(&of_definition, None);
        let told = of_definition
            .sources()
            .get(&served.sources, "here", &admin)
            .unwrap();
        assert_eq!((&told["editable"], &told["source"]), (&json!(false), &fake));
        assert!(
            of_definition
                .save(&served, "here", &fake, &admin, "test")
                .is_err()
        );
        assert!(matches!(
            of_definition.sources().get(&served.sources, "nope", &admin),
            Err(AppError::NotFound(_))
        ));
        let fixed = live(dir.path(), MAIN, true);
        assert!(
            fixed
                .save(&app(&fixed, None), "here", &fake, &admin, "test")
                .is_err()
        );
        // `admin` in this stage and not in another
        let other = Caller::remote(&["read", "admin"]);
        let other = who(&other, false);
        let live = live(dir.path(), MAIN, false);
        let served = app(&live, None);
        assert!(live.sources().list(&served.sources, &other).is_err());
        assert!(live.sources().get(&served.sources, "here", &other).is_err());
        assert!(live.test(&served, "here", &fake, &other).is_err());
        assert!(live.save(&served, "here", &fake, &other, "test").is_err());
    }

    #[test]
    fn each_stage_is_served_apart() {
        let dir = tempfile::tempdir().unwrap();
        let live = live(dir.path(), TWO, false);
        assert_eq!(state(&live, None, "main/db"), "Running");
        assert_eq!(state(&live, Some("production"), "main/web"), "Running");
        let production = app(&live, Some("production"));
        let status = production.oversight.status(&Caller::local());
        let db = status.services.iter().find(|s| s.id == "main/db").unwrap();
        assert!(!db.in_stage && !db.supervised);
        // what is asked in one isn't asked in the other
        app(&live, None)
            .oversight
            .stop("web", &Caller::local())
            .unwrap();
        assert!(production.oversight.desired().stopped.is_empty());

        // one that can't be loaded doesn't stop the others, and says why only to who may know
        let stages = live.stages();
        assert_eq!(stages.get(Some("broken")).err().unwrap().0, 503);
        assert_eq!(stages.get(Some("nope")).err().unwrap().0, 404);
        let names = |token: &str| {
            let (_, told) = stages.told(Some(&format!("Bearer {token}")));
            let all = told["stages"].as_array().cloned().unwrap_or_default();
            all.iter()
                .map(|s| s["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("d"), ["default", "production"]);
        assert_eq!(names("p"), ["production"]);
        assert_eq!(stages.told(None).0, 401);
        // the credentials of `broken` weren't read: it isn't known whether one may there
        assert!(!stages.admin(Some("Bearer a")));
    }

    #[test]
    fn a_source_is_of_every_stage() {
        let dir = tempfile::tempdir().unwrap();
        let text = TWO.replace("    - { name: broken, sources: [nope] }\n", "");
        let live = live(dir.path(), &text, false);
        assert!(live.stages().admin(Some("Bearer a")));
        assert!(!live.stages().admin(Some("Bearer d")));
        let admin = Caller::remote(&["read", "admin"]);
        let admin = who(&admin, true);
        let served = app(&live, None);
        let told = live
            .sources()
            .get(&served.sources, "node1", &admin)
            .unwrap();
        assert_eq!(told["stages"], json!(["production"]));
        // it is wrong in another stage than the one it is asked in
        let wrong = json!({ "adapter": "nope" });
        let e = live
            .save(&served, "node1", &wrong, &admin, "test")
            .unwrap_err()
            .to_string();
        assert!(e.contains("stage production"), "{e}");
        assert!(!dir.path().join("node1.yaml").exists());
        let db = json!({ "adapter": "fake", "mapping": { "services": { "db": "postgresql" } } });
        live.save(&served, "node1", &db, &admin, "test").unwrap();
        assert_eq!(state(&live, Some("production"), "main/db"), "Running");
    }
}
