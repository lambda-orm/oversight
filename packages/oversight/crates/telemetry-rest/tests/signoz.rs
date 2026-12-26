//! SigNoz, the real one: `tests/stacks/signoz.yaml`, fed by `telemetry-lambdaorm/tests/stacks/feed.py 57518`:
//! `cargo test -p oversight-telemetry-rest --test signoz -- --ignored`.
#![allow(clippy::unwrap_used)]
use std::collections::BTreeMap;

use oversight_application::{AppError, LogQuery, Selector, TelemetryFactory, TraceQuery};
use oversight_telemetry_rest::SignozFactory;
use serde_json::json;

fn selector(service: &str) -> Selector {
    Selector {
        attributes: BTreeMap::from([
            ("service.name".into(), service.into()),
            ("service.namespace".into(), "shop".into()),
        ]),
    }
}

#[test]
#[ignore = "needs tests/stacks/signoz.yaml, fed"]
fn signoz_answers() {
    let block = json!({ "adapter": "signoz", "url": "http://127.0.0.1:57880" });
    let block = block.as_object().unwrap();
    let logs = SignozFactory.logs("s", block).unwrap().unwrap();
    let of = |contains: Option<&str>, limit| {
        logs.logs(&LogQuery {
            selector: selector("api"),
            since_secs: 7200,
            limit,
            contains: contains.map(str::to_owned),
        })
        .unwrap()
    };
    let all = of(None, 1000);
    assert_eq!(all.len(), 300);
    assert!(all.windows(2).all(|w| w[0].time <= w[1].time));
    assert!(all[1].trace_id.is_some() && all[0].labels["service.name"] == "api");
    // the latest ones
    assert!(of(None, 5)[4].text.ends_with("#299"));
    for (text, n) in [
        ("timeout (5s)", 38),
        ("say \"hi\" \\ there", 38),
        ("a.b+c [x]", 38),
        ("100%", 37),
        ("10_", 0),
        ("' OR 1 = 1", 0),
    ] {
        assert_eq!(of(Some(text), 1000).len(), n, "{text}");
    }

    let traces = SignozFactory.traces("s", block).unwrap().unwrap();
    let query = |service: &str| TraceQuery {
        selector: selector(service),
        since_secs: 7200,
        limit: 100,
        ..TraceQuery::default()
    };
    let found = traces.search(&query("api")).unwrap();
    assert_eq!(found.len(), 30);
    assert!(found.windows(2).all(|w| w[0].start_ms >= w[1].start_ms));
    assert!(found.iter().all(|t| t.spans >= 5) && found.iter().any(|t| t.spans == 131));
    assert!(
        traces.search(&query("db")).unwrap().len() >= 35,
        "one that is called"
    );
    let errors = traces
        .search(&TraceQuery {
            errors_only: true,
            ..query("api")
        })
        .unwrap();
    assert!(!errors.is_empty() && errors.iter().all(|t| t.errors > 0));
    let filtered = traces
        .search(&TraceQuery {
            operation: Some("orders.A".into()),
            min_duration_ms: Some(100),
            skip_health: true,
            ..query("api")
        })
        .unwrap();
    assert!(!filtered.is_empty());
    assert!(
        filtered
            .iter()
            .all(|t| t.root_name == "GET /orders.a" && t.duration_ms >= 100.0)
    );
    let whole = traces.trace(&errors[0].trace_id).unwrap();
    assert_eq!(whole.spans.len(), errors[0].spans as usize);
    assert!(
        whole
            .spans
            .iter()
            .any(|s| s.error && s.status_message.as_deref() == Some("boom \"x\""))
    );
    assert!(
        whole
            .spans
            .iter()
            .any(|s| s.service == "db" && s.kind == "client")
    );
    assert!(matches!(traces.trace("abc"), Err(AppError::NotFound(_))));

    let alerts = SignozFactory.alerts("s", block).unwrap().unwrap();
    // a rule made by hand: `up` by `service.name`, always
    let alerts = alerts.alerts().unwrap();
    println!("{alerts:?}");
    let of_api = alerts
        .iter()
        .find(|a| a.labels.get("service.name").is_some_and(|s| s == "api"));
    assert!(of_api.is_some_and(|a| a.severity.as_deref() == Some("critical")));
}
