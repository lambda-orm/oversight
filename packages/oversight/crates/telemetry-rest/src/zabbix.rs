//! Zabbix (docs/OVERSIGHT.md §7.3): the metrics of its hosts and the problems it has, by its JSON-RPC API, with a token
//! (`headers: { Authorization: "Bearer …" }`).
//!
//! A host is found by its name in Zabbix, the technical or the visible one. Its items are the ones of Zabbix's templates for the agent. It knows of
//! hosts, not of services: of these it has only the alerts whose trigger has the tag `service.name` or `service`.
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use oversight_application::{
    AlertSource, AppError, AppResult, Fired, MetricModel, MetricQuery, MetricSource, Series,
    TelemetryFactory,
};
use serde_json::{Map, Value, json};

use crate::rest::{Rest, rfc3339};

/// Older than this, by the hour, as the trends keep it: the history may be gone, and it is a lot.
const HISTORY_SECS: u64 = 24 * 3600;
/// How long the last value of an item is good for another one that came later.
const HELD_SECS: u64 = 2 * 3600;
const MAX_VALUES: u32 = 200_000;
const MAX_ALERTS: u32 = 1000;

pub struct ZabbixFactory;

impl TelemetryFactory for ZabbixFactory {
    fn adapter(&self) -> &'static str {
        "zabbix"
    }

    fn metrics(
        &self,
        name: &str,
        s: &Map<String, Value>,
        _model: &MetricModel,
    ) -> Option<Result<Box<dyn MetricSource>, String>> {
        Some(from(name, s).map(|z| Box::new(z) as Box<dyn MetricSource>))
    }

    fn alerts(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn AlertSource>, String>> {
        Some(from(name, s).map(|z| Box::new(z) as Box<dyn AlertSource>))
    }
}

fn from(name: &str, s: &Map<String, Value>) -> Result<Zabbix, String> {
    Rest::from(name, s, "http://zabbix-web:8080", &[]).map(Zabbix)
}

struct Zabbix(Rest);

impl Zabbix {
    fn call(&self, method: &str, params: &Value) -> AppResult<Vec<Value>> {
        let body = json!({ "jsonrpc": "2.0", "method": method, "params": params, "id": 1 });
        let answer = self.0.json(self.0.post(
            "/api_jsonrpc.php",
            "application/json-rpc",
            &body,
        )?)?;
        if let Some(e) = answer.get("error") {
            let said = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default();
            return Err(self
                .0
                .failed(&format!("{method}: {} {}", said("message"), said("data"))));
        }
        match answer.get("result") {
            Some(Value::Array(list)) => Ok(list.clone()),
            _ => Err(self.0.failed("it isn't the API of Zabbix")),
        }
    }

    /// The values of some items of a type, each by its time.
    fn values(
        &self,
        method: &str,
        kind: Option<u8>,
        items: &[&str],
        (from, until): (u64, u64),
    ) -> AppResult<Vec<(String, u64, f64)>> {
        if items.is_empty() || from >= until {
            return Ok(vec![]);
        }
        let value = if kind.is_some() { "value" } else { "value_avg" };
        let mut params = json!({
            "output": ["itemid", "clock", value], "itemids": items, "time_from": from, "time_till": until, "limit": MAX_VALUES
        });
        if let Some(kind) = kind {
            params["history"] = kind.into();
            // if there are too many, the latest
            params["sortfield"] = "clock".into();
            params["sortorder"] = "DESC".into();
        }
        let list = self.call(method, &params)?;
        Ok(list
            .iter()
            .filter_map(|v| {
                Some((
                    text(v, "itemid")?.to_owned(),
                    number(v, "clock")?,
                    text(v, value)?.parse().ok()?,
                ))
            })
            .collect())
    }
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn number(v: &Value, key: &str) -> Option<u64> {
    text(v, key)?.parse().ok()
}

const PRESETS: [&str; 7] = [
    "cpu",
    "load",
    "memory",
    "memoryUsed",
    "swap",
    "filesystem",
    "network",
];

/// The parameters of a key: `net.if.in["eth0",bytes]` → `net.if.in`, [`eth0`, `bytes`].
fn key(text: &str) -> (&str, Vec<&str>) {
    let Some((name, rest)) = text.split_once('[') else {
        return (text, vec![]);
    };
    let rest = rest.strip_suffix(']').unwrap_or(rest);
    (
        name,
        rest.split(',')
            .map(|p| p.trim().trim_matches('"'))
            .collect(),
    )
}

/// What an item is to a preset: the series it goes to (the label and its value), how much it counts there (negative, it is taken away), and what it is
/// multiplied by.
struct Part {
    label: Option<(&'static str, String)>,
    factor: f64,
}

fn part(label: Option<(&'static str, &str)>, factor: f64) -> Part {
    Part {
        label: label.map(|(k, v)| (k, v.to_owned())),
        factor,
    }
}

const PERCENT: f64 = 0.01;

/// The interfaces of the containers and of the machine with itself aren't its network.
fn real(interface: &str) -> bool {
    interface != "lo"
        && !["veth", "br-", "docker"]
            .iter()
            .any(|p| interface.starts_with(p))
}

fn parts(preset: &str, item: &str, units: &str) -> Vec<Part> {
    let (name, p) = key(item);
    let at = |i: usize| p.get(i).copied().unwrap_or_default();
    let state = |s| Some(("state", s));
    match (preset, name) {
        ("cpu", "system.cpu.util") if p.is_empty() => vec![part(None, PERCENT)],
        ("load", "system.cpu.load") if at(0) != "percpu" => match at(1) {
            "" | "avg1" => vec![part(Some(("window", "1m")), 1.0)],
            "avg5" => vec![part(Some(("window", "5m")), 1.0)],
            "avg15" => vec![part(Some(("window", "15m")), 1.0)],
            _ => vec![],
        },
        ("memory", "vm.memory.size") => match at(0) {
            "" | "total" => vec![part(state("used"), 1.0)],
            "available" => vec![part(state("used"), -1.0), part(state("free"), 1.0)],
            _ => vec![],
        },
        ("memoryUsed", "vm.memory.util") => vec![part(None, PERCENT)],
        ("swap", "system.swap.size") => match at(1) {
            "total" => vec![part(state("used"), 1.0)],
            "" | "free" => vec![part(state("used"), -1.0), part(state("free"), 1.0)],
            _ => vec![],
        },
        ("filesystem", "vfs.fs.size" | "vfs.fs.dependent.size") if at(1) == "pused" => {
            vec![part(Some(("mountpoint", at(0))), PERCENT)]
        }
        ("network", "net.if.in" | "net.if.out") if real(at(0)) && matches!(at(1), "" | "bytes") => {
            let direction = if name == "net.if.in" {
                "receive"
            } else {
                "transmit"
            };
            let factor = if units == "bps" { 0.125 } else { 1.0 };
            vec![part(Some(("direction", direction)), factor)]
        }
        _ => vec![],
    }
}

/// An item of a series, and its value in each step.
struct Counted {
    factor: f64,
    values: BTreeMap<u64, f64>,
}

/// The items of a series, added up in each step where one of them has a value: the ones that came before count with the last they had. None of
/// them may be missing: half of a sum isn't it.
fn added(items: &[Counted]) -> Vec<(f64, f64)> {
    let steps: BTreeSet<u64> = items
        .iter()
        .flat_map(|i| i.values.keys().copied())
        .collect();
    steps
        .into_iter()
        .filter_map(|t| {
            let sum = items
                .iter()
                .map(|i| {
                    let (_, v) = i
                        .values
                        .range(t.saturating_sub(HELD_SECS)..=t)
                        .next_back()?;
                    Some(v * i.factor)
                })
                .sum::<Option<f64>>()?;
            #[allow(clippy::cast_precision_loss)]
            Some((t as f64, sum))
        })
        .collect()
}

/// The average of each step.
fn stepped(values: &[(u64, f64)], step: u64) -> BTreeMap<u64, f64> {
    let mut sums: BTreeMap<u64, (f64, f64)> = BTreeMap::new();
    for (t, v) in values {
        let s = sums.entry(t / step * step).or_default();
        *s = (s.0 + v, s.1 + 1.0);
    }
    sums.into_iter().map(|(t, (s, n))| (t, s / n)).collect()
}

impl MetricSource for Zabbix {
    fn presets(&self) -> Vec<String> {
        vec![]
    }

    fn host_presets(&self) -> Vec<String> {
        PRESETS.iter().map(|p| (*p).to_owned()).collect()
    }

    fn query(&self, q: &MetricQuery) -> AppResult<Vec<Series>> {
        if !q.host || !PRESETS.contains(&q.preset.as_str()) {
            return Err(AppError::NotFound(format!("preset `{}`", q.preset)));
        }
        let name = q.selector.attributes.get("host.name");
        let hosts = self.call(
            "host.get",
            &json!({ "output": ["hostid"], "filter": { "host": [name], "name": [name] }, "searchByAny": true }),
        )?;
        let Some(host) = hosts.first().and_then(|h| text(h, "hostid")) else {
            return Ok(vec![]);
        };
        let items = self.call(
            "item.get",
            &json!({ "output": ["itemid", "key_", "units", "value_type"], "hostids": [host], "monitored": true }),
        )?;
        let mut wanted: Vec<(&str, u64, Vec<Part>)> = vec![];
        for item in &items {
            let (Some(id), Some(name)) = (text(item, "itemid"), text(item, "key_")) else {
                continue;
            };
            let kind = number(item, "value_type").unwrap_or(4);
            let parts = parts(&q.preset, name, text(item, "units").unwrap_or_default());
            // 0 and 3 are the numbers
            if !parts.is_empty() && matches!(kind, 0 | 3) {
                wanted.push((id, kind, parts));
            }
        }
        let until = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let from = until.saturating_sub(q.range_secs);
        let recent = from.max(until.saturating_sub(HISTORY_SECS));
        let ids = |of: Option<u64>| -> Vec<&str> {
            let some = wanted.iter().filter(|(_, k, _)| of.is_none_or(|o| o == *k));
            some.map(|(id, _, _)| *id).collect()
        };
        let mut found = self.values("trend.get", None, &ids(None), (from, recent))?;
        for kind in [0u8, 3] {
            let ids = ids(Some(kind.into()));
            found.extend(self.values("history.get", Some(kind), &ids, (recent, until))?);
        }
        let mut values: BTreeMap<String, Vec<(u64, f64)>> = BTreeMap::new();
        for (id, t, v) in found {
            values.entry(id).or_default().push((t, v));
        }
        let mut series: BTreeMap<BTreeMap<String, String>, Vec<Counted>> = BTreeMap::new();
        for (id, _, parts) in wanted {
            // an item that never had a value isn't measured here
            let Some(own) = values.get(id) else { continue };
            for p in parts {
                let labels = p.label.into_iter().map(|(k, v)| (k.to_owned(), v));
                series.entry(labels.collect()).or_default().push(Counted {
                    factor: p.factor,
                    values: stepped(own, q.step_secs.max(1)),
                });
            }
        }
        Ok(series
            .into_iter()
            .map(|(labels, items)| Series {
                labels,
                points: added(&items),
            })
            .filter(|s| !s.points.is_empty())
            .collect())
    }
}

impl AlertSource for Zabbix {
    fn alerts(&self) -> AppResult<Vec<Fired>> {
        let triggers = self.call(
            "trigger.get",
            &json!({
                "output": ["triggerid", "description", "priority", "lastchange", "url"],
                "selectHosts": ["host", "name"], "selectTags": "extend", "selectLastEvent": ["eventid", "name", "severity"],
                "filter": { "value": 1 }, "monitored": true, "skipDependent": true, "expandDescription": true,
                "sortfield": "lastchange", "sortorder": "DESC", "limit": MAX_ALERTS
            }),
        )?;
        if triggers.is_empty() {
            return Ok(vec![]);
        }
        let events: Vec<&str> = triggers
            .iter()
            .filter_map(|t| text(t.get("lastEvent")?, "eventid"))
            .collect();
        // the ones of a host in maintenance, or that somebody suppressed
        let quiet = self.call(
            "problem.get",
            &json!({ "output": ["eventid"], "eventids": events, "suppressed": true }),
        )?;
        let quiet: BTreeSet<&str> = quiet.iter().filter_map(|p| text(p, "eventid")).collect();
        Ok(triggers.iter().map(|t| fired(t, &quiet)).collect())
    }
}

fn fired(t: &Value, quiet: &BTreeSet<&str>) -> Fired {
    let event = t.get("lastEvent");
    let of_event = |key: &str| event.and_then(|e| text(e, key));
    let mut labels: BTreeMap<String, String> = t
        .get("tags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|tag| Some((text(tag, "tag")?.to_owned(), text(tag, "value")?.to_owned())))
        .collect();
    let host = t.pointer("/hosts/0").and_then(|h| text(h, "host"));
    if let Some(host) = host {
        labels.insert("host.name".to_owned(), host.to_owned());
    }
    let priority = of_event("severity").or_else(|| text(t, "priority"));
    let id = of_event("eventid").or_else(|| text(t, "triggerid"));
    let name = text(t, "description").unwrap_or_default();
    let since = number(t, "lastchange").and_then(|s| i64::try_from(s).ok());
    Fired {
        id: id.unwrap_or_default().to_owned(),
        name: name.to_owned(),
        severity: priority
            .and_then(|p| match p {
                "1" => Some("information"),
                "2" => Some("warning"),
                "3" => Some("average"),
                "4" => Some("high"),
                "5" => Some("disaster"),
                _ => None,
            })
            .map(str::to_owned),
        silenced: of_event("eventid").is_some_and(|e| quiet.contains(e)),
        since: rfc3339(since.unwrap_or_default()),
        summary: of_event("name")
            .filter(|n| !n.is_empty() && *n != name)
            .map(str::to_owned),
        url: text(t, "url")
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            .map(str::to_owned),
        labels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_of_a_sum_is_not_it() {
        let item = |factor: f64, values: &[(u64, f64)]| Counted {
            factor,
            values: stepped(values, 60),
        };
        // the total less the free: the free comes a step later, and the last total is good for it
        let used = added(&[
            item(1.0, &[(0, 10.0), (120, 10.0)]),
            item(-1.0, &[(70, 4.0), (75, 6.0)]),
        ]);
        assert_eq!(used, [(60.0, 5.0), (120.0, 5.0)]);
    }

    #[test]
    fn the_items_of_each_preset() {
        let of = |preset, item, units| {
            let found = parts(preset, item, units);
            found.first().map(|p| (p.label.clone(), p.factor))
        };
        assert_eq!(of("cpu", "system.cpu.util", "%"), Some((None, 0.01)));
        assert_eq!(of("cpu", "system.cpu.util[,user]", "%"), None);
        assert_eq!(
            of("network", "net.if.in[\"eth0\"]", "bps"),
            Some((Some(("direction", "receive".into())), 0.125))
        );
        assert_eq!(of("network", "net.if.in[\"eth0\",errors]", ""), None);
        assert_eq!(of("network", "net.if.out[\"veth1\"]", "bps"), None);
        assert_eq!(
            of("filesystem", "vfs.fs.dependent.size[/var,pused]", "%"),
            Some((Some(("mountpoint", "/var".into())), 0.01))
        );
    }
}
