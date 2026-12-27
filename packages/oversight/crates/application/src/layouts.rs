//! The graph's layouts (docs/OVERSIGHT.md §11.1, §12): where each node and each link's bends are drawn, one per view (a
//! view, `layers`). oversight keeps them so no portal stores anything of its UI. Read with `read`, written with
//! `layout`. One layout per view for everyone for now (per person by the credential's `sub` comes later), all of them in
//! one hand-editable YAML document (`layout.yaml`, FileLayoutStore).
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};
use crate::status::Caller;

/// The most a layout may weigh (a few hundred nodes with their bends fit).
pub const MAX_LAYOUT_BYTES: usize = 512 * 1024;

pub trait LayoutStore: Send + Sync {
    fn get(&self, view: &str) -> AppResult<Option<Value>>;
    fn put(&self, view: &str, layout: &Value) -> AppResult<()>;
    fn delete(&self, view: &str) -> AppResult<()>;

    /// A layout as this caller may have it. A store that doesn't know what each view shows gives none to who sees only a part.
    fn seen(&self, _view: &str, layout: Value, caller: &Caller) -> AppResult<Value> {
        match caller.seen {
            None => Ok(layout),
            Some(_) => Err(AppError::Forbidden("layouts: only a part is seen".into())),
        }
    }
}

/// Every view's layout in one YAML document, `layout.yaml` (by default in `stateDir`): written by the UI when a person
/// saves, and editable by hand — it's read again on every request, so a hand edit shows at the next load.
///
/// ```yaml
/// views:
///   layers:                      # the view: `layers`, a personal view
///     direction: right           # where the layers go: right (columns) or down (rows)
///     layers: [facing, backend]  # their order, if not the catalog's
///     hidden: [cloud/alloy]      # nodes not drawn
///     nodes:                     # where each node is, [x, y] (the rest is laid out automatically)
///       cloud/gateway: [40, 120]
///     links:                     # a link's bends, `from>to`
///       cloud/gateway>cloud/catalog-service: { vertices: [[300, 140], [300, 260]] }
/// ```
pub struct FileLayoutStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl FileLayoutStore {
    /// `layout.yaml` in the state directory.
    pub fn new(state_dir: impl Into<PathBuf>) -> Self {
        Self::at(state_dir.into().join("layout.yaml"))
    }

    /// The document at `path`.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> AppResult<Map<String, Value>> {
        let err = |e: String| AppError::Storage(format!("{}: {e}", self.path.display()));
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
            Err(e) => return Err(err(e.to_string())),
        };
        if text.trim().is_empty() {
            return Ok(Map::new());
        }
        match oversight_config::parse_yaml(&text).map_err(err)? {
            Value::Object(doc) => match doc.get("views") {
                None | Some(Value::Null) => Ok(Map::new()),
                Some(Value::Object(views)) => Ok(views.clone()),
                Some(_) => Err(err("`views` is a map of views".into())),
            },
            Value::Null => Ok(Map::new()),
            _ => Err(err("a map with `views`".into())),
        }
    }

    fn write(&self, views: &Map<String, Value>) -> AppResult<()> {
        let err = |e: std::io::Error| AppError::Storage(format!("{}: {e}", self.path.display()));
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(err)?;
        }
        let mut text = String::from(HEADER);
        text.push_str("views:");
        if views.is_empty() {
            text.push_str(" {}\n");
        } else {
            text.push('\n');
            emit_map(views, 1, 3, &mut text);
        }
        let tmp = self.path.with_extension("yaml.tmp");
        std::fs::write(&tmp, text).map_err(err)?;
        // a layout isn't a secret and is meant to be edited by hand: whoever reaches the file may write it (the daemon
        // usually runs as another user than the person editing it)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o666)).map_err(err)?;
        }
        std::fs::rename(&tmp, &self.path).map_err(err)
    }
}

const HEADER: &str = "# oversight's layout of the graph (docs/OVERSIGHT.md §12): per view, where each layer goes (grid: x and w in\n\
# 12 columns, y and h in rows, h only to give it another height; direction: horizontal | vertical), the layers' order\n\
# (layers), the nodes not drawn (hidden), each node's place in its layer if moved (nodes: [x, y]) and each link's bends\n\
# (links: `from>to`: { vertices: [[x, y], ...] }). Saved by the UI; editable by hand (read again on every load).\n";

impl LayoutStore for FileLayoutStore {
    fn get(&self, view: &str) -> AppResult<Option<Value>> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::Storage("layouts".into()))?;
        Ok(self.read()?.get(view).cloned())
    }

    fn put(&self, view: &str, layout: &Value) -> AppResult<()> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::Storage("layouts".into()))?;
        let mut views = self.read()?;
        views.insert(view.to_owned(), layout.clone());
        self.write(&views)
    }

    fn delete(&self, view: &str) -> AppResult<()> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::Storage("layouts".into()))?;
        let mut views = self.read()?;
        if views.remove(view).is_some() {
            self.write(&views)?;
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ YAML out
// A small emitter for a layout, readable by hand: maps as blocks, a map of scalars and a list as one flow line
// (`{ vertices: [[300, 140]] }`, `[40, 120]`).

/// One layout as the `layout` of a view's file.
pub(crate) fn emit_layout(layout: &Map<String, Value>) -> String {
    if layout.is_empty() {
        return "layout: {}\n".into();
    }
    let mut out = String::from("layout:\n");
    emit_map(layout, 1, 2, &mut out);
    out
}

/// A map as YAML, a key by line.
pub fn emit_yaml(map: &Map<String, Value>) -> String {
    let mut out = String::new();
    emit_map(map, 0, 0, &mut out);
    out
}

/// `lines`: from which depth a map goes on one line.
fn emit_map(map: &Map<String, Value>, depth: usize, lines: usize, out: &mut String) {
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

fn flow(v: &Value) -> String {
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

/// A text as a plain YAML scalar when it can be one (it reads back as the same text), else quoted.
fn scalar_text(s: &str) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '>' | '@'))
        && !s.starts_with(['-', '.', '>', '@'])
        && s.parse::<f64>().is_err()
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

/// Layouts in memory (no `stateDir`, tests): lost on restart.
#[derive(Default)]
pub struct MemoryLayoutStore {
    layouts: Mutex<BTreeMap<String, Value>>,
}

impl LayoutStore for std::sync::Arc<dyn LayoutStore> {
    fn get(&self, view: &str) -> AppResult<Option<Value>> {
        (**self).get(view)
    }

    fn put(&self, view: &str, layout: &Value) -> AppResult<()> {
        (**self).put(view, layout)
    }

    fn delete(&self, view: &str) -> AppResult<()> {
        (**self).delete(view)
    }

    fn seen(&self, view: &str, layout: Value, caller: &Caller) -> AppResult<Value> {
        (**self).seen(view, layout, caller)
    }
}

impl LayoutStore for MemoryLayoutStore {
    fn get(&self, view: &str) -> AppResult<Option<Value>> {
        let map = self
            .layouts
            .lock()
            .map_err(|_| AppError::Storage("layouts".into()))?;
        Ok(map.get(view).cloned())
    }

    fn put(&self, view: &str, layout: &Value) -> AppResult<()> {
        let mut map = self
            .layouts
            .lock()
            .map_err(|_| AppError::Storage("layouts".into()))?;
        map.insert(view.to_owned(), layout.clone());
        Ok(())
    }

    fn delete(&self, view: &str) -> AppResult<()> {
        let mut map = self
            .layouts
            .lock()
            .map_err(|_| AppError::Storage("layouts".into()))?;
        map.remove(view);
        Ok(())
    }
}

pub struct Layouts {
    store: Box<dyn LayoutStore>,
    read_only: bool,
}

impl Layouts {
    pub fn new(store: Box<dyn LayoutStore>, read_only: bool) -> Self {
        Self { store, read_only }
    }

    /// A view's layout, or `None` (the UI lays it out by itself).
    pub fn get(&self, view: &str, caller: &Caller) -> AppResult<Option<Value>> {
        if !caller.local && !caller.may("read") {
            return Err(AppError::Forbidden("layouts: permission".into()));
        }
        let layout = self.store.get(checked(view)?)?;
        // also without one: whether there is such a view is told only to who sees it
        let is_there = layout.is_some();
        let seen = self.store.seen(view, layout.unwrap_or_default(), caller)?;
        Ok(is_there.then_some(seen))
    }

    /// Saves a view's layout: an object (`nodes`, `links`… as the UI writes them), at most MAX_LAYOUT_BYTES.
    pub fn put(&self, view: &str, layout: &Value, caller: &Caller) -> AppResult<()> {
        self.writable(caller)?;
        if !layout.is_object() {
            return Err(AppError::Invalid("a layout is an object".into()));
        }
        if layout.to_string().len() > MAX_LAYOUT_BYTES {
            return Err(AppError::Invalid(format!(
                "a layout is at most {MAX_LAYOUT_BYTES} bytes"
            )));
        }
        self.store.put(checked(view)?, layout)
    }

    /// Forgets a view's layout (back to the automatic one).
    pub fn delete(&self, view: &str, caller: &Caller) -> AppResult<()> {
        self.writable(caller)?;
        self.store.delete(checked(view)?)
    }

    fn writable(&self, caller: &Caller) -> AppResult<()> {
        if self.read_only {
            return Err(AppError::Conflict("read-only: layouts aren't saved".into()));
        }
        if !caller.local && !caller.may("layout") {
            return Err(AppError::Forbidden("layouts: permission `layout`".into()));
        }
        Ok(())
    }
}

/// A view's name as a file name: letters, digits, `-`, `_`, `.` (not first), at most 64.
fn checked(view: &str) -> AppResult<&str> {
    let ok = !view.is_empty()
        && view.len() <= 64
        && !view.starts_with('.')
        && view
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(view)
    } else {
        Err(AppError::Invalid(format!(
            "view `{view}`: letters, digits, - _ . (at most 64)"
        )))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn read_write_and_permissions() {
        let l = Layouts::new(Box::new(MemoryLayoutStore::default()), false);
        let reader = Caller::remote(&["read"]);
        let editor = Caller::remote(&["read", "layout"]);
        assert_eq!(l.get("layers", &reader).ok().flatten(), None);
        assert!(matches!(
            l.put("layers", &json!({}), &reader),
            Err(AppError::Forbidden(_))
        ));
        let layout = json!({ "nodes": { "s/a": { "x": 1, "y": 2 } } });
        assert!(l.put("layers", &layout, &editor).is_ok());
        assert_eq!(l.get("layers", &reader).ok().flatten(), Some(layout));
        assert!(matches!(
            l.put("../x", &json!({}), &editor),
            Err(AppError::Invalid(_))
        ));
        assert!(matches!(
            l.put("layers", &json!([1]), &editor),
            Err(AppError::Invalid(_))
        ));
        assert!(l.delete("layers", &editor).is_ok());
        assert_eq!(l.get("layers", &reader).ok().flatten(), None);
        let ro = Layouts::new(Box::new(MemoryLayoutStore::default()), true);
        assert!(matches!(
            ro.put("layers", &json!({}), &editor),
            Err(AppError::Conflict(_))
        ));
    }

    #[test]
    fn one_yaml_document_read_back_and_editable() {
        let dir = std::env::temp_dir().join(format!("oversight-layouts-{}", std::process::id()));
        let store = FileLayoutStore::new(&dir);
        assert_eq!(store.get("layers").ok().flatten(), None);
        let layout = json!({
            "grid": { "backend": { "x": 0, "y": 0, "w": 6, "direction": "vertical" }, "": { "x": 6, "y": 0, "w": 6, "h": 4, "direction": "horizontal" } },
            "layers": ["facing", "backend"],
            "hidden": ["cloud/alloy"],
            "nodes": { "cloud/gateway": [40, 120.5], "cloud/a b": [1, 2] },
            "links": { "cloud/gateway>cloud/catalog-service": { "vertices": [[300, 140], [300, 260]] } }
        });
        assert!(store.put("layers", &layout).is_ok());
        assert!(
            store
                .put("view-dev", &json!({ "direction": "down" }))
                .is_ok()
        );
        assert_eq!(store.get("layers").ok().flatten(), Some(layout));
        let text = std::fs::read_to_string(dir.join("layout.yaml")).unwrap_or_default();
        assert!(text.contains("      cloud/gateway: [40, 120.5]"), "{text}");
        assert!(text.contains("\"cloud/a b\": [1, 2]"), "{text}");
        assert!(
            text.contains("vertices: [[300, 140], [300, 260]]"),
            "{text}"
        );
        // edited by hand
        std::fs::write(
            dir.join("layout.yaml"),
            "views:\n  layers:\n    direction: down\n",
        )
        .unwrap_or_default();
        assert_eq!(
            store.get("layers").ok().flatten(),
            Some(json!({ "direction": "down" }))
        );
        assert_eq!(store.get("view-dev").ok().flatten(), None);
        assert!(store.delete("layers").is_ok());
        assert_eq!(store.get("layers").ok().flatten(), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
