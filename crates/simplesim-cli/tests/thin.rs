//! Shells and beams without the window, through the command line (issue #373): one shell study
//! and one beam study are made, run and read, and compared with beam theory and with the solver
//! called directly.
//!
//! Hand formulas (cantilever of length L with a force P at the free end): largest bending
//! stress σ = M c / I = P L c / I, movement of the end δ = P L³ / (3 E I). Budynas & Nisbett,
//! *Shigley's Mechanical Engineering Design*, 10th ed., eq. 3-24 and table A-9 case 1. With
//! Poisson's ratio 0 a plate strip held along one edge bends exactly like that beam.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use serde_json::{Value, json};
use simplesim_core::run::{RunControl, RunResults};
use simplesim_core::{
    Command, FixtureKind, ForceDirection, ForceDistribution, LoadKind, Material, MaterialId,
    MaterialSource, PartEdgeId, PartId, StudyId, Target, Vec3, file,
};

fn cli(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = simplesim_cli::run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn good(args: &[&str]) -> String {
    let (code, out, err) = cli(args);
    assert_eq!(code, 0, "{args:?}: {out}{err}");
    out
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn script(dir: &Path, project: &Path, steps: &[Value]) -> (i32, String, String) {
    let file = dir.join("steps.json");
    std::fs::write(&file, Value::from(steps.to_vec()).to_string()).unwrap();
    cli(&["run", text(project), text(&file)])
}

fn ran(dir: &Path, project: &Path, steps: &[Value]) -> String {
    let (code, out, err) = script(dir, project, steps);
    assert_eq!(code, 0, "{out}{err}");
    out
}

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err());
    false
}

fn command(c: Command) -> Value {
    serde_json::to_value(c).unwrap()
}

/// The first number after `label` in `text`.
fn number(text: &str, label: &str) -> f64 {
    let at = text
        .find(label)
        .unwrap_or_else(|| panic!("no '{label}' in {text}"));
    text[at + label.len()..]
        .split_whitespace()
        .next()
        .unwrap()
        .trim_end_matches([';', ','])
        .parse()
        .unwrap()
}

fn close(v: f64, expected: f64, share: f64, what: &str) {
    assert!(
        (v - expected).abs() <= share * expected.abs(),
        "{what}: {v}, expected {expected}"
    );
}

/// The steel of the hand formulas (Poisson's ratio 0), as commands on the first study.
fn steel(project: &Path) -> Vec<Value> {
    let p = file::open(project).unwrap();
    let study = p.studies[0].id;
    // The id the new material gets.
    let id = MaterialId(p.next_id);
    vec![
        command(Command::AddMaterial {
            material: Material {
                id: MaterialId(0),
                name: "Test steel".into(),
                youngs_modulus: 210_000.0,
                poisson_ratio: 0.0,
                density: 7.85e-9,
                yield_strength: Some(300.0),
                ultimate_strength: None,
                compressive_strength: None,
                orthotropic: None,
                notes: String::new(),
                source: MaterialSource::User,
            },
        }),
        command(Command::SetStudyMaterial {
            study,
            material: Some(id),
        }),
    ]
}

fn force_down(study: StudyId, newtons: f64, target: Target) -> Value {
    command(Command::AddLoad {
        study,
        name: "Push".into(),
        target,
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, 0.0, -newtons),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    })
}

fn hold(study: StudyId, target: Target) -> Value {
    command(Command::AddFixture {
        study,
        name: "Held".into(),
        target,
        kind: FixtureKind::Fixed,
    })
}

fn direct(project: &Path) -> RunResults {
    let project = file::open(project).unwrap();
    simplesim_solver::adaptive::run(
        &project,
        project.studies[0].id,
        &simplesim_mesh::GmshMesher,
        &RunControl::new(),
    )
    .unwrap()
}

#[test]
fn a_shell_study_is_made_run_and_read() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let step = dir.join("strip.step");
    let surface = "Rectangle(1) = {0, 0, 0, 100, 20};";
    std::fs::write(
        &step,
        simplesim_mesh::testing::cad_of_script(surface, "step").unwrap(),
    )
    .unwrap();
    let listed = good(&["bodies", text(&step)]);
    assert!(listed.contains("Surfaces: 1 surface"), "{listed}");
    let project = dir.join("strip.ssim");
    good(&["import", text(&step), text(&project)]);

    let p = file::open(&project).unwrap();
    let (study, part) = (p.studies[0].id, PartId(p.parts[0].id.0));
    let edge = |x: f64| -> PartEdgeId {
        (p.parts[0].edges.iter())
            .find(|e| (e.midpoint.x - x).abs() < 1e-6)
            .unwrap()
            .id
    };
    let on = |x: f64| Target::PartEdges {
        part,
        edges: vec![edge(x)],
    };
    let mut steps = steel(&project);
    steps.push(json!({"step": "set_shell", "thickness": {"value": 2, "unit": "mm"}}));
    steps.push(hold(study, on(0.0)));
    steps.push(force_down(study, 10.0, on(100.0)));
    ran(dir, &project, &steps);

    let info = good(&["info", text(&project)]);
    assert!(info.contains("face 1 2 mm"), "{info}");
    let solved = good(&["solve", text(&project)]);
    // σ = 6 P L / (b t²) = 75 MPa; δ = P L³ / (3 E b t³/12) = 1.190 mm.
    let stress = number(&solved, "Maximum von Mises stress:");
    close(stress, 75.0, 0.03, "stress");
    close(
        number(&solved, "Maximum displacement:"),
        1.1905,
        0.01,
        "movement",
    );
    for label in ["  top:", "  middle:", "  bottom:", "Higher of both sides:"] {
        assert!(solved.contains(label), "{label}: {solved}");
    }
    close(
        number(&solved, "Higher of both sides:"),
        75.0,
        0.03,
        "sides",
    );
    close(stress, direct(&project).highest_von_mises(), 1e-6, "solver");

    let report = dir.join("strip.pdf");
    good(&["report", text(&project), text(&report)]);
    assert!(std::fs::read(&report).unwrap().starts_with(b"%PDF"));
}

#[test]
fn a_beam_study_is_made_run_and_read() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let project = dir.join("beam.ssim");
    good(&["new", text(&project)]);
    ran(
        dir,
        &project,
        &[
            json!({"step": "add_cross_section", "name": "Bar",
                "shape": {"type": "rectangle", "height": 20, "width": 10, "unit": "mm"}}),
            json!({"step": "add_frame", "section": "Bar",
                "points": [{"x": 0, "unit": "mm"}, {"x": 1000, "unit": "mm"}]}),
        ],
    );
    let p = file::open(&project).unwrap();
    let (study, frame) = (p.studies[0].id, p.frames[0].id);
    let end = |n: u32| Target::BeamPoints {
        frame,
        points: vec![simplesim_core::BeamPointId(n)],
    };
    let mut steps = steel(&project);
    steps.push(hold(study, end(1)));
    steps.push(force_down(study, 100.0, end(2)));
    ran(dir, &project, &steps);

    let info = good(&["info", text(&project)]);
    assert!(info.contains("beam 1: points 1 to 2, Bar"), "{info}");
    let solved = good(&["solve", text(&project)]);
    // σ = P L c / I = 100·1000·10 / (10·20³/12) = 150 MPa; δ = P L³ / (3 E I) = 23.81 mm.
    let stress = number(&solved, "Maximum von Mises stress:");
    close(stress, 150.0, 0.005, "stress");
    close(
        number(&solved, "Maximum displacement:"),
        23.81,
        0.005,
        "movement",
    );
    assert!(solved.contains("At end a: pull"), "{solved}");
    close(stress, direct(&project).highest_von_mises(), 1e-6, "solver");
    let along = good(&["results", text(&project), "beam:Frame 1:1"]);
    close(number(&along, "highest von Mises"), 150.0, 0.005, "along");
    good(&["report", text(&project), text(&dir.join("beam.pdf"))]);

    // A 2D study refuses beams, with the whole reason, and nothing is saved.
    let step = dir.join("block.step");
    std::fs::write(
        &step,
        simplesim_mesh::testing::box_step([50.0, 40.0, 10.0]).unwrap(),
    )
    .unwrap();
    let before = std::fs::read(&project).unwrap();
    let (code, out, err) = script(
        dir,
        &project,
        &[
            json!({"step": "import_step", "name": "Block", "path": "block.step"}),
            json!({"step": "new_study_2d", "name": "Flat", "part": p.next_id + 3,
                "dimension": {"type": "plane_strain"},
                "source": {"type": "plane", "origin": {"x": 0, "y": 0, "z": 5},
                    "normal": {"x": 0, "y": 0, "z": 1}}}),
            json!({"step": "set_study_frames", "study": "Flat", "frames": ["Frame 1"]}),
        ],
    );
    assert_ne!(code, 0, "{out}");
    assert!(err.contains("beams only work in 3D"), "{out}{err}");
    assert_eq!(std::fs::read(&project).unwrap(), before);
}
