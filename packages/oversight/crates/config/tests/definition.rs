//! The definition by `domain` and `infrastructure` (docs/OVERSIGHT.md §4.9, §6.8).
#![allow(clippy::unwrap_used, clippy::panic)] // test helpers

use oversight_config::{Loaded, Options, load_with};
use serde_json::{Value, json};

const MAIN: &str = r#"
version: 1
instance: { name: shop, site: main }
domain:
  layers:
    - { name: front, title: { en: Front, es: Frente }, groups: [apps] }
    - { name: stores, groups: [data, telemetry] }
  services:
    - { name: web, group: apps, relations: [{ to: db, kind: reads, required: true }, { to: loki, kind: writes }] }
    - { name: db, group: data }
    - { name: loki, group: telemetry }
  order: { start: [data, telemetry, loki, apps] }
infrastructure:
  sources: [{ name: docker, adapter: docker, endpoint: "unix:///var/run/docker.sock" }]
  mappings:
    - { name: otel, entities: { Up: { metric: up } }, presets: { up: Up }, hostPresets: { load: Up } }
    - { name: samples, entities: { Up: { metric: samples } }, presets: { up: { query: Up } } }
  observability:
    logs: { adapter: loki, url: "http://u:p@loki:3100" }
    metrics: { adapter: prometheus, url: "http://prometheus", mapping: otel }
  views:
    - { name: all, file: views/all.yaml }
    - { name: apps, file: views/apps.yaml }
"#;

const ALL: &str = "name: all\ntitle: { en: All, es: Todo }\n";
const APPS: &str = "services: [{ group: apps }, db]\nlayers:\n  - { name: pages, title: Pages, services: [web] }\n  - stores\nlayout:\n  direction: down\n";

fn load(files: &[(&str, &str)]) -> Result<Loaded, Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let file = dir.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    load_with(&dir.path().join(files[0].0), &Options::default(), &|_| None)
        .map_err(|f| f.errors.iter().map(ToString::to_string).collect())
}

fn main() -> Loaded {
    let files = [
        ("oversight.yaml", MAIN),
        ("views/all.yaml", ALL),
        ("views/apps.yaml", APPS),
    ];
    match load(&files) {
        Ok(l) => {
            assert!(l.warnings.is_empty(), "{:?}", l.warnings);
            l
        }
        Err(e) => panic!("{e:?}"),
    }
}

fn services(l: &Loaded) -> Vec<&str> {
    let all = l.scenario.catalog.services.keys();
    all.map(|id| id.name.as_str()).collect()
}

fn relations<'a>(l: &'a Loaded, of: &str) -> Vec<&'a str> {
    let mut all = l.scenario.catalog.services.values();
    let s = all.find(|s| s.id.name == of).unwrap();
    s.relations.iter().map(|r| r.to.name.as_str()).collect()
}

#[test]
fn a_source_runs_them_and_each_signal_has_its_store() {
    let l = main();
    let obs = &l.scenario.observability;
    assert_eq!(
        obs["metrics"],
        json!({ "prometheus": { "adapter": "prometheus", "url": "http://prometheus", "default": true, "presets": "otel", "hostPresets": "otel-host" } })
    );
    assert_eq!(obs["logs"]["loki"]["default"], true);
    // only the mapping in use
    assert_eq!(obs["entities"]["Up"]["metric"], "up");
    assert_eq!(
        obs["presets"],
        json!({ "otel": { "up": "Up" }, "otel-host": { "load": "Up" } })
    );
    assert_eq!(obs.get("traces"), None);
    assert_eq!(services(&l), ["db", "loki", "web"]);
    assert_eq!(relations(&l, "web"), ["db", "loki"]);
    let docker = &l.scenario.platforms["docker"];
    assert_eq!(docker.settings["endpoint"], "unix:///var/run/docker.sock");
    let d = serde_json::to_value(&l.scenario.definition).unwrap();
    assert_eq!(
        d["sources"],
        json!([{ "name": "docker", "title": "docker", "adapter": "docker", "services": null }])
    );
    assert_eq!(
        (&d["stage"], &d["stages"][0]["default"]),
        (&json!("default"), &json!(true))
    );
    assert_eq!(
        d["observability"],
        json!([
            { "signal": "logs", "name": "loki", "adapter": "loki", "url": "http://loki:3100" },
            { "signal": "metrics", "name": "prometheus", "adapter": "prometheus", "url": "http://prometheus" }
        ])
    );
}

#[test]
fn a_file_changes_a_source_or_a_signal_of_what_it_includes() {
    let top = |infrastructure: &str| {
        let text = format!("include: [main.yaml]\ninfrastructure:\n{infrastructure}");
        let files = [
            ("top.yaml", text.as_str()),
            ("main.yaml", MAIN),
            ("views/all.yaml", ALL),
            ("views/apps.yaml", APPS),
        ];
        load(&files).unwrap().scenario
    };
    // a part of it
    let s = top("  observability: { metrics: { url: 'http://b' } }\n");
    let metrics = &s.observability["metrics"]["prometheus"];
    assert_eq!(
        (&metrics["url"], &metrics["presets"]),
        (&json!("http://b"), &json!("otel"))
    );
    // another one: nothing is left of the one before
    let s = top(
        "  sources: { docker: { adapter: kubernetes, namespace: shop } }\n  observability: { metrics: { adapter: influxdb } }\n",
    );
    assert_eq!(
        s.observability["metrics"],
        json!({ "influxdb": { "adapter": "influxdb", "default": true } })
    );
    assert_eq!(s.observability["logs"]["loki"]["default"], true);
    assert_eq!(s.platforms["docker"].adapter, "kubernetes");
    assert_eq!(s.platforms["docker"].settings.get("endpoint"), None);
}

const MIXED: &str = r#"
version: 1
instance: { name: shop, site: main }
vars: { project: shop, address: "${prefix}-1", prefix: dev }
auth:
  credentials:
    dev: { adapter: token, token: d, grant: [read, control], stages: { production: [read] } }
    ops: { adapter: token, token: o, grant: [read, control] }
    sso:
      adapter: jwt
      grant: [read]
      permissions: [{ when: { role: dev }, grant: [admin] }, { when: { role: ops }, grant: [read], stages: { production: [control] } }]
      stages: { production: [] }
domain:
  services:
    - { name: web, relations: [{ to: db, required: true }] }
    - db
    - agent
    - only-dev
infrastructure:
  mappings:
    - { name: cluster, services: { web: shop-web, agent: agent } }
    - { name: machine, services: [db, agent] }
  sources:
    - { name: local, adapter: docker, compose: { project: "${project}" } }
    - { name: node1, file: sources/node1.yaml }
    - { name: k8s, title: The cluster, adapter: kubernetes, namespace: "${NAMESPACE_OF_PRODUCTION}", mapping: cluster }
    - { name: later, file: sources/later.yaml }
  observability:
    - { name: default, logs: { adapter: loki, url: "http://dev" } }
    - { name: prod, logs: { adapter: loki, url: "http://prod" } }
  stages:
    - { name: production, title: { en: Production, es: Producción }, sources: [k8s, node1], observability: prod, vars: { prefix: prod } }
    - { name: default, sources: [local, node1, later] }
"#;
const NODE1: &str = "adapter: host\nssh: { host: \"${address}\", user: deploy }\nmapping: { services: { db: postgresql, agent: } }\n";

fn stage(name: Option<&str>, text: &str) -> Result<Loaded, Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sources")).unwrap();
    std::fs::write(dir.path().join("sources/node1.yaml"), NODE1).unwrap();
    std::fs::write(dir.path().join("main.yaml"), text).unwrap();
    let options = Options {
        stage: name.map(str::to_owned),
        ..Options::default()
    };
    let env = |n: &str| (n == "NAMESPACE_OF_PRODUCTION" && name.is_some()).then(|| "shop".into());
    load_with(&dir.path().join("main.yaml"), &options, &env)
        .map_err(|f| f.errors.iter().map(ToString::to_string).collect())
}

/// Service → where it runs, as `source:workload`.
fn runs(l: &Loaded) -> Vec<(&str, Vec<String>)> {
    let all = l.scenario.catalog.services.values();
    all.map(|s| {
        let runs = s
            .runs
            .iter()
            .map(|r| format!("{}:{}", r.source, r.workload));
        (s.id.name.as_str(), runs.collect())
    })
    .collect()
}

#[test]
fn a_stage_has_its_sources_and_each_source_its_services() {
    // the default one: what the others need isn't asked for
    let l = stage(None, MIXED).unwrap();
    assert_eq!(l.stage.name, "default");
    let at = |runs: &[&str]| runs.iter().map(|r| (*r).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        runs(&l),
        [
            ("agent", at(&["node1:agent"])),
            ("db", at(&["node1:postgresql"])),
            // of no mapping: of the source without one
            ("only-dev", at(&["local:only-dev"])),
            ("web", at(&["local:web"])),
        ]
    );
    assert_eq!(
        l.scenario.platforms["node1"].settings["ssh"]["host"],
        "dev-1"
    );
    assert_eq!(
        l.scenario.observability["logs"]["loki"]["url"],
        "http://dev"
    );
    // a file that isn't there yet is told
    assert_eq!(l.warnings.len(), 1, "{:?}", l.warnings);
    assert_eq!(l.warnings[0].path, "infrastructure.sources.later");
    let d = serde_json::to_value(&l.scenario.definition).unwrap();
    assert_eq!(d["sources"][2]["adapter"], Value::Null);
    assert_eq!(
        d["sources"][1]["services"],
        json!(["main/agent", "main/db"])
    );
    let names: Vec<_> = l
        .stages
        .iter()
        .map(|s| (s.name.as_str(), s.default))
        .collect();
    assert_eq!(names, [("production", false), ("default", true)]);
    // as written, to be changed
    let node1 = &l.sources["node1"];
    assert!(node1.file.as_ref().unwrap().ends_with("sources/node1.yaml"));
    assert_eq!(node1.written.as_ref().unwrap()["ssh"]["host"], "${address}");
    assert!(l.sources["later"].written.is_none());

    let l = stage(Some("production"), MIXED).unwrap();
    assert_eq!(
        runs(&l),
        [
            // in two at once
            ("agent", at(&["k8s:agent", "node1:agent"])),
            ("db", at(&["node1:postgresql"])),
            ("only-dev", vec![]),
            ("web", at(&["k8s:shop-web"])),
        ]
    );
    let only_dev = l
        .scenario
        .catalog
        .services
        .values()
        .find(|s| s.id.name == "only-dev");
    assert!(only_dev.is_some_and(|s| !s.in_stage && !s.supervised));
    assert_eq!(
        l.scenario.platforms["node1"].settings["ssh"]["host"],
        "prod-1"
    );
    assert_eq!(
        l.scenario.observability["logs"]["loki"]["url"],
        "http://prod"
    );
    assert_eq!(l.stage.title.get("es"), "Producción");
}

#[test]
fn a_credential_may_do_less_in_a_stage() {
    let of = |name: Option<&str>, who: &str| {
        stage(name, MIXED).unwrap().scenario.auth["credentials"][who].clone()
    };
    assert_eq!(of(None, "dev")["grant"], json!(["read", "control"]));
    assert_eq!(of(Some("production"), "dev")["grant"], json!(["read"]));
    assert_eq!(
        of(Some("production"), "ops")["grant"],
        json!(["read", "control"])
    );
    // a rule that doesn't name the stage doesn't give there what the credential says it hasn't
    let sso = of(Some("production"), "sso");
    assert_eq!(sso["grant"], json!([]));
    assert_eq!(
        sso["permissions"],
        json!([{ "when": { "role": "ops" }, "grant": ["control"] }])
    );
    assert_eq!(of(None, "sso")["permissions"].as_array().unwrap().len(), 2);
    // a stage that isn't there would be a permission nobody meant
    let e = stage(
        None,
        &MIXED.replace("stages: { production: [read] }", "stages: { prod: [read] }"),
    );
    assert!(e.unwrap_err()[0].contains("dev.stages.prod: unknown stage"));
}

#[test]
fn what_is_wrong_in_a_source_or_a_stage_is_said() {
    let first = |name: Option<&str>, from: &str, to: &str| {
        let text = MIXED.replace(from, to);
        assert_ne!(text, MIXED);
        stage(name, &text).unwrap_err().remove(0)
    };
    assert!(
        stage(Some("nope"), MIXED).unwrap_err()[0]
            .contains("no stage `nope` (production, default)")
    );
    assert!(first(None, "sources: [local,", "sources: [locla,").contains("unknown source `locla`"));
    assert!(
        first(Some("production"), "mapping: cluster", "mapping: other")
            .starts_with("infrastructure.sources.k8s.mapping: unknown mapping")
    );
    assert!(
        first(None, "adapter: docker, compose", "compose")
            .starts_with("infrastructure.sources.local: without its adapter")
    );
    assert!(
        first(None, "sources: [local,", "source: [local,")
            .contains("stages.default.source: unknown key")
    );
    let l = stage(
        Some("production"),
        &MIXED.replace("{ web: shop-web", "{ wbe: shop-web"),
    )
    .unwrap();
    let said: Vec<_> = l.warnings.iter().map(ToString::to_string).collect();
    assert!(
        said.iter()
            .any(|w| w.starts_with("infrastructure.sources.k8s.mapping.services.wbe")),
        "{said:?}"
    );
}

#[test]
fn what_0_7_had_says_where_it_went() {
    let text = MAIN.replace("  sources:", "  platforms: []\n  sources:");
    let e = load(&[("a.yaml", &text)]).unwrap_err();
    assert!(
        e[0].starts_with("infrastructure.platforms: ") && e[0].contains("sources"),
        "{e:?}"
    );
    let e = load(&[("a.yaml", &format!("{MAIN}stages: {{ a: {{}} }}\n"))]).unwrap_err();
    assert!(e[0].contains("infrastructure.stages"), "{e:?}");
    // what keeps the telemetry was a source too
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.yaml");
    std::fs::write(&file, MAIN.replace("adapter: docker,", "adapter: loki,")).unwrap();
    let options = Options {
        platform_adapters: Some(vec!["docker".into()]),
        telemetry_adapters: Some(vec!["loki".into(), "prometheus".into()]),
        ..Options::default()
    };
    let e = load_with(&file, &options, &|_| None).unwrap_err();
    assert!(
        e.errors[0].message.contains("infrastructure.observability"),
        "{e:?}"
    );
}

#[test]
fn views_show_and_group() {
    let l = main();
    let names: Vec<&str> = l
        .scenario
        .views
        .iter()
        .map(|v| v.view.name.as_str())
        .collect();
    assert_eq!(names, ["all", "apps"]);
    let c = &l.scenario.catalog;
    let shown = |i: usize| -> Vec<(String, Option<&str>)> {
        let view: &oversight_config::ViewSource = &l.scenario.views[i];
        let all = view.view.shown(c).into_iter();
        all.map(|(id, g)| (id.name.clone(), g.map(|g| g.name.as_str())))
            .collect()
    };
    assert_eq!(shown(0).len(), 3);
    let own = |n: &str, g| (n.to_owned(), Some(g));
    assert_eq!(shown(1), [own("db", "stores"), own("web", "pages")]);
    assert_eq!(
        l.scenario.views[1].layout,
        Some(json!({ "direction": "down" }))
    );
}

#[test]
fn a_wrong_view_or_signal_is_left_out_with_a_warning() {
    let text = MAIN.replace(
        "    logs: {",
        "    traces: { url: x }\n    profiles: {}\n    logs: {",
    );
    let files = [
        ("a.yaml", text.as_str()),
        ("views/apps.yaml", "name: other\n"),
    ];
    let l = load(&files).unwrap();
    assert!(l.scenario.views.is_empty());
    let warnings: Vec<String> = l.warnings.iter().map(ToString::to_string).collect();
    for said in [
        "infrastructure.observability.traces: without its adapter",
        "infrastructure.observability.profiles: unknown signal",
        "views/all.yaml",
        "its name is `other`, not `apps`",
    ] {
        assert!(
            warnings.iter().any(|w| w.contains(said)),
            "{said}: {warnings:?}"
        );
    }
    let typo = [
        ("a.yaml", MAIN),
        ("views/all.yaml", "service: [web]\n"),
        ("views/apps.yaml", APPS),
    ];
    let l = load(&typo).unwrap();
    assert!(
        l.warnings[0].message.contains("service"),
        "{:?}",
        l.warnings
    );
}

#[test]
fn problems_are_said_where_they_are_written() {
    let e = |from: &str, to: &str| load(&[("a.yaml", &MAIN.replace(from, to))]).unwrap_err();
    let first = |from: &str, to: &str| e(from, to).remove(0);
    assert!(first("to: db,", "to: nope,").starts_with("domain.services.web.relations[0].to:"));
    assert_eq!(
        first("name: db,", "name: web,"),
        "domain.services.web: declared twice"
    );
    assert_eq!(
        first("    - { name: db, group", "    - { group"),
        "domain.services[1]: without its name"
    );
    assert!(first("  order: {", "  orders: {").starts_with("domain.orders: unknown key"));
    assert!(first("  mappings:", "  mapping:").starts_with("infrastructure.mapping: unknown key"));
    assert!(
        first("adapter: docker, ", "")
            .starts_with("infrastructure.sources.docker: without its adapter")
    );
}

/// The two forms are the same definition, and a file of one includes a file of the other.
#[test]
fn both_forms_join() {
    let older = r"
version: 1
instance: { name: shop, site: main }
platforms: { docker: { adapter: docker } }
layers: { front: { name: Front, order: 1, groups: [apps] } }
services:
  web: { group: apps, relations: [{ to: db }] }
  db: { group: apps }
observability: { logs: { loki: { adapter: loki, url: 'http://a', default: true } } }
";
    let newer = r"
version: 1
instance: { name: shop, site: main }
domain:
  layers: [{ name: front, title: Front, groups: [apps] }]
  services: [{ name: web, group: apps, relations: [{ to: db }] }, { name: db, group: apps }]
infrastructure:
  sources: [{ name: docker, adapter: docker }]
  observability: { logs: { adapter: loki, url: 'http://a' } }
";
    let as_json = |l: &Loaded| -> Value { serde_json::to_value(&l.scenario).unwrap() };
    let a = load(&[("a.yaml", older)]).unwrap();
    let b = load(&[("b.yaml", newer)]).unwrap();
    assert_eq!(as_json(&a), as_json(&b));
    let over = "include: [a.yaml]\ndomain: { services: [{ name: db, description: The orders }] }\nobservability: { logs: { loki: { url: 'http://b' } } }\n";
    for below in [older, newer] {
        let l = load(&[("top.yaml", over), ("a.yaml", below)]).unwrap();
        let db = l
            .scenario
            .catalog
            .services
            .values()
            .find(|s| s.id.name == "db")
            .unwrap();
        assert_eq!(
            (db.description.get("en"), db.group.as_deref()),
            ("The orders", Some("apps"))
        );
        assert_eq!(l.scenario.observability["logs"]["loki"]["url"], "http://b");
    }
}

#[test]
fn the_layers_are_of_the_views() {
    // the domain has only services: without layers of its own, each group is one
    let no_layers = MAIN.replace(
        "  layers:\n    - { name: front, title: { en: Front, es: Frente }, groups: [apps] }\n    - { name: stores, groups: [data, telemetry] }\n",
        "",
    );
    assert_ne!(no_layers, MAIN);
    let files = |apps: &str| {
        let files = [
            ("a.yaml", no_layers.as_str()),
            ("views/all.yaml", ALL),
            ("views/apps.yaml", apps),
        ];
        load(&files).unwrap()
    };
    let apps = APPS.replace("- stores", "- data");
    let l = files(&apps);
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    let layers: Vec<&str> = l
        .scenario
        .catalog
        .layers
        .iter()
        .map(|l| l.id.as_str())
        .collect();
    assert_eq!(layers, ["apps", "data", "telemetry"]);
    let view = &l.scenario.views[1].view;
    let of: Vec<(&str, Option<&str>)> = view
        .shown(&l.scenario.catalog)
        .into_iter()
        .map(|(id, layer)| (id.name.as_str(), layer.map(|x| x.name.as_str())))
        .collect();
    assert_eq!(of, [("db", Some("data")), ("web", Some("pages"))]);
    // as 0.7.0 called them; not both
    let before = files(&apps.replace("layers:", "groups:"));
    assert_eq!(before.scenario.views[1].view, *view);
    let both = files(&format!("{apps}groups: [data]\n"));
    assert_eq!(both.scenario.views.len(), 1);
    assert_eq!(both.warnings.len(), 1);
}

#[test]
fn a_service_says_where_it_comes_from_and_what_it_speaks() {
    let text = r#"
version: 1
instance: { name: shop, site: main }
domain:
  services:
    - name: api
      repositoryUrl: https://example.org/{{name}}.git
      siteUrl: https://example.org
      wikiUrl: "javascript:alert(1)"
      license: { name: MIT, url: "https://example.org/license" }
      tags: [sales]
      protocols: [http, sse]
      ports: { 80: { protocol: http } }
    - { name: db, license: { name: Own }, ports: { 1: { protocol: tcp }, 2: { protocol: http }, 3: { protocol: tcp } } }
infrastructure: { sources: [{ name: docker, adapter: docker }] }
"#;
    let l = load(&[("a.yaml", text)]).unwrap();
    let of = |name: &str| {
        let mut all = l.scenario.catalog.services.values();
        serde_json::to_value(&all.find(|s| s.id.name == name).unwrap().about).unwrap()
    };
    assert_eq!(
        of("api"),
        json!({ "repositoryUrl": "https://example.org/api.git", "siteUrl": "https://example.org",
            "license": { "name": "MIT", "url": "https://example.org/license" }, "protocols": ["http", "sse"] })
    );
    // without them, the ones of its ports
    assert_eq!(
        of("db"),
        json!({ "license": { "name": "Own" }, "protocols": ["tcp", "http"] })
    );
    // only a page is a link
    let said: Vec<String> = l.warnings.iter().map(ToString::to_string).collect();
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("services.api.wikiUrl"), "{said:?}");
}

#[test]
fn services_keep_their_data_in_volumes_and_belong_to_networks() {
    let main = r#"
version: 1
instance: { name: shop, site: main }
domain:
  volumes:
    - { name: orders-data, title: { en: Orders, es: Pedidos } }
    - { name: files }
  services:
    - { name: db, group: data, volumes: [{ name: orders-data, path: /data }, nothing] }
    - { name: web, group: front, volumes: [files, { name: orders-data, readOnly: true }] }
infrastructure:
  sources: [{ name: docker, adapter: docker }]
  networks:
    - { name: back, network: "${PROJECT}_back" }
    - { name: front, services: [{ group: front }] }
  volumeMappings:
    orders-data: shop_orders
    files: { type: bind, source: /srv/files }
    other: x
vars: { PROJECT: shop }
"#;
    let l = load(&[("main.yaml", main)]).unwrap();
    let said: Vec<_> = l.warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(
        said,
        [
            "infrastructure.volumeMappings.other",
            "domain.services.db.volumes"
        ]
    );
    let service = |l: &Loaded, name: &str| {
        let s = l
            .scenario
            .catalog
            .services
            .values()
            .find(|s| s.id.name == name)
            .unwrap();
        (
            serde_json::to_value(&s.volumes).unwrap(),
            s.networks.clone(),
        )
    };
    let orders = json!({ "source": "shop_orders" });
    assert_eq!(
        service(&l, "db"),
        (
            json!([{ "name": "orders-data", "path": "/data", "readOnly": false, "mapped": orders }]),
            vec!["back".to_owned()]
        )
    );
    let web = service(&l, "web");
    assert_eq!(
        web.0[0]["mapped"],
        json!({ "type": "bind", "source": "/srv/files" })
    );
    assert_eq!(
        (&web.0[1]["readOnly"], web.1),
        (&json!(true), vec!["back".to_owned(), "front".to_owned()])
    );
    let d = serde_json::to_value(&l.scenario.definition).unwrap();
    assert_eq!(d["networks"][0]["network"], "shop_back");
    assert_eq!(d["networks"][1]["services"], json!(["main/web"]));
    assert_eq!(d["volumes"][1]["services"], json!(["main/db", "main/web"]));
}
