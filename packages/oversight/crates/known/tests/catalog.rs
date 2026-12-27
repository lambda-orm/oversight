//! What the catalogue says holds, and a scenario made of all of it loads.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests

use std::collections::BTreeSet;

use oversight_application::{AppError, Caller, Known, KnownFilter, KnownServices};
use oversight_domain::{NodeId, Text};
use oversight_known::Embedded;
use serde_json::json;

fn known() -> Known {
    Known::new(Box::new(Embedded::open().unwrap()))
}

fn reader() -> Caller {
    Caller::remote(&["read"])
}

fn both(text: &Text) -> bool {
    matches!(text, Text::ByLanguage(t) if ["en", "es"].iter().all(|l| t.get(*l).is_some_and(|t| !t.is_empty())))
}

#[test]
fn every_service_is_whole() {
    let all = Embedded::open().unwrap();
    let mut names = BTreeSet::new();
    assert!(all.categories().iter().all(|c| both(&c.title)));
    for s in all.services() {
        let name = &s.name;
        assert!(names.insert(name), "{name}: twice");
        assert!(NodeId::valid_part(name), "{name}: isn't a name");
        assert!(both(&s.description), "{name}: description in en and es");
        assert!(!s.license.name.is_empty(), "{name}: no licence");
        assert!(!s.ports.is_empty() && !s.protocols.is_empty(), "{name}");
        assert!(
            s.site_url.is_some() || s.repository_url.is_some(),
            "{name}: nowhere to read about it"
        );
        for url in s.site_url.iter().chain(&s.repository_url) {
            assert!(url.starts_with("https://"), "{name}: {url}");
        }
        if let Some(h) = &s.health {
            assert!(s.ports.contains_key(&h.port), "{name}: health on no port");
            assert!(h.path.starts_with('/'), "{name}: {}", h.path);
        }
        assert!(s.data.as_ref().is_none_or(|d| d.starts_with('/')), "{name}");
        // it is shown as an image, but it has nothing that runs either
        if let Some(icon) = &s.icon {
            assert!(icon.contains("<svg") && !icon.contains("<script"), "{name}");
        }
    }
    assert!(all.services().iter().filter(|s| s.icon.is_some()).count() > 120);
}

#[test]
fn a_scenario_made_of_all_of_them_loads() {
    let (known, caller) = (known(), reader());
    let services: Vec<_> = Embedded::open()
        .unwrap()
        .services()
        .iter()
        .map(|s| known.get(&s.name, None, &caller).unwrap()["definition"].clone())
        .collect();
    let count = services.len();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("oversight.yaml");
    let scenario = json!({
        "version": 1,
        "instance": { "name": "test", "site": "lab" },
        "domain": { "services": services },
        "infrastructure": { "sources": [{ "name": "local", "adapter": "fake" }] },
    });
    std::fs::write(&file, scenario.to_string()).unwrap();
    let loaded = match oversight_config::load(&file, &oversight_config::Options::default()) {
        Ok(l) => l,
        Err(f) => panic!(
            "{:?}",
            f.errors.iter().map(ToString::to_string).collect::<Vec<_>>()
        ),
    };
    assert_eq!(loaded.scenario.catalog.supervised().count(), count);
}

#[test]
fn a_page_is_filtered_and_cut() {
    let (known, caller) = (known(), reader());
    let list = |f: KnownFilter| known.list(&f, &caller);
    let all = list(KnownFilter {
        limit: Some(20),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(all.services.len(), 20);
    assert!(all.total > 100);
    let next = KnownFilter {
        offset: 20,
        limit: Some(20),
        ..Default::default()
    };
    assert_ne!(list(next).unwrap().services[0].name, all.services[0].name);
    let past = KnownFilter {
        offset: 9999,
        ..Default::default()
    };
    assert!(list(past).unwrap().services.is_empty());

    let of = |text: &str, category: Option<&str>| {
        let filter = KnownFilter {
            text: Some(text.into()),
            category: category.map(str::to_owned),
            ..Default::default()
        };
        let page = list(filter).unwrap();
        page.services
            .into_iter()
            .map(|s| s.name)
            .collect::<Vec<_>>()
    };
    assert!(of("PostgreSQL", None).contains(&"pgbouncer".to_owned()));
    assert_eq!(of("caché http", None), ["varnish"], "in Spanish too");
    assert_eq!(of("redis", Some("databases")), Vec::<String>::new());
    let none = KnownFilter {
        category: Some("nope".into()),
        ..Default::default()
    };
    assert!(matches!(list(none), Err(AppError::NotFound(_))));
}

#[test]
fn a_service_starts_from_a_known_one() {
    let known = known();
    let got = known.get("minio", Some("files"), &reader()).unwrap();
    let written = &got["definition"];
    assert_eq!(written["name"], "files");
    assert_eq!(
        written["health"],
        json!({ "path": "/minio/health/live", "port": 9000 })
    );
    assert_eq!(written["endpoints"][1]["url"], "http://files:9001");
    assert_eq!(got["service"]["data"], "/data");
    let mosquitto = known.get("mosquitto", None, &reader()).unwrap();
    assert_eq!(
        mosquitto["definition"]["endpoints"],
        json!([{ "name": "websocket", "url": "ws://mosquitto:9001", "protocol": "websocket" }])
    );
    let postgres = known.get("postgres", None, &reader()).unwrap();
    assert!(postgres["definition"].get("endpoints").is_none());
    let err = |name, called| known.get(name, called, &reader()).unwrap_err();
    assert!(matches!(err("nope", None), AppError::NotFound(_)));
    assert!(matches!(err("redis", Some("a b")), AppError::Invalid(_)));
    let nobody = Caller::remote(&[]);
    assert!(matches!(
        known.get("redis", None, &nobody),
        Err(AppError::Forbidden(_))
    ));
}
