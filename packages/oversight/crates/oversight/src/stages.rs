//! The stages one process serves (docs/OVERSIGHT.md §4.9): each one is loaded as a scenario of its own, and is asked for by the
//! path, `/stages/{stage}/v1/…`; without it, it is the default one. One that can't be loaded says so and doesn't keep the others
//! from answering.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use oversight_config::{Failed, StageInfo};
use serde_json::{Value, json};

use crate::auth::Auth;

/// What is served of a stage, with who may ask for it.
pub trait Guarded {
    fn auth(&self) -> &Auth;
}

/// A stage that couldn't be loaded.
#[derive(Default)]
pub struct Broken {
    pub errors: Vec<String>,
    /// Who may ask for it, when that could be read.
    auth: Option<Auth>,
}

impl From<Vec<String>> for Broken {
    fn from(errors: Vec<String>) -> Self {
        Self { errors, auth: None }
    }
}

impl From<Failed> for Broken {
    fn from(f: Failed) -> Self {
        Self {
            errors: f.errors.iter().map(ToString::to_string).collect(),
            auth: f.auth.as_ref().and_then(|a| Auth::from(a).ok()),
        }
    }
}

pub struct Stages<T> {
    pub list: Vec<StageInfo>,
    all: BTreeMap<String, Result<Arc<T>, Broken>>,
}

impl<T: Guarded> Stages<T> {
    /// Loads every stage: `read` gives what is served of one, and its warnings. It fails only if there is none left.
    pub fn load(
        config: &Path,
        read: impl Fn(&StageInfo) -> Result<(T, Vec<String>), Broken>,
    ) -> Result<Self, Vec<String>> {
        let list = oversight_config::stages(config, &crate::options())
            .map_err(|f| f.errors.iter().map(ToString::to_string).collect::<Vec<_>>())?;
        let mut said = BTreeSet::new();
        let mut all = BTreeMap::new();
        for stage in &list {
            let loaded = read(stage).map(|(served, warnings)| {
                // most are of every stage
                for w in warnings {
                    if said.insert(w.clone()) {
                        eprintln!("warning: {w}");
                    }
                }
                Arc::new(served)
            });
            all.insert(stage.name.clone(), loaded);
        }
        let stages = Self { list, all };
        if stages.all.values().all(Result::is_err) {
            return Err(stages.errors().into_iter().map(|(_, e)| e).collect());
        }
        for (stage, e) in stages.errors() {
            eprintln!("error: stage {stage}: {e}");
        }
        Ok(stages)
    }

    /// Why the ones that couldn't be loaded weren't: stage and error.
    pub fn errors(&self) -> Vec<(&str, String)> {
        let broken = self
            .all
            .iter()
            .filter_map(|(name, s)| Some((name, s.as_ref().err()?)));
        broken
            .flat_map(|(name, b)| b.errors.iter().map(move |e| (name.as_str(), e.clone())))
            .collect()
    }

    fn default(&self) -> &str {
        let default = self.list.iter().find(|s| s.default);
        default.map_or(oversight_config::DEFAULT_STAGE, |s| s.name.as_str())
    }

    /// The stage of a request, or how it is answered without it. Why it couldn't be loaded isn't told to anybody.
    pub fn get(&self, name: Option<&str>) -> Result<Arc<T>, (u16, Value)> {
        let name = name.unwrap_or_else(|| self.default());
        match self.all.get(name) {
            Some(Ok(served)) => Ok(Arc::clone(served)),
            Some(Err(_)) => {
                let why =
                    format!("the stage `{name}` couldn't be loaded: the log of oversight says why");
                Err((503, json!({ "error": why })))
            }
            None => Err((404, json!({ "error": format!("no stage `{name}`") }))),
        }
    }

    fn auth(&self, name: &str) -> Option<&Auth> {
        match self.all.get(name)? {
            Ok(served) => Some(served.auth()),
            Err(broken) => broken.auth.as_ref(),
        }
    }

    /// Whether a credential has `admin` in every stage: a source is of all of them. One whose credentials can't be read says no.
    pub fn admin(&self, authorization: Option<&str>) -> bool {
        self.list.iter().all(|s| {
            let caller = self
                .auth(&s.name)
                .and_then(|a| a.caller(authorization).ok());
            caller.is_some_and(|c| c.may("admin"))
        })
    }

    /// `GET /v1/stages`: the ones the credential may read.
    pub fn told(&self, authorization: Option<&str>) -> (u16, Value) {
        let mut refused = (403, "this credential may not read".to_owned());
        let mut told = vec![];
        for s in &self.list {
            let Some(auth) = self.auth(&s.name) else {
                continue;
            };
            let caller = match auth.caller(authorization) {
                Ok(c) => c,
                Err(r) => {
                    refused = (r.0, r.1);
                    continue;
                }
            };
            if !caller.may("read") {
                continue;
            }
            let error = self
                .all
                .get(&s.name)
                .and_then(|x| x.as_ref().err())
                .map(|b| {
                    if caller.may("admin") {
                        b.errors.join("; ")
                    } else {
                        "it couldn't be loaded".to_owned()
                    }
                });
            told.push(json!({
                "name": s.name, "title": s.title, "description": s.description,
                "sources": s.sources, "default": s.default, "error": error,
            }));
        }
        if told.is_empty() {
            (refused.0, json!({ "error": refused.1 }))
        } else {
            (200, json!({ "stages": told }))
        }
    }
}

/// The stage a URL names, and the rest of it.
pub fn split(url: &str) -> (Option<String>, &str) {
    let Some(rest) = url.strip_prefix("/stages/") else {
        return (None, url);
    };
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    (Some(crate::serve::decode(&rest[..end])), &rest[end..])
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn a_path_names_its_stage() {
        assert_eq!(split("/v1/status?view=a"), (None, "/v1/status?view=a"));
        let (stage, rest) = split("/stages/pro%64/v1/services/a%2Fb?x=1");
        assert_eq!(
            (stage.as_deref(), rest),
            (Some("prod"), "/v1/services/a%2Fb?x=1")
        );
        assert_eq!(split("/stages/prod").1, "");
    }
}
