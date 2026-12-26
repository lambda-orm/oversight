//! Telemetry of the services (docs/OVERSIGHT.md §7): their logs and metrics as the scenario's backends keep them.
//! `oversight ops` serves it; it reads the scenario on its own and never touches a platform, so it works with the
//! daemon down and without its privileges (§3).
//!
//! A service is found in a backend by its OpenTelemetry identity (§7.2): `service.name` is the node's
//! `observability.service` or, by default, its name; `observability.attributes` adds the rest (`service.namespace`,
//! `deployment.environment.name`). Each signal goes to the node's own source (`observability.logs: <source>`) or to the
//! signal's default one (`default: true`, else the only one).
use std::collections::BTreeMap;

use oversight_config::Scenario;
use oversight_domain::{Catalog, Service};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};
use crate::ports::{
    LogQuery, LogSource, MetricModel, MetricQuery, MetricSource, Selector, Series,
    TelemetryFactory, TelemetryLog, Trace, TraceQuery, TraceSource, TraceSummary,
};
use crate::status::Caller;

/// The telemetry factories by adapter name (§9.3).
#[derive(Default)]
pub struct TelemetryRegistry {
    factories: BTreeMap<&'static str, Box<dyn TelemetryFactory>>,
}

impl TelemetryRegistry {
    pub fn with(mut self, factory: Box<dyn TelemetryFactory>) -> Self {
        self.factories.insert(factory.adapter(), factory);
        self
    }
}

/// The sources this instance has, for the UI (`GET /v1/telemetry`).
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sources {
    pub logs: Vec<String>,
    pub metrics: BTreeMap<String, Vec<String>>,
    /// The hosts' presets of the default metrics source (§6.6).
    pub host_presets: Vec<String>,
    pub default_logs: Option<String>,
    pub default_metrics: Option<String>,
    pub traces: Vec<String>,
    pub default_traces: Option<String>,
}

pub struct Telemetry {
    catalog: Catalog,
    logs: BTreeMap<String, Box<dyn LogSource>>,
    metrics: BTreeMap<String, Box<dyn MetricSource>>,
    traces: BTreeMap<String, Box<dyn TraceSource>>,
    default_logs: Option<String>,
    default_metrics: Option<String>,
    default_traces: Option<String>,
}

/// The limits of one query (§13: light and fast).
const MAX_LINES: u32 = 5000;
const MAX_RANGE_SECS: u64 = 7 * 24 * 3600;
const MAX_POINTS: u64 = 1500;
/// What a search of traces keeps.
#[derive(Clone, Debug, Default)]
pub struct TraceFilter {
    pub errors_only: bool,
    pub min_duration_ms: Option<u64>,
    pub operation: Option<String>,
    pub skip_health: bool,
}

/// The most traces one search answers.
const MAX_TRACES: u32 = 200;
/// The most services one comparison asks for.
const MAX_COMPARED: usize = 60;

/// A comparison's series (each labelled `service`) and what each service that couldn't answer said.
pub type Compared = (Vec<Series>, BTreeMap<String, String>);

impl Telemetry {
    /// Builds each source of `observability` with its adapter. A source whose adapter this binary doesn't have, or
    /// whose block is wrong, is left out with a warning: telemetry never stops anything (§4.7).
    pub fn new(scenario: &Scenario, registry: &TelemetryRegistry) -> (Self, Vec<String>) {
        let mut warnings = vec![];
        let obs = &scenario.observability;
        let block = |key: &str| {
            obs.get(key)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default()
        };
        let model = MetricModel {
            presets: block("presets"),
            entities: block("entities"),
        };
        let mut logs = BTreeMap::new();
        let mut metrics = BTreeMap::new();
        let mut traces = BTreeMap::new();
        let (mut default_logs, mut default_metrics, mut default_traces) = (None, None, None);
        for signal in ["logs", "metrics", "traces"] {
            let Some(sources) = obs.get(signal).and_then(Value::as_object) else {
                continue;
            };
            for (name, block) in sources {
                let Some(settings) = block.as_object() else {
                    continue;
                };
                let Some(adapter) = settings.get("adapter").and_then(Value::as_str) else {
                    continue;
                };
                // the platform's logs are the daemon's (§7.3)
                if adapter == "platform" {
                    continue;
                }
                let Some(factory) = registry.factories.get(adapter) else {
                    warnings.push(format!(
                        "observability.{signal}.{name}: adapter `{adapter}` isn't in this binary: left out"
                    ));
                    continue;
                };
                let is_default = settings.get("default").and_then(Value::as_bool) == Some(true);
                let built = if signal == "logs" {
                    factory.logs(name, settings).map(|r| {
                        r.map(|s| {
                            logs.insert(name.clone(), s);
                        })
                    })
                } else if signal == "traces" {
                    factory.traces(name, settings).map(|r| {
                        r.map(|s| {
                            traces.insert(name.clone(), s);
                        })
                    })
                } else {
                    // the entities of its own mapping, when there are several (§7.1)
                    let mut settings = settings.clone();
                    let model = match settings.remove("entities") {
                        Some(Value::Object(entities)) => &MetricModel {
                            presets: model.presets.clone(),
                            entities,
                        },
                        _ => &model,
                    };
                    factory.metrics(name, &settings, model).map(|r| {
                        r.map(|s| {
                            metrics.insert(name.clone(), s);
                        })
                    })
                };
                match built {
                    None => warnings.push(format!(
                        "observability.{signal}.{name}: adapter `{adapter}` has no {signal}: left out"
                    )),
                    Some(Err(e)) => warnings.push(format!("observability.{signal}.{name}: {e}")),
                    Some(Ok(())) if is_default => {
                        if signal == "logs" {
                            default_logs = Some(name.clone());
                        } else if signal == "traces" {
                            default_traces = Some(name.clone());
                        } else {
                            default_metrics = Some(name.clone());
                        }
                    }
                    Some(Ok(())) => {}
                }
            }
        }
        if default_logs.is_none() && logs.len() == 1 {
            default_logs = logs.keys().next().cloned();
        }
        if default_metrics.is_none() && metrics.len() == 1 {
            default_metrics = metrics.keys().next().cloned();
        }
        if default_traces.is_none() && traces.len() == 1 {
            default_traces = traces.keys().next().cloned();
        }
        (
            Self {
                catalog: scenario.catalog.clone(),
                logs,
                metrics,
                traces,
                default_logs,
                default_metrics,
                default_traces,
            },
            warnings,
        )
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Tries a source: asks it for a little of one service. How many it answered; none is an answer too.
    pub fn check(&self, signal: &str, name: &str, caller: &Caller) -> AppResult<usize> {
        may(caller)?;
        let unknown = || AppError::NotFound(format!("{signal}/{name}"));
        let selector = self
            .catalog
            .supervised()
            .next()
            .map(selector)
            .unwrap_or_default();
        let since_secs = 3600;
        match signal {
            "logs" => self
                .logs
                .get(name)
                .ok_or_else(unknown)?
                .logs(&LogQuery {
                    selector,
                    since_secs,
                    limit: 1,
                    contains: None,
                })
                .map(|l| l.len()),
            "metrics" => {
                let source = self.metrics.get(name).ok_or_else(unknown)?;
                let presets = source.presets();
                let preset = presets.iter().find(|p| *p == "up").or(presets.first());
                let Some(preset) = preset.cloned() else {
                    return Err(AppError::Invalid(format!(
                        "{name}: it has no presets: a `mapping` says what its metrics are called"
                    )));
                };
                source
                    .query(&MetricQuery {
                        selector,
                        preset,
                        host: false,
                        range_secs: since_secs,
                        step_secs: 60,
                    })
                    .map(|s| s.len())
            }
            "traces" => self
                .traces
                .get(name)
                .ok_or_else(unknown)?
                .search(&TraceQuery {
                    selector,
                    since_secs,
                    limit: 1,
                    ..TraceQuery::default()
                })
                .map(|t| t.len()),
            _ => Err(unknown()),
        }
    }

    pub fn sources(&self, caller: &Caller) -> AppResult<Sources> {
        may(caller)?;
        Ok(Sources {
            logs: self.logs.keys().cloned().collect(),
            metrics: self
                .metrics
                .iter()
                .map(|(n, s)| (n.clone(), s.presets()))
                .collect(),
            host_presets: self
                .host_source()
                .map(|s| s.host_presets())
                .unwrap_or_default(),
            default_logs: self.default_logs.clone(),
            default_metrics: self.default_metrics.clone(),
            traces: self.traces.keys().cloned().collect(),
            default_traces: self.default_traces.clone(),
        })
    }

    /// A service's logs from `since_secs` ago, oldest first, at most `limit`.
    pub fn logs(
        &self,
        id: &str,
        since_secs: u64,
        limit: u32,
        contains: Option<&str>,
        caller: &Caller,
    ) -> AppResult<Vec<TelemetryLog>> {
        may(caller)?;
        let s = self.service(id)?;
        let name = self.source(s, "logs", self.default_logs.as_deref())?;
        let source = self
            .logs
            .get(&name)
            .ok_or_else(|| unsupported("logs", &name))?;
        source.logs(&LogQuery {
            selector: selector(s),
            since_secs: since_secs.clamp(60, MAX_RANGE_SECS),
            limit: limit.clamp(1, MAX_LINES),
            contains: contains.filter(|c| !c.is_empty()).map(str::to_owned),
        })
    }

    /// A service's latest traces (those it took part in) from `since_secs` ago, at most `limit`, newest first.
    pub fn traces(
        &self,
        id: &str,
        since_secs: u64,
        limit: u32,
        filter: TraceFilter,
        caller: &Caller,
    ) -> AppResult<Vec<TraceSummary>> {
        may(caller)?;
        let s = self.service(id)?;
        let name = self.source(s, "traces", self.default_traces.as_deref())?;
        let source = self
            .traces
            .get(&name)
            .ok_or_else(|| unsupported("traces", &name))?;
        let mut list = source.search(&TraceQuery {
            selector: selector(s),
            since_secs: since_secs.clamp(60, MAX_RANGE_SECS),
            limit: limit.clamp(1, MAX_TRACES),
            errors_only: filter.errors_only,
            min_duration_ms: filter.min_duration_ms,
            operation: filter.operation.filter(|o| !o.trim().is_empty()),
            skip_health: filter.skip_health,
        })?;
        list.sort_by(|a, b| b.start_ms.total_cmp(&a.start_ms));
        Ok(list)
    }

    /// One trace, whole, from the default traces source.
    pub fn trace(&self, trace_id: &str, caller: &Caller) -> AppResult<Trace> {
        may(caller)?;
        let id = trace_id.to_ascii_lowercase();
        if id.is_empty() || id.len() > 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AppError::Invalid(format!("trace id `{trace_id}`: hex")));
        }
        let name = self
            .default_traces
            .clone()
            .ok_or_else(|| AppError::Unsupported {
                op: "traces".into(),
                reason: "no traces source in the scenario".into(),
            })?;
        let source = self
            .traces
            .get(&name)
            .ok_or_else(|| unsupported("traces", &name))?;
        source.trace(&id)
    }

    /// The presets a service's metrics source answers.
    pub fn presets(&self, id: &str, caller: &Caller) -> AppResult<Vec<String>> {
        may(caller)?;
        let s = self.service(id)?;
        let name = self.source(s, "metrics", self.default_metrics.as_deref())?;
        Ok(self
            .metrics
            .get(&name)
            .map(|m| m.presets())
            .unwrap_or_default())
    }

    /// One preset of a service's metrics over the last `range_secs`.
    pub fn metrics(
        &self,
        id: &str,
        preset: &str,
        range_secs: u64,
        step_secs: Option<u64>,
        caller: &Caller,
    ) -> AppResult<Vec<Series>> {
        may(caller)?;
        let s = self.service(id)?;
        let name = self.source(s, "metrics", self.default_metrics.as_deref())?;
        let source = self
            .metrics
            .get(&name)
            .ok_or_else(|| unsupported("metrics", &name))?;
        if !source.presets().iter().any(|p| p == preset) {
            return Err(AppError::NotFound(format!("preset `{preset}` in `{name}`")));
        }
        let (range, step) = window(range_secs, step_secs);
        source.query(&MetricQuery {
            selector: selector(s),
            preset: preset.to_owned(),
            host: false,
            range_secs: range,
            step_secs: step,
        })
    }

    /// One preset of several services over the last `range_secs`, to compare them: each one asked of its own source (its
    /// adapter: Prometheus, VictoriaMetrics…), in parallel; each series labelled `service` with its id. What a service
    /// couldn't answer goes in the second map (id → why), never fails the rest.
    pub fn compare(
        &self,
        ids: &[String],
        preset: &str,
        range_secs: u64,
        step_secs: Option<u64>,
        caller: &Caller,
    ) -> AppResult<Compared> {
        may(caller)?;
        if ids.len() > MAX_COMPARED {
            return Err(AppError::Invalid(format!(
                "at most {MAX_COMPARED} services at once"
            )));
        }
        let answers: Vec<(String, AppResult<Vec<Series>>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = ids
                .iter()
                .map(|id| {
                    scope.spawn(move || {
                        (
                            id.clone(),
                            self.metrics(id, preset, range_secs, step_secs, caller),
                        )
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        let mut series = vec![];
        let mut errors = BTreeMap::new();
        for (id, answer) in answers {
            match answer {
                Ok(list) => series.extend(list.into_iter().map(|mut s| {
                    s.labels.insert("service".into(), id.clone());
                    s
                })),
                Err(e) => {
                    errors.insert(id, e.to_string());
                }
            }
        }
        Ok((series, errors))
    }

    /// One preset of a host's metrics (OpenTelemetry's `system.*`, found by `host.name`) over the last `range_secs`,
    /// from the default metrics source.
    pub fn host_metrics(
        &self,
        host: &str,
        preset: &str,
        range_secs: u64,
        step_secs: Option<u64>,
        caller: &Caller,
    ) -> AppResult<Vec<Series>> {
        may(caller)?;
        if host.is_empty() || host.len() > 253 {
            return Err(AppError::Invalid(format!("host `{host}`")));
        }
        let source = self
            .host_source()
            .ok_or_else(|| unsupported("metrics", "default"))?;
        if !source.host_presets().iter().any(|p| p == preset) {
            return Err(AppError::NotFound(format!("host preset `{preset}`")));
        }
        let (range, step) = window(range_secs, step_secs);
        source.query(&MetricQuery {
            selector: Selector {
                attributes: BTreeMap::from([("host.name".to_owned(), host.to_owned())]),
            },
            preset: preset.to_owned(),
            host: true,
            range_secs: range,
            step_secs: step,
        })
    }

    fn host_source(&self) -> Option<&dyn MetricSource> {
        self.default_metrics
            .as_deref()
            .and_then(|n| self.metrics.get(n))
            .map(AsRef::as_ref)
    }

    fn service(&self, id: &str) -> AppResult<&Service> {
        self.catalog
            .resolve(id, &self.catalog.site)
            .and_then(|id| self.catalog.services.get(&id))
            .ok_or_else(|| AppError::NotFound(id.to_owned()))
    }

    /// The source a service's signal goes to: its own, else the default.
    fn source(&self, s: &Service, signal: &str, default: Option<&str>) -> AppResult<String> {
        s.observability
            .get(signal)
            .and_then(Value::as_str)
            .or(default)
            .map(str::to_owned)
            .ok_or_else(|| AppError::Unsupported {
                op: signal.to_owned(),
                reason: format!("no {signal} source in the scenario"),
            })
    }
}

/// The range and step of a query: never more than MAX_POINTS per series, never under 15 s.
fn window(range_secs: u64, step_secs: Option<u64>) -> (u64, u64) {
    let range = range_secs.clamp(60, MAX_RANGE_SECS);
    let step = step_secs
        .unwrap_or(0)
        .max(range.div_ceil(MAX_POINTS))
        .max(15);
    (range, step)
}

fn may(caller: &Caller) -> AppResult<()> {
    if caller.local || caller.may("telemetry") {
        Ok(())
    } else {
        Err(AppError::Forbidden("telemetry: permission".into()))
    }
}

fn unsupported(signal: &str, source: &str) -> AppError {
    AppError::Unsupported {
        op: signal.to_owned(),
        reason: format!("{signal} source `{source}` isn't available"),
    }
}

/// A service's OpenTelemetry identity (§7.2), its `{{name}}`, `{{site}}`, `{{attributes.x}}`… resolved (§4.3).
pub fn selector(s: &Service) -> Selector {
    let values = |name: &str| match name {
        "name" => Some(s.id.name.clone()),
        "id" => Some(s.id.to_string()),
        "site" => Some(s.id.site.clone()),
        "workload" => Some(s.workload.clone()),
        other => match s.attributes.get(other.strip_prefix("attributes.")?)? {
            Value::String(v) => Some(v.clone()),
            v => Some(v.to_string()),
        },
    };
    let fill = |text: &str| oversight_config::fill(text, &values);
    let obs = s
        .observability
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut attributes = BTreeMap::new();
    if let Some(Value::Object(a)) = obs.get("attributes") {
        for (k, v) in a {
            if let Some(v) = v.as_str() {
                attributes.insert(k.clone(), fill(v));
            }
        }
    }
    let name = obs
        .get("service")
        .and_then(Value::as_str)
        .map_or_else(|| s.id.name.clone(), fill);
    attributes.insert("service.name".into(), name);
    Selector { attributes }
}
