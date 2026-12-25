//! Metrics: `prometheus` (Mimir, Thanos) and `victoriametrics`. What there is to read is the scenario's
//! `observability.entities`, a λORM entity by metric:
//!
//! ```yaml
//! HttpRequests:
//!   metric: http_server_request_duration_seconds      # with `*`, several
//!   properties: { status: http_response_status_code, perSecond: "_count:rate", duration: "_bucket:rate" }
//! ```
//!
//! A property is a label or a value: `value`, `rate` (a counter's increase by second), `_count:rate`, `_bucket:rate`… of the
//! metric with that suffix. Every entity has also `time` and `labels` (all of a series). The keys of its block: `presets`
//! and `hostPresets`, a set of `observability.presets` (or the map itself) whose queries are λORM's, and `minWindow`
//! (default `5m`). `{{matchers}}` in a query's filter is the service (or the host), the range, the step and the window of
//! `rate`, four steps and at least `minWindow`: a rate needs two samples, and metrics pushed by OTLP come once a minute.
//! Its `value` is the series' value, `labels` all of its labels, and any other column a label.
use std::collections::BTreeMap;

use h3lp::Value;
use lambdaorm::QueryOptions;
use oversight_application::{
    AppError, AppResult, MetricModel, MetricQuery, MetricSource, Selector, Series, TelemetryFactory,
};
use serde_json::{Map, Value as Json, json};

use crate::{
    Entity, Identity, Naming, Property, STAGE, Source, ago, duration, millis, number, texts,
};

pub struct MetricsFactory {
    adapter: &'static str,
    dialect: &'static str,
    url: &'static str,
}

impl MetricsFactory {
    pub fn prometheus() -> Self {
        Self {
            adapter: "prometheus",
            dialect: "Prometheus",
            url: "http://prometheus:9090",
        }
    }

    pub fn victoriametrics() -> Self {
        Self {
            adapter: "victoriametrics",
            dialect: "VictoriaMetrics",
            url: "http://victoriametrics:8428",
        }
    }

    fn build(
        &self,
        name: &str,
        s: &Map<String, Json>,
        model: &MetricModel,
    ) -> Result<Metrics, String> {
        let min_window = match s.get("minWindow") {
            None => 300,
            Some(v) => duration(v)
                .map(|d| d.as_secs().max(1))
                .ok_or_else(|| format!("minWindow `{v}`: 5m, 120s"))?,
        };
        let mut source = Source::from(name, s, self.dialect, self.url, Naming::Underscores)?;
        source.entities = model
            .entities
            .iter()
            .map(|(name, block)| entity(name, block))
            .collect::<Result<_, _>>()?;
        let metrics = Metrics {
            source,
            presets: preset_set(s, "presets", &model.presets)?,
            host_presets: preset_set(s, "hostPresets", &model.presets)?,
            min_window,
        };
        metrics.check("service.name", &metrics.presets)?;
        metrics.check("host.name", &metrics.host_presets)?;
        Ok(metrics)
    }
}

impl TelemetryFactory for MetricsFactory {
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

fn entity(name: &str, block: &Json) -> Result<Entity, String> {
    let metric = block
        .get("metric")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("observability.entities.{name}: its metric"))?;
    let mut properties = vec![
        Property::known("time", "dateTime"),
        Property::new("step", "string", "step"),
        Property::new("window", "string", "window"),
        Property::new("labels", "json", "labels"),
    ];
    for (property, mapping) in crate::strings(block.get("properties")) {
        let value = matches!(
            mapping.rsplit(':').next(),
            Some("value" | "rate") if !mapping.starts_with("label:")
        );
        let kind = if value { "number" } else { "string" };
        properties.push(Property::new(&property, kind, &mapping));
    }
    Ok(Entity {
        name: name.to_owned(),
        mapping: Some(metric.to_owned()),
        key: vec![],
        properties,
        fields: BTreeMap::new(),
    })
}

/// A source's set of presets (`presets`, `hostPresets`): a set's name in `observability.presets`, or the map itself.
fn preset_set(
    s: &Map<String, Json>,
    key: &str,
    presets: &Map<String, Json>,
) -> Result<BTreeMap<String, String>, String> {
    let block = match s.get(key) {
        None => return Ok(BTreeMap::new()),
        Some(Json::String(set)) => presets
            .get(set)
            .filter(|v| v.is_object())
            .ok_or_else(|| format!("{key} `{set}` isn't in observability.presets"))?,
        Some(block @ Json::Object(_)) => block,
        Some(other) => return Err(format!("{key} `{other}`: a set's name or a map")),
    };
    Ok(crate::strings(Some(block)))
}

struct Metrics {
    source: Source,
    presets: BTreeMap<String, String>,
    host_presets: BTreeMap<String, String>,
    /// Seconds.
    min_window: u64,
}

impl Metrics {
    /// The query of a preset, with the identity, the range, the step and the window in place of `{{matchers}}`.
    fn written(template: &str, identity: &Identity) -> String {
        let matchers = format!(
            "{} && p.time >= from && p.time <= to && p.step == step && p.window == window",
            identity.filter
        );
        template.replace("{{matchers}}", &matchers)
    }

    /// Every preset is a query of the entities: a wrong one is known when the scenario loads, not when it's asked for.
    fn check(&self, attribute: &str, presets: &BTreeMap<String, String>) -> Result<(), String> {
        if presets.is_empty() {
            return Ok(());
        }
        let selector = Selector {
            attributes: BTreeMap::from([(attribute.to_owned(), String::new())]),
        };
        let orm = self.source.orm(&selector).map_err(|e| e.to_string())?;
        let identity = self.source.identity(&selector);
        for (name, template) in presets {
            if !template.contains("{{matchers}}") {
                return Err(format!(
                    "preset `{name}`: its filter needs {{{{matchers}}}}"
                ));
            }
            orm.plan(
                &Self::written(template, &identity),
                &QueryOptions::stage(STAGE),
            )
            .map_err(|e| {
                format!("preset `{name}`: not a λORM query of observability.entities: {e}")
            })?;
        }
        Ok(())
    }
}

impl MetricSource for Metrics {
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
        let template = set
            .get(&q.preset)
            .ok_or_else(|| AppError::NotFound(format!("preset `{}`", q.preset)))?;
        let mut identity = self.source.identity(&q.selector);
        let window = (q.step_secs * 4).max(self.min_window);
        identity.data.extend([
            ("from".to_owned(), json!(ago(q.range_secs))),
            ("to".to_owned(), json!(ago(0))),
            ("step".to_owned(), json!(format!("{}s", q.step_secs))),
            ("window".to_owned(), json!(format!("{window}s"))),
        ]);
        let query = Self::written(template, &identity);
        let rows = self.source.read(&q.selector, &query, identity.data)?;
        Ok(series(&rows))
    }
}

/// The rows as series: one by its labels, its points by time.
fn series(rows: &[Value]) -> Vec<Series> {
    let mut out: BTreeMap<BTreeMap<String, String>, Vec<(f64, f64)>> = BTreeMap::new();
    for row in rows {
        let mut labels = texts(row, "labels");
        for (k, v) in row.as_object().into_iter().flat_map(h3lp::Map::iter) {
            if !matches!(&**k, "time" | "value" | "labels") && !v.is_null() {
                labels.insert(k.to_string(), v.to_js_string().into_owned());
            }
        }
        let points = out.entry(labels).or_default();
        if let (Some(ms), Some(v)) = (millis(row, "time"), number(row, "value")) {
            points.push((ms / 1000.0, v));
        }
    }
    out.into_iter()
        .map(|(labels, mut points)| {
            points.sort_by(|a, b| a.0.total_cmp(&b.0));
            Series { labels, points }
        })
        .collect()
}
