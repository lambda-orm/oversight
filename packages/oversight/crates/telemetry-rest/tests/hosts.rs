//! Netdata and Zabbix, the real ones: `OV_NETDATA` (`http://127.0.0.1:19999`) and `OV_NETDATA_HOST`; `OV_ZABBIX`, `OV_ZABBIX_TOKEN` and
//! `OV_ZABBIX_HOST`: `cargo test -p oversight-telemetry-rest --test hosts -- --ignored`.
#![allow(clippy::unwrap_used, clippy::panic)]
use std::collections::BTreeMap;

use oversight_application::{
    MetricModel, MetricQuery, MetricSource, Selector, Series, TelemetryFactory,
};
use oversight_telemetry_rest::{NetdataFactory, ZabbixFactory};
use serde_json::{Map, Value, json};

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name}"))
}

fn ask(s: &dyn MetricSource, host: bool, name: &str, preset: &str) -> Vec<Series> {
    let key = if host { "host.name" } else { "service.name" };
    let found = s.query(&MetricQuery {
        selector: Selector {
            attributes: BTreeMap::from([(key.into(), name.into())]),
        },
        preset: preset.into(),
        host,
        range_secs: 600,
        step_secs: 15,
    });
    found.unwrap_or_else(|e| panic!("{preset}: {e}"))
}

/// Every preset of a host has something, in its unit.
fn a_host(s: &dyn MetricSource, name: &str, without: &[&str]) {
    for preset in s.host_presets() {
        let found = ask(s, true, name, &preset);
        println!(
            "{preset}: {:?}",
            found
                .iter()
                .map(|s| (&s.labels, s.points.len(), s.points.last()))
                .collect::<Vec<_>>()
        );
        if without.contains(&preset.as_str()) {
            continue;
        }
        assert!(!found.is_empty(), "{preset}");
        let values: Vec<f64> = found
            .iter()
            .flat_map(|s| s.points.iter().map(|p| p.1))
            .collect();
        assert!(values.iter().all(|v| *v >= 0.0), "{preset}: {values:?}");
        if ["cpu", "memoryUsed", "filesystem"].contains(&preset.as_str()) {
            assert!(values.iter().all(|v| *v <= 1.01), "{preset}: {values:?}");
        }
    }
    assert!(ask(s, true, "nobody", "cpu").is_empty());
}

fn block(v: &Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

#[test]
#[ignore = "needs a Netdata"]
fn netdata_answers() {
    let b = block(&json!({ "url": var("OV_NETDATA"), "container": "ov-{service.name}" }));
    let s = NetdataFactory
        .metrics("n", &b, &MetricModel::default())
        .unwrap()
        .unwrap();
    a_host(s.as_ref(), &var("OV_NETDATA_HOST"), &[]);
    // the container of Zabbix's web, `ov-zweb`
    for preset in s.presets() {
        let found = ask(s.as_ref(), false, "zweb", &preset);
        println!(
            "{preset}: {:?}",
            found.iter().map(|s| s.points.last()).collect::<Vec<_>>()
        );
        assert_eq!(found.len(), 1, "{preset}");
    }
    let alerts = NetdataFactory
        .alerts("n", &b)
        .unwrap()
        .unwrap()
        .alerts()
        .unwrap();
    let of = |k: &str, v: &str| {
        alerts
            .iter()
            .find(|a| a.labels.get(k).is_some_and(|l| l == v))
    };
    println!("{:?}", of("service.name", "zweb"));
    assert!(of("service.name", "zweb").is_some_and(|a| a.severity.as_deref() == Some("warning")));
    assert!(of("chart", "system.load").is_some_and(|a| a.severity.as_deref() == Some("critical")));
}

#[test]
#[ignore = "needs a Zabbix"]
fn zabbix_answers() {
    let auth = format!("Bearer {}", var("OV_ZABBIX_TOKEN"));
    let b = block(&json!({ "url": var("OV_ZABBIX"), "headers": { "Authorization": auth } }));
    let s = ZabbixFactory
        .metrics("z", &b, &MetricModel::default())
        .unwrap()
        .unwrap();
    // found by its rules, that run once an hour
    a_host(
        s.as_ref(),
        &var("OV_ZABBIX_HOST"),
        &["filesystem", "network"],
    );
    let alerts = ZabbixFactory
        .alerts("z", &b)
        .unwrap()
        .unwrap()
        .alerts()
        .unwrap();
    println!("{alerts:?}");
    assert!(
        alerts
            .iter()
            .any(|a| a.labels.get("service").is_some_and(|s| s == "orders")
                && a.severity.as_deref() == Some("high")
                && a.since.ends_with('Z'))
    );
    let bad =
        block(&json!({ "url": var("OV_ZABBIX"), "headers": { "Authorization": "Bearer no" } }));
    let e = ZabbixFactory
        .alerts("z", &bad)
        .unwrap()
        .unwrap()
        .alerts()
        .unwrap_err();
    println!("{e}");
}
