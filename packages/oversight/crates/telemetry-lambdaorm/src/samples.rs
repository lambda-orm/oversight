//! Metrics in a store of rows: `elasticsearch` and `influxdb`. The engine groups the samples of each series by time; what
//! it can't (the increase by second of a counter, a quantile, joining the series) is worked out here.
//!
//! `observability.entities` says what there is to read, a λORM entity by table (InfluxDB) or index (Elasticsearch):
//!
//! ```yaml
//! ContainerCpu:
//!   metric: container.cpu.usage.total
//!   properties: { id: container.id, total: "number:counter" }     # a column: a text, or `number:<column>`
//!   fields: { service.name: Resource.service.name }               # when its identity isn't as the source's `fields`
//! ```
//!
//! Every entity has also `time`. A preset is a λORM query that gives `time`, `value` and the columns that tell a series
//! from another, or a block with that `query` (or a list of them, whose series go together) and what is done with its rows:
//!
//! - `rate`: `counter` (`value` only grows: its increase by second) or `delta` (`value` is what was added in the interval);
//! - `by`: the columns that stay as labels; the series of the same ones are joined with `join`: `sum` (default), `max`, `avg`;
//! - `scale`: what each value is multiplied by; `complement: true`, 1 - value;
//! - `quantile`, with `bounds`: `value` is how many there are up to `bound`, asked for once by bound.
//!
//! In a query `{{matchers}}` is the service (or the host) and the range, and `{{step}}` the interval: the asked one, and at
//! least the source's `minStep` (default `30s`: a sample of each interval at the least).
use std::collections::BTreeMap;

use h3lp::Value;
use lambdaorm::QueryOptions;
use oversight_application::{
    AppError, AppResult, MetricModel, MetricQuery, MetricSource, Selector, Series,
    TelemetryFactory, duration,
};
use serde_json::{Map, Value as Json, json};

use crate::{
    Entity, Identity, Naming, Property, ROW, STAGE, Source, ago, millis, number, time_column,
};

pub struct SamplesFactory {
    adapter: &'static str,
    dialect: &'static str,
    url: &'static str,
}

impl SamplesFactory {
    pub fn elasticsearch() -> Self {
        Self {
            adapter: "elasticsearch",
            dialect: "Elasticsearch",
            url: "http://elasticsearch:9200",
        }
    }

    pub fn opensearch() -> Self {
        Self {
            adapter: "opensearch",
            dialect: "OpenSearch",
            url: "http://opensearch:9200",
        }
    }

    pub fn influxdb() -> Self {
        Self {
            adapter: "influxdb",
            dialect: "InfluxDB",
            url: "http://influxdb:8181",
        }
    }

    pub(crate) fn build(
        &self,
        name: &str,
        s: &Map<String, Json>,
        model: &MetricModel,
    ) -> Result<Samples, String> {
        let min_step = match s.get("minStep") {
            None => 30,
            Some(v) => duration(v)
                .map(|d| d.as_secs().max(1))
                .ok_or_else(|| format!("minStep `{v}`: 30s, 1m"))?,
        };
        let mut source = Source::from(name, s, self.dialect, self.url, Naming::Same)?;
        source.entities = model
            .entities
            .iter()
            .map(|(name, block)| entity(name, block, time_column(self.dialect)))
            .collect::<Result<_, _>>()?;
        let samples = Samples {
            source,
            presets: preset_set(s, "presets", &model.presets)?,
            host_presets: preset_set(s, "hostPresets", &model.presets)?,
            min_step,
        };
        samples.check("service.name", &samples.presets)?;
        samples.check("host.name", &samples.host_presets)?;
        Ok(samples)
    }
}

impl TelemetryFactory for SamplesFactory {
    fn adapter(&self) -> &'static str {
        self.adapter
    }

    fn metrics(
        &self,
        name: &str,
        s: &Map<String, Json>,
        model: &MetricModel,
    ) -> Option<Result<Box<dyn MetricSource>, String>> {
        Some(
            self.build(name, s, model)
                .map(|m| Box::new(m) as Box<dyn MetricSource>),
        )
    }
}

fn entity(name: &str, block: &Json, time: &str) -> Result<Entity, String> {
    let metric = block
        .get("metric")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("observability.entities.{name}: its metric"))?;
    let mut properties = vec![Property::row(), Property::new("time", "dateTime", time)];
    for (property, column) in crate::strings(block.get("properties")) {
        properties.push(match column.strip_prefix("number:") {
            Some(column) => Property::new(&property, "number", column),
            None => Property::new(&property, "string", &column),
        });
    }
    Ok(Entity {
        name: name.to_owned(),
        mapping: Some(metric.to_owned()),
        key: vec![ROW],
        properties,
        fields: crate::strings(block.get("fields")),
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Rate {
    None,
    Counter,
    Delta,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Join {
    Sum,
    Max,
    Avg,
}

#[derive(Debug)]
struct Preset {
    queries: Vec<String>,
    rate: Rate,
    by: Vec<String>,
    join: Join,
    scale: f64,
    complement: bool,
    /// The quantile, and the bounds its counts are asked for by.
    quantile: Option<(f64, Vec<f64>)>,
}

impl Preset {
    fn from(name: &str, block: &Json) -> Result<Self, String> {
        let wrong = |what: &str| format!("preset `{name}`: {what}");
        let text = |key: &str| block.get(key).and_then(Json::as_str);
        let queries: Vec<String> = match block.get("query").unwrap_or(block) {
            Json::String(q) => vec![q.clone()],
            Json::Array(all) => all
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect(),
            _ => vec![],
        };
        if queries.is_empty() {
            return Err(wrong("its query"));
        }
        if !queries.iter().all(|q| q.contains("{{matchers}}")) {
            return Err(wrong("its filter needs {{matchers}}"));
        }
        let rate = match text("rate") {
            None => Rate::None,
            Some("counter") => Rate::Counter,
            Some("delta") => Rate::Delta,
            Some(_) => return Err(wrong("rate is counter or delta")),
        };
        let join = match text("join") {
            None | Some("sum") => Join::Sum,
            Some("max") => Join::Max,
            Some("avg") => Join::Avg,
            Some(_) => return Err(wrong("join is sum, max or avg")),
        };
        let list = |key: &str| block.get(key).and_then(Json::as_array);
        let quantile = match block.get("quantile").and_then(Json::as_f64) {
            None => None,
            Some(q) => {
                let mut bounds: Vec<f64> = list("bounds")
                    .into_iter()
                    .flatten()
                    .filter_map(Json::as_f64)
                    .collect();
                bounds.sort_by(f64::total_cmp);
                if bounds.is_empty() || !(0.0..=1.0).contains(&q) {
                    return Err(wrong("a quantile from 0 to 1, with its bounds"));
                }
                Some((q, bounds))
            }
        };
        Ok(Self {
            queries,
            rate,
            by: list("by")
                .into_iter()
                .flatten()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect(),
            join,
            scale: block.get("scale").and_then(Json::as_f64).unwrap_or(1.0),
            complement: block.get("complement").and_then(Json::as_bool) == Some(true),
            quantile,
        })
    }

    fn written(&self, identity: &Identity, step: u64) -> Vec<String> {
        let matchers = format!("{} && p.time >= from && p.time < to", identity.filter);
        self.queries
            .iter()
            .map(|q| {
                q.replace("{{matchers}}", &matchers)
                    .replace("{{step}}", &format!("{step}s"))
            })
            .collect()
    }
}

/// A source's set of presets: a set's name in `observability.presets`, or the map itself.
fn preset_set(
    s: &Map<String, Json>,
    key: &str,
    presets: &Map<String, Json>,
) -> Result<BTreeMap<String, Preset>, String> {
    let block = match s.get(key) {
        None => return Ok(BTreeMap::new()),
        Some(Json::String(set)) => presets
            .get(set)
            .ok_or_else(|| format!("{key} `{set}` isn't in observability.presets"))?,
        Some(block) => block,
    };
    block
        .as_object()
        .ok_or_else(|| format!("{key}: a set's name or a map"))?
        .iter()
        .map(|(name, p)| Ok((name.clone(), Preset::from(name, p)?)))
        .collect()
}

pub(crate) struct Samples {
    source: Source,
    presets: BTreeMap<String, Preset>,
    host_presets: BTreeMap<String, Preset>,
    /// Seconds.
    min_step: u64,
}

impl Samples {
    /// A wrong preset is known when the scenario loads, not when it's asked for.
    fn check(&self, attribute: &str, presets: &BTreeMap<String, Preset>) -> Result<(), String> {
        if presets.is_empty() {
            return Ok(());
        }
        let selector = Selector {
            attributes: BTreeMap::from([(attribute.to_owned(), String::new())]),
        };
        let orm = self.source.orm(&selector).map_err(|e| e.to_string())?;
        let identity = self.source.identity(&selector);
        for (name, preset) in presets {
            for query in preset.written(&identity, 60) {
                orm.plan(&query, &QueryOptions::stage(STAGE)).map_err(|e| {
                    format!("preset `{name}`: not a λORM query of observability.entities: {e}")
                })?;
            }
        }
        Ok(())
    }
}

/// More than any count's bound: all of them.
const EVERY: f64 = 1e15;

impl MetricSource for Samples {
    fn presets(&self) -> Vec<String> {
        self.presets.keys().cloned().collect()
    }

    fn host_presets(&self) -> Vec<String> {
        self.host_presets.keys().cloned().collect()
    }

    fn query(&self, q: &MetricQuery) -> AppResult<Vec<Series>> {
        let set = if q.host {
            &self.host_presets
        } else {
            &self.presets
        };
        let preset = set
            .get(&q.preset)
            .ok_or_else(|| AppError::NotFound(format!("preset `{}`", q.preset)))?;
        let step = q.step_secs.max(self.min_step);
        // whole intervals: the one that is going on would have less than the others
        let width = step * 1000;
        let to = ago(0) / width * width;
        let from = to.saturating_sub((q.range_secs * 1000).div_ceil(width) * width);
        let mut identity = self.source.identity(&q.selector);
        identity
            .data
            .extend([("from".into(), json!(from)), ("to".into(), json!(to))]);
        let queries = preset.written(&identity, step);
        let Some((quantile, bounds)) = &preset.quantile else {
            let mut series = BTreeMap::new();
            for (i, query) in queries.iter().enumerate() {
                let rows = self
                    .source
                    .read(&q.selector, query, identity.data.clone())?;
                // the same labels in two queries are two series
                series.extend(by_series(&rows).into_iter().map(|(l, p)| ((l, i), p)));
            }
            return Ok(joined(preset, step as f64, series));
        };
        let asked: Vec<f64> = bounds.iter().copied().chain([EVERY]).collect();
        let data = asked
            .iter()
            .map(|b| {
                let mut d = identity.data.clone();
                d.insert("bound".into(), json!(b));
                d
            })
            .collect();
        let counts: Vec<BTreeMap<i64, f64>> = self
            .source
            .read_all(&q.selector, &queries[0], data)?
            .iter()
            .map(|rows| {
                let mut at = BTreeMap::new();
                for points in by_series(rows).into_values() {
                    for (t, v) in points {
                        *at.entry(t).or_insert(0.0) += v;
                    }
                }
                at
            })
            .collect();
        let points: Vec<(f64, f64)> = counts
            .last()
            .into_iter()
            .flat_map(BTreeMap::keys)
            .filter_map(|t| {
                let up_to: Vec<f64> = counts
                    .iter()
                    .map(|c| c.get(t).copied().unwrap_or(0.0))
                    .collect();
                let v = estimate(*quantile, bounds, &up_to)?;
                Some((*t as f64 / 1000.0, v * preset.scale))
            })
            .collect();
        Ok(if points.is_empty() {
            vec![]
        } else {
            vec![Series {
                labels: BTreeMap::new(),
                points,
            }]
        })
    }
}

type Labels = BTreeMap<String, String>;
/// By the time, in milliseconds.
type Points = BTreeMap<i64, f64>;

/// The rows as series: their labels are the columns that aren't `time` or `value`.
fn by_series(rows: &[Value]) -> BTreeMap<Labels, Points> {
    let mut out: BTreeMap<Labels, Points> = BTreeMap::new();
    for row in rows {
        // a group by time gives an instant, or the milliseconds of its start (Elasticsearch)
        let at = millis(row, "time").or_else(|| number(row, "time"));
        let (Some(at), Some(value)) = (at, number(row, "value")) else {
            continue;
        };
        let labels = row
            .as_object()
            .into_iter()
            .flat_map(h3lp::Map::iter)
            .filter(|(k, v)| !matches!(&***k, "time" | "value") && !v.is_null())
            .map(|(k, v)| (k.to_string(), v.to_js_string().into_owned()))
            .collect();
        out.entry(labels)
            .or_default()
            .insert(at.round() as i64, value);
    }
    out
}

/// What a counter grew by second between each interval and the one before; one that starts again counts from zero.
fn increase(points: &Points) -> Points {
    let mut out = Points::new();
    let mut before: Option<(i64, f64)> = None;
    for (&t, &v) in points {
        if let Some((t0, v0)) = before {
            let grown = if v >= v0 { v - v0 } else { v };
            out.insert(t, grown * 1000.0 / (t - t0) as f64);
        }
        before = Some((t, v));
    }
    out
}

/// Each series as the preset says, and the ones with the same `by` as one.
fn joined(preset: &Preset, step: f64, series: BTreeMap<(Labels, usize), Points>) -> Vec<Series> {
    let mut groups: BTreeMap<Labels, BTreeMap<i64, Vec<f64>>> = BTreeMap::new();
    for ((mut labels, _), points) in series {
        labels.retain(|k, _| preset.by.contains(k));
        let points = match preset.rate {
            Rate::None => points,
            Rate::Counter => increase(&points),
            Rate::Delta => points.into_iter().map(|(t, v)| (t, v / step)).collect(),
        };
        let group = groups.entry(labels).or_default();
        for (t, v) in points {
            group.entry(t).or_default().push(v);
        }
    }
    groups
        .into_iter()
        .filter(|(_, points)| !points.is_empty())
        .map(|(labels, points)| Series {
            labels,
            points: points
                .into_iter()
                .map(|(t, all)| {
                    let sum: f64 = all.iter().sum();
                    let v = match preset.join {
                        Join::Sum => sum,
                        Join::Avg => sum / all.len() as f64,
                        Join::Max => all.iter().copied().fold(f64::MIN, f64::max),
                    } * preset.scale;
                    let v = if preset.complement { 1.0 - v } else { v };
                    (t as f64 / 1000.0, v)
                })
                .collect(),
        })
        .collect()
}

/// A quantile from how many there are up to each bound (and, the last one, in all), as if they were spread evenly
/// between two bounds; over the last bound, that bound.
fn estimate(q: f64, bounds: &[f64], up_to: &[f64]) -> Option<f64> {
    let all = *up_to.last().filter(|n| **n > 0.0)?;
    let rank = q * all;
    let (mut low, mut below) = (0.0, 0.0);
    for (&bound, &count) in bounds.iter().zip(up_to) {
        if count >= rank && count > below {
            return Some(low + (bound - low) * (rank - below) / (count - below));
        }
        (low, below) = (bound, count);
    }
    bounds.last().copied()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn preset(block: Json) -> Preset {
        Preset::from("p", &block).unwrap()
    }

    fn one(rows: &[Value]) -> BTreeMap<(Labels, usize), Points> {
        by_series(rows)
            .into_iter()
            .map(|(l, p)| ((l, 0), p))
            .collect()
    }

    fn rows(text: &str) -> Vec<Value> {
        Value::from_json(text).unwrap().as_list().unwrap().to_vec()
    }

    #[test]
    fn a_counter_grows_by_second_and_starts_again() {
        let p = preset(json!({ "query": "{{matchers}}", "rate": "counter", "scale": 2 }));
        let rows = rows(
            r#"[{"time":0,"id":"a","value":10},{"time":10000,"id":"a","value":30},{"time":20000,"id":"a","value":5},
                {"time":"1970-01-01T00:00:00","id":"b","value":0},{"time":"1970-01-01T00:00:10","id":"b","value":10}]"#,
        );
        let out = joined(&p, 10.0, one(&rows));
        assert_eq!(out.len(), 1);
        assert!(out[0].labels.is_empty());
        assert_eq!(out[0].points, vec![(10.0, 6.0), (20.0, 1.0)]);
    }

    #[test]
    fn a_delta_is_by_second_and_the_labels_of_by_stay() {
        let p = preset(json!({ "query": "{{matchers}}", "rate": "delta", "by": ["d"] }));
        let rows = rows(
            r#"[{"time":0,"d":"r","x":"1","value":30},{"time":0,"d":"r","x":"2","value":30},{"time":0,"d":"w","x":"1","value":15},
                {"time":0,"d":"w","x":"2","value":null}]"#,
        );
        let out = joined(&p, 30.0, one(&rows));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].points, vec![(0.0, 2.0)]);
        assert_eq!(out[1].points, vec![(0.0, 0.5)]);
    }

    #[test]
    fn a_quantile_is_between_its_bounds() {
        let bounds = [10.0, 20.0, 40.0];
        assert_eq!(
            estimate(0.5, &bounds, &[2.0, 10.0, 10.0, 10.0]),
            Some(13.75)
        );
        assert_eq!(estimate(0.95, &bounds, &[0.0, 0.0, 0.0, 10.0]), Some(40.0));
        assert_eq!(estimate(0.95, &bounds, &[0.0, 0.0, 0.0, 0.0]), None);
    }

    #[test]
    fn a_wrong_preset_says_what() {
        for bad in [
            json!("Up.map(p => p.time)"),
            json!({ "query": "{{matchers}}", "rate": "x" }),
            json!({ "query": "{{matchers}}", "quantile": 0.9 }),
        ] {
            assert!(
                Preset::from("p", &bad)
                    .unwrap_err()
                    .starts_with("preset `p`")
            );
        }
    }
}
