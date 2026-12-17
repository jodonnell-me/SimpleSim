//! Meshes, results and run control, shared by the mesher, the solver and the app.
//!
//! Nothing here is saved in `project.json`: a run lives in memory (see
//! `docs/DATA_MODEL.md`, "Runs"). Units: mm, N, MPa; Z is up.

use crate::ids::{FaceId, StudyId};
use crate::model::{Project, Target};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A point in mm.
pub type Point = [f64; 3];

/// The edges of a tetrahedron, as corner pairs, in the order the mid-edge nodes of a
/// Tet10 are stored: (0,1), (1,2), (0,2), (0,3), (1,3), (2,3). This is VTK's
/// quadratic-tetra order (Gmsh lists the last two the other way round: the mesher
/// converts).
pub const TET_EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [0, 2], [0, 3], [1, 3], [2, 3]];

/// Triangulated surface of a part, for drawing and face picking. Made at import; not
/// saved (it is rebuilt from the embedded STEP file when a project is opened).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DisplayMesh {
    /// Vertex positions (mm).
    pub positions: Vec<Point>,
    /// Outward vertex normals (unit), one per position.
    pub normals: Vec<Point>,
    /// Triangles (indices into `positions`), counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
    /// The CAD face each triangle belongs to (same length as `triangles`).
    pub triangle_faces: Vec<FaceId>,
    /// CAD edges as polylines (mm), drawn as dark lines over the shaded part.
    pub edges: Vec<Vec<Point>>,
}

impl DisplayMesh {
    /// Axis-aligned bounding box (min, max), or `None` if there are no positions.
    pub fn bounds(&self) -> Option<(Point, Point)> {
        bounds_of(&self.positions)
    }
}

/// Axis-aligned bounding box of points, or `None` if empty.
pub fn bounds_of(points: &[Point]) -> Option<(Point, Point)> {
    let first = *points.first()?;
    let mut lo = first;
    let mut hi = first;
    for p in points {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    Some((lo, hi))
}

/// A tetrahedral finite element mesh, linear (Tet4) or quadratic (Tet10).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeMesh {
    /// Node coordinates (mm): corner nodes and, for Tet10, mid-edge nodes.
    pub nodes: Vec<Point>,
    /// Corner nodes of each tetrahedron, positively oriented (positive volume).
    pub tets: Vec<[usize; 4]>,
    /// Mid-edge nodes of each tetrahedron in [`TET_EDGES`] order. Empty for Tet4;
    /// otherwise one entry per tetrahedron.
    pub mid: Vec<[usize; 6]>,
    /// Boundary triangles (corner nodes, outward normal by the right-hand rule),
    /// grouped by the CAD face they lie on. Fixtures and loads find their nodes here.
    /// For Tet10 the triangle's mid-edge nodes are found from `tets`/`mid` through
    /// [`TET_EDGES`] (an edge → mid-node map).
    pub face_tris: BTreeMap<FaceId, Vec<[usize; 3]>>,
    /// Plain-English notes from the mesher about this mesh (for example that the
    /// automatic size was kept coarser than thin walls need). Empty when there is
    /// nothing to say. Runs are not saved, so this is not part of the file format.
    pub notes: Vec<String>,
}

impl FeMesh {
    /// True for a Tet10 mesh.
    pub fn is_quadratic(&self) -> bool {
        !self.mid.is_empty()
    }

    /// "Tet4" or "Tet10".
    pub fn element_name(&self) -> &'static str {
        if self.is_quadratic() { "Tet10" } else { "Tet4" }
    }

    /// Number of elements.
    pub fn element_count(&self) -> usize {
        self.tets.len()
    }

    /// Number of equations (3 per node).
    pub fn equation_count(&self) -> usize {
        3 * self.nodes.len()
    }

    /// Checks the mesh is usable: node indices in range, one mid-node set per
    /// tetrahedron (Tet10) or none (Tet4), and every tetrahedron with positive volume.
    /// The mesher calls this before handing a mesh over; the solver calls it again.
    pub fn validate(&self) -> Result<(), String> {
        let n = self.nodes.len();
        if self.tets.is_empty() {
            return Err("The mesh has no elements.".into());
        }
        if !self.mid.is_empty() && self.mid.len() != self.tets.len() {
            return Err(format!(
                "The mesh is inconsistent: {} elements but {} sets of mid-edge nodes.",
                self.tets.len(),
                self.mid.len()
            ));
        }
        let in_range = |i: &usize| *i < n;
        let bad_index = self.tets.iter().any(|t| !t.iter().all(in_range))
            || self.mid.iter().any(|m| !m.iter().all(in_range))
            || self
                .face_tris
                .values()
                .flatten()
                .any(|t| !t.iter().all(in_range));
        if bad_index {
            return Err("The mesh refers to a node that does not exist.".into());
        }
        let flipped = self
            .tets
            .iter()
            .filter(|t| tet_volume(&self.nodes, t) <= 0.0)
            .count();
        if flipped > 0 {
            return Err(format!(
                "The mesh has {flipped} element(s) with zero or negative volume."
            ));
        }
        Ok(())
    }
}

/// Signed volume of the tetrahedron with corners `t` (mm³): (p1−p0)·((p2−p0)×(p3−p0)) / 6.
/// Positive is the orientation SimpleSim uses. Indices must be in range.
pub fn tet_volume(nodes: &[Point], t: &[usize; 4]) -> f64 {
    let p = |i: usize| nodes[t[i]];
    let (p0, p1, p2, p3) = (p(0), p(1), p(2), p(3));
    let a = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let b = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let c = [p3[0] - p0[0], p3[1] - p0[1], p3[2] - p0[2]];
    let cross = [
        b[1] * c[2] - b[2] * c[1],
        b[2] * c[0] - b[0] * c[2],
        b[0] * c[1] - b[1] * c[0],
    ];
    (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0
}

/// Largest relative residual `|K u - f| / |f|` that counts as an accurate solve.
pub const RESIDUAL_LIMIT: f64 = 1e-6;
/// Largest force imbalance (fraction of the load) that counts as balanced.
pub const FORCE_BALANCE_LIMIT: f64 = 1e-3;

/// One line of the solve checks, ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckLine {
    /// True if the check passed (shown with a tick), false for a warning.
    pub ok: bool,
    /// Plain-English text, starting with the tick or warning sign.
    pub text: String,
}

/// What was checked after solving. Not saved with the project.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SolveChecks {
    /// Relative residual `|K u - f| / |f|` of the equations that were solved; OK up to
    /// [`RESIDUAL_LIMIT`] (1e-6).
    pub residual: f64,
    /// Force imbalance `|applied + reaction|` divided by the largest of |applied|,
    /// |reaction| and the sum of the nodal force magnitudes (so a pure torque, whose forces
    /// cancel, is judged against the forces it really applies), as a fraction (not a
    /// percentage); OK up to [`FORCE_BALANCE_LIMIT`] (1e-3, i.e. 0.1 %).
    pub force_balance: f64,
}

impl SolveChecks {
    /// True if the forces balance. (A value that is not a number is not OK.)
    pub fn balance_ok(&self) -> bool {
        self.force_balance <= FORCE_BALANCE_LIMIT
    }

    /// True if the solver answer is accurate.
    pub fn residual_ok(&self) -> bool {
        self.residual <= RESIDUAL_LIMIT
    }

    /// True if every check passed.
    pub fn all_ok(&self) -> bool {
        self.balance_ok() && self.residual_ok()
    }

    /// One plain-English line per check: force balance first, then solver accuracy.
    pub fn lines(&self) -> Vec<CheckLine> {
        let balance = if self.balance_ok() {
            CheckLine {
                ok: true,
                text: format!(
                    "\u{2713} Forces balance ({:.3} %)",
                    self.force_balance * 100.0
                ),
            }
        } else {
            CheckLine {
                ok: false,
                text: format!(
                    "\u{26a0} Forces do not balance ({:.3} % off). Check the loads and supports.",
                    self.force_balance * 100.0
                ),
            }
        };
        let accuracy = if self.residual_ok() {
            CheckLine {
                ok: true,
                text: format!(
                    "\u{2713} Solver answer is accurate (residual {:.0e})",
                    self.residual
                ),
            }
        } else {
            CheckLine {
                ok: false,
                text: format!(
                    "\u{26a0} The solver answer is not accurate (residual {:.0e}). Check the mesh for very thin or bad elements.",
                    self.residual
                ),
            }
        };
        vec![balance, accuracy]
    }
}

/// Results of one run of a study. Per-node values are indexed like `mesh.nodes`.
#[derive(Debug, Clone)]
pub struct RunResults {
    /// The study that was run.
    pub study: StudyId,
    /// [`study_inputs_hash`] when the run started: if it no longer matches, the results
    /// are out of date.
    pub inputs_hash: String,
    /// The mesh used.
    pub mesh: Arc<FeMesh>,
    /// Displacement of each node (mm).
    pub displacement: Vec<Point>,
    /// Stress at each node, averaged from the elements around it (MPa), in the order
    /// xx, yy, zz, xy, yz, zx.
    pub stress: Vec<[f64; 6]>,
    /// Von Mises stress at each node (MPa), from `stress`.
    pub von_mises: Vec<f64>,
    /// Yield strength of the material (MPa), if known; used for the factor of safety.
    pub yield_strength: Option<f64>,
    /// Sum of the reaction forces at the fixtures (N).
    pub reaction_total: Point,
    /// Sum of the applied loads (N).
    pub applied_total: Point,
    /// The checks made after solving.
    pub checks: SolveChecks,
    /// Time spent meshing (s).
    pub mesh_seconds: f64,
    /// Time spent solving (s).
    pub solve_seconds: f64,
}

impl RunResults {
    /// Displacement magnitude at each node (mm).
    pub fn displacement_magnitude(&self) -> Vec<f64> {
        self.displacement
            .iter()
            .map(|u| (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt())
            .collect()
    }

    /// Factor of safety at each node: yield strength / von Mises stress (the maximum
    /// von Mises criterion). `None` without a yield strength. Where the stress is zero
    /// the value is `f64::INFINITY`.
    pub fn factor_of_safety(&self) -> Option<Vec<f64>> {
        let sy = self.yield_strength?;
        Some(
            self.von_mises
                .iter()
                .map(|&s| if s > 0.0 { sy / s } else { f64::INFINITY })
                .collect(),
        )
    }
}

/// Von Mises equivalent stress from stress components (xx, yy, zz, xy, yz, zx), MPa.
///
/// σ_vm = √(½[(σxx−σyy)² + (σyy−σzz)² + (σzz−σxx)²] + 3(τxy² + τyz² + τzx²))
/// (e.g. Budynas & Nisbett, *Shigley's Mechanical Engineering Design*, 10th ed., eq. 5-15).
pub fn von_mises(s: &[f64; 6]) -> f64 {
    let [xx, yy, zz, xy, yz, zx] = *s;
    (0.5 * ((xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2))
        + 3.0 * (xy * xy + yz * yz + zx * zx))
        .sqrt()
}

/// What a target means for a run: face targets as a sorted face list (face groups
/// expanded, order and duplicates ignored); other targets as they are.
#[derive(Serialize)]
enum TargetKey<'a> {
    Faces(Vec<FaceId>),
    Other(&'a Target),
}

fn target_key<'a>(project: &Project, target: &'a Target) -> TargetKey<'a> {
    let faces = match target {
        Target::Faces { faces, .. } => Some(faces.clone()),
        Target::FaceGroup { group } => Some(
            project
                .face_group(*group)
                .map(|g| g.faces.clone())
                .unwrap_or_default(),
        ),
        _ => None,
    };
    match faces {
        Some(mut f) => {
            f.sort();
            f.dedup();
            TargetKey::Faces(f)
        }
        None => TargetKey::Other(target),
    }
}

/// Everything a run of `study` depends on, hashed (SHA-256, hex): dimension, section,
/// solver settings, the part's file, the material values, mesh settings and the
/// unsuppressed fixtures and loads (face groups resolved to their faces). Names do not
/// change it. `None` if the study does not exist.
pub fn study_inputs_hash(project: &Project, study: StudyId) -> Option<String> {
    #[derive(Serialize)]
    struct Inputs<'a> {
        dimension: &'a crate::model::Dimension,
        section: Option<&'a crate::model::Section>,
        solver: &'a crate::model::SolverSettings,
        part_sha256: Option<&'a str>,
        material: Option<(f64, f64, f64, Option<f64>)>,
        mesh: &'a crate::model::MeshSettings,
        fixtures: Vec<(TargetKey<'a>, &'a crate::model::FixtureKind)>,
        loads: Vec<(TargetKey<'a>, &'a crate::model::LoadKind)>,
    }
    let s = project.study(study)?;
    let material = project
        .material_cell(s.material_cell)
        .and_then(|c| c.material)
        .and_then(|m| project.material(m))
        .map(|m| {
            (
                m.youngs_modulus,
                m.poisson_ratio,
                m.density,
                m.yield_strength,
            )
        });
    // Sections carry a name; hash a copy without it.
    let section = s.section.and_then(|id| project.section(id)).map(|sec| {
        let mut sec = sec.clone();
        sec.name.clear();
        sec
    });
    let inputs = Inputs {
        dimension: &s.dimension,
        section: section.as_ref(),
        solver: &s.solver_settings,
        part_sha256: s
            .part
            .and_then(|p| project.part(p))
            .map(|p| p.step.sha256.as_str()),
        material,
        mesh: &project.mesh_cell(s.mesh_cell)?.settings,
        fixtures: project
            .fixture_cell(s.fixture_cell)?
            .fixtures
            .iter()
            .filter(|f| !f.suppressed)
            .map(|f| (target_key(project, &f.target), &f.kind))
            .collect(),
        loads: project
            .load_cell(s.load_cell)?
            .loads
            .iter()
            .filter(|l| !l.suppressed)
            .map(|l| (target_key(project, &l.target), &l.kind))
            .collect(),
    };
    let json = serde_json::to_vec(&inputs).ok()?;
    Some(format!("{:x}", Sha256::digest(&json)))
}

/// Stage of a run, for the progress strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage {
    /// Not started.
    #[default]
    Waiting,
    /// Making the mesh.
    Meshing,
    /// Building the equations.
    Assembling,
    /// Solving the equations.
    Solving,
    /// Working out stresses.
    Stresses,
    /// Finished.
    Done,
}

impl Stage {
    /// Plain-English label ("Meshing", "Solving", ...).
    pub fn label(self) -> &'static str {
        match self {
            Stage::Waiting => "Waiting",
            Stage::Meshing => "Meshing",
            Stage::Assembling => "Building equations",
            Stage::Solving => "Solving",
            Stage::Stresses => "Working out stresses",
            Stage::Done => "Done",
        }
    }
}

/// A snapshot of run progress.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// Current stage.
    pub stage: Stage,
    /// Fraction of the whole run done, 0..=1.
    pub fraction: f64,
    /// Number of mesh nodes, once known.
    pub nodes: Option<usize>,
    /// Number of elements, once known.
    pub elements: Option<usize>,
    /// Number of equations, once known.
    pub equations: Option<usize>,
}

/// Shared between a background run and the window: progress out, Cancel in.
/// Cheap to clone (all clones share the same state).
#[derive(Debug, Clone, Default)]
pub struct RunControl {
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Progress>>,
}

impl RunControl {
    /// A fresh control: not cancelled, no progress.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the run to stop as soon as it can.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// True once [`RunControl::cancel`] has been called.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// The latest progress.
    pub fn progress(&self) -> Progress {
        match self.progress.lock() {
            Ok(p) => p.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Changes the progress (called by the mesher and solver).
    pub fn update(&self, f: impl FnOnce(&mut Progress)) {
        match self.progress.lock() {
            Ok(mut p) => f(&mut p),
            Err(poisoned) => f(&mut poisoned.into_inner()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn von_mises_of_uniaxial_and_pure_shear() {
        // Uniaxial: σ_vm = σ. Pure shear: σ_vm = √3 τ.
        assert!((von_mises(&[100.0, 0.0, 0.0, 0.0, 0.0, 0.0]) - 100.0).abs() < 1e-12);
        let t = 10.0;
        assert!((von_mises(&[0.0, 0.0, 0.0, t, 0.0, 0.0]) - 3f64.sqrt() * t).abs() < 1e-12);
        // Hydrostatic: zero.
        assert!(von_mises(&[5.0, 5.0, 5.0, 0.0, 0.0, 0.0]).abs() < 1e-12);
    }

    #[test]
    fn run_control_is_shared_between_clones() {
        let a = RunControl::new();
        let b = a.clone();
        b.update(|p| p.fraction = 0.5);
        b.cancel();
        assert!(a.is_cancelled());
        assert_eq!(a.progress().fraction, 0.5);
    }

    fn unit_tet() -> FeMesh {
        FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            tets: vec![[0, 1, 2, 3]],
            ..Default::default()
        }
    }

    #[test]
    fn validate_mesh() {
        let m = unit_tet();
        assert!((tet_volume(&m.nodes, &m.tets[0]) - 1.0 / 6.0).abs() < 1e-15);
        assert_eq!(m.validate(), Ok(()));
        let mut flipped = m.clone();
        flipped.tets[0] = [0, 2, 1, 3];
        assert!(flipped.validate().is_err());
        let mut out_of_range = m.clone();
        out_of_range.tets[0][3] = 9;
        assert!(out_of_range.validate().is_err());
        let mut bad_mid = m.clone();
        bad_mid.mid = vec![[0; 6], [0; 6]];
        assert!(bad_mid.validate().is_err());
        assert!(FeMesh::default().validate().is_err());
    }

    #[test]
    fn factor_of_safety() {
        let mut r = RunResults {
            study: StudyId(1),
            inputs_hash: String::new(),
            mesh: Arc::new(unit_tet()),
            displacement: vec![[3.0, 4.0, 0.0], [0.0; 3]],
            stress: vec![[0.0; 6]; 2],
            von_mises: vec![100.0, 0.0],
            yield_strength: Some(250.0),
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        };
        assert_eq!(r.factor_of_safety(), Some(vec![2.5, f64::INFINITY]));
        assert_eq!(r.displacement_magnitude(), vec![5.0, 0.0]);
        r.yield_strength = None;
        assert_eq!(r.factor_of_safety(), None);
    }

    #[test]
    fn solve_check_wording() {
        let ok = SolveChecks {
            residual: 3e-12,
            force_balance: 0.0,
        };
        assert!(ok.all_ok());
        let lines = ok.lines();
        assert_eq!(lines[0].text, "\u{2713} Forces balance (0.000 %)");
        assert!(
            lines[1]
                .text
                .starts_with("\u{2713} Solver answer is accurate")
        );
        assert!(lines.iter().all(|l| l.ok));
        let bad = SolveChecks {
            residual: 3e-4,
            force_balance: 0.01,
        };
        assert!(!bad.all_ok());
        let lines = bad.lines();
        assert!(
            !lines[0].ok
                && lines[0]
                    .text
                    .starts_with("\u{26a0} Forces do not balance (1.000 % off)")
        );
        assert_eq!(
            lines[1].text,
            "\u{26a0} The solver answer is not accurate (residual 3e-4). Check the mesh for very thin or bad elements."
        );
        let nan = SolveChecks {
            residual: f64::NAN,
            force_balance: f64::NAN,
        };
        assert!(!nan.all_ok());
    }

    #[test]
    fn bounds_of_points() {
        assert_eq!(bounds_of(&[]), None);
        let b = bounds_of(&[[1.0, -2.0, 3.0], [-1.0, 4.0, 0.0]]);
        assert_eq!(b, Some(([-1.0, -2.0, 0.0], [1.0, 4.0, 3.0])));
    }
}
