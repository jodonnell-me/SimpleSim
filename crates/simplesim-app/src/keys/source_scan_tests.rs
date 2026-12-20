//! Every key binding lives in the table: no hard-coded `Key::` outside `src/keys/`, except
//! the fixed keys (Esc, Enter, Tab) and the short allow-list below.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

/// Files that may name other keys, and why.
const ALLOWED_FILES: &[(&str, &str)] = &[
    // A running tour is modal: the arrow keys step its pages, like Enter and Esc.
    ("tour/view.rs", "tour navigation"),
];

/// The fixed keys anyone may use.
const FIXED: &[&str] = &["Escape", "Enter", "Tab"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_hard_coded_key_outside_the_keys_module() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut found = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if rel.starts_with("keys/")
            || name == "tests.rs"
            || name.ends_with("_tests.rs")
            || ALLOWED_FILES.iter().any(|(f, _)| *f == rel)
        {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        // Test code at the end of a file may press any key.
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        for (n, line) in code.lines().enumerate() {
            let mut rest = line;
            while let Some(at) = rest.find("Key::") {
                let after = &rest[at + 5..];
                let name: String = after
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                if !FIXED.contains(&name.as_str()) {
                    found.push(format!("{rel}:{}: Key::{name}", n + 1));
                }
                rest = after;
            }
        }
    }
    assert!(
        found.is_empty(),
        "keys must come from the binding table (crate::keys):\n{}",
        found.join("\n")
    );
}
