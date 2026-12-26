//! The use cases (docs/OVERSIGHT.md §5–§6, §10): status of what is
//! supervised, control, scale, the desired state and its reconciliation, hosts.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use oversight_config::Scenario;
use oversight_domain::{Catalog, NodeId, Service, State, aggregate};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::desired::{Desired, InstanceState};
use crate::error::{AppError, AppResult};
use crate::ports::{
    Devices, Host, InstanceStats, Platform, PlatformFactory, PlatformSnapshot, Reached, ServiceRef,
    StateStore, Workload,
};
use crate::status::{
    Caller, Dependency, PlatformRef, PortStatus, Replicas, ServiceStatus, Status, Undeclared,
    WorkloadStatus,
};

/// The platform factories by adapter name (§9.3).
#[derive(Default)]
pub struct Registry {
    platforms: BTreeMap<&'static str, Box<dyn PlatformFactory>>,
}

impl Registry {
    pub fn with(mut self, factory: Box<dyn PlatformFactory>) -> Self {
        self.platforms.insert(factory.adapter(), factory);
        self
    }

    /// Tries the connection a platform's settings say.
    pub fn check(&self, adapter: &str, settings: &Map<String, Value>) -> Result<Reached, String> {
        let known = self.platform_adapters().join(", ");
        self.platforms
            .get(adapter)
            .ok_or_else(|| format!("no adapter `{adapter}` ({known})"))?
            .check(settings)
    }

    pub fn platform_adapters(&self) -> Vec<String> {
        self.platforms.keys().map(|k| (*k).to_owned()).collect()
    }
}

/// What a reconciliation did (or, read-only, would do).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Action {
    pub op: String,
    pub id: String,
    pub replicas: Option<u32>,
    pub applied: bool,
    pub error: Option<String>,
}

/// Every service's stats, and why some couldn't be read.
pub type AllStats = (
    BTreeMap<String, Vec<InstanceStats>>,
    BTreeMap<String, String>,
);

const CONTROL_OPS: [&str; 4] = ["start", "stop", "restart", "scale"];

pub struct Oversight {
    catalog: Catalog,
    platforms: BTreeMap<String, Platform>,
    store: Box<dyn StateStore>,
    devices: Box<dyn Devices>,
    desired: Mutex<Desired>,
    /// Reads and reports, never acts (parity with a running daemon).
    read_only: bool,
}

impl Oversight {
    /// Builds every platform with its factory and loads the desired state
    /// (else the scenario's `initial`). A platform that can't be built is a
    /// fatal error, as in the scenario's check.
    pub fn new(
        scenario: Scenario,
        registry: &Registry,
        store: Box<dyn StateStore>,
        devices: Box<dyn Devices>,
        read_only: bool,
    ) -> Result<Self, Vec<String>> {
        let catalog = scenario.catalog;
        let mut errors = vec![];
        let mut platforms = BTreeMap::new();
        for (name, p) in &scenario.platforms {
            let Some(factory) = registry.platforms.get(p.adapter.as_str()) else {
                errors.push(format!(
                    "platforms.{name}: no platform adapter `{}`",
                    p.adapter
                ));
                continue;
            };
            let services: Vec<ServiceRef> = catalog
                .supervised()
                .filter(|s| s.platform.as_deref() == Some(name))
                .map(service_ref)
                .collect();
            match factory.build(name, &p.settings, &services) {
                Ok(platform) => {
                    platforms.insert(name.clone(), platform);
                }
                Err(e) => errors.push(format!("platforms.{name}: {e}")),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let desired = match store.load() {
            Ok(Some(d)) => d,
            Ok(None) => Desired {
                state: scenario
                    .instance
                    .initial_state
                    .as_deref()
                    .and_then(InstanceState::parse)
                    .unwrap_or_default(),
                stopped: scenario
                    .instance
                    .initial_stopped
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                replicas: BTreeMap::new(),
            },
            Err(e) => return Err(vec![e.to_string()]),
        };
        Ok(Self {
            catalog,
            platforms,
            store,
            devices,
            desired: Mutex::new(desired),
            read_only,
        })
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn desired(&self) -> Desired {
        self.desired.lock().map(|d| d.clone()).unwrap_or_default()
    }

    /// One read per platform (§6.7), every service of the catalog.
    /// What the graph draws (§12): the layers in order, every node (services, and the hosts, devices and externals
    /// they relate to) with its layer, and the relations between them. States come from `status`.
    pub fn topology(&self, caller: &Caller) -> AppResult<Topology> {
        if !caller.local && !caller.may("read") {
            return Err(AppError::Forbidden("topology: permission `read`".into()));
        }
        let c = &self.catalog;
        let layer = |l: Option<&str>, g: Option<&str>| c.layer_of(l, g).map(|l| l.id.clone());
        let mut nodes = vec![];
        let mut relations = vec![];
        let mut relate = |from: &NodeId, list: &[oversight_domain::Relation]| {
            for r in list {
                relations.push(TopologyRelation {
                    from: from.to_string(),
                    to: r.to.to_string(),
                    label: r.label.clone(),
                    kind: r.kind,
                    required: r.required,
                });
            }
        };
        for s in c.services.values() {
            nodes.push(TopologyNode {
                id: s.id.to_string(),
                kind: "service".into(),
                name: s.id.name.clone(),
                site: s.id.site.clone(),
                layer: layer(s.layer.as_deref(), s.group.as_deref()),
                group: s.group.clone(),
                icon: s.icon.clone(),
                criticality: s.criticality.clone(),
                supervised: s.supervised,
                derives_from: None,
            });
            relate(&s.id, &s.relations);
        }
        for n in c.nodes.values() {
            nodes.push(TopologyNode {
                id: n.id.to_string(),
                kind: serde_json::to_value(n.kind)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default(),
                name: n.id.name.clone(),
                site: n.id.site.clone(),
                layer: layer(n.layer.as_deref(), None),
                group: None,
                icon: n.icon.clone(),
                criticality: None,
                supervised: false,
                derives_from: n.derives_from.as_ref().map(ToString::to_string),
            });
            relate(&n.id, &n.relations);
        }
        Ok(Topology {
            site: c.site.clone(),
            layers: c
                .layers
                .iter()
                .map(|l| TopologyLayer {
                    id: l.id.clone(),
                    name: l.name.clone(),
                    order: l.order,
                    description: l.description.clone(),
                })
                .collect(),
            nodes,
            relations,
        })
    }

    pub fn status(&self, caller: &Caller) -> Status {
        let (snapshots, platform_errors) = self.read();
        let desired = self.desired();
        let mut services: Vec<ServiceStatus> = self
            .catalog
            .services
            .values()
            .map(|s| self.service_status(s, &snapshots, &desired, caller))
            .collect();
        let states: BTreeMap<String, State> = services
            .iter()
            .map(|s| (s.id.clone(), s.workload.state))
            .collect();
        for st in &mut services {
            st.dependencies = self.dependencies(&st.id, &states);
        }
        let mut undeclared = vec![];
        for (pname, snap) in &snapshots {
            let declared: BTreeSet<&str> = self
                .catalog
                .supervised()
                .filter(|s| s.platform.as_deref() == Some(pname))
                .map(|s| s.workload.as_str())
                .collect();
            for w in &snap.workloads {
                if !declared.contains(w.name.as_str()) {
                    undeclared.push(Undeclared {
                        platform: pname.clone(),
                        workload: w.name.clone(),
                        kind: w.kind.clone(),
                    });
                }
            }
        }
        Status {
            site: self.catalog.site.clone(),
            stages: vec![],
            state: desired.state,
            services,
            undeclared,
            platform_errors,
        }
    }

    /// One service's status (its id or, in this site, its name).
    pub fn service(&self, id: &str, caller: &Caller) -> AppResult<ServiceStatus> {
        let id = self.resolve(id)?.to_string();
        self.status(caller)
            .services
            .into_iter()
            .find(|s| s.id == id)
            .ok_or(AppError::NotFound(id))
    }

    /// The hosts (docker) or nodes (kubernetes) of every platform (§6.6).
    pub fn hosts(&self) -> (Vec<(String, Host)>, BTreeMap<String, String>) {
        let mut out = vec![];
        let mut errors = BTreeMap::new();
        for (name, p) in &self.platforms {
            match p.hosts.as_ref().map(|h| h.hosts()) {
                None => {}
                Some(Ok(hosts)) => out.extend(hosts.into_iter().map(|h| (name.clone(), h))),
                Some(Err(e)) => {
                    errors.insert(name.clone(), e.to_string());
                }
            }
        }
        (out, errors)
    }

    /// The platform's logs of a service: the last `tail` lines of each
    /// instance (permission `logs`, §6.5).
    pub fn logs(
        &self,
        id: &str,
        tail: u32,
        caller: &Caller,
    ) -> AppResult<Vec<crate::ports::LogLine>> {
        if !caller.local && !caller.may("logs") {
            return Err(AppError::Forbidden(format!("logs {id}: permission")));
        }
        let id = self.resolve(id)?;
        let s = &self.catalog.services[&id];
        let p = s
            .platform
            .as_deref()
            .and_then(|n| self.platforms.get(n))
            .filter(|_| s.supervised)
            .ok_or_else(|| AppError::Unsupported {
                op: "logs".into(),
                reason: format!("remote (site {})", s.id.site),
            })?;
        let reader = p.logs.as_ref().ok_or_else(|| AppError::Unsupported {
            op: "logs".into(),
            reason: format!("platform `{}` has no logs", p.name),
        })?;
        reader.logs(&service_ref(s), tail.clamp(1, 5000))
    }

    /// What a service's running instances use now: the platform's stats
    /// (permission `read`, §6.5).
    pub fn stats(&self, id: &str, caller: &Caller) -> AppResult<Vec<InstanceStats>> {
        if !caller.local && !caller.may("read") {
            return Err(AppError::Forbidden(format!("stats {id}: permission")));
        }
        let id = self.resolve(id)?;
        let s = &self.catalog.services[&id];
        let p = s
            .platform
            .as_deref()
            .and_then(|n| self.platforms.get(n))
            .filter(|_| s.supervised)
            .ok_or_else(|| AppError::Unsupported {
                op: "stats".into(),
                reason: format!("remote (site {})", s.id.site),
            })?;
        let reader = p.stats.as_ref().ok_or_else(|| AppError::Unsupported {
            op: "stats".into(),
            reason: format!("platform `{}` has no stats", p.name),
        })?;
        reader.stats(&service_ref(s))
    }

    /// The stats of every service supervised here, read at once (one thread
    /// per service: a platform may take a second per answer). What fails is
    /// reported by service and the rest still comes.
    pub fn all_stats(&self, caller: &Caller) -> AppResult<AllStats> {
        if !caller.local && !caller.may("read") {
            return Err(AppError::Forbidden("stats: permission".into()));
        }
        let targets: Vec<(&Service, &dyn crate::ports::StatsReader)> = self
            .catalog
            .services
            .values()
            .filter(|s| s.supervised)
            .filter_map(|s| {
                let p = self.platforms.get(s.platform.as_deref()?)?;
                Some((s, p.stats.as_deref()?))
            })
            .collect();
        let answers: Vec<(String, AppResult<Vec<InstanceStats>>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = targets
                .iter()
                .map(|(s, r)| {
                    let (id, sref) = (s.id.to_string(), service_ref(s));
                    scope.spawn(move || (id, r.stats(&sref)))
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        let (mut out, mut errors) = (BTreeMap::new(), BTreeMap::new());
        for (id, r) in answers {
            match r {
                Ok(v) if v.is_empty() => {}
                Ok(v) => {
                    out.insert(id, v);
                }
                Err(e) => {
                    errors.insert(id, e.to_string());
                }
            }
        }
        Ok((out, errors))
    }

    pub fn start(&self, id: &str, caller: &Caller) -> AppResult<()> {
        let (s, p) = self.target(id, "start", caller)?;
        self.change(|d| {
            d.stopped.remove(&s.id.to_string());
        })?;
        control(p, "start")?.start(&service_ref(s))
    }

    pub fn stop(&self, id: &str, caller: &Caller) -> AppResult<()> {
        let (s, p) = self.target(id, "stop", caller)?;
        self.change(|d| {
            d.stopped.insert(s.id.to_string());
        })?;
        control(p, "stop")?.stop(&service_ref(s))
    }

    pub fn restart(&self, id: &str, caller: &Caller) -> AppResult<()> {
        let (s, p) = self.target(id, "restart", caller)?;
        control(p, "restart")?.restart(&service_ref(s))
    }

    /// Validated against `scale` and what the platform can (§10.2); kept in
    /// the desired state.
    pub fn scale(&self, id: &str, replicas: u32, caller: &Caller) -> AppResult<()> {
        let (s, p) = self.target(id, "scale", caller)?;
        if !s.scale.allows(replicas) {
            return Err(AppError::Invalid(format!(
                "{replicas} replicas: {} allows {}..{}",
                s.id, s.scale.min, s.scale.max
            )));
        }
        let scaler = p.scaler.as_ref().ok_or_else(|| AppError::Unsupported {
            op: "scale".into(),
            reason: format!("platform `{}` doesn't scale", p.name),
        })?;
        self.change(|d| {
            d.replicas.insert(s.id.to_string(), replicas);
        })?;
        scaler.scale(&service_ref(s), replicas)
    }

    /// The instance's state (§4.4): stopped stops everything in stop order,
    /// running starts what isn't stopped on purpose, maintenance leaves the
    /// platform alone.
    pub fn set_state(&self, state: InstanceState, caller: &Caller) -> AppResult<Vec<Action>> {
        if !caller.local && !caller.may("admin") {
            return Err(AppError::Forbidden(
                "the instance's state needs admin".into(),
            ));
        }
        self.guard_writes()?;
        self.change(|d| d.state = state)?;
        self.reconcile()
    }

    /// Keeps the platform as the desired state says. Read-only: says what it
    /// would do.
    pub fn reconcile(&self) -> AppResult<Vec<Action>> {
        let desired = self.desired();
        if desired.state == InstanceState::Maintenance {
            return Ok(vec![]);
        }
        let (snapshots, _) = self.read();
        let supervised: Vec<&Service> = self.catalog.supervised().collect();
        let ordered = if desired.state == InstanceState::Stopped {
            self.catalog.order.stop_order(&supervised)
        } else {
            self.catalog.order.start_order(&supervised)
        };
        let mut actions = vec![];
        for s in ordered {
            let Some(pname) = s.platform.as_deref() else {
                continue;
            };
            let Some(snap) = snapshots.get(pname) else {
                continue;
            };
            let Some(platform) = self.platforms.get(pname) else {
                continue;
            };
            let id = s.id.to_string();
            let w = snap.workloads.iter().find(|w| w.name == s.workload);
            let running = w.is_some_and(|w| w.desired > 0 && (w.ready > 0 || w.starting));
            let wanted_stopped =
                desired.state == InstanceState::Stopped || desired.stopped.contains(&id);
            let op = if wanted_stopped {
                running.then_some("stop")
            } else if self.blocked(s) || (w.is_none() && s.optional) {
                None
            } else if !running {
                Some("start")
            } else {
                None
            };
            if let Some(op) = op {
                actions.push(self.apply(platform, s, op, None));
            }
            if !wanted_stopped
                && let (Some(r), Some(w)) = (desired.replicas.get(&id), w)
                && w.desired != *r
                && w.unscalable.is_none()
            {
                actions.push(self.apply(platform, s, "scale", Some(*r)));
            }
        }
        Ok(actions)
    }

    fn apply(&self, p: &Platform, s: &Service, op: &str, replicas: Option<u32>) -> Action {
        let mut a = Action {
            op: op.to_owned(),
            id: s.id.to_string(),
            replicas,
            applied: false,
            error: None,
        };
        if self.read_only {
            return a;
        }
        let r = service_ref(s);
        let result = match (op, replicas) {
            ("scale", Some(n)) => p.scaler.as_ref().map_or(
                Err(AppError::Unsupported {
                    op: "scale".into(),
                    reason: "no scaler".into(),
                }),
                |x| x.scale(&r, n),
            ),
            _ => control(p, op).and_then(|c| match op {
                "start" => c.start(&r),
                "stop" => c.stop(&r),
                _ => c.restart(&r),
            }),
        };
        match result {
            Ok(()) => a.applied = true,
            Err(e) => a.error = Some(e.to_string()),
        }
        a
    }

    fn read(&self) -> (BTreeMap<String, PlatformSnapshot>, BTreeMap<String, String>) {
        let mut ok = BTreeMap::new();
        let mut errors = BTreeMap::new();
        for (name, p) in &self.platforms {
            match p.reader.snapshot() {
                Ok(s) => {
                    ok.insert(name.clone(), s);
                }
                Err(e) => {
                    errors.insert(name.clone(), e.to_string());
                }
            }
        }
        (ok, errors)
    }

    fn blocked(&self, s: &Service) -> bool {
        s.requires.devices.iter().any(|d| !self.devices.present(d))
    }

    fn resolve(&self, id: &str) -> AppResult<NodeId> {
        self.catalog
            .resolve(id, &self.catalog.site)
            .filter(|id| self.catalog.services.contains_key(id))
            .ok_or_else(|| AppError::NotFound(id.to_owned()))
    }

    /// The service an operation acts on and its platform, after every rule:
    /// supervised here, platform offers it, permissions, protected.
    fn target(&self, id: &str, op: &str, caller: &Caller) -> AppResult<(&Service, &Platform)> {
        self.guard_writes()?;
        let id = self.resolve(id)?;
        let s = &self.catalog.services[&id];
        let p = s
            .platform
            .as_deref()
            .and_then(|n| self.platforms.get(n))
            .filter(|_| s.supervised);
        let Some(p) = p else {
            return Err(AppError::Forbidden(format!(
                "{id} isn't supervised here (site {})",
                id.site
            )));
        };
        if let Some(reason) = self.unavailable(s, Some(p), None, op, caller) {
            return Err(match reason.as_str() {
                "protected" | "permission" => AppError::Forbidden(format!("{op} {id}: {reason}")),
                _ => AppError::Unsupported {
                    op: op.to_owned(),
                    reason,
                },
            });
        }
        Ok((s, p))
    }

    fn guard_writes(&self) -> AppResult<()> {
        if self.read_only {
            Err(AppError::Forbidden("read-only instance".into()))
        } else {
            Ok(())
        }
    }

    fn change(&self, f: impl FnOnce(&mut Desired)) -> AppResult<()> {
        let mut d = self
            .desired
            .lock()
            .map_err(|_| AppError::Storage("poisoned".into()))?;
        let mut next = d.clone();
        f(&mut next);
        if next != *d {
            self.store.save(&next)?;
            *d = next;
        }
        Ok(())
    }

    /// Why this caller can't do `op` with this service, or None.
    fn unavailable(
        &self,
        s: &Service,
        p: Option<&Platform>,
        w: Option<&Workload>,
        op: &str,
        caller: &Caller,
    ) -> Option<String> {
        if self.read_only {
            return Some("read-only".into());
        }
        let Some(p) = p.filter(|_| s.supervised) else {
            return Some(format!("remote (site {})", s.id.site));
        };
        let permission = if op == "scale" { "scale" } else { "control" };
        if !caller.local && !caller.may(permission) {
            return Some("permission".into());
        }
        if op == "scale" {
            if !s.scale.scalable() {
                return Some("fixed (scale.max is 1)".into());
            }
            if p.scaler.is_none() {
                return Some(format!("platform `{}` doesn't scale", p.name));
            }
            if let Some(why) = w.and_then(|w| w.unscalable.clone()) {
                return Some(why);
            }
            return None;
        }
        if p.control.is_none() {
            return Some(format!("platform `{}` has no control", p.name));
        }
        if op == "stop" && s.protected && !caller.local {
            return Some("protected".into());
        }
        // What would change nothing is not offered.
        if let Some(w) = w {
            let running = w.ready > 0 || w.starting;
            if op == "start" && running && w.ready >= w.desired && !w.starting {
                return Some("already running".into());
            }
            if op == "stop" && !running && !w.instances.is_empty() {
                return Some("already stopped".into());
            }
        }
        None
    }

    fn service_status(
        &self,
        s: &Service,
        snapshots: &BTreeMap<String, PlatformSnapshot>,
        desired: &Desired,
        caller: &Caller,
    ) -> ServiceStatus {
        let platform = s
            .platform
            .as_deref()
            .and_then(|n| self.platforms.get(n))
            .filter(|_| s.supervised);
        let snap = platform.and_then(|p| snapshots.get(&p.name));
        let w = snap.and_then(|sn| sn.workloads.iter().find(|w| w.name == s.workload));
        let state = match (platform, snap) {
            (Some(_), Some(_)) => {
                let (desired_n, ready, starting) =
                    w.map_or((0, 0, false), |w| (w.desired, w.ready, w.starting));
                aggregate(w.is_some(), desired_n, ready, starting, self.blocked(s))
            }
            _ => State::Unknown,
        };
        let mut capabilities = vec![];
        let mut unavailable = BTreeMap::new();
        for op in CONTROL_OPS {
            match self.unavailable(s, platform, w, op, caller) {
                None => capabilities.push(op.to_owned()),
                Some(why) => {
                    unavailable.insert(op.to_owned(), why);
                }
            }
        }
        ServiceStatus {
            id: s.id.to_string(),
            name: s.id.name.clone(),
            description: s.description.clone(),
            site: s.id.site.clone(),
            layer: self
                .catalog
                .layer_of(s.layer.as_deref(), s.group.as_deref())
                .map(|l| l.id.clone()),
            layer_name: self
                .catalog
                .layer_of(s.layer.as_deref(), s.group.as_deref())
                .map(|l| l.name.clone()),
            group: s.group.clone(),
            criticality: s.criticality.clone(),
            tags: s.tags.clone(),
            attributes: s.attributes.clone(),
            protected: s.protected,
            optional: s.optional,
            supervised: s.supervised,
            platform: platform.map(|p| PlatformRef {
                name: p.name.clone(),
                adapter: p.adapter.clone(),
            }),
            workload: WorkloadStatus {
                kind: w.map(|w| w.kind.clone()),
                name: s.workload.clone(),
                replicas: Replicas {
                    current: w.map_or(0, |w| w.desired),
                    ready: w.map_or(0, |w| w.ready),
                    min: s.scale.min,
                    max: s.scale.max,
                },
                state,
                health: w.and_then(|w| w.health.clone()),
            },
            instances: w.map(|w| w.instances.clone()).unwrap_or_default(),
            ports: s
                .ports
                .iter()
                .map(|(port, note)| PortStatus {
                    port: *port,
                    note: note.clone(),
                })
                .collect(),
            endpoints: s.endpoints.clone(),
            links: s.links.clone(),
            about: s.about.clone(),
            volumes: s.volumes.clone(),
            networks: s.networks.clone(),
            dependencies: vec![],
            stopped_on_purpose: desired.state == InstanceState::Stopped
                || desired.stopped.contains(&s.id.to_string()),
            capabilities,
            unavailable,
        }
    }

    /// A relation's target state: a service's, a node's (that of the node it
    /// derives from), else unknown. Never changes the dependent's state.
    fn dependencies(&self, id: &str, states: &BTreeMap<String, State>) -> Vec<Dependency> {
        let Some(s) = self
            .catalog
            .services
            .values()
            .find(|s| s.id.to_string() == id)
        else {
            return vec![];
        };
        s.relations
            .iter()
            .map(|r| {
                let key = r.to.to_string();
                let state = states.get(&key).copied().unwrap_or_else(|| {
                    self.catalog
                        .nodes
                        .get(&r.to)
                        .and_then(|n| n.derives_from.as_ref())
                        .and_then(|d| states.get(&d.to_string()).copied())
                        .unwrap_or(State::Unknown)
                });
                Dependency {
                    id: key,
                    state,
                    required: r.required,
                }
            })
            .collect()
    }
}

fn service_ref(s: &Service) -> ServiceRef {
    ServiceRef {
        id: s.id.to_string(),
        workload: s.workload.clone(),
    }
}

fn control<'a>(p: &'a Platform, op: &str) -> AppResult<&'a dyn crate::ports::WorkloadControl> {
    p.control.as_deref().ok_or_else(|| AppError::Unsupported {
        op: op.to_owned(),
        reason: format!("platform `{}` has no control", p.name),
    })
}

/// What the graph draws (`GET /v1/topology`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Topology {
    pub site: String,
    pub layers: Vec<TopologyLayer>,
    pub nodes: Vec<TopologyNode>,
    pub relations: Vec<TopologyRelation>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyLayer {
    pub id: String,
    pub name: oversight_domain::Text,
    pub order: i64,
    pub description: oversight_domain::Text,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyNode {
    pub id: String,
    /// `service`, `hardware`, `device`, `host`, `external`.
    pub kind: String,
    pub name: String,
    pub site: String,
    pub layer: Option<String>,
    pub group: Option<String>,
    pub icon: Option<String>,
    pub criticality: Option<String>,
    pub supervised: bool,
    pub derives_from: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyRelation {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub kind: oversight_domain::RelationKind,
    pub required: bool,
}
