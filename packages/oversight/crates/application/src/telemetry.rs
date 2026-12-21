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
    LogQuery, LogSource, MetricQuery, MetricSource, Selector, Series, TelemetryFactory,
    TelemetryLog,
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
    pub default_logs: Option<String>,
    pub default_metrics: Option<String>,
}

pub struct Telemetry {
    catalog: Catalog,
    logs: BTreeMap<String, Box<dyn LogSource>>,
    metrics: BTreeMap<String, Box<dyn MetricSource>>,
    default_logs: Option<String>,
    default_metrics: Option<String>,
}

/// The limits of one query (§13: light and fast).
const MAX_LINES: u32 = 5000;
const MAX_RANGE_SECS: u64 = 7 * 24 * 3600;
const MAX_POINTS: u64 = 1500;

impl Telemetry {
    /// Builds each source of `observability` with its adapter. A source whose adapter this binary doesn't have, or
    /// whose block is wrong, is left out with a warning: telemetry never stops anything (§4.7).
    pub fn new(scenario: &Scenario, registry: &TelemetryRegistry) -> (Self, Vec<String>) {
        let mut warnings = vec![];
        let obs = &scenario.observability;
        let presets = obs
            .get("presets")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut logs = BTreeMap::new();
        let mut metrics = BTreeMap::new();
        let (mut default_logs, mut default_metrics) = (None, None);
        for signal in ["logs", "metrics"] {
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
                } else {
                    factory.metrics(name, settings, &presets).map(|r| {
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
        (
            Self {
                catalog: scenario.catalog.clone(),
                logs,
                metrics,
                default_logs,
                default_metrics,
            },
            warnings,
        )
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
            default_logs: self.default_logs.clone(),
            default_metrics: self.default_metrics.clone(),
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
        let range = range_secs.clamp(60, MAX_RANGE_SECS);
        // never more than MAX_POINTS per series
        let step = step_secs
            .unwrap_or(0)
            .max(range.div_ceil(MAX_POINTS))
            .max(15);
        source.query(&MetricQuery {
            selector: selector(s),
            preset: preset.to_owned(),
            range_secs: range,
            step_secs: step,
        })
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

/// A service's OpenTelemetry identity (§7.2).
pub fn selector(s: &Service) -> Selector {
    let obs = s
        .observability
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut attributes = BTreeMap::new();
    if let Some(Value::Object(a)) = obs.get("attributes") {
        for (k, v) in a {
            if let Some(v) = v.as_str() {
                attributes.insert(k.clone(), v.to_owned());
            }
        }
    }
    let name = obs
        .get("service")
        .and_then(Value::as_str)
        .map_or_else(|| s.id.name.clone(), str::to_owned);
    attributes.insert("service.name".into(), name);
    Selector { attributes }
}
