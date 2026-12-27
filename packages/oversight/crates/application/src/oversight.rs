//! The use cases (docs/OVERSIGHT.md §5–§6, §10): status of what is
//! supervised, control, scale, the desired state and its reconciliation, hosts.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use oversight_config::Scenario;
use oversight_domain::{Aspect, Catalog, NodeId, Run, Service, State, aggregate};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::desired::{Desired, InstanceState};
use crate::error::{AppError, AppResult};
use crate::ports::{
    Devices, Host, InstanceStats, Platform, PlatformFactory, PlatformSnapshot, Reached, ServiceRef,
    StateStore, Workload,
};
use crate::status::{
    Caller, Dependency, PlatformRef, PortStatus, Replicas, ServiceStatus, SourceStatus, Status,
    Undeclared, WorkloadStatus,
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
                .flat_map(|s| s.runs.iter().map(move |r| (s, r)))
                .filter(|(_, r)| r.source == *name)
                .map(|(s, r)| service_ref(s, r))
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
                in_stage: s.in_stage,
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
                in_stage: true,
                derives_from: n.derives_from.as_ref().map(ToString::to_string),
            });
            relate(&n.id, &n.relations);
        }
        nodes.retain(|n| caller.sees(&n.id));
        relations.retain(|r| caller.sees(&r.from) && caller.sees(&r.to));
        let whole = caller.seen.is_none();
        let drawn = |l: &&oversight_domain::Layer| {
            whole || nodes.iter().any(|n| n.layer.as_ref() == Some(&l.id))
        };
        Ok(Topology {
            site: c.site.clone(),
            layers: c
                .layers
                .iter()
                .filter(drawn)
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
        let mut platform_errors = platform_errors;
        if caller.seen.is_some() {
            services.retain(|s| caller.sees(&s.id));
            for st in &mut services {
                st.dependencies.retain(|d| caller.sees(&d.id));
            }
            // why may name what it doesn't see
            for why in platform_errors.values_mut() {
                *why = "it can't be read".into();
            }
        }
        let mut undeclared = vec![];
        for (pname, snap) in &snapshots {
            let declared: BTreeSet<&str> = self
                .catalog
                .supervised()
                .flat_map(|s| &s.runs)
                .filter(|r| r.source == *pname)
                .map(|r| r.workload.as_str())
                .collect();
            for w in &snap.workloads {
                if caller.seen.is_none() && !declared.contains(w.name.as_str()) {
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
        let id = self.known(id, caller)?.to_string();
        self.status(caller)
            .services
            .into_iter()
            .find(|s| s.id == id)
            .ok_or(AppError::NotFound(id))
    }

    /// The hosts (docker) or nodes (kubernetes) of every platform (§6.6).
    /// Who sees only a part sees the ones whose node is in it.
    pub fn hosts(&self, caller: &Caller) -> (Vec<(String, Host)>, BTreeMap<String, String>) {
        let mut out = vec![];
        let mut errors = BTreeMap::new();
        for (name, hosts) in self.each(|p| p.hosts.as_ref().map(|h| h.hosts())) {
            match hosts {
                None => {}
                Some(Ok(hosts)) => out.extend(hosts.into_iter().map(|h| (name.clone(), h))),
                Some(Err(e)) => {
                    errors.insert(name, e.to_string());
                }
            }
        }
        if caller.seen.is_some() {
            out.retain(|(_, h)| caller.sees_host(&self.catalog, &h.name, None));
            errors.clear();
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
        let id = self.known(id, caller)?;
        caller.check(&id.to_string(), Aspect::Logs)?;
        let s = &self.catalog.services[&id];
        let tail = tail.clamp(1, 5000);
        self.gather(s, "logs", |p, r| Some(p.logs.as_ref()?.logs(r, tail)))
    }

    /// What a service's running instances use now: the platform's stats
    /// (permission `read`, §6.5).
    pub fn stats(&self, id: &str, caller: &Caller) -> AppResult<Vec<InstanceStats>> {
        if !caller.local && !caller.may("read") {
            return Err(AppError::Forbidden(format!("stats {id}: permission")));
        }
        let id = self.known(id, caller)?;
        caller.check(&id.to_string(), Aspect::Resources)?;
        let s = &self.catalog.services[&id];
        self.gather(s, "stats", |p, r| Some(p.stats.as_ref()?.stats(r)))
    }

    /// What every source of a service says of it, together. One that fails doesn't hide the rest, unless none answers.
    fn gather<T>(
        &self,
        s: &Service,
        op: &str,
        ask: impl Fn(&Platform, &ServiceRef) -> Option<AppResult<Vec<T>>>,
    ) -> AppResult<Vec<T>> {
        let unsupported = |reason: String| AppError::Unsupported {
            op: op.into(),
            reason,
        };
        if !s.supervised {
            return Err(unsupported(away(s)));
        }
        let (mut out, mut answered, mut failed) = (vec![], false, None);
        for (run, p) in self.runs(s) {
            match ask(p, &service_ref(s, run)) {
                None => {
                    let why = unsupported(format!("platform `{}` has no {op}", p.name));
                    failed = failed.or(Some(why));
                }
                Some(Ok(all)) => {
                    answered = true;
                    out.extend(all);
                }
                Some(Err(e)) => failed = Some(e),
            }
        }
        match failed {
            Some(e) if !answered => Err(e),
            _ => Ok(out),
        }
    }

    /// The sources a service runs in.
    fn runs<'a>(&'a self, s: &'a Service) -> impl Iterator<Item = (&'a Run, &'a Platform)> {
        let runs = s.runs.iter().filter(|_| s.supervised);
        runs.filter_map(|r| Some((r, self.platforms.get(&r.source)?)))
    }

    /// Asks every source at once: one that takes long doesn't add to the others.
    fn each<T: Send>(&self, ask: impl Fn(&Platform) -> T + Sync) -> Vec<(String, T)> {
        let ask = &ask;
        std::thread::scope(|scope| {
            let all: Vec<_> = self
                .platforms
                .iter()
                .map(|(name, p)| (name, scope.spawn(move || ask(p))))
                .collect();
            all.into_iter()
                .filter_map(|(name, h)| Some((name.clone(), h.join().ok()?)))
                .collect()
        })
    }

    /// The stats of every service supervised here, read at once (one thread
    /// per service: a platform may take a second per answer). What fails is
    /// reported by service and the rest still comes.
    pub fn all_stats(&self, caller: &Caller) -> AppResult<AllStats> {
        if !caller.local && !caller.may("read") {
            return Err(AppError::Forbidden("stats: permission".into()));
        }
        let targets: Vec<(&Service, &Run, &dyn crate::ports::StatsReader)> = self
            .catalog
            .supervised()
            .filter(|s| caller.sees_its(&s.id.to_string(), Aspect::Resources))
            .flat_map(|s| self.runs(s).map(move |(r, p)| (s, r, p)))
            .filter_map(|(s, r, p)| Some((s, r, p.stats.as_deref()?)))
            .collect();
        let answers: Vec<(String, AppResult<Vec<InstanceStats>>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = targets
                .iter()
                .map(|(s, run, reader)| {
                    let (id, sref) = (s.id.to_string(), service_ref(s, run));
                    scope.spawn(move || (id, reader.stats(&sref)))
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        let mut out: BTreeMap<String, Vec<InstanceStats>> = BTreeMap::new();
        let mut errors = BTreeMap::new();
        for (id, r) in answers {
            match r {
                Ok(v) if v.is_empty() => {}
                Ok(v) => out.entry(id).or_default().extend(v),
                Err(e) => {
                    errors.insert(id, e.to_string());
                }
            }
        }
        Ok((out, errors))
    }

    pub fn start(&self, id: &str, caller: &Caller) -> AppResult<()> {
        let s = self.target(id, "start", caller)?;
        self.change(|d| {
            d.stopped.remove(&s.id.to_string());
        })?;
        self.act(s, "start", |p, r| control(p, "start")?.start(r))
    }

    pub fn stop(&self, id: &str, caller: &Caller) -> AppResult<()> {
        let s = self.target(id, "stop", caller)?;
        self.change(|d| {
            d.stopped.insert(s.id.to_string());
        })?;
        self.act(s, "stop", |p, r| control(p, "stop")?.stop(r))
    }

    pub fn restart(&self, id: &str, caller: &Caller) -> AppResult<()> {
        let s = self.target(id, "restart", caller)?;
        self.act(s, "restart", |p, r| control(p, "restart")?.restart(r))
    }

    /// Does it in every source the service is in. One that fails doesn't keep the others from doing it; it is told.
    fn act(
        &self,
        s: &Service,
        op: &str,
        f: impl Fn(&Platform, &ServiceRef) -> AppResult<()>,
    ) -> AppResult<()> {
        let mut all: Vec<_> = self.runs(s).collect();
        if all.iter().any(|(r, _)| r.found) {
            let (read, _) = self.read();
            all.retain(|(r, _)| !r.found || workload(&read, r).is_some());
        }
        if all.is_empty() {
            return Err(AppError::Unsupported {
                op: op.into(),
                reason: "no source has it now".into(),
            });
        }
        let several = all.len() > 1;
        let mut failed = vec![];
        for (run, p) in all {
            if let Err(e) = f(p, &service_ref(s, run)) {
                if !several {
                    return Err(e);
                }
                failed.push(format!("{}: {e}", run.source));
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(AppError::Platform(failed.join("; ")))
        }
    }

    /// Validated against `scale` and what the platform can (§10.2); kept in
    /// the desired state.
    pub fn scale(&self, id: &str, replicas: u32, caller: &Caller) -> AppResult<()> {
        let s = self.target(id, "scale", caller)?;
        if !s.scale.allows(replicas) {
            return Err(AppError::Invalid(format!(
                "{replicas} replicas: {} allows {}..{}",
                s.id, s.scale.min, s.scale.max
            )));
        }
        self.change(|d| {
            d.replicas.insert(s.id.to_string(), replicas);
        })?;
        self.act(s, "scale", |p, r| scaler(p)?.scale(r, replicas))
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
            // nothing is decided over what can't be read
            if !self.runs(s).any(|(r, _)| snapshots.contains_key(&r.source)) {
                continue;
            }
            let id = s.id.to_string();
            let w = self.seen(s, &snapshots);
            let w = w.as_ref();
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
                actions.push(self.apply(s, op, None));
            }
            if !wanted_stopped
                && let (Some(r), Some(w)) = (desired.replicas.get(&id), w)
                && w.desired != *r
                && w.unscalable.is_none()
            {
                actions.push(self.apply(s, "scale", Some(*r)));
            }
        }
        Ok(actions)
    }

    fn apply(&self, s: &Service, op: &str, replicas: Option<u32>) -> Action {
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
        let result = self.act(s, op, |p, r| match (op, replicas) {
            ("scale", Some(n)) => scaler(p)?.scale(r, n),
            ("start", _) => control(p, op)?.start(r),
            ("stop", _) => control(p, op)?.stop(r),
            _ => control(p, op)?.restart(r),
        });
        match result {
            Ok(()) => a.applied = true,
            Err(e) => a.error = Some(e.to_string()),
        }
        a
    }

    fn read(&self) -> (BTreeMap<String, PlatformSnapshot>, BTreeMap<String, String>) {
        let mut ok = BTreeMap::new();
        let mut errors = BTreeMap::new();
        for (name, read) in self.each(|p| p.reader.snapshot()) {
            match read {
                Ok(s) => {
                    ok.insert(name, s);
                }
                Err(e) => {
                    errors.insert(name, e.to_string());
                }
            }
        }
        (ok, errors)
    }

    /// A service as its sources see it, together. A source that should have it and doesn't, or that can't be read, counts as an
    /// instance that isn't ready.
    fn seen(&self, s: &Service, read: &BTreeMap<String, PlatformSnapshot>) -> Option<Workload> {
        let (mut out, mut lacking): (Option<Workload>, u32) = (None, 0);
        for (run, _) in self.runs(s) {
            let Some(w) = workload(read, run) else {
                lacking += u32::from(!run.found);
                continue;
            };
            let mut w = w.clone();
            for i in &mut w.instances {
                i.source = Some(run.source.clone());
            }
            match &mut out {
                None => out = Some(w),
                Some(all) => {
                    all.desired += w.desired;
                    all.ready += w.ready;
                    all.starting |= w.starting;
                    all.instances.append(&mut w.instances);
                    if all.health.is_none() || w.health.as_deref().is_some_and(|h| h != "healthy") {
                        all.health = w.health;
                    }
                    all.unscalable = Some("it runs in several sources".into());
                }
            }
        }
        if let Some(w) = &mut out {
            w.desired += lacking;
        }
        out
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

    /// A service this caller may know of: for one it doesn't see, the same answer as for one that isn't there.
    fn known(&self, id: &str, caller: &Caller) -> AppResult<NodeId> {
        self.resolve(id)
            .ok()
            .filter(|found| caller.sees(&found.to_string()))
            .ok_or_else(|| AppError::NotFound(id.to_owned()))
    }

    /// The service an operation acts on, after every rule: supervised here, its platform offers it, permissions, protected.
    fn target(&self, id: &str, op: &str, caller: &Caller) -> AppResult<&Service> {
        self.guard_writes()?;
        let id = self.known(id, caller)?;
        let s = &self.catalog.services[&id];
        if !s.supervised {
            let why = format!("{id} isn't supervised here ({})", away(s));
            return Err(AppError::Forbidden(why));
        }
        if let Some(reason) = self.unavailable(s, None, op, caller) {
            return Err(match reason.as_str() {
                "protected" | "permission" => AppError::Forbidden(format!("{op} {id}: {reason}")),
                _ => AppError::Unsupported {
                    op: op.to_owned(),
                    reason,
                },
            });
        }
        Ok(s)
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
        w: Option<&Workload>,
        op: &str,
        caller: &Caller,
    ) -> Option<String> {
        if self.read_only {
            return Some("read-only".into());
        }
        let platforms: Vec<&Platform> = self.runs(s).map(|(_, p)| p).collect();
        let Some(p) = platforms.first() else {
            return Some(away(s));
        };
        let permission = if op == "scale" { "scale" } else { "control" };
        if !caller.local && !caller.may(permission) {
            return Some("permission".into());
        }
        if op == "scale" {
            if !s.scale.scalable() {
                return Some("fixed (scale.max is 1)".into());
            }
            if platforms.iter().all(|p| p.scaler.is_none()) {
                return Some(format!("platform `{}` doesn't scale", p.name));
            }
            if let Some(why) = w.and_then(|w| w.unscalable.clone()) {
                return Some(why);
            }
            return None;
        }
        if platforms.iter().all(|p| p.control.is_none()) {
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
        let readable = self.runs(s).any(|(r, _)| snapshots.contains_key(&r.source));
        let whole = self.runs(s).all(|(r, _)| snapshots.contains_key(&r.source));
        let w = self.seen(s, snapshots);
        let w = w.as_ref();
        let state_of = |w: Option<&Workload>| {
            let (desired, ready, starting) =
                w.map_or((0, 0, false), |w| (w.desired, w.ready, w.starting));
            aggregate(w.is_some(), desired, ready, starting, self.blocked(s))
        };
        // it may be in the one that can't be read
        let state = if readable && (whole || w.is_some()) {
            state_of(w)
        } else {
            State::Unknown
        };
        let sources: Vec<SourceStatus> = self
            .runs(s)
            .map(|(r, p)| (r, p, workload(snapshots, r)))
            .filter(|(r, _, w)| !r.found || w.is_some())
            .map(|(r, p, w)| SourceStatus {
                name: p.name.clone(),
                adapter: p.adapter.clone(),
                workload: r.workload.clone(),
                state: if snapshots.contains_key(&r.source) {
                    state_of(w)
                } else {
                    State::Unknown
                },
            })
            .collect();
        let mut capabilities = vec![];
        let mut unavailable = BTreeMap::new();
        for op in CONTROL_OPS {
            match self.unavailable(s, w, op, caller) {
                None => capabilities.push(op.to_owned()),
                Some(why) => {
                    unavailable.insert(op.to_owned(), why);
                }
            }
        }
        ServiceStatus {
            sees: caller.aspects(&s.id.to_string()),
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
            in_stage: s.in_stage,
            platform: sources.first().map(|p| PlatformRef {
                name: p.name.clone(),
                adapter: p.adapter.clone(),
            }),
            workload: WorkloadStatus {
                kind: w.map(|w| w.kind.clone()),
                name: sources
                    .first()
                    .map_or_else(|| s.workload.clone(), |p| p.workload.clone()),
                replicas: Replicas {
                    current: w.map_or(0, |w| w.desired),
                    ready: w.map_or(0, |w| w.ready),
                    min: s.scale.min,
                    max: s.scale.max,
                },
                state,
                health: w.and_then(|w| w.health.clone()),
            },
            sources,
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
        // one that this stage doesn't have isn't waited for
        let here = |r: &&oversight_domain::Relation| {
            let to = self.catalog.services.get(&r.to);
            to.is_none_or(|t| t.in_stage)
        };
        s.relations
            .iter()
            .filter(here)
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

fn service_ref(s: &Service, r: &Run) -> ServiceRef {
    ServiceRef {
        id: s.id.to_string(),
        workload: r.workload.clone(),
    }
}

/// What a source was read to have of a service.
fn workload<'a>(read: &'a BTreeMap<String, PlatformSnapshot>, r: &Run) -> Option<&'a Workload> {
    let all = &read.get(&r.source)?.workloads;
    all.iter().find(|w| w.name == r.workload)
}

/// Why a service isn't supervised here.
fn away(s: &Service) -> String {
    if s.in_stage {
        format!("remote (site {})", s.id.site)
    } else {
        "not in this stage".into()
    }
}

fn scaler(p: &Platform) -> AppResult<&dyn crate::ports::Scaler> {
    p.scaler.as_deref().ok_or_else(|| AppError::Unsupported {
        op: "scale".into(),
        reason: format!("platform `{}` doesn't scale", p.name),
    })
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
    /// False, of a service that no source of the stage has.
    pub in_stage: bool,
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
