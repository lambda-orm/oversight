//! Fragments merged in order, the including file on top: maps key by key,
//! lists and scalars replaced (§4.2). Each leaf remembers the file it came from.
use std::collections::BTreeMap;

use serde_json::Value;

pub fn merge(
    base: &mut Value,
    top: Value,
    file: &str,
    origins: &mut BTreeMap<String, String>,
    path: &str,
) {
    match (base, top) {
        (Value::Object(b), Value::Object(t)) => {
            for (k, v) in t {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                match b.get_mut(&k) {
                    Some(slot) if slot.is_object() && v.is_object() => {
                        merge(slot, v, file, origins, &p)
                    }
                    _ => {
                        forget(origins, &p);
                        mark(&v, file, origins, &p);
                        b.insert(k, v);
                    }
                }
            }
        }
        (b, t) => {
            forget(origins, path);
            mark(&t, file, origins, path);
            *b = t;
        }
    }
}

fn forget(origins: &mut BTreeMap<String, String>, path: &str) {
    let prefix = format!("{path}.");
    origins.retain(|k, _| k != path && !k.starts_with(&prefix));
}

fn mark(v: &Value, file: &str, origins: &mut BTreeMap<String, String>, path: &str) {
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (k, v) in m {
                mark(v, file, origins, &format!("{path}.{k}"));
            }
        }
        _ => {
            origins.insert(path.to_owned(), file.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_merge_lists_replace_and_origins_follow() {
        let mut origins = BTreeMap::new();
        let mut base = Value::Object(Default::default());
        merge(
            &mut base,
            json!({"a": {"x": 1, "y": [1, 2]}, "b": 1}),
            "base.yaml",
            &mut origins,
            "",
        );
        merge(
            &mut base,
            json!({"a": {"y": [3]}, "c": 2}),
            "top.yaml",
            &mut origins,
            "",
        );
        assert_eq!(base, json!({"a": {"x": 1, "y": [3]}, "b": 1, "c": 2}));
        assert_eq!(origins["a.x"], "base.yaml");
        assert_eq!(origins["a.y"], "top.yaml");
        assert_eq!(origins["c"], "top.yaml");
    }
}
