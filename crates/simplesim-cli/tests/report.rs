#![allow(clippy::unwrap_used)]
//! `simplesim-cli report`: writes the PDF report of the bracket example (issue #307).

use std::path::Path;
use std::process::Output;
use tempfile::TempDir;

fn cli(args: &[&str]) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-cli"))
        // No `simplesim` program: the report is written without pictures, the same way on
        // every machine.
        .env("SIMPLESIM_APP", "none")
        .args(args)
        .output()
        .unwrap()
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

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn report_needs_a_project_and_a_pdf() {
    let o = cli(&["report", "only-one.ssim"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("report needs a project file"));
}

#[test]
fn report_of_an_unknown_study_says_so() {
    let dir = TempDir::new().unwrap();
    let pdf = dir.path().join("r.pdf");
    let bracket = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    let o = cli(&["report", s(&bracket), s(&pdf), "--study", "No such study"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("no study called 'No such study'"));
    assert!(!pdf.exists());
}

#[test]
fn report_writes_a_pdf_for_the_bracket() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let pdf = dir.path().join("bracket.pdf");
    let bracket = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    let o = cli(&["report", s(&bracket), s(&pdf)]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{out} {}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(out.contains("Wrote"), "{out}");
    assert!(out.contains("no pictures"), "{out}");
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.len() > 5_000);
}
