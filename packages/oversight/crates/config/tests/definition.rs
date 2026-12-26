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
  deployTool: { adapter: docker, endpoint: "unix:///var/run/docker.sock" }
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
fn a_tool_deploys_and_each_signal_has_its_store() {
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
    assert!(docker.default);
    assert_eq!(docker.settings["endpoint"], "unix:///var/run/docker.sock");
    let d = serde_json::to_value(&l.scenario.definition).unwrap();
    assert_eq!(
        d["deployTool"],
        json!({ "name": "docker", "adapter": "docker" })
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
fn a_file_changes_the_tool_or_a_signal_of_what_it_includes() {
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
        "  deployTool: { adapter: kubernetes, namespace: shop }\n  observability: { metrics: { adapter: influxdb } }\n",
    );
    assert_eq!(
        s.observability["metrics"],
        json!({ "influxdb": { "adapter": "influxdb", "default": true } })
    );
    assert_eq!(s.observability["logs"]["loki"]["default"], true);
    assert_eq!(s.platforms.keys().collect::<Vec<_>>(), ["kubernetes"]);
    assert_eq!(s.platforms["kubernetes"].settings.get("endpoint"), None);
}

#[test]
fn what_0_7_had_says_where_it_went() {
    for (key, said) in [
        ("sources", "deployTool"),
        ("platforms", "deployTool"),
        ("stages", "a file for each configuration"),
    ] {
        let text = MAIN.replace("  deployTool:", &format!("  {key}: []\n  deployTool:"));
        let e = load(&[("a.yaml", &text)]).unwrap_err();
        assert_eq!(e.len(), 1);
        assert!(
            e[0].starts_with(&format!("infrastructure.{key}: ")) && e[0].contains(said),
            "{e:?}"
        );
    }
    let text = format!("{MAIN}stages: {{ a: {{}} }}\n");
    let e = load(&[("a.yaml", &text)]).unwrap_err();
    assert!(e[0].contains("a file for each configuration"), "{e:?}");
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
        first("{ adapter: docker,", "{")
            .starts_with("infrastructure.deployTool: without its adapter")
    );
}

/// The two forms are the same definition, and a file of one includes a file of the other.
#[test]
fn both_forms_join() {
    let older = r"
version: 1
instance: { name: shop, site: main }
platforms: { docker: { adapter: docker, default: true } }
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
  deployTool: { adapter: docker }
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
infrastructure: { deployTool: { adapter: docker } }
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
  deployTool: { adapter: docker }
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
