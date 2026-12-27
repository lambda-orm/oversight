//! Kibana and OpenSearch Dashboards: Discover, over the data view of each signal, by its id in `dataViews` (`logs`, `metrics`, `traces`);
//! without it, over the one by default.
use std::collections::BTreeMap;

use oversight_application::{LinkQuery, Signal, Store};

use crate::text::{conditions, encoded, field, quoted, range};
use crate::{Block, Tool};

#[derive(Clone, Copy, PartialEq)]
enum Flavor {
    Kibana,
    OpenSearch,
}

struct Discover {
    url: String,
    flavor: Flavor,
    views: BTreeMap<String, String>,
}

pub fn kibana(b: &Block) -> Result<Box<dyn Tool>, String> {
    discover(b, Flavor::Kibana)
}

pub fn opensearch_dashboards(b: &Block) -> Result<Box<dyn Tool>, String> {
    discover(b, Flavor::OpenSearch)
}

fn discover(b: &Block, flavor: Flavor) -> Result<Box<dyn Tool>, String> {
    Ok(Box::new(Discover {
        url: b.url()?,
        flavor,
        views: b.texts("dataViews"),
    }))
}

/// A text of rison, what the address of both is written in.
fn rison(text: &str) -> String {
    format!("'{}'", text.replace('!', "!!").replace('\'', "!'"))
}

impl Discover {
    fn stores(&self) -> &'static str {
        match self.flavor {
            Flavor::Kibana => "elasticsearch",
            Flavor::OpenSearch => "opensearch",
        }
    }

    fn open(&self, signal: Signal, query: &str, since: &str) -> String {
        let view = self.views.get(signal.name()).filter(|v| !v.is_empty());
        let view = view.map(|v| rison(v));
        let time = encoded(&format!("(time:(from:now-{since},to:now))"));
        let query = format!("query:(language:kuery,query:{})", rison(query));
        match self.flavor {
            Flavor::Kibana => {
                let source = view.map_or_else(String::new, |v| {
                    format!("dataSource:(dataViewId:{v},type:dataView),")
                });
                let state = encoded(&format!("({source}{query})"));
                format!("{}/app/discover#/?_g={time}&_a={state}", self.url)
            }
            Flavor::OpenSearch => {
                let index = view.map_or_else(String::new, |v| format!("indexPattern:{v},"));
                let state = encoded(&format!(
                    "(discover:(columns:!(_source),sort:!()),metadata:({index}view:discover))"
                ));
                let query = encoded(&format!("({query})"));
                format!(
                    "{}/app/data-explorer/discover#?_g={time}&_a={state}&_q={query}",
                    self.url
                )
            }
        }
    }
}

impl Tool for Discover {
    fn service(&self, q: &LinkQuery) -> Option<String> {
        if q.store.adapter != self.stores() {
            return None;
        }
        // the names the Collector's exporters write; its metrics in ECS have no prefix
        let prefix = match (self.flavor, q.signal) {
            (Flavor::Kibana, Signal::Metrics) => "",
            (Flavor::Kibana, _) => "Resource.",
            (Flavor::OpenSearch, _) => "resource.",
        };
        let found = conditions(
            q.store,
            q.selector,
            |a| format!("{prefix}{a}"),
            |k, v| format!("{k}:{}", quoted(v)),
        );
        Some(self.open(q.signal, &found.join(" and "), &range(q.since_secs)))
    }

    fn trace(&self, store: &Store, id: &str) -> Option<String> {
        if store.adapter != self.stores() {
            return None;
        }
        let name = field(store, "trace.id", |_| {
            match self.flavor {
                Flavor::Kibana => "TraceId",
                Flavor::OpenSearch => "traceId",
            }
            .to_owned()
        });
        Some(self.open(Signal::Traces, &format!("{name}:{}", quoted(id)), "7d"))
    }
}
