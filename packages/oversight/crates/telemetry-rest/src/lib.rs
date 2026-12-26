//! The stores and the tools of telemetry whose API has no language to write: only paths and parameters (docs/OVERSIGHT.md §7.3).
//! The ones that have one (PromQL, LogQL, SQL…) go by λORM, in oversight-telemetry-lambdaorm.
//!
//! - `jaeger`: traces, of Jaeger, Quickwit and GreptimeDB.
//! - `alertmanager`: the alerts of Alertmanager and of Grafana.
//! - `netdata`: the metrics of hosts and containers, and the alerts, of Netdata.
//! - `signoz`: the logs, the traces and the alerts of SigNoz.
//! - `zabbix`: the metrics of hosts, and the alerts, of Zabbix.
//!
//! The keys every one has: `url`, `headers` (an empty value is left out) and `timeout` (default 10 s).
mod alertmanager;
mod jaeger;
mod netdata;
mod rest;
mod signoz;
mod zabbix;

pub use alertmanager::AlertmanagerFactory;
pub use jaeger::JaegerFactory;
pub use netdata::NetdataFactory;
pub use signoz::SignozFactory;
pub use zabbix::ZabbixFactory;
