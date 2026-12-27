//! The tools with a page by signal: the ones of Victoria and Jaeger.
use oversight_application::{LinkQuery, Signal, Store};

use crate::text::{conditions, encoded, labels, logsql, offered, quoted, range};
use crate::{Block, Tool};

/// The ranges VictoriaLogs and VictoriaTraces open by their name: with any other they stay in the last five minutes.
const NAMED: [(u64, &str); 10] = [
    (300, "last_5_minutes"),
    (900, "last_15_minutes"),
    (1800, "last_30_minutes"),
    (3600, "last_1_hour"),
    (10_800, "last_3_hours"),
    (21_600, "last_6_hours"),
    (43_200, "last_12_hours"),
    (86_400, "last_24_hours"),
    (172_800, "last_2_days"),
    (604_800, "last_7_days"),
];

/// `url`, the page of VictoriaMetrics; `logs`, the one of VictoriaLogs; `traces`, the one of VictoriaTraces.
struct Vmui {
    metrics: String,
    logs: Option<String>,
    traces: Option<String>,
}

pub fn vmui(b: &Block) -> Result<Box<dyn Tool>, String> {
    Ok(Box::new(Vmui {
        metrics: b.url()?,
        logs: b.address("logs")?,
        traces: b.address("traces")?,
    }))
}

impl Tool for Vmui {
    fn service(&self, q: &LinkQuery) -> Option<String> {
        let (store, of) = (q.store, q.selector);
        let named = offered(q.since_secs, &NAMED);
        Some(match (q.signal, store.adapter.as_str()) {
            (Signal::Metrics, "victoriametrics") => format!(
                "{}/#/?g0.expr={}&g0.range_input={}&g0.tab=0",
                self.metrics,
                encoded(&labels(store, of)),
                range(q.since_secs)
            ),
            (Signal::Logs, "victorialogs") => format!(
                "{}/#/?query={}&g0.relative_time={named}",
                self.logs.as_ref()?,
                encoded(&logsql(store, of))
            ),
            (Signal::Traces, "victoriatraces") => {
                // `resource.service.name` is Tempo's name of it, that its API has
                let query = conditions(store, of, str::to_owned, |k, v| {
                    let name = k.strip_prefix("resource.").unwrap_or(k);
                    format!(
                        "{}:={}",
                        quoted(&format!("resource_attr:{name}")),
                        quoted(v)
                    )
                });
                format!(
                    "{}/#/?logsql_query={}&g0.relative_time={named}",
                    self.traces.as_ref()?,
                    encoded(&query.join(" "))
                )
            }
            _ => return None,
        })
    }

    fn trace(&self, store: &Store, id: &str) -> Option<String> {
        let url = self.traces.as_ref()?;
        (store.adapter == "victoriatraces").then(|| format!("{url}/#/trace?trace_id={id}"))
    }
}

struct Jaeger(String);

pub fn jaeger(b: &Block) -> Result<Box<dyn Tool>, String> {
    Ok(Box::new(Jaeger(b.url()?)))
}

impl Tool for Jaeger {
    fn service(&self, q: &LinkQuery) -> Option<String> {
        let name = q.selector.attributes.get("service.name")?;
        (q.signal == Signal::Traces).then(|| {
            format!(
                "{}/search?service={}&lookback={}&limit=20",
                self.0,
                encoded(name),
                range(q.since_secs)
            )
        })
    }

    fn trace(&self, _: &Store, id: &str) -> Option<String> {
        Some(format!("{}/trace/{id}", self.0))
    }
}
