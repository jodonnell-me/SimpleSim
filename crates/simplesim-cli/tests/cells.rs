#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cell steps in scripts: link, copy, unlink, duplicate study, and `info` (issue #140).

use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Output;
use tempfile::TempDir;

fn cli(args: &[&str]) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn run(dir: &Path, steps: &Value) -> Output {
    let script = dir.join("steps.json");
    fs::write(&script, steps.to_string()).unwrap();
    cli(&["run", s(&dir.join("p.ssim")), s(&script)])
}

fn new_project(dir: &Path) {
    let out = cli(&["new", s(&dir.join("p.ssim"))]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

fn study(name: &str, dimension: Value) -> Value {
    json!({"command": "new_study", "name": name, "dimension": dimension,
        "part": null, "section": null})
}

#[test]
fn link_copy_unlink_duplicate_and_info() {
    let dir = TempDir::new().unwrap();
    new_project(dir.path());
    let steps = json!([
        study("Study 1", json!({"type": "solid3d"})),
        study("Study 2", json!({"type": "solid3d"})),
        {"command": "add_fixture", "study": 1, "name": "Base",
            "target": {"type": "body"}, "kind": {"type": "fixed"}},
        {"step": "link_cell", "from": "Study 1", "to": "Study 2", "cell": "fixtures"},
        {"step": "duplicate_study", "study": "Study 1", "name": "Study 3"},
        {"step": "copy_cell", "from": 1, "to": "Study 3", "cell": "loads"},
    ]);
    let out = run(dir.path(), &steps);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let info = text(&cli(&["info", s(&dir.path().join("p.ssim"))]).stdout);
    assert!(
        info.contains("Fixtures: 1 fixture (shared with Study 2)"),
        "{info}"
    );
    assert!(
        info.contains("Fixtures: 1 fixture (shared with Study 1)"),
        "{info}"
    );
    assert!(info.contains("Material: No material\n"), "{info}");

    let steps = json!([{"step": "unlink_cell", "study": "Study 2", "cell": "fixtures"}]);
    assert_eq!(run(dir.path(), &steps).status.code(), Some(0));
    let info = text(&cli(&["info", s(&dir.path().join("p.ssim"))]).stdout);
    assert!(!info.contains("shared with"), "{info}");
}

#[test]
fn refusals_are_plain_and_nothing_is_saved() {
    let dir = TempDir::new().unwrap();
    new_project(dir.path());
    let before = fs::read(dir.path().join("p.ssim")).unwrap();
    let steps = json!([
        study("Study 1", json!({"type": "solid3d"})),
        {"step": "unlink_cell", "study": "Study 1", "cell": "mesh"},
    ]);
    let out = run(dir.path(), &steps);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("not linked"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(fs::read(dir.path().join("p.ssim")).unwrap(), before);
    let steps = json!([{"step": "link_cell", "from": "Nope", "to": 1, "cell": "material"}]);
    let out = run(dir.path(), &steps);
    assert!(text(&out.stderr).contains("no study called 'Nope'"));
}
