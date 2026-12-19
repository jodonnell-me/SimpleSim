#![allow(clippy::unwrap_used, clippy::expect_used)]
//! 2D studies from the command line (issue #107): the example scripts, the `section`
//! command, `info`, undo of a 2D study, and plain-English errors. Tests that need Gmsh are
//! skipped with a note when it is missing, but fail when `SIMPLESIM_REQUIRE_GMSH=1`.

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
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

fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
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

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples")
}

/// Runs an example script on a new project in `dir`; returns the project file.
fn build_example(dir: &Path, script: &str) -> PathBuf {
    let file = dir.join("example.ssim");
    let output = cli(&["new", s(&file)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let output = cli(&["run", s(&file), s(&examples().join(script))]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    file
}

/// The number after `label` in a line like "Maximum hoop stress: 167.9 MPa".
fn number_after(text: &str, label: &str) -> f64 {
    let line = text.lines().find(|l| l.starts_with(label)).unwrap();
    line[label.len()..]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn tube_example_hoop_stress_matches_lame_within_2_percent() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let file = build_example(dir.path(), "tube_setup.json");
    let project = simplesim_core::file::open(&file).unwrap();

    // Inner radius a, outer radius b from the section's edges (the bore and the outside
    // are the two edges parallel to the axis); pressure p from the script.
    let section = &project.sections[0];
    let radii: Vec<f64> = section
        .edges
        .iter()
        .filter(|e| (e.start.z - e.end.z).abs() > 1.0)
        .map(|e| e.midpoint.x)
        .collect();
    let (a, b) = (
        radii.iter().copied().fold(f64::INFINITY, f64::min),
        radii.iter().copied().fold(0.0_f64, f64::max),
    );
    let script: Value =
        serde_json::from_str(&fs::read_to_string(examples().join("tube_setup.json")).unwrap())
            .unwrap();
    let p = script
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["kind"]["type"] == "pressure")
        .map(|step| step["kind"]["value"].as_f64().unwrap())
        .unwrap();
    // Lamé (thick-walled cylinder, internal pressure p, inner radius a, outer b): the
    // hoop stress at the bore is p (b^2 + a^2) / (b^2 - a^2). The axial stress does not
    // change it; the ends here are open and free (roller below, nothing above), so the
    // axial stress is zero. Source: any strength-of-materials text (e.g. Timoshenko,
    // "Strength of Materials" / Roark's Table 13.5 case 1a); book section numbers to be checked.
    let lame = p * (b * b + a * a) / (b * b - a * a);

    let output = cli(&["solve", s(&file)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Tri6"), "{text}");
    let hoop = number_after(&text, "Maximum hoop stress:");
    let error = (hoop - lame).abs() / lame;
    eprintln!(
        "tube: hoop {hoop:.4} MPa, Lamé {lame:.4} MPa, error {:.3} %",
        error * 100.0
    );
    assert!(
        error < 0.02,
        "hoop {hoop} vs Lamé {lame}: {:.3} %",
        error * 100.0
    );
    assert!(text.contains("Forces balance"), "{text}");
}

#[test]
fn plate_example_solves_and_reports_edge_groups() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let file = build_example(dir.path(), "plate_setup.json");
    let output = cli(&["solve", s(&file)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Maximum von Mises stress"), "{text}");
    assert!(
        !text.contains("hoop"),
        "no hoop stress for plane stress: {text}"
    );
    assert!(text.contains("Applied load total: (25000.0"), "{text}");
    assert!(text.contains("Forces balance"), "{text}");
    // Peak stress next to the hole is above the 50 MPa average pull.
    assert!(
        number_after(&text, "Maximum von Mises stress:") > 100.0,
        "{text}"
    );

    let info = stdout(&cli(&["info", s(&file)]));
    assert!(info.contains("Sections (2D shapes):"), "{info}");
    assert!(info.contains("edge 2 (arc), length 62.8319 mm"), "{info}");
    assert!(
        info.contains("Edge group 10: 'Pulled end' = edges 5"),
        "{info}"
    );
    assert!(info.contains("Type: 2D plane stress"), "{info}");
}

#[test]
fn section_command_lists_the_edges() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let file = build_example(dir.path(), "tube_setup.json");
    for name in ["Wall", "3"] {
        let output = cli(&["section", s(&file), name]);
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        let text = stdout(&output);
        assert!(
            text.contains("edge 1 (straight), length 100 mm, middle at (20 mm, 0 mm, 50 mm)"),
            "{text}"
        );
        assert!(text.contains("edge 2 (straight), length 20 mm"), "{text}");
        assert_eq!(text.matches("edge ").count(), 4, "{text}");
    }
    let output = cli(&["section", s(&file), "Nope"]);
    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains("no section called 'Nope'. It has: 'Wall'."),
        "{}",
        stderr(&output)
    );
}

#[test]
fn undo_of_the_2d_study_is_one_step() {
    // Session level: no Gmsh needed (the edges are given).
    use simplesim_core::*;
    let mut session = Session::new(Project::new("T"));
    session
        .apply(Command::AddPart {
            name: "P".into(),
            step: StepFile::new("p.step", vec![1, 2, 3]),
            faces: Vec::new(),
            edges: Vec::new(),
        })
        .unwrap();
    let before = session.project().clone();
    session
        .apply(Command::NewStudy2d {
            name: "Tube".into(),
            dimension: Dimension::Axisymmetric,
            part: PartId(1),
            section_name: "Wall".into(),
            source: SectionSource::Plane {
                origin: Vec3::new(0.0, 0.0, 0.0),
                normal: Vec3::new(0.0, 1.0, 0.0),
            },
            axes: InPlaneAxes {
                u: Vec3::new(1.0, 0.0, 0.0),
                v: Vec3::new(0.0, 0.0, 1.0),
            },
            axis: Some(Axis {
                origin: Vec3::new(0.0, 0.0, 0.0),
                direction: Vec3::new(0.0, 0.0, 1.0),
            }),
            edges: Vec::new(),
        })
        .unwrap();
    assert_eq!(session.project().sections.len(), 1);
    assert_eq!(session.project().studies.len(), 1);
    assert!(session.undo().is_some());
    assert_eq!(
        *session.project(),
        before,
        "one undo removes section and study"
    );
    assert!(
        session.undo().is_some(),
        "next undo is the part, not the study"
    );
    assert!(session.project().parts.is_empty());
}

#[test]
fn undo_step_in_a_script_removes_the_2d_study() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("u.ssim");
    assert_eq!(code(&cli(&["new", s(&file)])), 0);
    let mut steps: Vec<Value> =
        serde_json::from_str(&fs::read_to_string(examples().join("tube_setup.json")).unwrap())
            .unwrap();
    steps.truncate(4);
    steps.push(json!({ "step": "undo" }));
    let script = dir.path().join("steps.json");
    fs::write(&script, serde_json::to_string(&steps).unwrap()).unwrap();
    fs::copy(examples().join("tube.step"), dir.path().join("tube.step")).unwrap();
    let output = cli(&["run", s(&file), s(&script)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let project = simplesim_core::file::open(&file).unwrap();
    assert!(project.sections.is_empty());
    assert!(project.studies.is_empty());
    assert_eq!(project.parts.len(), 1);
}

/// Runs the first steps of the tube example, then `extra`, on a new project; returns the
/// output of `run`.
fn run_tube_with(extra: Value) -> (Output, TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("e.ssim");
    assert_eq!(code(&cli(&["new", s(&file)])), 0);
    let mut steps: Vec<Value> =
        serde_json::from_str(&fs::read_to_string(examples().join("tube_setup.json")).unwrap())
            .unwrap();
    steps.truncate(3); // name, part, material
    steps.push(extra);
    let script = dir.path().join("steps.json");
    fs::write(&script, serde_json::to_string(&steps).unwrap()).unwrap();
    fs::copy(examples().join("tube.step"), dir.path().join("tube.step")).unwrap();
    let output = cli(&["run", s(&file), s(&script)]);
    (output, dir, file)
}

fn tube_step(patch: Value) -> Value {
    let mut step = json!({
        "step": "new_study_2d", "name": "T", "dimension": { "type": "axisymmetric" },
        "part": 1, "section_name": "Wall", "axis": "z"
    });
    for (key, value) in patch.as_object().unwrap() {
        step[key] = value.clone();
    }
    step
}

#[test]
fn a_bad_axis_is_explained_in_plain_english() {
    if !gmsh_ready() {
        return;
    }
    let (output, _dir, file) = run_tube_with(tube_step(json!({ "axis": "w" })));
    assert_eq!(code(&output), 1);
    let err = stderr(&output);
    assert!(
        err.contains("error in step 4: 'w' is not an axis."),
        "{err}"
    );
    assert!(err.contains("Nothing was saved."), "{err}");
    let project = simplesim_core::file::open(&file).unwrap();
    assert!(project.parts.is_empty(), "nothing saved");

    let (output, ..) = run_tube_with(tube_step(json!({ "axis": { "face": 1 } })));
    assert_eq!(
        code(&output),
        0,
        "tube face 1 is round: {}",
        stderr(&output)
    );
    let (output, ..) = run_tube_with(tube_step(json!({ "axis": { "face": 99 } })));
    assert!(
        stderr(&output).contains("no face number 99"),
        "{}",
        stderr(&output)
    );
    let (output, ..) = run_tube_with(tube_step(json!({ "axis": null })));
    assert!(
        stderr(&output).contains("needs the axis it spins around"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_shape_that_does_not_contain_the_axis_is_refused() {
    if !gmsh_ready() {
        return;
    }
    // A plane across the tube (z = 50) does not contain the axis.
    let (output, ..) = run_tube_with(tube_step(json!({
        "source": { "type": "plane", "origin": { "x": 0, "y": 0, "z": 50 }, "normal": { "x": 0, "y": 0, "z": 1 } },
        "axes": { "u": { "x": 1, "y": 0, "z": 0 }, "v": { "x": 0, "y": 1, "z": 0 } }
    })));
    assert_eq!(code(&output), 1);
    let err = stderr(&output);
    assert!(err.starts_with("error in step 4: "), "{err}");
    assert!(err.contains("The 2D shape crosses the axis."), "{err}");
}

#[test]
fn an_edge_that_is_not_in_the_section_is_refused() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let file = build_example(dir.path(), "tube_setup.json");
    let script = dir.path().join("more.json");
    fs::write(
        &script,
        serde_json::to_string(&json!([{
            "command": "add_fixture", "study": 4, "name": "Bad",
            "target": { "type": "edges", "section": 3, "edges": [99] },
            "kind": { "type": "fixed" }
        }]))
        .unwrap(),
    )
    .unwrap();
    let before = fs::read(&file).unwrap();
    let output = cli(&["run", s(&file), s(&script)]);
    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains("Fixture 'Bad' uses edge 99, which is not on section 'Wall'."),
        "{}",
        stderr(&output)
    );
    assert_eq!(fs::read(&file).unwrap(), before, "nothing saved");
}
