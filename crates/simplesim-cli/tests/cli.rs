#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Runs the real `simplesim-cli` binary and checks its output, exit codes and files.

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

/// Writes a script file and returns its path.
fn write_script(dir: &Path, steps: &Value) -> PathBuf {
    let path = dir.join("steps.json");
    fs::write(&path, serde_json::to_string_pretty(steps).unwrap()).unwrap();
    path
}

/// The real bracket STEP file that ships with the examples (needs Gmsh to read).
fn example_step() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/bracket.step")
}

/// Copies the real bracket STEP file into `dir` and returns its path.
fn write_step(dir: &Path) -> PathBuf {
    let path = dir.join("bracket.step");
    fs::copy(example_step(), &path).unwrap();
    path
}

fn steel() -> Value {
    json!({
        "id": 0,
        "name": "Steel",
        "youngs_modulus": 200000,
        "poisson_ratio": 0.3,
        "density": 7.85e-9,
        "yield_strength": 250,
        "ultimate_strength": 400,
        "notes": "",
        "source": { "type": "user" }
    })
}

/// Creates an empty project file in `dir` and returns its path.
fn new_project(dir: &Path, file: &str) -> PathBuf {
    let path = dir.join(file);
    let output = cli(&["new", s(&path)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    path
}

#[test]
fn new_creates_a_project_that_opens_with_the_given_name() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("bracket.ssim");
    let output = cli(&["new", s(&file), "--name", "Bracket arm"]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let project = simplesim_core::file::open(&file).unwrap();
    assert_eq!(project.name, "Bracket arm");

    let again = cli(&["new", s(&file)]);
    assert_eq!(code(&again), 1);
    assert!(
        stderr(&again).contains("File already exists"),
        "{}",
        stderr(&again)
    );
}

#[test]
fn new_without_name_uses_the_file_name() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("arm.ssim");
    assert_eq!(code(&cli(&["new", s(&file)])), 0);
    assert_eq!(simplesim_core::file::open(&file).unwrap().name, "arm");
}

#[test]
fn run_builds_a_full_setup_and_keeps_the_step_bytes() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project_file = new_project(dir.path(), "bracket.ssim");
    write_step(dir.path());
    let script = write_script(
        dir.path(),
        &json!([
            { "step": "import_step", "name": "Bracket", "path": "bracket.step" },
            { "command": "add_material", "material": steel() },
            { "command": "new_study", "name": "Static 1", "dimension": { "type": "solid3d" }, "part": 1, "section": null },
            { "command": "set_study_material", "study": 3, "material": 2 },
            { "command": "add_fixture", "study": 3, "name": "Base", "target": { "type": "body" }, "kind": { "type": "fixed" } },
            { "command": "add_load", "study": 3, "name": "Push", "target": { "type": "body" },
              "kind": { "type": "force", "direction": { "type": "vector", "force": { "x": 0, "y": 0, "z": -100 } }, "distribution": "total" } }
        ]),
    );

    let output = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).contains("ok: Add part 'Bracket' (new ids: 1)"));

    let project = simplesim_core::file::open(&project_file).unwrap();
    assert_eq!(project.parts.len(), 1);
    assert_eq!(project.parts[0].name, "Bracket");
    assert_eq!(project.parts[0].step.file_name, "bracket.step");
    assert_eq!(
        project.parts[0].step.bytes.as_slice(),
        fs::read(example_step()).unwrap().as_slice()
    );
    assert!(project.parts[0].faces.len() > 10);
    assert_eq!(project.materials[0].name, "Steel");
    assert_eq!(project.studies.len(), 1);
    let study = &project.studies[0];
    assert_eq!(study.name, "Static 1");
    assert_eq!(study.part, Some(project.parts[0].id));
    let material_cell = project.material_cell(study.material_cell).unwrap();
    assert_eq!(material_cell.material, Some(project.materials[0].id));
    assert_eq!(
        project
            .fixture_cell(study.fixture_cell)
            .unwrap()
            .fixtures
            .len(),
        1
    );
    assert_eq!(project.load_cell(study.load_cell).unwrap().loads.len(), 1);
    assert!(project.validate().is_empty());
}

#[test]
fn undo_and_redo_steps_change_the_saved_project() {
    let dir = TempDir::new().unwrap();
    let project_file = new_project(dir.path(), "undo.ssim");
    let script = write_script(
        dir.path(),
        &json!([
            { "command": "set_project_name", "name": "A" },
            { "command": "set_project_name", "name": "B" },
            { "step": "undo" },
            { "step": "undo" },
            { "step": "redo" }
        ]),
    );
    let output = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert!(stdout(&output).contains("ok: Undo:"));
    assert!(stdout(&output).contains("ok: Redo:"));
    assert_eq!(simplesim_core::file::open(&project_file).unwrap().name, "A");
}

#[test]
fn undo_with_nothing_to_undo_fails_and_saves_nothing() {
    let dir = TempDir::new().unwrap();
    let project_file = new_project(dir.path(), "empty.ssim");
    let before = fs::read(&project_file).unwrap();
    let script = write_script(dir.path(), &json!([{ "step": "undo" }]));
    let output = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&output), 1);
    assert!(stderr(&output).contains("error in step 1: There is nothing to undo."));
    assert_eq!(fs::read(&project_file).unwrap(), before);
}

#[test]
fn a_failing_step_stops_the_run_and_leaves_the_file_unchanged() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project_file = new_project(dir.path(), "fail.ssim");
    write_step(dir.path());
    // Step 3 deletes the part that study 2 uses, so it must be refused.
    let script = write_script(
        dir.path(),
        &json!([
            { "step": "import_step", "name": "Bracket", "path": "bracket.step" },
            { "command": "new_study", "name": "Static 1", "dimension": { "type": "solid3d" }, "part": 1, "section": null },
            { "command": "delete", "id": 1 }
        ]),
    );
    let before = fs::read(&project_file).unwrap();
    let output = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&output), 1);
    let errors = stderr(&output);
    assert!(errors.contains("error in step 3:"), "{errors}");
    assert!(errors.contains("is used by study 'Static 1'"), "{errors}");
    assert_eq!(fs::read(&project_file).unwrap(), before);
}

#[test]
fn out_writes_a_new_file_and_leaves_the_input_unchanged() {
    let dir = TempDir::new().unwrap();
    let input = new_project(dir.path(), "input.ssim");
    let other = dir.path().join("other.ssim");
    let before = fs::read(&input).unwrap();
    let script = write_script(
        dir.path(),
        &json!([{ "command": "add_material", "material": steel() }]),
    );
    let output = cli(&["run", s(&input), s(&script), "--out", s(&other)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(fs::read(&input).unwrap(), before);
    let saved = simplesim_core::file::open(&other).unwrap();
    assert_eq!(saved.materials.len(), 1);
    assert_eq!(saved.materials[0].name, "Steel");
}

#[test]
fn info_prints_the_project_part_and_study_names() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project_file = new_project(dir.path(), "info.ssim");
    write_step(dir.path());
    let script = write_script(
        dir.path(),
        &json!([
            { "command": "set_project_name", "name": "Bracket arm" },
            { "step": "import_step", "name": "Bracket", "path": "bracket.step" },
            { "command": "new_study", "name": "Static 1", "dimension": { "type": "solid3d" }, "part": 1, "section": null }
        ]),
    );
    assert_eq!(code(&cli(&["run", s(&project_file), s(&script)])), 0);
    let output = cli(&["info", s(&project_file)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Project: Bracket arm"), "{text}");
    assert!(text.contains("Bracket ("), "{text}");
    assert!(!text.contains("(0 faces"), "{text}");
    assert!(text.contains("STEP file bracket.step)"), "{text}");
    assert!(text.contains("Static 1"), "{text}");
    assert!(text.contains("Problems: none"), "{text}");
}

#[test]
fn usage_errors_exit_with_code_2_and_show_usage() {
    let unknown = cli(&["frobnicate"]);
    assert_eq!(code(&unknown), 2);
    assert!(stderr(&unknown).contains("Usage:"));

    let missing = cli(&["new"]);
    assert_eq!(code(&missing), 2);
    assert!(stderr(&missing).contains("Usage:"));

    let short_run = cli(&["run", "only-one.ssim"]);
    assert_eq!(code(&short_run), 2);
    assert!(stderr(&short_run).contains("Usage:"));
}

#[test]
fn no_arguments_and_help_print_usage_and_succeed() {
    let none = cli(&[]);
    assert_eq!(code(&none), 0);
    assert!(stdout(&none).contains("Usage:"));

    let help = cli(&["help"]);
    assert_eq!(code(&help), 0);
    assert!(stdout(&help).contains("simplesim-cli run"));
}

#[test]
fn version_prints_the_name_and_version() {
    let output = cli(&["--version"]);
    assert_eq!(code(&output), 0);
    assert_eq!(
        stdout(&output),
        format!("simplesim-cli {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_script_step_is_reported_before_anything_runs() {
    let dir = TempDir::new().unwrap();
    let project_file = new_project(dir.path(), "unknown.ssim");
    let before = fs::read(&project_file).unwrap();
    let script = write_script(
        dir.path(),
        &json!([
            { "command": "set_project_name", "name": "Changed" },
            { "step": "explode" }
        ]),
    );
    let output = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&output), 1);
    assert!(stderr(&output).contains("Step 2 is not a known command"));
    assert_eq!(fs::read(&project_file).unwrap(), before);
}

#[test]
fn example_script_builds_the_bracket_project() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project_file = new_project(dir.path(), "example.ssim");
    let out_file = dir.path().join("bracket_out.ssim");
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let script = examples.join("bracket_setup.json");

    let output = cli(&["run", s(&project_file), s(&script), "--out", s(&out_file)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));

    let project = simplesim_core::file::open(&out_file).unwrap();
    assert_eq!(project.name, "Bracket");
    assert_eq!(project.parts[0].name, "Bracket");
    assert_eq!(project.studies[0].name, "Static 1");
    let source = fs::read(examples.join("bracket.step")).unwrap();
    assert_eq!(project.parts[0].step.bytes.as_slice(), source.as_slice());
    assert!(project.parts[0].faces.len() > 10);
    assert!(project.validate().is_empty());
}

/// True if Gmsh is usable; otherwise prints a note (or panics when it is required).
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

fn bracket_step() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../simplesim-mesh/tests/data/bracket.step")
}

#[test]
fn import_makes_a_project_with_faces_and_a_study() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project = dir.path().join("bracket.ssim");
    let o = cli(&["import", s(&bracket_step()), s(&project)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("faces"), "{}", stdout(&o));
    let p = simplesim_core::file::open(&project).unwrap();
    assert_eq!(p.parts.len(), 1);
    assert!(p.parts[0].faces.len() > 10);
    assert_eq!(p.parts[0].name, "bracket");
    assert_eq!(p.studies.len(), 1);
    assert_eq!(p.studies[0].part, Some(p.parts[0].id));
    // Refuses to overwrite.
    let again = cli(&["import", s(&bracket_step()), s(&project)]);
    assert_eq!(code(&again), 1);
}

#[test]
fn script_import_step_reads_the_same_faces_as_import() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let by_import = dir.path().join("import.ssim");
    let o = cli(&["import", s(&bracket_step()), s(&by_import)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));

    let project_file = new_project(dir.path(), "script.ssim");
    write_step(dir.path());
    let script = write_script(
        dir.path(),
        &json!([{ "step": "import_step", "name": "bracket", "path": "bracket.step" }]),
    );
    let o = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));

    let by_import = simplesim_core::file::open(&by_import).unwrap();
    let by_script = simplesim_core::file::open(&project_file).unwrap();
    let import_faces = &by_import.parts[0].faces;
    let script_faces = &by_script.parts[0].faces;
    assert!(script_faces.len() > 10);
    assert_eq!(script_faces.len(), import_faces.len());
    assert_eq!(script_faces, import_faces);
}

#[test]
fn script_import_of_a_bad_file_stops_and_saves_nothing() {
    let dir = TempDir::new().unwrap();
    let project_file = new_project(dir.path(), "bad.ssim");
    let before = fs::read(&project_file).unwrap();
    fs::write(dir.path().join("bracket.step"), "hello").unwrap();
    let script = write_script(
        dir.path(),
        &json!([
            { "command": "set_project_name", "name": "Changed" },
            { "step": "import_step", "name": "Bracket", "path": "bracket.step" }
        ]),
    );
    let output = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&output), 1);
    let errors = stderr(&output);
    assert!(errors.contains("error in step 2:"), "{errors}");
    assert!(errors.contains("Nothing was saved."), "{errors}");
    assert_eq!(fs::read(&project_file).unwrap(), before);
}

#[test]
fn import_of_a_bad_file_fails_in_plain_english() {
    let dir = TempDir::new().unwrap();
    let bad = dir.path().join("notes.txt");
    fs::write(&bad, "hello").unwrap();
    let o = cli(&["import", s(&bad), s(&dir.path().join("x.ssim"))]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("STEP and IGES"), "{}", stderr(&o));
    assert!(!dir.path().join("x.ssim").exists());
    let usage = cli(&["import", s(&bad)]);
    assert_eq!(code(&usage), 2);
}

#[test]
fn gmsh_reports_its_version() {
    if !gmsh_ready() {
        return;
    }
    let o = cli(&["gmsh"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("Gmsh 4.13.1"), "{}", stdout(&o));
}

/// A 100 × 20 × 10 mm steel box, fixed at x = 0, 1000 N in +X on the x = 100 face.
fn box_project(dir: &Path, quadratic: bool) -> PathBuf {
    use simplesim_core::*;
    let bytes = simplesim_mesh::testing::box_step([100.0, 20.0, 10.0]).unwrap();
    let part = simplesim_mesh::import_cad("box.step", &bytes).unwrap();
    let face_with_normal = |nx: f64| {
        part.faces
            .iter()
            .find(|f| f.normal.is_some_and(|n| (n.x - nx).abs() < 1e-9))
            .unwrap()
            .id
    };
    let (min_x, max_x) = (face_with_normal(-1.0), face_with_normal(1.0));
    let mut s = Session::new(Project::new("Box"));
    let part_id = PartId(
        s.apply(Command::AddPart {
            name: "Box".into(),
            step: StepFile::new("box.step", bytes),
            faces: part.faces.clone(),
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    let study = StudyId(
        s.apply(Command::NewStudy {
            name: "Study 1".into(),
            dimension: Dimension::Solid3d,
            part: Some(part_id),
            section: None,
        })
        .unwrap()
        .created[0],
    );
    let steel = MaterialId(
        s.apply(Command::AddMaterial {
            material: Material {
                orthotropic: None,
                id: MaterialId(0),
                name: "Steel".into(),
                youngs_modulus: 200_000.0,
                poisson_ratio: 0.3,
                density: 7.85e-9,
                yield_strength: Some(250.0),
                ultimate_strength: None,
                compressive_strength: None,
                notes: String::new(),
                source: MaterialSource::User,
            },
        })
        .unwrap()
        .created[0],
    );
    s.apply(Command::SetStudyMaterial {
        study,
        material: Some(steel),
    })
    .unwrap();
    s.apply(Command::AddFixture {
        study,
        name: "Wall".into(),
        target: Target::Faces {
            part: part_id,
            faces: vec![min_x],
        },
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    s.apply(Command::AddLoad {
        study,
        name: "Pull".into(),
        target: Target::Faces {
            part: part_id,
            faces: vec![max_x],
        },
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(1000.0, 0.0, 0.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();
    if quadratic {
        s.apply(Command::SetMeshSettings {
            study,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                ..MeshSettings::default()
            },
        })
        .unwrap();
    }
    let path = dir.join(if quadratic { "box10.ssim" } else { "box4.ssim" });
    simplesim_core::file::save(s.project(), &path).unwrap();
    path
}

/// Reads "Label: (x, y, z) N" from the solve output.
fn vector_line(text: &str, label: &str) -> [f64; 3] {
    let line = text.lines().find(|l| l.starts_with(label)).unwrap();
    let inside = &line[line.find('(').unwrap() + 1..line.find(')').unwrap()];
    let v: Vec<f64> = inside
        .split(',')
        .map(|x| x.trim().parse().unwrap())
        .collect();
    [v[0], v[1], v[2]]
}

#[test]
fn solve_runs_a_study_and_balances_forces() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    for quadratic in [false, true] {
        let path = box_project(dir.path(), quadratic);
        let o = cli(&["solve", s(&path)]);
        assert_eq!(code(&o), 0, "{}", stderr(&o));
        let text = stdout(&o);
        assert!(
            text.contains(if quadratic { "Tet10" } else { "Tet4" }),
            "{text}"
        );
        let applied = vector_line(&text, "Applied load total");
        let reaction = vector_line(&text, "Reaction total");
        assert!((applied[0] - 1000.0).abs() < 1e-6, "{text}");
        for k in 0..3 {
            assert!((applied[k] + reaction[k]).abs() < 1e-3, "{text}");
        }
        let vm_line = text
            .lines()
            .find(|l| l.starts_with("Maximum von Mises"))
            .unwrap();
        assert!(!vm_line.contains(" 0.000000 MPa"), "{text}");
        assert!(text.contains("Minimum factor of safety"), "{text}");
        assert!(text.contains("Largest principal stress P1:"), "{text}");
        assert!(text.contains("Smallest principal stress P3:"), "{text}");
        assert!(text.contains("\u{2713} Forces balance ("), "{text}");
        assert!(
            text.contains("\u{2713} Solver answer is accurate"),
            "{text}"
        );
    }
}

/// The bracket example set up and solved (issue #68): the base is fixed and the top face of
/// the upright is pushed down, so the part is really loaded. Statics: the reaction is +100 N
/// and its moment about the origin -(r x F) with r = (4, 20, 60), the middle of the top face.
/// The upright is a column of 8 x 40 mm between the base plate (z = 8) and the top (z = 60);
/// its hole makes it softer, so the top moves down by more than F L / (E A) and the highest
/// stress is above F / A.
#[test]
fn the_bracket_example_is_set_up_and_solved() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project = new_project(dir.path(), "bracket.ssim");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/bracket_setup.json");
    let o = cli(&["run", s(&project), s(&script)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));

    let saved = simplesim_core::file::open(&project).unwrap();
    let face = |target: &simplesim_core::Target| {
        let simplesim_core::Target::Faces { part, faces } = target else {
            panic!("not on faces: {target:?}");
        };
        assert_eq!(faces.len(), 1);
        let part = saved.part(*part).unwrap();
        part.faces.iter().find(|f| f.id == faces[0]).unwrap()
    };
    let base = face(&saved.fixture_cells[0].fixtures[0].target);
    assert!(base.centroid.z.abs() < 1e-9 && base.normal.unwrap().z < -0.999);
    let top = face(&saved.load_cells[0].loads[0].target);
    assert!((top.centroid.z - 60.0).abs() < 1e-9 && top.normal.unwrap().z > 0.999);

    let o = cli(&["solve", s(&project)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    let near = |got: [f64; 3], want: [f64; 3]| {
        for k in 0..3 {
            assert!((got[k] - want[k]).abs() < 1e-3, "{got:?} {want:?} {text}");
        }
    };
    near(vector_line(&text, "Applied load total"), [0.0, 0.0, -100.0]);
    near(vector_line(&text, "Reaction total"), [0.0, 0.0, 100.0]);
    let own = text.lines().find(|l| l.starts_with("  Base:")).unwrap();
    let moment = own.split("moment ").nth(1).unwrap();
    near(vector_line(moment, ""), [2000.0, -400.0, 0.0]);
    let number = |label: &str| -> f64 {
        let line = text.lines().find(|l| l.starts_with(label)).unwrap();
        let value = line[label.len()..].split_whitespace().next().unwrap();
        value.parse().unwrap()
    };
    let area = 8.0 * 40.0;
    assert!(number("Maximum displacement:") > 100.0 * 52.0 / (200_000.0 * area));
    assert!(number("Maximum von Mises stress:") > 100.0 / area);
}

/// A study of two parts with a sliding joint and a tightened bolt, from the command line: it
/// is solved as one, and every note about its approximations is printed.
#[test]
fn an_assembly_is_solved_with_its_notes() {
    if !gmsh_ready() {
        return;
    }
    use simplesim_core::assembly::*;
    use simplesim_core::*;
    let plate = |z: f64| {
        simplesim_mesh::Solid::cuboid([0.0, 0.0, z], [40.0, 40.0, 10.0]).cut(
            simplesim_mesh::Solid::cylinder([20.0, 20.0, z], [0.0, 0.0, 10.0], 4.5),
        )
    };
    let bytes = simplesim_mesh::build_step_bodies(&[plate(0.0), plate(10.0)]).unwrap();
    let bodies = simplesim_mesh::read_bodies("two.step", &bytes).unwrap();
    let mut session = Session::new(Project::new("Two"));
    let new = Command::NewStudy {
        name: "Static 1".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    };
    let study = StudyId(session.apply(new).unwrap().created[0]);
    let ticked: Vec<u32> = bodies.iter().map(|b| b.index).collect();
    let add = Command::AddBodies {
        step: StepFile::new("two.step", bytes),
        bodies: simplesim_mesh::new_bodies(session.project(), "two.step", &bodies, &ticked),
        studies: vec![study],
    };
    simplesim_mesh::apply_with_joints(&mut session, vec![add]).unwrap();
    let material: Material = serde_json::from_value(steel()).unwrap();
    let made = session.apply(Command::AddMaterial { material }).unwrap();
    let steel = MaterialId(made.created[0]);
    let set = Command::SetStudyMaterial {
        study,
        material: Some(steel),
    };
    session.apply(set).unwrap();
    let edge = |p: &Project, part: usize, z: f64| {
        let part = &p.parts[part];
        let is = |e: &&PartEdge| e.circle.is_some_and(|c| (c.centre.z - z).abs() < 1e-6);
        let edges = part.edges.iter().filter(is).map(|e| e.id).collect();
        Target::PartEdges {
            part: part.id,
            edges,
        }
    };
    let bolt = Bolt {
        head: edge(session.project(), 1, 20.0),
        end: BoltEnd::Nut {
            edge: edge(session.project(), 0, 0.0),
        },
        size: BoltSize::Metric { m: 8 },
        strength: BoltStrength::Material { material: steel },
        tightening: Tightening::Force { force: 5_000.0 },
    };
    let joint = session.project().studies[0].assembly.joints[0].clone();
    let side = |f: &&Face| f.centroid.x.abs() < 1e-6;
    let part = &session.project().parts[0];
    let fixed = Target::Faces {
        part: part.id,
        faces: part.faces.iter().filter(side).map(|f| f.id).collect(),
    };
    let steps = vec![
        Command::UpdateJoint {
            id: joint.id,
            name: joint.name.clone(),
            a: joint.a.clone(),
            b: joint.b.clone(),
            kind: JointKind::Sliding,
            gap_limit: None,
        },
        Command::AddConnector {
            study,
            name: "M8".into(),
            kind: ConnectorKind::Bolt(bolt),
        },
        Command::AddFixture {
            study,
            name: "Wall".into(),
            target: fixed,
            kind: FixtureKind::Fixed,
        },
    ];
    simplesim_mesh::apply_with_joints(&mut session, steps).unwrap();
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("two.ssim");
    simplesim_core::file::save(session.project(), &path).unwrap();
    let o = cli(&["solve", s(&path)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    println!("{text}");
    for note in [
        "Sliding joints have no friction.",
        "contact is not calculated",
        "Factor of safety of pins and bolts",
        "Forces balance",
    ] {
        assert!(text.contains(note), "{note}: {text}");
    }
}

#[test]
fn solve_prints_the_chosen_safety_criterion() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let path = box_project(dir.path(), false);
    let o = cli(&["solve", s(&path), "--criterion", "tresca"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    assert!(
        text.contains("Minimum factor of safety (Max shear stress (Tresca)):"),
        "{text}"
    );
    // The steel has no compressive strength: the brittle criterion says so.
    let o = cli(&["solve", s(&path), "--criterion", "mohr-coulomb"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(
        stdout(&o).contains("Factor of safety: not available.")
            && stdout(&o).contains("compressive strength"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn solve_explains_what_is_missing() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("empty.ssim");
    assert_eq!(code(&cli(&["new", s(&path)])), 0);
    let o = cli(&["solve", s(&path)]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("no study"), "{}", stderr(&o));
    let o = cli(&["solve", s(&path), "--study", "Nope"]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("Nope"), "{}", stderr(&o));
}

#[test]
fn solve_includes_the_weight_of_a_gravity_load() {
    if !gmsh_ready() {
        return;
    }
    use simplesim_core::*;
    let dir = TempDir::new().unwrap();
    let path = box_project(dir.path(), false);
    // The same load the app's Gravity editor makes: down, 1 g, on the whole part.
    let mut session = Session::new(simplesim_core::file::open(&path).unwrap());
    let study = session.project().studies[0].id;
    session
        .apply(Command::AddLoad {
            study,
            name: "Gravity 1 g, down".into(),
            target: Target::Body,
            kind: LoadKind::Gravity {
                acceleration: STANDARD_GRAVITY,
            },
        })
        .unwrap();
    simplesim_core::file::save(session.project(), &path).unwrap();

    let o = cli(&["solve", s(&path)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    let applied = vector_line(&text, "Applied load total");
    let reaction = vector_line(&text, "Reaction total");
    // Weight = density × volume × g = 7.85e-9 t/mm³ × 20 000 mm³ × 9806.65 mm/s² ≈ 1.5401 N.
    let weight = 7.85e-9 * 20_000.0 * STANDARD_GRAVITY.z.abs();
    assert!((applied[2] + weight).abs() < 1e-5, "{text}");
    assert!((applied[0] - 1000.0).abs() < 1e-6, "{text}");
    for k in 0..3 {
        assert!((applied[k] + reaction[k]).abs() < 1e-3, "{text}");
    }
    assert!(text.contains("\u{2713} Forces balance ("), "{text}");
}

/// Makes a project holding a 100 x 20 x 10 mm steel box (built with the OpenCASCADE
/// kernel) and returns its path.
fn measure_project(dir: &Path) -> PathBuf {
    let solid = simplesim_mesh::Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0]);
    fs::write(
        dir.join("block.step"),
        simplesim_mesh::build_step(&solid).unwrap(),
    )
    .unwrap();
    let project_file = new_project(dir, "block.ssim");
    let script = write_script(
        dir,
        &json!([
            { "step": "import_step", "name": "Block", "path": "block.step" },
            { "command": "add_material", "material": steel() },
            { "command": "new_study", "name": "Static 1", "dimension": { "type": "solid3d" }, "part": 1, "section": null },
            { "command": "set_study_material", "study": 3, "material": 2 }
        ]),
    );
    let output = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    project_file
}

#[test]
fn measure_gives_the_volume_and_mass_of_the_part() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project = measure_project(dir.path());
    let o = cli(&["measure", s(&project)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    assert!(text.contains("Volume: 20000 mm³"), "{text}");
    // 20 000 mm^3 x 7.85e-9 t/mm^3 = 1.57e-4 t = 0.157 kg.
    assert!(text.contains("Mass: 0.157 kg"), "{text}");
    assert!(text.contains("Surface area: 6400 mm²"), "{text}");
}

#[test]
fn measure_two_faces_gives_distance_and_angle() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project = measure_project(dir.path());
    // Find the two end faces from the list: the ones with an area of 200 mm².
    let list = stdout(&cli(&["measure", s(&project), "list"]));
    let ends: Vec<&str> = list
        .lines()
        .filter(|l| l.contains("area 200 mm²"))
        .filter_map(|l| l.trim().split(' ').next())
        .collect();
    assert_eq!(ends.len(), 2, "{list}");
    assert!(
        list.contains("Edges:") && list.contains("Corners:"),
        "{list}"
    );
    // Plain words and display units, not Rust debug names.
    assert!(list.contains("(flat), area"), "{list}");
    assert!(list.contains("(straight), length 100 mm"), "{list}");
    assert!(!list.contains("Plane") && !list.contains("Line"), "{list}");
    let o = cli(&["measure", s(&project), ends[0], ends[1]]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    assert!(text.contains("Shortest distance: 100 mm"), "{text}");
    assert!(text.contains("Angle: 0 °"), "{text}");
    assert!(text.contains("Area: 200 mm²"), "{text}");
    assert!(text.contains("Perimeter: 60 mm"), "{text}");
}

#[test]
fn measure_rejects_a_bad_pick_and_a_missing_number() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project = measure_project(dir.path());
    assert_eq!(code(&cli(&["measure", s(&project), "banana"])), 2);
    let o = cli(&["measure", s(&project), "face:999"]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("no face number 999"), "{}", stderr(&o));
}

/// Runs `simplesim-cli mcp`, sends `lines` on its standard input, closes it, and returns
/// the process output (stdout lines are the replies).
fn mcp(lines: &[Value]) -> Output {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-cli"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut input = child.stdin.take().unwrap();
        for line in lines {
            writeln!(input, "{line}").unwrap();
        }
        writeln!(input, "this line is not JSON").unwrap();
    }
    child.wait_with_output().unwrap()
}

fn tool_call(id: u64, name: &str, args: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
           "params": {"name": name, "arguments": args}})
}

fn tool_data(reply: &Value) -> Value {
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    let body: Value = serde_json::from_str(text).unwrap();
    assert_eq!(body["ok"], true, "{body}");
    body["data"].clone()
}

#[test]
fn mcp_replies_only_with_json_and_matches_solve() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let step = dir.path().join("bar.step");
    let solid = simplesim_mesh::Solid::cuboid([0.0; 3], [100.0, 10.0, 10.0]);
    fs::write(&step, simplesim_mesh::build_step(&solid).unwrap()).unwrap();
    let saved = dir.path().join("bar.ssim");

    // Faces of a box are numbered by Gmsh, so find them from a first import.
    let probe = mcp(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        tool_call(2, "import_part", json!({"path": s(&step)})),
        tool_call(3, "project_info", json!({})),
    ]);
    assert_eq!(code(&probe), 0, "{}", stderr(&probe));
    let replies: Vec<Value> = stdout(&probe)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let info = tool_data(&replies[2]);
    let face_at = |nx: f64| {
        info["parts"][0]["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["normal"]["x"].as_f64() == Some(nx))
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    let (fixed, tip) = (face_at(-1.0), face_at(1.0));

    let output = mcp(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        tool_call(2, "import_part", json!({"path": s(&step)})),
        tool_call(
            3,
            "set_material",
            json!({"custom": {"name": "Steel", "youngs_modulus": {"value": 200, "unit": "GPa"},
                "poisson_ratio": 0.3, "density": {"value": 7850, "unit": "kg/m3"},
                "yield_strength": {"value": 250, "unit": "MPa"}}}),
        ),
        tool_call(4, "add_fixture", json!({"kind": "fixed", "faces": [fixed]})),
        tool_call(
            5,
            "add_load",
            json!({"kind": "force", "faces": [tip],
                "force": {"x": 0, "y": 0, "z": -500, "unit": "N"}}),
        ),
        tool_call(6, "run_study", json!({})),
        tool_call(7, "project_save", json!({"path": s(&saved)})),
    ]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let text = stdout(&output);
    // Every line on standard output is a JSON-RPC reply, even though the CAD kernel
    // printed its own messages while importing (they go to standard error).
    let replies: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON ({e}): {l}")))
        .collect();
    assert_eq!(replies.len(), 8, "{text}"); // 7 requests + the bad line; no reply to the notification
    assert_eq!(replies[7]["error"]["code"], -32700);
    let summary = tool_data(&replies[5]);
    let mcp_vm = summary["max_von_mises"]["value"].as_f64().unwrap();
    assert!(mcp_vm > 0.0);

    let solved = cli(&["solve", s(&saved)]);
    assert_eq!(code(&solved), 0, "{}", stderr(&solved));
    let solved = stdout(&solved);
    let cli_vm: f64 = solved
        .lines()
        .find_map(|l| l.strip_prefix("Maximum von Mises stress: "))
        .and_then(|l| l.strip_suffix(" MPa"))
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (mcp_vm - cli_vm).abs() <= 1e-5 * cli_vm,
        "{mcp_vm} vs {cli_vm}"
    );
}

#[test]
fn mcp_takes_no_arguments() {
    let o = cli(&["mcp", "extra"]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("mcp takes no arguments"));
}

#[test]
fn export_writes_vtu_and_csv() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let path = box_project(dir.path(), true);
    let vtu = dir.path().join("out.vtu");
    let csv = dir.path().join("out.csv");
    let o = cli(&["export", s(&path), "--vtu", s(&vtu), "--csv", s(&csv)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let vtu_text = std::fs::read_to_string(&vtu).unwrap();
    assert!(vtu_text.contains("<VTKFile type=\"UnstructuredGrid\""));
    assert!(vtu_text.contains("Name=\"Displacement (mm)\""));
    // Tet10 cells.
    assert!(vtu_text.contains("Name=\"types\""));
    let csv_text = std::fs::read_to_string(&csv).unwrap();
    let header = csv_text.lines().next().unwrap();
    assert!(header.starts_with("Node,X (mm)"), "{header}");
    let points: usize = vtu_text
        .split("NumberOfPoints=\"")
        .nth(1)
        .and_then(|t| t.split('"').next())
        .and_then(|n| n.parse().ok())
        .unwrap();
    assert_eq!(csv_text.lines().count(), points + 1);
}

#[test]
fn export_names_the_criterion_in_the_header() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let path = box_project(dir.path(), true);
    let csv = dir.path().join("t.csv");
    let vtu = dir.path().join("t.vtu");
    let o = cli(&[
        "export",
        s(&path),
        "--criterion",
        "tresca",
        "--csv",
        s(&csv),
        "--vtu",
        s(&vtu),
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(!stdout(&o).contains("Note:"), "{}", stdout(&o));
    let header = fs::read_to_string(&csv).unwrap();
    assert!(
        header
            .lines()
            .next()
            .unwrap()
            .contains("Factor of safety (Tresca)"),
        "{header}"
    );
    assert!(
        fs::read_to_string(&vtu)
            .unwrap()
            .contains("Name=\"Factor of safety (Tresca)\"")
    );
}

#[test]
fn export_with_an_unknown_criterion_is_a_usage_error() {
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("o.vtu");
    let o = cli(&[
        "export",
        "x.ssim",
        "--criterion",
        "rankine",
        "--vtu",
        s(&out),
    ]);
    assert_eq!(code(&o), 2);
    assert!(
        stderr(&o).contains(
            "Unknown criterion 'rankine'. Choose one of: von-mises, tresca, mohr-coulomb, max-normal."
        ),
        "{}",
        stderr(&o)
    );
}

#[test]
fn export_says_when_the_factor_of_safety_is_left_out() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let path = box_project(dir.path(), true);
    let csv = dir.path().join("m.csv");
    // The starter steel has no compressive strength, so Mohr-Coulomb cannot be worked out.
    let o = cli(&[
        "export",
        s(&path),
        "--criterion",
        "mohr-coulomb",
        "--csv",
        s(&csv),
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    assert!(
        text.contains(
            "Note: The factor of safety by Mohr-Coulomb was left out: the material has no"
        ),
        "{text}"
    );
    assert!(text.contains("compressive strength"), "{text}");
    let csv_text = fs::read_to_string(&csv).unwrap();
    assert!(
        csv_text
            .lines()
            .next()
            .unwrap()
            .contains("Factor of safety (Mohr-Coulomb)")
    );
    // The factor-of-safety column (the 16th; strain columns follow it) is empty.
    assert_eq!(
        csv_text.lines().nth(1).unwrap().split(',').nth(15),
        Some("")
    );
}

#[test]
fn export_explains_what_is_missing() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("empty.ssim");
    assert_eq!(code(&cli(&["new", s(&path)])), 0);
    let o = cli(&["export", s(&path)]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("--vtu"), "{}", stderr(&o));
    let out = dir.path().join("o.vtu");
    let o = cli(&["export", s(&path), "--vtu", s(&out)]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("no study"), "{}", stderr(&o));
}

/// `results` (#156): the box in tension carries the applied 1000 N at every cut (statics,
/// within 1 %); a point outside the part has no value; usage errors exit with code 2.
#[test]
fn results_prints_section_forces_points_and_hot_spots() {
    let dir = TempDir::new().unwrap();
    let o = cli(&["results", "x.ssim", "cut:1,2,3"]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("Unknown query"), "{}", stderr(&o));
    let o = cli(&["results", "x.ssim", "hot-spots", "--field", "nope"]);
    assert_eq!(code(&o), 2);
    if !gmsh_ready() {
        return;
    }
    let path = box_project(dir.path(), true);
    let o = cli(&[
        "results",
        s(&path),
        "--count",
        "5",
        "section:10,10,5:90,10,5",
        "point:50,10,5",
        "point:200,0,0",
        "hot-spots",
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    println!("{text}");
    let rows: Vec<Vec<f64>> = text
        .lines()
        .skip_while(|l| !l.starts_with("distance (mm)\taxial"))
        .skip(1)
        .take(5)
        .map(|l| l.split('\t').map(|v| v.parse().unwrap()).collect())
        .collect();
    assert_eq!(rows.len(), 5);
    for r in &rows {
        assert!((r[1] - 1000.0).abs() < 10.0, "axial {} at {}", r[1], r[0]);
    }
    assert!(text.contains("at (200.0000, 0.0000, 0.0000) mm: outside the part"));
    assert!(text.contains("Hot spots of Von Mises stress"));
    assert!(text.lines().any(|l| l.starts_with("5. ")));
    // The project file is not changed.
    assert_eq!(
        simplesim_core::file::open(&path).unwrap().studies[0].name,
        "Study 1"
    );
}

/// A project with part 1 "Plate" (faces 1 and 2) and study 2 with a pressure on both.
fn plate_project(dir: &Path) -> PathBuf {
    use simplesim_core::*;
    let face = |id: u32| Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(0.0, 0.0, f64::from(id)),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane {id}"),
    };
    let mut session = Session::new(Project::new("Plate"));
    let commands = [
        Command::AddPart {
            name: "Plate".into(),
            step: StepFile::new("plate.step", b"STEP".to_vec()),
            faces: vec![face(1), face(2)],
            edges: Vec::new(),
        },
        Command::NewStudy {
            name: "S".into(),
            dimension: Dimension::Solid3d,
            part: Some(PartId(1)),
            section: None,
        },
        Command::AddLoad {
            study: StudyId(2),
            name: "Push".into(),
            target: Target::Faces {
                part: PartId(1),
                faces: vec![FaceId(1), FaceId(2)],
            },
            kind: LoadKind::Pressure { value: 1.0.into() },
        },
    ];
    for c in commands {
        session.apply(c).unwrap();
    }
    let path = dir.join("plate.ssim");
    file::save(session.project(), &path).unwrap();
    path
}

#[test]
fn a_cad_file_cannot_come_from_a_script() {
    let dir = TempDir::new().unwrap();
    let project_file = plate_project(dir.path());
    let step = json!({"file_name": "new.step", "sha256": "00", "size_bytes": 4});
    let commands = [
        json!({"command": "add_part", "name": "P", "step": step, "faces": []}),
        json!({"command": "replace_part_geometry", "part": 1, "step": step, "faces": []}),
        json!({"command": "add_bodies", "step": step, "bodies": [{"name": "B", "faces": []}]}),
        json!({"command": "replace_bodies", "step": step, "parts": []}),
        json!({"command": "add_surface_part", "name": "P", "step": step, "faces": []}),
        json!({"command": "add_frame", "name": "F", "points": [], "beams": [],
            "source": {"step": step, "lines": []}}),
        json!({"command": "replace_frame_file", "frame": 1,
            "file": {"step": step, "lines": [], "points": [], "beams": []}}),
    ];
    for command in commands {
        let script = write_script(dir.path(), &json!([command]));
        let output = cli(&["run", s(&project_file), s(&script)]);
        assert_eq!(code(&output), 1);
        let text = stderr(&output);
        // Said for the step, before anything runs, and not as a damaged file at the end.
        assert!(text.contains("Step 1") && text.contains("JSON"), "{text}");
    }
}

#[test]
fn a_script_says_what_else_a_command_changed() {
    let dir = TempDir::new().unwrap();
    let project_file = plate_project(dir.path());
    let script = write_script(
        dir.path(),
        &json!([{"command": "set_part_shell", "part": 1, "faces": [{"face": 1, "typed": 2}]}]),
    );
    let output = cli(&["run", s(&project_file), s(&script)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let line = "\n  Note: Load 'Push' loses 1 of its 2 faces, which are not in the shell.";
    assert!(stdout(&output).contains(line), "{}", stdout(&output));
}
