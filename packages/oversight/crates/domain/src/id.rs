//! A node's canonical id: `<site>/<name>` (§6.2). With one site the bare name
//! is accepted and qualified when the scenario is loaded.
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId {
    pub site: String,
    pub name: String,
}

impl NodeId {
    pub fn new(site: &str, name: &str) -> Self {
        Self {
            site: site.to_owned(),
            name: name.to_owned(),
        }
    }

    /// `site/name`, or a bare `name` (no site yet).
    pub fn split(text: &str) -> (Option<&str>, &str) {
        match text.split_once('/') {
            Some((site, name)) => (Some(site), name),
            None => (None, text),
        }
    }

    /// A valid part: lower-case letters, digits and `-`, not empty.
    pub fn valid_part(part: &str) -> bool {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.site, self.name)
    }
}

impl Serialize for NodeId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for NodeId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        match NodeId::split(&text) {
            (Some(site), name) if NodeId::valid_part(site) && NodeId::valid_part(name) => {
                Ok(NodeId::new(site, name))
            }
            _ => Err(serde::de::Error::custom(format!(
                "`{text}` isn't a node id (site/name)"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_prints() {
        assert_eq!(NodeId::split("cloud/catalog"), (Some("cloud"), "catalog"));
        assert_eq!(NodeId::split("catalog"), (None, "catalog"));
        assert_eq!(NodeId::new("home", "edge").to_string(), "home/edge");
        assert!(!NodeId::valid_part("Edge"));
        assert!(!NodeId::valid_part(""));
    }
}
