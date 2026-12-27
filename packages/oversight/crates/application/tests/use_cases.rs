//! The use cases over the fake platform and the example catalogs
//! (docs/OVERSIGHT.md §14, A0).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use std::path::{Path, PathBuf};

use oversight_application::{
    AppError, Caller, Devices, FileStateStore, InstanceState, MemoryStateStore, Oversight,
    Registry, Undeclared, Workload,
};
use oversight_domain::State;
use oversight_platform_fake::FakeFactory;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct NoDevices;
impl Devices for NoDevices {
    fn present(&self, _: &str) -> bool {
        false
    }
}
struct AllDevices;
impl Devices for AllDevices {
    fn present(&self, _: &str) -> bool {
        true
    }
}

/// A scenario: fake platform + one example catalog, in a temp dir.
fn scenario(dir: &Path, catalog: &str, site: &str, extra: &str) -> oversight_config::Scenario {
    let file = dir.join("scenario.yaml");
    let catalog = root().join("examples").join(catalog).join("catalog.yaml");
    std::fs::write(
        &file,
        format!(
            "version: 1\ninclude: [platforms/fake.yaml, {}]\ninstance: {{ name: t, site: {site} {extra} }}\n",
            catalog.display()
        ),
    )
    .unwrap();
    let options = oversight_config::Options {
        fragment_dirs: vec![root().join("fragments")],
        ..Default::default()
    };
    match oversight_config::load_with(&file, &options, &|_| None) {
        Ok(l) => l.scenario,
        Err(f) => panic!("{:?}", f.errors),
    }
}

fn shop(read_only: bool) -> (Oversight, FakeFactory, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeFactory::default();
    let registry = Registry::default().with(Box::new(fake.clone()));
    let s = Oversight::new(
        scenario(dir.path(), "shop", "main", ""),
        &registry,
        Box::new(MemoryStateStore::default()),
        Box::new(AllDevices),
        read_only,
    )
    .unwrap();
    (s, fake, dir)
}

fn state_of(s: &Oversight, id: &str) -> State {
    s.service(id, &Caller::local()).unwrap().workload.state
}

#[test]
fn status_has_every_service_with_state_dependencies_and_capabilities() {
    let (s, fake, _d) = shop(false);
    let st = s.status(&Caller::remote(&["read"]));
    assert_eq!(st.services.len(), 7);
    assert!(
        st.services
            .iter()
            .all(|x| x.workload.state == State::Running),
        "{st:#?}"
    );
    let api = st.services.iter().find(|x| x.id == "main/api").unwrap();
    assert_eq!(api.layer.as_deref(), Some("apps"));
    assert!(api.capabilities.is_empty());
    assert_eq!(api.unavailable["restart"], "permission");
    let payments = api
        .dependencies
        .iter()
        .find(|d| d.id == "main/payments")
        .unwrap();
    assert_eq!(payments.state, State::Unknown);

    // A crash: the dependency goes down, the dependent doesn't degrade.
    fake.world("fake")
        .unwrap()
        .lock()
        .unwrap()
        .crash("postgres");
    let st = s.status(&Caller::local());
    let api = st.services.iter().find(|x| x.id == "main/api").unwrap();
    assert_eq!(api.workload.state, State::Running);
    let pg = api
        .dependencies
        .iter()
        .find(|d| d.id == "main/postgres")
        .unwrap();
    assert_eq!((pg.state, pg.required), (State::Stopped, true));
    // starting what already runs changes nothing: not offered
    assert_eq!(api.capabilities, ["stop", "restart", "scale"]);
    assert_eq!(api.unavailable["start"], "already running");
}

#[test]
fn protected_services_stop_only_for_the_local_operator() {
    let (s, _fake, _d) = shop(false);
    let operator = Caller::remote(&["read", "control"]);
    let e = s.stop("postgres", &operator).unwrap_err();
    assert!(matches!(e, AppError::Forbidden(_)), "{e}");
    s.restart("postgres", &operator).unwrap();
    s.stop("postgres", &Caller::local()).unwrap();
    assert_eq!(state_of(&s, "postgres"), State::Stopped);
    assert!(s.service("postgres", &operator).unwrap().stopped_on_purpose);
}

#[test]
fn scale_is_checked_against_the_catalog_and_the_platform() {
    let (s, fake, _d) = shop(false);
    let ops = Caller::remote(&["scale"]);
    assert!(matches!(s.scale("api", 9, &ops), Err(AppError::Invalid(_))));
    assert!(matches!(
        s.scale("postgres", 2, &ops),
        Err(AppError::Unsupported { .. })
    ));
    assert!(matches!(
        s.scale("api", 3, &Caller::remote(&["control"])),
        Err(AppError::Forbidden(_))
    ));
    s.scale("api", 3, &ops).unwrap();
    let api = s.service("api", &ops).unwrap();
    assert_eq!((api.workload.replicas.current, api.instances.len()), (3, 3));
    assert_eq!(s.desired().replicas["main/api"], 3);

    fake.world("fake")
        .unwrap()
        .lock()
        .unwrap()
        .workloads
        .get_mut("web")
        .unwrap()
        .unscalable = Some("fixed container name".into());
    let web = s.service("web", &ops).unwrap();
    assert_eq!(web.unavailable["scale"], "fixed container name");
}

#[test]
fn reconcile_keeps_the_desired_state() {
    let (s, fake, _d) = shop(false);
    let world = fake.world("fake").unwrap();
    s.stop("worker", &Caller::local()).unwrap();
    s.scale("api", 4, &Caller::local()).unwrap();
    {
        let mut w = world.lock().unwrap();
        w.crash("redis");
        w.workloads.get_mut("worker").unwrap().ready = 1;
        w.workloads.get_mut("worker").unwrap().desired = 1;
        w.workloads.get_mut("api").unwrap().desired = 2;
        w.workloads.remove("backup"); // optional: missing is fine
        w.log.clear();
    }
    let actions = s.reconcile().unwrap();
    let done: Vec<String> = actions
        .iter()
        .map(|a| format!("{} {}", a.op, a.id))
        .collect();
    // Start order: data, then apps (by name in a group).
    assert_eq!(
        done,
        ["start main/redis", "scale main/api", "stop main/worker"]
    );
    assert!(actions.iter().all(|a| a.applied));
    assert_eq!(state_of(&s, "redis"), State::Running);
    assert_eq!(state_of(&s, "backup"), State::Missing);
    assert!(s.reconcile().unwrap().is_empty());
}

#[test]
fn the_instance_state_stops_in_order_and_maintenance_leaves_it_alone() {
    let (s, fake, _d) = shop(false);
    let world = fake.world("fake").unwrap();
    assert!(matches!(
        s.set_state(InstanceState::Stopped, &Caller::remote(&["control"])),
        Err(AppError::Forbidden(_))
    ));
    let stopped = s
        .set_state(InstanceState::Stopped, &Caller::local())
        .unwrap();
    let ids: Vec<&str> = stopped.iter().map(|a| a.id.as_str()).collect();
    // order.start = [data, apps, edge]; stop is the reverse.
    assert_eq!(
        ids,
        [
            "main/proxy",
            "main/worker",
            "main/web",
            "main/api",
            "main/redis",
            "main/postgres",
            "main/backup"
        ]
    );
    s.set_state(InstanceState::Maintenance, &Caller::local())
        .unwrap();
    world.lock().unwrap().log.clear();
    assert!(s.reconcile().unwrap().is_empty());
    let started = s
        .set_state(InstanceState::Running, &Caller::local())
        .unwrap();
    assert_eq!(started.first().map(|a| a.id.as_str()), Some("main/backup"));
    assert_eq!(started.len(), 7);
}

#[test]
fn read_only_reports_and_never_acts() {
    let (s, fake, _d) = shop(true);
    let world = fake.world("fake").unwrap();
    world.lock().unwrap().crash("redis");
    let plan = s.reconcile().unwrap();
    assert_eq!(plan.len(), 1);
    assert!(!plan[0].applied);
    assert!(world.lock().unwrap().log.is_empty());
    assert!(matches!(
        s.restart("api", &Caller::local()),
        Err(AppError::Forbidden(_))
    ));
    assert_eq!(
        s.service("api", &Caller::local()).unwrap().unavailable["restart"],
        "read-only"
    );
}

#[test]
fn undeclared_workloads_and_platform_errors_are_reported() {
    let (s, fake, _d) = shop(false);
    let world = fake.world("fake").unwrap();
    world.lock().unwrap().workloads.insert(
        "adminer".into(),
        Workload {
            name: "adminer".into(),
            kind: "fake".into(),
            desired: 1,
            ready: 1,
            ..Workload::default()
        },
    );
    let st = s.status(&Caller::local());
    assert_eq!(
        st.undeclared,
        [Undeclared {
            platform: "fake".into(),
            workload: "adminer".into(),
            kind: "fake".into()
        }]
    );
    world.lock().unwrap().fail = Some("engine down".into());
    let st = s.status(&Caller::local());
    assert!(
        st.services
            .iter()
            .all(|x| x.workload.state == State::Unknown)
    );
    assert!(st.platform_errors["fake"].contains("engine down"));
    assert!(s.reconcile().unwrap().is_empty());
}

#[test]
fn other_sites_are_shown_and_never_acted_on() {
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::default().with(Box::new(FakeFactory::default()));
    let s = Oversight::new(
        scenario(dir.path(), "plant", "plant", ""),
        &registry,
        Box::new(MemoryStateStore::default()),
        Box::new(NoDevices),
        false,
    )
    .unwrap();
    let st = s.status(&Caller::local());
    let analytics = st
        .services
        .iter()
        .find(|x| x.id == "cloud/analytics")
        .unwrap();
    assert!(!analytics.supervised);
    assert_eq!(analytics.workload.state, State::Unknown);
    assert!(analytics.unavailable["start"].starts_with("remote"));
    assert!(matches!(
        s.start("cloud/analytics", &Caller::local()),
        Err(AppError::Forbidden(_))
    ));
    // The gateway needs its serial device: blocked, and the reconciliation leaves it.
    let gw = st
        .services
        .iter()
        .find(|x| x.id == "plant/gateway")
        .unwrap();
    assert_eq!(gw.workload.state, State::Blocked);
    let plc = gw
        .dependencies
        .iter()
        .find(|d| d.id == "plant/plc")
        .unwrap();
    assert_eq!(plc.state, State::Blocked); // a node derives its state from the gateway
    assert!(
        s.reconcile()
            .unwrap()
            .iter()
            .all(|a| a.id != "plant/gateway")
    );
    let (hosts, errors) = s.hosts(&Caller::local());
    assert_eq!(hosts.len(), 1);
    assert!(errors.is_empty());
}

#[test]
fn the_desired_state_survives_a_restart_and_initial_applies_once() {
    let dir = tempfile::tempdir().unwrap();
    let state_dir = dir.path().join("state");
    let build = |extra: &str| {
        let registry = Registry::default().with(Box::new(FakeFactory::default()));
        Oversight::new(
            scenario(dir.path(), "shop", "main", extra),
            &registry,
            Box::new(FileStateStore::new(&state_dir)),
            Box::new(AllDevices),
            false,
        )
        .unwrap()
    };
    let s = build(", initial: { stopped: [worker] }");
    assert!(s.desired().stopped.contains("main/worker"));
    s.start("worker", &Caller::local()).unwrap();
    s.stop("web", &Caller::local()).unwrap();
    drop(s);
    let s = build(", initial: { stopped: [worker] }");
    let d = s.desired();
    assert!(!d.stopped.contains("main/worker") && d.stopped.contains("main/web"));
}

#[test]
fn an_unknown_adapter_or_bad_settings_fail_the_build() {
    let dir = tempfile::tempdir().unwrap();
    let sc = scenario(dir.path(), "shop", "main", "");
    let e = Oversight::new(
        sc,
        &Registry::default(),
        Box::new(MemoryStateStore::default()),
        Box::new(AllDevices),
        false,
    )
    .err()
    .unwrap();
    assert!(e[0].contains("no platform adapter `fake`"));
    let file = dir.path().join("s2.yaml");
    std::fs::write(
        &file,
        "version: 1\nplatforms: { fake: { adapter: fake, colour: red } }\ninstance: { name: t, site: main }\nservices: { a: {} }\n",
    )
    .unwrap();
    let sc = oversight_config::load_with(&file, &Default::default(), &|_| None)
        .unwrap()
        .scenario;
    let registry = Registry::default().with(Box::new(FakeFactory::default()));
    let e = Oversight::new(
        sc,
        &registry,
        Box::new(MemoryStateStore::default()),
        Box::new(AllDevices),
        false,
    )
    .err()
    .unwrap();
    assert!(e[0].contains("colour"), "{e:?}");
}

/// A logs source that answers how the service was looked for.
struct Echo;
impl oversight_application::LogSource for Echo {
    fn logs(
        &self,
        q: &oversight_application::LogQuery,
    ) -> oversight_application::AppResult<Vec<oversight_application::TelemetryLog>> {
        Ok(vec![oversight_application::TelemetryLog {
            labels: q.selector.attributes.clone(),
            ..Default::default()
        }])
    }
}
struct EchoFactory;
impl oversight_application::TelemetryFactory for EchoFactory {
    fn adapter(&self) -> &'static str {
        "loki"
    }
    fn logs(
        &self,
        _: &str,
        _: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<Result<Box<dyn oversight_application::LogSource>, String>> {
        Some(Ok(Box::new(Echo)))
    }
}

#[test]
fn a_service_is_looked_for_with_its_placeholders_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = scenario(dir.path(), "shop", "main", "");
    s.observability = serde_json::json!({ "logs": { "l": { "adapter": "loki" } } });
    let api = s
        .catalog
        .services
        .values_mut()
        .find(|s| s.id.name == "api")
        .unwrap();
    // the example's own: `service: "{{name}}"`
    assert_eq!(api.observability["service"], "{{name}}");
    api.attributes.insert("tenant".into(), "t1".into());
    api.observability["attributes"] = serde_json::json!({ "service.namespace": "{{site}}-{{attributes.tenant}}", "x": "{{other}}" });
    let registry = oversight_application::TelemetryRegistry::default().with(Box::new(EchoFactory));
    let (telemetry, warnings) = oversight_application::Telemetry::new(&s, &registry);
    assert!(warnings.is_empty(), "{warnings:?}");
    let found = telemetry
        .logs("api", 60, 1, None, &Caller::local())
        .unwrap();
    let label = |k: &str| found[0].labels[k].clone();
    assert_eq!(label("service.name"), "api");
    assert_eq!(label("service.namespace"), "main-t1");
    assert_eq!(label("x"), "{{other}}");
}

/// `web` is in both sources, `db` only in `two`, and `other` in none.
fn mixed() -> (Oversight, FakeFactory, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("scenario.yaml");
    std::fs::write(
        &file,
        "version: 1
instance: { name: t, site: main }
domain:
  services:
    - { name: web, relations: [{ to: db, required: true }, { to: other, required: true }] }
    - { name: db }
    - { name: other }
infrastructure:
  sources:
    - { name: one, adapter: fake, mapping: { services: { web: web-one } } }
    - { name: two, adapter: fake, mapping: { services: { web: web-two, db: db } } }
",
    )
    .unwrap();
    let sc = oversight_config::load_with(&file, &oversight_config::Options::default(), &|_| None)
        .unwrap()
        .scenario;
    let fake = FakeFactory::default();
    let registry = Registry::default().with(Box::new(fake.clone()));
    let s = Oversight::new(
        sc,
        &registry,
        Box::new(MemoryStateStore::default()),
        Box::new(AllDevices),
        false,
    )
    .unwrap();
    (s, fake, dir)
}

#[test]
fn a_service_in_several_sources_is_one_with_its_instances_in_each() {
    let (s, fake, _d) = mixed();
    let web = s.service("web", &Caller::local()).unwrap();
    assert_eq!(web.workload.state, State::Running);
    assert_eq!(web.workload.replicas.ready, 2);
    let at: Vec<_> = web.instances.iter().map(|i| i.source.as_deref()).collect();
    assert_eq!(at, [Some("one"), Some("two")]);
    let sources: Vec<_> = web.sources.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(sources, ["one", "two"]);

    // what is asked of it is asked in each one, by its name there
    s.restart("web", &Caller::local()).unwrap();
    let log = |name: &str| fake.world(name).unwrap().lock().unwrap().log.clone();
    assert_eq!(log("one"), ["restart web-one"]);
    assert_eq!(log("two"), ["restart web-two"]);

    // gone from one of them, it isn't whole
    fake.world("one")
        .unwrap()
        .lock()
        .unwrap()
        .workloads
        .remove("web-one");
    assert_eq!(state_of(&s, "web"), State::Degraded);
}

#[test]
fn a_service_of_no_source_isnt_in_the_stage_nor_waited_for() {
    let (s, _fake, _d) = mixed();
    let other = s.service("other", &Caller::local()).unwrap();
    assert!(!other.in_stage);
    assert_eq!(
        s.status(&Caller::local()).state,
        oversight_application::InstanceState::Running
    );
    assert_eq!(state_of(&s, "web"), State::Running);
    assert!(s.start("other", &Caller::local()).is_err());
}

/// Two traces: `t1`, of `web` that calls `db`; `t2`, of `db` alone. Each service finds the ones it is in.
struct TwoTraces;
impl oversight_application::TraceSource for TwoTraces {
    fn search(
        &self,
        q: &oversight_application::TraceQuery,
    ) -> oversight_application::AppResult<Vec<oversight_application::TraceSummary>> {
        let found = |id: &str, start_ms| oversight_application::TraceSummary {
            trace_id: id.into(),
            start_ms,
            ..Default::default()
        };
        match q.selector.attributes["service.name"].as_str() {
            "web" => Ok(vec![found("a1", 1.0)]),
            "db" => Ok(vec![found("a1", 1.0), found("a2", 2.0)]),
            _ => Err(AppError::Platform("down".into())),
        }
    }
    fn trace(&self, id: &str) -> oversight_application::AppResult<oversight_application::Trace> {
        let span = |id: &str, parent: Option<&str>, service: &str, kind: &str| {
            oversight_application::Span {
                span_id: id.into(),
                parent_id: parent.map(str::to_owned),
                service: service.into(),
                kind: kind.into(),
                duration_ms: 3.0,
                ..Default::default()
            }
        };
        let answer = span("2", Some("1"), "db", "server");
        let spans = if id == "a1" {
            vec![span("1", None, "web", "client"), answer]
        } else {
            vec![answer]
        };
        Ok(oversight_application::Trace {
            trace_id: id.into(),
            spans,
        })
    }
}
struct TwoTracesFactory;
impl oversight_application::TelemetryFactory for TwoTracesFactory {
    fn adapter(&self) -> &'static str {
        "tempo"
    }
    fn traces(
        &self,
        _: &str,
        _: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<Result<Box<dyn oversight_application::TraceSource>, String>> {
        Some(Ok(Box::new(TwoTraces)))
    }
}

/// `web`, `db` and `other`, with this observability.
fn web_and_db(observability: &str) -> (oversight_config::Scenario, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("scenario.yaml");
    std::fs::write(
        &file,
        format!(
            "version: 1
instance: {{ name: t, site: main }}
domain: {{ services: [{{ name: web }}, {{ name: db }}, {{ name: other }}] }}
infrastructure:
  sources: [{{ name: one, adapter: fake }}]
  observability: {{ {observability} }}
"
        ),
    )
    .unwrap();
    let options = oversight_config::Options::default();
    let sc = oversight_config::load_with(&file, &options, &|_| None)
        .unwrap()
        .scenario;
    (sc, dir)
}

#[test]
fn the_traces_of_several_services_are_told_once_with_who_calls_whom() {
    let (sc, _dir) = web_and_db("traces: { adapter: tempo }");
    let registry =
        oversight_application::TelemetryRegistry::default().with(Box::new(TwoTracesFactory));
    let (telemetry, _) = oversight_application::Telemetry::new(&sc, &registry);
    let of = |between: bool, caller: &Caller| {
        let ids = ["main/web", "main/db", "main/other"].map(str::to_owned);
        let filter = oversight_application::TraceFilter {
            between,
            ..Default::default()
        };
        telemetry.traces_of(&ids, 60, 10, &filter, caller)
    };
    let ids = |t: &oversight_application::Traces| -> Vec<String> {
        let id = |x: &oversight_application::TracedSummary| x.summary.trace_id.clone();
        t.traces.iter().map(id).collect()
    };
    let all = of(false, &Caller::local()).unwrap();
    assert_eq!(ids(&all), ["a2", "a1"]);
    assert_eq!(all.errors.keys().collect::<Vec<_>>(), ["main/other"]);
    let between = of(true, &Caller::local()).unwrap();
    assert_eq!(ids(&between), ["a1"]);
    let call = &between.calls[0];
    assert_eq!(call.from.id.as_deref(), Some("main/web"));
    assert_eq!(call.to.id.as_deref(), Some("main/db"));
    assert_eq!((between.calls.len(), call.count), (1, 1));
    assert!(matches!(
        of(true, &Caller::remote(&["read"])),
        Err(AppError::Forbidden(_))
    ));
}

struct Firing;
impl oversight_application::AlertSource for Firing {
    fn alerts(&self) -> oversight_application::AppResult<Vec<oversight_application::Fired>> {
        let fired = |name: &str, severity: &str, silenced, label: (&str, &str)| {
            oversight_application::Fired {
                name: name.into(),
                severity: Some(severity.into()),
                silenced,
                labels: [(label.0.to_owned(), label.1.to_owned())].into(),
                ..Default::default()
            }
        };
        Ok(vec![
            fired("quiet", "critical", true, ("service_name", "db")),
            fired("disk", "warning", false, ("instance", "h1:9100")),
            fired("errors", "page", false, ("job", "shop/web")),
        ])
    }
}
struct Down;
impl oversight_application::AlertSource for Down {
    fn alerts(&self) -> oversight_application::AppResult<Vec<oversight_application::Fired>> {
        Err(AppError::Platform("refused".into()))
    }
}
struct AlertsFactory;
impl oversight_application::TelemetryFactory for AlertsFactory {
    fn adapter(&self) -> &'static str {
        "alertmanager"
    }
    fn alerts(
        &self,
        name: &str,
        _: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<Result<Box<dyn oversight_application::AlertSource>, String>> {
        Some(Ok(if name == "down" {
            Box::new(Down)
        } else {
            Box::new(Firing)
        }))
    }
}

#[test]
fn the_alerts_are_of_a_service_the_most_serious_first() {
    let (sc, _dir) = web_and_db("alerts: { adapter: alertmanager }");
    let mut sc = sc;
    sc.observability["alerts"]["down"] = serde_json::json!({ "adapter": "alertmanager" });
    let registry =
        oversight_application::TelemetryRegistry::default().with(Box::new(AlertsFactory));
    let (telemetry, warnings) = oversight_application::Telemetry::new(&sc, &registry);
    assert!(warnings.is_empty(), "{warnings:?}");
    let all = telemetry.alerts(None, &Caller::local()).unwrap();
    let told: Vec<_> = all
        .alerts
        .iter()
        .map(|a| {
            (
                a.fired.name.as_str(),
                a.service_id.as_deref(),
                a.host.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            ("errors", Some("main/web"), None),
            ("disk", None, Some("h1")),
            ("quiet", Some("main/db"), None)
        ]
    );
    assert_eq!(all.errors.keys().collect::<Vec<_>>(), ["down"]);
    let of_web = telemetry.alerts(Some(&["web".to_owned()]), &Caller::local());
    assert_eq!(of_web.unwrap().alerts.len(), 1);
    assert!(telemetry.alerts(None, &Caller::remote(&["read"])).is_err());
}

/// Tells what it was asked for.
struct Shows(&'static str);
impl oversight_application::UiLinks for Shows {
    fn title(&self) -> &str {
        self.0
    }
    fn service(&self, q: &oversight_application::LinkQuery) -> Option<String> {
        let name = &q.selector.attributes["service.name"];
        Some(format!("{}/{name}/{}", q.store.adapter, q.since_secs))
    }
    fn trace(&self, store: &oversight_application::Store, id: &str) -> Option<String> {
        Some(format!("{}/{id}", store.adapter))
    }
}
struct ShowsFactory;
impl oversight_application::TelemetryFactory for ShowsFactory {
    fn adapter(&self) -> &'static str {
        "grafana"
    }
    fn ui(
        &self,
        name: &str,
        _: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<Result<Box<dyn oversight_application::UiLinks>, String>> {
        let title = if name == "other" { "Other" } else { "Grafana" };
        Some(Ok(Box::new(Shows(title))))
    }
}

#[test]
fn a_service_has_its_links_in_each_tool() {
    let (mut sc, _dir) = web_and_db("logs: { adapter: loki }, ui: { adapter: grafana }");
    sc.observability["ui"]["other"] = serde_json::json!({ "adapter": "grafana" });
    let set = |sc: &mut oversight_config::Scenario, name: &str, ui: serde_json::Value| {
        let mut all = sc.catalog.services.values_mut();
        all.find(|s| s.id.name == name).unwrap().observability =
            serde_json::json!({ "ui": ui, "service": "it" });
    };
    set(&mut sc, "db", serde_json::json!(false));
    let registry = || {
        oversight_application::TelemetryRegistry::default()
            .with(Box::new(EchoFactory))
            .with(Box::new(ShowsFactory))
    };
    let (telemetry, warnings) = oversight_application::Telemetry::new(&sc, &registry());
    assert!(warnings.is_empty(), "{warnings:?}");
    let told = |t: &oversight_application::Telemetry, id: &str| -> Vec<(String, String)> {
        let links = t.links(id, 10, &Caller::local()).unwrap();
        links.into_iter().map(|l| (l.tool, l.url)).collect()
    };
    // only of the signals there is a store of; the least range is a minute
    let url = "loki/web/60".to_owned();
    assert_eq!(
        told(&telemetry, "web"),
        [("Grafana".into(), url.clone()), ("Other".into(), url)]
    );
    assert!(told(&telemetry, "db").is_empty(), "its `ui` is false");
    assert!(telemetry.links("nope", 60, &Caller::local()).is_err());
    assert!(
        telemetry
            .links("web", 60, &Caller::remote(&["read"]))
            .is_err()
    );
    // no store of traces
    assert!(
        telemetry
            .trace_links("ab", &Caller::local())
            .unwrap()
            .is_empty()
    );
    assert!(telemetry.trace_links("../x", &Caller::local()).is_err());
    set(&mut sc, "web", serde_json::json!("other"));
    let (telemetry, _) = oversight_application::Telemetry::new(&sc, &registry());
    assert_eq!(
        told(&telemetry, "web"),
        [("Other".to_owned(), "loki/it/60".to_owned())]
    );
}

/// What a role doesn't see of a service isn't told of it, neither alone nor among others.
#[test]
fn the_telemetry_a_role_does_not_see() {
    use oversight_domain::Aspect;
    let (sc, _dir) = web_and_db("traces: { adapter: tempo }, alerts: { adapter: alertmanager }");
    let registry = oversight_application::TelemetryRegistry::default()
        .with(Box::new(TwoTracesFactory))
        .with(Box::new(AlertsFactory));
    let (telemetry, _) = oversight_application::Telemetry::new(&sc, &registry);
    let caller = |web: &[Aspect], db: &[Aspect]| {
        let of = |name: &str| {
            let mut all = telemetry.catalog().services.keys();
            all.find(|id| id.name == name).unwrap().to_string()
        };
        let services: std::collections::BTreeMap<_, _> = [
            (of("web"), web.iter().copied().collect()),
            (of("db"), db.iter().copied().collect()),
        ]
        .into();
        Caller::remote(&["read", "telemetry"]).limited(oversight_application::Seen {
            views: [("shop".to_owned(), services)].into(),
            ..Default::default()
        })
    };
    let ids = ["main/web", "main/db"].map(str::to_owned);
    let traces = |c: &Caller| telemetry.traces_of(&ids, 60, 10, &Default::default(), c);
    let half = caller(&[Aspect::Traces], &[Aspect::Alerts]);
    let told = traces(&half).unwrap();
    assert_eq!(told.errors.keys().collect::<Vec<_>>(), ["main/db"]);
    assert_eq!(told.traces.len(), 1);
    assert_eq!(told.traces[0].summary.trace_id, "a1");
    // the span of the other is of nobody it sees
    let spans = telemetry.trace("a1", &half).unwrap().spans;
    assert!(
        spans
            .iter()
            .all(|s| s.service_id.as_deref() != Some("main/db"))
    );
    let fired = telemetry.alerts(None, &half).unwrap().alerts;
    let of: Vec<_> = fired.iter().map(|a| a.service_id.as_deref()).collect();
    assert_eq!(of, [Some("main/db")]);
    let web = ["web".to_owned()];
    let denied = |r: Result<oversight_application::Alerts, AppError>| {
        matches!(r, Err(AppError::Forbidden(_)))
    };
    assert!(denied(telemetry.alerts(Some(&web), &half)));
    let none = caller(&[], &[]);
    assert!(telemetry.alerts(None, &none).unwrap().alerts.is_empty());
}
