//! `oversight`: environment-agnostic supervision (docs/OVERSIGHT.md). Today
//! the scenario's check, the status over the fake platform and a read-only
//! HTTP API (`serve`, the start of A2). Two binaries: `oversight` and `oversight-ops`, the telemetry reader.
use std::path::PathBuf;
use std::process::ExitCode;

mod auth;
mod mcp;
mod ops;
mod serve;

const USAGE: &str = "usage: oversight config check [--config FILE] [--stage NAME] [--show] [--json]
       oversight status [--config FILE] [--stage NAME] [--json]
       oversight serve [--config FILE] [--stage NAME] [--listen ADDR] [--state DIR] [--layout FILE] [--mcp MODE] [--read-only]
                                                        the HTTP API and its MCP: status, topology, control, logs, hosts, layouts (auth from the scenario)
       oversight ops serve [--config FILE] [--stage NAME] [--listen ADDR] [--mcp MODE]
                                                        the telemetry API, by the binary oversight-ops next to this one
       oversight health [--listen ADDR]                 exit 0 if serve answers /health/live (an image's healthcheck)

  --config FILE  the scenario (default $OVERSIGHT_CONFIG, else /etc/oversight/config.yaml)
  --stage NAME   which of its stages (default $OVERSIGHT_STAGE, else the instance's, else the first one)
  --show         print the merged scenario, secrets hidden, each key with its file
  --json         the result as JSON
  --listen ADDR  where serve listens (default $OVERSIGHT_LISTEN, else 127.0.0.1:9480);
                 ops serve: $OVERSIGHT_OPS_LISTEN, else 127.0.0.1:9481
  --state DIR    where serve keeps the desired state (DIR/desired.json) (default $OVERSIGHT_STATE, else memory)
  --mcp MODE     what /mcp offers: write (every tool the credential may use), read or off (default $OVERSIGHT_MCP, else write)
  --read-only    serve says what it would do and changes nothing";

const OPS_USAGE: &str = "usage: oversight-ops serve [--config FILE] [--stage NAME] [--listen ADDR] [--mcp MODE]
                                                        the telemetry API: logs, metrics and traces from the scenario's backends (no platform)

  --config FILE  the scenario (default $OVERSIGHT_CONFIG, else /etc/oversight/config.yaml)
  --stage NAME   which of its stages (default $OVERSIGHT_STAGE, else the instance's, else the first one)
  --listen ADDR  where it listens (default $OVERSIGHT_OPS_LISTEN, else 127.0.0.1:9481)
  --mcp MODE     /mcp: on (write, read: it only reads) or off (default $OVERSIGHT_MCP, else on)";

/// The binary `oversight-ops`.
pub fn ops_cli() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => ops::run(&args[1..]),
        Some("-h" | "--help") => {
            println!("{OPS_USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{OPS_USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `oversight ops …`: this process becomes `oversight-ops`, the one next to it or the one in the PATH.
fn become_ops(args: &[String]) -> ExitCode {
    use std::os::unix::process::CommandExt;
    let beside = std::env::current_exe()
        .map(|p| p.with_file_name("oversight-ops"))
        .ok()
        .filter(|p| p.is_file());
    let program = beside.unwrap_or_else(|| PathBuf::from("oversight-ops"));
    let e = std::process::Command::new(&program).args(args).exec();
    eprintln!("error: {}: {e}", program.display());
    ExitCode::FAILURE
}

/// The binary `oversight`.
pub fn cli() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("config") if args.get(1).map(String::as_str) == Some("check") => check(&args[2..]),
        Some("status") => status(&args[1..]),
        Some("serve") => serve::run(&args[1..]),
        Some("ops") if args.get(1).map(String::as_str) == Some("serve") => become_ops(&args[1..]),
        Some("health") => serve::health(&args[1..]),
        Some("-h" | "--help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// The platform adapters this binary will have (A1, A9) and the ones it has.
const PLATFORMS: [&str; 3] = ["docker", "kubernetes", "fake"];

/// The telemetry adapters of §7.3 (A7, A8).
const TELEMETRY: [&str; 20] = [
    "victoriametrics",
    "prometheus",
    "elasticsearch",
    "opensearch",
    "influxdb",
    "victorialogs",
    "loki",
    "victoriatraces",
    "jaeger",
    "tempo",
    "sentry",
    "zipkin",
    "grafana",
    "vmui",
    "victorialogs-ui",
    "jaeger-ui",
    "kibana",
    "opensearch-dashboards",
    "sentry-ui",
    "platform",
];

fn options(stage: Option<String>) -> oversight_config::Options {
    oversight_config::Options {
        stage,
        fragment_dirs: vec![PathBuf::from("/etc/oversight/fragments")],
        platform_adapters: Some(PLATFORMS.iter().map(|s| (*s).to_owned()).collect()),
        telemetry_adapters: Some(TELEMETRY.iter().map(|s| (*s).to_owned()).collect()),
        ..oversight_config::Options::default()
    }
}

/// The stage of the environment.
fn default_stage() -> Option<String> {
    std::env::var("OVERSIGHT_STAGE")
        .ok()
        .filter(|s| !s.is_empty())
}

fn default_config() -> PathBuf {
    std::env::var("OVERSIGHT_CONFIG").map_or_else(
        |_| PathBuf::from("/etc/oversight/config.yaml"),
        PathBuf::from,
    )
}

/// Loads the scenario and builds the use cases over the platforms this binary
/// has; returns them with its views and the scenario's `auth` block. The desired state is
/// kept in `state` (DIR/desired.json) when given, else in memory.
fn build(
    config: &std::path::Path,
    stage: Option<String>,
    read_only: bool,
    state: Option<&std::path::Path>,
) -> Option<(
    oversight_application::Oversight,
    oversight_application::Views,
    serde_json::Value,
)> {
    let loaded = match oversight_config::load(config, &options(stage)) {
        Ok(l) => l,
        Err(f) => {
            for e in &f.errors {
                eprintln!("error: {e}");
            }
            return None;
        }
    };
    for w in &loaded.warnings {
        eprintln!("warning: {w}");
    }
    let auth = loaded.scenario.auth.clone();
    let views = oversight_application::Views::new(
        loaded.scenario.catalog.clone(),
        loaded.scenario.views.clone(),
    )
    .with_definition(loaded.scenario.definition.clone());
    let registry = oversight_application::Registry::default()
        .with(Box::new(oversight_platform_fake::FakeFactory::default()))
        .with(Box::new(oversight_platform_docker::DockerFactory));
    let store: Box<dyn oversight_application::StateStore> = match state {
        Some(p) => Box::new(oversight_application::FileStateStore::new(p)),
        None => Box::new(oversight_application::MemoryStateStore::default()),
    };
    match oversight_application::Oversight::new(
        loaded.scenario,
        &registry,
        store,
        Box::new(oversight_application::HostDevices),
        read_only,
    ) {
        Ok(s) => Some((s, views, auth)),
        Err(errors) => {
            for e in errors {
                eprintln!("error: {e}");
            }
            None
        }
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!("{message}\n{USAGE}");
    ExitCode::from(2)
}

fn status(args: &[String]) -> ExitCode {
    let mut config = default_config();
    let mut stage = default_stage();
    let mut json = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => match it.next() {
                Some(f) => config = PathBuf::from(f),
                None => return usage("--config needs a file"),
            },
            "--stage" => match it.next() {
                Some(s) => stage = Some(s.clone()),
                None => return usage("--stage needs a name"),
            },
            "--json" => json = true,
            other => return usage(&format!("unknown option {other}")),
        }
    }
    let Some((oversight, ..)) = build(&config, stage, true, None) else {
        return ExitCode::FAILURE;
    };
    let st = oversight.status(&oversight_application::Caller::local());
    if json {
        return match serde_json::to_string_pretty(&st) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    println!(
        "site {} — stages [{}] — {:?}",
        st.site,
        st.stages.join(", "),
        st.state
    );
    for s in &st.services {
        let down: Vec<&str> = s
            .dependencies
            .iter()
            .filter(|d| d.required && d.state != oversight_domain::State::Running)
            .map(|d| d.id.as_str())
            .collect();
        let state = format!("{:?}", s.workload.state).to_lowercase();
        let remote = if s.supervised { "" } else { " (remote)" };
        let needs = if down.is_empty() {
            String::new()
        } else {
            format!("  needs: {}", down.join(", "))
        };
        println!(
            "  {:<24} {:<9} {}/{}{remote}{needs}",
            s.id, state, s.workload.replicas.ready, s.workload.replicas.current
        );
    }
    for u in &st.undeclared {
        println!("  undeclared: {}/{} ({})", u.platform, u.workload, u.kind);
    }
    for (p, e) in &st.platform_errors {
        println!("  platform {p}: {e}");
    }
    ExitCode::SUCCESS
}

fn check(args: &[String]) -> ExitCode {
    let mut config = default_config();
    let mut stage = default_stage();
    let (mut show, mut json) = (false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => match it.next() {
                Some(f) => config = PathBuf::from(f),
                None => {
                    eprintln!("--config needs a file");
                    return ExitCode::from(2);
                }
            },
            "--stage" => match it.next() {
                Some(s) => stage = Some(s.clone()),
                None => return usage("--stage needs a name"),
            },
            "--show" => show = true,
            "--json" => json = true,
            other => {
                eprintln!("unknown option {other}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    match oversight_config::load(&config, &options(stage)) {
        Ok(loaded) => {
            let c = &loaded.scenario.catalog;
            if json {
                let out = serde_json::json!({
                    "ok": true,
                    "warnings": loaded.warnings,
                    "site": c.site,
                    "stages": c.stages_active,
                    "stage": loaded.scenario.stage,
                    "allStages": loaded.scenario.stages,
                    "views": loaded.scenario.views.iter().map(|v| &v.view.name).collect::<Vec<_>>(),
                    "supervised": c.supervised().map(|s| s.id.to_string()).collect::<Vec<_>>(),
                    "services": c.services.len(),
                    "nodes": c.nodes.len(),
                    "merged": show.then(|| oversight_config::masked(&loaded.merged)),
                    "origins": show.then_some(&loaded.origins),
                });
                println!("{out:#}");
            } else {
                for w in &loaded.warnings {
                    println!("warning: {w}");
                }
                if show {
                    let masked = oversight_config::masked(&loaded.merged);
                    println!("{masked:#}");
                    for (k, f) in &loaded.origins {
                        println!("  {k}  ← {f}");
                    }
                }
                println!(
                    "ok: {} — site {}, stages [{}]: {} services ({} supervised), {} nodes, {} views, {} warnings",
                    config.display(),
                    c.site,
                    c.stages_active.join(", "),
                    c.services.len(),
                    c.supervised().count(),
                    c.nodes.len(),
                    loaded.scenario.views.len(),
                    loaded.warnings.len()
                );
            }
            ExitCode::SUCCESS
        }
        Err(failed) => {
            if json {
                let out = serde_json::json!({"ok": false, "errors": failed.errors, "warnings": failed.warnings});
                println!("{out:#}");
            } else {
                for w in &failed.warnings {
                    eprintln!("warning: {w}");
                }
                for e in &failed.errors {
                    eprintln!("error: {e}");
                }
                eprintln!("{}: {} errors", config.display(), failed.errors.len());
            }
            ExitCode::FAILURE
        }
    }
}
