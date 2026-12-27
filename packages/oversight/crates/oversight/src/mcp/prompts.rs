//! The prompts: each one a Markdown file (`mcp/<server>/<name>.md`) with a YAML header (title, description, arguments,
//! the tools it can't do without) and a body that is a template, as those of the data-gateway:
//!
//! - `{{argument}}`: its value, or its `default`
//! - `{{#argument}}…{{/argument}}`, `{{^argument}}…{{/argument}}`: only with a value, only without one
//! - `{{services}}`: the ids of the services; `{{>guide}}`: the guide
//!
//! What an argument brings is text, never a template.
use std::collections::BTreeMap;

use oversight_application::Caller;
use serde_json::{Value, json};

use super::{Server, Tool};

/// How many ids of services a prompt gives.
const MAX_SERVICES: usize = 200;

pub struct Prompt {
    pub name: &'static str,
    header: Value,
    pub body: &'static str,
}

struct Argument<'a> {
    name: &'a str,
    description: &'a str,
    required: bool,
    default: &'a str,
}

fn field<'a>(v: &'a Value, name: &str) -> &'a str {
    v.get(name).and_then(Value::as_str).unwrap_or_default()
}

impl Prompt {
    /// A file that isn't right is left out: the tests read every one.
    pub fn all(files: &[(&'static str, &'static str)]) -> Vec<Self> {
        files
            .iter()
            .filter_map(|(name, text)| {
                let (header, body) = text.strip_prefix("---\n")?.split_once("\n---\n")?;
                let header = oversight_config::parse_yaml(header).ok()?;
                (!field(&header, "title").is_empty() && !field(&header, "description").is_empty())
                    .then_some(Self { name, header, body })
            })
            .collect()
    }

    fn arguments(&self) -> Vec<Argument<'_>> {
        let list = self.header.get("arguments").and_then(Value::as_array);
        list.into_iter()
            .flatten()
            .map(|a| Argument {
                name: field(a, "name"),
                description: field(a, "description"),
                required: a.get("required").and_then(Value::as_bool) == Some(true),
                default: field(a, "default"),
            })
            .collect()
    }

    /// The tools it can't do without and this caller doesn't have.
    pub fn lacking(&self, tools: &[Tool]) -> Vec<&str> {
        let list = self.header.get("tools").and_then(Value::as_array);
        list.into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|n| !tools.iter().any(|t| t.name == *n))
            .collect()
    }

    pub fn described(&self) -> Value {
        let arguments: Vec<Value> = self
            .arguments()
            .iter()
            .map(
                |a| json!({ "name": a.name, "description": a.description, "required": a.required }),
            )
            .collect();
        json!({
            "name": self.name,
            "title": field(&self.header, "title"),
            "description": field(&self.header, "description"),
            "arguments": arguments
        })
    }

    #[cfg(test)]
    pub fn sample(&self) -> Value {
        let mut out = json!({});
        for a in self.arguments() {
            out[a.name] = json!("{{x}}".replace(['{', '}'], ""));
        }
        out
    }
}

/// `prompts/get`: its message, or why there is none.
pub fn get(
    server: &dyn Server,
    tools: &[Tool],
    caller: &Caller,
    name: &str,
    given: &Value,
) -> Result<Value, String> {
    let all = Prompt::all(server.prompts());
    let prompt = all
        .iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("no prompt `{name}`"))?;
    let lacking = prompt.lacking(tools);
    if !lacking.is_empty() {
        return Err(format!(
            "the prompt `{name}` needs tools this credential doesn't have here: {}",
            lacking.join(", ")
        ));
    }
    let mut values = BTreeMap::new();
    for a in prompt.arguments() {
        let value = given
            .get(a.name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(a.default);
        if value.is_empty() && a.required {
            return Err(format!("the prompt `{name}` needs `{}`", a.name));
        }
        values.insert(a.name, value.to_owned());
    }
    values.insert("services", services(&super::seen(server, caller)));
    values.insert(">guide", server.guide().trim().to_owned());
    let text = render(prompt.body, &values)?;
    Ok(json!({
        "description": field(&prompt.header, "title"),
        "messages": [{ "role": "user", "content": { "type": "text", "text": text.trim() } }]
    }))
}

fn services(ids: &[String]) -> String {
    let shown: Vec<String> = ids
        .iter()
        .take(MAX_SERVICES)
        .map(|s| format!("`{s}`"))
        .collect();
    let rest = match ids.len().saturating_sub(MAX_SERVICES) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!("The services ({}): {}{rest}.", ids.len(), shown.join(", "))
}

/// The template with its values, read once.
fn render(template: &str, values: &BTreeMap<&str, String>) -> Result<String, String> {
    let value = |name: &str| {
        values
            .get(name)
            .ok_or_else(|| format!("`{name}` isn't an argument"))
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let (tag, after) = after.split_once("}}").ok_or("a {{ with no }}")?;
        rest = after;
        let Some(name) = tag.strip_prefix(['#', '^']) else {
            out.push_str(value(tag)?);
            continue;
        };
        let (inside, after) = rest
            .split_once(&format!("{{{{/{name}}}}}"))
            .ok_or_else(|| format!("`{tag}` isn't closed"))?;
        // a tag alone in its line leaves no empty line
        rest = after.strip_prefix('\n').unwrap_or(after);
        if value(name)?.is_empty() == tag.starts_with('^') {
            out.push_str(&render(
                inside.strip_prefix('\n').unwrap_or(inside),
                values,
            )?);
        }
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_never_a_template() {
        let values = BTreeMap::from([("a", "{{b}}".to_owned()), ("b", String::new())]);
        let text = render(
            "<{{a}}>{{#a}} yes{{/a}}{{^a}} no{{/a}}{{#b}} b{{/b}}",
            &values,
        );
        assert_eq!(text.as_deref(), Ok("<{{b}}> yes"));
        assert!(render("{{c}}", &values).is_err());
        assert!(render("{{#a}}", &values).is_err());
    }
}
