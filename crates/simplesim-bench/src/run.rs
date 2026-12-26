//! The runner: builds each case into a project through `simplesim_core` commands, meshes
//! it with `simplesim_mesh::mesh_part`, solves it with `simplesim_solver::run_study`, and
//! records the measured values and their errors.

use crate::case::{
    Case, Component, Fields, Geometry, Level, Location, Measure, SectionFrom, TwoD, resolve_edges,
    resolve_faces,
};
use crate::gate::{self, MeasureGate};
use crate::sample;
use serde::{Deserialize, Serialize};
use simplesim_core::run::{FeMesh, RunControl, RunResults};
use simplesim_core::shell::SurfacePosition;
use simplesim_core::thin_results::SheetSide;
use simplesim_core::{
    Axis, Command, Dimension, ElementOrder, Face, InPlaneAxes, Material, MaterialId,
    MaterialSource, MeshSettings, MeshSize, PartId, Project, SectionId, SectionSource, Session,
    StepFile, StudyId, Target, Vec3,
};
use simplesim_solver::{SolveInput, SolvedFields};
use std::path::PathBuf;
use std::time::Instant;

/// Version of the JSON written by [`Report`]. Bumped when a field changes meaning or is
/// added. Version 2 adds `source`, `info`, `speed` and `draft_vs_high`; version 1 files
/// still read (the new fields take their defaults).
pub const SCHEMA_VERSION: u32 = 2;

/// The oldest version [`Report`] can be read from.
pub const OLDEST_SCHEMA_VERSION: u32 = 1;

/// How close (as a share of an element) a point may be to the mesh and still be read.
/// Surface points have round-off and, on curved faces, a little geometric error.
const SAMPLE_TOLERANCE: f64 = 0.02;

/// Why a case could not be set up or a run could not finish. The texts are for people.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum BenchError {
    /// The case itself is wrong (bad sizes, a face pick that matches nothing, ...).
    #[error("case '{case}': {message}")]
    Case {
        /// Case name.
        case: String,
        /// What is wrong.
        message: String,
    },
    /// Building or reading the geometry failed.
    #[error("case '{case}': geometry: {message}")]
    Geometry {
        /// Case name.
        case: String,
        /// What went wrong.
        message: String,
    },
    /// A command was refused while building the project.
    #[error("case '{case}': the project could not be built: {message}")]
    Project {
        /// Case name.
        case: String,
        /// What was refused.
        message: String,
    },
}

/// Which mesh size a run used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeLabel {
    /// First of the case's three sizes.
    Coarse,
    /// Second.
    Medium,
    /// Third (smallest).
    Fine,
    /// The automatic size the app uses by default.
    Auto,
}

impl SizeLabel {
    /// All four, in the order they are run.
    pub const ALL: [SizeLabel; 4] = [
        SizeLabel::Coarse,
        SizeLabel::Medium,
        SizeLabel::Fine,
        SizeLabel::Auto,
    ];

    /// "coarse", "medium", "fine" or "auto".
    pub fn name(self) -> &'static str {
        match self {
            SizeLabel::Coarse => "coarse",
            SizeLabel::Medium => "medium",
            SizeLabel::Fine => "fine",
            SizeLabel::Auto => "auto",
        }
    }

    /// The mesh size setting for `case` at this label.
    pub fn mesh_size(self, case: &Case) -> MeshSize {
        match self {
            SizeLabel::Coarse => MeshSize::Value {
                size: case.sizes[0],
            },
            SizeLabel::Medium => MeshSize::Value {
                size: case.sizes[1],
            },
            SizeLabel::Fine => MeshSize::Value {
                size: case.sizes[2],
            },
            SizeLabel::Auto => MeshSize::Auto,
        }
    }
}

/// One measured quantity in one run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasureResult {
    /// The measure's name.
    pub name: String,
    /// What was read.
    pub component: Component,
    /// The value SimpleSim gave (mm or MPa); `None` when it could not be read.
    pub value: Option<f64>,
    /// The reference value.
    pub reference: f64,
    /// Where the reference value comes from (empty in version 1 files).
    #[serde(default)]
    pub source: String,
    /// `|value - reference| / |reference|` (the absolute difference when the reference
    /// is zero).
    pub error: Option<f64>,
}

/// One run: a case at one element type and one mesh size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    /// Case name.
    pub case: String,
    /// "Tet4" or "Tet10" (2D cases: "Tri3" or "Tri6"; shells: "Shell3" or "Shell6").
    pub element: String,
    /// Which mesh size.
    pub size: SizeLabel,
    /// The element size (mm) asked for; `None` for the automatic size.
    pub size_mm: Option<f64>,
    /// Number of nodes.
    pub nodes: usize,
    /// Number of elements.
    pub elements: usize,
    /// Number of equations (3 per node; 2D cases: 2 per node; shells: 6).
    pub equations: usize,
    /// Time spent meshing (s).
    pub mesh_seconds: f64,
    /// Time spent solving (s).
    pub solve_seconds: f64,
    /// Force balance from the solver's own checks (`SolveChecks::force_balance`).
    pub force_balance_error: Option<f64>,
    /// The measured quantities.
    pub measures: Vec<MeasureResult>,
    /// Plain-English reason when the run did not finish.
    pub failure: Option<String>,
}

/// Everything one benchmark run produced; this is what `--json` writes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// [`SCHEMA_VERSION`].
    pub schema_version: u32,
    /// The level that was run.
    pub level: Level,
    /// Version of SimpleSim that produced it.
    pub simplesim_version: String,
    /// Every run.
    pub records: Vec<RunRecord>,
    /// The gate result of every measured quantity.
    pub gates: Vec<MeasureGate>,
    /// When, where and on what commit the run was made. Set by the command line; absent
    /// in version 1 files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<RunInfo>,
    /// Speed of each run (issue #45). Empty until the speed models run; the scoreboard
    /// shows its section only when there are records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speed: Vec<SpeedRecord>,
    /// Draft (Tet4, default mesh) against high quality (Tet10, default mesh) values of
    /// the same quantity. Empty until those cases run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub draft_vs_high: Vec<DraftVsHigh>,
}

/// Where and when a run was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunInfo {
    /// The day of the run, UTC, as `YYYY-MM-DD`.
    pub generated_on: String,
    /// The git commit that was run (`unknown` when it could not be found).
    pub commit: String,
    /// Operating system and processor type, e.g. `linux x86_64`.
    pub os: String,
    /// Number of logical processors.
    pub cpus: usize,
}

/// The speed of one run: how long meshing and solving took and how big the system was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeedRecord {
    /// Case name (the model).
    pub case: String,
    /// "Tet4" or "Tet10".
    pub element: String,
    /// Which mesh size.
    pub size: SizeLabel,
    /// Number of equations (degrees of freedom).
    pub equations: usize,
    /// Time spent meshing (s).
    pub mesh_seconds: f64,
    /// Time spent solving (s).
    pub solve_seconds: f64,
    /// Peak memory (MB); `None` when it was not measured.
    pub peak_memory_mb: Option<f64>,
}

/// One quantity read from a draft (Tet4) run and from a high quality (Tet10) run at the
/// default mesh size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftVsHigh {
    /// Case name.
    pub case: String,
    /// Measure name.
    pub measure: String,
    /// Unit of the values, e.g. "MPa" or "mm".
    pub unit: String,
    /// The draft value.
    pub draft: f64,
    /// The high quality value.
    pub high: f64,
}

impl Report {
    /// True when no gated quantity failed its gate.
    pub fn passed(&self) -> bool {
        self.gates.iter().all(|g| g.passed)
    }

    /// A short text table of the runs, then the gate failures (if any).
    pub fn table(&self) -> String {
        use std::fmt::Write as _;
        let mut t = String::new();
        let _ = writeln!(
            t,
            "{:<14} {:<6} {:<7} {:>8} {:>9} {:>7} {:>7}  {:<22} {:>13} {:>13} {:>10}",
            "case",
            "elem",
            "mesh",
            "nodes",
            "equations",
            "mesh s",
            "solve s",
            "quantity",
            "value",
            "reference",
            "error"
        );
        for r in &self.records {
            if let Some(why) = &r.failure {
                let _ = writeln!(
                    t,
                    "{:<14} {:<6} {:<7}  did not finish: {why}",
                    r.case,
                    r.element,
                    r.size.name()
                );
                continue;
            }
            for m in &r.measures {
                let value = m.value.map_or("-".to_string(), |v| format!("{v:.6}"));
                let err = m
                    .error
                    .map_or("-".to_string(), |e| format!("{:.4} %", 100.0 * e));
                let _ = writeln!(
                    t,
                    "{:<14} {:<6} {:<7} {:>8} {:>9} {:>7.2} {:>7.2}  {:<22} {:>13} {:>13.6} {:>10}",
                    r.case,
                    r.element,
                    r.size.name(),
                    r.nodes,
                    r.equations,
                    r.mesh_seconds,
                    r.solve_seconds,
                    m.name,
                    value,
                    m.reference,
                    err
                );
            }
        }
        for g in self.gates.iter().filter(|g| g.gated) {
            let _ = writeln!(
                t,
                "gate {}: {} / {}",
                if g.passed { "PASS" } else { "FAIL" },
                g.case,
                g.measure
            );
            for c in g.checks.iter().filter(|c| !c.passed) {
                let _ = writeln!(t, "    failed: {} ({})", c.name, c.detail);
            }
        }
        t
    }
}

/// A case built into a project, ready to run at any mesh setting.
pub struct Prepared {
    session: Session,
    study: StudyId,
    faces: Vec<Face>,
}

impl Prepared {
    /// The case's project, as built through commands.
    pub fn project(&self) -> &Project {
        self.session.project()
    }

    /// Sets the study's mesh settings (through the `SetMeshSettings` command).
    pub fn set_mesh_settings(&mut self, settings: MeshSettings) -> Result<(), String> {
        self.session
            .apply(Command::SetMeshSettings {
                study: self.study,
                settings,
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

fn geometry_bytes(case: &Case) -> Result<(String, Vec<u8>), BenchError> {
    let geometry_error = |message: String| BenchError::Geometry {
        case: case.name.clone(),
        message,
    };
    match &case.geometry {
        Geometry::Built(solid) => {
            let bytes =
                simplesim_mesh::build_step(solid).map_err(|e| geometry_error(e.to_string()))?;
            Ok((format!("{}.step", case.name), bytes))
        }
        Geometry::StepFile(name) => {
            // <repo>/verification/models/<name>, found from where this crate was compiled.
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
            let path = root.join("verification").join("models").join(name);
            let bytes = std::fs::read(&path)
                .map_err(|e| geometry_error(format!("could not read {}: {e}", path.display())))?;
            Ok((name.clone(), bytes))
        }
        Geometry::Surfaces { script, .. } => {
            let bytes = simplesim_mesh::testing::cad_of_script(script, "step")
                .map_err(|e| geometry_error(e.to_string()))?;
            Ok((format!("{}.step", case.name), bytes))
        }
    }
}

/// Builds the project of `case` through core commands: import the part, add the
/// material, a study, the fixtures (faces picked from the imported face facts, CAD edges
/// from the imported edge facts) and the loads, as the app and the command line do.
pub fn prepare(case: &Case) -> Result<Prepared, BenchError> {
    case.check().map_err(|message| BenchError::Case {
        case: case.name.clone(),
        message,
    })?;
    let (file_name, bytes) = geometry_bytes(case)?;
    let geometry_error = |e: simplesim_mesh::MeshError| BenchError::Geometry {
        case: case.name.clone(),
        message: e.to_string(),
    };
    // The command that adds the part, and its faces.
    let (add_part, faces) = if case.is_shell() {
        let cad = simplesim_mesh::read_cad(&file_name, &bytes).map_err(geometry_error)?;
        let surfaces = cad.surfaces.ok_or_else(|| BenchError::Geometry {
            case: case.name.clone(),
            message: "no surfaces in the file".into(),
        })?;
        let faces = surfaces.part.faces.clone();
        let step = StepFile::new(file_name, bytes);
        (surfaces.add_part(&case.name, step, Vec::new()), faces)
    } else {
        let imported = simplesim_core::timing::time("set-up: read the part and its faces", || {
            simplesim_mesh::import_cad(&file_name, &bytes)
        })
        .map_err(geometry_error)?;
        if let Some(two_d) = &case.two_d {
            return prepare_2d(case, two_d, file_name, bytes, imported.faces);
        }
        let faces = imported.faces.clone();
        let add_part = Command::AddPart {
            name: case.name.clone(),
            step: StepFile::new(file_name, bytes),
            faces: imported.faces,
            edges: imported.edges,
        };
        (add_part, faces)
    };
    let project_error = |message: String| BenchError::Project {
        case: case.name.clone(),
        message,
    };
    let case_error = |message: String| BenchError::Case {
        case: case.name.clone(),
        message,
    };
    let mut s = Session::new(Project::new(&case.name));
    let shell = case.is_shell();
    let apply = |s: &mut Session, cmd: Command| {
        if shell {
            // As the app does: the search for joints goes with every command.
            return simplesim_mesh::apply_with_joints(s, vec![cmd])
                .map(|(o, _)| (o.iter().flat_map(|o| &o.created).next()).map_or(0, |id| *id))
                .map_err(|e| project_error(e.to_string()));
        }
        s.apply(cmd)
            .map(|o| o.created.first().copied().unwrap_or(0))
            .map_err(|e| project_error(e.to_string()))
    };
    apply(&mut s, add_part)?;
    let added = (s.project().parts.first())
        .cloned()
        .ok_or_else(|| project_error("the part was not added".into()))?;
    let part = added.id;
    if let Geometry::Surfaces { thickness, .. } = &case.geometry {
        let mut shell =
            (added.shell.clone()).ok_or_else(|| project_error("the part is not a shell".into()))?;
        for f in &mut shell.faces {
            f.typed = Some(*thickness);
            f.position = Some(SurfacePosition::Middle);
        }
        apply(
            &mut s,
            Command::SetPartShell {
                part,
                faces: shell.faces,
                edges: shell.edges,
            },
        )?;
    }
    let material = MaterialId(apply(
        &mut s,
        Command::AddMaterial {
            material: Material {
                orthotropic: case.material.orthotropic,
                id: MaterialId(0),
                name: format!("{} material", case.name),
                youngs_modulus: case.material.youngs_modulus,
                poisson_ratio: case.material.poisson_ratio,
                density: case.material.density,
                yield_strength: case.material.yield_strength,
                ultimate_strength: None,
                compressive_strength: None,
                notes: "Benchmark material".into(),
                source: MaterialSource::User,
            },
        },
    )?);
    let study = StudyId(apply(
        &mut s,
        Command::NewStudy {
            name: case.name.clone(),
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
    for f in &case.fixtures {
        let faces = resolve_faces(&faces, &f.faces)
            .map_err(|e| case_error(format!("fixture '{}': {e}", f.name)))?;
        apply(
            &mut s,
            Command::AddFixture {
                study,
                name: f.name.clone(),
                target: Target::Faces { part, faces },
                kind: f.kind.clone(),
            },
        )?;
    }
    for f in &case.part_edge_fixtures {
        let edges = crate::case::resolve_part_edges(&added.edges, &f.edges)
            .map_err(|e| case_error(format!("fixture '{}': {e}", f.name)))?;
        apply(
            &mut s,
            Command::AddFixture {
                study,
                name: f.name.clone(),
                target: Target::PartEdges { part, edges },
                kind: f.kind.clone(),
            },
        )?;
    }
    for l in &case.loads {
        // Gravity acts on the whole part; every other load acts on faces.
        let target = if matches!(
            l.kind,
            simplesim_core::LoadKind::Gravity { .. } | simplesim_core::LoadKind::Centrifugal { .. }
        ) {
            Target::Body
        } else {
            let faces = resolve_faces(&faces, &l.faces)
                .map_err(|e| case_error(format!("load '{}': {e}", l.name)))?;
            Target::Faces { part, faces }
        };
        apply(
            &mut s,
            Command::AddLoad {
                study,
                name: l.name.clone(),
                target,
                kind: l.kind.clone(),
            },
        )?;
    }
    for l in &case.part_edge_loads {
        let edges = crate::case::resolve_part_edges(&added.edges, &l.edges)
            .map_err(|e| case_error(format!("load '{}': {e}", l.name)))?;
        apply(
            &mut s,
            Command::AddLoad {
                study,
                name: l.name.clone(),
                target: Target::PartEdges { part, edges },
                kind: l.kind.clone(),
            },
        )?;
    }
    // Check every measure's faces now, so a wrong pick is reported before any solve.
    for m in &case.measures {
        if let Location::MaxOnFaces(set) = &m.location {
            resolve_faces(&faces, set)
                .map_err(|e| case_error(format!("measure '{}': {e}", m.name)))?;
        }
    }
    Ok(Prepared {
        session: s,
        study,
        faces,
    })
}

fn vec3(v: [f64; 3]) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

/// Builds a 2D case into a project through core commands: part, material, the section cut
/// from the part (`section_shape`), a 2D study with the section's edges, then the edge
/// fixtures and edge loads (edges found by their geometry).
fn prepare_2d(
    case: &Case,
    two_d: &TwoD,
    file_name: String,
    bytes: Vec<u8>,
    faces: Vec<Face>,
) -> Result<Prepared, BenchError> {
    let project_error = |message: String| BenchError::Project {
        case: case.name.clone(),
        message,
    };
    let case_error = |message: String| BenchError::Case {
        case: case.name.clone(),
        message,
    };
    let mut s = Session::new(Project::new(&case.name));
    let apply = |s: &mut Session, cmd: Command| {
        s.apply(cmd)
            .map(|o| o.created)
            .map_err(|e| project_error(e.to_string()))
    };
    let first = |created: Vec<u64>| created.first().copied().unwrap_or(0);
    let part = PartId(first(apply(
        &mut s,
        Command::AddPart {
            name: case.name.clone(),
            step: StepFile::new(file_name, bytes),
            faces: faces.clone(),
            edges: Vec::new(),
        },
    )?));
    let material = MaterialId(first(apply(
        &mut s,
        Command::AddMaterial {
            material: Material {
                orthotropic: case.material.orthotropic,
                id: MaterialId(0),
                name: format!("{} material", case.name),
                youngs_modulus: case.material.youngs_modulus,
                poisson_ratio: case.material.poisson_ratio,
                density: case.material.density,
                yield_strength: case.material.yield_strength,
                ultimate_strength: None,
                compressive_strength: None,
                notes: "Benchmark material".into(),
                source: MaterialSource::User,
            },
        },
    )?));
    // The section: a flat face of the part, or the upright plane through the axis.
    let axis = two_d.section.axis.map(|(origin, direction)| Axis {
        origin: vec3(origin),
        direction: vec3(direction),
    });
    let source = match &two_d.section.from {
        SectionFrom::FlatFace(pick) => {
            let ids = resolve_faces(&faces, std::slice::from_ref(pick))
                .map_err(|e| case_error(format!("section: {e}")))?;
            match ids.as_slice() {
                [face] => SectionSource::FlatFace { face: *face },
                _ => {
                    return Err(case_error(format!(
                        "section: the pick must match exactly one face, it matched {}",
                        ids.len()
                    )));
                }
            }
        }
        SectionFrom::ThroughAxis => axis
            .as_ref()
            .and_then(simplesim_mesh::plane_from_axis)
            .ok_or_else(|| {
                case_error("section: a section through the axis needs an axis".into())
            })?,
    };
    let part_ref = s
        .project()
        .part(part)
        .cloned()
        .ok_or_else(|| project_error("the part was not added".into()))?;
    let axes = match two_d.section.axes {
        Some((u, v)) => InPlaneAxes {
            u: vec3(u),
            v: vec3(v),
        },
        None => simplesim_mesh::suggest_axes(&part_ref, &source, axis.as_ref()).map_err(|e| {
            BenchError::Geometry {
                case: case.name.clone(),
                message: e.to_string(),
            }
        })?,
    };
    let shape =
        simplesim_mesh::section_shape(&part_ref, &source, &axes, axis.as_ref()).map_err(|e| {
            BenchError::Geometry {
                case: case.name.clone(),
                message: e.to_string(),
            }
        })?;
    let created = apply(
        &mut s,
        Command::NewStudy2d {
            name: case.name.clone(),
            dimension: two_d.dimension,
            part,
            section_name: format!("{} section", case.name),
            source,
            axes,
            axis,
            edges: shape.edges.clone(),
        },
    )?;
    let (section, study) = match created.as_slice() {
        [section, study, ..] => (SectionId(*section), StudyId(*study)),
        _ => return Err(project_error("the 2D study was not created".into())),
    };
    apply(
        &mut s,
        Command::SetStudyMaterial {
            study,
            material: Some(material),
        },
    )?;
    for f in &two_d.fixtures {
        let edges = resolve_edges(&shape.edges, &f.edges)
            .map_err(|e| case_error(format!("fixture '{}': {e}", f.name)))?;
        apply(
            &mut s,
            Command::AddFixture {
                study,
                name: f.name.clone(),
                target: Target::Edges { section, edges },
                kind: f.kind.clone(),
            },
        )?;
    }
    for l in &two_d.loads {
        let target = if matches!(
            l.kind,
            simplesim_core::LoadKind::Gravity { .. } | simplesim_core::LoadKind::Centrifugal { .. }
        ) {
            Target::Body
        } else {
            let edges = resolve_edges(&shape.edges, &l.edges)
                .map_err(|e| case_error(format!("load '{}': {e}", l.name)))?;
            Target::Edges { section, edges }
        };
        apply(
            &mut s,
            Command::AddLoad {
                study,
                name: l.name.clone(),
                target,
                kind: l.kind.clone(),
            },
        )?;
    }
    Ok(Prepared {
        session: s,
        study,
        faces,
    })
}

/// What a finished solve hands to the measuring code.
struct Solved {
    mesh: std::sync::Arc<FeMesh>,
    fields: Fields,
    force_balance: f64,
    mesh_seconds: f64,
    solve_seconds: f64,
}

fn solve_prepared(
    case: &Case,
    prep: &mut Prepared,
    settings: MeshSettings,
) -> Result<Solved, String> {
    prep.session
        .apply(Command::SetMeshSettings {
            study: prep.study,
            settings,
        })
        .map_err(|e| e.to_string())?;
    let project = prep.session.project();
    let control = RunControl::new();
    if case.two_d.is_some() {
        let r = simplesim_solver::run_study_2d(
            project,
            prep.study,
            |p, sec, st, c| simplesim_mesh::mesh_section(p, sec, st, c).map_err(|e| e.to_string()),
            &control,
        )
        .map_err(|e| e.to_string())?;
        return Ok(Solved {
            mesh: r.mesh,
            fields: Fields {
                displacement: r.displacement,
                stress: r.stress,
                von_mises: r.von_mises,
            },
            force_balance: r.checks.force_balance,
            mesh_seconds: r.mesh_seconds,
            solve_seconds: r.solve_seconds,
        });
    }
    if case.is_shell() {
        let mesher = simplesim_mesh::GmshMesher;
        let r = simplesim_solver::adaptive::run(project, prep.study, &mesher, &control)
            .map_err(|e| e.to_string())?;
        return Ok(Solved {
            fields: middle_of_shell(&r),
            mesh: r.mesh,
            force_balance: r.checks.force_balance,
            mesh_seconds: r.mesh_seconds,
            solve_seconds: r.solve_seconds,
        });
    }
    let mesher = |part: &simplesim_core::Part,
                  settings: &MeshSettings,
                  ctl: &RunControl|
     -> Result<FeMesh, String> {
        simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
    };
    let Some(extra) = case.extra_constraints else {
        let r = simplesim_solver::run_study(project, prep.study, mesher, &control)
            .map_err(|e| e.to_string())?;
        return Ok(Solved {
            mesh: r.mesh,
            fields: Fields {
                displacement: r.displacement,
                stress: r.stress,
                von_mises: r.von_mises,
            },
            force_balance: r.checks.force_balance,
            mesh_seconds: r.mesh_seconds,
            solve_seconds: r.solve_seconds,
        });
    };
    // Bench-only constraints cannot go through the study run: mesh and solve by hand,
    // with the same inputs the study run would gather.
    solve_with_extra(project, prep.study, &mesher, extra, &control)
}

/// The movements of a shell and the stress in the middle of the sheet. A node where sheets meet has
/// one stress in each: no number then, so that a measure there fails.
fn middle_of_shell(r: &RunResults) -> Fields {
    let none = f64::NAN;
    let count = r.mesh.nodes.len();
    let mut found = vec![0; count];
    let mut fields = Fields {
        displacement: r.displacement.clone(),
        stress: vec![[none; 6]; count],
        von_mises: vec![none; count],
    };
    let shells = r.thin.iter().flat_map(|t| &t.shells);
    for v in shells.flat_map(|s| &s.values) {
        found[v.node] += 1;
        if found[v.node] == 1 {
            fields.stress[v.node] = *v.stress(SheetSide::Middle);
            fields.von_mises[v.node] = v.von_mises(SheetSide::Middle);
        } else {
            fields.stress[v.node] = [none; 6];
            fields.von_mises[v.node] = none;
        }
    }
    fields
}

fn solve_with_extra(
    project: &Project,
    study: StudyId,
    mesher: &dyn Fn(&simplesim_core::Part, &MeshSettings, &RunControl) -> Result<FeMesh, String>,
    extra: crate::case::ExtraConstraints,
    control: &RunControl,
) -> Result<Solved, String> {
    let gone = || "the study is incomplete".to_string();
    let s = project.study(study).ok_or_else(gone)?;
    let part = s.part.and_then(|p| project.part(p)).ok_or_else(gone)?;
    let material = project
        .material_cell(s.material_cell)
        .and_then(|c| c.material)
        .and_then(|m| project.material(m))
        .ok_or_else(gone)?;
    let settings = &project.mesh_cell(s.mesh_cell).ok_or_else(gone)?.settings;
    let fixtures = &project
        .fixture_cell(s.fixture_cell)
        .ok_or_else(gone)?
        .fixtures;
    let loads = &project.load_cell(s.load_cell).ok_or_else(gone)?.loads;
    let t0 = Instant::now();
    let mesh = mesher(part, settings, control)?;
    let mesh_seconds = t0.elapsed().as_secs_f64();
    let constraints = extra(&mesh);
    let t1 = Instant::now();
    let SolvedFields {
        displacement,
        stress,
        von_mises,
        checks,
        ..
    } = simplesim_solver::solve_with_extra_constraints(
        &SolveInput {
            material_orientation: None,
            mesh: &mesh,
            material,
            fixtures,
            loads,
            face_groups: &project.face_groups,
            dimension: simplesim_core::Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &part.faces,
            coordinate_systems: &project.coordinate_systems,
        },
        &constraints,
        control,
    )
    .map_err(|e| e.to_string())?;
    Ok(Solved {
        mesh: std::sync::Arc::new(mesh),
        fields: Fields {
            displacement,
            stress,
            von_mises,
        },
        force_balance: checks.force_balance,
        mesh_seconds,
        solve_seconds: t1.elapsed().as_secs_f64(),
    })
}

/// Reads `measure` from the solved fields.
pub fn measure_value(
    mesh: &FeMesh,
    fields: &Fields,
    faces: &[Face],
    measure: &Measure,
) -> Result<f64, String> {
    let value = match &measure.location {
        Location::Point(p) => sample::sample(mesh, *p, SAMPLE_TOLERANCE, |n| {
            measure.component.at_node(fields, n)
        })
        .ok_or_else(|| format!("the point {p:?} is outside the mesh"))?,
        Location::MaxOnFaces(set) => {
            let ids = resolve_faces(faces, set)?;
            let mut best: Option<f64> = None;
            for id in ids {
                for tri in mesh.face_tris.get(&id).into_iter().flatten() {
                    for &n in tri {
                        let v = measure.component.at_node(fields, n);
                        if best.is_none_or(|b| v.abs() > b.abs()) {
                            best = Some(v);
                        }
                    }
                }
            }
            best.ok_or("the picked faces have no mesh triangles")?
        }
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err("the value is not a number".into())
    }
}

/// `|value - reference| / |reference|`, or the absolute difference for a zero reference.
pub fn relative_error(value: f64, reference: f64) -> f64 {
    if reference == 0.0 {
        value.abs()
    } else {
        (value - reference).abs() / reference.abs()
    }
}

/// Runs `case` once at `order` and `size` and records the result. Never panics or fails:
/// a run that cannot finish gives a record whose `failure` says why.
pub fn run_once(
    case: &Case,
    prep: &mut Prepared,
    order: ElementOrder,
    size: SizeLabel,
) -> RunRecord {
    let element = match order {
        ElementOrder::Linear => case.draft_element(),
        ElementOrder::Quadratic => case.high_element(),
    };
    let mut record = RunRecord {
        case: case.name.clone(),
        element: element.into(),
        size,
        size_mm: match size.mesh_size(case) {
            MeshSize::Value { size } => Some(size),
            MeshSize::Auto => None,
        },
        nodes: 0,
        elements: 0,
        equations: 0,
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
        force_balance_error: None,
        measures: Vec::new(),
        failure: None,
    };
    let settings = MeshSettings {
        element: order,
        size: size.mesh_size(case),
        min_size: None,
        curvature: None,
        controls: Vec::new(),
        adaptive: None,
        draft_shells: case.is_shell() && order == ElementOrder::Linear,
    };
    let solved = match solve_prepared(case, prep, settings) {
        Ok(s) => s,
        Err(why) => {
            record.failure = Some(why);
            return record;
        }
    };
    record.nodes = solved.mesh.nodes.len();
    record.elements = solved.mesh.element_count();
    record.equations = solved.mesh.equation_count();
    record.mesh_seconds = solved.mesh_seconds;
    record.solve_seconds = solved.solve_seconds;
    record.force_balance_error = Some(solved.force_balance).filter(|v| v.is_finite());
    for m in &case.measures {
        let value = measure_value(&solved.mesh, &solved.fields, &prep.faces, m);
        let (value, failure) = match value {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(format!("'{}': {e}", m.name))),
        };
        if record.failure.is_none() {
            record.failure = failure;
        }
        record.measures.push(MeasureResult {
            name: m.name.clone(),
            component: m.component,
            value,
            reference: m.reference,
            source: m.source.clone(),
            error: value.map(|v| relative_error(v, m.reference)),
        });
    }
    record
}

/// Runs one case at every element type and mesh size and returns the records. A case
/// that cannot be set up gives a failure record for each run instead of stopping.
pub fn run_case(case: &Case, progress: &mut dyn FnMut(&str)) -> Vec<RunRecord> {
    run_case_at(case, Level::Nightly, progress)
}

/// The mesh sizes `case` runs at `level`: all of them, except the fine mesh when the
/// case's `fine_level` is above `level`.
pub fn sizes_at(case: &Case, level: Level) -> Vec<SizeLabel> {
    SizeLabel::ALL
        .into_iter()
        .filter(|s| *s != SizeLabel::Fine || case.fine_level <= level)
        .collect()
}

/// [`run_case`] at `level`: the sizes of [`sizes_at`].
pub fn run_case_at(case: &Case, level: Level, progress: &mut dyn FnMut(&str)) -> Vec<RunRecord> {
    let sizes = sizes_at(case, level);
    let mut records = Vec::new();
    let failed = |why: String| -> Vec<RunRecord> {
        let mut out = Vec::new();
        for element in [case.draft_element(), case.high_element()] {
            for size in SizeLabel::ALL {
                out.push(RunRecord {
                    case: case.name.clone(),
                    element: element.into(),
                    size,
                    size_mm: None,
                    nodes: 0,
                    elements: 0,
                    equations: 0,
                    mesh_seconds: 0.0,
                    solve_seconds: 0.0,
                    force_balance_error: None,
                    measures: Vec::new(),
                    failure: Some(why.clone()),
                });
            }
        }
        out
    };
    let mut prep = match prepare(case) {
        Ok(p) => p,
        Err(e) => return failed(e.to_string()),
    };
    for order in [ElementOrder::Quadratic, ElementOrder::Linear] {
        for &size in &sizes {
            progress(&format!(
                "{} {} {}",
                case.name,
                if order == ElementOrder::Quadratic {
                    case.high_element()
                } else {
                    case.draft_element()
                },
                size.name()
            ));
            records.push(run_once(case, &mut prep, order, size));
        }
    }
    records
}

/// The cases of `all` that run at `level` (`Pr` runs only `Pr` cases; `Nightly` runs all),
/// narrowed to `name` when given.
pub fn select_cases(all: Vec<Case>, level: Level, name: Option<&str>) -> Vec<Case> {
    all.into_iter()
        .filter(|c| c.level <= level && name.is_none_or(|n| c.name == n))
        .collect()
}

/// Runs `cases` and gathers the report with its gates.
pub fn run_cases(cases: &[Case], level: Level, progress: &mut dyn FnMut(&str)) -> Report {
    let mut records = Vec::new();
    let mut gates = Vec::new();
    for case in cases {
        let r = run_case_at(case, level, progress);
        gates.extend(gate::evaluate_at(case, &r, level));
        records.extend(r);
    }
    Report {
        schema_version: SCHEMA_VERSION,
        level,
        simplesim_version: env!("CARGO_PKG_VERSION").to_string(),
        records,
        gates,
        info: None,
        speed: Vec::new(),
        draft_vs_high: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nightly_fine_mesh_is_left_out_of_the_pull_request_run() {
        let mut case = crate::cases::bar();
        assert_eq!(sizes_at(&case, Level::Pr), SizeLabel::ALL.to_vec());
        case.fine_level = Level::Nightly;
        let pr = sizes_at(&case, Level::Pr);
        assert!(!pr.contains(&SizeLabel::Fine) && pr.len() == 3);
        assert_eq!(sizes_at(&case, Level::Nightly), SizeLabel::ALL.to_vec());
    }

    #[test]
    fn relative_error_handles_zero_reference() {
        assert!((relative_error(1.01, 1.0) - 0.01).abs() < 1e-15);
        assert!((relative_error(-0.99, -1.0) - 0.01).abs() < 1e-15);
        assert_eq!(relative_error(0.25, 0.0), 0.25);
    }

    #[test]
    fn a_failed_gate_fails_the_report_and_shows_in_the_table() {
        let report = Report {
            schema_version: SCHEMA_VERSION,
            level: Level::Pr,
            simplesim_version: "0".into(),
            records: Vec::new(),
            info: None,
            speed: Vec::new(),
            draft_vs_high: Vec::new(),
            gates: vec![MeasureGate {
                case: "demo".into(),
                measure: "tip".into(),
                gated: true,
                checks: vec![crate::gate::GateCheck {
                    name: "fine mesh within 1.0000 %".into(),
                    passed: false,
                    detail: "error 2.0000 %".into(),
                }],
                passed: false,
            }],
        };
        assert!(!report.passed());
        let t = report.table();
        assert!(t.contains("FAIL") && t.contains("fine mesh within"), "{t}");
    }
}
