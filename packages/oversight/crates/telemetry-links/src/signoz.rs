//! SigNoz: the page of the service for its metrics, and the explorers of logs and of traces.
use oversight_application::{LinkQuery, Selector, Signal, Store};
use serde_json::{Value, json};

use crate::text::{encoded, range, sql};
use crate::{Block, Tool};

struct Signoz(String);

pub fn build(b: &Block) -> Result<Box<dyn Tool>, String> {
    Ok(Box::new(Signoz(b.url()?)))
}

/// The query of an explorer.
fn query(signal: Signal, selector: &Selector) -> Value {
    let found: Vec<String> = selector
        .attributes
        .iter()
        .map(|(k, v)| format!("{k} = {}", sql(v).replace("''", "\\'")))
        .collect();
    json!({
        "id": "oversight",
        "queryType": "builder",
        "unit": "",
        "promql": [],
        "clickhouse_sql": [],
        "builder": {
            "queryFormulas": [],
            "queryTraceOperator": [],
            "queryData": [{
                "dataSource": signal.name(),
                "queryName": "A",
                "expression": "A",
                "aggregateOperator": "noop",
                "aggregateAttribute": { "id": "------false", "dataType": "string", "key": "", "type": "" },
                "aggregations": [{ "expression": "count() " }],
                "timeAggregation": "rate",
                "spaceAggregation": "sum",
                "reduceTo": "avg",
                "filter": { "expression": found.join(" AND ") },
                "filters": { "items": [], "op": "AND" },
                "functions": [],
                "having": [],
                "groupBy": [],
                "orderBy": [{ "columnName": "timestamp", "order": "desc" }],
                "legend": "",
                "limit": null,
                "stepInterval": null,
                "disabled": false
            }]
        }
    })
}

impl Tool for Signoz {
    fn service(&self, q: &LinkQuery) -> Option<String> {
        let name = q.selector.attributes.get("service.name")?;
        let url = &self.0;
        let since = range(q.since_secs);
        let page = match q.signal {
            // its metrics are read as the ones of Prometheus; its page is of what it traces
            Signal::Metrics => {
                return Some(format!(
                    "{url}/services/{}?relativeTime={since}",
                    encoded(name)
                ));
            }
            Signal::Logs => "logs/logs-explorer",
            Signal::Traces => "traces-explorer",
        };
        if q.store.adapter != "signoz" {
            return None;
        }
        // the page decodes it once more than its address
        let query = encoded(&encoded(&query(q.signal, q.selector).to_string()));
        Some(format!(
            "{url}/{page}?compositeQuery={query}&relativeTime={since}"
        ))
    }

    fn trace(&self, store: &Store, id: &str) -> Option<String> {
        (store.adapter == "signoz").then(|| format!("{}/trace/{id}", self.0))
    }
}
