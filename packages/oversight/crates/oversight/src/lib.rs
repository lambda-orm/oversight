//! `oversight`: environment-agnostic supervision (docs/OVERSIGHT.md). Today
//! the scenario's check, the status over the fake platform and a read-only
//! HTTP API (`serve`, the start of A2). Two binaries: `oversight` and `oversight-ops`, the telemetry reader.
use std::path::PathBuf;
use std::process::ExitCode;

mod auth;
mod live;
mod mcp;
mod ops;
mod serve;
mod stages;

const USAGE: &str = "usage: oversight config check [--config FILE] [--stage NAME] [--show] [--json]
       oversight status [--config FILE] [--stage NAME] [--json]
       oversight serve [--config FILE] [--listen ADDR] [--state DIR] [--layout FILE] [--mcp MODE] [--read-only]
                                                        the HTTP API and its MCP: status, topology, control, logs, hosts, layouts (auth from the scenario)
       oversight ops serve [--config FILE] [--listen ADDR] [--mcp MODE]
                                                        the telemetry API, by the binary oversight-ops next to this one
       oversight health [--listen ADDR]                 exit 0 if serve answers /health/live (an image's healthcheck)

  --config FILE  the scenario (default $OVERSIGHT_CONFIG, else /etc/oversight/config.yaml)
  --stage NAME   the stage of status (default the scenario's default one); config check looks at every one, or only at this
  --show         print the merged scenario, secrets hidden, each key with its file
  --json         the result as JSON
  --listen ADDR  where serve listens (default $OVERSIGHT_LISTEN, else 127.0.0.1:9480);
                 ops serve: $OVERSIGHT_OPS_LISTEN, else 127.0.0.1:9481
  --state DIR    where serve keeps the desired state (DIR/desired.json; DIR/STAGE/desired.json of a stage that isn't the default) (default $OVERSIGHT_STATE, else memory)
  --mcp MODE     what /mcp offers: write (every tool the credential may use), read or off (default $OVERSIGHT_MCP, else write)
  --read-only    serve says what it would do and changes nothing";

const OPS_USAGE: &str = "usage: oversight-ops serve [--config FILE] [--listen ADDR] [--mcp MODE]
                                                        the telemetry API: logs, metrics and traces from the scenario's backends (no platform)

  --config FILE  the scenario (default $OVERSIGHT_CONFIG, else /etc/oversight/config.yaml)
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
const PLATFORMS: [&str; 4] = ["docker", "host", "kubernetes", "fake"];

/// The telemetry adapters of §7.3 (A7, A8).
const TELEMETRY: [&str; 29] = [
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
    "quickwit",
    "greptimedb",
    "openobserve",
    "signoz",
    "alertmanager",
    "netdata",
    "zabbix",
    "sentry",
    "zipkin",
    "grafana",
    "vmui",
    "victorialogs-ui",
    "jaeger-ui",
    "kibana",
    "opensearch-dashboards",
    "sentry-ui",
    "openobserve-ui",
    "signoz-ui",
    "platform",
];

fn options() -> oversight_config::Options {
    oversight_config::Options {
        fragment_dirs: vec![PathBuf::from("/etc/oversight/fragments")],
        platform_adapters: Some(PLATFORMS.iter().map(|s| (*s).to_owned()).collect()),
        telemetry_adapters: Some(TELEMETRY.iter().map(|s| (*s).to_owned()).collect()),
        ..oversight_config::Options::default()
    }
}

fn default_config() -> PathBuf {
    std::env::var("OVERSIGHT_CONFIG").map_or_else(
        |_| PathBuf::from("/etc/oversight/config.yaml"),
        PathBuf::from,
    )
}

/// The platforms this binary has.
fn registry() -> oversight_application::Registry {
    oversight_application::Registry::default()
        .with(Box::new(oversight_platform_fake::FakeFactory::default()))
        .with(Box::new(oversight_platform_docker::DockerFactory))
        .with(Box::new(oversight_platform_host::HostFactory))
        .with(Box::new(oversight_platform_kubernetes::KubernetesFactory))
}

/// A stage of the scenario, with its use cases built.
struct Built {
    oversight: oversight_application::Oversight,
    views: oversight_application::Views,
    auth: serde_json::Value,
    sources: oversight_application::StageSources,
    warnings: Vec<String>,
}

/// The options, for a stage (none: the default one).
fn of_stage(stage: Option<&str>) -> oversight_config::Options {
    oversight_config::Options {
        stage: stage.map(str::to_owned),
        ..options()
    }
}

/// Loads a stage and builds the use cases over the platforms this binary has. The desired state is kept in `store`.
fn assemble(
    config: &std::path::Path,
    stage: Option<&str>,
    read_only: bool,
    store: Box<dyn oversight_application::StateStore>,
) -> Result<Built, stages::Broken> {
    let loaded = oversight_config::load(config, &of_stage(stage))?;
    let sources = oversight_application::StageSources::of(&loaded);
    let warnings = loaded.warnings.iter().map(ToString::to_string).collect();
    let auth = loaded.scenario.auth.clone();
    let views = oversight_application::Views::new(
        loaded.scenario.catalog.clone(),
        loaded.scenario.views.clone(),
    )
    .with_definition(loaded.scenario.definition.clone());
    let oversight = oversight_application::Oversight::new(
        loaded.scenario,
        &registry(),
        store,
        Box::new(oversight_application::HostDevices),
        read_only,
    )
    .map_err(|errors| oversight_config::Failed {
        errors: errors
            .into_iter()
            .map(|message| oversight_config::Problem {
                path: String::new(),
                message,
            })
            .collect(),
        warnings: vec![],
        auth: Some(auth.clone()),
    })?;
    Ok(Built {
        oversight,
        views,
        auth,
        sources,
        warnings,
    })
}

fn failed(errors: &[String]) -> ExitCode {
    for e in errors {
        eprintln!("error: {e}");
    }
    ExitCode::FAILURE
}

fn usage(message: &str) -> ExitCode {
    eprintln!("{message}\n{USAGE}");
    ExitCode::from(2)
}

fn status(args: &[String]) -> ExitCode {
    let mut config = default_config();
    let mut json = false;
    let mut stage = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => match it.next() {
                Some(f) => config = PathBuf::from(f),
                None => return usage("--config needs a file"),
            },
            "--stage" => match it.next() {
                Some(s) => stage = Some(s.as_str()),
                None => return usage("--stage needs a name"),
            },
            "--json" => json = true,
            other => return usage(&format!("unknown option {other}")),
        }
    }
    let store = Box::new(oversight_application::MemoryStateStore::default());
    let oversight = match assemble(&config, stage, true, store) {
        Ok(built) => {
            for w in &built.warnings {
                eprintln!("warning: {w}");
            }
            built.oversight
        }
        Err(broken) => return failed(&broken.errors),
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
    println!("site {} — {:?}", st.site, st.state);
    for s in &st.services {
        let down: Vec<&str> = s
            .dependencies
            .iter()
            .filter(|d| d.required && d.state != oversight_domain::State::Running)
            .map(|d| d.id.as_str())
            .collect();
        let state = format!("{:?}", s.workload.state).to_lowercase();
        let remote = match (s.supervised, s.in_stage) {
            (true, _) => "",
            (_, true) => " (remote)",
            _ => " (not in this stage)",
        };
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
    let (mut show, mut json) = (false, false);
    let mut stage = None;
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
            "--show" => show = true,
            "--json" => json = true,
            other => return usage(&format!("unknown option {other}")),
        }
    }
    let names: Vec<String> = match (stage, oversight_config::stages(&config, &options())) {
        (Some(s), _) => vec![s],
        (None, Ok(all)) => {
            // the default one first: it is the one that is told whole
            let (mut names, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|s| s.default);
            names.extend(rest);
            names.into_iter().map(|s| s.name).collect()
        }
        // what is wrong is told by its loading
        (None, Err(_)) => vec![oversight_config::DEFAULT_STAGE.into()],
    };
    let all: Vec<_> = names
        .iter()
        .map(|name| (name, oversight_config::load(&config, &of_stage(Some(name)))))
        .collect();
    let ok = all.iter().all(|(_, l)| l.is_ok());
    if json {
        let told: Vec<_> = all.iter().map(|(name, l)| checked(name, l, show)).collect();
        let mut out = told[0].clone();
        out["ok"] = ok.into();
        out["stages"] = told.into();
        println!("{out:#}");
    } else {
        for (name, loaded) in &all {
            print_checked(&config, name, loaded, show);
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

type Checked = Result<oversight_config::Loaded, oversight_config::Failed>;

fn checked(name: &str, loaded: &Checked, show: bool) -> serde_json::Value {
    match loaded {
        Ok(loaded) => {
            let c = &loaded.scenario.catalog;
            serde_json::json!({
                "ok": true,
                "stage": name,
                "warnings": loaded.warnings,
                "site": c.site,
                "views": loaded.scenario.views.iter().map(|v| &v.view.name).collect::<Vec<_>>(),
                "supervised": c.supervised().map(|s| s.id.to_string()).collect::<Vec<_>>(),
                "services": c.services.len(),
                "nodes": c.nodes.len(),
                "merged": show.then(|| oversight_config::masked(&loaded.merged)),
                "origins": show.then_some(&loaded.origins),
            })
        }
        Err(failed) => serde_json::json!({
            "ok": false, "stage": name, "errors": failed.errors, "warnings": failed.warnings
        }),
    }
}

fn print_checked(config: &std::path::Path, name: &str, loaded: &Checked, show: bool) {
    match loaded {
        Ok(loaded) => {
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
            let c = &loaded.scenario.catalog;
            println!(
                "ok: {} — stage {name}, site {}: {} services ({} supervised), {} nodes, {} views, {} warnings",
                config.display(),
                c.site,
                c.services.len(),
                c.supervised().count(),
                c.nodes.len(),
                loaded.scenario.views.len(),
                loaded.warnings.len()
            );
        }
        Err(failed) => {
            for w in &failed.warnings {
                eprintln!("warning: {w}");
            }
            for e in &failed.errors {
                eprintln!("error: {e}");
            }
            eprintln!(
                "{} — stage {name}: {} errors",
                config.display(),
                failed.errors.len()
            );
        }
    }
}
