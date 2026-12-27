//! The links to the tools people look at the telemetry with (docs/OVERSIGHT.md §7.7): from the block of `ui` and the store a tool reads,
//! the address that opens it already on a service, or on a trace. Pure: nothing here asks a tool for anything, nor knows a credential.
//!
//! - `grafana`: its Explore, over the data sources of `datasources`.
//! - `vmui`: the pages of VictoriaMetrics, VictoriaLogs and VictoriaTraces.
//! - `jaeger-ui`, `openobserve-ui`, `signoz-ui`.
//! - `kibana`, `opensearch-dashboards`: Discover, over the data views of `dataViews`.
//! - `web`: any other, by the template of its addresses.
//!
//! `url` is the one the browser reaches, not the one of the network of the containers; `title` calls the tool in another way.
mod discover;
mod grafana;
mod openobserve;
mod pages;
mod signoz;
mod text;
mod web;

use std::collections::BTreeMap;

use oversight_application::{LinkQuery, Store, TelemetryFactory, UiLinks};
use serde_json::{Map, Value};

/// Writes the addresses of a tool.
trait Tool: Send + Sync {
    fn service(&self, q: &LinkQuery) -> Option<String>;
    fn trace(&self, _store: &Store, _id: &str) -> Option<String> {
        None
    }
}

type Build = fn(&Block) -> Result<Box<dyn Tool>, String>;

/// Builds a tool from its block of `ui`.
pub struct UiFactory {
    adapter: &'static str,
    title: &'static str,
    build: Build,
}

impl UiFactory {
    pub fn grafana() -> Self {
        Self::of("grafana", "Grafana", grafana::build)
    }

    pub fn vmui() -> Self {
        Self::of("vmui", "VMUI", pages::vmui)
    }

    pub fn jaeger() -> Self {
        Self::of("jaeger-ui", "Jaeger", pages::jaeger)
    }

    pub fn kibana() -> Self {
        Self::of("kibana", "Kibana", discover::kibana)
    }

    pub fn opensearch_dashboards() -> Self {
        Self::of(
            "opensearch-dashboards",
            "OpenSearch Dashboards",
            discover::opensearch_dashboards,
        )
    }

    pub fn openobserve() -> Self {
        Self::of("openobserve-ui", "OpenObserve", openobserve::build)
    }

    pub fn signoz() -> Self {
        Self::of("signoz-ui", "SigNoz", signoz::build)
    }

    pub fn web() -> Self {
        Self::of("web", "Web", web::build)
    }

    fn of(adapter: &'static str, title: &'static str, build: Build) -> Self {
        Self {
            adapter,
            title,
            build,
        }
    }
}

struct Ui {
    title: String,
    tool: Box<dyn Tool>,
}

impl UiLinks for Ui {
    fn title(&self) -> &str {
        &self.title
    }

    fn service(&self, q: &LinkQuery) -> Option<String> {
        self.tool.service(q)
    }

    fn trace(&self, store: &Store, trace_id: &str) -> Option<String> {
        self.tool.trace(store, trace_id)
    }
}

impl TelemetryFactory for UiFactory {
    fn adapter(&self) -> &'static str {
        self.adapter
    }

    fn ui(
        &self,
        _name: &str,
        settings: &Map<String, Value>,
    ) -> Option<Result<Box<dyn UiLinks>, String>> {
        let block = Block(settings);
        Some((self.build)(&block).map(|tool| {
            Box::new(Ui {
                title: block.text("title").unwrap_or(self.title).to_owned(),
                tool,
            }) as Box<dyn UiLinks>
        }))
    }
}

/// The block of a tool.
struct Block<'a>(&'a Map<String, Value>);

impl Block<'_> {
    /// A text; an empty one isn't there: it is a variable without a value.
    fn text(&self, key: &str) -> Option<&str> {
        let text = self.0.get(key).and_then(Value::as_str);
        text.filter(|t| !t.is_empty())
    }

    /// An address of the web, without its last bar.
    fn address(&self, key: &str) -> Result<Option<String>, String> {
        match self.text(key) {
            None => Ok(None),
            Some(url) if web_address(url) => Ok(Some(url.trim_end_matches('/').to_owned())),
            Some(url) => Err(format!("{key} `{url}`: http://host:port")),
        }
    }

    fn url(&self) -> Result<String, String> {
        self.address("url")?
            .ok_or_else(|| "url: the address the browser opens it by".to_owned())
    }

    fn texts(&self, key: &str) -> BTreeMap<String, String> {
        let map = self.0.get(key).and_then(Value::as_object);
        map.into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .collect()
    }
}

fn web_address(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}
