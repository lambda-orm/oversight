//! The API of Jaeger in Jaeger 2, Quickwit and GreptimeDB, with what telemetry-lambdaorm/tests/stacks/open.yaml has (fed by
//! `feed.py 57319`): `cargo test -p oversight-telemetry-jaeger -- --ignored`.
#![allow(clippy::unwrap_used)]
use std::collections::BTreeMap;

use oversight_application::{
    AppError, Selector, TelemetryFactory, TraceQuery, TraceSource, TraceSummary,
};
use oversight_telemetry_jaeger::JaegerFactory;
use serde_json::json;

fn source(url: &str) -> Box<dyn TraceSource> {
    let block = json!({ "adapter": "jaeger", "url": url });
    JaegerFactory
        .traces("t", block.as_object().unwrap())
        .unwrap()
        .unwrap()
}

fn query() -> TraceQuery {
    TraceQuery {
        selector: Selector {
            attributes: BTreeMap::from([
                ("service.name".into(), "api".into()),
                ("service.namespace".into(), "shop".into()),
            ]),
        },
        since_secs: 7200,
        limit: 100,
        ..TraceQuery::default()
    }
}

#[test]
#[ignore = "needs telemetry-lambdaorm/tests/stacks/open.yaml, fed"]
fn the_three_say_the_same() {
    let engines = [
        ("jaeger", "http://127.0.0.1:57686"),
        (
            "quickwit",
            "http://127.0.0.1:57728/api/v1/otel-traces-v0_9/jaeger",
        ),
        ("greptimedb", "http://127.0.0.1:57400/v1/jaeger"),
    ];
    let mut said: Vec<Vec<TraceSummary>> = vec![];
    for (name, url) in engines {
        let t = source(url);
        let ids = |q: &TraceQuery| -> Vec<String> {
            let found = t.search(q).unwrap_or_else(|e| panic!("{name}: {e}"));
            found.into_iter().map(|t| t.trace_id).collect()
        };
        let all = t.search(&query()).unwrap_or_else(|e| panic!("{name}: {e}"));
        // of 40, the ones of `api`: whole, with the spans of `db`
        assert_eq!(all.len(), 30, "{name}");
        assert!(all.windows(2).all(|w| w[0].start_ms >= w[1].start_ms));
        assert!(all.iter().all(|t| t.spans >= 5), "{name}: {all:?}");
        assert!(all.iter().any(|t| t.spans == 131), "{name}");
        let few = TraceQuery {
            limit: 3,
            ..query()
        };
        let latest: Vec<String> = all.iter().take(3).map(|t| t.trace_id.clone()).collect();
        assert_eq!(ids(&few), latest, "{name}: the latest ones");

        let one = t.trace(&all[0].trace_id).unwrap().spans;
        assert_eq!(one.len(), all[0].spans as usize, "{name}");
        assert_eq!(
            (one[0].service.as_str(), one[0].kind.as_str()),
            ("api", "server")
        );
        assert_eq!(
            (one[1].service.as_str(), one[1].kind.as_str()),
            ("db", "client")
        );
        assert_eq!(one[1].parent_id.as_ref(), Some(&one[0].span_id));
        assert_eq!(one[0].attributes["http.route"], "/orders");

        let errors = TraceQuery {
            errors_only: true,
            ..query()
        };
        let failed = t.search(&errors).unwrap();
        assert!(
            !failed.is_empty() && failed.iter().all(|t| t.errors > 0),
            "{name}"
        );
        let spans = t.trace(&failed[0].trace_id).unwrap().spans;
        let why = spans.iter().find(|s| s.error).unwrap();
        assert_eq!(why.status_message.as_deref(), Some("boom \"x\""), "{name}");
        let long = TraceQuery {
            min_duration_ms: Some(200),
            ..query()
        };
        let long = t.search(&long).unwrap();
        assert!(
            !long.is_empty() && long.iter().all(|t| t.duration_ms >= 200.0),
            "{name}"
        );
        let named = TraceQuery {
            operation: Some("CART".into()),
            ..query()
        };
        assert!(
            t.search(&named)
                .unwrap()
                .iter()
                .all(|t| t.root_name == "POST /cart")
        );
        let without = TraceQuery {
            skip_health: true,
            ..query()
        };
        assert!(ids(&without).len() < all.len(), "{name}: health");
        let mut other = query();
        other
            .selector
            .attributes
            .insert("service.namespace".into(), "other".into());
        assert!(ids(&other).is_empty(), "{name}: of another namespace");
        assert!(
            matches!(t.trace("abcd"), Err(AppError::NotFound(_))),
            "{name}"
        );
        // `db` is never the root of its traces
        let mut called = query();
        called
            .selector
            .attributes
            .insert("service.name".into(), "db".into());
        let of_db = t.search(&called).unwrap();
        assert_eq!(of_db.len(), 40, "{name}: the traces of who is called");
        assert!(of_db.iter().any(|t| t.root_service == "catalog"), "{name}");
        called.errors_only = true;
        let failed = t.search(&called).unwrap();
        assert!(
            !failed.is_empty() && failed.iter().all(|t| t.errors > 0),
            "{name}"
        );
        said.push(all);
    }
    let brief = |list: &[TraceSummary]| -> Vec<(String, u32, u32, String)> {
        list.iter()
            .map(|t| (t.trace_id.clone(), t.spans, t.errors, t.root_name.clone()))
            .collect()
    };
    assert_eq!(brief(&said[0]), brief(&said[1]));
    assert_eq!(brief(&said[0]), brief(&said[2]));
}

#[test]
fn a_wrong_block_is_told() {
    let build = |block: serde_json::Value| {
        let built = JaegerFactory.traces("t", block.as_object().unwrap());
        built.unwrap().err().unwrap_or_default()
    };
    assert!(build(json!({ "url": "jaeger:16686" })).contains("http://host:port"));
    assert!(build(json!({ "index": "x" })).contains("index"));
    assert!(build(json!({ "timeout": "soon" })).contains("timeout"));
    assert_eq!(build(json!({})), "");
}
