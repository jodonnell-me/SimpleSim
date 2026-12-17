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
    pub face_tris: BTreeMap<FaceId, Vec<[usize; 3]>>,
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

/// Everything a run of `study` depends on, hashed (SHA-256, hex). Renames do not
/// change it. `None` if the study does not exist.
pub fn study_inputs_hash(project: &Project, study: StudyId) -> Option<String> {
    #[derive(Serialize)]
    struct Inputs<'a> {
        dimension: &'a crate::model::Dimension,
        part_sha256: Option<&'a str>,
        material: Option<(f64, f64, f64, Option<f64>)>,
        mesh: &'a crate::model::MeshSettings,
        fixtures: Vec<(&'a Target, &'a crate::model::FixtureKind)>,
        loads: Vec<(&'a Target, &'a crate::model::LoadKind)>,
        face_groups: Vec<(&'a crate::ids::FaceGroupId, &'a Vec<FaceId>)>,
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
    let inputs = Inputs {
        dimension: &s.dimension,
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
            .map(|f| (&f.target, &f.kind))
            .collect(),
        loads: project
            .load_cell(s.load_cell)?
            .loads
            .iter()
            .filter(|l| !l.suppressed)
            .map(|l| (&l.target, &l.kind))
            .collect(),
        face_groups: project
            .face_groups
            .iter()
            .map(|g| (&g.id, &g.faces))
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

    #[test]
    fn bounds_of_points() {
        assert_eq!(bounds_of(&[]), None);
        let b = bounds_of(&[[1.0, -2.0, 3.0], [-1.0, 4.0, 0.0]]);
        assert_eq!(b, Some(([-1.0, -2.0, 0.0], [1.0, 4.0, 3.0])));
    }
}
