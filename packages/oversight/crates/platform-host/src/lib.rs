//! `host`: a machine as a platform (docs/OVERSIGHT.md §8). Its services are its systemd units, the ones the mapping of the source
//! names: a machine has many more, and they aren't told as undeclared. The machine is the one oversight runs in or, with `ssh`,
//! another one. It only runs `systemctl`, `journalctl` and some readings of `/proc` and `/etc`; there is nothing to install.
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use oversight_application::{
    AppError, AppResult, Host, HostReader, Instance, InstanceStats, LogLine, LogReader, Platform,
    PlatformFactory, PlatformSnapshot, Reached, ServiceRef, StatsReader, Workload, WorkloadControl,
    WorkloadReader,
};
use oversight_ssh::{Ssh, quoted};
use serde::Deserialize;
use serde_json::{Map, Value};

const TIMEOUT: Duration = Duration::from_secs(20);
/// A restart waits for the unit.
const ACT: Duration = Duration::from_secs(120);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default)]
    ssh: Option<oversight_ssh::Settings>,
    /// Starts and stops with `sudo -n`: the user needs that right without a password.
    #[serde(default)]
    sudo: bool,
    /// `system` or `user`: whose units they are.
    #[serde(default)]
    scope: Option<String>,
}

pub struct HostFactory;

impl PlatformFactory for HostFactory {
    fn adapter(&self) -> &'static str {
        "host"
    }

    fn build(
        &self,
        name: &str,
        settings: &Map<String, Value>,
        services: &[ServiceRef],
    ) -> Result<Platform, String> {
        let units = services.iter().map(|s| s.workload.clone()).collect();
        let machine = Machine::new(settings, units)?;
        let host = || Box::new(machine.clone());
        Ok(Platform {
            name: name.to_owned(),
            adapter: "host".into(),
            reader: host(),
            control: Some(host()),
            scaler: None,
            hosts: Some(host()),
            logs: Some(host()),
            stats: Some(host()),
        })
    }

    /// Its workloads are all its services: some of them are to be chosen for the mapping.
    fn check(&self, settings: &Map<String, Value>) -> Result<Reached, String> {
        let machine = Machine::new(settings, vec![])?;
        let list = "list-units --type=service --all --plain --no-legend --no-pager";
        let out = machine.systemctl(list, &[]).map_err(|e| e.to_string())?;
        let hosts = machine.hosts().map_err(|e| e.to_string())?;
        Ok(Reached {
            version: hosts.first().and_then(|h| h.runtime.clone()),
            hosts: hosts.into_iter().map(|h| h.name).collect(),
            workloads: listed(&out),
            notes: vec![],
        })
    }
}

/// How a command ended, whatever ran it.
struct Ran {
    ok: bool,
    stdout: Vec<u8>,
    stderr: String,
}

/// Where the commands of a machine are run.
trait Shell: Send + Sync {
    fn run(&self, command: &str, timeout: Duration) -> Result<Ran, String>;
}

/// The machine oversight runs in.
struct Local;

impl Shell for Local {
    fn run(&self, command: &str, _timeout: Duration) -> Result<Ran, String> {
        let out = Command::new("/bin/sh")
            .args(["-c", command])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| {
                format!("no commands can be run here ({e}): another machine is reached with `ssh`")
            })?;
        Ok(Ran {
            ok: out.status.success(),
            stdout: out.stdout,
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        })
    }
}

impl Shell for Ssh {
    fn run(&self, command: &str, timeout: Duration) -> Result<Ran, String> {
        let out = Ssh::run(self, command, timeout)?;
        Ok(Ran {
            ok: out.code == 0,
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }
}

/// The CPU time a unit had used when it was last read.
type Samples = Arc<Mutex<HashMap<String, (Instant, u64)>>>;

#[derive(Clone)]
struct Machine {
    shell: Arc<dyn Shell>,
    sudo: bool,
    user: bool,
    /// The units of its mapping, as they are called in it.
    units: Vec<String>,
    samples: Samples,
}

impl Machine {
    fn new(settings: &Map<String, Value>, units: Vec<String>) -> Result<Self, String> {
        let s: Settings =
            serde_json::from_value(Value::Object(settings.clone())).map_err(|e| e.to_string())?;
        for unit in &units {
            valid(unit)?;
        }
        let shell: Arc<dyn Shell> = match s.ssh {
            Some(ssh) => Arc::new(Ssh::new(ssh)?),
            None => Arc::new(Local),
        };
        Ok(Self {
            shell,
            sudo: s.sudo,
            user: match s.scope.as_deref() {
                None | Some("" | "system") => false,
                Some("user") => true,
                Some(other) => return Err(format!("scope: `{other}`: system or user")),
            },
            units,
            samples: Samples::default(),
        })
    }

    /// Runs a command of this file. What comes of the scenario goes in it `quoted`.
    fn run(&self, command: &str, timeout: Duration) -> AppResult<String> {
        let failed = |e: String| AppError::Platform(format!("host: {e}"));
        let ran = self.shell.run(command, timeout).map_err(failed)?;
        if ran.ok {
            Ok(String::from_utf8_lossy(&ran.stdout).into_owned())
        } else {
            let why = ran.stderr.lines().next().unwrap_or("it failed").to_owned();
            Err(failed(why))
        }
    }

    fn scope(&self) -> &'static str {
        if self.user { "--user " } else { "" }
    }

    fn systemctl(&self, what: &str, units: &[String]) -> AppResult<String> {
        let command = format!("LC_ALL=C systemctl {}{what}{}", self.scope(), words(units));
        self.run(&command, TIMEOUT)
    }

    fn show(&self, units: &[String]) -> AppResult<Vec<Unit>> {
        if units.is_empty() {
            return Ok(vec![]);
        }
        let read = "show --no-pager -p LoadState,ActiveState,SubState,NRestarts,MainPID,MemoryCurrent,MemoryMax,CPUUsageNSec,TasksCurrent --";
        let out = self.systemctl(read, units)?;
        let all = shown(&out);
        if all.len() != units.len() {
            return Err(AppError::Platform(format!(
                "host: {} units were asked for, and {} answered",
                units.len(),
                all.len()
            )));
        }
        Ok(all)
    }

    fn act(&self, op: &str, s: &ServiceRef) -> AppResult<()> {
        let sudo = if self.sudo && !self.user {
            "sudo -n "
        } else {
            ""
        };
        let unit = words(std::slice::from_ref(&s.workload));
        let command = format!(
            "LC_ALL=C {sudo}systemctl {}--no-ask-password {op} --{unit}",
            self.scope()
        );
        self.run(&command, ACT).map(|_| ())
    }
}

/// A unit's name can't be an option nor have anything of a shell.
fn valid(unit: &str) -> Result<(), String> {
    let known = |c: char| c.is_ascii_alphanumeric() || "-_.@:\\".contains(c);
    if !unit.is_empty() && unit.len() < 256 && !unit.starts_with('-') && unit.chars().all(known) {
        Ok(())
    } else {
        Err(format!("`{unit}` isn't the name of a systemd unit"))
    }
}

fn words(units: &[String]) -> String {
    units.iter().map(|u| format!(" {}", quoted(u))).collect()
}

/// The services `systemctl list-units` tells, without the ones that aren't installed.
fn listed(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            let (unit, load) = (parts.next()?, parts.next()?);
            (load == "loaded").then(|| unit.trim_end_matches(".service").to_owned())
        })
        .collect()
}

#[derive(Debug, Default, PartialEq)]
struct Unit {
    exists: bool,
    active: String,
    sub: String,
    restarts: u32,
    pid: u64,
    memory: Option<u64>,
    memory_max: Option<u64>,
    cpu_ns: Option<u64>,
    tasks: Option<u64>,
}

/// What `systemctl show` tells: `Key=value`, a unit after another in the order they were asked, with a blank line between.
fn shown(out: &str) -> Vec<Unit> {
    out.split("\n\n")
        .filter(|b| !b.trim().is_empty())
        .map(|block| {
            let mut u = Unit::default();
            for (key, value) in block.lines().filter_map(|l| l.split_once('=')) {
                // `[not set]`, `infinity`
                let number = value.parse::<u64>().ok().filter(|n| *n != u64::MAX);
                match key {
                    "LoadState" => u.exists = value != "not-found",
                    "ActiveState" => value.clone_into(&mut u.active),
                    "SubState" => value.clone_into(&mut u.sub),
                    "NRestarts" => {
                        u.restarts = number.and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
                    }
                    "MainPID" => u.pid = number.unwrap_or(0),
                    "MemoryCurrent" => u.memory = number,
                    "MemoryMax" => u.memory_max = number,
                    "CPUUsageNSec" => u.cpu_ns = number,
                    "TasksCurrent" => u.tasks = number,
                    _ => {}
                }
            }
            u
        })
        .collect()
}

fn workload(name: &str, u: &Unit) -> Workload {
    let starting = matches!(u.active.as_str(), "activating" | "reloading");
    let ready = u.active == "active";
    // one that failed was wanted
    let failed = u.active == "failed";
    Workload {
        name: name.to_owned(),
        kind: "systemd-unit".into(),
        desired: u32::from(ready || starting),
        ready: u32::from(ready),
        starting,
        health: failed.then(|| "failed".to_owned()),
        instances: vec![Instance {
            id: if u.pid == 0 {
                name.to_owned()
            } else {
                u.pid.to_string()
            },
            name: name.to_owned(),
            // as a container says it
            state: match u.active.as_str() {
                "active" => "running".into(),
                "inactive" | "failed" => "exited".into(),
                other => format!("{other} ({})", u.sub),
            },
            restarts: u.restarts,
            ..Instance::default()
        }],
        unscalable: Some("a systemd unit has one instance".into()),
    }
}

impl WorkloadReader for Machine {
    fn snapshot(&self) -> AppResult<PlatformSnapshot> {
        // it is seen to answer even without units
        if self.units.is_empty() {
            self.systemctl("--version", &[])?;
        }
        let units = self.show(&self.units)?;
        Ok(PlatformSnapshot {
            workloads: self
                .units
                .iter()
                .zip(&units)
                .filter(|(_, u)| u.exists)
                .map(|(name, u)| workload(name, u))
                .collect(),
        })
    }
}

impl WorkloadControl for Machine {
    fn start(&self, s: &ServiceRef) -> AppResult<()> {
        self.act("start", s)
    }
    fn stop(&self, s: &ServiceRef) -> AppResult<()> {
        self.act("stop", s)
    }
    fn restart(&self, s: &ServiceRef) -> AppResult<()> {
        self.act("restart", s)
    }
}

impl HostReader for Machine {
    fn hosts(&self) -> AppResult<Vec<Host>> {
        let out = self.run(
            "uname -n; uname -r; uname -m; nproc; grep MemTotal /proc/meminfo; LC_ALL=C systemctl --version | head -n 1; . /etc/os-release && echo \"$PRETTY_NAME\"",
            TIMEOUT,
        )?;
        Ok(vec![host(&out)])
    }
}

fn host(out: &str) -> Host {
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    let line = |i: usize| {
        lines
            .get(i)
            .filter(|l| !l.is_empty())
            .map(|l| (*l).to_owned())
    };
    let kb = line(4).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok());
    Host {
        name: line(0).unwrap_or_else(|| "host".into()),
        kernel: line(1),
        architecture: line(2),
        cpus: line(3).and_then(|n| n.parse().ok()),
        memory_bytes: kb.map(|kb| kb * 1024),
        // `systemd 255 (255.4-1ubuntu8)`
        runtime: line(5).map(|v| v.split(" (").next().unwrap_or_default().to_owned()),
        os: line(6),
        state: "ready".into(),
        ..Host::default()
    }
}

impl LogReader for Machine {
    fn logs(&self, s: &ServiceRef, tail: u32) -> AppResult<Vec<LogLine>> {
        let unit = quoted(&s.workload);
        let command = format!(
            "journalctl {}-u {unit} -n {tail} -o json --no-pager",
            self.scope()
        );
        let out = self.run(&command, TIMEOUT)?;
        Ok(out.lines().filter_map(|l| line(&s.workload, l)).collect())
    }
}

/// A line of `journalctl -o json`.
fn line(unit: &str, json: &str) -> Option<LogLine> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = match v.get("MESSAGE")? {
        Value::String(s) => s.clone(),
        // what isn't text comes as its bytes
        Value::Array(bytes) => {
            let byte = |b: &Value| b.as_u64().and_then(|b| u8::try_from(b).ok());
            String::from_utf8_lossy(&bytes.iter().filter_map(byte).collect::<Vec<_>>()).into_owned()
        }
        _ => return None,
    };
    let field = |k: &str| v.get(k).and_then(Value::as_str);
    let micros = field("__REALTIME_TIMESTAMP").and_then(|t| t.parse::<i64>().ok());
    let error = field("PRIORITY")
        .and_then(|p| p.parse::<u8>().ok())
        .is_some_and(|p| p <= 3);
    Some(LogLine {
        instance: unit.to_owned(),
        stream: if error { "stderr" } else { "stdout" }.into(),
        time: micros.and_then(|m| Some(jiff::Timestamp::from_microsecond(m).ok()?.to_string())),
        text,
    })
}

/// The first reading of a unit has no CPU: there is nothing to compare it with.
impl StatsReader for Machine {
    fn stats(&self, s: &ServiceRef) -> AppResult<Vec<InstanceStats>> {
        let units = self.show(std::slice::from_ref(&s.workload))?;
        let Some(u) = units.first().filter(|u| u.exists && u.active == "active") else {
            return Ok(vec![]);
        };
        let now = Instant::now();
        let before = u.cpu_ns.and_then(|cpu| {
            let mut samples = self.samples.lock().unwrap_or_else(PoisonError::into_inner);
            samples.insert(s.workload.clone(), (now, cpu))
        });
        Ok(vec![InstanceStats {
            instance: s.workload.clone(),
            cpu_percent: before.zip(u.cpu_ns).and_then(|((at, was), cpu)| {
                percent(cpu.checked_sub(was)?, now.saturating_duration_since(at))
            }),
            memory_bytes: u.memory,
            memory_limit_bytes: u.memory_max,
            pids: u.tasks,
            ..InstanceStats::default()
        }])
    }
}

/// The CPU used in a time: 100 is a whole one.
#[allow(clippy::cast_precision_loss)]
fn percent(used_ns: u64, time: Duration) -> Option<f64> {
    let secs = time.as_secs_f64();
    (secs > 0.1).then(|| (used_ns as f64 / 1e9 / secs * 1000.0).round() / 10.0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn units_are_read_in_the_order_they_were_asked() {
        let out = "MainPID=10\nNRestarts=2\nMemoryCurrent=2048\nMemoryMax=infinity\nCPUUsageNSec=5\nTasksCurrent=3\nLoadState=loaded\nActiveState=active\nSubState=running\n\nMainPID=0\nMemoryCurrent=[not set]\nLoadState=not-found\nActiveState=inactive\nSubState=dead\n\nMainPID=0\nLoadState=loaded\nActiveState=failed\nSubState=failed\n";
        let all = shown(out);
        assert_eq!(all.len(), 3);
        let db = workload("postgresql", &all[0]);
        assert_eq!((db.desired, db.ready, db.instances[0].restarts), (1, 1, 2));
        assert_eq!((all[0].memory, all[0].memory_max), (Some(2048), None));
        assert!(!all[1].exists);
        let broken = workload("x", &all[2]);
        assert_eq!(
            (broken.ready, broken.health.as_deref()),
            (0, Some("failed"))
        );
    }

    #[test]
    fn a_unit_can_not_be_an_order() {
        for unit in ["postgresql", "getty@tty1.service", r"dev-disk\x2d1.mount"] {
            assert!(valid(unit).is_ok(), "{unit}");
        }
        for unit in ["", "-H", "a b", "a;reboot", "$(x)", "a'b", "a\nb"] {
            assert!(valid(unit).is_err(), "{unit}");
        }
        let s = ServiceRef {
            id: "a/b".into(),
            workload: "a;b".into(),
        };
        assert!(HostFactory.build("h", &Map::new(), &[s]).is_err());
    }

    /// Answers what it is told, and keeps what it was asked.
    struct Scripted(Mutex<Vec<String>>, &'static str);

    impl Shell for Scripted {
        fn run(&self, command: &str, _: Duration) -> Result<Ran, String> {
            self.0.lock().unwrap().push(command.to_owned());
            Ok(Ran {
                ok: true,
                stdout: self.1.as_bytes().to_vec(),
                stderr: String::new(),
            })
        }
    }

    #[test]
    fn it_reads_and_acts_on_its_units_only() {
        let out = "LoadState=loaded\nActiveState=active\nSubState=running\n\nLoadState=not-found\nActiveState=inactive\n";
        let shell = Arc::new(Scripted(Mutex::default(), out));
        let settings = serde_json::json!({ "sudo": true });
        let units = vec!["postgresql".to_owned(), "nope".to_owned()];
        let mut machine = Machine::new(settings.as_object().unwrap(), units).unwrap();
        machine.shell = shell.clone();
        let seen = machine.snapshot().unwrap().workloads;
        assert_eq!(
            seen.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
            ["postgresql"]
        );
        let db = ServiceRef {
            id: "main/db".into(),
            workload: "postgresql".into(),
        };
        machine.restart(&db).unwrap();
        let asked = shell.0.lock().unwrap();
        assert!(asked[0].ends_with("-- 'postgresql' 'nope'"), "{}", asked[0]);
        assert_eq!(
            asked[1],
            "LC_ALL=C sudo -n systemctl --no-ask-password restart -- 'postgresql'"
        );
    }

    #[test]
    fn what_a_machine_says_of_itself_and_its_journal() {
        let h = host(
            "node1\n6.8.0\nx86_64\n8\nMemTotal:  1024 kB\nsystemd 255 (255.4-1)\nUbuntu 24.04 LTS\n",
        );
        assert_eq!(
            (h.name.as_str(), h.cpus, h.memory_bytes),
            ("node1", Some(8), Some(1_048_576))
        );
        assert_eq!(
            (h.runtime.as_deref(), h.os.as_deref()),
            (Some("systemd 255"), Some("Ubuntu 24.04 LTS"))
        );
        let l = line(
            "db",
            r#"{"MESSAGE":"ready","PRIORITY":"3","__REALTIME_TIMESTAMP":"1000000"}"#,
        )
        .unwrap();
        assert_eq!(
            (l.stream.as_str(), l.time.as_deref()),
            ("stderr", Some("1970-01-01T00:00:01Z"))
        );
        assert_eq!(line("db", r#"{"MESSAGE":[104,105]}"#).unwrap().text, "hi");
        assert_eq!(
            listed("a.service loaded active running A\nb.service not-found inactive dead b\n"),
            ["a"]
        );
        assert_eq!(percent(500_000_000, Duration::from_secs(1)), Some(50.0));
    }
}
