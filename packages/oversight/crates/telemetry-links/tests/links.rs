//! The addresses each tool is opened by. The ones here were seen opening in the tool itself, but for OpenObserve and SigNoz, that ask who
//! enters: theirs are as the code of their pages reads them.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use oversight_application::{LinkQuery, Selector, Signal, Store, TelemetryFactory, UiLinks};
use oversight_telemetry_links::UiFactory;
use serde_json::{Value, json};

fn ui(factory: &UiFactory, block: Value) -> Box<dyn UiLinks> {
    let block = block.as_object().unwrap().clone();
    factory.ui("ui", &block).unwrap().unwrap()
}

fn store(adapter: &str, fields: &[(&str, &str)]) -> Store {
    let fields = fields.iter().map(|(k, v)| ((*k).into(), (*v).into()));
    Store {
        adapter: adapter.into(),
        fields: fields.collect(),
        table: None,
    }
}

fn link(
    ui: &dyn UiLinks,
    signal: Signal,
    store: &Store,
    attributes: &[(&str, &str)],
) -> Option<String> {
    let all = attributes.iter().map(|(k, v)| ((*k).into(), (*v).into()));
    let selector = Selector {
        attributes: all.collect::<BTreeMap<_, _>>(),
    };
    ui.service(&LinkQuery {
        signal,
        store,
        selector: &selector,
        since_secs: 3600,
    })
    .map(|url| decoded(&url))
}

/// As a person reads it.
fn decoded(url: &str) -> String {
    let bytes = url.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(u8::from_str_radix(&url[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

const API: &[(&str, &str)] = &[("service.name", "api")];

#[test]
fn grafana_explores_the_source_of_each_store() {
    let sources = json!({ "prometheus": "p1", "loki": "l1", "tempo": "t1", "influxdb": "i1" });
    let g = ui(
        &UiFactory::grafana(),
        json!({ "url": "https://g.example/", "datasources": sources }),
    );
    assert_eq!(g.title(), "Grafana");
    let shop = &[("service.name", "a\"b"), ("service.namespace", "shop")];
    let url = link(&*g, Signal::Metrics, &store("victoriametrics", &[]), shop).unwrap();
    let (start, panes) = url.split_once("&panes=").unwrap();
    assert_eq!(start, "https://g.example/explore?schemaVersion=1&orgId=1");
    let pane = serde_json::from_str::<Value>(panes).unwrap()["oversight"].clone();
    assert_eq!(
        (&pane["datasource"], &pane["range"]["from"]),
        (&json!("p1"), &json!("now-1h"))
    );
    assert_eq!(
        pane["queries"][0]["expr"],
        r#"{service_name="a\"b",service_namespace="shop"}"#
    );
    let asks = |signal, adapter: &str, text: &str| {
        let url = link(&*g, signal, &store(adapter, &[]), API).unwrap();
        assert!(url.contains(text), "{url}");
    };
    asks(Signal::Logs, "loki", r#"{service_name=\"api\"}"#);
    asks(
        Signal::Traces,
        "tempo",
        r#"{resource.service.name=\"api\"}"#,
    );
    asks(
        Signal::Logs,
        "influxdb",
        r#"FROM \"logs\" WHERE \"service.name\" = 'api'"#,
    );
    asks(Signal::Traces, "influxdb", r#"FROM \"spans\" WHERE"#);
    // no uid of that type, or no source of Grafana that reads it
    assert_eq!(
        link(&*g, Signal::Logs, &store("victorialogs", &[]), API),
        None
    );
    assert_eq!(link(&*g, Signal::Logs, &store("quickwit", &[]), API), None);
    assert!(
        g.trace(&store("tempo", &[]), "abc1")
            .unwrap()
            .contains("abc1")
    );
}

#[test]
fn the_pages_of_victoria_are_three() {
    let block = json!({ "url": "http://m/vmui", "logs": "http://l/select/vmui", "traces": "http://t/select/vmui" });
    let v = ui(&UiFactory::vmui(), block);
    let at = |signal, adapter: &str, fields: &[(&str, &str)]| {
        link(&*v, signal, &store(adapter, fields), API).unwrap()
    };
    assert_eq!(
        at(Signal::Metrics, "victoriametrics", &[]),
        r#"http://m/vmui/#/?g0.expr={service_name="api"}&g0.range_input=1h&g0.tab=0"#
    );
    assert_eq!(
        at(Signal::Logs, "victorialogs", &[("service.name", "app")]),
        r#"http://l/select/vmui/#/?query="app":="api"&g0.relative_time=last_1_hour"#
    );
    assert_eq!(
        at(
            Signal::Traces,
            "victoriatraces",
            &[("service.name", "resource.service.name")]
        ),
        r#"http://t/select/vmui/#/?logsql_query="resource_attr:service.name":="api"&g0.relative_time=last_1_hour"#
    );
    assert_eq!(
        v.trace(&store("victoriatraces", &[]), "abc1").unwrap(),
        "http://t/select/vmui/#/trace?trace_id=abc1"
    );
    // without the page of a signal, there is no link to it
    let alone = ui(
        &UiFactory::vmui(),
        json!({ "url": "http://m/vmui", "logs": "" }),
    );
    assert_eq!(
        link(&*alone, Signal::Logs, &store("victorialogs", &[]), API),
        None
    );
}

#[test]
fn discover_of_kibana_and_of_opensearch() {
    let k = ui(
        &UiFactory::kibana(),
        json!({ "url": "http://k", "dataViews": { "logs": "v1", "traces": "" } }),
    );
    let es = store("elasticsearch", &[("trace.id", "TraceId")]);
    assert_eq!(
        link(&*k, Signal::Logs, &es, &[("service.name", "it's")]).unwrap(),
        "http://k/app/discover#/?_g=(time:(from:now-1h,to:now))&_a=(dataSource:(dataViewId:'v1',type:dataView),query:(language:kuery,query:'Resource.service.name:\"it!'s\"'))"
    );
    assert!(
        link(&*k, Signal::Traces, &es, API)
            .unwrap()
            .contains("&_a=(query:")
    );
    assert!(
        link(&*k, Signal::Metrics, &es, API)
            .unwrap()
            .contains("'service.name:\"api\"'")
    );
    assert!(decoded(&k.trace(&es, "abc1").unwrap()).contains("'TraceId:\"abc1\"'"));
    let o = ui(
        &UiFactory::opensearch_dashboards(),
        json!({ "url": "http://o", "dataViews": { "logs": "v1" } }),
    );
    assert_eq!(
        link(&*o, Signal::Logs, &store("opensearch", &[]), API).unwrap(),
        "http://o/app/data-explorer/discover#?_g=(time:(from:now-1h,to:now))&_a=(discover:(columns:!(_source),sort:!()),metadata:(indexPattern:'v1',view:discover))&_q=(query:(language:kuery,query:'resource.service.name:\"api\"'))"
    );
    // its metrics are in Prometheus: it doesn't have them
    assert_eq!(
        link(&*o, Signal::Metrics, &store("prometheus", &[]), API),
        None
    );
}

#[test]
fn jaeger_openobserve_and_signoz() {
    let j = ui(&UiFactory::jaeger(), json!({ "url": "http://j" }));
    let traces = store("jaeger", &[]);
    assert_eq!(
        link(&*j, Signal::Traces, &traces, API).unwrap(),
        "http://j/search?service=api&lookback=1h&limit=20"
    );
    assert_eq!(link(&*j, Signal::Logs, &traces, API), None);
    assert_eq!(j.trace(&traces, "abc1").unwrap(), "http://j/trace/abc1");
    let o = ui(&UiFactory::openobserve(), json!({ "url": "http://o" }));
    // service_name='api'
    assert_eq!(
        link(&*o, Signal::Logs, &store("openobserve", &[]), API).unwrap(),
        "http://o/web/logs?org_identifier=default&stream_type=logs&stream=default&period=1h&sql_mode=false&query=c2VydmljZV9uYW1lPSdhcGkn"
    );
    let s = ui(&UiFactory::signoz(), json!({ "url": "http://s" }));
    assert_eq!(
        link(
            &*s,
            Signal::Metrics,
            &store("prometheus", &[]),
            &[("service.name", "a b")]
        )
        .unwrap(),
        "http://s/services/a b?relativeTime=1h"
    );
    let url = link(&*s, Signal::Traces, &store("signoz", &[]), API).unwrap();
    let query = url
        .strip_prefix("http://s/traces-explorer?compositeQuery=")
        .and_then(|u| u.strip_suffix("&relativeTime=1h"))
        .unwrap();
    let query: Value = serde_json::from_str(&decoded(query)).unwrap();
    let asked = &query["builder"]["queryData"][0];
    assert_eq!(
        (&asked["dataSource"], &asked["filter"]["expression"]),
        (&json!("traces"), &json!("service.name = 'api'"))
    );
}

#[test]
fn any_other_tool_by_its_template() {
    let block = json!({ "title": "Perses", "logs": "http://p/x?q={{service.name}}&s={{range}}", "metrics": "http://p/{{host.name}}", "trace": "http://p/t/{{traceId}}" });
    let w = ui(&UiFactory::web(), block);
    assert_eq!(w.title(), "Perses");
    let any = store("loki", &[]);
    assert_eq!(
        link(&*w, Signal::Logs, &any, &[("service.name", "a&b")]).unwrap(),
        "http://p/x?q=a&b&s=1h"
    );
    assert_eq!(
        link(&*w, Signal::Metrics, &any, API),
        None,
        "it has no host.name"
    );
    assert_eq!(link(&*w, Signal::Traces, &any, API), None);
    assert_eq!(w.trace(&any, "abc1").unwrap(), "http://p/t/abc1");
}

#[test]
fn only_an_address_of_the_web() {
    let wrong = |factory: UiFactory, block: Value| {
        let block = block.as_object().unwrap().clone();
        assert!(factory.ui("ui", &block).unwrap().is_err(), "{block:?}");
    };
    wrong(
        UiFactory::grafana(),
        json!({ "url": "javascript:alert(1)" }),
    );
    wrong(UiFactory::grafana(), json!({}));
    wrong(
        UiFactory::vmui(),
        json!({ "url": "http://m", "logs": "l:9428" }),
    );
    wrong(
        UiFactory::web(),
        json!({ "logs": "javascript:{{service.name}}" }),
    );
    wrong(UiFactory::web(), json!({ "title": "x" }));
}
