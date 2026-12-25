#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The examples with a shell and with beams (0.9.6, #374): each runs as in the window and is
//! checked against an answer that was not worked out by the shell or beam calculation. The
//! tolerances were chosen before the first run: 2 % for the frame, 5 % for the bracket.
//! Needs Gmsh; skipped with a note when it is missing, unless `SIMPLESIM_REQUIRE_GMSH=1`.

use std::path::Path;

use simplesim_core::Project;
use simplesim_core::run::{RunControl, RunResults};

fn gmsh() -> bool {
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

fn example(id: &str) -> Project {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(format!("{id}.ssim"));
    simplesim_core::file::open(&path).unwrap()
}

fn run(project: &Project) -> RunResults {
    let results = simplesim_solver::adaptive::run(
        project,
        project.studies[0].id,
        &simplesim_mesh::GmshMesher,
        &RunControl::new(),
    )
    .unwrap();
    assert!(results.checks.all_ok(), "{:?}", results.checks.lines());
    results
}

fn largest_movement(results: &RunResults) -> f64 {
    results
        .displacement_magnitude()
        .into_iter()
        .fold(0.0, f64::max)
}

fn within(value: f64, expected: f64, share: f64, what: &str) {
    println!(
        "EXAMPLE {what}: {value:.4}, reference {expected:.4}, {:+.2} %",
        100.0 * (value / expected - 1.0)
    );
    assert!(
        (value / expected - 1.0).abs() <= share,
        "{what}: {value}, reference {expected}"
    );
}

/// The example must open with no warning in Simple mode.
fn no_warnings(results: &RunResults) {
    let thin = results.thin.as_deref().expect("a shell or beam result");
    assert!(
        thin.simple_mode_warnings().is_empty(),
        "{:?}",
        thin.simple_mode_warnings()
    );
}

/// The stand is two equal portals with fixed feet, each with an even load on its top tube.
/// The rails that join them carry nothing, because both portals move alike.
///
/// Portal with fixed feet, span L, height h, the same section everywhere, even load w: the
/// moment at the top corners is M = w L² / (6 (2 + h/L)) (slope-deflection method: R. C.
/// Hibbeler, *Structural Analysis*, chapter "Displacement method of analysis: slope-
/// deflection equations"; also A. Kleinlogel, *Rigid Frame Formulas*, 1952, two-legged
/// frame with fixed feet). The leg carries the force w L / 2, so the highest stress, at the
/// top of a leg, is M c / I + (w L / 2) / A (R. G. Budynas, J. K. Nisbett, *Shigley's
/// Mechanical Engineering Design*, 10th ed., eq. 3-24). The middle of the top tube moves down
/// by 5 w L⁴ / (384 E I) − M L² / (8 E I) (superposition, Shigley table A-9), plus the
/// shear part w L² / (8 G Aₛ) with Aₛ the two walls along the load (S. P. Timoshenko,
/// J. M. Gere, *Mechanics of Materials*, "Deflections due to shear"), plus the shortening of
/// the legs (w L / 2) h / (E A).
#[test]
fn the_tube_frame_matches_the_hand_calculation() {
    if !gmsh() {
        return;
    }
    let project = example("tube-frame");
    let results = run(&project);

    // mm, N, MPa; steel AISI 1020 of the library.
    let (l, h, w) = (1000.0_f64, 500.0, 4000.0 / 2.0 / 1000.0);
    let (b, t) = (30.0_f64, 3.0);
    let (e, nu) = (200_000.0, 0.29);
    let area = b * b - (b - 2.0 * t).powi(2);
    let inertia = (b.powi(4) - (b - 2.0 * t).powi(4)) / 12.0;
    let shear_area = 2.0 * t * (b - t);
    let shear_modulus = e / (2.0 * (1.0 + nu));
    let corner = w * l * l / (6.0 * (2.0 + h / l));
    let leg_force = w * l / 2.0;

    let stress = corner * (b / 2.0) / inertia + leg_force / area;
    let movement = 5.0 * w * l.powi(4) / (384.0 * e * inertia)
        - corner * l * l / (8.0 * e * inertia)
        + w * l * l / (8.0 * shear_modulus * shear_area)
        + leg_force * h / (e * area);

    within(results.highest_von_mises(), stress, 0.02, "frame stress");
    within(largest_movement(&results), movement, 0.02, "frame movement");
    no_warnings(&results);
    // Well below yield (210 MPa).
    assert!(results.highest_von_mises() < 210.0 / 2.0);
}

/// The largest movement of the same bracket calculated as a solid (mm): see
/// `the_solid_bracket_of_the_reference`. Ten-node tetrahedra of 2, 1.4 and 1 mm (18 845,
/// 34 037 and 85 216 nodes) gave 0.76506, 0.76547 and 0.76872 mm: the last step changes it
/// by 0.4 %. The finest is the reference.
const SOLID_MOVEMENT: f64 = 0.7687;

/// The highest von Mises stress in the bend: the nodes within the inside corner's square,
/// x and z up to 5 mm (inside radius 3 mm and thickness 2 mm).
fn bend_stress(results: &RunResults) -> f64 {
    (results.mesh.nodes.iter())
        .zip(&results.von_mises)
        .filter(|(p, _)| p[0] <= 5.0 + 1e-6 && p[2] <= 5.0 + 1e-6)
        .map(|(_, v)| *v)
        .fold(0.0, f64::max)
}

/// The highest stress in the bend of the solid (MPa), from the same meshes as
/// [`SOLID_MOVEMENT`]: 63.27, 61.98 and 65.11 MPa. It settles less than the movement (5 %
/// between the meshes); the finest is the reference.
const SOLID_BEND: f64 = 65.11;

#[test]
fn the_sheet_bracket_matches_the_solid_calculation() {
    if !gmsh() {
        return;
    }
    let project = example("sheet-bracket");
    let study = &project.studies[0];
    let mesh = &project.mesh_cell(study.mesh_cell).unwrap().settings;
    assert!(!mesh.draft_shells, "shells at high quality");
    assert!(project.parts[0].shell.is_some(), "a shell");

    let results = run(&project);
    within(
        largest_movement(&results),
        SOLID_MOVEMENT,
        0.05,
        "bracket movement",
    );
    no_warnings(&results);
    // Well below yield (210 MPa).
    assert!(results.highest_von_mises() < 210.0 / 1.5);
    // The tour names this one: the highest stress is at the rigidly held holes, and the
    // bend is where a real bracket is loaded most.
    within(
        bend_stress(&results),
        SOLID_BEND,
        0.05,
        "bracket bend stress",
    );
}

/// The bracket of the example as a solid, with elements of `size` mm: the same STEP file,
/// material and push, the two screw holes (faces 6 and 7) held and the top face of the
/// upright (face 10) pushed in place of the edges of the shell.
fn solid_bracket(size: f64) -> RunResults {
    let dir = tempfile::tempdir().unwrap();
    let step = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/sheet-bracket.step");
    std::fs::copy(step, dir.path().join("bracket.step")).unwrap();
    let text = format!(
        r#"[
  {{ "step": "import_step", "name": "Bracket", "path": "bracket.step" }},
  {{ "step": "add_library_material", "name": "Steel, AISI 1020 hot rolled" }},
  {{ "command": "new_study", "name": "Solid", "dimension": {{ "type": "solid3d" }}, "part": 1, "section": null }},
  {{ "command": "set_study_material", "study": 3, "material": 2 }},
  {{ "command": "set_mesh_settings", "study": 3, "settings": {{ "element": "quadratic", "size": {{ "type": "value", "size": {size} }}, "min_size": null, "curvature": null, "controls": [] }} }},
  {{ "command": "add_fixture", "study": 3, "name": "Holes held", "target": {{ "type": "faces", "part": 1, "faces": [6, 7] }}, "kind": {{ "type": "fixed" }} }},
  {{ "command": "add_load", "study": 3, "name": "Push", "target": {{ "type": "faces", "part": 1, "faces": [10] }},
    "kind": {{ "type": "force", "direction": {{ "type": "vector", "force": {{ "x": -30, "y": 0, "z": 0 }} }}, "distribution": "total" }} }}
]"#
    );
    let script = dir.path().join("solid.json");
    std::fs::write(&script, text).unwrap();
    let project = dir.path().join("solid.ssim");
    let cli = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = simplesim_cli::run(&args, &mut out, &mut err);
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
    };
    let file = project.to_str().unwrap();
    cli(&["new", file]);
    cli(&["run", file, script.to_str().unwrap()]);
    run(&simplesim_core::file::open(&project).unwrap())
}

/// Recomputes [`SOLID_MOVEMENT`]. Slow; run by hand:
/// `cargo test -p simplesim-cli --test example_thin solid -- --ignored --nocapture`.
/// `SIMPLESIM_SOLID_SIZE=1` gives one mesh only.
#[test]
#[ignore = "solves large solid meshes; run by hand"]
fn the_solid_bracket_of_the_reference() {
    if !gmsh() {
        return;
    }
    let sizes = std::env::var("SIMPLESIM_SOLID_SIZE")
        .ok()
        .and_then(|v| v.parse().ok())
        .map_or_else(|| vec![2.0, 1.4, 1.0], |v: f64| vec![v]);
    for size in sizes {
        let started = std::time::Instant::now();
        let results = solid_bracket(size);
        println!(
            "SOLID {size} mm: {} nodes, movement {:.5} mm, highest stress {:.1} MPa, \
             in the bend {:.2} MPa, {:.0} s",
            results.mesh.nodes.len(),
            largest_movement(&results),
            results.highest_von_mises(),
            bend_stress(&results),
            started.elapsed().as_secs_f64()
        );
    }
}
