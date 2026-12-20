//! Speed models (issue #45): how long meshing and solving take, and how much memory a run
//! needs, on two fixed STEP models at two or three mesh sizes each (Tet10: about 50 k
//! unknowns, up to about 879 k for the bracket, and 480 k for the LE10 plate). The draft
//! (Tet4) against high quality (Tet10) peak von Mises of the bracket at the default mesh
//! size is measured here too.
//!
//! Every speed run is a child process (`simplesim-bench speed-one <model> <index>`), so
//! the peak memory that the operating system reports for it (`VmHWM`, Linux only) belongs
//! to that run alone. The parent reads the child's JSON result from its standard output.
//!
//! The models are built from the STEP files with `simplesim_core` commands and solved
//! with `simplesim_solver::run_study`, as the app does. Their faces are picked with the
//! same [`FacePick`] rules as the accuracy cases.

use crate::case::{FacePick, resolve_faces};
use crate::run::{DraftVsHigh, RunRecord, SizeLabel, SpeedRecord};
use simplesim_core::run::{RunControl, RunResults};
use simplesim_core::{
    Command, Dimension, ElementOrder, FixtureKind, ForceDirection, ForceDistribution, LoadKind,
    Material, MaterialId, MaterialSource, MeshSettings, MeshSize, PartId, Project, Session,
    StepFile, StudyId, Target, Vec3,
};
use std::path::{Path, PathBuf};

/// The label of each speed run: index `i` of [`Model::sizes`] is labelled `LABELS[i]`
/// ("coarse" about 50 k unknowns, "medium" about 480 k, "fine" about 880 k: see the size
/// constants). A model with two sizes uses the first two labels.
const LABELS: [SizeLabel; 3] = [SizeLabel::Coarse, SizeLabel::Medium, SizeLabel::Fine];

/// Solve time more than this share slower than the previous nightly run is flagged
/// (issue #45). Cloud machines vary by about ±10 %, so the flag is a warning, not a
/// failure.
pub const SLOWER_LIMIT: f64 = 0.15;

/// One speed model: a STEP file, its material, a fixed face set and one load. All runs use
/// Tet10 (high quality).
#[derive(Debug, Clone)]
pub struct Model {
    /// Name on the command line and in the scoreboard.
    pub name: &'static str,
    /// The STEP file, relative to the repository root.
    pub step: &'static str,
    /// Young's modulus (MPa).
    pub youngs_modulus: f64,
    /// Poisson's ratio.
    pub poisson_ratio: f64,
    /// Density (t/mm³).
    pub density: f64,
    /// The face held in place (all movement fixed).
    pub fixed: FacePick,
    /// The face that is loaded.
    pub loaded: FacePick,
    /// The load on that face.
    pub load: LoadKind,
    /// Tet10 element sizes (mm), largest (fewest unknowns) first: about 50 k unknowns, then
    /// larger models. Two or three sizes; the labels are [`LABELS`] in order. Chosen once;
    /// the measured unknowns are written next to the constants.
    pub sizes: &'static [f64],
}

/// The bracket of `simplesim-mesh`'s test data, the example setup of
/// `crates/simplesim-cli/examples/bracket_setup.json` on faces: the bottom face (z = 0) is
/// fixed and the top face (z = 60) is pulled down by 100 N in total. The example's
/// `body` targets cannot be solved on a 3D part, so the faces are picked instead.
pub fn bracket() -> Model {
    Model {
        name: "bracket",
        step: "crates/simplesim-mesh/tests/data/bracket.step",
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        fixed: FacePick::plane([0.0, 0.0, -1.0], 0.0),
        loaded: FacePick::plane([0.0, 0.0, 1.0], 60.0),
        load: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, 0.0, -100.0),
            },
            distribution: ForceDistribution::Total,
        },
        sizes: SIZES_BRACKET,
    }
}

/// The NAFEMS LE10 plate (`verification/models/nafems_le10.step`) clamped on its x = 0
/// face, with 1 MPa pressure on the top face. The benchmark case holds the plate in Z by
/// a line support instead, which needs the split file; a full clamp on one face needs
/// neither and is just as large a system.
pub fn nafems_le10() -> Model {
    Model {
        name: "nafems-le10",
        step: "verification/models/nafems_le10.step",
        youngs_modulus: 210_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        fixed: FacePick::plane([-1.0, 0.0, 0.0], 0.0),
        loaded: FacePick::plane([0.0, 0.0, 1.0], 300.0),
        load: LoadKind::Pressure { value: 1.0 },
        sizes: SIZES_LE10,
    }
}

/// Mesh sizes (mm) for the bracket, Tet10, measured after the solver memory fix (#64):
/// 3.2 mm gives 51 456 unknowns (peak 0.23 GB), 1.25 mm gives 475 155 unknowns (peak
/// 3.9 GB) and 1.0 mm gives 879 000 unknowns (peak 9.1 GB, the "~1 M" row, which fits a
/// 16 GB runner).
const SIZES_BRACKET: &[f64] = &[3.2, 1.25, 1.0];

/// Mesh sizes (mm) for the LE10 plate, Tet10, measured after the solver memory fix (#64):
/// 120 mm gives 48 684 unknowns (peak 0.33 GB) and 52 mm gives 480 372 unknowns (peak
/// 6.2 GB).
///
/// No plate row is near 1 M unknowns: a thick plate of that size still needs more memory
/// than a 16 GB runner has. That is noted on the scoreboard and planned for M9.
const SIZES_LE10: &[f64] = &[120.0, 52.0];

/// Every speed model, in the order they run.
pub fn models() -> Vec<Model> {
    vec![bracket(), nafems_le10()]
}

/// Where the repository root is, from where this crate was compiled.
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Peak memory of this process (MB), from the `VmHWM` line of `/proc/self/status`. `None`
/// on systems without `/proc` (shown as "n/a").
pub fn peak_memory_mb() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    parse_peak_memory_mb(&status)
}

/// Reads `VmHWM` (reported in kB) from the text of a `/proc/<pid>/status` file, in MB.
pub fn parse_peak_memory_mb(status: &str) -> Option<f64> {
    let kb: f64 = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    Some(kb / 1024.0)
}

/// Two runs are compared only when their unknowns differ by at most this share of
/// tonight's count. A size label ("medium") can be given a new element size, as the plate
/// medium was (52 mm, about 480 k unknowns, to 63 mm, about 276 k); comparing those solve
/// times would flag, or hide, a change that is only the model getting larger or smaller.
pub const SAME_SIZE_LIMIT: f64 = 0.05;

/// The change in solve time since the previous run, as a share (0.20 means 20 % slower),
/// or `None` when `previous` has no run of the same model, element and mesh size, or that
/// run's unknowns differ from tonight's by more than [`SAME_SIZE_LIMIT`] (the mesh size
/// was changed, so the times are not comparable).
pub fn change_since(now: &SpeedRecord, previous: &[SpeedRecord]) -> Option<f64> {
    let before = previous
        .iter()
        .find(|p| p.case == now.case && p.element == now.element && p.size == now.size)?;
    if now.equations == 0 || before.solve_seconds <= 0.0 {
        return None;
    }
    // Counts are well below 2^52, so the conversion to f64 is exact.
    let (n, b) = (now.equations as f64, before.equations as f64);
    if (b - n).abs() > SAME_SIZE_LIMIT * n {
        return None;
    }
    Some(now.solve_seconds / before.solve_seconds - 1.0)
}

/// True when a change from [`change_since`] is slower than the flag limit.
pub fn is_slower(change: f64) -> bool {
    change > SLOWER_LIMIT
}

/// A model built into a project, ready to solve at any mesh setting.
struct Built {
    session: Session,
    study: StudyId,
}

/// Imports the model's STEP file and builds its project through core commands.
fn build(model: &Model) -> Result<Built, String> {
    let path = repo_root().join(model.step);
    let bytes =
        std::fs::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let file_name = path.file_name().map_or_else(
        || model.name.to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let imported = simplesim_core::timing::time("set-up: read the part and its faces", || {
        simplesim_mesh::import_cad(&file_name, &bytes)
    })
    .map_err(|e| e.to_string())?;
    let fixed = resolve_faces(&imported.faces, std::slice::from_ref(&model.fixed))?;
    let loaded = resolve_faces(&imported.faces, std::slice::from_ref(&model.loaded))?;

    let mut s = Session::new(Project::new(model.name));
    let apply = |s: &mut Session, cmd: Command| {
        s.apply(cmd)
            .map(|o| o.created.first().copied().unwrap_or(0))
            .map_err(|e| e.to_string())
    };
    let part = PartId(apply(
        &mut s,
        Command::AddPart {
            name: model.name.into(),
            step: StepFile::new(file_name, bytes),
            faces: imported.faces.clone(),
            edges: imported.edges.clone(),
        },
    )?);
    let material = MaterialId(apply(
        &mut s,
        Command::AddMaterial {
            material: Material {
                orthotropic: None,
                id: MaterialId(0),
                name: format!("{} material", model.name),
                youngs_modulus: model.youngs_modulus,
                poisson_ratio: model.poisson_ratio,
                density: model.density,
                yield_strength: None,
                ultimate_strength: None,
                compressive_strength: None,
                notes: "Speed model".into(),
                source: MaterialSource::User,
            },
        },
    )?);
    let study = StudyId(apply(
        &mut s,
        Command::NewStudy {
            name: model.name.into(),
            dimension: Dimension::Solid3d,
            part: Some(part),
            section: None,
        },
    )?);
    apply(
        &mut s,
        Command::SetStudyMaterial {
            study,
            material: Some(material),
        },
    )?;
    apply(
        &mut s,
        Command::AddFixture {
            study,
            name: "Fixed face".into(),
            target: Target::Faces { part, faces: fixed },
            kind: FixtureKind::Fixed,
        },
    )?;
    apply(
        &mut s,
        Command::AddLoad {
            study,
            name: "Load".into(),
            target: Target::Faces {
                part,
                faces: loaded,
            },
            kind: model.load.clone(),
        },
    )?;
    Ok(Built { session: s, study })
}

/// Meshes and solves a built model with the given element order and size.
fn solve(built: &mut Built, element: ElementOrder, size: MeshSize) -> Result<RunResults, String> {
    built
        .session
        .apply(Command::SetMeshSettings {
            study: built.study,
            settings: MeshSettings {
                element,
                size,
                min_size: None,
                curvature: None,
                controls: Vec::new(),
            },
        })
        .map_err(|e| e.to_string())?;
    let control = RunControl::new();
    simplesim_solver::run_study(
        built.session.project(),
        built.study,
        |part, settings, ctl| {
            simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
        },
        &control,
    )
    .map_err(|e| e.to_string())
}

/// EXPERIMENT (branch `exp/solver-speed`): like [`measure`], also giving the results.
pub fn measure_with_results(name: &str, index: usize) -> Result<(SpeedRecord, RunResults), String> {
    let model = models()
        .into_iter()
        .find(|m| m.name == name)
        .ok_or_else(|| format!("There is no speed model called '{name}'."))?;
    let (Some(size), Some(label)) = (model.sizes.get(index), LABELS.get(index)) else {
        return Err("no such size".into());
    };
    let mut built = build(&model)?;
    let results = solve(
        &mut built,
        ElementOrder::Quadratic,
        MeshSize::Value { size: *size },
    )?;
    Ok((
        SpeedRecord {
            case: model.name.into(),
            element: "Tet10".into(),
            size: *label,
            equations: results.mesh.equation_count(),
            mesh_seconds: results.mesh_seconds,
            solve_seconds: results.solve_seconds,
            peak_memory_mb: peak_memory_mb(),
        },
        results,
    ))
}

/// Measures one model at one of its sizes (Tet10), in this process. `index` counts from 0
/// (coarse), as in [`Model::sizes`]. Used by the `speed-one` command.
pub fn measure(name: &str, index: usize) -> Result<SpeedRecord, String> {
    let model = models()
        .into_iter()
        .find(|m| m.name == name)
        .ok_or_else(|| format!("There is no speed model called '{name}'."))?;
    let (Some(size), Some(label)) = (model.sizes.get(index), LABELS.get(index)) else {
        return Err(format!(
            "The {} model has {} sizes (index 0 to {}), not index {index}.",
            model.name,
            model.sizes.len(),
            model.sizes.len() - 1
        ));
    };
    let mut built = build(&model)?;
    let results = solve(
        &mut built,
        ElementOrder::Quadratic,
        MeshSize::Value { size: *size },
    )?;
    Ok(SpeedRecord {
        case: model.name.into(),
        element: "Tet10".into(),
        size: *label,
        equations: results.mesh.equation_count(),
        mesh_seconds: results.mesh_seconds,
        solve_seconds: results.solve_seconds,
        peak_memory_mb: peak_memory_mb(),
    })
}

/// The largest von Mises stress of a solve (MPa).
fn peak_von_mises(results: &RunResults) -> Result<f64, String> {
    if results.von_mises.is_empty() || results.von_mises.iter().any(|v| !v.is_finite()) {
        return Err("the stress is not a number".into());
    }
    Ok(results.von_mises.iter().copied().fold(0.0_f64, f64::max))
}

/// The draft (Tet4) and high quality (Tet10) peak von Mises of the bracket at the default
/// (automatic) mesh size.
pub fn draft_vs_high() -> Result<Vec<DraftVsHigh>, String> {
    let model = bracket();
    let mut built = build(&model)?;
    let draft = peak_von_mises(&solve(&mut built, ElementOrder::Linear, MeshSize::Auto)?)?;
    let high = peak_von_mises(&solve(&mut built, ElementOrder::Quadratic, MeshSize::Auto)?)?;
    Ok(vec![DraftVsHigh {
        case: model.name.into(),
        measure: "Peak von Mises stress".into(),
        unit: "MPa".into(),
        draft,
        high,
    }])
}

/// What the speed runs produced, and the runs that did not finish.
#[derive(Debug, Default)]
pub struct Outcome {
    /// One record per model and size.
    pub speed: Vec<SpeedRecord>,
    /// The draft against high quality row.
    pub draft_vs_high: Vec<DraftVsHigh>,
    /// Runs that gave no result, with the reason.
    pub failures: Vec<RunRecord>,
}

/// Runs every speed model at every size, each in a child process started from `exe`,
/// then the draft against high quality comparison in this process. Progress goes to
/// `progress`. A run that cannot finish is recorded in `failures`, not skipped.
pub fn run_all(exe: &Path, progress: &mut dyn FnMut(&str)) -> Outcome {
    let mut out = Outcome::default();
    for model in models() {
        for (index, size) in model.sizes.iter().enumerate() {
            let label = LABELS[index];
            progress(&format!("{} Tet10 {}", model.name, label.name()));
            match run_child(exe, model.name, index) {
                Ok(record) => out.speed.push(record),
                Err(why) => {
                    out.failures
                        .push(failed_run(model.name, "Tet10", label, Some(*size), why))
                }
            }
        }
    }
    progress("bracket draft against high quality");
    match draft_vs_high() {
        Ok(rows) => out.draft_vs_high = rows,
        Err(why) => {
            for element in ["Tet4", "Tet10"] {
                out.failures.push(failed_run(
                    "bracket",
                    element,
                    SizeLabel::Auto,
                    None,
                    why.clone(),
                ));
            }
        }
    }
    out
}

/// Runs one speed measurement as `exe speed-one <model> <index>` and reads its result.
fn run_child(exe: &Path, model: &str, index: usize) -> Result<SpeedRecord, String> {
    let output = std::process::Command::new(exe)
        .arg("speed-one")
        .arg(model)
        .arg(index.to_string())
        .output()
        .map_err(|e| format!("could not start the speed run: {e}"))?;
    if !output.status.success() {
        let stopped = output.status.code().map_or_else(
            || "the run was stopped by the system (for example, out of memory)".to_string(),
            |code| format!("the run stopped with exit code {code}"),
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(match stderr.lines().rev().find(|l| !l.trim().is_empty()) {
            Some(last) => format!("{last} ({stopped})"),
            None => stopped,
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .rev()
        .find(|l| l.starts_with('{'))
        .ok_or_else(|| "the run printed no result".to_string())?;
    serde_json::from_str(line).map_err(|e| format!("could not read the result: {e}"))
}

/// A record for a run that gave no result.
fn failed_run(
    case: &str,
    element: &str,
    size: SizeLabel,
    size_mm: Option<f64>,
    why: String,
) -> RunRecord {
    RunRecord {
        case: case.into(),
        element: element.into(),
        size,
        size_mm,
        nodes: 0,
        elements: 0,
        equations: 0,
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
        force_balance_error: None,
        measures: Vec::new(),
        failure: Some(why),
    }
}

/// The speed records as a short text table (for the command line).
pub fn table(speed: &[SpeedRecord]) -> String {
    use std::fmt::Write as _;
    let mut t = String::new();
    let _ = writeln!(
        t,
        "{:<14} {:<6} {:<7} {:>10} {:>8} {:>8} {:>10}",
        "model", "elem", "mesh", "unknowns", "mesh s", "solve s", "memory MB"
    );
    for s in speed {
        let memory = s
            .peak_memory_mb
            .map_or("n/a".to_string(), |m| format!("{m:.0}"));
        let _ = writeln!(
            t,
            "{:<14} {:<6} {:<7} {:>10} {:>8.2} {:>8.2} {:>10}",
            s.case,
            s.element,
            s.size.name(),
            s.equations,
            s.mesh_seconds,
            s.solve_seconds,
            memory
        );
    }
    t
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn record(case: &str, size: SizeLabel, solve: f64) -> SpeedRecord {
        sized(case, size, 100_000, solve)
    }

    fn sized(case: &str, size: SizeLabel, equations: usize, solve: f64) -> SpeedRecord {
        SpeedRecord {
            case: case.into(),
            element: "Tet10".into(),
            size,
            equations,
            mesh_seconds: 1.0,
            solve_seconds: solve,
            peak_memory_mb: None,
        }
    }

    #[test]
    fn peak_memory_is_read_from_vmhwm_in_megabytes() {
        let status = "Name:\tsimplesim\nVmPeak:\t  999 kB\nVmHWM:\t    2048 kB\nVmRSS:\t 1 kB\n";
        assert_eq!(parse_peak_memory_mb(status), Some(2.0));
        assert_eq!(parse_peak_memory_mb("Name:\tx\n"), None);
        assert_eq!(parse_peak_memory_mb("VmHWM:\tnot-a-number kB\n"), None);
    }

    #[test]
    fn a_solve_more_than_15_percent_slower_is_flagged() {
        let before = vec![record("bracket", SizeLabel::Fine, 10.0)];
        let now = record("bracket", SizeLabel::Fine, 11.4);
        let change = change_since(&now, &before).unwrap();
        assert!((change - 0.14).abs() < 1e-12);
        assert!(!is_slower(change));

        let slow = record("bracket", SizeLabel::Fine, 11.6);
        let change = change_since(&slow, &before).unwrap();
        assert!(is_slower(change));
    }

    #[test]
    fn a_faster_or_unmatched_run_is_not_flagged() {
        let before = vec![record("bracket", SizeLabel::Fine, 10.0)];
        let faster = record("bracket", SizeLabel::Fine, 5.0);
        assert!(!is_slower(change_since(&faster, &before).unwrap()));
        // Another size, or no previous run at all, has nothing to compare with.
        assert_eq!(
            change_since(&record("bracket", SizeLabel::Coarse, 5.0), &before),
            None
        );
        assert_eq!(change_since(&faster, &[]), None);
    }

    #[test]
    fn a_run_whose_mesh_size_changed_is_not_compared() {
        // The plate medium moved from 52 mm (480 372 unknowns, 210 s) to 63 mm (275 715
        // unknowns, 88 s): same model, element and label, but not the same size. Neither a
        // false "faster" nor, the other way round, a false "slower" may be shown.
        let last_night = vec![sized("nafems-le10", SizeLabel::Medium, 480_372, 210.0)];
        let tonight = sized("nafems-le10", SizeLabel::Medium, 275_715, 88.0);
        assert_eq!(change_since(&tonight, &last_night), None);
        let reversed = vec![tonight.clone()];
        let larger = sized("nafems-le10", SizeLabel::Medium, 480_372, 210.0);
        assert_eq!(change_since(&larger, &reversed), None);

        // Just over 5 % apart: still not compared.
        let before = vec![sized("bracket", SizeLabel::Medium, 100_000, 10.0)];
        let over = sized("bracket", SizeLabel::Medium, 94_000, 20.0);
        assert_eq!(change_since(&over, &before), None);
    }

    #[test]
    fn a_small_change_in_unknowns_still_flags_a_slower_solve() {
        // A Gmsh update can move the unknowns a little at the same element size; within
        // 5 % the runs are compared, and 20 % slower is flagged.
        let before = vec![sized("bracket", SizeLabel::Medium, 475_155, 100.0)];
        let now = sized("bracket", SizeLabel::Medium, 490_000, 120.0);
        let change = change_since(&now, &before).unwrap();
        assert!((change - 0.20).abs() < 1e-12);
        assert!(is_slower(change));

        let fewer = sized("bracket", SizeLabel::Medium, 460_000, 120.0);
        assert!(is_slower(change_since(&fewer, &before).unwrap()));
    }

    #[test]
    fn the_speed_models_have_two_or_three_strictly_decreasing_sizes() {
        for m in models() {
            assert!((2..=3).contains(&m.sizes.len()), "{}", m.name);
            assert!(m.sizes.windows(2).all(|w| w[0] > w[1]), "{}", m.name);
            assert!(m.sizes.iter().all(|&s| s > 0.0), "{}", m.name);
            assert!(m.sizes.len() <= LABELS.len(), "{}", m.name);
            assert!(repo_root().join(m.step).is_file(), "{}", m.step);
        }
    }

    #[test]
    fn the_size_labels_are_unique() {
        for (i, a) in LABELS.iter().enumerate() {
            for b in &LABELS[i + 1..] {
                assert_ne!(a.name(), b.name());
            }
        }
    }

    #[test]
    fn the_bracket_has_a_one_million_unknown_size() {
        // 1.0 mm is the "~1 M" row of issue #70; the plate stops at 52 mm (480 k).
        assert_eq!(bracket().sizes, &[3.2, 1.25, 1.0]);
        assert_eq!(nafems_le10().sizes, &[120.0, 52.0]);
    }

    #[test]
    fn an_unknown_model_or_size_is_refused_before_meshing() {
        assert!(measure("nonsense", 0).unwrap_err().contains("nonsense"));
        assert!(measure("bracket", 3).unwrap_err().contains("3 sizes"));
        assert!(measure("nafems-le10", 2).unwrap_err().contains("2 sizes"));
    }
}
