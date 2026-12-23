#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `simplesim-cli fine` on the bracket example. Runs need Gmsh and are skipped without it
//! unless `SIMPLESIM_REQUIRE_GMSH=1`.

use std::path::{Path, PathBuf};
use std::process::Output;

use tempfile::TempDir;

fn cli(args: &[&str]) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn ok(args: &[&str]) -> String {
    let o = cli(args);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

fn fails(args: &[&str], code: i32) -> String {
    let o = cli(args);
    assert_eq!(o.status.code(), Some(code), "{args:?}");
    String::from_utf8(o.stderr).unwrap()
}

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
    );
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

/// A copy of an example project with a coarser mesh, and its path.
fn copy(dir: &TempDir, name: &str, script: &str) -> String {
    let path = dir.path().join(name);
    std::fs::copy(example(name), &path).unwrap();
    let path = path.to_str().unwrap().to_string();
    if !script.is_empty() {
        let steps = dir.path().join("steps.json");
        std::fs::write(&steps, script).unwrap();
        ok(&["run", &path, steps.to_str().unwrap()]);
    }
    path
}

const COARSE: &str = r#"[{"command": "set_mesh_settings", "study": 3,
    "settings": {"element": "quadratic", "size": {"type": "value", "size": 6}, "controls": []}}]"#;

#[test]
fn a_fine_model_is_added_changed_run_exported_and_deleted() {
    let dir = TempDir::new().unwrap();
    let file = copy(&dir, "bracket.ssim", "");
    let file = file.as_str();
    assert!(ok(&["fine", "list", file]).contains("There are no fine models"));
    let added = ok(&[
        "fine", "add", file, "--centre", "5,25,45", "--size", "20,30,30",
    ]);
    assert!(
        added.contains("Fine model 1") && added.contains("centre (5, 25, 45) mm"),
        "{added}"
    );
    let changed = ok(&[
        "fine",
        "change",
        file,
        "Fine model 1",
        "--size",
        "22,30,30",
        "--limit",
        "7",
    ]);
    assert!(
        changed.contains("size (22, 30, 30) mm") && changed.contains("limit 7 %"),
        "{changed}"
    );
    ok(&["fine", "rename", file, "Fine model 1", "Root"]);
    assert!(ok(&["fine", "list", file]).contains("Root"));
    let info = ok(&["info", file]);
    assert!(
        info.contains("Fine models:") && info.contains("Root"),
        "{info}"
    );

    if gmsh_ready() {
        let steps = dir.path().join("coarse.json");
        std::fs::write(&steps, COARSE).unwrap();
        ok(&["run", file, steps.to_str().unwrap()]);
        let before = std::fs::read(file).unwrap();
        let vtu = dir.path().join("fine.vtu");
        let csv = dir.path().join("fine.csv");
        let text = ok(&[
            "fine",
            "run",
            file,
            "Root",
            "--vtu",
            vtu.to_str().unwrap(),
            "--csv",
            csv.to_str().unwrap(),
        ]);
        for part in [
            "had no results yet, so it was run first",
            "Highest von Mises stress: full study",
            "Lowest factor of safety (Max von Mises stress)",
            "Largest displacement",
            "Cut check:",
            "limit 7 %",
            "Loads and fixtures are locked",
            "Load 'Push down 5000 N': 75.0 % of the area",
            "Force through the cut",
            "Reaction total",
            "Wrote",
        ] {
            assert!(text.contains(part), "missing '{part}' in:\n{text}");
        }
        assert!(vtu.exists() && std::fs::read_to_string(&csv).unwrap().lines().count() > 100);
        assert_eq!(std::fs::read(file).unwrap(), before, "a run saves nothing");

        // A failed check warns; the results still come out.
        ok(&["fine", "change", file, "Root", "--limit", "0.001"]);
        let text = ok(&["fine", "run", file, "Root", "--criterion", "tresca"]);
        assert!(
            text.contains("Cut check: FAILED") && text.contains("WARNING:"),
            "{text}"
        );
        assert!(text.contains("Max shear stress"), "{text}");
    }

    let gone = ok(&["fine", "delete", file, "Root"]);
    assert!(gone.contains("Delete fine model 'Root'"), "{gone}");
    assert!(ok(&["fine", "list", file]).contains("There are no fine models"));
}

#[test]
fn suggested_boxes_and_a_draft_full_study() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let draft = COARSE.replace("quadratic", "linear");
    let file = copy(&dir, "bracket.ssim", &draft);
    let file = file.as_str();
    let faces = ok(&["fine", "add", file, "--faces", "4", "--name", "Load end"]);
    assert!(faces.contains("round the picked faces"), "{faces}");
    let spot = ok(&["fine", "add", file, "--hot-spot", "1"]);
    assert!(
        spot.contains("to find the hot spot") && spot.contains("hot spot 1"),
        "{spot}"
    );
    let text = ok(&["fine", "run", file, "Fine model 1"]);
    assert!(
        text.contains("is set to draft quality. It was run at high quality first"),
        "{text}"
    );
    // The study stays draft.
    assert!(ok(&["info", file]).contains("Mesh: Draft"));
}

#[test]
fn inches_are_typed_and_printed_in_an_inch_project() {
    let dir = TempDir::new().unwrap();
    let file = copy(
        &dir,
        "bracket.ssim",
        r#"[{"command": "set_display_units", "units": "ips"}]"#,
    );
    let added = ok(&[
        "fine",
        "add",
        &file,
        "--corners",
        "-0.2,0.4,1.2:0.6,1.6,2.4",
        "--mesh-size",
        "0.1",
    ]);
    assert!(
        added.contains("centre (0.2, 1, 1.8) in") && added.contains("element size 0.1 in"),
        "{added}"
    );
    let project = simplesim_core::file::open(Path::new(&file)).unwrap();
    let area = project.studies[0].fine_models[0].area;
    assert!((area.size.x - 0.8 * 25.4).abs() < 1e-9, "{area:?}");
}

#[test]
fn refusals_are_plain_english() {
    let dir = TempDir::new().unwrap();
    let size = ["--centre", "0,0,0", "--size", "9,9,9"];
    for (name, what) in [
        ("plate-2d.ssim", "is 2D"),
        ("bolted-bracket.ssim", "has several parts"),
    ] {
        let file = copy(&dir, name, "");
        let why = fails(&[&["fine", "add", &file][..], &size].concat(), 1);
        assert!(
            why.contains(what) && why.contains("Fine models only work"),
            "{why}"
        );
    }
    let file = copy(&dir, "bracket.ssim", "");
    assert!(fails(&["fine", "add", &file], 2).contains("needs a box"));
    assert!(fails(&["fine", "add", &file, "--centre", "1,2"], 2).contains("X,Y,Z"));
    let why = fails(&["fine", "add", &file, "--centre", "0,0,0"], 1);
    assert!(why.contains("both its centre and its size"), "{why}");
    let why = fails(&["fine", "delete", &file, "Nothing"], 1);
    assert!(why.contains("no fine model 'Nothing'"), "{why}");
    let why = fails(
        &["fine", "add", &file, "--centre", "0,0,0", "--size", "1,0,1"],
        1,
    );
    assert!(why.contains("above zero"), "{why}");
    assert!(ok(&["help"]).contains("simplesim-cli fine run"));
}
