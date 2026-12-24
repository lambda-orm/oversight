//! The queries of the stacks `lgtm` and `victoria` against their backends, compared with what the backends' own
//! languages answer (`docker compose -f tests/stacks/compose.yaml up -d`, `python3 tests/stacks/feed.py`, and
//! `cargo test -p oversight-telemetry-lambdaorm --test stacks -- --ignored`). Without them, that every preset is a query.
#![allow(clippy::unwrap_used)]
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oversight_application::{
    LogQuery, MetricModel, MetricQuery, Selector, Series, Span, TelemetryFactory, TraceQuery,
};
use oversight_telemetry_lambdaorm::{LogsFactory, MetricsFactory, TracesFactory};
use serde_json::{Map, Value, json};

fn yaml(text: &str) -> Value {
    serde_saphyr::from_str(text).unwrap()
}

fn block(v: &Value, path: &str) -> Map<String, Value> {
    v.pointer(path).unwrap().as_object().unwrap().clone()
}

fn stack(name: &str) -> Value {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fragments/stacks");
    yaml(&std::fs::read_to_string(format!("{dir}/{name}.yaml")).unwrap())
}

fn service(name: &str) -> Selector {
    Selector {
        attributes: BTreeMap::from([
            ("service.name".to_owned(), name.to_owned()),
            ("service.namespace".to_owned(), "shop".to_owned()),
        ]),
    }
}

fn model(v: &Value) -> MetricModel {
    MetricModel {
        presets: block(v, "/observability/presets"),
        entities: v
            .pointer("/observability/entities")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    }
}

/// The same series, their points at the instants both have.
fn compare(what: &str, ours: &[Series], theirs: &[Series]) -> Vec<String> {
    let mut bad = vec![];
    let find = |labels: &BTreeMap<String, String>| {
        ours.iter().find(|s| {
            // a value by itself keeps every label, but the metric's name isn't in all of them
            let strip = |l: &BTreeMap<String, String>| {
                let mut l = l.clone();
                l.remove("__name__");
                l
            };
            strip(&s.labels) == strip(labels)
        })
    };
    if ours.len() != theirs.len() {
        bad.push(format!(
            "{what}: {} series, not {}: {:?} / {:?}",
            ours.len(),
            theirs.len(),
            ours.iter().map(|s| &s.labels).collect::<Vec<_>>(),
            theirs.iter().map(|s| &s.labels).collect::<Vec<_>>()
        ));
    }
    for t in theirs {
        let Some(o) = find(&t.labels) else {
            bad.push(format!("{what}: no {:?}", t.labels));
            continue;
        };
        let mine: BTreeMap<i64, f64> = o.points.iter().map(|(t, v)| (*t as i64, *v)).collect();
        let mut shared = 0;
        for (at, v) in &t.points {
            if let Some(m) = mine.get(&(*at as i64)) {
                shared += 1;
                if (m - v).abs() > 1e-9 * v.abs().max(1.0) {
                    bad.push(format!("{what} {:?} at {at}: {m}, not {v}", t.labels));
                    break;
                }
            }
        }
        if shared + 2 < t.points.len() || o.points.len() > t.points.len() + 1 {
            bad.push(format!(
                "{what} {:?}: {} points, {} of {} shared",
                t.labels,
                o.points.len(),
                shared,
                t.points.len()
            ));
        }
    }
    bad
}

#[test]
#[ignore = "needs the backends"]
fn metrics() {
    let old: Value = json!({ "observability": yaml(include_str!("stacks/promql.yaml")) });
    let mut bad = vec![];
    for (stack_name, source, ours, theirs, url) in [
        (
            "lgtm",
            "prometheus",
            MetricsFactory::prometheus(),
            oversight_telemetry::PrometheusFactory::prometheus(),
            "http://127.0.0.1:57090",
        ),
        (
            "victoria",
            "victoriametrics",
            MetricsFactory::victoriametrics(),
            oversight_telemetry::PrometheusFactory::victoriametrics(),
            "http://127.0.0.1:57428",
        ),
    ] {
        let v = stack(stack_name);
        let mut s = block(&v, &format!("/observability/metrics/{source}"));
        s.insert("url".into(), json!(url));
        s.remove("headers");
        let ours = ours.metrics("m", &s, &model(&v)).unwrap().unwrap();
        s.insert("presets".into(), json!("promql"));
        s.insert("hostPresets".into(), json!("promql-host"));
        let theirs = theirs.metrics("m", &s, &model(&old)).unwrap().unwrap();
        assert_eq!(
            (ours.presets(), ours.host_presets()),
            (theirs.presets(), theirs.host_presets())
        );
        // the engine's own points are at the multiples of the step only if the range ends in one
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        std::thread::sleep(Duration::from_millis(
            15_050 - (now.as_millis() % 15_000) as u64,
        ));
        for host in [false, true] {
            let selector = if host {
                Selector {
                    attributes: BTreeMap::from([("host.name".to_owned(), "h1".to_owned())]),
                }
            } else {
                service("api")
            };
            for preset in if host {
                ours.host_presets()
            } else {
                ours.presets()
            } {
                let q = MetricQuery {
                    selector: selector.clone(),
                    preset: preset.clone(),
                    host,
                    range_secs: 7200,
                    step_secs: 15,
                };
                let what = format!("{source} {}{preset}", if host { "host " } else { "" });
                let t0 = std::time::Instant::now();
                let b = theirs.query(&q);
                let t1 = t0.elapsed();
                let a = ours.query(&q);
                println!("{what}: {:?} by λORM, {t1:?}", t0.elapsed() - t1);
                match (a, b) {
                    (Ok(a), Ok(b)) => {
                        if b.is_empty() || b[0].points.is_empty() {
                            bad.push(format!("{what}: nothing to compare"))
                        }
                        bad.extend(compare(&what, &a, &b))
                    }
                    (a, b) => bad.push(format!("{what}: {:?} / {:?}", a.err(), b.err())),
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
#[ignore = "needs the backends"]
fn logs() {
    let loki = stack("lgtm");
    let vl = stack("victoria");
    let mut s = block(&loki, "/observability/logs/loki");
    s.insert("url".into(), json!("http://127.0.0.1:57100"));
    s.remove("headers");
    let old = oversight_telemetry::LokiFactory
        .logs("l", &s)
        .unwrap()
        .unwrap();
    let ours = LogsFactory::loki().logs("l", &s).unwrap().unwrap();
    let mut s = block(&vl, "/observability/logs/victorialogs");
    s.insert("url".into(), json!("http://127.0.0.1:57928"));
    let victoria = LogsFactory::victorialogs().logs("l", &s).unwrap().unwrap();
    for contains in [
        None,
        Some("timeout"),
        Some("say \"hi\" \\ there"),
        Some("a.b+c [x]"),
        Some("ñandú"),
        Some("`tick` {{x}}"),
        Some("two\nlines"),
        Some("#29"),
        Some("nothing"),
    ] {
        for limit in [7, 100, 5000] {
            let q = LogQuery {
                selector: service("api"),
                since_secs: 7 * 86400,
                limit,
                contains: contains.map(str::to_owned),
            };
            let t = std::time::Instant::now();
            // a line break in the text is a syntax error for the old one
            let theirs = if contains.is_some_and(|c| c.contains('\n')) {
                ours.logs(&q).unwrap()
            } else {
                old.logs(&q).unwrap()
            };
            let t1 = t.elapsed();
            let a = ours.logs(&q).unwrap();
            let t2 = t.elapsed();
            let b = victoria.logs(&q).unwrap();
            println!(
                "{contains:?} {limit}: {} lines, loki {t1:?}, by λORM {:?}, victorialogs {:?}",
                a.len(),
                t2 - t1,
                t.elapsed() - t2
            );
            assert_eq!(a, theirs, "{contains:?} {limit}");
            let keep = |l: &oversight_application::TelemetryLog| {
                (
                    l.time.clone(),
                    l.text.clone(),
                    l.trace_id.clone(),
                    l.severity.clone().unwrap().to_lowercase(),
                )
            };
            assert_eq!(
                b.iter().map(keep).collect::<Vec<_>>(),
                theirs.iter().map(keep).collect::<Vec<_>>(),
                "victorialogs {contains:?} {limit}"
            );
        }
    }
}

/// The same span; its times as decimals of milliseconds.
fn same(a: &Span, b: &Span) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.001;
    let rest = |s: &Span| Span {
        start_ms: 0.0,
        duration_ms: 0.0,
        ..s.clone()
    };
    near(a.start_ms, b.start_ms) && near(a.duration_ms, b.duration_ms) && rest(a) == rest(b)
}

#[test]
#[ignore = "needs the backends"]
fn traces() {
    let mut s = block(&stack("lgtm"), "/observability/traces/tempo");
    s.insert("url".into(), json!("http://127.0.0.1:57200"));
    s.remove("headers");
    // an attribute that is not in `fields` is a syntax error for the old one
    s["fields"]["service.namespace"] = json!("resource.service.namespace");
    let old = oversight_telemetry::TempoFactory
        .traces("t", &s)
        .unwrap()
        .unwrap();
    let tempo = TracesFactory::tempo().traces("t", &s).unwrap().unwrap();
    let mut s = block(&stack("victoria"), "/observability/traces/victoriatraces");
    s.insert("url".into(), json!("http://127.0.0.1:57028"));
    let victoria = TracesFactory::victoriatraces()
        .traces("t", &s)
        .unwrap()
        .unwrap();
    let q = TraceQuery {
        selector: service("api"),
        since_secs: 7 * 86400,
        limit: 200,
        ..TraceQuery::default()
    };
    let mut bad = vec![];
    for (what, q) in [
        ("all", q.clone()),
        (
            "errors",
            TraceQuery {
                errors_only: true,
                ..q.clone()
            },
        ),
        (
            "slow",
            TraceQuery {
                min_duration_ms: Some(100),
                ..q.clone()
            },
        ),
        (
            "operation",
            TraceQuery {
                operation: Some("orders.A".into()),
                ..q.clone()
            },
        ),
        (
            "no health",
            TraceQuery {
                skip_health: true,
                ..q.clone()
            },
        ),
        (
            "together",
            TraceQuery {
                skip_health: true,
                errors_only: true,
                min_duration_ms: Some(20),
                operation: Some("get".into()),
                ..q.clone()
            },
        ),
        (
            "latest",
            TraceQuery {
                limit: 5,
                ..q.clone()
            },
        ),
    ] {
        let t = std::time::Instant::now();
        let mut theirs = old
            .search(&TraceQuery {
                limit: 200,
                ..q.clone()
            })
            .unwrap();
        let t1 = t.elapsed();
        theirs.sort_by(|a, b| b.start_ms.total_cmp(&a.start_ms));
        theirs.truncate(q.limit as usize);
        let a = tempo.search(&q).unwrap();
        let t2 = t.elapsed();
        let b = victoria.search(&q).unwrap();
        println!(
            "{what}: {} traces, tempo {t1:?}, by λORM {:?}, victoriatraces {:?}",
            theirs.len(),
            t2 - t1,
            t.elapsed() - t2
        );
        for (engine, found) in [("tempo", &a), ("victoriatraces", &b)] {
            let short = |t: &oversight_application::TraceSummary| {
                format!(
                    "{} {} {} {:.0} {:.0} {} {}",
                    t.trace_id,
                    t.root_service,
                    t.root_name,
                    t.start_ms,
                    t.duration_ms.floor(),
                    t.spans,
                    t.errors
                )
            };
            let (x, y): (Vec<_>, Vec<_>) = (
                found.iter().map(short).collect(),
                theirs.iter().map(short).collect(),
            );
            if x != y || y.is_empty() {
                bad.push(format!(
                    "{what} {engine}: {} / {}\n  {:?}\n  {:?}",
                    x.len(),
                    y.len(),
                    x.iter().find(|t| !y.contains(t)),
                    y.iter().find(|t| !x.contains(t))
                ));
            }
        }
    }
    for id in tempo.search(&q).unwrap().iter().map(|t| t.trace_id.clone()) {
        let theirs = old.trace(&id).unwrap();
        for (engine, source) in [("tempo", &tempo), ("victoriatraces", &victoria)] {
            let mut found = source.trace(&id).unwrap();
            let mut theirs = theirs.clone();
            found.spans.sort_by(|a, b| a.span_id.cmp(&b.span_id));
            theirs.spans.sort_by(|a, b| a.span_id.cmp(&b.span_id));
            if found.spans.len() != theirs.spans.len() {
                bad.push(format!(
                    "{engine} {id}: {} spans, not {}",
                    found.spans.len(),
                    theirs.spans.len()
                ));
                continue;
            }
            if let Some((a, b)) = found
                .spans
                .iter()
                .zip(&theirs.spans)
                .find(|(a, b)| !same(a, b))
            {
                bad.push(format!("{engine} {id}:\n  {a:?}\n  {b:?}"));
                break;
            }
        }
    }
    println!(
        "missing: {:?} / {:?}",
        tempo.trace(&"f".repeat(32)),
        victoria.trace(&"f".repeat(32))
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn every_preset_is_a_query_of_the_entities() {
    for (name, source, factory) in [
        ("lgtm", "prometheus", MetricsFactory::prometheus()),
        (
            "victoria",
            "victoriametrics",
            MetricsFactory::victoriametrics(),
        ),
    ] {
        let v = stack(name);
        let s = block(&v, &format!("/observability/metrics/{source}"));
        let mut s = s;
        s.insert("url".into(), json!("http://127.0.0.1:1"));
        let source = factory.metrics("m", &s, &model(&v)).unwrap().unwrap();
        assert_eq!(
            (source.presets().len(), source.host_presets().len()),
            (10, 8)
        );
        // no backend: an error of the source, never a panic
        let q = MetricQuery {
            selector: service("api"),
            preset: "cpu".into(),
            host: false,
            range_secs: 60,
            step_secs: 15,
        };
        assert!(source.query(&q).is_err());
        // a native query, an entity that isn't there and a filter without the service don't load, and it says which
        for wrong in [
            "rate(process_cpu_time_seconds_total{ {{matchers}} }[{{window}}])",
            "Nothing.filter(p => {{matchers}}).map(p => { time: p.time, value: p.x })",
            "Up.map(p => { time: p.time, value: p.value })",
        ] {
            let mut s = s.clone();
            s.insert("presets".into(), json!({ "mine": wrong }));
            let e = factory.metrics("m", &s, &model(&v)).unwrap().err().unwrap();
            assert!(e.contains("preset `mine`"), "{e}");
        }
    }
}

#[test]
fn a_source_checks_its_block() {
    let wrong = |s: Value| {
        let s = s.as_object().unwrap().clone();
        LogsFactory::loki().logs("l", &s).unwrap().err().unwrap()
    };
    assert!(wrong(json!({ "url": "loki:3100" })).contains("url"));
    assert!(wrong(json!({ "timeout": "soon" })).contains("timeout"));
}
