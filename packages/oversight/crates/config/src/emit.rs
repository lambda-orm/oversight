//! Values as YAML, readable by hand.
use serde_json::{Map, Value};

/// A map as YAML, a key by line.
pub fn emit_yaml(map: &Map<String, Value>) -> String {
    let mut out = String::new();
    emit_map(map, 0, 0, &mut out);
    out
}

/// `lines`: from which depth a map goes on one line.
pub fn emit_map(map: &Map<String, Value>, depth: usize, lines: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    for (k, v) in map {
        out.push_str(&indent);
        out.push_str(&scalar_text(k));
        out.push(':');
        match v {
            Value::Object(m) if m.is_empty() => out.push_str(" {}\n"),
            // a view and its sections as blocks; what's inside them (a link's bends) on one line
            Value::Object(m) if depth >= lines && m.values().all(is_flat) => {
                out.push(' ');
                out.push_str(&flow(v));
                out.push('\n');
            }
            Value::Object(m) => {
                out.push('\n');
                emit_map(m, depth + 1, lines, out);
            }
            _ => {
                out.push(' ');
                out.push_str(&flow(v));
                out.push('\n');
            }
        }
    }
}

fn is_flat(v: &Value) -> bool {
    match v {
        Value::Object(_) => false,
        Value::Array(a) => a.iter().all(|x| !x.is_object()),
        _ => true,
    }
}

pub(crate) fn flow(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => scalar_text(s),
        Value::Array(a) => format!("[{}]", a.iter().map(flow).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => {
            if m.is_empty() {
                return "{}".into();
            }
            let items: Vec<String> = m
                .iter()
                .map(|(k, v)| format!("{}: {}", scalar_text(k), flow(v)))
                .collect();
            format!("{{ {} }}", items.join(", "))
        }
    }
}

/// Whether YAML may read a text as a number: `1e3`, `0x1f`, `1_000`…
fn number(s: &str) -> bool {
    let radix = ["0x", "0o", "0b"].iter().any(|r| s.starts_with(r));
    radix || s.replace('_', "").parse::<f64>().is_ok()
}

/// A text as a plain YAML scalar when it can be one (it reads back as the same text), else quoted.
pub(crate) fn scalar_text(s: &str) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '>' | '@'))
        && !s.starts_with(['-', '.', '>', '@'])
        && !number(s)
        && !matches!(
            s.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n" | "~"
        );
    if plain {
        s.to_owned()
    } else {
        Value::String(s.to_owned()).to_string()
    }
}
