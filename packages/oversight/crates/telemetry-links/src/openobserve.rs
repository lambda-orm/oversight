//! OpenObserve: its pages of logs and of traces, over the stream of the store. `organization` (default `default`).
use oversight_application::{LinkQuery, Signal, Store};

use crate::text::{conditions, encoded, range, sql, underscored};
use crate::{Block, Tool};

struct OpenObserve {
    url: String,
    organization: String,
}

pub fn build(b: &Block) -> Result<Box<dyn Tool>, String> {
    Ok(Box::new(OpenObserve {
        url: b.url()?,
        organization: b.text("organization").unwrap_or("default").to_owned(),
    }))
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(text: &str) -> String {
    let mut out = String::new();
    for some in text.as_bytes().chunks(3) {
        let at = |i: usize| u32::from(some.get(i).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            if i > some.len() {
                out.push('=');
            } else {
                let digit = (bits >> (18 - 6 * i)) & 63;
                out.push(char::from(DIGITS[digit as usize]));
            }
        }
    }
    out
}

impl OpenObserve {
    fn open(&self, page: &str, store: &Store, condition: &str, since: &str) -> String {
        format!(
            "{}/web/{page}?org_identifier={}&stream_type={page}&stream={}&period={since}&sql_mode=false&query={}",
            self.url,
            encoded(&self.organization),
            encoded(store.table.as_deref().unwrap_or("default")),
            encoded(&base64(condition))
        )
    }
}

impl Tool for OpenObserve {
    fn service(&self, q: &LinkQuery) -> Option<String> {
        if q.store.adapter != "openobserve" || q.signal == Signal::Metrics {
            return None;
        }
        // the resource of a span has `service_` before, but for the service itself
        let named = |a: &str| match q.signal {
            Signal::Traces if a != "service.name" => format!("service_{}", underscored(a)),
            _ => underscored(a),
        };
        let found = conditions(q.store, q.selector, named, |k, v| format!("{k}={}", sql(v)));
        let since = range(q.since_secs);
        Some(self.open(q.signal.name(), q.store, &found.join(" and "), &since))
    }

    /// Its page of a trace needs to know when it was: the search finds it without.
    fn trace(&self, store: &Store, id: &str) -> Option<String> {
        let condition = format!("trace_id={}", sql(id));
        (store.adapter == "openobserve").then(|| self.open("traces", store, &condition, "7d"))
    }
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn as_the_page_reads_it() {
        assert_eq!(
            ["", "a", "ab", "abc", "ñ'"].map(base64),
            ["", "YQ==", "YWI=", "YWJj", "w7En"]
        );
    }
}
