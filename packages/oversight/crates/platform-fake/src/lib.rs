//! `fake`: an in-memory platform (docs/OVERSIGHT.md §14, A0) for
//! tests and demos. Every supervised service exists and runs, unless the
//! state file (`state`, JSON `{ workloads: […], hosts: […] }`) says otherwise;
//! control changes only that memory. Tests reach the memory through
//! [`FakeFactory::world`].
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use oversight_application::{
    AppError, AppResult, Host, HostReader, Instance, InstanceStats, LogLine, LogReader, Platform,
    PlatformFactory, PlatformSnapshot, Scaler, ServiceRef, StatsReader, Workload, WorkloadControl,
    WorkloadReader,
};
use serde::Deserialize;
use serde_json::{Map, Value};

/// The memory of one fake platform.
#[derive(Debug, Default)]
pub struct World {
    pub workloads: BTreeMap<String, Workload>,
    pub hosts: Vec<Host>,
    /// When set, every read fails with it.
    pub fail: Option<String>,
    /// Every operation done, in order: `start api`, `scale web 3`…
    pub log: Vec<String>,
}

impl World {
    /// Stops a workload as if it had crashed (without oversight asking).
    pub fn crash(&mut self, name: &str) {
        if let Some(w) = self.workloads.get_mut(name) {
            w.ready = 0;
            for i in &mut w.instances {
                i.state = "exited".into();
            }
        }
    }
}

type Shared = Arc<Mutex<World>>;

/// Cloned before registering it, a test keeps a handle on its worlds.
#[derive(Clone, Default)]
pub struct FakeFactory {
    worlds: Arc<Mutex<BTreeMap<String, Shared>>>,
}

impl FakeFactory {
    /// The memory of the platform built with that name.
    pub fn world(&self, platform: &str) -> Option<Arc<Mutex<World>>> {
        self.worlds.lock().ok()?.get(platform).cloned()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default)]
    state: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StateFile {
    #[serde(default)]
    workloads: Vec<Workload>,
    #[serde(default)]
    hosts: Vec<Host>,
}

fn running(name: &str, replicas: u32) -> Workload {
    Workload {
        name: name.to_owned(),
        kind: "fake".into(),
        desired: replicas,
        ready: replicas,
        starting: false,
        health: Some("healthy".into()),
        instances: instances(name, replicas),
        unscalable: None,
    }
}

fn instances(name: &str, n: u32) -> Vec<Instance> {
    (1..=n)
        .map(|i| Instance {
            id: format!("{name}-{i}"),
            name: format!("{name}-{i}"),
            state: "running".into(),
            source: None,
            health: Some("healthy".into()),
            restarts: 0,
            host: Some("fake-host".into()),
            networks: vec![],
        })
        .collect()
}

impl PlatformFactory for FakeFactory {
    fn adapter(&self) -> &'static str {
        "fake"
    }

    fn build(
        &self,
        name: &str,
        settings: &Map<String, Value>,
        services: &[ServiceRef],
    ) -> Result<Platform, String> {
        let settings: Settings =
            serde_json::from_value(Value::Object(settings.clone())).map_err(|e| e.to_string())?;
        let mut world = World {
            hosts: vec![Host {
                name: "fake-host".into(),
                os: Some("linux".into()),
                architecture: Some("x86_64".into()),
                cpus: Some(4),
                memory_bytes: Some(8 << 30),
                runtime: Some("fake".into()),
                state: "ready".into(),
                ..Host::default()
            }],
            ..World::default()
        };
        for s in services {
            world
                .workloads
                .insert(s.workload.clone(), running(&s.workload, 1));
        }
        if let Some(path) = settings.state.filter(|p| !p.is_empty()) {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("state {path}: {e}"))?;
            let file: StateFile =
                serde_json::from_str(&text).map_err(|e| format!("state {path}: {e}"))?;
            for w in file.workloads {
                world.workloads.insert(w.name.clone(), w);
            }
            if !file.hosts.is_empty() {
                world.hosts = file.hosts;
            }
        }
        let shared: Shared = Arc::new(Mutex::new(world));
        if let Ok(mut worlds) = self.worlds.lock() {
            worlds.insert(name.to_owned(), shared.clone());
        }
        Ok(Platform {
            name: name.to_owned(),
            adapter: "fake".into(),
            reader: Box::new(Fake(shared.clone())),
            control: Some(Box::new(Fake(shared.clone()))),
            scaler: Some(Box::new(Fake(shared.clone()))),
            hosts: Some(Box::new(Fake(shared.clone()))),
            logs: Some(Box::new(Fake(shared.clone()))),
            stats: Some(Box::new(Fake(shared))),
        })
    }
}

struct Fake(Shared);

impl Fake {
    fn world(&self) -> AppResult<MutexGuard<'_, World>> {
        self.0
            .lock()
            .map_err(|_| AppError::Platform("fake: poisoned".into()))
    }

    fn with(&self, op: &str, s: &ServiceRef, f: impl FnOnce(&mut Workload)) -> AppResult<()> {
        let mut world = self.world()?;
        world.log.push(format!("{op} {}", s.workload));
        let w = world
            .workloads
            .entry(s.workload.clone())
            .or_insert_with(|| running(&s.workload, 0));
        f(w);
        Ok(())
    }
}

impl WorkloadReader for Fake {
    fn snapshot(&self) -> AppResult<PlatformSnapshot> {
        let world = self.world()?;
        if let Some(e) = &world.fail {
            return Err(AppError::Platform(e.clone()));
        }
        Ok(PlatformSnapshot {
            workloads: world.workloads.values().cloned().collect(),
        })
    }
}

impl WorkloadControl for Fake {
    fn start(&self, s: &ServiceRef) -> AppResult<()> {
        self.with("start", s, |w| {
            let n = w.desired.max(1);
            *w = Workload {
                unscalable: w.unscalable.take(),
                ..running(&w.name, n)
            };
        })
    }

    fn stop(&self, s: &ServiceRef) -> AppResult<()> {
        self.with("stop", s, |w| {
            w.ready = 0;
            w.desired = 0;
            w.instances.clear();
        })
    }

    fn restart(&self, s: &ServiceRef) -> AppResult<()> {
        self.with("restart", s, |w| {
            for i in &mut w.instances {
                i.restarts += 1;
                i.state = "running".into();
            }
            w.ready = w.desired;
        })
    }
}

impl Scaler for Fake {
    fn scale(&self, s: &ServiceRef, replicas: u32) -> AppResult<()> {
        {
            let world = self.world()?;
            if let Some(why) = world
                .workloads
                .get(&s.workload)
                .and_then(|w| w.unscalable.clone())
            {
                return Err(AppError::Unsupported {
                    op: "scale".into(),
                    reason: why,
                });
            }
        }
        self.with(&format!("scale {replicas}"), s, |w| {
            w.desired = replicas;
            w.ready = replicas;
            w.instances = instances(&w.name, replicas);
        })
    }
}

impl HostReader for Fake {
    fn hosts(&self) -> AppResult<Vec<Host>> {
        Ok(self.world()?.hosts.clone())
    }
}

/// Steady numbers per running instance, so a test or the IDE has something
/// to draw: they depend only on the instance's name.
impl StatsReader for Fake {
    fn stats(&self, s: &ServiceRef) -> AppResult<Vec<InstanceStats>> {
        let world = self.world()?;
        let Some(w) = world.workloads.get(&s.workload) else {
            return Ok(vec![]);
        };
        Ok(w.instances
            .iter()
            .filter(|i| i.state == "running")
            .map(|i| {
                let seed = i.name.bytes().map(u64::from).sum::<u64>();
                InstanceStats {
                    instance: i.name.clone(),
                    host: i.host.clone(),
                    cpu_percent: Some((seed % 50) as f64 / 2.0),
                    memory_bytes: Some((seed % 200 + 20) * 1024 * 1024),
                    memory_limit_bytes: Some(1024 * 1024 * 1024),
                    network_rx_bytes: Some(seed * 1000),
                    network_tx_bytes: Some(seed * 700),
                    block_read_bytes: Some(seed * 4096),
                    block_write_bytes: Some(seed * 2048),
                    pids: Some(seed % 30 + 1),
                }
            })
            .collect())
    }
}

impl LogReader for Fake {
    fn logs(&self, s: &ServiceRef, tail: u32) -> AppResult<Vec<LogLine>> {
        let world = self.world()?;
        let lines: Vec<LogLine> = world
            .log
            .iter()
            .filter(|l| {
                l.ends_with(&format!(" {}", s.workload)) || l.contains(&format!(" {} ", s.workload))
            })
            .map(|l| LogLine {
                instance: format!("{}-1", s.workload),
                stream: "stdout".into(),
                time: None,
                text: l.clone(),
            })
            .collect();
        let skip = lines.len().saturating_sub(tail as usize);
        Ok(lines.into_iter().skip(skip).collect())
    }
}
