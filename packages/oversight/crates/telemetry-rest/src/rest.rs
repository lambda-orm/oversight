//! What the adapters of this crate share: where an API is, and asking it for a JSON.
use std::time::Duration;

use oversight_application::{AppError, AppResult};
use serde_json::{Map, Value};

pub(crate) struct Rest {
    name: String,
    url: String,
    headers: Vec<(String, String)>,
    agent: ureq::Agent,
}

/// An answer: its status and its body.
pub(crate) struct Answer {
    pub status: u16,
    pub body: String,
}

impl Rest {
    /// From the block of a source; `own`: the keys of its adapter besides the ones every one has.
    pub fn from(
        name: &str,
        s: &Map<String, Value>,
        default_url: &str,
        own: &[&str],
    ) -> Result<Self, String> {
        let known = ["adapter", "url", "headers", "timeout", "default"];
        if let Some(key) = s
            .keys()
            .find(|k| !known.contains(&k.as_str()) && !own.contains(&k.as_str()))
        {
            let mut has = vec!["url", "headers", "timeout"];
            has.extend(own);
            return Err(format!("`{key}`: it has {}", has.join(", ")));
        }
        let url = s.get("url").and_then(Value::as_str).unwrap_or(default_url);
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(format!("url `{url}`: http://host:port"));
        }
        let timeout = match s.get("timeout") {
            None => Duration::from_secs(10),
            Some(v) => oversight_application::duration(v)
                .ok_or_else(|| format!("timeout `{v}`: 10s, 1m"))?,
        };
        let headers = s
            .get("headers")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        Ok(Self {
            name: name.to_owned(),
            url: url.trim_end_matches('/').to_owned(),
            headers,
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(timeout))
                .http_status_as_error(false)
                .build()
                .into(),
        })
    }

    pub fn failed(&self, why: &str) -> AppError {
        let why: String = why.chars().take(300).collect();
        AppError::Platform(format!("{}: {}", self.name, why.trim()))
    }

    pub fn get(&self, path: &str, query: &[(&str, String)]) -> AppResult<Answer> {
        let mut request = self.agent.get(format!("{}{path}", self.url));
        for (k, v) in &self.headers {
            request = request.header(k, v);
        }
        for (k, v) in query {
            request = request.query(k, v);
        }
        self.answered(request.call())
    }

    pub fn post(&self, path: &str, kind: &str, body: &Value) -> AppResult<Answer> {
        let mut request = self
            .agent
            .post(format!("{}{path}", self.url))
            .header("Content-Type", kind);
        for (k, v) in &self.headers {
            request = request.header(k, v);
        }
        self.answered(request.send(body.to_string()))
    }

    fn answered(
        &self,
        answer: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> AppResult<Answer> {
        let mut answer = answer.map_err(|e| self.failed(&e.to_string()))?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(256 << 20)
            .read_to_string()
            .map_err(|e| self.failed(&e.to_string()))?;
        Ok(Answer { status, body })
    }

    /// The JSON of an answer that is right.
    pub fn json(&self, answer: Answer) -> AppResult<Value> {
        if answer.status != 200 {
            return Err(self.failed(&format!("{} {}", answer.status, answer.body)));
        }
        serde_json::from_str(&answer.body).map_err(|e| self.failed(&e.to_string()))
    }
}

/// A moment, from its unix seconds.
pub(crate) fn rfc3339(secs: i64) -> String {
    jiff::Timestamp::from_second(secs)
        .map(|t| t.to_string())
        .unwrap_or_default()
}
