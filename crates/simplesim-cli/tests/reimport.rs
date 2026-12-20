#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `simplesim-cli reimport` (issue #121): runs the real binary on parts built with
//! `Solid`.

use simplesim_core::{Command, FaceKind, Session, StudyId, Target};
use simplesim_mesh::{Solid, build_step};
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

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
        panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
    }
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

fn plate(hole: bool) -> Vec<u8> {
    let plate = Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]);
    let solid = if hole {
        plate.cut(Solid::cylinder([50.0, 25.0, -1.0], [0.0, 0.0, 12.0], 8.0))
    } else {
        plate
    };
    build_step(&solid).unwrap()
}

#[test]
fn reimport_prints_the_report_and_saves_the_new_part() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let v1 = dir.path().join("plate.step");
    let v2 = dir.path().join("plate-v2.step");
    std::fs::write(&v1, plate(true)).unwrap();
    std::fs::write(&v2, plate(false)).unwrap();
    let project = dir.path().join("plate.ssim");
    let o = cli(&["import", s(&v1), s(&project)]);
    assert_eq!(o.status.code(), Some(0));

    // A pressure on the hole.
    let p = simplesim_core::file::open(&project).unwrap();
    let part = p.parts[0].id;
    let hole: Vec<_> = p.parts[0]
        .faces
        .iter()
        .filter(|f| f.kind == FaceKind::Cylinder)
        .map(|f| f.id)
        .collect();
    let mut session = Session::new(p);
    session
        .apply(Command::AddLoad {
            study: StudyId(session.project().studies[0].id.0),
            name: "Pressure 1".into(),
            target: Target::Faces { part, faces: hole },
            kind: simplesim_core::LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        })
        .unwrap();
    simplesim_core::file::save(session.project(), &project).unwrap();

    let o = cli(&["reimport", s(&project), "--part", "plate", s(&v2)]);
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(out.starts_with("Re-importing part 'plate' from "), "{out}");
    assert!(
        out.contains("  6 of 7 faces found in the new file"),
        "{out}"
    );
    assert!(
        out.contains(
            "Load 'Pressure 1' lost all its faces (was a round hole or pin, 16 mm across)."
        ),
        "{out}"
    );
    assert!(out.contains("Saved "), "{out}");

    let p = simplesim_core::file::open(&project).unwrap();
    assert_eq!(p.parts[0].step.file_name, "plate-v2.step");
    assert_eq!(p.parts[0].faces.len(), 6);
    assert_eq!(**p.parts[0].step.bytes, std::fs::read(&v2).unwrap());

    // `info` lists what needs attention.
    let o = cli(&["info", s(&project)]);
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains(
            "Needs attention before running:\n  - Load 'Pressure 1' needs faces: it has none. \
             Pick its faces again, or delete it."
        ),
        "{out}"
    );

    // With one part, --part may be left out; an unknown part is a plain error.
    let o = cli(&["reimport", s(&project), s(&v1)]);
    assert_eq!(o.status.code(), Some(0));
    let o = cli(&["reimport", s(&project), "--part", "nope", s(&v1)]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(o.stderr).unwrap().trim(),
        "The project has no part named 'nope'."
    );
}

#[test]
fn reimport_needs_two_files() {
    let o = cli(&["reimport", "only-one.ssim"]);
    assert_eq!(o.status.code(), Some(2));
}
