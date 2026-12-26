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

pub const TELEMETRY: [&str; 20] = [
    "victoriametrics",
    "prometheus",
    "elasticsearch",
    "opensearch",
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
    "platform",
];

fn options() -> Options {
    Options {
        fragment_dirs: vec![root().join("fragments")],
        platform_adapters: Some(vec!["docker".into(), "kubernetes".into(), "fake".into()]),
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
    // (catalog, site, stages, supervised)
    let cases: [(&str, &str, &str, usize); 5] = [
        ("shop", "main", "", 7),
        ("plant", "plant", "full", 5),
        ("plant", "plant", "lite", 3),
        ("plant", "plant", "edge", 2),
        ("plant", "cloud", "lite", 3),
    ];
    let mut n = 0;
    for platform in names("platforms") {
        for stack in names("stacks") {
            for (catalog, site, stages, supervised) in cases {
                let file = dir.path().join(format!("{n}.yaml"));
                let catalog_file = root().join("examples").join(catalog).join("catalog.yaml");
                std::fs::write(
                    &file,
                    format!(
                        "version: 1\ninclude: [platforms/{platform}, stacks/{stack}, {}]\nvars: {{ composeProject: demo }}\n\
                         instance: {{ name: t, site: {site}, stages: [{stages}] }}\n",
                        catalog_file.display()
                    ),
                )
                .unwrap();
                let loaded = check(&file);
                let c = &loaded.scenario.catalog;
                assert_eq!(
                    c.supervised().count(),
                    supervised,
                    "{platform} {stack} {catalog} {site} {stages}"
                );
                n += 1;
            }
        }
    }
    assert_eq!(n, 3 * 7 * 5);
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
    assert_eq!(scenarios.len(), 2 * 7, "{scenarios:?}");
    for f in scenarios {
        let loaded = check(&root().join("examples/scenarios").join(&f));
        let c = &loaded.scenario.catalog;
        assert!(
            c.services.len() > 7,
            "{f}: the stack's services are missing"
        );
    }
}

/// The stages of the example, and the ones of the lab, load too.
#[test]
fn every_stage_of_a_definition_loads() {
    let lab = root().join("../../lab/oversight/oversight.yaml");
    let example = root().join("examples/definition/oversight.yaml");
    for (file, stages, views) in [
        (example, vec!["default", "production"], 2),
        (
            lab,
            vec!["default", "lgtm", "victoria", "elk", "tig", "sentry"],
            3,
        ),
    ] {
        for stage in &stages {
            let options = Options {
                stage: Some((*stage).to_owned()),
                ..options()
            };
            let env = |name: &str| env(name).map(|_| name.to_lowercase());
            let l = match load_with(&file, &options, &env) {
                Ok(l) => l,
                Err(f) => panic!("{stage}: {:?}", f.errors),
            };
            assert!(l.warnings.is_empty(), "{stage}: {:?}", l.warnings);
            assert_eq!(l.scenario.stages, stages);
            assert_eq!(l.scenario.views.len(), views, "{stage}");
        }
    }
}

#[test]
fn a_stage_moves_services_between_sites() {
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
    // The broker is pinned to the plant by the edge stage only; in lite its group decides.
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
