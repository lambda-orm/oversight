//! What every address is written with: its texts, its ranges, and a service in the language of each store.
use std::fmt::Write as _;

use oversight_application::{Selector, Store};

/// A text inside of an address.
pub fn encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// `"a \"text\""`: as PromQL, LogQL, LogsQL, TraceQL and KQL take it.
pub fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `'it''s'`: as SQL takes it.
pub fn sql(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// `15m`, `6h`, `7d`.
pub fn range(secs: u64) -> String {
    match secs {
        s if s >= 86_400 && s.is_multiple_of(86_400) => format!("{}d", s / 86_400),
        s if s.is_multiple_of(3600) => format!("{}h", s / 3600),
        s => format!("{}m", s.div_ceil(60)),
    }
}

/// The least of the ranges a page offers that has all of this one.
pub fn offered<'a>(secs: u64, ranges: &[(u64, &'a str)]) -> &'a str {
    let enough = ranges.iter().find(|(s, _)| *s >= secs);
    enough.or(ranges.last()).map_or("", |(_, name)| name)
}

/// What an attribute is called in the store: as its `fields` say, and if they don't, as `named`.
pub fn field(store: &Store, attribute: &str, named: impl Fn(&str) -> String) -> String {
    let known = store.fields.get(attribute).cloned();
    known.unwrap_or_else(|| named(attribute))
}

/// The conditions a service is found by, one by attribute.
pub fn conditions(
    store: &Store,
    selector: &Selector,
    named: impl Fn(&str) -> String,
    write: impl Fn(&str, &str) -> String,
) -> Vec<String> {
    let all = selector.attributes.iter();
    all.map(|(k, v)| write(&field(store, k, &named), v))
        .collect()
}

pub fn underscored(attribute: &str) -> String {
    attribute.replace('.', "_")
}

/// `{service_name="orders"}`: PromQL and LogQL.
pub fn labels(store: &Store, selector: &Selector) -> String {
    let all = conditions(store, selector, underscored, |k, v| {
        format!("{k}={}", quoted(v))
    });
    format!("{{{}}}", all.join(","))
}

/// `"service.name":="orders"`: LogsQL.
pub fn logsql(store: &Store, selector: &Selector) -> String {
    conditions(store, selector, str::to_owned, |k, v| {
        format!("{}:={}", quoted(k), quoted(v))
    })
    .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_stays_a_text() {
        assert_eq!(encoded("a b/ñ\"&#"), "a%20b%2F%C3%B1%22%26%23");
        assert_eq!(quoted(r#"a"b\"#), r#""a\"b\\""#);
        assert_eq!(sql("it's"), "'it''s'");
    }

    #[test]
    fn a_range_as_the_pages_write_it() {
        let written: Vec<_> = [90, 900, 3600, 5400, 21_600, 86_400, 604_800]
            .map(range)
            .into();
        assert_eq!(written, ["2m", "15m", "1h", "90m", "6h", "1d", "7d"]);
        let ranges = [(300, "five"), (3600, "hour")];
        let least: Vec<_> = [60, 301, 9999].map(|s| offered(s, &ranges)).into();
        assert_eq!(least, ["five", "hour", "hour"]);
    }
}
