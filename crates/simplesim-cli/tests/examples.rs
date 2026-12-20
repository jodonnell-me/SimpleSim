#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The eight example projects of milestone 8 (issue #214): the committed `examples/`
//! folder, the `examples build` command, and (nightly only) a real run of every example.
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1`.

use simplesim_core::examples::{ExampleKind, load_manifest};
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

/// The repository's `examples` folder (the shipped projects and pictures).
fn shipped() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

const IDS: [&str; 8] = [
    "bracket",
    "plate-with-hole",
    "shaft-torsion",
    "pressure-tube",
    "two-study-compare",
    "nafems-le10",
    "plate-2d",
    "vessel-axisymmetric",
];

#[test]
fn the_list_has_the_eight_examples_in_order_with_their_kinds() {
    let list = load_manifest(&shipped()).unwrap();
    let ids: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, IDS);
    let kinds: Vec<ExampleKind> = list.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [
            ExampleKind::Solid3d,
            ExampleKind::Solid3d,
            ExampleKind::Solid3d,
            ExampleKind::Solid3d,
            ExampleKind::Compare,
            ExampleKind::Solid3d,
            ExampleKind::PlaneStress,
            ExampleKind::Axisymmetric,
        ]
    );
    for example in &list {
        assert!(!example.summary.is_empty(), "{}", example.id);
        assert!(!example.summary.contains('\n'), "{}", example.id);
    }
}

#[test]
fn every_example_opens_is_valid_and_ready_to_run_and_has_a_picture() {
    let dir = shipped();
    for example in load_manifest(&dir).unwrap() {
        let path = example.file_path(&dir);
        let project = simplesim_core::file::open(&path)
            .unwrap_or_else(|e| panic!("{} does not open: {e}", example.id));
        assert_eq!(project.name, example.title, "{}", example.id);
        assert!(
            project.validate().is_empty(),
            "{}: {:?}",
            example.id,
            project.validate()
        );
        assert!(
            project.warnings().is_empty(),
            "{}: {:?}",
            example.id,
            project.warnings()
        );
        assert!(!project.studies.is_empty(), "{}", example.id);
        let expected_studies = if example.kind == ExampleKind::Compare {
            2
        } else {
            1
        };
        assert_eq!(project.studies.len(), expected_studies, "{}", example.id);
        for study in &project.studies {
            // Ready to run: a part, a material, a way to stop it moving and a load.
            assert!(study.part.is_some(), "{}: no part", example.id);
            let material = project.material_cell(study.material_cell).unwrap();
            assert!(material.material.is_some(), "{}: no material", example.id);
            let fixtures = project.fixture_cell(study.fixture_cell).unwrap();
            assert!(!fixtures.fixtures.is_empty(), "{}: no fixture", example.id);
            let loads = project.load_cell(study.load_cell).unwrap();
            assert!(!loads.loads.is_empty(), "{}: no load", example.id);
            assert_eq!(
                study.dimension.is_2d(),
                matches!(
                    example.kind,
                    ExampleKind::PlaneStress | ExampleKind::Axisymmetric
                ),
                "{}",
                example.id
            );
            assert!(
                matches!(
                    study.status,
                    simplesim_core::StudyStatus::NeedsReRun | simplesim_core::StudyStatus::UpToDate
                ),
                "{}",
                example.id
            );
        }
        let picture = example.picture_path(&dir);
        let bytes = fs::read(&picture).unwrap_or_else(|_| panic!("{}: no picture", example.id));
        assert_eq!(
            &bytes[..8],
            b"\x89PNG\r\n\x1a\n",
            "{} is not a PNG",
            example.id
        );
    }
}

#[test]
fn the_compare_example_has_two_studies_that_differ_only_in_the_material() {
    let dir = shipped();
    let list = load_manifest(&dir).unwrap();
    let example = list.iter().find(|e| e.id == "two-study-compare").unwrap();
    let project = simplesim_core::file::open(&example.file_path(&dir)).unwrap();
    let [a, b] = project.studies.as_slice() else {
        panic!("two studies expected");
    };
    assert_ne!(a.name, b.name);
    assert_eq!(a.part, b.part);
    let material = |study: &simplesim_core::Study| {
        project.material_cell(study.material_cell).unwrap().material
    };
    assert_ne!(material(a), material(b));
    assert_eq!(
        project.mesh_cell(a.mesh_cell).unwrap().settings,
        project.mesh_cell(b.mesh_cell).unwrap().settings
    );
    let fixtures = |study: &simplesim_core::Study| {
        project
            .fixture_cell(study.fixture_cell)
            .unwrap()
            .fixtures
            .iter()
            .map(|f| (f.target.clone(), f.kind.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(fixtures(a), fixtures(b));
    let loads = |study: &simplesim_core::Study| {
        project
            .load_cell(study.load_cell)
            .unwrap()
            .loads
            .iter()
            .map(|l| (l.target.clone(), l.kind.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(loads(a), loads(b));
}

fn build_into(dir: &Path) {
    let output = cli(&["examples", "build", s(dir)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
}

/// Compares two JSON values: same structure, names, ids, text and counts; numbers equal
/// to a relative tolerance. Returns the path of the first difference.
fn json_difference(a: &serde_json::Value, b: &serde_json::Value, path: &str) -> Option<String> {
    use serde_json::Value;
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            let scale = x.abs().max(y.abs()).max(1.0);
            ((x - y).abs() > 1e-6 * scale).then(|| format!("{path}: {x} against {y}"))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}: {} items against {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (p, q))| json_difference(p, q, &format!("{path}[{i}]")))
        }
        (Value::Object(x), Value::Object(y)) => {
            if x.keys().ne(y.keys()) {
                return Some(format!("{path}: different fields"));
            }
            x.iter()
                .find_map(|(k, p)| json_difference(p, &y[k], &format!("{path}.{k}")))
        }
        _ => (a != b).then(|| format!("{path}: {a} against {b}")),
    }
}

/// Two builds on one computer are byte-identical. Against the committed files (built on
/// Linux): byte-identical on Linux; on other systems Gmsh's OpenCASCADE kernel can differ
/// in the last digits of a 2D section's edge points, so the project must be the same up to
/// a relative tolerance of 1e-6 on numbers, with the same structure, ids, names, settings
/// and counts, and the same STEP files.
#[test]
fn building_twice_gives_identical_files_and_matches_the_committed_ones() {
    if !gmsh_ready() {
        return;
    }
    let first = TempDir::new().unwrap();
    let second = TempDir::new().unwrap();
    build_into(first.path());
    build_into(second.path());
    let committed = shipped();
    let mut names: Vec<String> = IDS.iter().map(|id| format!("{id}.ssim")).collect();
    names.push("examples.json".into());
    for name in names {
        let a = fs::read(first.path().join(&name)).unwrap();
        let b = fs::read(second.path().join(&name)).unwrap();
        assert!(a == b, "{name} differs between two builds");
        let c = fs::read(committed.join(&name)).unwrap();
        let hint = "run `simplesim-cli examples build examples`";
        if cfg!(target_os = "linux") || name == "examples.json" {
            assert!(a == c, "{name} in examples/ is out of date: {hint}");
        } else {
            let built = simplesim_core::file::open(&first.path().join(&name)).unwrap();
            let kept = simplesim_core::file::open(&committed.join(&name)).unwrap();
            for (x, y) in built.parts.iter().zip(&kept.parts) {
                assert!(
                    x.step.bytes == y.step.bytes,
                    "{name}: a STEP file changed: {hint}"
                );
            }
            let built = serde_json::to_value(&built).unwrap();
            let kept = serde_json::to_value(&kept).unwrap();
            if let Some(difference) = json_difference(&built, &kept, "project") {
                panic!("{name} in examples/ is out of date ({difference}): {hint}");
            }
        }
    }
}

#[test]
fn a_missing_source_folder_gives_a_plain_message() {
    let out = TempDir::new().unwrap();
    let missing = out.path().join("nothing-here");
    let output = cli(&["examples", "build", s(out.path()), "--source", s(&missing)]);
    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains("Could not read the script"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn examples_needs_the_build_word_and_a_folder() {
    assert_eq!(code(&cli(&["examples"])), 2);
    assert_eq!(code(&cli(&["examples", "make", "x"])), 2);
    assert_eq!(code(&cli(&["examples", "build"])), 2);
}

#[test]
fn an_unknown_library_material_is_refused_in_plain_english() {
    let dir = TempDir::new().unwrap();
    let project = dir.path().join("p.ssim");
    assert_eq!(code(&cli(&["new", s(&project)])), 0);
    let script = dir.path().join("steps.json");
    fs::write(
        &script,
        r#"[{"step": "add_library_material", "name": "Unobtainium"}]"#,
    )
    .unwrap();
    let output = cli(&["run", s(&project), s(&script)]);
    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains("no material called 'Unobtainium'"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_library_material_step_adds_the_library_values() {
    let dir = TempDir::new().unwrap();
    let project = dir.path().join("p.ssim");
    assert_eq!(code(&cli(&["new", s(&project)])), 0);
    let script = dir.path().join("steps.json");
    fs::write(
        &script,
        r#"[{"step": "add_library_material", "name": "Aluminium 6061-T6"}]"#,
    )
    .unwrap();
    let output = cli(&["run", s(&project), s(&script)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let saved = simplesim_core::file::open(&project).unwrap();
    let wanted = simplesim_core::materials::builtin_materials()
        .into_iter()
        .map(|(_, m)| m)
        .find(|m| m.name == "Aluminium 6061-T6")
        .unwrap();
    assert_eq!(saved.materials.len(), 1);
    assert_eq!(saved.materials[0].youngs_modulus, wanted.youngs_modulus);
    assert_eq!(saved.materials[0].yield_strength, wanted.yield_strength);
}

/// Nightly only (`cargo test --release -p simplesim-cli --test examples -- --ignored`):
/// every study of every example meshes and solves, and every solve check is OK. The run
/// time of each study is printed (the PR level has no time for this).
#[test]
#[ignore = "nightly: meshes and solves every example"]
fn every_example_runs_and_its_solve_checks_are_ok() {
    assert!(
        simplesim_mesh::is_available(),
        "Gmsh is needed for this test"
    );
    let dir = shipped();
    for example in load_manifest(&dir).unwrap() {
        let project = simplesim_core::file::open(&example.file_path(&dir)).unwrap();
        for study in &project.studies {
            let started = std::time::Instant::now();
            let control = simplesim_core::run::RunControl::new();
            let results = if study.dimension.is_2d() {
                simplesim_solver::run_study_2d(
                    &project,
                    study.id,
                    |part, section, settings, ctl| {
                        simplesim_mesh::mesh_section(part, section, settings, ctl)
                            .map_err(|e| e.to_string())
                    },
                    &control,
                )
            } else {
                simplesim_solver::run_study(
                    &project,
                    study.id,
                    |part, settings, ctl| {
                        simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
                    },
                    &control,
                )
            }
            .unwrap_or_else(|e| panic!("{} / {}: {e}", example.id, study.name));
            let seconds = started.elapsed().as_secs_f64();
            println!("EXAMPLE {} / {}: {seconds:.1} s", example.id, study.name);
            assert!(
                results.checks.all_ok(),
                "{} / {}: {:?}",
                example.id,
                study.name,
                results.checks.lines()
            );
            assert!(results.von_mises.iter().all(|v| v.is_finite()));
            assert!(
                seconds < 30.0,
                "{} / {} took {seconds:.1} s (limit 30 s, goal about 10 s)",
                example.id,
                study.name
            );
        }
    }
}

#[test]
fn the_bracket_setup_script_picks_faces_not_the_whole_body() {
    if !gmsh_ready() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let project = dir.path().join("p.ssim");
    assert_eq!(code(&cli(&["new", s(&project)])), 0);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/bracket_setup.json");
    let output = cli(&["run", s(&project), s(&script)]);
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let saved = simplesim_core::file::open(&project).unwrap();
    for cell in &saved.fixture_cells {
        for fixture in &cell.fixtures {
            assert!(matches!(
                fixture.target,
                simplesim_core::Target::Faces { .. }
            ));
        }
    }
    for cell in &saved.load_cells {
        for load in &cell.loads {
            assert!(matches!(load.target, simplesim_core::Target::Faces { .. }));
        }
    }
    assert!(saved.fixture_cells.iter().any(|c| !c.fixtures.is_empty()));
}

#[test]
fn the_tolerant_comparison_accepts_round_off_and_nothing_else() {
    use serde_json::json;
    let base = json!({"name": "A", "ids": [1, 2], "x": 12.5});
    let round_off = json!({"name": "A", "ids": [1, 2], "x": 12.500_000_000_01});
    assert_eq!(json_difference(&base, &round_off, "p"), None);
    for changed in [
        json!({"name": "B", "ids": [1, 2], "x": 12.5}),
        json!({"name": "A", "ids": [1, 3], "x": 12.5}),
        json!({"name": "A", "ids": [1], "x": 12.5}),
        json!({"name": "A", "ids": [1, 2], "x": 12.6}),
        json!({"name": "A", "ids": [1, 2]}),
    ] {
        assert!(json_difference(&base, &changed, "p").is_some(), "{changed}");
    }
}

#[test]
fn the_le10_example_holds_the_line_ee_in_z_only() {
    let dir = shipped();
    let list = load_manifest(&dir).unwrap();
    let example = list.iter().find(|e| e.id == "nafems-le10").unwrap();
    let project = simplesim_core::file::open(&example.file_path(&dir)).unwrap();
    let study = &project.studies[0];
    let fixtures = &project.fixture_cell(study.fixture_cell).unwrap().fixtures;
    assert_eq!(fixtures.len(), 4);
    let line: Vec<_> = fixtures
        .iter()
        .filter(|f| matches!(f.target, simplesim_core::Target::PartEdges { .. }))
        .collect();
    let [line] = line.as_slice() else {
        panic!("one line support expected");
    };
    assert_eq!(
        line.kind,
        simplesim_core::FixtureKind::Displacement {
            x: None,
            y: None,
            z: Some(0.0),
            system: None
        }
    );
    let simplesim_core::Target::PartEdges { part, edges } = &line.target else {
        unreachable!()
    };
    let [edge] = edges.as_slice() else {
        panic!("one edge expected");
    };
    // The outer ellipse at the mid-plane: its midpoint is on z = 0 and far from the centre.
    let edge = project.part(*part).unwrap().edge(*edge).unwrap();
    assert!(edge.midpoint.z.abs() < 1e-3);
    assert!(edge.midpoint.x.hypot(edge.midpoint.y) > 2500.0);
}
