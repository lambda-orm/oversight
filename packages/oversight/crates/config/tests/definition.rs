//! The definition by `domain` and `infrastructure` (docs/OVERSIGHT.md §4.9, §6.8).
#![allow(clippy::unwrap_used, clippy::panic)] // test helpers

use std::path::Path;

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
    - { name: web, group: apps, relations: [{ to: db, kind: reads, required: true }, { to: loki, kind: writes }, { to: elasticsearch, kind: writes }, { to: db, label: audit, stages: [both] }] }
    - { name: db, group: data }
    - { name: loki, group: telemetry }
    - { name: elasticsearch, group: telemetry, tags: [elastic] }
  order: { start: [data, telemetry, loki, elasticsearch, apps] }
infrastructure:
  platforms:
    - { name: here, adapter: docker, default: true }
    - { name: cluster, adapter: kubernetes }
  mappings:
    - { name: otel, entities: { Up: { metric: up } }, presets: { up: Up }, hostPresets: { load: Up } }
    - { name: samples, entities: { Up: { metric: samples } }, presets: { up: { query: Up } } }
  sources:
    - { name: prometheus, adapter: prometheus, url: "http://prometheus", mapping: otel }
    - { name: loki, adapter: loki, url: "http://loki" }
    - name: elasticsearch
      adapter: elasticsearch
      url: "${ELASTIC_URL}"
      signals:
        metrics: { mapping: samples }
        logs: { index: logs }
        traces: { index: traces }
  stages:
    - name: default
      title: Prometheus and Loki
      sources: [prometheus, loki]
      services: ["*", { tag: elastic, exclude: true }]
    - name: elk
      sources: [elasticsearch]
      platform: cluster
      vars: { where: elk }
      services: ["*", { name: loki, exclude: true }]
    - name: both
      sources: [prometheus, { name: elasticsearch, signals: [logs, metrics] }, loki]
  views:
    - { name: all, file: views/all.yaml }
    - { name: apps, file: views/apps.yaml }
"#;

const ALL: &str = "name: all\ntitle: { en: All, es: Todo }\n";
const APPS: &str = "services: [{ group: apps }, db]\nlayers:\n  - { name: pages, title: Pages, services: [web] }\n  - stores\nlayout:\n  direction: down\n";

fn load(files: &[(&str, &str)], stage: Option<&str>) -> Result<Loaded, Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let file = dir.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let options = Options {
        stage: stage.map(str::to_owned),
        ..Options::default()
    };
    load_with(&dir.path().join(files[0].0), &options, &|name| {
        (name == "ELASTIC_URL" && stage != Some("default")).then(|| "http://elastic".to_owned())
    })
    .map_err(|f| f.errors.iter().map(ToString::to_string).collect())
}

fn main(stage: Option<&str>) -> Loaded {
    let files = [
        ("oversight.yaml", MAIN),
        ("views/all.yaml", ALL),
        ("views/apps.yaml", APPS),
    ];
    match load(&files, stage) {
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
fn the_first_stage_unless_another_is_asked_for() {
    // default doesn't need what only elk uses: ELASTIC_URL isn't there
    let l = main(Some("default"));
    assert_eq!(l.scenario.stage.as_deref(), Some("default"));
    let l = main(None);
    assert_eq!(l.scenario.stage.as_deref(), Some("default"));
    assert_eq!(l.scenario.stages, ["default", "elk", "both"]);
    assert_eq!(l.scenario.instance.stages, ["default"]);
    assert_eq!(
        l.scenario.catalog.stages["default"].name.get("en"),
        "Prometheus and Loki"
    );
    let of_instance = MAIN.replace("site: main }", "site: main, stages: [both] }");
    let l = load(
        &[
            ("a.yaml", &of_instance),
            ("views/all.yaml", ALL),
            ("views/apps.yaml", APPS),
        ],
        None,
    )
    .unwrap();
    assert_eq!(l.scenario.stage.as_deref(), Some("both"));
    let e = load(&[("a.yaml", MAIN)], Some("nope")).unwrap_err();
    assert_eq!(e, ["stage: unknown stage `nope` (default, elk, both)"]);
}

#[test]
fn a_stage_has_its_sources_platform_vars_and_services() {
    let l = main(None);
    let obs = &l.scenario.observability;
    assert_eq!(
        obs["metrics"],
        json!({ "prometheus": { "adapter": "prometheus", "url": "http://prometheus", "default": true, "presets": "otel", "hostPresets": "otel-host" } })
    );
    assert_eq!(obs["logs"]["loki"]["default"], true);
    assert_eq!(obs["entities"]["Up"]["metric"], "up");
    assert_eq!(
        obs["presets"],
        json!({ "otel": { "up": "Up" }, "otel-host": { "load": "Up" } })
    );
    assert_eq!(obs.get("traces"), None);
    assert_eq!(services(&l), ["db", "loki", "web"]);
    assert_eq!(relations(&l, "web"), ["db", "loki"]);
    assert_eq!(
        l.scenario.catalog.order.start,
        ["data", "telemetry", "loki", "apps"]
    );
    assert!(l.scenario.platforms["here"].default);

    let l = main(Some("elk"));
    let obs = &l.scenario.observability;
    for (signal, index) in [("logs", "logs"), ("traces", "traces")] {
        let source = &obs[signal]["elasticsearch"];
        assert_eq!(source["index"], index);
        assert_eq!(source["url"], "http://elastic");
        assert_eq!(source["default"], true);
    }
    assert_eq!(obs["entities"]["Up"]["metric"], "samples");
    assert_eq!(services(&l), ["db", "elasticsearch", "web"]);
    assert!(l.scenario.platforms["cluster"].default && !l.scenario.platforms["here"].default);
    assert_eq!(l.merged["vars"]["where"], "elk");
}

#[test]
fn with_two_mappings_each_source_reads_with_its_own() {
    let l = main(Some("both"));
    let obs = &l.scenario.observability;
    assert_eq!(obs.get("entities"), None);
    let metrics = &obs["metrics"];
    assert_eq!(metrics["prometheus"]["entities"]["Up"]["metric"], "up");
    assert_eq!(
        metrics["elasticsearch"]["entities"]["Up"]["metric"],
        "samples"
    );
    // the first of each signal is the default one
    assert_eq!(metrics["prometheus"]["default"], true);
    assert_eq!(metrics["elasticsearch"].get("default"), None);
    assert_eq!(obs["logs"]["elasticsearch"]["default"], true);
    assert_eq!(obs["logs"]["loki"].get("default"), None);
    assert_eq!(obs.get("traces"), None);
    assert_eq!(services(&l).len(), 4);
    // a relation of this stage only
    assert_eq!(relations(&l, "web"), ["db", "loki", "elasticsearch", "db"]);
}

#[test]
fn views_show_and_group() {
    let l = main(None);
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
fn a_wrong_view_or_source_is_left_out_with_a_warning() {
    let text = MAIN.replace(
        "sources: [prometheus, loki]",
        "sources: [prometheus, nope, loki]",
    );
    let files = [
        ("a.yaml", text.as_str()),
        ("views/apps.yaml", "name: other\n"),
    ];
    let l = load(&files, None).unwrap();
    assert!(l.scenario.views.is_empty());
    let warnings: Vec<String> = l.warnings.iter().map(ToString::to_string).collect();
    for said in [
        "infrastructure.stages.default.sources: unknown source `nope`",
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
    let l = load(&typo, None).unwrap();
    assert!(
        l.warnings[0].message.contains("service"),
        "{:?}",
        l.warnings
    );
}

#[test]
fn problems_are_said_where_they_are_written() {
    let e = |from: &str, to: &str| load(&[("a.yaml", &MAIN.replace(from, to))], None).unwrap_err();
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
    assert_eq!(
        first("      platform: cluster", "      platforms: x"),
        "infrastructure.stages.elk.platforms: unknown key"
    );
    assert!(first("adapter: docker,", "").starts_with("infrastructure.platforms.here"));
}

/// The two forms are the same definition, and a file of one includes a file of the other.
#[test]
fn both_forms_join() {
    let older = r"
version: 1
instance: { name: shop, site: main }
platforms: { here: { adapter: docker } }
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
  platforms: [{ name: here, adapter: docker }]
  sources: [{ name: loki, adapter: loki, url: 'http://a', default: true }]
";
    let as_json = |l: &Loaded| -> Value { serde_json::to_value(&l.scenario).unwrap() };
    let a = load(&[("a.yaml", older)], None).unwrap();
    let b = load(&[("b.yaml", newer)], None).unwrap();
    assert_eq!(as_json(&a), as_json(&b));
    let over = "include: [a.yaml]\ndomain: { services: [{ name: db, description: The orders }] }\nobservability: { logs: { loki: { url: 'http://b' } } }\n";
    for below in [older, newer] {
        let l = load(&[("top.yaml", over), ("a.yaml", below)], None).unwrap();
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
fn every_stack_is_a_stage_of_one_scenario() {
    let fragments = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fragments");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.yaml");
    std::fs::write(
        &file,
        "version: 1\ninclude: [platforms/fake.yaml, stacks/victoria.yaml, stacks/lgtm.yaml, stacks/elk.yaml, stacks/tig.yaml]\n\
         instance: { name: t, site: main }\ninfrastructure:\n  stages:\n\
         \x20   - { name: victoria, sources: [victoriametrics, victorialogs, victoriatraces] }\n\
         \x20   - { name: lgtm, sources: [prometheus, loki, tempo, grafana] }\n\
         \x20   - { name: elk, sources: [elasticsearch, kibana] }\n    - { name: tig, sources: [influxdb, grafana] }\n",
    )
    .unwrap();
    for (stage, metrics, up) in [
        ("victoria", "victoriametrics", "up"),
        ("lgtm", "prometheus", "up"),
        ("elk", "elasticsearch", "metrics-generic-default"),
        ("tig", "influxdb", ""),
    ] {
        let options = Options {
            fragment_dirs: vec![fragments.clone()],
            stage: Some(stage.into()),
            ..Options::default()
        };
        let l = load_with(&file, &options, &|_| None).unwrap();
        assert!(l.warnings.is_empty(), "{stage}: {:?}", l.warnings);
        let obs = &l.scenario.observability;
        for signal in ["metrics", "logs", "traces"] {
            assert_eq!(
                obs[signal].as_object().unwrap().len(),
                1,
                "{stage} {signal}"
            );
        }
        assert_eq!(obs["metrics"][metrics]["default"], true, "{stage}");
        if !up.is_empty() {
            assert_eq!(obs["entities"]["Up"]["metric"], up, "{stage}");
        }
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
        load(&files, None).unwrap()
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
fn there_is_always_a_default_stage() {
    let text = "version: 1\ninstance: { name: shop, site: main }\ndomain: { services: [{ name: web }] }\ninfrastructure: { platforms: [{ name: here, adapter: docker }] }\n";
    for asked in [None, Some("default")] {
        let l = load(&[("a.yaml", text)], asked).unwrap();
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        assert_eq!(l.scenario.stage.as_deref(), Some("default"));
        assert_eq!(l.scenario.stages, ["default"]);
        assert_eq!(services(&l), ["web"]);
    }
    // it is found wherever it is declared
    let last = format!("{text}  stages: [{{ name: a }}, {{ name: default }}]\n").replace(
        "infrastructure: { platforms: [{ name: here, adapter: docker }] }\n",
        "infrastructure:\n  platforms: [{ name: here, adapter: docker }]\n",
    );
    let l = load(&[("a.yaml", &last)], None).unwrap();
    assert_eq!(l.scenario.stage.as_deref(), Some("default"));
    // none called so: the first, and it is said
    let none = last.replace("name: default", "name: b");
    for asked in [None, Some("default")] {
        let l = load(&[("a.yaml", &none)], asked).unwrap();
        assert_eq!(l.scenario.stage.as_deref(), Some("a"));
        assert_eq!(l.warnings.len(), 1);
    }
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
infrastructure: { platforms: [{ name: here, adapter: docker }] }
"#;
    let l = load(&[("a.yaml", text)], None).unwrap();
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
fn a_stage_says_where_it_runs_and_where_its_telemetry_is() {
    let main = r#"
version: 1
instance: { name: shop, site: main }
domain: { services: [web] }
infrastructure:
  sources:
    - { name: local, adapter: docker, endpoint: "unix:///var/run/docker.sock" }
    - { name: cluster, adapter: kubernetes, context: "${KUBE_CONTEXT}" }
    - { name: loki, adapter: loki, url: "http://u:p@loki:3100" }
    - { name: prometheus, adapter: prometheus, url: "http://prometheus" }
  stages:
    - { name: default, sources: [local, loki] }
    - { name: bare, sources: [local] }
"#;
    let l = load(&[("main.yaml", main)], None).unwrap();
    assert_eq!(l.warnings, vec![]);
    // the cluster isn't of this stage: neither built nor its variables asked for
    let platforms: Vec<_> = l.scenario.platforms.iter().collect();
    assert_eq!(platforms.len(), 1);
    assert_eq!(
        (platforms[0].0.as_str(), platforms[0].1.default),
        ("local", true)
    );
    assert_eq!(l.scenario.observability["logs"]["loki"]["default"], true);
    let d = serde_json::to_value(&l.scenario.definition).unwrap();
    let told: Vec<_> = d["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap(),
                s["kind"].as_str().unwrap(),
                s["active"].as_bool().unwrap(),
                s["url"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            ("cluster", "deployment", false, None),
            (
                "local",
                "deployment",
                true,
                Some("unix:///var/run/docker.sock")
            ),
            ("loki", "observability", true, Some("http://loki:3100")),
            ("prometheus", "observability", false, None),
        ]
    );
    assert_eq!(d["stages"][0]["sources"], json!(["local", "loki"]));

    let bare = load(&[("main.yaml", main)], Some("bare")).unwrap();
    assert!(bare.scenario.observability.get("logs").is_none());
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
  sources: [{ name: local, adapter: docker }]
  networks:
    - { name: back, network: "${PROJECT}_back" }
    - { name: front, services: [{ group: front }] }
  volumeMappings:
    - { name: local, volumes: { orders-data: shop_orders, files: { type: bind, source: /srv/files }, other: x } }
    - { name: cluster, volumes: { orders-data: { type: pvc, source: "${CLAIM}" } } }
  stages:
    - { name: default, volumeMappings: [local] }
    - { name: closed, networks: [front, missing], volumeMappings: [] }
vars: { PROJECT: shop }
"#;
    let l = load(&[("main.yaml", main)], None).unwrap();
    let said: Vec<_> = l.warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(
        said,
        [
            "infrastructure.volumeMappings.local.volumes.other",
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

    let closed = load(&[("main.yaml", main)], Some("closed")).unwrap();
    assert_eq!(service(&closed, "db").1, Vec::<String>::new());
    assert!(service(&closed, "db").0[0].get("mapped").is_none());
}
