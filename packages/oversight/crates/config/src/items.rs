//! The things of a definition, one by one, in the document of one file: which ones it has, what is written of one, and the same
//! document with one changed. A thing is in a section (`services`, `sources`…) by its name, whether the section is a list or a map.
use serde_json::{Map, Value, json};

use crate::SIGNALS;
use crate::definition::{DEFAULT, side};

/// The sections with names, each in `domain` or in `infrastructure`.
pub const SECTIONS: [(&str, &str); 12] = [
    ("domain", "services"),
    ("domain", "volumes"),
    ("domain", "nodes"),
    ("domain", "layers"),
    ("domain", "sites"),
    ("infrastructure", "sources"),
    ("infrastructure", "stages"),
    ("infrastructure", "observability"),
    ("infrastructure", "mappings"),
    ("infrastructure", "networks"),
    ("infrastructure", "volumeMappings"),
    ("infrastructure", "views"),
];
/// The ones that are one thing, named as they are.
pub const WHOLE: [(&str, &str); 4] = [
    ("domain", "order"),
    ("domain", "defaults"),
    ("infrastructure", "placement"),
    ("", "vars"),
];

fn group(section: &str) -> Option<&'static str> {
    let mut all = SECTIONS.iter().chain(&WHOLE);
    all.find(|(_, s)| *s == section).map(|(g, _)| *g)
}

/// Whether there is such a section, and `name` may be in it.
pub fn valid(section: &str, name: &str) -> Result<(), String> {
    let of = group(section).ok_or_else(|| format!("no section `{section}`"))?;
    let word = |s: &str| crate::valid_view_name(s);
    let good = if WHOLE.contains(&(of, section)) {
        name == section
    } else {
        match section {
            "services" | "nodes" => oversight_domain::NodeId::valid_part(name),
            "observability" => {
                let (set, signal) = signal(name);
                word(set) && SIGNALS.contains(&signal)
            }
            _ => word(name),
        }
    };
    if good {
        Ok(())
    } else {
        Err(format!("`{name}` isn't a name of `{section}`"))
    }
}

/// `victoria/logs`: a signal of a set; alone, of the one there is without a name.
fn signal(name: &str) -> (&str, &str) {
    name.split_once('/').unwrap_or((DEFAULT, name))
}

fn is_whole(section: &str) -> bool {
    WHOLE.iter().any(|(_, s)| *s == section)
}

/// Where a section is in the document: a file of an older form has it out of its side, or of its group; what is new goes as the
/// rest of the file does.
fn path(doc: &Value, section: &str) -> Option<Vec<&'static str>> {
    let (group, section) = *SECTIONS.iter().chain(&WHOLE).find(|(_, s)| *s == section)?;
    let whole = doc.get(group).filter(|g| !g.is_null());
    let grouped = whole.and_then(|g| g.get(section));
    if group == "infrastructure" && grouped.is_none() {
        let side = side(section);
        let sided = whole.and_then(|g| g.get(side)).and_then(|s| s.get(section));
        let older = whole.is_some_and(|g| g.get("in").or_else(|| g.get("out")).is_none());
        if sided.is_some() || (!older && doc.get(section).is_none()) {
            return Some(vec![group, side, section]);
        }
    }
    Some(
        if group.is_empty() || (grouped.is_none() && doc.get(section).is_some()) {
            vec![section]
        } else {
            vec![group, section]
        },
    )
}

fn at<'a>(doc: &'a Value, section: &str) -> Option<&'a Value> {
    let mut v = doc;
    for key in path(doc, section)? {
        v = v.get(key)?;
    }
    Some(v)
}

fn name_of(item: &Value) -> Option<&str> {
    item.as_str().or_else(|| item.get("name")?.as_str())
}

/// Without its name.
fn body(item: &Value) -> Value {
    match item {
        Value::Object(m) => {
            let rest = m.iter().filter(|(k, _)| *k != "name");
            Value::Object(rest.map(|(k, v)| (k.clone(), v.clone())).collect())
        }
        _ => json!({}),
    }
}

/// The things of a list or of a map, by name.
fn each(section: &Value) -> Vec<(String, Value)> {
    match section {
        Value::Array(all) => all
            .iter()
            .filter_map(|x| Some((name_of(x)?.to_owned(), body(x))))
            .collect(),
        Value::Object(m) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => vec![],
    }
}

/// The signals, straight in `observability`: there is one set, without a name.
fn is_one_set(section: &Value) -> bool {
    section
        .as_object()
        .is_some_and(|m| m.keys().any(|k| SIGNALS.contains(&k.as_str())))
}

/// The things a file has of a section: their names, and what is written of each one.
pub fn items(doc: &Value, section: &str) -> Vec<(String, Value)> {
    let Some(found) = at(doc, section).filter(|v| !v.is_null()) else {
        return vec![];
    };
    if is_whole(section) {
        return vec![(section.to_owned(), found.clone())];
    }
    if section != "observability" {
        return each(found);
    }
    let sets = if is_one_set(found) {
        vec![(DEFAULT.to_owned(), found.clone())]
    } else {
        each(found)
    };
    let mut out = vec![];
    for (set, signals) in sets {
        for (signal, v) in each(&signals) {
            let name = if set == DEFAULT {
                signal
            } else {
                format!("{set}/{signal}")
            };
            out.push((name, v));
        }
    }
    out
}

pub fn item(doc: &Value, section: &str, name: &str) -> Option<Value> {
    let mut all = items(doc, section).into_iter();
    all.find(|(n, _)| n == name).map(|(_, v)| v)
}

/// Writes a thing in its section, that starts if it isn't there; `None` takes it out.
pub fn set(doc: &mut Value, section: &str, name: &str, new: Option<Value>) -> Result<(), String> {
    valid(section, name)?;
    let path = path(doc, section).ok_or("no such section")?;
    let mut v = doc;
    for (i, key) in path.iter().enumerate() {
        if v.is_null() {
            *v = json!({});
        }
        let map = v
            .as_object_mut()
            .ok_or_else(|| format!("`{key}` isn't in a map"))?;
        if new.is_none() && i + 1 == path.len() && is_whole(section) {
            map.shift_remove(*key);
            return Ok(());
        }
        v = map.entry(*key).or_insert(Value::Null);
    }
    if is_whole(section) {
        *v = new.unwrap_or_default();
        return Ok(());
    }
    if section != "observability" {
        // what a volume is may be only a text: it is read as a map
        return named(v, name, new, section == "volumeMappings");
    }
    let (set, signal) = signal(name);
    if v.is_null() && set == DEFAULT {
        *v = json!({});
    } else if is_one_set(v) && set != DEFAULT {
        *v = json!({ DEFAULT: v.take() });
    }
    if set == DEFAULT && (is_one_set(v) || v.as_object().is_some_and(Map::is_empty)) {
        return named(v, signal, new, true);
    }
    let mut signals = each(v)
        .into_iter()
        .find(|(n, _)| n == set)
        .map_or_else(|| json!({}), |(_, s)| s);
    named(&mut signals, signal, new, true)?;
    let left = signals.as_object().is_some_and(|m| !m.is_empty());
    named(v, set, left.then_some(signals), false)
}

fn named(section: &mut Value, name: &str, new: Option<Value>, map: bool) -> Result<(), String> {
    if section.is_null() {
        *section = if map { json!({}) } else { json!([]) };
    }
    match section {
        Value::Object(m) => {
            match new {
                Some(new) => drop(m.insert(name.to_owned(), new)),
                None => drop(m.shift_remove(name)),
            }
            Ok(())
        }
        Value::Array(all) => {
            let i = all.iter().position(|x| name_of(x) == Some(name));
            let Some(new) = new else {
                if let Some(i) = i {
                    all.remove(i);
                }
                return Ok(());
            };
            let Value::Object(new) = new else {
                return Err("a map".into());
            };
            let mut whole = Map::from_iter([("name".to_owned(), json!(name))]);
            whole.extend(new);
            match i {
                Some(i) if whole.len() == 1 && all[i].is_string() => {}
                Some(i) => all[i] = Value::Object(whole),
                None => all.push(Value::Object(whole)),
            }
            Ok(())
        }
        _ => Err("neither a list nor a map".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(doc: &mut Value, section: &str, name: &str, v: Value) {
        set(doc, section, name, Some(v)).unwrap();
        assert!(
            item(doc, section, name).is_some(),
            "{section}/{name}: {doc}"
        );
    }

    fn names(doc: &Value, section: &str) -> Vec<String> {
        items(doc, section).into_iter().map(|(n, _)| n).collect()
    }

    #[test]
    fn a_list_and_a_map_are_the_same() {
        for services in [
            json!(["web", { "name": "db", "group": "data" }]),
            json!({ "web": {}, "db": { "group": "data" } }),
        ] {
            let mut doc = json!({ "domain": { "services": services } });
            assert_eq!(names(&doc, "services"), ["web", "db"]);
            assert_eq!(
                item(&doc, "services", "db"),
                Some(json!({ "group": "data" }))
            );
            let before = doc.clone();
            put(&mut doc, "services", "web", json!({}));
            assert_eq!(doc, before);
            put(&mut doc, "services", "web", json!({ "group": "front" }));
            put(&mut doc, "services", "new", json!({}));
            set(&mut doc, "services", "db", None).unwrap();
            assert_eq!(names(&doc, "services"), ["web", "new"]);
            assert_eq!(
                item(&doc, "services", "web"),
                Some(json!({ "group": "front" }))
            );
        }
    }

    #[test]
    fn a_section_starts_and_the_older_form_stays() {
        let mut doc = Value::Null;
        put(
            &mut doc,
            "networks",
            "back",
            json!({ "network": "shop_back" }),
        );
        put(&mut doc, "volumeMappings", "data", json!("shop_data"));
        put(&mut doc, "order", "order", json!({ "start": ["back"] }));
        put(&mut doc, "vars", "vars", json!({ "a": "b" }));
        assert_eq!(
            doc,
            json!({
                "infrastructure": { "out": {
                    "networks": [{ "name": "back", "network": "shop_back" }],
                    "volumeMappings": { "data": "shop_data" },
                } },
                "domain": { "order": { "start": ["back"] } },
                "vars": { "a": "b" },
            })
        );
        set(&mut doc, "order", "order", None).unwrap();
        assert_eq!(item(&doc, "order", "order"), None);
        let mut older = json!({ "services": { "web": {} } });
        put(&mut older, "services", "db", json!({}));
        assert_eq!(older, json!({ "services": { "web": {}, "db": {} } }));
        // each side has its own; a file that has none stays without them
        put(&mut doc, "views", "all", json!({}));
        assert_eq!(
            doc["infrastructure"]["in"],
            json!({ "views": [{ "name": "all" }] })
        );
        let mut before = json!({ "infrastructure": { "sources": [] } });
        put(&mut before, "views", "all", json!({}));
        put(&mut before, "sources", "here", json!({}));
        assert_eq!(
            before,
            json!({ "infrastructure": { "sources": [{ "name": "here" }], "views": [{ "name": "all" }] } })
        );
    }

    #[test]
    fn the_signals_with_one_set_and_with_several() {
        let mut doc = Value::Null;
        put(
            &mut doc,
            "observability",
            "logs",
            json!({ "adapter": "loki" }),
        );
        put(
            &mut doc,
            "observability",
            "metrics",
            json!({ "adapter": "prometheus" }),
        );
        assert_eq!(names(&doc, "observability"), ["logs", "metrics"]);
        assert_eq!(
            doc["infrastructure"]["out"]["observability"]["logs"]["adapter"],
            "loki"
        );
        // another set: the first one has a name now
        put(
            &mut doc,
            "observability",
            "victoria/logs",
            json!({ "adapter": "victorialogs" }),
        );
        assert_eq!(
            names(&doc, "observability"),
            ["logs", "metrics", "victoria/logs"]
        );
        set(&mut doc, "observability", "victoria/logs", None).unwrap();
        assert_eq!(names(&doc, "observability"), ["logs", "metrics"]);
        let mut list =
            json!({ "infrastructure": { "observability": [{ "name": "a", "logs": {} }] } });
        put(&mut list, "observability", "a/traces", json!({}));
        assert_eq!(names(&list, "observability"), ["a/logs", "a/traces"]);
    }

    #[test]
    fn what_has_no_place() {
        for (section, name) in [
            ("platforms", "x"),
            ("services", "a b"),
            ("services", "Web"),
            ("observability", "smoke"),
            ("order", "x"),
            ("views", "../x"),
        ] {
            assert!(
                set(&mut json!({}), section, name, Some(json!({}))).is_err(),
                "{section}/{name}"
            );
        }
        assert!(set(&mut json!({}), "services", "web", Some(json!("x"))).is_err());
    }
}
