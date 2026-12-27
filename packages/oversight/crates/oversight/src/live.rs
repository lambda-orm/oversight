//! What the daemon serves, as its scenario says, stage by stage: it puts together the use cases with what they need of this
//! process, and loads them again when the definition changes (docs/OVERSIGHT.md §4.9).
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use oversight_application::{
    AppError, AppResult, FileStateStore, Known, LayoutStore, Layouts, MemoryStateStore, Oversight,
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
    known: Known,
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
