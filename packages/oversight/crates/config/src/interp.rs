//! The two template syntaxes (§4.3): `${NAME}` / `${NAME:default}` resolved
//! when loading (a var, else the environment), and `{{name}}` resolved per
//! node when used — here only checked. Single braces are plain text, so
//! PromQL, LogQL, TraceQL or LogsQL are never taken for a template.

/// `${…}` in a text. `lookup` gives a var or an environment variable. `$${`
/// is a literal `${`.
pub fn expand(text: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        if let Some(t) = tail.strip_prefix("$${") {
            out.push_str("${");
            rest = t;
            continue;
        }
        let Some(body) = tail.strip_prefix("${") else {
            out.push('$');
            rest = &tail[1..];
            continue;
        };
        let end = closing(body).ok_or_else(|| format!("`${{` without its `}}` in `{text}`"))?;
        out.push_str(&resolve(&body[..end], lookup)?);
        rest = &body[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The index of the `}` that closes a `${`, counting nested ones.
fn closing(body: &str) -> Option<usize> {
    let bytes = body.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'$' if bytes.get(i + 1) == Some(&b'{') => {
                depth += 1;
                i += 2;
                continue;
            }
            b'}' if depth == 0 => return Some(i),
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    None
}

fn resolve(inner: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    let (name, default) = match inner.split_once(':') {
        Some((n, d)) => (n, Some(d)),
        None => (inner, None),
    };
    let name = name.trim();
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(format!("`${{{inner}}}` doesn't name a variable"));
    }
    match (lookup(name), default) {
        (Some(v), _) => Ok(v),
        (None, Some(d)) => expand(d, lookup),
        (None, None) => Err(format!(
            "`{name}` has no value and `${{{name}}}` no default"
        )),
    }
}

/// The `{{…}}` placeholders of a text, trimmed.
pub fn placeholders(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("{{") {
        let tail = &rest[at + 2..];
        let Some(end) = tail.find("}}") else { break };
        out.push(tail[..end].trim());
        rest = &tail[end + 2..];
    }
    out
}

/// The per-node placeholders (§4.3); `attributes.*` too, and `claims.*` only
/// where a credential is read (`auth`).
pub fn known_placeholder(name: &str, in_auth: bool) -> bool {
    matches!(
        name,
        "name" | "id" | "site" | "workload" | "service" | "matchers" | "filter" | "window" | "step"
    ) || name
        .strip_prefix("attributes.")
        .is_some_and(|a| !a.is_empty())
        || (in_auth && name.strip_prefix("claims.").is_some_and(|a| !a.is_empty()))
}

/// A text with its per-node placeholders replaced (the ones `values` has).
pub fn fill(text: &str, values: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 2..];
        let Some(end) = tail.find("}}") else {
            out.push_str(&rest[at..]);
            return out;
        };
        let name = tail[..end].trim();
        match values(name) {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[at..at + 2 + end + 2]),
        }
        rest = &tail[end + 2..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<String> {
        match name {
            "A" => Some("1".into()),
            "HOME" => Some("/h".into()),
            _ => None,
        }
    }

    #[test]
    fn expands_vars_defaults_and_nesting() {
        assert_eq!(expand("x${A}y", &env).unwrap(), "x1y");
        assert_eq!(expand("${B:two}", &env).unwrap(), "two");
        assert_eq!(expand("${KUBE:${HOME}/.kube}", &env).unwrap(), "/h/.kube");
        assert_eq!(expand("${B:}", &env).unwrap(), "");
        assert_eq!(expand("$${A} $5", &env).unwrap(), "${A} $5");
        assert!(expand("${B}", &env).is_err());
        assert!(expand("${A", &env).is_err());
    }

    #[test]
    fn promql_braces_are_text() {
        let q = r#"sum(rate(x{ {{matchers}}, code=~"5.." }[{{window}}]))"#;
        assert_eq!(expand(q, &env).unwrap(), q);
        assert_eq!(placeholders(q), ["matchers", "window"]);
        let filled = fill(q, &|n| (n == "window").then(|| "5m".to_owned()));
        assert!(filled.contains("[5m]") && filled.contains("{{matchers}}"));
    }

    #[test]
    fn known_placeholders() {
        assert!(known_placeholder("attributes.tenant", false));
        assert!(!known_placeholder("claims.tenant", false));
        assert!(known_placeholder("claims.tenant", true));
        assert!(!known_placeholder("nombre", false));
    }
}
