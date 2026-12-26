//! The stacks `elk` and `tig` against Elasticsearch and InfluxDB 3 (tests/stacks/stores.yaml, fed as tests/stacks.rs says):
//! `cargo test -p oversight-telemetry-lambdaorm --test stores -- --ignored`. The same of `opensearch` and `greptimedb`, with
//! tests/stacks/open.yaml (`feed.py 57319`): `opensearch_answers` and `greptimedb_answers`. Without them, that every preset is a query.
#![allow(clippy::unwrap_used, clippy::print_stdout)]
mod fragments;

use std::collections::BTreeMap;

use oversight_application::{
    LogQuery, MetricModel, MetricQuery, MetricSource, Selector, TelemetryFactory, TraceQuery,
};
use oversight_telemetry_lambdaorm::{
    LogsFactory, MetricsFactory, OpenObserveFactory, StoreFactory,
};
use serde_json::{Map, Value, json};

fn stack(name: &str, url: &str) -> (Value, MetricModel) {
    let v = fragments::load(name, &|var| {
        [
            "elasticsearchUrl",
            "influxdbUrl",
            "opensearchUrl",
            "greptimedbUrl",
            "quickwitUrl",
            "openobserveUrl",
            "signozUrl",
        ]
        .contains(&var)
        .then(|| url.to_owned())
    });
    let block = |p: &str| v.pointer(p).unwrap().as_object().unwrap().clone();
    let model = MetricModel {
        presets: block("/observability/presets"),
        entities: block("/observability/entities"),
    };
    (v, model)
}

fn of(v: &Value, signal: &str, name: &str) -> Map<String, Value> {
    v.pointer(&format!("/observability/{signal}/{name}"))
        .unwrap()
        .as_object()
        .unwrap()
        .clone()
}

fn by(attribute: &str, value: &str) -> Selector {
    Selector {
        attributes: BTreeMap::from([(attribute.to_owned(), value.to_owned())]),
    }
}

fn stores() -> [(&'static str, &'static str, &'static str, StoreFactory); 2] {
    [
        (
            "elk",
            "elasticsearch",
            "http://127.0.0.1:57920",
            StoreFactory::elasticsearch(),
        ),
        (
            "tig",
            "influxdb",
            "http://127.0.0.1:57818",
            StoreFactory::influxdb(),
        ),
    ]
}

#[test]
fn every_preset_is_a_query() {
    for (name, adapter, url, factory) in stores() {
        let (v, model) = stack(name, url);
        let m = factory.metrics("m", &of(&v, "metrics", adapter), &model);
        let m = m.unwrap().unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(m.presets().len(), 10, "{name}");
        assert_eq!(m.host_presets().len(), 8, "{name}");
        factory
            .logs("l", &of(&v, "logs", adapter))
            .unwrap()
            .unwrap();
        factory
            .traces("t", &of(&v, "traces", adapter))
            .unwrap()
            .unwrap();
        let mut wrong = of(&v, "metrics", adapter);
        wrong.insert(
            "presets".into(),
            json!({ "x": "Nothing.filter(p => {{matchers}})" }),
        );
        assert!(factory.metrics("m", &wrong, &model).unwrap().is_err());
    }
}

/// What feed.py sends of the service `api`, 15 s apart: a preset's steady value (none: it moves).
fn expected(host: bool, preset: &str) -> Option<Option<f64>> {
    Some(Some(match (host, preset) {
        (false, "up") => 1.0,
        (false, "cpu") => (1.7 + 0.4) / 15.0,
        // the four codes: the counts of each step of a sample
        (false, "httpRate") => 9.75,
        (false, "httpErrors") => 3.0,
        (false, "httpP95" | "memory" | "containerMemory") => {
            return Some(None);
        }
        (false, "containerCpu") => 5.0 / 15.0,
        (false, "containerNetwork") => 2.0 * (1500.0 + 700.0) / 15.0,
        (false, "containerDiskIo") => 4096.0 * 3.0 / 15.0,
        (true, _) => return Some(None),
        _ => return None,
    }))
}

#[test]
#[ignore = "needs tests/stacks/stores.yaml, fed"]
fn the_stores_answer() {
    for (name, adapter, url, factory) in stores() {
        let (v, model) = stack(name, url);
        let m = factory
            .metrics("m", &of(&v, "metrics", adapter), &model)
            .unwrap()
            .unwrap();
        for host in [false, true] {
            let presets = if host { m.host_presets() } else { m.presets() };
            for preset in presets {
                let q = MetricQuery {
                    selector: if host {
                        by("host.name", "h1")
                    } else {
                        by("service.name", "api")
                    },
                    host,
                    preset: preset.clone(),
                    range_secs: 7200,
                    step_secs: 60,
                };
                let at = std::time::Instant::now();
                let series = m
                    .query(&q)
                    .unwrap_or_else(|e| panic!("{name} {preset}: {e}"));
                assert!(!series.is_empty(), "{name} {host} {preset}: nothing");
                for s in &series {
                    let mut all: Vec<f64> = s.points.iter().map(|p| p.1).collect();
                    all.sort_by(f64::total_cmp);
                    let middle = all[all.len() / 2];
                    println!(
                        "{name} {host} {preset} {:?}: {} points, {middle} in {:?}",
                        s.labels,
                        all.len(),
                        at.elapsed()
                    );
                    if let Some(Some(e)) = expected(host, &preset) {
                        assert!(
                            (middle - e).abs() < 0.01 * e,
                            "{name} {preset}: {middle}, not {e}"
                        );
                    }
                }
            }
        }
        logs_and_traces(name, adapter, &v, &factory);
    }
}

fn logs_and_traces(name: &str, adapter: &str, v: &Value, factory: &dyn TelemetryFactory) {
    logs(name, adapter, v, factory);
    traces(name, adapter, v, factory);
}

fn logs(name: &str, adapter: &str, v: &Value, factory: &dyn TelemetryFactory) {
    let l = factory.logs("l", &of(v, "logs", adapter)).unwrap().unwrap();
    let mut q = LogQuery {
        selector: by("service.name", "api"),
        since_secs: 7200,
        limit: 1000,
        contains: None,
    };
    let lines = l.logs(&q).unwrap();
    assert_eq!(lines.len(), 300, "{name}");
    assert!(
        lines.windows(2).all(|w| w[0].time <= w[1].time),
        "{name}: oldest first"
    );
    assert!(
        lines.iter().all(|l| l.severity.is_some()) && lines.iter().any(|l| l.trace_id.is_some())
    );
    println!("{name} {:?}", lines[1]);
    q.contains = Some("say \"hi\" \\ there".into());
    assert_eq!(l.logs(&q).unwrap().len(), 38, "{name}: contains");
    q.contains = Some("ñandú 100%".into());
    assert_eq!(l.logs(&q).unwrap().len(), 37, "{name}: a % is a %");
    q.contains = None;
    q.limit = 5;
    let latest = l.logs(&q).unwrap();
    assert_eq!(latest.len(), 5, "{name}");
    assert_eq!(latest[4].text, lines[299].text, "{name}: the latest ones");
    let namespace = |of: &str| {
        let mut q = q.clone();
        q.selector
            .attributes
            .insert("service.namespace".into(), of.into());
        l.logs(&q).unwrap().len()
    };
    assert_eq!((namespace("shop"), namespace("other")), (5, 0), "{name}");
}

fn traces(name: &str, adapter: &str, v: &Value, factory: &dyn TelemetryFactory) {
    let t = factory
        .traces("t", &of(v, "traces", adapter))
        .unwrap()
        .unwrap();
    let mut q = TraceQuery {
        selector: by("service.name", "api"),
        since_secs: 7200,
        limit: 100,
        ..TraceQuery::default()
    };
    let at = std::time::Instant::now();
    let all = t.search(&q).unwrap();
    println!(
        "{name} {} traces in {:?}: {:?}",
        all.len(),
        at.elapsed(),
        all[0]
    );
    let one = t.trace(&all[0].trace_id).unwrap();
    assert_eq!(one.spans.len(), all[0].spans as usize);
    println!("{name} {:?}", one.spans);
    assert!(
        one.spans.iter().filter(|s| s.parent_id.is_none()).count() == 1,
        "{name}: a root"
    );
    q.skip_health = true;
    let without = t.search(&q).unwrap().len();
    assert!(without > 0 && without < all.len(), "{name}: health");
    q.errors_only = true;
    let failed = t.search(&q).unwrap();
    assert!(
        !failed.is_empty() && failed.iter().all(|t| t.errors > 0),
        "{name}: errors"
    );
    q.errors_only = false;
    q.operation = Some("CART".into());
    assert!(
        t.search(&q)
            .unwrap()
            .iter()
            .all(|t| t.root_name == "POST /cart")
    );
    assert!(t.trace("0").is_err());
    q.operation = None;
    let mut namespace = |of: &str| {
        q.selector
            .attributes
            .insert("service.namespace".into(), of.into());
        t.search(&q).unwrap().len()
    };
    assert_eq!(
        (namespace("shop"), namespace("other")),
        (without, 0),
        "{name}"
    );
}

#[test]
#[ignore = "needs tests/stacks/open.yaml, fed"]
fn opensearch_answers() {
    let (v, _) = stack("opensearch", "http://127.0.0.1:57921");
    let factory = StoreFactory::opensearch();
    logs_and_traces("opensearch", "opensearch", &v, &factory);
    let t = factory.traces("t", &of(&v, "traces", "opensearch"));
    let t = t.unwrap().unwrap();
    let long = TraceQuery {
        selector: by("service.name", "api"),
        since_secs: 7200,
        limit: 100,
        min_duration_ms: Some(200),
        ..TraceQuery::default()
    };
    let found = t.search(&long).unwrap();
    assert!(!found.is_empty() && found.iter().all(|t| t.duration_ms >= 200.0));
    let spans = t.trace(&found[0].trace_id).unwrap().spans;
    assert_eq!(spans[0].attributes["http.route"], "/orders", "{spans:?}");
    assert_eq!(
        (spans[0].kind.as_str(), spans[1].kind.as_str()),
        ("server", "client")
    );
}

#[test]
#[ignore = "needs tests/stacks/open.yaml, fed"]
fn greptimedb_answers() {
    let (v, model) = stack("greptimedb", "http://127.0.0.1:57400");
    let m = MetricsFactory::prometheus().metrics("m", &of(&v, "metrics", "prometheus"), &model);
    let m = m.unwrap().unwrap();
    metrics("greptimedb", &*m);
    logs("greptimedb", "greptimedb", &v, &LogsFactory::greptimedb());
}

#[test]
#[ignore = "needs tests/stacks/open.yaml, fed"]
fn openobserve_answers() {
    let (mut v, model) = stack("openobserve", "http://127.0.0.1:57508");
    // test@example.com:Complexpass-123, the one of open.yaml
    let credential =
        json!({ "Authorization": "Basic dGVzdEBleGFtcGxlLmNvbTpDb21wbGV4cGFzcy0xMjM=" });
    for signal in [
        "logs/openobserve",
        "metrics/prometheus",
        "traces/openobserve",
    ] {
        let block = v.pointer_mut(&format!("/observability/{signal}")).unwrap();
        block["headers"] = credential.clone();
    }
    let m = MetricsFactory::prometheus().metrics("m", &of(&v, "metrics", "prometheus"), &model);
    metrics("openobserve", &*m.unwrap().unwrap());
    logs_and_traces(
        "openobserve",
        "openobserve",
        &v,
        &OpenObserveFactory::default(),
    );
}

#[test]
#[ignore = "needs telemetry-rest/tests/stacks/signoz.yaml, fed"]
fn signoz_answers() {
    let (v, model) = stack("signoz", "http://127.0.0.1:57880");
    let m = MetricsFactory::prometheus().metrics("m", &of(&v, "metrics", "prometheus"), &model);
    metrics("signoz", &*m.unwrap().unwrap());
}

#[test]
#[ignore = "needs tests/stacks/open.yaml, fed"]
fn quickwit_answers() {
    let (v, _) = stack("quickwit", "http://127.0.0.1:57728");
    logs("quickwit", "quickwit", &v, &LogsFactory::quickwit());
}

/// Every preset has data, and the errors by second are the ones feed.py sends.
#[allow(clippy::panic)] // a helper of tests
fn metrics(name: &str, m: &dyn MetricSource) {
    for host in [false, true] {
        for preset in if host { m.host_presets() } else { m.presets() } {
            let q = MetricQuery {
                selector: if host {
                    by("host.name", "h1")
                } else {
                    by("service.name", "api")
                },
                host,
                preset: preset.clone(),
                range_secs: 7200,
                step_secs: 60,
            };
            let series = m
                .query(&q)
                .unwrap_or_else(|e| panic!("{name} {preset}: {e}"));
            assert!(!series.is_empty(), "{name} {host} {preset}: nothing");
            if preset == "httpErrors" && !host {
                let mut all: Vec<f64> = series[0].points.iter().map(|p| p.1).collect();
                all.sort_by(f64::total_cmp);
                let middle = all[all.len() / 2];
                assert!((middle - 3.0).abs() < 0.05, "{name}: {middle}");
            }
        }
    }
}
