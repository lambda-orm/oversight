//! The arguments of a call, checked against the tool's schema: a wrong one is told, never ignored, so an agent that
//! misspells `limit` doesn't believe it was heard.
use oversight_application::{AppError, AppResult};
use serde_json::{Map, Value};

use super::Tool;

pub struct Args(Map<String, Value>);

impl Args {
    pub fn checked(tool: &Tool, given: &Value) -> AppResult<Self> {
        let wrong = |why: String| AppError::Invalid(format!("{}: {why}", tool.name));
        let Some(given) = given.as_object() else {
            return Err(wrong("the arguments are an object".into()));
        };
        let mut out = Map::new();
        for (name, value) in given {
            let Some(schema) = tool.properties.get(name) else {
                let known: Vec<&str> = tool
                    .properties
                    .as_object()
                    .into_iter()
                    .flat_map(|p| p.keys().map(String::as_str))
                    .collect();
                return Err(wrong(format!(
                    "no argument `{name}` (it takes: {})",
                    known.join(", ")
                )));
            };
            if value.is_null() {
                continue;
            }
            let kind = schema.get("type").and_then(Value::as_str).unwrap_or("any");
            if !fits(kind, value) {
                return Err(wrong(format!("`{name}` is of type {kind}")));
            }
            out.insert(name.clone(), value.clone());
        }
        for name in tool.required {
            let empty = out
                .get(*name)
                .is_none_or(|v| v.as_str().is_some_and(|t| t.trim().is_empty()));
            if empty {
                return Err(wrong(format!("`{name}` is needed")));
            }
        }
        Ok(Self(out))
    }

    pub fn value(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    /// A text that isn't empty.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.value(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    }

    /// A text the tool can't do without (`Tool::required`).
    pub fn needed(&self, name: &str) -> AppResult<&str> {
        self.text(name)
            .ok_or_else(|| AppError::Invalid(format!("`{name}` is needed")))
    }

    pub fn number(&self, name: &str) -> Option<u64> {
        self.value(name).and_then(Value::as_u64)
    }

    /// A number as the use cases take a count; one that doesn't fit is the most, which they limit.
    pub fn count(&self, name: &str, default: u32) -> u32 {
        self.number(name)
            .map_or(default, |n| u32::try_from(n).unwrap_or(u32::MAX))
    }

    pub fn flag(&self, name: &str) -> bool {
        self.value(name).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn texts(&self, name: &str) -> Vec<String> {
        self.value(name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    }
}

fn fits(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "integer" => value.is_u64(),
        "boolean" => value.is_boolean(),
        "object" => value.is_object(),
        "array" => value
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_string)),
        _ => true,
    }
}
