use std::fs;

use super::*;

fn write(dir: &Path, name: &str, text: &str) {
    if let Some(parent) = dir.join(name).parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(dir.join(name), text).unwrap();
}

fn env(name: &str) -> Option<String> {
    match name {
        "TOKEN" => Some("s3cret".into()),
        "HOME" => Some("/home/x".into()),
        _ => None,
    }
}

fn load_text(files: &[(&str, &str)]) -> Result<Loaded, Failed> {
    let dir = tempfile::tempdir().unwrap();
    for (n, t) in files {
        write(dir.path(), n, t);
    }
    load_with(&dir.path().join(files[0].0), &Options::default(), &env)
}

fn errors(r: Result<Loaded, Failed>) -> Vec<String> {
    match r {
        Ok(_) => vec![],
        Err(f) => f.errors.iter().map(ToString::to_string).collect(),
    }
}

const BASE: &str = r#"
version: 1
instance: { name: test, site: cloud }
platforms:
  docker: { adapter: docker, project: demo }
sites: { cloud: {}, home: {} }
layers:
  apps: { order: 1, groups: [apps] }
  data: { order: 2, groups: [data] }
placement: { groups: { apps: cloud, data: cloud } }
"#;

#[test]
fn includes_merge_with_the_top_file_winning_and_origins() {
    let loaded = load_text(&[
        (
            "top.yaml",
            "include: [shared/base.yaml]\nservices:\n  api: { group: apps, scale: { max: 3 } }\n",
        ),
        (
            "shared/base.yaml",
            &format!("{BASE}services:\n  api: {{ group: apps, description: API }}\n  db: {{ group: data, relations: [{{to: api}}] }}\n"),
        ),
    ])
    .unwrap();
    let c = &loaded.scenario.catalog;
    let api = &c.services[&NodeId::new("cloud", "api")];
    assert_eq!(api.description.get("en"), "API");
    assert_eq!(api.scale.max, 3);
    assert_eq!(api.workload, "api");
    assert!(api.supervised);
    assert_eq!(
        c.services[&NodeId::new("cloud", "db")].relations[0].to,
        NodeId::new("cloud", "api")
    );
    assert!(loaded.origins["services.api.scale.max"].ends_with("top.yaml"));
    assert!(loaded.origins["services.api.description"].ends_with("base.yaml"));
}

#[test]
fn an_include_cycle_or_a_missing_fragment_is_fatal() {
    let e = errors(load_text(&[
        ("a.yaml", "include: [b.yaml]\n"),
        ("b.yaml", "include: [a.yaml]\n"),
    ]));
    assert!(e.iter().any(|m| m.contains("cycle")), "{e:?}");
    let e = errors(load_text(&[("a.yaml", "include: [nope.yaml]\n")]));
    assert!(e.iter().any(|m| m.contains("not found")), "{e:?}");
}

#[test]
fn vars_and_environment_resolve_at_load_and_query_braces_stay() {
    let loaded = load_text(&[(
        "s.yaml",
        &format!(
            "{BASE}vars: {{ kube: \"${{KUBECONFIG:${{HOME}}/.kube/config}}\" }}\n\
             peers:\n  home: {{ url: http://h, token: \"${{TOKEN}}\", site: home }}\n\
             services:\n  api:\n    group: apps\n    links: {{ cfg: \"${{kube}}\" }}\n    observability:\n      queries:\n        errors: 'sum(rate(x{{ {{{{matchers}}}} }}[{{{{window}}}}]))'\n"
        ),
    )])
    .unwrap();
    let s = &loaded.scenario;
    assert_eq!(s.peers["home"].token.as_deref(), Some("s3cret"));
    let api = &s.catalog.services[&NodeId::new("cloud", "api")];
    assert_eq!(api.links["cfg"], "/home/x/.kube/config");
    assert_eq!(
        api.observability["queries"]["errors"],
        "sum(rate(x{ {{matchers}} }[{{window}}]))"
    );
    assert_eq!(masked(&loaded.merged)["peers"]["home"]["token"], "***");
}

#[test]
fn a_missing_variable_without_default_is_fatal() {
    let e = errors(load_text(&[(
        "s.yaml",
        &format!("{BASE}peers:\n  x: {{ url: \"${{NOPE}}\", site: home }}\n"),
    )]));
    assert!(
        e.iter()
            .any(|m| m.contains("peers.x.url") && m.contains("NOPE")),
        "{e:?}"
    );
}

#[test]
fn placement_by_group_and_only_the_instance_site_is_supervised() {
    let text = format!(
        "{BASE}services:\n  api: {{ group: apps }}\n  db: {{ group: data }}\n  edge: {{ site: home }}\n"
    );
    let loaded = load_text(&[("s.yaml", &text)]).unwrap();
    let c = &loaded.scenario.catalog;
    assert!(c.services[&NodeId::new("cloud", "db")].supervised);
    let edge = &c.services[&NodeId::new("home", "edge")];
    assert!(!edge.supervised);
    assert_eq!(c.supervised().count(), 2);

    let lite = text.replace("data: cloud", "data: home");
    let c = load_text(&[("s.yaml", &lite)]).unwrap().scenario.catalog;
    assert!(c.services.contains_key(&NodeId::new("home", "db")));
    assert!(c.services.contains_key(&NodeId::new("cloud", "api")));
}

#[test]
fn fatal_errors_have_their_key() {
    let bad = format!(
        "{BASE}servcies: {{}}\nservices:\n  api: {{ group: apps, platfrom: x }}\n  web: {{ platform: k8s, relations: [{{to: ghost}}] }}\n\
         order: {{ start: [nothing] }}\nauth:\n  credentials:\n    ui: {{ adapter: jwt, grant: [read, fly] }}\n"
    );
    let e = errors(load_text(&[("s.yaml", &bad)]));
    let has = |s: &str| e.iter().any(|m| m.contains(s));
    assert!(has("servcies: unknown section"), "{e:?}");
    assert!(has("services.api") && has("platfrom"), "{e:?}");
    assert!(
        has("services.web.platform: unknown platform `k8s`"),
        "{e:?}"
    );
    assert!(has("services.web.relations[0].to"), "{e:?}");
    assert!(has("order.start"), "{e:?}");
    assert!(has("unknown permission \"fly\""), "{e:?}");
}

#[test]
fn telemetry_and_peers_problems_are_warnings() {
    let text = format!(
        "{BASE}observability:\n  metrics:\n    prom: {{ adapter: prometheus }}\n\
         services:\n  api: {{ group: apps, observability: {{ metrics: vm, queries: {{ x: '{{{{nombre}}}}' }} }} }}\n\
         peers:\n  far: {{ url: http://x, site: mars }}\n"
    );
    let loaded = load_text(&[("s.yaml", &text)]).unwrap();
    let w: Vec<String> = loaded.warnings.iter().map(ToString::to_string).collect();
    assert!(
        w.iter().any(|m| m.contains("unknown metrics source `vm`")),
        "{w:?}"
    );
    assert!(w.iter().any(|m| m.contains("{{nombre}}")), "{w:?}");
    assert!(w.iter().any(|m| m.contains("peers.far")), "{w:?}");
    assert!(loaded.scenario.peers.is_empty());
}

#[test]
fn unknown_adapters_are_fatal_only_for_platforms() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "s.yaml",
        &format!("{BASE}observability:\n  logs:\n    l: {{ adapter: graylog }}\n"),
    );
    let opts = Options {
        platform_adapters: Some(vec!["kubernetes".into()]),
        telemetry_adapters: Some(vec!["loki".into()]),
        ..Options::default()
    };
    let f = load_with(&dir.path().join("s.yaml"), &opts, &env).unwrap_err();
    assert!(
        f.errors
            .iter()
            .any(|p| p.path == "platforms.docker.adapter")
    );
    assert!(f.warnings.iter().any(|p| p.message.contains("graylog")));
}

#[test]
fn defaults_go_under_each_service_and_workload_templates_fill() {
    let text = format!(
        "{BASE}defaults:\n  workload: \"demo-{{{{name}}}}\"\n  links: {{ logs: \"http://g/{{{{workload}}}}\" }}\n\
         services:\n  api: {{ group: apps }}\n  db: {{ group: data, workload: postgres }}\n"
    );
    let c = load_text(&[("s.yaml", &text)]).unwrap().scenario.catalog;
    let api = &c.services[&NodeId::new("cloud", "api")];
    assert_eq!(api.workload, "demo-api");
    assert_eq!(api.links["logs"], "http://g/demo-api");
    assert_eq!(
        c.services[&NodeId::new("cloud", "db")].links["logs"],
        "http://g/postgres"
    );
}

#[test]
fn a_bare_name_in_two_sites_needs_its_site() {
    let text = format!(
        "{BASE}services:\n  cloud/cache: {{}}\n  home/cache: {{}}\n  home/edge: {{ relations: [{{to: cache}}, {{to: cloud/cache}}] }}\n  api: {{ relations: [{{to: edge}}] }}\n"
    );
    let c = load_text(&[("s.yaml", &text)]).unwrap().scenario.catalog;
    let edge = &c.services[&NodeId::new("home", "edge")];
    assert_eq!(edge.relations[0].to, NodeId::new("home", "cache"));
    assert_eq!(edge.relations[1].to, NodeId::new("cloud", "cache"));
    assert_eq!(
        c.services[&NodeId::new("cloud", "api")].relations[0].to,
        NodeId::new("home", "edge")
    );
}

#[test]
fn durations() {
    assert_eq!(duration("15s"), Some(Duration::from_secs(15)));
    assert_eq!(duration("500ms"), Some(Duration::from_millis(500)));
    assert_eq!(duration("2m"), Some(Duration::from_secs(120)));
    assert_eq!(duration("3"), Some(Duration::from_secs(3)));
    assert_eq!(duration("2d"), None);
}

#[test]
fn vars_name_other_vars_in_any_order_and_cycles_fail() {
    let text = format!(
        "{BASE}vars:\n  url: \"https://svc.${{domain}}\"\n  domain: \"${{zone:example.com}}\"\npeers:\n  home: {{ url: \"${{url}}\", site: home }}\n"
    );
    let loaded = load_text(&[("s.yaml", &text)]).unwrap();
    assert_eq!(loaded.scenario.peers["home"].url, "https://svc.example.com");
    let cyc = format!("{BASE}vars:\n  a: \"${{b}}\"\n  b: \"${{a}}\"\n");
    let e = errors(load_text(&[("s.yaml", &cyc)]));
    assert!(e.iter().any(|m| m.contains("cycle")), "{e:?}");
}

#[test]
fn the_roles_of_a_credential_are_of_the_views() {
    let of = |auth: &str| {
        let text = format!(
            "version: 1\ninstance: {{ name: t, site: main }}\ndomain: {{ services: [web, db] }}\n\
             infrastructure: {{ views: {{ shop: {{ roles: [{{ name: dev, services: [web] }}] }} }} }}\n\
             auth: {{ credentials: {{ c: {auth} }} }}\n"
        );
        load_text(&[("s.yaml", &text)])
    };
    let good = of("{ adapter: token, token: x, grant: [read], roles: [shop.dev] }").unwrap();
    assert!(good.warnings.iter().all(|w| !w.path.contains("auth")));
    for wrong in ["[shop.nope]", "[dev]", "[]", "shop.dev", "[1]"] {
        let e = errors(of(&format!(
            "{{ adapter: token, token: x, roles: {wrong} }}"
        )));
        assert!(
            e.iter().any(|m| m.contains("auth.credentials.c.roles")),
            "{wrong}: {e:?}"
        );
    }
    let rules = |base: &str| {
        of(&format!(
            "{{ adapter: jwt, jwks: http://x, {base}permissions: [{{ when: {{ g: d }}, grant: [read], roles: [shop.dev] }}] }}"
        ))
    };
    // whoever matches no rule would see everything
    let warned = |l: &Loaded| l.warnings.iter().any(|w| w.path.ends_with("c.roles"));
    assert!(warned(&rules("grant: [read], ").unwrap()));
    assert!(!warned(&rules("").unwrap()));
}
