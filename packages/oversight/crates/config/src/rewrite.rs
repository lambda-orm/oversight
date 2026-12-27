//! A YAML text changed to have another value, touching only what changes: the comments, the order and the way the rest is written
//! stay. What comes out is read again: if it isn't what was asked for, it is an error and not a file that is wrong.
use std::ops::Range;

use granit_parser::{Event, Parser, StructureStyle};
use serde_json::{Map, Value};

use crate::emit::{flow, scalar_text};
use crate::yaml;

/// The longest line something goes on.
const WIDTH: usize = 110;

/// `text` with the value `new`.
pub fn rewrite(text: &str, new: &Value) -> Result<String, String> {
    let old = yaml::parse(text)?;
    if old == *new {
        return Ok(text.to_owned());
    }
    let mut edits = Edits { text, all: vec![] };
    match tree(text)? {
        Some(root) => edits.change(&root, &old, new, Slot::Root),
        None => {
            let gap = if text.is_empty() || text.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            let at = text.len();
            edits
                .all
                .push((at..at, format!("{gap}{}\n", document(new))));
        }
    }
    let out = edits.applied();
    match yaml::parse(&out) {
        Ok(read) if read == *new => Ok(out),
        _ => Err("the way this file is written can't be changed here: edit it by hand".into()),
    }
}

/// A value as a whole document, without its last line break.
pub fn document(v: &Value) -> String {
    match v {
        Value::Object(m) if !m.is_empty() => entries(m, 0),
        _ => flow(v),
    }
}

// ---------------------------------------------------------------- where each thing is

struct Node {
    /// From its first character to its last one: neither its comments nor its blank lines.
    span: Range<usize>,
    kind: Kind,
}

enum Kind {
    Leaf,
    Map { flow: bool, entries: Vec<Entry> },
    Seq { flow: bool, items: Vec<Item> },
}

struct Entry {
    key: String,
    start: usize,
    /// Just after its colon.
    colon: usize,
    value: Node,
}

struct Item {
    /// Its dash (in a flow list, where it starts).
    dash: usize,
    value: Node,
}

type Events<'a> = std::vec::IntoIter<(Event<'a>, Range<usize>)>;

fn tree(text: &str) -> Result<Option<Node>, String> {
    let mut events = vec![];
    for read in Parser::new_from_str(text) {
        let (event, span) = read.map_err(|e| e.to_string())?;
        let offset = |m: &granit_parser::Marker| m.byte_offset().unwrap_or(0);
        let at = offset(&span.start)..offset(&span.end);
        if matches!(
            event,
            Event::Scalar(..)
                | Event::Alias(..)
                | Event::MappingStart(..)
                | Event::MappingEnd
                | Event::SequenceStart(..)
                | Event::SequenceEnd
        ) {
            events.push((event, at));
        }
    }
    let mut events = events.into_iter();
    Ok(node(text, &mut events, 0))
}

/// The next node; `empty` is where it is if nothing is written of it.
fn node(text: &str, events: &mut Events, empty: usize) -> Option<Node> {
    let (event, at) = events.next()?;
    match event {
        Event::MappingStart(style, ..) => {
            let flow = style == StructureStyle::Flow;
            let mut entries: Vec<Entry> = vec![];
            let mut end = at.end;
            while let Some((event, key)) = events.next() {
                let Event::Scalar(name, ..) = event else {
                    end = end.max(key.end);
                    break;
                };
                let colon = text[key.end..]
                    .find(':')
                    .map_or(key.end, |i| key.end + i + 1);
                let value = node(text, events, colon)?;
                entries.push(Entry {
                    key: name.into_owned(),
                    start: key.start,
                    colon,
                    value,
                });
            }
            let span = match (flow, entries.first(), entries.last()) {
                (false, Some(first), Some(last)) => first.start..last.value.span.end,
                _ => at.start..end,
            };
            Some(Node {
                span,
                kind: Kind::Map { flow, entries },
            })
        }
        Event::SequenceStart(style, ..) => {
            let flow = style == StructureStyle::Flow;
            let mut items: Vec<Item> = vec![];
            let mut end = at.end;
            let mut after = at.start;
            loop {
                if let Some((Event::SequenceEnd, last)) = events.as_slice().first() {
                    end = end.max(last.end);
                    events.next();
                    break;
                }
                let start = events.as_slice().first()?.1.start;
                // an item with nothing written is told where the next thing is
                let before = text[after..start.max(after)].rfind('-').map(|i| after + i);
                let dash = if flow { start } else { before.unwrap_or(start) };
                let value = node(text, events, dash + 1)?;
                after = value.span.end.max(dash + 1);
                items.push(Item { dash, value });
            }
            let span = match (flow, items.first(), items.last()) {
                (false, Some(first), Some(last)) => first.dash..last.value.span.end,
                _ => at.start..end,
            };
            Some(Node {
                span,
                kind: Kind::Seq { flow, items },
            })
        }
        _ => {
            let span = if at.is_empty() {
                empty..empty
            } else {
                // a literal block goes on to the next line
                at.start..at.start + text[at].trim_end().len()
            };
            Some(Node {
                span,
                kind: Kind::Leaf,
            })
        }
    }
}

// ---------------------------------------------------------------- what changes

/// Where a value is written, that says how another one is in its place.
#[derive(Clone, Copy)]
enum Slot {
    Root,
    /// After the colon of a key, that starts in the column `indent`.
    Entry {
        colon: usize,
        indent: usize,
    },
    /// After the dash in the column `indent`.
    Item {
        dash: usize,
        indent: usize,
    },
    /// In a list or a map on one line.
    Flow,
}

struct Edits<'a> {
    text: &'a str,
    all: Vec<(Range<usize>, String)>,
}

impl Edits<'_> {
    fn applied(mut self) -> String {
        // of two at the same place, the one that was said first goes first
        self.all.sort_by_key(|(at, _)| (at.start, at.end));
        let mut out = self.text.to_owned();
        for (at, new) in self.all.into_iter().rev() {
            out.replace_range(at, &new);
        }
        out
    }

    fn change(&mut self, node: &Node, old: &Value, new: &Value, slot: Slot) {
        if old == new {
            return;
        }
        let kept = self.all.len();
        let done = match (&node.kind, old, new) {
            (Kind::Map { flow, entries }, Value::Object(old), Value::Object(new)) => {
                self.map(*flow, entries, old, new)
            }
            (Kind::Seq { flow, items }, Value::Array(old), Value::Array(new)) => {
                self.seq(*flow, items, old, new)
            }
            _ => false,
        };
        if !done {
            self.all.truncate(kept);
            self.replace(node, new, slot);
        }
    }

    /// Key by key; false, if it has to be written again.
    fn map(
        &mut self,
        flow: bool,
        entries: &[Entry],
        old: &Map<String, Value>,
        new: &Map<String, Value>,
    ) -> bool {
        let there = |key: &str| entries.iter().any(|e| e.key == key);
        let added: Map<String, Value> = new
            .iter()
            .filter(|(k, _)| !there(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let stay = entries.iter().filter(|e| new.contains_key(&e.key)).count();
        if stay == 0 || (flow && (stay < entries.len() || !added.is_empty())) {
            return false;
        }
        for e in entries {
            let indent = self.column(e.start);
            let slot = if flow {
                Slot::Flow
            } else {
                Slot::Entry {
                    colon: e.colon,
                    indent,
                }
            };
            match (old.get(&e.key), new.get(&e.key)) {
                (Some(old), Some(new)) => self.change(&e.value, old, new, slot),
                (Some(_), None) => {
                    if !self.remove(e.start, e.value.span.end.max(e.colon)) {
                        return false;
                    }
                }
                // a merge key (`<<`), or a key that is twice
                _ => return false,
            }
        }
        if let (false, Some(first), Some(last)) =
            (added.is_empty(), entries.first(), entries.last())
        {
            let indent = self.column(first.start);
            let text = format!("{}{}", " ".repeat(indent), self::entries(&added, indent));
            self.insert_after(last.value.span.end.max(last.colon), &text);
        }
        true
    }

    /// What it starts and ends with is left as it is; false, if it has to be written again.
    fn seq(&mut self, flow: bool, items: &[Item], old: &[Value], new: &[Value]) -> bool {
        if items.len() != old.len() || items.is_empty() || new.is_empty() {
            return false;
        }
        if flow && old.len() != new.len() {
            return false;
        }
        let same = |a: &&(&Value, &Value)| a.0 == a.1;
        let pairs: Vec<_> = old.iter().zip(new).collect();
        let head = pairs.iter().take_while(same).count();
        let most = old.len().min(new.len()) - head;
        let ends: Vec<_> = old.iter().rev().zip(new.iter().rev()).take(most).collect();
        let tail = ends.iter().take_while(same).count();
        let (olds, news) = (head..old.len() - tail, head..new.len() - tail);
        let both = olds.len().min(news.len());
        for i in head..head + both {
            let item = &items[i];
            let slot = if flow {
                Slot::Flow
            } else {
                Slot::Item {
                    dash: item.dash,
                    indent: self.column(item.dash),
                }
            };
            self.change(&item.value, &old[i], &new[i], slot);
        }
        for item in &items[head + both..olds.end] {
            if !self.remove(item.dash, item.value.span.end.max(item.dash + 1)) {
                return false;
            }
        }
        if news.len() > both {
            let indent = self.column(items[0].dash);
            let lines: Vec<String> = new[head + both..news.end]
                .iter()
                .map(|v| format!("{}- {}", " ".repeat(indent), item(v, indent)))
                .collect();
            let text = lines.join("\n");
            match (head + both).checked_sub(1) {
                Some(i) => {
                    let end = items[i].value.span.end.max(items[i].dash + 1);
                    self.insert_after(end, &text);
                }
                // before the first one, if it has its line
                None => {
                    let at = self.line(items[0].dash);
                    if !self.text[at..items[0].dash].trim().is_empty() {
                        return false;
                    }
                    self.all.push((at..at, format!("{text}\n")));
                }
            }
        }
        true
    }

    fn replace(&mut self, node: &Node, new: &Value, slot: Slot) {
        let end = node.span.end;
        let (start, text) = match slot {
            Slot::Root => (node.span.start, document(new)),
            Slot::Flow => (node.span.start, flow(new)),
            Slot::Entry { colon, indent } => (colon, value(new, indent)),
            Slot::Item { dash, indent } => (dash + 1, format!(" {}", item(new, indent))),
        };
        self.all.push((start..end.max(start), text));
    }

    /// Takes out whole lines; false, if something else is in the first one.
    fn remove(&mut self, start: usize, end: usize) -> bool {
        let line = self.line(start);
        if !self.text[line..start].trim().is_empty() {
            return false;
        }
        self.all.push((line..self.next_line(end), String::new()));
        true
    }

    fn insert_after(&mut self, end: usize, text: &str) {
        let at = self.next_line(end);
        let new = if self.text[..at].ends_with('\n') {
            format!("{text}\n")
        } else {
            format!("\n{text}")
        };
        self.all.push((at..at, new));
    }

    /// Where the line of `at` starts.
    fn line(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |i| i + 1)
    }

    fn next_line(&self, at: usize) -> usize {
        self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |i| at + i + 1)
    }

    fn column(&self, at: usize) -> usize {
        self.text[self.line(at)..at].chars().count()
    }
}

// ---------------------------------------------------------------- how it is written

/// On one line, if it is short; the sections of a file and their lists never are.
fn short(v: &Value, indent: usize) -> Option<String> {
    let blocks = match v {
        Value::Object(m) => indent == 0 && !m.is_empty(),
        Value::Array(a) => indent <= 2 && a.iter().any(Value::is_object),
        _ => return Some(flow(v)),
    };
    let line = flow(v);
    let plain = match v {
        Value::Array(a) => a.is_empty() || !a.iter().any(|x| x.is_object() || x.is_array()),
        _ => false,
    };
    (!blocks && (plain || line.chars().count() + indent <= WIDTH)).then_some(line)
}

/// The keys of a map, whose first line is already in its column.
fn entries(m: &Map<String, Value>, indent: usize) -> String {
    let lines: Vec<String> = m
        .iter()
        .map(|(k, v)| format!("{}:{}", scalar_text(k), value(v, indent)))
        .collect();
    lines.join(&format!("\n{}", " ".repeat(indent)))
}

/// What goes after the colon of a key in the column `indent`.
fn value(v: &Value, indent: usize) -> String {
    if let Some(line) = short(v, indent) {
        return format!(" {line}");
    }
    let deeper = indent + 2;
    let pad = " ".repeat(deeper);
    match v {
        Value::Object(m) => format!("\n{pad}{}", entries(m, deeper)),
        Value::Array(a) => a
            .iter()
            .map(|x| format!("\n{pad}- {}", item(x, deeper)))
            .collect(),
        _ => format!(" {}", flow(v)),
    }
}

/// What goes after a dash in the column `indent`.
fn item(v: &Value, indent: usize) -> String {
    match v {
        Value::Object(m) if !m.is_empty() => {
            let line = flow(v);
            if line.chars().count() + indent <= WIDTH {
                line
            } else {
                entries(m, indent + 2)
            }
        }
        _ => flow(v),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TEXT: &str = "\
# the shop
version: 1

domain:
  # who sells
  services:
    # the orders
    - name: orders # N1
      ports:
        8080: { name: http }   # its API
      # they are read
      relations: [{ to: database, kind: writes }]
    - { name: database, group: back }  # PostgreSQL

    # not mine
    - legacy
  order:
    start: [back]
infrastructure: { sources: [{ name: local, adapter: docker }] }
";

    fn changed(text: &str, change: impl Fn(&mut Value)) -> String {
        let mut v = yaml::parse(text).unwrap();
        change(&mut v);
        let out = rewrite(text, &v).unwrap();
        assert_eq!(yaml::parse(&out).unwrap(), v);
        out
    }

    fn list(v: &mut Value) -> &mut Vec<Value> {
        v["domain"]["services"].as_array_mut().unwrap()
    }

    /// The lines of `a` that aren't in `b`.
    fn gone<'a>(a: &'a str, b: &str) -> Vec<&'a str> {
        a.lines().filter(|l| !b.lines().any(|x| x == *l)).collect()
    }

    #[test]
    fn only_what_changes_is_touched() {
        let out = changed(TEXT, |v| {
            list(v)[0]["ports"]["8080"]["name"] = json!("api");
        });
        assert_eq!(
            gone(TEXT, &out),
            ["        8080: { name: http }   # its API"]
        );
        assert!(out.contains("        8080: { name: api }   # its API\n"));

        let out = changed(TEXT, |v| {
            list(v)[0]["criticality"] = json!("N1");
            list(v)[0]["tags"] = json!(["a b", "c"]);
        });
        assert!(gone(TEXT, &out).is_empty());
        assert!(
            out.contains(
                "kind: writes }]\n      criticality: N1\n      tags: [\"a b\", c]\n    - {"
            )
        );
    }

    #[test]
    fn a_thing_is_added_and_taken_out() {
        let out = changed(TEXT, |v| {
            list(v).push(json!({ "name": "web", "group": "front" }))
        });
        assert!(gone(TEXT, &out).is_empty());
        assert!(out.contains("    - legacy\n    - { name: web, group: front }\n  order:\n"));

        let out = changed(TEXT, |v| drop(list(v).remove(1)));
        assert_eq!(gone(TEXT, &out).len(), 1);
        let out = changed(TEXT, |v| drop(list(v).remove(0)));
        assert!(out.contains("# the orders") && out.contains("# PostgreSQL"));
        let out = changed(TEXT, |v| list(v).clear());
        assert!(out.contains("services: []\n"));
        let out = changed(TEXT, |v| {
            drop(v["domain"].as_object_mut().unwrap().remove("order"))
        });
        assert!(out.contains("    - legacy\ninfrastructure"));
        // before the first one, and several at once
        let out = changed(TEXT, |v| list(v).insert(0, json!("first")));
        assert!(out.contains("# the orders\n    - first\n    - name: orders # N1"));
        let out = changed(TEXT, |v| list(v).extend([json!("x"), json!("z")]));
        assert!(out.contains("    - legacy\n    - x\n    - z\n  order:"));
    }

    #[test]
    fn a_section_starts_and_a_line_becomes_a_block() {
        let long = json!({ "name": "node1", "adapter": "host", "ssh": { "host": "${NODE1}", "user": "deploy", "key": "/etc/oversight/ssh/id_ed25519" }, "sudo": true });
        let out = changed(TEXT, |v| {
            v["infrastructure"]["sources"]
                .as_array_mut()
                .unwrap()
                .push(long.clone());
            v["infrastructure"]["stages"] = json!([{ "name": "default", "sources": ["local"] }]);
        });
        assert!(out.contains(
            "infrastructure:\n  sources:\n    - { name: local, adapter: docker }\n    - name: node1\n      adapter: host\n"
        ), "{out}");
        assert!(out.ends_with("  stages:\n    - { name: default, sources: [local] }\n"));
        assert_eq!(
            changed("", |v| *v =
                json!({ "domain": { "services": [{ "name": "a" }] } })),
            "domain:\n  services:\n    - { name: a }\n"
        );
        assert_eq!(
            changed("# nothing yet", |v| *v = json!({ "a": 1 })),
            "# nothing yet\na: 1\n"
        );
        assert_eq!(changed("a: 1", |v| v["b"] = json!({})), "a: 1\nb: {}");
        assert_eq!(
            changed("a:\nb: 1\n", |v| v["a"] = json!([1])),
            "a: [1]\nb: 1\n"
        );
    }

    #[test]
    fn what_is_written_in_other_ways() {
        // a literal, an item of a list in the column of its key, a dash alone, tabs of others
        let text =
            "a:\n- x: |\n    one\n    two\n\n- \n  y: 1\n- - 1\n  - 2\nñ: 'á: é'  # ó\nz: \"q\"\n";
        let out = changed(text, |v| {
            v["a"][0]["x"] = json!("three\nlines");
            v["a"][2][1] = json!("2: 3");
            v["ñ"] = json!("ü #1");
        });
        assert!(
            out.contains("- x: \"three\\nlines\"\n") && out.contains("ñ: \"ü #1\"  # ó\n"),
            "{out}"
        );
        // an alias has what its anchor has: it isn't changed behind
        let shared = "base: &b { x: 1 }\nuse: *b\n";
        let mut v = yaml::parse(shared).unwrap();
        v["base"]["x"] = json!(2);
        assert!(rewrite(shared, &v).is_err());
        v["use"]["x"] = json!(2);
        v["base"]["x"] = json!(1);
        assert_eq!(
            rewrite(shared, &v).unwrap(),
            "base: &b { x: 1 }\nuse:\n  x: 2\n"
        );
    }

    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                files(&path, out);
            } else if path.extension().is_some_and(|e| e == "yaml") {
                out.push(path);
            }
        }
    }

    /// Every place of a value, by its path.
    fn places(v: &Value, at: String, out: &mut Vec<String>) {
        out.push(at.clone());
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| {
                places(
                    v,
                    format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")),
                    out,
                );
            }),
            Value::Array(a) => (0..a.len()).for_each(|i| places(&a[i], format!("{at}/{i}"), out)),
            _ => {}
        }
    }

    /// Of every file of the distribution, the examples and the lab, each thing changed, taken out and added.
    #[test]
    fn every_scenario_of_the_repository_can_be_changed() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut all = vec![];
        for dir in ["fragments", "examples", "../../lab/oversight"] {
            files(&root.join(dir), &mut all);
        }
        assert!(all.len() > 30);
        // a few at once: they are many
        let share = all.len().div_ceil(4);
        std::thread::scope(|scope| {
            for some in all.chunks(share) {
                scope.spawn(move || some.iter().for_each(|file| every_change(file)));
            }
        });
    }

    fn every_change(file: &std::path::Path) {
        {
            let text = std::fs::read_to_string(file).unwrap();
            let v = yaml::parse(&text).unwrap();
            let mut paths = vec![];
            places(&v, String::new(), &mut paths);
            // enough of the longest ones
            let step = paths.len() / 40 + 1;
            for at in paths.iter().skip(1).step_by(step) {
                let (parent, key) = at.rsplit_once('/').unwrap();
                let key = key.replace("~1", "/").replace("~0", "~");
                let try_it = |change: &dyn Fn(&mut Value)| {
                    let mut new = v.clone();
                    change(&mut new);
                    let out = rewrite(&text, &new);
                    assert!(out.is_ok(), "{}: {at}: {out:?}", file.display());
                };
                try_it(&|v| *v.pointer_mut(at).unwrap() = json!("other: # value"));
                try_it(&|v| {
                    *v.pointer_mut(at).unwrap() =
                        json!({ "a": [{ "b": null }], "c": "x".repeat(120) })
                });
                try_it(&|v| match v.pointer_mut(parent).unwrap() {
                    Value::Object(m) => drop(m.shift_remove(&key)),
                    Value::Array(a) => drop(a.remove(key.parse().unwrap())),
                    _ => {}
                });
                try_it(&|v| match v.pointer_mut(parent).unwrap() {
                    Value::Object(m) => drop(m.insert("new one".into(), json!([1, { "k": "v" }]))),
                    Value::Array(a) => a.insert(key.parse().unwrap(), json!({ "name": "new" })),
                    _ => {}
                });
            }
        }
    }
}
