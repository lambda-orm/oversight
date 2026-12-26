//! A store that keeps the three signals under one adapter: `elasticsearch`, `opensearch` and `influxdb`.
use oversight_application::{LogSource, MetricModel, MetricSource, TelemetryFactory, TraceSource};
use serde_json::{Map, Value as Json};

use crate::{LogsFactory, SamplesFactory, SpansFactory};

/// The logs and the traces of OpenObserve. Its metrics are by its API of Prometheus.
pub struct OpenObserveFactory {
    logs: LogsFactory,
    traces: SpansFactory,
}

impl Default for OpenObserveFactory {
    fn default() -> Self {
        Self {
            logs: LogsFactory::openobserve(),
            traces: SpansFactory::openobserve(),
        }
    }
}

impl TelemetryFactory for OpenObserveFactory {
    fn adapter(&self) -> &'static str {
        self.logs.adapter()
    }

    fn logs(
        &self,
        name: &str,
        s: &Map<String, Json>,
    ) -> Option<Result<Box<dyn LogSource>, String>> {
        self.logs.logs(name, s)
    }

    fn traces(
        &self,
        name: &str,
        s: &Map<String, Json>,
    ) -> Option<Result<Box<dyn TraceSource>, String>> {
        self.traces.traces(name, s)
    }
}

pub struct StoreFactory {
    logs: LogsFactory,
    metrics: SamplesFactory,
    traces: SpansFactory,
}

impl StoreFactory {
    pub fn elasticsearch() -> Self {
        Self {
            logs: LogsFactory::elasticsearch(),
            metrics: SamplesFactory::elasticsearch(),
            traces: SpansFactory::elasticsearch(),
        }
    }

    pub fn opensearch() -> Self {
        Self {
            logs: LogsFactory::opensearch(),
            metrics: SamplesFactory::opensearch(),
            traces: SpansFactory::opensearch(),
        }
    }

    pub fn influxdb() -> Self {
        Self {
            logs: LogsFactory::influxdb(),
            metrics: SamplesFactory::influxdb(),
            traces: SpansFactory::influxdb(),
        }
    }
}

impl TelemetryFactory for StoreFactory {
    fn adapter(&self) -> &'static str {
        self.logs.adapter()
    }

    fn logs(
        &self,
        name: &str,
        s: &Map<String, Json>,
    ) -> Option<Result<Box<dyn LogSource>, String>> {
        self.logs.logs(name, s)
    }

    fn metrics(
        &self,
        name: &str,
        s: &Map<String, Json>,
        model: &MetricModel,
    ) -> Option<Result<Box<dyn MetricSource>, String>> {
        self.metrics.metrics(name, s, model)
    }

    fn traces(
        &self,
        name: &str,
        s: &Map<String, Json>,
    ) -> Option<Result<Box<dyn TraceSource>, String>> {
        self.traces.traces(name, s)
    }
}
