//! Every platform × stack × example catalog loads with no error and no
//! warning (docs/OVERSIGHT.md §4.2, §14 A0), and so do the
//! example scenarios.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use std::path::{Path, PathBuf};

use oversight_config::{Options, load_with};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn names(dir: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root().join("fragments").join(dir))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn env(name: &str) -> Option<String> {
    name.chars()
        .all(|c| c.is_ascii_uppercase() || c == '_')
        .then(|| "secret".to_owned())
}

pub const TELEMETRY: [&str; 29] = [
    "victoriametrics",
    "prometheus",
    "elasticsearch",
    "opensearch",
    "openobserve",
    "openobserve-ui",
    "quickwit",
    "greptimedb",
    "influxdb",
    "victorialogs",
    "loki",
    "victoriatraces",
    "jaeger",
    "tempo",
    "sentry",
    "zipkin",
    "grafana",
    "vmui",
    "victorialogs-ui",
    "jaeger-ui",
    "kibana",
    "opensearch-dashboards",
    "sentry-ui",
    "alertmanager",
    "netdata",
    "zabbix",
    "signoz",
    "signoz-ui",
    "platform",
];

fn options() -> Options {
    Options {
        fragment_dirs: vec![root().join("fragments")],
        platform_adapters: Some(vec![
            "docker".into(),
            "host".into(),
            "kubernetes".into(),
            "fake".into(),
        ]),
        telemetry_adapters: Some(TELEMETRY.iter().map(|s| (*s).to_owned()).collect()),
        ..Options::default()
    }
}

fn check(file: &Path) -> oversight_config::Loaded {
    match load_with(file, &options(), &env) {
        Ok(l) => {
            assert!(
                l.warnings.is_empty(),
                "{}: {:?}",
                file.display(),
                l.warnings
            );
            l
        }
        Err(f) => panic!("{}: {:?} {:?}", file.display(), f.errors, f.warnings),
    }
}

#[test]
fn every_combination_loads() {
    let dir = tempfile::tempdir().unwrap();
    // (catalog, site, supervised)
    let cases: [(&str, &str, usize); 3] = [
        ("shop", "main", 7),
        ("plant", "plant", 3),
        ("plant", "cloud", 3),
    ];
    let mut n = 0;
    for platform in names("platforms") {
        for stack in names("stacks") {
            for (catalog, site, supervised) in cases {
                let file = dir.path().join(format!("{n}.yaml"));
                let catalog_file = root().join("examples").join(catalog).join("catalog.yaml");
                std::fs::write(
                    &file,
                    format!(
                        "version: 1\ninclude: [platforms/{platform}, stacks/{stack}, {}]\nvars: {{ composeProject: demo }}\n\
                         instance: {{ name: t, site: {site} }}\n",
                        catalog_file.display()
                    ),
                )
                .unwrap();
                let loaded = check(&file);
                let c = &loaded.scenario.catalog;
                assert_eq!(
                    c.supervised().count(),
                    supervised,
                    "{platform} {stack} {catalog} {site}"
                );
                n += 1;
            }
        }
    }
    assert_eq!(n, 3 * 13 * 3);
}

/// The alerts go next to any stack, and leave its signals as they are.
#[test]
fn the_alerts_go_next_to_a_stack() {
    let dir = tempfile::tempdir().unwrap();
    for alerts in names("alerts") {
        let file = dir.path().join(&alerts);
        let catalog = root().join("examples/shop/catalog.yaml");
        std::fs::write(
            &file,
            format!(
                "version: 1\ninclude: [platforms/docker-compose.yaml, stacks/victoria.yaml, alerts/{alerts}, {}]\n\
                 vars: {{ composeProject: demo }}\ninstance: {{ name: t, site: main }}\n",
                catalog.display()
            ),
        )
        .unwrap();
        let obs = check(&file).scenario.observability;
        let adapters = |signal: &str| -> Vec<String> {
            let of = obs[signal].as_object().unwrap().values();
            of.map(|s| s["adapter"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(adapters("metrics"), ["victoriametrics"], "{alerts}");
        assert_eq!(adapters("alerts").len(), 1, "{alerts}");
    }
}

#[test]
fn the_example_scenarios_load() {
    for f in [
        "definition/oversight.yaml",
        "shop/scenario.yaml",
        "plant/scenario-plant.yaml",
        "plant/scenario-cloud.yaml",
    ] {
        check(&root().join("examples").join(f));
    }
}

/// Every scenario of examples/scenarios (each platform × each stack over the
/// shop, with the stack's own services) loads without errors or warnings,
/// and the stack's services are in the catalog.
#[test]
fn every_platform_and_stack_scenario_loads() {
    let mut scenarios: Vec<String> = std::fs::read_dir(root().join("examples/scenarios"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    scenarios.sort();
    assert_eq!(scenarios.len(), 2 * 13, "{scenarios:?}");
    for f in scenarios {
        let loaded = check(&root().join("examples/scenarios").join(&f));
        let c = &loaded.scenario.catalog;
        assert!(
            c.services.len() > 7,
            "{f}: the stack's services are missing"
        );
    }
}

/// The example of a definition, and the file of each lab, load too.
#[test]
fn the_definitions_load() {
    let lab = root().join("../../lab/oversight");
    let example = root().join("examples/definition/oversight.yaml");
    let labs = ["lgtm", "victoria", "elk", "tig", "sentry"].map(|n| lab.join(format!("{n}.yaml")));
    for (file, views) in std::iter::once((example, 2)).chain(labs.map(|f| (f, 3))) {
        let env = |name: &str| env(name).map(|_| name.to_lowercase());
        let l = match load_with(&file, &options(), &env) {
            Ok(l) => l,
            Err(f) => panic!("{}: {:?}", file.display(), f.errors),
        };
        assert!(
            l.warnings.is_empty(),
            "{}: {:?}",
            file.display(),
            l.warnings
        );
        assert_eq!(l.scenario.views.len(), views, "{}", file.display());
        for s in l.scenario.catalog.services.values() {
            assert!(s.criticality.is_some(), "{}: {}", file.display(), s.id);
        }
    }
}

#[test]
fn services_are_placed_by_site() {
    let file = root().join("examples/plant/scenario-plant.yaml");
    let c = check(&file).scenario.catalog;
    let site_of = |name: &str| {
        c.services
            .keys()
            .find(|id| id.name == name)
            .map(|id| id.site.clone())
    };
    assert_eq!(site_of("vision").as_deref(), Some("plant"));
    assert_eq!(site_of("analytics").as_deref(), Some("cloud"));
    assert_eq!(site_of("broker").as_deref(), Some("plant"));
    assert_eq!(
        c.nodes
            .values()
            .find(|n| n.id.name == "plc")
            .and_then(|n| n.derives_from.clone())
            .map(|d| d.to_string())
            .as_deref(),
        Some("plant/gateway")
    );
}
