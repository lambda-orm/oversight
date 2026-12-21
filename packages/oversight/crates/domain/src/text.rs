//! A text for people: plain, or one per language (`{ en: …, es: … }`).
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Text {
    Plain(String),
    ByLanguage(BTreeMap<String, String>),
}

impl Default for Text {
    fn default() -> Self {
        Text::Plain(String::new())
    }
}

impl Text {
    /// In the language asked, else English, else any; a plain text as it is.
    pub fn get(&self, lang: &str) -> &str {
        match self {
            Text::Plain(t) => t,
            Text::ByLanguage(m) => m
                .get(lang)
                .or_else(|| m.get("en"))
                .or_else(|| m.values().next())
                .map_or("", String::as_str),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.get("en").is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_language() {
        let t = Text::ByLanguage(BTreeMap::from([
            ("en".into(), "Edge".into()),
            ("es".into(), "Borde".into()),
        ]));
        assert_eq!(t.get("es"), "Borde");
        assert_eq!(t.get("pt"), "Edge");
        assert_eq!(Text::Plain("x".into()).get("es"), "x");
    }
}
