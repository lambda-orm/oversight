//! Telemetry by λORM (docs/OVERSIGHT.md §7.3): one domain (`Logs`, `Traces`, `Spans` and the metrics the scenario
//! describes) and one query for every backend; λORM's dialect of each one writes its language (PromQL, LogQL, TraceQL,
//! LogsQL). No native query goes through.
//!
//! A source's block (§7.1): `url`, `headers` (an empty value is left out), `timeout` (default 10 s), `fields` (what each
//! OpenTelemetry attribute is called in the backend), `scope` (labels always in the filter), and the keys of its signal
//! (`logs`, `metrics`, `traces`).
mod logs;
mod metrics;
mod traces;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use h3lp::Value;
use lambdaorm::{Orm, QueryOptions};
use oversight_application::{AppError, AppResult, Selector};
use serde_json::{Map, Value as Json, json};
use tokio::runtime::Runtime;

pub use logs::LogsFactory;
pub use metrics::MetricsFactory;
pub use traces::TracesFactory;

const STAGE: &str = "default";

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
        Ok(Self {
            name: name.to_owned(),
            dialect,
            connection: json!({
                "url": url.trim_end_matches('/'),
                "headers": headers,
                "timeout": u64::try_from(timeout.as_millis()).unwrap_or(10_000),
            }),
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
        let identity: Vec<(String, String)> = attributes
            .iter()
            .map(|a| (property(a), self.field(a)))
            .chain(self.scope.keys().map(|k| (scoped(k), k.clone())))
            .collect();
        let mut domain = vec![];
        let mut mappings = vec![];
        for entity in &self.entities {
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
        let orm = self.orm(selector)?;
        let data = Value::from_json(&Json::Object(data).to_string())
            .map_err(|e| self.failed(&e.to_string()))?;
        let rows = runtime()?
            .block_on(orm.execute(query, data, &QueryOptions::stage(STAGE)))
            .map_err(|e| self.failed(&e.to_string()))?;
        Ok(rows.as_list().map(<[Value]>::to_vec).unwrap_or_default())
    }

    fn failed(&self, why: &str) -> AppError {
        let why: String = why.chars().take(300).collect();
        AppError::Platform(format!("{}: {}", self.name, why.trim()))
    }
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

/// `10s`, `1m`, `500ms`, `2h`, or a number of seconds.
fn duration(v: &Json) -> Option<Duration> {
    if let Some(n) = v.as_u64() {
        return Some(Duration::from_secs(n));
    }
    let t = v.as_str()?.trim();
    let (num, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
    let n: u64 = num.parse().ok()?;
    match unit {
        "ms" => Some(Duration::from_millis(n)),
        "s" => Some(Duration::from_secs(n)),
        "m" => Some(Duration::from_secs(n * 60)),
        "h" => Some(Duration::from_secs(n * 3600)),
        _ => None,
    }
}

/// Unix milliseconds, `secs` ago.
fn ago(secs: u64) -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let then = now.saturating_sub(Duration::from_secs(secs));
    u64::try_from(then.as_millis()).unwrap_or(u64::MAX)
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
    let t: jiff::Timestamp = row.get(key)?.as_str()?.parse().ok()?;
    Some(t.as_microsecond() as f64 / 1000.0)
}

/// A json column as texts.
fn texts(row: &Value, key: &str) -> BTreeMap<String, String> {
    row.get(key)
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
