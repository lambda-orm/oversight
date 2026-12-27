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
use oversight_domain::{Aspect, Catalog, Service};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::alerts::{Alerts, told};
use crate::error::{AppError, AppResult};
use crate::links::{Link, Signal, Store};
use crate::ports::{
    AlertSource, LinkQuery, LogQuery, LogSource, MetricModel, MetricQuery, MetricSource, Selector,
    Series, TelemetryFactory, TelemetryLog, TraceQuery, TraceSource, TraceSummary, UiLinks,
};
use crate::status::Caller;
use crate::traces::{Directory, Traced, TracedSummary, Traces, together};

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

    /// The adapters there are.
    pub fn adapters(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.factories.keys().copied()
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
    pub alerts: Vec<String>,
}

pub struct Telemetry {
    catalog: Catalog,
    directory: Directory,
    logs: BTreeMap<String, Box<dyn LogSource>>,
    metrics: BTreeMap<String, Box<dyn MetricSource>>,
    traces: BTreeMap<String, Box<dyn TraceSource>>,
    alerts: BTreeMap<String, Box<dyn AlertSource>>,
    /// The tools the links go to.
    uis: BTreeMap<String, Box<dyn UiLinks>>,
    /// The stores of each signal, by name, as the tools see them.
    stores: BTreeMap<(Signal, String), Store>,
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
    /// Only the ones where a service calls another ([`Telemetry::traces_of`]).
    pub between: bool,
}

/// The most traces one search answers.
const MAX_TRACES: u32 = 200;
/// How many traces are read whole at once.
const TRACES_AT_ONCE: usize = 8;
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
        let mut alerts = BTreeMap::new();
        let mut uis = BTreeMap::new();
        let mut stores = BTreeMap::new();
        let (mut default_logs, mut default_metrics, mut default_traces) = (None, None, None);
        for signal in ["logs", "metrics", "traces", "alerts", "ui"] {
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
                } else if signal == "alerts" {
                    factory.alerts(name, settings).map(|r| {
                        r.map(|s| {
                            alerts.insert(name.clone(), s);
                        })
                    })
                } else if signal == "ui" {
                    factory.ui(name, settings).map(|r| {
                        r.map(|s| {
                            uis.insert(name.clone(), s);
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
                if let (Some(Ok(())), Some(signal)) =
                    (&built, Signal::ALL.into_iter().find(|s| s.name() == signal))
                {
                    stores.insert((signal, name.clone()), Store::of(settings));
                }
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
                        } else if signal == "metrics" {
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
                directory: Directory::new(&scenario.catalog),
                catalog: scenario.catalog.clone(),
                logs,
                metrics,
                traces,
                alerts,
                uis,
                stores,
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
                let hosts = source.host_presets();
                // one that knows only of hosts is asked for one: that it isn't there is an answer too
                let host = presets.is_empty();
                let selector = if host {
                    Selector {
                        attributes: BTreeMap::from([("host.name".into(), "oversight".into())]),
                    }
                } else {
                    selector
                };
                let named = presets.iter().find(|p| *p == "up");
                let preset = named.or(presets.first()).or(hosts.first());
                let Some(preset) = preset.cloned() else {
                    return Err(AppError::Invalid(format!(
                        "{name}: it has no presets: a `mapping` says what its metrics are called"
                    )));
                };
                source
                    .query(&MetricQuery {
                        selector,
                        preset,
                        host,
                        range_secs: since_secs,
                        step_secs: 60,
                    })
                    .map(|s| s.len())
            }
            "alerts" => {
                let source = self.alerts.get(name).ok_or_else(unknown)?;
                source.alerts().map(|a| a.len())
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
            alerts: self.alerts.keys().cloned().collect(),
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
        let s = self.shown(id, Aspect::Logs, caller)?;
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
        let s = self.shown(id, Aspect::Traces, caller)?;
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
        if caller.seen.is_some() {
            // it may begin in a service whose traces aren't seen
            for t in &mut list {
                if !self
                    .directory
                    .sender(&t.root_service)
                    .is_some_and(|id| caller.sees_its(&id, Aspect::Traces))
                {
                    t.root_service.clear();
                    t.root_name.clear();
                }
            }
        }
        Ok(list)
    }

    /// One trace, whole, from the default traces source.
    pub fn trace(&self, trace_id: &str, caller: &Caller) -> AppResult<Traced> {
        may(caller)?;
        let id = hex(trace_id)?;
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
        let mut trace = source.trace(&id).map(|t| self.directory.read(t))?;
        if caller.seen.is_some() {
            trace = trace.only(|id| caller.sees_its(id, Aspect::Traces));
            if trace.spans.is_empty() {
                return Err(AppError::NotFound(format!("trace {id}")));
            }
        }
        Ok(trace)
    }

    /// The latest traces any of these services took part in, each with who calls whom in it; and the calls of all, together.
    /// The services are asked in parallel, each to its own source; the one that can't answer is told, never fails the rest.
    pub fn traces_of(
        &self,
        ids: &[String],
        since_secs: u64,
        limit: u32,
        filter: &TraceFilter,
        caller: &Caller,
    ) -> AppResult<Traces> {
        may(caller)?;
        few(ids)?;
        let limit = limit.clamp(1, MAX_TRACES);
        // some of the found ones are left out later
        let asked = if filter.between { MAX_TRACES } else { limit };
        let (found, errors) = each(ids, |id| {
            self.traces(id, since_secs, asked, filter.clone(), caller)
        });
        let mut found: Vec<TraceSummary> = found.into_iter().flat_map(|(_, list)| list).collect();
        // one that several took part in is one
        found.sort_by(|a, b| {
            let by_id = a.trace_id.cmp(&b.trace_id);
            by_id.then(b.spans.cmp(&a.spans))
        });
        found.dedup_by(|a, b| a.trace_id == b.trace_id);
        found.sort_by(|a, b| b.start_ms.total_cmp(&a.start_ms));
        let mut traces: Vec<TracedSummary> = vec![];
        for some in found.chunks(TRACES_AT_ONCE) {
            let read = std::thread::scope(|scope| {
                let handles: Vec<_> = some
                    .iter()
                    .map(|t| scope.spawn(move || self.traced(t, caller)))
                    .collect();
                handles
                    .into_iter()
                    .filter_map(|h| h.join().ok())
                    .collect::<Vec<_>>()
            });
            traces.extend(read.into_iter().filter(|t| !filter.between || t.between()));
            if traces.len() >= limit as usize {
                break;
            }
        }
        traces.truncate(limit as usize);
        Ok(Traces {
            calls: together(traces.iter()),
            traces,
            errors,
        })
    }

    /// The alerts that fire now in every source, each with its service; `ids`: only the ones of these. A source that can't be read is
    /// told, never hides the others.
    pub fn alerts(&self, ids: Option<&[String]>, caller: &Caller) -> AppResult<Alerts> {
        may(caller)?;
        let only = ids
            .map(|ids| {
                let named = ids.iter().map(|id| self.shown(id, Aspect::Alerts, caller));
                named.map(|s| s.map(|s| s.id.to_string())).collect()
            })
            .transpose()?;
        let names: Vec<String> = self.alerts.keys().cloned().collect();
        let (found, errors) = each(&names, |name| match self.alerts.get(name) {
            Some(source) => source.alerts(),
            None => Err(unsupported("alerts", name)),
        });
        let mut alerts = told(found, &self.directory, only.as_ref());
        if caller.seen.is_some() {
            let sees = |id: &String| caller.sees_its(id, Aspect::Alerts);
            alerts.retain(|a| a.service_id.as_ref().is_some_and(sees));
        }
        Ok(Alerts { alerts, errors })
    }

    /// One that was found, read whole. If it can't be, it is told as it was found.
    fn traced(&self, found: &TraceSummary, caller: &Caller) -> TracedSummary {
        match self.trace(&found.trace_id, caller) {
            Ok(t) => t.summary(found.clone()),
            Err(_) => TracedSummary {
                summary: found.clone(),
                calls: vec![],
            },
        }
    }

    /// Where each tool shows this service: its metrics, its logs and its traces of the last `since_secs`.
    pub fn links(&self, id: &str, since_secs: u64, caller: &Caller) -> AppResult<Vec<Link>> {
        may(caller)?;
        let s = self.service(id, caller)?;
        // `false`: none; a name: only that one
        let chosen = s.observability.get("ui");
        if chosen == Some(&Value::Bool(false)) {
            return Ok(vec![]);
        }
        let chosen = chosen.and_then(Value::as_str);
        let selector = selector(s);
        let since_secs = since_secs.clamp(60, MAX_RANGE_SECS);
        let mut out = vec![];
        let seen = caller.aspects(&s.id.to_string());
        for signal in Signal::ALL {
            if !seen.contains(&signal.aspect()) {
                continue;
            }
            let Some(store) = self
                .source(s, signal.name(), self.default_of(signal))
                .ok()
                .and_then(|name| self.stores.get(&(signal, name)))
            else {
                continue;
            };
            let query = LinkQuery {
                signal,
                store,
                selector: &selector,
                since_secs,
            };
            let uis = self.uis.iter();
            for (_, ui) in uis.filter(|(name, _)| chosen.is_none_or(|c| c == *name)) {
                out.extend(ui.service(&query).map(|url| Link {
                    signal,
                    tool: ui.title().to_owned(),
                    url,
                }));
            }
        }
        Ok(out)
    }

    /// Where each tool shows one trace.
    pub fn trace_links(&self, trace_id: &str, caller: &Caller) -> AppResult<Vec<Link>> {
        may(caller)?;
        let id = hex(trace_id)?;
        let services = &self.catalog.services;
        if !services
            .keys()
            .any(|id| caller.sees_its(&id.to_string(), Aspect::Traces))
        {
            return Ok(vec![]);
        }
        let signal = Signal::Traces;
        let store = self
            .default_of(signal)
            .and_then(|name| self.stores.get(&(signal, name.to_owned())));
        let Some(store) = store else {
            return Ok(vec![]);
        };
        let link = |ui: &dyn UiLinks| {
            Some(Link {
                signal,
                tool: ui.title().to_owned(),
                url: ui.trace(store, &id)?,
            })
        };
        Ok(self.uis.values().filter_map(|ui| link(&**ui)).collect())
    }

    fn default_of(&self, signal: Signal) -> Option<&str> {
        match signal {
            Signal::Metrics => &self.default_metrics,
            Signal::Logs => &self.default_logs,
            Signal::Traces => &self.default_traces,
        }
        .as_deref()
    }

    /// The presets a service's metrics source answers.
    pub fn presets(&self, id: &str, caller: &Caller) -> AppResult<Vec<String>> {
        may(caller)?;
        let s = self.shown(id, Aspect::Metrics, caller)?;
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
        let s = self.shown(id, Aspect::Metrics, caller)?;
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
        few(ids)?;
        let (answers, errors) = each(ids, |id| {
            self.metrics(id, preset, range_secs, step_secs, caller)
        });
        let series = answers
            .into_iter()
            .flat_map(|(id, list)| {
                list.into_iter().map(move |mut s| {
                    s.labels.insert("service".into(), id.clone());
                    s
                })
            })
            .collect();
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
        if !caller.sees_host(&self.catalog, host, Some(Aspect::Metrics)) {
            return Err(AppError::NotFound(format!("host `{host}`")));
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

    fn service(&self, id: &str, caller: &Caller) -> AppResult<&Service> {
        self.catalog
            .resolve(id, &self.catalog.site)
            .and_then(|id| self.catalog.services.get(&id))
            .filter(|s| caller.sees(&s.id.to_string()))
            .ok_or_else(|| AppError::NotFound(id.to_owned()))
    }

    /// A service, if this may be seen of it.
    fn shown(&self, id: &str, aspect: Aspect, caller: &Caller) -> AppResult<&Service> {
        let s = self.service(id, caller)?;
        caller.check(&s.id.to_string(), aspect)?;
        Ok(s)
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

/// The id of a trace, as every store writes it.
fn hex(trace_id: &str) -> AppResult<String> {
    let id = trace_id.to_ascii_lowercase();
    if id.is_empty() || id.len() > 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::Invalid(format!("trace id `{trace_id}`: hex")));
    }
    Ok(id)
}

fn few(ids: &[String]) -> AppResult<()> {
    if ids.len() > MAX_COMPARED {
        return Err(AppError::Invalid(format!(
            "at most {MAX_COMPARED} services at once"
        )));
    }
    Ok(())
}

/// Asks of each service at the same time: what each one answered, and why the others couldn't.
fn each<T: Send>(
    ids: &[String],
    ask: impl Fn(&str) -> AppResult<T> + Sync,
) -> (Vec<(String, T)>, BTreeMap<String, String>) {
    let ask = &ask;
    let answers: Vec<(String, AppResult<T>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = ids
            .iter()
            .map(|id| scope.spawn(move || (id.clone(), ask(id))))
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let (mut out, mut errors) = (vec![], BTreeMap::new());
    for (id, answer) in answers {
        match answer {
            Ok(v) => out.push((id, v)),
            Err(e) => {
                errors.insert(id, e.to_string());
            }
        }
    }
    (out, errors)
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
