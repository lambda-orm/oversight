//! The logos of the catalogue, one by one: `ICONS`, their name and their SVG.
use std::fmt::Write as _;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Path::new(&std::env::var("CARGO_MANIFEST_DIR")?).join("catalog/icons");
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut paths = std::fs::read_dir(&dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    paths.sort();
    let mut out = String::from("&[\n");
    for path in &paths {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        writeln!(out, "    ({name:?}, include_str!({path:?})),")?;
    }
    out.push(']');
    let to = Path::new(&std::env::var("OUT_DIR")?).join("icons.rs");
    std::fs::write(to, out)?;
    Ok(())
}
