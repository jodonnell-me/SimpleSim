//! Lists the guided tour files in `tours/` so that a new tour is one new file.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let tours = manifest.join("tours");
    println!("cargo:rerun-if-changed=tours");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&tours)
        .map(|dir| {
            dir.filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut code = String::from(
        "/// Every file in `tours/`, as (file stem, text).\npub const FILES: &[(&str, &str)] = &[\n",
    );
    for file in &files {
        let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned());
        if let Some(stem) = stem {
            let _ = writeln!(
                code,
                "    ({stem:?}, include_str!({:?})),",
                file.to_string_lossy()
            );
        }
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default()).join("tour_files.rs");
    if let Err(error) = std::fs::write(&out, code) {
        panic!("cannot write {}: {error}", out.display());
    }
}
