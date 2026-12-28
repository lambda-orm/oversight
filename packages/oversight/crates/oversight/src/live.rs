//! What the daemon serves, as its scenario says, stage by stage: it puts together the use cases with what they need of this
//! process, and loads them again when the definition changes (docs/OVERSIGHT.md §4.9).
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use oversight_application::{
    AppError, AppResult, Change, Definitions, FileStateStore, Known, LayoutStore, Layouts,
    MemoryStateStore, Oversight, SourceAdmin, SourceFiles, Sources, StageSources, StateStore,
    Supervision, Variables, ViewLayoutStore, Views,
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
    known: Known,
    definitions: Definitions,
}

impl Live {
    pub fn open(
        config: &Path,
        read_only: bool,
        state: Option<&Path>,
        layouts: Arc<dyn LayoutStore>,
    ) -> Result<Self, Vec<String>> {
        let stages = load(config, read_only, state, &layouts, None)?;
        let known = oversight_known::Embedded::open().map_err(|e| vec![e])?;
        Ok(Self {
            known: Known::new(Box::new(known)),
            definitions: Definitions::new(config, crate::options(), Box::new(Disk), read_only),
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

    pub fn known(&self) -> &Known {
        &self.known
    }

    pub fn sources(&self) -> &Sources {
        &self.sources
    }

    pub fn definitions(&self) -> &Definitions {
        &self.definitions
    }

    /// Saves a thing of the definition, audited.
    pub fn define(
        &self,
        (section, name): (&str, &str),
        change: &Change,
        who: &SourceAdmin,
        via: &str,
    ) -> AppResult<Value> {
        let done = self.definitions.save(section, name, change, who, self);
        audit(
            "definition_save",
            &format!("{section}/{name}"),
            who.caller,
            via,
            &done,
        );
        done
    }

    /// Takes a thing out of the definition, audited.
    pub fn undefine(
        &self,
        (section, name): (&str, &str),
        file: Option<&str>,
        who: &SourceAdmin,
        via: &str,
    ) -> AppResult<Value> {
        let done = self.definitions.remove(section, name, file, who, self);
        audit(
            "definition_delete",
            &format!("{section}/{name}"),
            who.caller,
            via,
            &done,
        );
        done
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

    /// In its place: its owner and its permissions stay. The folder of a new one is made.
    fn write(&self, file: &Path, text: &[u8]) -> AppResult<()> {
        if let Some(folder) = file.parent().filter(|f| !f.as_os_str().is_empty()) {
            std::fs::create_dir_all(folder).map_err(|e| Self::failed(folder, &e))?;
        }
        std::fs::write(file, text).map_err(|e| Self::failed(file, &e))
    }

    fn remove(&self, file: &Path) -> AppResult<()> {
        std::fs::remove_file(file).map_err(|e| Self::failed(file, &e))
    }

    /// It is opened to be written, and nothing is; of one that isn't there, its folder is looked at.
    fn writable(&self, file: &Path) -> bool {
        match std::fs::OpenOptions::new().append(true).open(file) {
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => file
                .ancestors()
                .skip(1)
                .find(|d| d.is_dir())
                .and_then(|d| d.metadata().ok())
                .is_some_and(|m| !m.permissions().readonly()),
            Err(_) => false,
        }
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
            auth: Auth::from(&built.auth)
                .map_err(|e| Broken::from(vec![e]))?
                .with_roles(Arc::<Views>::clone(&views)),
            views,
            sources: built.sources,
        };
        Ok((app, built.warnings))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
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

    const FILES: &str = r#"# the shop
version: 1
include: [more.yaml]
instance: { name: t, site: main }
domain:
  services:
    - { name: web, relations: [{ to: db }] }  # the site
infrastructure:
  sources: [{ name: local, adapter: fake }]
  views:
    - { name: all, file: views/all.yaml }
"#;

    #[test]
    fn everything_of_the_definition_is_added_changed_and_taken_out() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| dir.path().join(name);
        let text = |name: &str| std::fs::read_to_string(file(name)).unwrap();
        std::fs::create_dir(file("views")).unwrap();
        std::fs::write(
            file("more.yaml"),
            "domain:\n  # the data\n  services: [{ name: db, group: data }]\n",
        )
        .unwrap();
        std::fs::write(
            file("views/all.yaml"),
            "name: all # mine\ntitle: All\nlayout: { nodes: { web: [1, 2] } }\n",
        )
        .unwrap();
        let live = live(dir.path(), FILES, false);
        let admin = Caller::remote(&["read", "admin"]);
        let admin = who(&admin, true);
        let get = |section: &str, name: &str| live.definitions().get(section, name, &admin);
        let save = |section: &str, name: &str, value: Value| {
            let change = Change {
                value,
                ..Change::default()
            };
            live.define((section, name), &change, &admin, "test")
        };
        let remove =
            |section: &str, name: &str| live.undefine((section, name), None, &admin, "test");
        let has = |name: &str| {
            let app = app(&live, None);
            app.oversight
                .catalog()
                .services
                .values()
                .any(|s| s.id.name == name)
        };

        let list = live.definitions().list(&admin).unwrap();
        assert_eq!(list["files"][0]["file"], "main.yaml");
        assert_eq!(
            list["sections"]["services"][1],
            json!({ "name": "db", "files": ["more.yaml"] })
        );

        // a new one, in the first file; one that is there, in its own; nothing else is touched
        save("services", "api", json!({ "group": "back" })).unwrap();
        assert!(has("api"));
        assert!(
            text("main.yaml")
                .contains("# the site\n    - { name: api, group: back }\ninfrastructure:")
        );
        let done = save(
            "services",
            "db",
            json!({ "group": "data", "criticality": "N1" }),
        )
        .unwrap();
        assert_eq!(done["file"], "more.yaml");
        assert!(text("more.yaml").starts_with("domain:\n  # the data\n"));

        // each section
        for (section, name, value) in [
            ("volumes", "data", json!({ "title": "Data" })),
            ("volumeMappings", "data", json!("shop_data")),
            (
                "networks",
                "back",
                json!({ "network": "shop_back", "services": ["db"] }),
            ),
            (
                "mappings",
                "mine",
                json!({ "services": { "web": "shop-web" } }),
            ),
            ("sites", "main", json!({ "title": "Here" })),
            ("nodes", "people", json!({ "kind": "external" })),
            ("layers", "front", json!({ "groups": ["front"] })),
            (
                "observability",
                "logs",
                json!({ "adapter": "loki", "url": "http://loki:3100" }),
            ),
            ("order", "order", json!({ "start": ["data"] })),
            ("vars", "vars", json!({ "region": "eu" })),
        ] {
            save(section, name, value.clone()).unwrap_or_else(|e| panic!("{section}: {e}"));
            assert_eq!(get(section, name).unwrap()["parts"][0]["value"], value);
        }

        // a source and a view go in a file of their own
        let done = save("sources", "node1", json!({ "adapter": "fake" })).unwrap();
        assert_eq!(done["file"], "sources/node1.yaml");
        assert_eq!(text("sources/node1.yaml"), "adapter: fake\n");
        save(
            "stages",
            "default",
            json!({ "sources": ["local", "node1"] }),
        )
        .unwrap();
        save(
            "views",
            "back",
            json!({ "title": "Back", "services": ["api"] }),
        )
        .unwrap();
        assert!(
            app(&live, None)
                .views
                .list(&Caller::local())
                .unwrap()
                .iter()
                .any(|v| v.name == "back")
        );

        // of a view, its layout stays and isn't told
        let view = get("views", "all").unwrap();
        assert_eq!(view["parts"][0]["value"], json!({ "title": "All" }));
        save(
            "views",
            "all",
            json!({ "title": "Everything", "roles": [{ "name": "dev" }] }),
        )
        .unwrap();
        assert!(text("views/all.yaml").starts_with(
            "name: all # mine\ntitle: Everything\nlayout: { nodes: { web: [1, 2] } }\n"
        ));
        // one that is wrong is left out: it is said
        let done = save(
            "views",
            "back",
            json!({ "services": ["nope"], "layers": [{ "x": 1 }] }),
        )
        .unwrap();
        assert!(
            done["warnings"][0].as_str().unwrap().contains("back"),
            "{done}"
        );

        // what something names stays; what nothing does goes, with its file
        let before = text("more.yaml");
        assert!(matches!(
            remove("services", "db"),
            Err(AppError::Invalid(_))
        ));
        assert_eq!(text("more.yaml"), before);
        assert!(has("db"));
        remove("services", "api").unwrap();
        assert!(!has("api"));
        remove("views", "back").unwrap();
        assert!(!file("views/back.yaml").exists());
        assert!(matches!(
            remove("views", "back"),
            Err(AppError::NotFound(_))
        ));
        assert!(text("main.yaml").starts_with("# the shop\nversion: 1\n"));
    }

    #[test]
    fn what_cant_be_defined_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let main = MAIN.replace("file: here.yaml", "adapter: fake");
        let live = live(dir.path(), &main, false);
        let caller = Caller::remote(&["read", "admin"]);
        let admin = who(&caller, true);
        let change = |value: Value| Change {
            value,
            ..Change::default()
        };
        let file = |file: &str| Change {
            file: Some(file.into()),
            ..change(json!({ "adapter": "fake" }))
        };
        for (section, name, change) in [
            ("services", "web", change(json!({ "colour": "red" }))),
            (
                "services",
                "web",
                change(json!({ "relations": [{ "to": "nope" }] })),
            ),
            ("services", "web", change(json!({ "name": "other" }))),
            ("services", "web", change(json!([1]))),
            ("services", "a b", change(json!({}))),
            ("services", "new", file("other.yaml")),
            ("sources", "new", file("../out.yaml")),
            ("sources", "new", file("/tmp/out.yaml")),
            ("sources", "new", file("sources/${HOME}.yaml")),
            ("sources", "new", file("script.sh")),
            ("sources", "new", change(json!({ "file": "x.yaml" }))),
            ("sources", "new", change(json!({ "adapter": "nope" }))),
            ("views", "new", change(json!({ "layout": {} }))),
            ("auth", "auth", change(json!({}))),
            (
                "services",
                "web",
                Change {
                    revision: Some("other".into()),
                    ..change(json!({ "group": "x" }))
                },
            ),
        ] {
            let done = live.define((section, name), &change, &admin, "test");
            assert!(
                matches!(done, Err(AppError::Invalid(_) | AppError::Conflict(_))),
                "{section}/{name}: {done:?}"
            );
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join("main.yaml")).unwrap(),
            main
        );
        assert!(!dir.path().join("sources/new.yaml").exists());

        let reader = Caller::remote(&["read"]);
        for who in [who(&reader, false), who(&caller, false)] {
            assert!(matches!(
                live.definitions().list(&who),
                Err(AppError::Forbidden(_))
            ));
            let done = live.define(("services", "web"), &change(json!({})), &who, "test");
            assert!(matches!(done, Err(AppError::Forbidden(_))));
            assert!(matches!(
                live.undefine(("services", "web"), None, &who, "test"),
                Err(AppError::Forbidden(_))
            ));
        }
    }

    #[test]
    fn one_that_is_only_read_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let live = live(
            dir.path(),
            &MAIN.replace("file: here.yaml", "adapter: fake"),
            true,
        );
        let caller = Caller::local();
        let admin = who(&caller, true);
        let list = live.definitions().list(&admin).unwrap();
        assert_eq!(
            (&list["files"][0]["editable"], &list["files"][0]["why"]),
            (&json!(false), &json!("this oversight is read-only"))
        );
        let done = live.define(
            ("services", "web"),
            &Change {
                value: json!({ "group": "x" }),
                ..Change::default()
            },
            &admin,
            "test",
        );
        assert!(matches!(done, Err(AppError::Conflict(_))));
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

    const SECRET: &str = r#"
version: 1
instance: { name: t, site: main }
auth:
  credentials:
    boss: { adapter: token, token: boss, grant: [read, logs, control, layout, admin, telemetry] }
    dev: { adapter: token, token: dev, grant: [read, logs, control, layout, admin, telemetry], roles: [shop.dev] }
domain:
  services:
    web: { group: apps, relations: [{ to: vault, label: reads }, { to: api, label: calls }] }
    api: { group: apps }
    vault: { group: safe }
  nodes: { box: { kind: host }, vaulthost: { kind: host } }
infrastructure:
  sources: { local: { adapter: fake } }
  networks: { back: { services: [web, vault] }, vaultnet: { services: [vault] } }
  views:
    shop:
      title: Shop
      roles:
        - { name: dev, title: Developers, services: [{ group: apps }, box] }
        - { name: ops }
      layout: { nodes: { main/web: [1, 2], main/vault: [3, 4] }, links: { "main/web>main/vault": { vertices: [] } }, hidden: [main/vault] }
    safe: { title: The vault, services: [vault], roles: [{ name: keeper }] }
"#;

    /// Everything that can be asked for, by a credential whose role doesn't see a service: its name is nowhere.
    #[test]
    fn a_role_sees_only_its_part() {
        use crate::mcp::{self, supervision::Supervision};
        use tiny_http::Method;
        let dir = tempfile::tempdir().unwrap();
        let live = live(dir.path(), SECRET, false);
        let app = app(&live, None);
        let ask = |who: &str, method: &Method, url: &str| {
            let bearer = format!("Bearer {who}");
            crate::serve::answered(&live, &app, method, url, Some(&bearer), b"")
        };
        let get = |who: &str, url: &str| ask(who, &Method::Get, url);
        let hidden = |what: &str, told: &Value| {
            assert!(!told.to_string().contains("vault"), "{what}: {told}");
        };
        for url in [
            "/v1/whoami",
            "/v1/status",
            "/v1/status?view=shop",
            "/v1/status?view=default",
            "/v1/status?view=shop&role=ops",
            "/v1/topology",
            "/v1/topology?view=shop",
            "/v1/views",
            "/v1/definition",
            "/v1/hosts",
            "/v1/stats",
            "/v1/stats?view=shop",
            "/v1/services/main%2Fweb",
            "/v1/services/web/logs",
            "/v1/services/web/stats",
            "/v1/layouts/shop",
        ] {
            let (code, told) = get("dev", url);
            assert_eq!(code, 200, "{url}: {told}");
            hidden(url, &told);
        }
        assert!(
            get("boss", "/v1/status")
                .1
                .to_string()
                .contains("main/vault")
        );
        assert_eq!(get("dev", "/v1/whoami").1["roles"], json!(["shop.dev"]));
        // what isn't seen is as what isn't there
        for (url, missing) in [
            ("/v1/services/vault", "/v1/services/nope"),
            (
                "/v1/services/main%2Fvault/logs",
                "/v1/services/main%2Fnope/logs",
            ),
        ] {
            let (seen, none) = (get("dev", url), get("dev", missing));
            assert_eq!((seen.0, none.0), (404, 404));
            assert_eq!(
                seen.1.to_string().replace("vault", "nope"),
                none.1.to_string()
            );
        }
        assert_eq!(get("dev", "/v1/status?view=safe").0, 404);
        assert_eq!(get("dev", "/v1/layouts/safe").0, 404);
        for op in ["start", "stop", "restart"] {
            assert_eq!(
                ask("dev", &Method::Post, &format!("/v1/services/vault/{op}")).0,
                404
            );
        }
        assert_eq!(ask("dev", &Method::Post, "/v1/services/web/restart").0, 200);
        // what is of the whole isn't for it
        for url in ["/v1/config/sources", "/v1/config/sources/local"] {
            assert_eq!(get("dev", url).0, 403, "{url}");
        }
        assert_eq!(ask("dev", &Method::Delete, "/v1/layouts/shop").0, 403);
        assert!(!live.stages().admin(Some("Bearer dev")));

        // who may see all looks as a role
        let (code, told) = get("boss", "/v1/status?view=shop&role=dev");
        assert_eq!(
            (code, told["services"].as_array().map(Vec::len)),
            (200, Some(2))
        );
        assert_eq!(get("boss", "/v1/status?view=shop&role=nope").0, 404);
        assert_eq!(get("boss", "/v1/status?role=dev").0, 400);

        let dev = app.auth.caller(Some("Bearer dev")).ok().unwrap();
        let server = Supervision {
            live: &live,
            app: &app,
            admin: false,
            stages: json!({}),
            writes: true,
        };
        let mut said = 0;
        for (method, params) in [
            ("tools/list", json!({})),
            ("resources/list", json!({})),
            ("prompts/list", json!({})),
            (
                "tools/call",
                json!({ "name": "services_status", "arguments": { "complete": true } }),
            ),
            (
                "tools/call",
                json!({ "name": "topology_get", "arguments": { "view": "shop" } }),
            ),
            ("tools/call", json!({ "name": "hosts_list" })),
            ("tools/call", json!({ "name": "views_list" })),
            ("tools/call", json!({ "name": "definition_get" })),
            ("tools/call", json!({ "name": "services_stats" })),
            (
                "tools/call",
                json!({ "name": "layout_get", "arguments": { "view": "shop" } }),
            ),
            ("prompts/get", json!({ "name": "health_report" })),
        ] {
            let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
            let told = mcp::handle(&server, &dev, &message).unwrap();
            assert!(
                told.get("error").is_none() && told["result"]["isError"] != json!(true),
                "{told}"
            );
            hidden(method, &told);
            said += 1;
        }
        assert_eq!(said, 11);
    }

    /// What a role sees of each service: the rest of it is `403`, and isn't in what is asked of all.
    #[test]
    fn a_role_sees_some_things_of_each_service() {
        use tiny_http::Method;
        let main = r#"
version: 1
instance: { name: t, site: main }
auth:
  credentials:
    boss: { adapter: token, token: boss, grant: [read, logs, telemetry] }
    dev: { adapter: token, token: dev, grant: [read, logs, telemetry], roles: [shop.dev] }
    both: { adapter: token, token: both, grant: [read, logs, telemetry], roles: [shop.dev, shop.ops] }
domain:
  services: { web: { group: apps }, api: { group: apps }, db: {} }
infrastructure:
  in:
    views:
      - name: shop
        roles:
          - { name: dev, see: [logs], services: [{ group: apps }, { name: api, see: [resources, metrics] }, { name: db, see: [] }] }
          - { name: ops, see: [resources, alerts], services: [web] }
  out:
    sources: { local: { adapter: fake } }
"#;
        let dir = tempfile::tempdir().unwrap();
        let live = live(dir.path(), main, false);
        let app = app(&live, None);
        let get = |who: &str, url: &str| {
            let bearer = format!("Bearer {who}");
            crate::serve::answered(&live, &app, &Method::Get, url, Some(&bearer), b"")
        };
        let code = |who: &str, url: &str| get(who, url).0;
        assert_eq!(code("dev", "/v1/services/web/logs"), 200);
        assert_eq!(code("dev", "/v1/services/web/stats"), 403);
        assert_eq!(code("dev", "/v1/services/api/logs"), 403);
        assert_eq!(code("dev", "/v1/services/api/stats"), 200);
        // it knows of it, and nothing else
        assert_eq!(code("dev", "/v1/services/db"), 200);
        assert_eq!(code("dev", "/v1/services/db/logs"), 403);
        // with several roles, what any of them sees
        assert_eq!(code("both", "/v1/services/web/logs"), 200);
        assert_eq!(code("both", "/v1/services/web/stats"), 200);
        let measured = |who: &str, url: &str| {
            let (_, told) = get(who, url);
            let ids = |key: &str| {
                told[key]
                    .as_object()
                    .map(|m| m.keys().cloned().collect::<Vec<_>>())
            };
            [ids("services").unwrap(), ids("errors").unwrap()].concat()
        };
        assert_eq!(measured("dev", "/v1/stats"), ["main/api"]);
        assert_eq!(measured("boss", "/v1/stats").len(), 3);
        assert_eq!(
            measured("boss", "/v1/stats?view=shop&role=ops"),
            ["main/web"]
        );
        // and it is told, for who shows it
        let sees = |who: &str, url: &str| get(who, url).1["sees"].clone();
        let all = json!(["logs", "metrics", "traces", "alerts", "resources"]);
        assert_eq!(sees("boss", "/v1/services/web"), all);
        assert_eq!(
            sees("dev", "/v1/services/api"),
            json!(["metrics", "resources"])
        );
        assert_eq!(
            sees("both", "/v1/services/web"),
            json!(["logs", "alerts", "resources"])
        );
        assert_eq!(sees("dev", "/v1/services/db"), json!([]));
        // whoever sees everything looks as one
        let url = "/v1/services/web?view=shop&role=ops";
        assert_eq!(sees("boss", url), json!(["alerts", "resources"]));
        assert_eq!(code("boss", "/v1/services/db?view=shop&role=ops"), 404);
        let (_, told) = get("boss", "/v1/status?view=shop&role=dev");
        let of = |name: &str| {
            let mut all = told["services"].as_array().unwrap().iter();
            all.find(|s| s["name"] == name).unwrap()["sees"].clone()
        };
        assert_eq!([of("web"), of("db")], [json!(["logs"]), json!([])]);
    }

    /// Its view changes while it runs: a role that isn't there any more sees nothing, never everything.
    #[test]
    fn a_role_that_is_lost_sees_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let view = dir.path().join("shop.yaml");
        let (with, without) = (
            "name: shop\nroles: [{ name: dev, services: [web] }]\n",
            "name: shop\n",
        );
        std::fs::write(&view, with).unwrap();
        let views = format!(
            "], views: [{{ name: shop, file: \"{}\" }}] }}\n",
            view.display()
        );
        let sources = format!("{{ name: here, adapter: fake }}{views}");
        let main = MAIN.replace("{ name: here, file: here.yaml }] }\n", &sources)
            + "auth: { credentials: { dev: { adapter: token, token: dev, grant: [read], roles: [shop.dev] } } }\n";
        let live = live(dir.path(), &main, false);
        let app = app(&live, None);
        let code = || {
            app.auth
                .caller(Some("Bearer dev"))
                .map_err(|r| r.0)
                .map(|c| c.sees("main/db"))
        };
        assert_eq!(code(), Ok(false));
        std::fs::write(&view, without).unwrap();
        assert_eq!(code(), Err(403));
        std::fs::remove_file(&view).unwrap();
        assert_eq!(code(), Err(403));
    }
}
