//! The fragments of the stacks as a scenario has them once loaded (their sources and mappings in `observability`).
use std::path::Path;

use serde_json::Value;

pub fn load(name: &str, vars: &dyn Fn(&str) -> Option<String>) -> Value {
    let fragments = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fragments");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("oversight.yaml");
    let text =
        format!("version: 1\ninclude: [stacks/{name}.yaml]\ninstance: {{ name: t, site: main }}\n");
    std::fs::write(&file, text).unwrap();
    let options = oversight_config::Options {
        fragment_dirs: vec![fragments],
        ..Default::default()
    };
    oversight_config::load_with(&file, &options, vars)
        .unwrap()
        .merged
}
