//! Any other tool, by the template of its addresses: `metrics`, `logs` and `traces`, the ones of a service, and `trace`, the one of a
//! trace. In them, `{{service.name}}` and any other attribute of the service, `{{range}}` (`1h`), `{{seconds}}` and `{{traceId}}`, each
//! written as an address needs it. One with something else in `{{}}` has no link.
use std::collections::BTreeMap;

use oversight_application::{LinkQuery, Store};

use crate::text::{encoded, range};
use crate::{Block, Tool, web_address};

struct Web(BTreeMap<&'static str, String>);

pub fn build(b: &Block) -> Result<Box<dyn Tool>, String> {
    let mut templates = BTreeMap::new();
    for key in ["metrics", "logs", "traces", "trace"] {
        if let Some(template) = b.text(key) {
            if !web_address(template) {
                return Err(format!("{key} `{template}`: http://host:port/…"));
            }
            templates.insert(key, template.to_owned());
        }
    }
    if templates.is_empty() {
        return Err("metrics, logs, traces or trace: the template of an address".into());
    }
    Ok(Box::new(Web(templates)))
}

fn filled(template: &str, value: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut parts = template.split("{{");
    let mut out = parts.next()?.to_owned();
    for part in parts {
        let (name, rest) = part.split_once("}}")?;
        out.push_str(&encoded(&value(name.trim())?));
        out.push_str(rest);
    }
    Some(out)
}

impl Tool for Web {
    fn service(&self, q: &LinkQuery) -> Option<String> {
        filled(self.0.get(q.signal.name())?, |name| match name {
            "range" => Some(range(q.since_secs)),
            "seconds" => Some(q.since_secs.to_string()),
            attribute => q.selector.attributes.get(attribute).cloned(),
        })
    }

    fn trace(&self, _: &Store, id: &str) -> Option<String> {
        filled(self.0.get("trace")?, |name| {
            (name == "traceId").then(|| id.to_owned())
        })
    }
}
