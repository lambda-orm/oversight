//! Netdata (docs/OVERSIGHT.md §7.3): the metrics of the hosts and of their containers, and the alerts, by its API v2. One of a host, or a
//! parent with the ones of many: a host is a node of it.
//!
//! It has no language, and its charts are always called the same: the presets are here, not in a mapping. A service is found by the
//! name of its container, `container` (`{service.name}` if it isn't said; `*` is anything).
use std::collections::BTreeMap;

use oversight_application::{
    AlertSource, AppError, AppResult, Fired, MetricModel, MetricQuery, MetricSource, Selector,
    Series, TelemetryFactory,
};
use serde_json::{Map, Value};

use crate::rest::{Rest, rfc3339};

const URL: &str = "http://netdata:19999";

pub struct NetdataFactory;

impl TelemetryFactory for NetdataFactory {
    fn adapter(&self) -> &'static str {
        "netdata"
    }

    fn metrics(
        &self,
        name: &str,
        s: &Map<String, Value>,
        _model: &MetricModel,
    ) -> Option<Result<Box<dyn MetricSource>, String>> {
        Some(Netdata::from(name, s).map(|n| Box::new(n) as Box<dyn MetricSource>))
    }

    fn alerts(
        &self,
        name: &str,
        s: &Map<String, Value>,
    ) -> Option<Result<Box<dyn AlertSource>, String>> {
        Some(Netdata::from(name, s).map(|n| Box::new(n) as Box<dyn AlertSource>))
    }
}

struct Netdata {
    rest: Rest,
    container: Named,
}

impl Netdata {
    fn from(name: &str, s: &Map<String, Value>) -> Result<Self, String> {
        let rest = Rest::from(name, s, URL, &["container"])?;
        let container = match s.get("container") {
            None => "{service.name}",
            Some(v) => v.as_str().ok_or("container: a text")?,
        };
        Ok(Self {
            rest,
            container: Named::from(container)?,
        })
    }
}

/// How the container of a service is called: `shop-{service.name}-*`.
struct Named {
    before: String,
    after: String,
}

const NAME: &str = "{service.name}";

impl Named {
    fn from(text: &str) -> Result<Self, String> {
        let (before, after) = text
            .split_once(NAME)
            .filter(|(b, a)| [b, a].iter().all(|t| plain(&t.replacen('*', "", 1))))
            .ok_or_else(|| {
                format!("container `{text}`: `{NAME}`, with what goes before and after")
            })?;
        Ok(Self {
            before: before.to_owned(),
            after: after.to_owned(),
        })
    }

    fn of(&self, service: &str) -> String {
        format!("{}{service}{}", self.before, self.after)
    }

    /// The service whose container is this one.
    fn service<'a>(&self, container: &'a str) -> Option<&'a str> {
        let rest = match self.before.split_once('*') {
            None => container.strip_prefix(self.before.as_str())?,
            Some((b, a)) => {
                let rest = container.strip_prefix(b)?;
                &rest[rest.find(a)? + a.len()..]
            }
        };
        let service = match self.after.split_once('*') {
            None => rest.strip_suffix(self.after.as_str())?,
            Some((b, a)) => {
                let rest = rest.strip_suffix(a)?;
                &rest[..rest.rfind(b)?]
            }
        };
        Some(service).filter(|s| !s.is_empty())
    }
}

/// Nothing that Netdata would read as a pattern or as a list.
fn plain(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_alphanumeric() || "-_./".contains(c))
}

/// What is done with the dimensions of a chart.
#[derive(Clone, Copy)]
enum Told {
    /// One series, all of them together.
    Sum,
    /// How much of all of them is this one.
    Part(&'static str),
    /// A series for each of these: the label that says which, and what oversight calls each one.
    Each(&'static str, &'static [(&'static str, &'static str)]),
}

struct Preset {
    name: &'static str,
    contexts: &'static str,
    /// Only these dimensions; empty, all.
    dimensions: &'static str,
    /// Apart by this label of the chart, and what oversight calls it.
    by: Option<(&'static str, &'static str)>,
    told: Told,
    /// From its unit to the one of oversight.
    scale: f64,
}

const MIB: f64 = 1_048_576.0;
const KIB: f64 = 1024.0;
const KILOBIT: f64 = 125.0;

const HOST: [Preset; 8] = [
    host("cpu", "system.cpu", Told::Sum, 0.01),
    host(
        "load",
        "system.load",
        Told::Each(
            "window",
            &[("load1", "1m"), ("load5", "5m"), ("load15", "15m")],
        ),
        1.0,
    ),
    host(
        "memory",
        "system.ram",
        Told::Each(
            "state",
            &[
                ("used", "used"),
                ("cached", "cached"),
                ("buffers", "buffered"),
                ("free", "free"),
            ],
        ),
        MIB,
    ),
    host("memoryUsed", "system.ram", Told::Part("used"), 1.0),
    host(
        "swap",
        "mem.swap",
        Told::Each("state", &[("used", "used"), ("free", "free")]),
        MIB,
    ),
    host(
        "diskIo",
        "system.io",
        Told::Each("direction", &[("reads", "read"), ("writes", "write")]),
        KIB,
    ),
    Preset {
        name: "filesystem",
        contexts: "disk.space",
        dimensions: "used|avail",
        by: Some(("mount_point", "mountpoint")),
        told: Told::Part("used"),
        scale: 1.0,
    },
    host(
        "network",
        "system.net",
        Told::Each(
            "direction",
            &[("received", "receive"), ("sent", "transmit")],
        ),
        KILOBIT,
    ),
];

const CONTAINER: [Preset; 4] = [
    // 100% is a core
    host("containerCpu", "cgroup.cpu", Told::Sum, 0.01),
    Preset {
        name: "containerMemory",
        contexts: "cgroup.mem_usage",
        dimensions: "ram",
        by: None,
        told: Told::Sum,
        scale: MIB,
    },
    host("containerNetwork", "cgroup.net_net", Told::Sum, KILOBIT),
    host("containerDiskIo", "cgroup.io", Told::Sum, KIB),
];

const fn host(name: &'static str, contexts: &'static str, told: Told, scale: f64) -> Preset {
    Preset {
        name,
        contexts,
        dimensions: "",
        by: None,
        told,
        scale,
    }
}

impl MetricSource for Netdata {
    fn presets(&self) -> Vec<String> {
        CONTAINER.iter().map(|p| p.name.to_owned()).collect()
    }

    fn host_presets(&self) -> Vec<String> {
        HOST.iter().map(|p| p.name.to_owned()).collect()
    }

    fn query(&self, q: &MetricQuery) -> AppResult<Vec<Series>> {
        let presets: &[Preset] = if q.host { &HOST } else { &CONTAINER };
        let p = presets
            .iter()
            .find(|p| p.name == q.preset)
            .ok_or_else(|| AppError::NotFound(format!("preset `{}`", q.preset)))?;
        let points = (q.range_secs / q.step_secs.max(1)).max(1);
        let mut query = vec![
            ("contexts", p.contexts.to_owned()),
            ("after", format!("-{}", q.range_secs)),
            ("points", points.to_string()),
            ("time_group", "average".to_owned()),
            ("aggregation", "sum".to_owned()),
            ("format", "json2".to_owned()),
            ("options", "unix,seconds,minify".to_owned()),
        ];
        match p.by {
            Some((label, _)) => query.extend([
                ("group_by", "label,dimension".to_owned()),
                ("group_by_label", label.to_owned()),
            ]),
            None => query.push(("group_by", "dimension".to_owned())),
        }
        if !p.dimensions.is_empty() {
            query.push(("dimensions", p.dimensions.to_owned()));
        }
        query.push(self.found(&q.selector, q.host)?);
        let answer = self.rest.json(self.rest.get("/api/v2/data", &query)?)?;
        series(p, &answer).ok_or_else(|| self.rest.failed("it isn't the API v2 of Netdata"))
    }
}

impl Netdata {
    /// Whose metrics they are, as Netdata looks for them.
    fn found(&self, selector: &Selector, host: bool) -> AppResult<(&'static str, String)> {
        let key = if host { "host.name" } else { "service.name" };
        let value = selector.attributes.get(key).map_or("", String::as_str);
        if value.is_empty() || !plain(value) {
            return Err(AppError::Invalid(format!("{key} `{value}`")));
        }
        Ok(if host {
            ("nodes", value.to_owned())
        } else {
            (
                "labels",
                format!("cgroup_name:{}", self.container.of(value)),
            )
        })
    }
}

/// A column: its label, its dimension and its values.
type Column<'a> = (&'a str, &'a str, Vec<Option<f64>>);

/// None: it isn't what the API answers. What there is nothing of, has no series.
fn series(p: &Preset, answer: &Value) -> Option<Vec<Series>> {
    let names = answer.pointer("/result/labels")?.as_array()?;
    let mut rows: Vec<&Vec<Value>> = answer
        .pointer("/result/data")?
        .as_array()?
        .iter()
        .filter_map(Value::as_array)
        .collect();
    let time = |row: &&Vec<Value>| row.first().and_then(Value::as_f64).unwrap_or_default();
    // the latest comes first
    rows.sort_by(|a, b| time(a).total_cmp(&time(b)));
    let times: Vec<f64> = rows.iter().map(time).collect();
    let mut groups: BTreeMap<&str, Vec<Column>> = BTreeMap::new();
    for (i, name) in names.iter().enumerate().skip(1) {
        let name = name.as_str()?;
        let (label, dimension) = match p.by {
            Some(_) => split(name, p.dimensions)?,
            None => ("", name),
        };
        let values = rows
            .iter()
            // what goes out comes in negative
            .map(|r| Some(r.get(i)?.get(0)?.as_f64()?.abs()))
            .collect();
        groups
            .entry(label)
            .or_default()
            .push((label, dimension, values));
    }
    let mut out = vec![];
    for (label, columns) in groups {
        let own: BTreeMap<String, String> =
            p.by.map(|(_, called)| (called.to_owned(), label.to_owned()))
                .into_iter()
                .collect();
        let sum = |i: usize| {
            columns
                .iter()
                .filter_map(|(_, _, v)| v[i])
                .reduce(|a, b| a + b)
        };
        let mut add = |labels: BTreeMap<String, String>, value: &dyn Fn(usize) -> Option<f64>| {
            let points: Vec<(f64, f64)> = times
                .iter()
                .enumerate()
                .filter_map(|(i, t)| Some((*t, value(i)? * p.scale)))
                .collect();
            if !points.is_empty() {
                out.push(Series { labels, points });
            }
        };
        match p.told {
            Told::Sum => add(own, &sum),
            Told::Part(of) => {
                let part = columns.iter().find(|(_, d, _)| *d == of);
                if let Some((_, _, part)) = part {
                    add(own, &|i| Some(part[i]? / sum(i).filter(|s| *s > 0.0)?));
                }
            }
            Told::Each(called, dimensions) => {
                for (dimension, said) in dimensions {
                    if let Some((_, _, v)) = columns.iter().find(|(_, d, _)| d == dimension) {
                        let mut labels = own.clone();
                        labels.insert(called.to_owned(), (*said).to_owned());
                        add(labels, &|i| v[i]);
                    }
                }
            }
        }
    }
    Some(out)
}

/// A column by a label and by dimension is `used,/var/a,b` or `/var/a,b,used`: the label may have commas.
fn split<'a>(name: &'a str, dimensions: &str) -> Option<(&'a str, &'a str)> {
    dimensions.split('|').find_map(|d| {
        let before = name.strip_prefix(d).and_then(|r| r.strip_prefix(','));
        let label = before.or_else(|| name.strip_suffix(d).and_then(|r| r.strip_suffix(',')))?;
        let dimension = if before.is_some() {
            &name[..d.len()]
        } else {
            &name[name.len() - d.len()..]
        };
        Some((label, dimension))
    })
}

impl AlertSource for Netdata {
    fn alerts(&self) -> AppResult<Vec<Fired>> {
        let query = [
            ("options", "instances,values,summary".to_owned()),
            ("status", "raised".to_owned()),
        ];
        let answer = self.rest.json(self.rest.get("/api/v2/alerts", &query)?)?;
        if answer.get("nodes").is_none() {
            return Err(self.rest.failed("it isn't the API v2 of Netdata"));
        }
        let list = answer.get("alert_instances").and_then(Value::as_array);
        Ok(list
            .into_iter()
            .flatten()
            .map(|a| fired(a, &answer, &self.container))
            .collect())
    }
}

fn fired(a: &Value, answer: &Value, container: &Named) -> Fired {
    let text = |key: &str| {
        let v = a.get(key).and_then(Value::as_str).unwrap_or_default();
        Some(v.to_owned()).filter(|v| !v.is_empty())
    };
    let mut labels = BTreeMap::new();
    let node = a.get("ni").and_then(Value::as_u64);
    let node = answer
        .get("nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|n| n.get("ni").and_then(Value::as_u64) == node);
    if let Some(node) = node.and_then(|n| n.get("nm")).and_then(Value::as_str) {
        labels.insert("host.name".to_owned(), node.to_owned());
    }
    let chart = text("ch_n").or_else(|| text("ch")).unwrap_or_default();
    // the chart of a container is `cgroup_<its name>.<what>`
    let named = chart
        .strip_prefix("cgroup_")
        .and_then(|c| c.rsplit_once('.'))
        .map(|(name, _)| name);
    if let Some(name) = named {
        labels.insert("container".to_owned(), name.to_owned());
        if let Some(service) = container.service(name) {
            labels.insert("service.name".to_owned(), service.to_owned());
        }
    }
    labels.insert("chart".to_owned(), chart);
    // what it says has names to fill: the summary is preferred
    let info = text("info").filter(|i| !i.contains("${"));
    Fired {
        id: text("tr_i").unwrap_or_default(),
        name: text("nm").unwrap_or_default(),
        severity: text("st").map(|s| s.to_lowercase()),
        silenced: false,
        since: rfc3339(a.get("tr_t").and_then(Value::as_i64).unwrap_or_default()),
        summary: text("sum").filter(|s| !s.contains("${")).or(info),
        url: None,
        labels,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn preset(name: &str) -> &'static Preset {
        HOST.iter().find(|p| p.name == name).unwrap()
    }

    #[test]
    fn how_much_of_each_filesystem_is_used() {
        let answer = json!({ "result": { "labels": ["time", "avail,/", "used,/", "avail,/a,b", "used,/a,b"], "data": [
            [120, [3, 0, 0], [1, 0, 0], [null, 0, 1], [null, 0, 1]],
            [60, [1, 0, 0], [1, 0, 0], [0, 0, 0], [5, 0, 0]],
        ] } });
        let found = series(preset("filesystem"), &answer).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].labels["mountpoint"], "/");
        assert_eq!(found[0].points, [(60.0, 0.5), (120.0, 0.25)]);
        assert_eq!(found[1].labels["mountpoint"], "/a,b");
        assert_eq!(found[1].points, [(60.0, 1.0)]);
    }

    #[test]
    fn what_is_sent_is_not_negative() {
        let answer = json!({ "result": { "labels": ["time", "received", "sent"], "data": [[60, [8, 0, 0], [-16, 0, 0]]] } });
        let found = series(preset("network"), &answer).unwrap();
        assert_eq!(found[0].labels["direction"], "receive");
        assert_eq!(found[1].points, [(60.0, 2000.0)]);
        assert!(series(preset("cpu"), &json!({})).is_none());
    }

    #[test]
    fn a_container_and_its_service() {
        let named = Named::from("lab-{service.name}-*").unwrap();
        assert_eq!(named.of("orders"), "lab-orders-*");
        assert_eq!(named.service("lab-orders-api-1"), Some("orders-api"));
        assert_eq!(named.service("other-orders-1"), None);
        assert!(Named::from("lab").is_err());
        assert!(Named::from("a|{service.name}").is_err());
    }
}
