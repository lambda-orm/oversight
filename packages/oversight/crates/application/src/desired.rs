//! The desired state (§4.4, §10.1): the instance's state, the services
//! stopped on purpose and the replicas asked for. The reconciliation keeps
//! the platform that way.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::ports::StateStore;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstanceState {
    #[default]
    Running,
    Stopped,
    Maintenance,
}

impl InstanceState {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "running" => Some(Self::Running),
            "stopped" => Some(Self::Stopped),
            "maintenance" => Some(Self::Maintenance),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Desired {
    #[serde(default)]
    pub state: InstanceState,
    /// Ids of the services stopped on purpose.
    #[serde(default)]
    pub stopped: BTreeSet<String>,
    /// Id → replicas asked for.
    #[serde(default)]
    pub replicas: BTreeMap<String, u32>,
}

/// The desired state in a JSON file of `stateDir`, written atomically.
pub struct FileStateStore {
    path: PathBuf,
}

impl FileStateStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            path: dir.into().join("desired.json"),
        }
    }
}

impl StateStore for FileStateStore {
    fn load(&self) -> AppResult<Option<Desired>> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| AppError::Storage(format!("{}: {e}", self.path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(AppError::Storage(format!("{}: {e}", self.path.display()))),
        }
    }

    fn save(&self, desired: &Desired) -> AppResult<()> {
        let err = |e: std::io::Error| AppError::Storage(format!("{}: {e}", self.path.display()));
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(err)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let bytes =
            serde_json::to_vec_pretty(desired).map_err(|e| AppError::Storage(e.to_string()))?;
        std::fs::write(&tmp, bytes).map_err(err)?;
        std::fs::rename(&tmp, &self.path).map_err(err)
    }
}

/// The desired state in memory (tests, `--read-only`).
#[derive(Default)]
pub struct MemoryStateStore {
    desired: std::sync::Mutex<Option<Desired>>,
}

impl StateStore for MemoryStateStore {
    fn load(&self) -> AppResult<Option<Desired>> {
        Ok(self
            .desired
            .lock()
            .map_err(|_| AppError::Storage("poisoned".into()))?
            .clone())
    }

    fn save(&self, desired: &Desired) -> AppResult<()> {
        *self
            .desired
            .lock()
            .map_err(|_| AppError::Storage("poisoned".into()))? = Some(desired.clone());
        Ok(())
    }
}
