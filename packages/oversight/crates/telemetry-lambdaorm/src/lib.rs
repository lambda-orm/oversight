//! Telemetry by λORM (docs/OVERSIGHT.md §7.3): one domain (`Logs`, `Traces`, `Spans` and the metrics the scenario
//! describes) and one query for every backend; λORM's dialect of each one writes its language (PromQL, LogQL, TraceQL,
//! LogsQL). No native query goes through.
//!
//! A source's block (§7.1): `url`, `headers` (an empty value is left out), `timeout` (default 10 s), `fields` (what each
//! OpenTelemetry attribute is called in the backend), `scope` (labels always in the filter), and the keys of its signal
//! (`logs`, `metrics`, `traces`).
//!
//! Two families: the backends made for telemetry, whose dialect has traces, labels and rates (`metrics`, `traces`), and the
//! stores of rows, Elasticsearch, OpenSearch and InfluxDB 3, that only filter, sort and group: `samples` works out the rates and the
//! quantiles over what the engine groups, and `spans` the traces over their spans. `logs` is for both. Those take also
//! what their connection needs: `user`, `password` and `apiKey` (Elasticsearch, OpenSearch), `database` and `token` (InfluxDB).
mod logs;
mod metrics;
mod samples;
mod spans;
mod store;
mod traces;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use h3lp::Value;
use lambdaorm::{Orm, QueryOptions};
use oversight_application::{AppError, AppResult, Selector, duration};
use serde_json::{Map, Value as Json, json};
use tokio::runtime::Runtime;

pub use logs::LogsFactory;
pub use metrics::MetricsFactory;
use samples::SamplesFactory;
use spans::SpansFactory;
pub use store::{OpenObserveFactory, StoreFactory};
pub use traces::TracesFactory;

const STAGE: &str = "default";
/// The property of [`Property::row`].
const ROW: &str = "row";
/// The queries a source is asked for at the same time.
const AT_ONCE: usize = 12;

/// The runtime λORM's requests run on: shared by every source, and the callers' threads wait on it.
fn runtime() -> AppResult<&'static Runtime> {
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("telemetry")
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| AppError::Platform(format!("telemetry runtime: {e}")))
}

/// A property of an entity: its name in the queries, its type and what it's in the backend.
struct Property {
    name: String,
    kind: &'static str,
    mapping: Option<String>,
}

impl Property {
    fn new(name: &str, kind: &'static str, mapping: &str) -> Self {
        Self {
            name: name.to_owned(),
            kind,
            mapping: Some(mapping.to_owned()),
        }
    }

    /// The key of a row in a store that has none: with the identity as the key, λORM would read one row by it.
    fn row() -> Self {
        Self::new(ROW, "string", "_row")
    }

    /// One the dialect knows by its type or its name (the time).
    fn known(name: &str, kind: &'static str) -> Self {
        Self {
            name: name.to_owned(),
            kind,
            mapping: None,
        }
    }
}

/// An entity of the domain of a source, without the properties of the identity.
struct Entity {
    name: String,
    mapping: Option<String>,
    /// Its key, when it isn't the identity.
    key: Vec<&'static str>,
    properties: Vec<Property>,
    /// What an attribute is called in this entity, when it isn't as in the rest of the source.
    fields: BTreeMap<String, String>,
}

/// How an attribute with no name in `fields` is called.
#[derive(Clone, Copy)]
enum Naming {
    /// `service_name`.
    Underscores,
    /// `service.name`.
    Same,
    /// `resource.service.name`.
    Resource,
    /// `Resource.service.name`: the Collector's elasticsearch exporter with `mapping: { mode: none, dedot: false }`.
    Exported,
    /// The service by itself, `service_name`, and the rest inside of the resource: `resource_attributes.host.name`.
    Apart,
    /// `service_name`, and the rest of the resource with `service_` before: `service_host_name`.
    Service,
}

impl Naming {
    /// What the attribute of a span is called.
    fn attribute(self, name: &str) -> String {
        match self {
            Naming::Exported => format!("Attributes.{name}"),
            Naming::Service | Naming::Underscores => name.replace('.', "_"),
            Naming::Same => name.to_owned(),
            Naming::Resource | Naming::Apart => format!("attributes.{name}"),
        }
    }
}

/// Where a source answers, and λORM over it.
struct Source {
    name: String,
    dialect: &'static str,
    connection: Json,
    naming: Naming,
    fields: BTreeMap<String, String>,
    scope: BTreeMap<String, String>,
    entities: Vec<Entity>,
    /// By the attributes the services are found by: one for almost every scenario.
    orms: Mutex<BTreeMap<BTreeSet<String>, Arc<Orm>>>,
}

/// An identity in a query: its condition and its values.
struct Identity {
    filter: String,
    data: Map<String, Json>,
}

impl Source {
    fn from(
        name: &str,
        settings: &Map<String, Json>,
        dialect: &'static str,
        default_url: &str,
        naming: Naming,
    ) -> Result<Self, String> {
        // which streams of OpenObserve
        let kind = (dialect == "OpenObserve").then_some(match naming {
            Naming::Service => "traces",
            _ => "logs",
        });
        let url = settings
            .get("url")
            .and_then(Json::as_str)
            .unwrap_or(default_url);
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(format!("url `{url}`: http://host:port"));
        }
        let timeout = match settings.get("timeout") {
            None => Duration::from_secs(10),
            Some(v) => duration(v).ok_or_else(|| format!("timeout `{v}`: 10s, 1m, 500ms"))?,
        };
        let headers: BTreeMap<String, String> = strings(settings.get("headers"))
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .collect();
        let mut connection = json!({
            "url": url.trim_end_matches('/'),
            "headers": headers,
            "timeout": u64::try_from(timeout.as_millis()).unwrap_or(10_000),
        });
        if let Some(kind) = kind {
            connection["type"] = json!(kind);
        }
        // OpenObserve reads by a range, and a trace is asked for by its id: from the most a search goes back
        if dialect == "OpenObserve" {
            connection["lookback"] = json!("8d");
        }
        for key in [
            "user",
            "password",
            "apiKey",
            "database",
            "token",
            "organization",
        ] {
            if let Some(v) = settings.get(key).and_then(Json::as_str)
                && !v.is_empty()
            {
                connection[key] = json!(v);
            }
        }
        Ok(Self {
            name: name.to_owned(),
            dialect,
            connection,
            naming,
            fields: strings(settings.get("fields")),
            scope: strings(settings.get("scope")),
            entities: vec![],
            orms: Mutex::default(),
        })
    }

    /// What an attribute is called in the backend.
    fn field(&self, attribute: &str) -> String {
        self.fields
            .get(attribute)
            .cloned()
            .unwrap_or_else(|| match self.naming {
                Naming::Underscores => attribute.replace('.', "_"),
                Naming::Same => attribute.to_owned(),
                Naming::Resource => format!("resource.{attribute}"),
                Naming::Exported => format!("Resource.{attribute}"),
                Naming::Service if attribute == "service.name" => "service_name".to_owned(),
                Naming::Service => format!("service_{}", attribute.replace('.', "_")),
                Naming::Apart if attribute == "service.name" => "service_name".to_owned(),
                Naming::Apart => format!("resource_attributes.{attribute}"),
            })
    }

    /// `p.id_service_name == id_service_name && …`, and the values: they're parameters, never text of the query.
    fn identity(&self, selector: &Selector) -> Identity {
        let mut filter = vec![];
        let mut data = Map::new();
        let names = selector.attributes.iter().map(|(k, v)| (property(k), v));
        let scope = self.scope.iter().map(|(k, v)| (scoped(k), v));
        for (name, value) in names.chain(scope) {
            filter.push(format!("p.{name} == {name}"));
            data.insert(name, json!(value));
        }
        Identity {
            filter: filter.join(" && "),
            data,
        }
    }

    /// λORM with the source's entities, their services found by `selector`'s attributes.
    fn orm(&self, selector: &Selector) -> AppResult<Arc<Orm>> {
        let attributes: BTreeSet<String> = selector.attributes.keys().cloned().collect();
        let mut orms = self.orms.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(orm) = orms.get(&attributes) {
            return Ok(orm.clone());
        }
        let orm = Arc::new(self.load(&attributes).map_err(|e| self.failed(&e))?);
        orms.insert(attributes, orm.clone());
        Ok(orm)
    }

    fn load(&self, attributes: &BTreeSet<String>) -> Result<Orm, String> {
        let mut domain = vec![];
        let mut mappings = vec![];
        for entity in &self.entities {
            let named = |a: &String| entity.fields.get(a).cloned();
            let identity: Vec<(String, String)> = attributes
                .iter()
                .map(|a| (property(a), named(a).unwrap_or_else(|| self.field(a))))
                .chain(self.scope.keys().map(|k| (scoped(k), k.clone())))
                .collect();
            let mut key: Vec<&str> = entity.key.clone();
            if key.is_empty() {
                key = identity.iter().map(|(name, _)| name.as_str()).collect();
            }
            let mut properties: Vec<Json> =
                identity.iter().map(|(n, _)| json!({ "name": n })).collect();
            let mut mapped: Vec<Json> = identity
                .iter()
                .map(|(n, m)| json!({ "name": n, "mapping": m }))
                .collect();
            for p in &entity.properties {
                properties.push(json!({ "name": p.name, "type": p.kind }));
                if let Some(m) = &p.mapping {
                    mapped.push(json!({ "name": p.name, "mapping": m }));
                }
            }
            domain
                .push(json!({ "name": entity.name, "primaryKey": key, "properties": properties }));
            let mut mapping = json!({ "name": entity.name, "properties": mapped });
            if let Some(m) = &entity.mapping {
                mapping["mapping"] = json!(m);
            }
            mappings.push(mapping);
        }
        let schema = json!({
            "domain": { "entities": domain },
            "infrastructure": {
                "mappings": [{ "name": "telemetry", "entities": mappings }],
                "sources": [{ "name": "telemetry", "dialect": self.dialect, "mapping": "telemetry",
                    "connection": self.connection }],
                "stages": [{ "name": STAGE, "sources": [{ "name": "telemetry" }] }]
            }
        });
        let schema = serde_json::from_value(schema).map_err(|e| e.to_string())?;
        let mut orm = Orm::new();
        orm.init_schema(schema).map_err(|e| e.to_string())?;
        Ok(orm)
    }

    /// The rows of a query.
    fn read(
        &self,
        selector: &Selector,
        query: &str,
        data: Map<String, Json>,
    ) -> AppResult<Vec<Value>> {
        let mut all = self.read_all(selector, query, vec![data])?;
        Ok(all.pop().unwrap_or_default())
    }

    /// The rows of the same query with each data. A table of InfluxDB doesn't have a column until something comes with it:
    /// the query goes again without it, and one that filters by it has no rows.
    fn read_all(
        &self,
        selector: &Selector,
        query: &str,
        data: Vec<Map<String, Json>>,
    ) -> AppResult<Vec<Vec<Value>>> {
        let mut query = query.to_owned();
        loop {
            let failed = match self.ask(selector, &query, &data) {
                Ok(rows) => return Ok(rows),
                Err(e) => e,
            };
            let Some(column) = missing_column(&failed.to_string()) else {
                return Err(failed);
            };
            let mut properties = self.entities.iter().flat_map(|e| &e.properties);
            let without = properties
                .find(|p| p.mapping.as_ref() == Some(&column) && uses(&query, &p.name))
                .map(|p| query.replace(&format!(", {0}: p.{0}", p.name), ""));
            match without {
                Some(q) if q != query => query = q,
                _ => return Ok(vec![vec![]; data.len()]),
            }
        }
    }

    /// The queries, a few at a time.
    fn ask(
        &self,
        selector: &Selector,
        query: &str,
        data: &[Map<String, Json>],
    ) -> AppResult<Vec<Vec<Value>>> {
        let orm = self.orm(selector)?;
        let mut out = Vec::with_capacity(data.len());
        for some in data.chunks(AT_ONCE) {
            let mut asked = vec![];
            for d in some {
                let d = Value::from_json(&Json::Object(d.clone()).to_string())
                    .map_err(|e| self.failed(&e.to_string()))?;
                let (orm, query) = (orm.clone(), query.to_owned());
                asked.push(runtime()?.spawn(async move {
                    orm.execute(&query, d, &QueryOptions::stage(STAGE))
                        .await
                        .map_err(|e| e.to_string())
                }));
            }
            for one in asked {
                let rows = runtime()?
                    .block_on(one)
                    .map_err(|e| self.failed(&e.to_string()))?
                    .map_err(|e| self.failed(&e))?;
                out.push(rows.as_list().map(<[Value]>::to_vec).unwrap_or_default());
            }
        }
        Ok(out)
    }

    fn failed(&self, why: &str) -> AppError {
        let why: String = why.chars().take(300).collect();
        AppError::Platform(format!("{}: {}", self.name, why.trim()))
    }
}

/// The column of the time in a store of rows.
fn time_column(dialect: &str) -> &'static str {
    match dialect {
        "Elasticsearch" | "OpenSearch" => "@timestamp",
        "Quickwit" => "timestamp_nanos",
        "GreptimeDBHttp" => "timestamp",
        "OpenObserve" => "_timestamp",
        _ => "time",
    }
}

/// The column an error of InfluxDB says a table doesn't have: `No field named "otel.status_code". Valid fields are …`.
fn missing_column(error: &str) -> Option<String> {
    // OpenObserve: `unknown field 'x'`
    if let Some((_, rest)) = error.split_once("unknown field '") {
        return Some(rest.split('\'').next()?.to_owned());
    }
    let rest = error.split_once("No field named ")?.1;
    let name = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => rest.split(['.', ' ']).next()?,
    };
    Some(name.to_owned())
}

/// Whether a query names a property.
fn uses(query: &str, property: &str) -> bool {
    query.split("p.").skip(1).any(|rest| {
        rest.strip_prefix(property)
            .is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    })
}

/// An attribute as a property's name: `service.name` → `id_service_name`.
fn property(attribute: &str) -> String {
    format!("id_{}", identifier(attribute))
}

fn scoped(label: &str) -> String {
    format!("scope_{}", identifier(label))
}

fn identifier(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// A block of texts (`headers`, `fields`, `scope`).
fn strings(v: Option<&Json>) -> BTreeMap<String, String> {
    v.and_then(Json::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| {
            let v = match v {
                Json::String(t) => t.clone(),
                Json::Null => return None,
                other => other.to_string(),
            };
            Some((k.clone(), v))
        })
        .collect()
}

/// Unix milliseconds, `secs` ago.
fn ago(secs: u64) -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let then = now.saturating_sub(Duration::from_secs(secs));
    u64::try_from(then.as_millis()).unwrap_or(u64::MAX)
}

/// The same as the text of an instant: λORM compares again the rows of a store with it, and their times are texts.
fn ago_text(secs: u64) -> String {
    let ms = i64::try_from(ago(secs)).unwrap_or(i64::MAX);
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| format!("{t:.3}"))
        .unwrap_or_default()
}

fn text(row: &Value, key: &str) -> Option<String> {
    row.get(key)
        .filter(|v| !v.is_null())
        .map(|v| v.to_js_string().into_owned())
        .filter(|t| !t.is_empty())
}

/// What isn't a number (NaN) is none.
fn number(row: &Value, key: &str) -> Option<f64> {
    row.get(key)
        .filter(|v| !v.is_null())
        .map(Value::to_number)
        .filter(|n| n.is_finite())
}

/// A time as unix milliseconds: λORM gives a dateTime as ISO 8601, to the millisecond.
fn millis(row: &Value, key: &str) -> Option<f64> {
    row.get(key)?.as_str().and_then(instant)
}

/// A text as unix milliseconds, with its fraction; one without a zone is UTC (InfluxDB's).
fn instant(text: &str) -> Option<f64> {
    let t: jiff::Timestamp = text.parse().or_else(|_| format!("{text}Z").parse()).ok()?;
    Some(t.as_nanosecond() as f64 / 1e6)
}

/// A json column as texts.
/// A store with the resource inside of a column that a filter can't look at has only the service apart: what it is asked
/// for, and the rest of the identity, that is seen in each row (`is_of`).
fn apart(selector: &Selector) -> (Selector, BTreeMap<String, String>) {
    let (asked, rest) = selector
        .attributes
        .clone()
        .into_iter()
        .partition(|(k, _)| k == "service.name");
    (Selector { attributes: asked }, rest)
}

/// Whether nothing in a row says that it is of another.
fn is_of(row: &Value, key: &str, rest: &BTreeMap<String, String>) -> bool {
    if rest.is_empty() {
        return true;
    }
    let has = texts(row, key);
    rest.iter().all(|(k, v)| has.get(k).is_none_or(|h| h == v))
}

fn texts(row: &Value, key: &str) -> BTreeMap<String, String> {
    // a store without a type for it (InfluxDB) has it as its text
    let parsed = row
        .get(key)
        .and_then(Value::as_str)
        .and_then(|t| Value::from_json(t).ok());
    parsed
        .as_ref()
        .or_else(|| row.get(key))
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(h3lp::Map::iter)
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| {
            let text = match v {
                Value::List(_) | Value::Object(_) => v.to_json(),
                v => v.to_js_string().into_owned(),
            };
            (k.to_string(), text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_a_table_does_not_have() {
        let e =
            r#"m: Schema error: No field named "otel.status_code". Valid fields are spans.time"#;
        assert_eq!(missing_column(e).as_deref(), Some("otel.status_code"));
        let e = "m: No field named device_major. Valid fields";
        assert_eq!(missing_column(e).as_deref(), Some("device_major"));
        let e = "OpenObserve m: 400 {\"message\":\"unknown field 'http_route'\"}";
        assert_eq!(missing_column(e).as_deref(), Some("http_route"));
        assert_eq!(missing_column("m: refused"), None);
        assert!(uses("{ a: p.id }", "id") && !uses("{ a: p.id_name }", "id"));
    }

    #[test]
    fn an_instant_keeps_its_digits_and_is_utc() {
        assert_eq!(instant("1970-01-01T00:00:01.000250"), Some(1000.25));
        assert_eq!(instant("1970-01-01T00:00:01.000250000Z"), Some(1000.25));
        assert_eq!(instant("x"), None);
    }
}
