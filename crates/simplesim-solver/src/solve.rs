//! Assembly, sparse solve and stress recovery for a linear static study.
//!
//! Method (Zienkiewicz & Taylor, ch. 1 and 9): K u = f with constrained degrees of
//! freedom eliminated, K assembled from element matrices into a symmetric sparse
//! matrix and factorised by sparse Cholesky (faer). Ported from FEASolver
//! `fea-core/src/{assembly,solve,bc,results}.rs`.

use crate::element::{self, MAX_ND, MAX_NN, Mat6};
use crate::loads::{self, EdgeMap, FaceLoad};
use faer::linalg::solvers::Solve;
use faer::sparse::{SparseColMat, SymbolicSparseColMat};
use faer::{Mat, Side};
use simplesim_core::run::{FeMesh, Point, RunControl, Stage, TET_EDGES, von_mises};
use simplesim_core::{
    FaceGroup, FaceId, Fixture, FixtureKind, ForceDirection, ForceDistribution, Load, LoadKind,
    Material, Target,
};
use std::collections::BTreeSet;
use thiserror::Error;

/// Everything [`solve`] needs.
#[derive(Debug, Clone, Copy)]
pub struct SolveInput<'a> {
    /// The finite element mesh (Tet4 or Tet10).
    pub mesh: &'a FeMesh,
    /// The material: E (MPa) and Poisson's ratio.
    pub material: &'a Material,
    /// Supports. M1: only `FixtureKind::Fixed`; suppressed ones are skipped.
    pub fixtures: &'a [Fixture],
    /// Loads. M1: forces and pressure; suppressed ones are skipped.
    pub loads: &'a [Load],
    /// Face groups, to resolve `Target::FaceGroup`.
    pub face_groups: &'a [FaceGroup],
}

/// The per-node results of a solve; indexed like `mesh.nodes`.
#[derive(Debug, Clone, PartialEq)]
pub struct SolvedFields {
    /// Displacement of each node (mm).
    pub displacement: Vec<Point>,
    /// Stress at each node (MPa; xx, yy, zz, xy, yz, zx): the average of the values
    /// the elements around the node give. Tet4: the constant element stress. Tet10:
    /// the element stress evaluated at the node itself.
    pub stress: Vec<[f64; 6]>,
    /// Von Mises stress at each node (MPa), from `stress`.
    pub von_mises: Vec<f64>,
    /// Sum of the reaction forces at the supports (N).
    pub reaction_total: Point,
    /// Sum of the applied loads (N).
    pub applied_total: Point,
}

/// Why a solve did not produce results. The texts are shown to the user.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SolveError {
    /// No fixtures were given.
    #[error("There is no fixture. Add a fixture to hold the part in place.")]
    NoFixtures,
    /// Something is set up that this version cannot solve yet.
    #[error("{0}")]
    NotSupported(String),
    /// The supports leave the part free to move.
    #[error("The part can move freely \u{2014} add a fixture.")]
    FreeToMove,
    /// A fixture or load acts on faces that do not exist in the mesh. Holds its name.
    #[error("'{0}' does not touch any face of the part. Pick its faces again.")]
    EmptyTarget(String),
    /// The user pressed Cancel.
    #[error("The run was cancelled.")]
    Cancelled,
    /// Anything else (bad mesh, numerical trouble).
    #[error("The solver could not finish: {0}")]
    Numerical(String),
}

/// Lower triangle of a symmetric sparse matrix, compressed sparse column. Row indices
/// within a column are sorted and unique.
struct SymCsc {
    n: usize,
    col_ptr: Vec<usize>,
    row_idx: Vec<usize>,
    val: Vec<f64>,
}

impl SymCsc {
    /// Pattern for every pair of free equations whose nodes share an element.
    fn pattern(
        conn: &[usize],
        nn: usize,
        n_nodes: usize,
        eq: &[Option<usize>],
        n_eq: usize,
    ) -> Self {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
        for nodes in conn.chunks(nn) {
            for &a in nodes {
                adj[a].extend_from_slice(nodes);
            }
        }
        for a in adj.iter_mut() {
            a.sort_unstable();
            a.dedup();
        }
        let mut cols: Vec<Vec<usize>> = vec![Vec::new(); n_eq];
        for (node, neighbours) in adj.iter().enumerate() {
            for dc in 0..3 {
                let Some(c) = eq[3 * node + dc] else {
                    continue;
                };
                let col = &mut cols[c];
                for &nb in neighbours {
                    for dr in 0..3 {
                        if let Some(r) = eq[3 * nb + dr]
                            && r >= c
                        {
                            col.push(r);
                        }
                    }
                }
                col.sort_unstable();
                col.dedup();
            }
        }
        let mut col_ptr = Vec::with_capacity(n_eq + 1);
        col_ptr.push(0);
        let mut row_idx = Vec::new();
        for col in cols {
            row_idx.extend_from_slice(&col);
            col_ptr.push(row_idx.len());
        }
        let nnz = row_idx.len();
        Self {
            n: n_eq,
            col_ptr,
            row_idx,
            val: vec![0.0; nnz],
        }
    }

    /// Adds `v` at (r, c). Entries above the diagonal are ignored (their mirror image
    /// supplies them).
    fn add(&mut self, r: usize, c: usize, v: f64) -> Result<(), SolveError> {
        if r < c {
            return Ok(());
        }
        let (s, e) = (self.col_ptr[c], self.col_ptr[c + 1]);
        let k = self.row_idx[s..e].binary_search(&r).map_err(|_| {
            SolveError::Numerical("internal error: matrix entry outside its pattern".into())
        })?;
        self.val[s + k] += v;
        Ok(())
    }
}

/// How often (in elements) the assembly loops look at the Cancel flag.
const CANCEL_STRIDE: usize = 256;

fn check_cancel(control: &RunControl) -> Result<(), SolveError> {
    if control.is_cancelled() {
        Err(SolveError::Cancelled)
    } else {
        Ok(())
    }
}

fn set_stage(control: &RunControl, stage: Stage, fraction: f64) {
    control.update(|p| {
        p.stage = stage;
        p.fraction = fraction;
    });
}

/// The faces a target stands for.
fn target_faces(
    target: &Target,
    groups: &[FaceGroup],
    what: &str,
) -> Result<Vec<FaceId>, SolveError> {
    match target {
        Target::Faces { faces, .. } => Ok(faces.clone()),
        Target::FaceGroup { group } => groups
            .iter()
            .find(|g| g.id == *group)
            .map(|g| g.faces.clone())
            .ok_or_else(|| SolveError::EmptyTarget(what.to_string())),
        _ => Err(SolveError::NotSupported(format!(
            "'{what}' is not set on faces of a 3D part, which is all this version can solve."
        ))),
    }
}

/// Solves the linear static problem. See the module documentation for the method.
///
/// Fixtures of kind `Fixed` hold every node of their faces (mid-edge nodes too) in all
/// three directions. Forces and pressures become consistent nodal loads. Checks the
/// Cancel flag between stages and while assembling.
pub fn solve(input: &SolveInput, control: &RunControl) -> Result<SolvedFields, SolveError> {
    solve_with_extra_constraints(input, &[], control)
}

/// [`solve`] with extra zero-displacement constraints `(node, direction 0..=2)`.
/// For tests that need a bar held only against rigid-body motion; not part of the app.
#[doc(hidden)]
pub fn solve_with_extra_constraints(
    input: &SolveInput,
    extra: &[(usize, usize)],
    control: &RunControl,
) -> Result<SolvedFields, SolveError> {
    check_cancel(control)?;
    let mesh = input.mesh;
    mesh.validate().map_err(SolveError::Numerical)?;
    let quadratic = mesh.is_quadratic();
    let nn = if quadratic { 10 } else { 4 };
    let nd = 3 * nn;
    let n_nodes = mesh.nodes.len();
    let n_dof = 3 * n_nodes;
    control.update(|p| {
        p.nodes = Some(n_nodes);
        p.elements = Some(mesh.element_count());
        p.equations = Some(mesh.equation_count());
    });
    set_stage(control, Stage::Assembling, 0.30);

    let m = input.material;
    if !(m.youngs_modulus > 0.0 && m.poisson_ratio > -1.0 && m.poisson_ratio < 0.5) {
        return Err(SolveError::Numerical(
            "The material needs a positive Young's modulus and a Poisson's ratio below 0.5.".into(),
        ));
    }
    let d: Mat6 = element::elasticity(m.youngs_modulus, m.poisson_ratio);

    // Element connectivity (corners, then mid-edge nodes) and the edge -> mid-node map.
    let mut conn = Vec::with_capacity(mesh.tets.len() * nn);
    let mut edges: Option<EdgeMap> = None;
    for (e, t) in mesh.tets.iter().enumerate() {
        conn.extend_from_slice(t);
        if quadratic {
            conn.extend_from_slice(&mesh.mid[e]);
        }
    }
    if quadratic {
        let mut map = EdgeMap::new();
        for (t, mid) in mesh.tets.iter().zip(&mesh.mid) {
            for (k, [a, b]) in TET_EDGES.iter().enumerate() {
                let (p, q) = (t[*a].min(t[*b]), t[*a].max(t[*b]));
                map.insert((p, q), mid[k]);
            }
        }
        edges = Some(map);
    }

    // Fixtures.
    let mut fixed = vec![false; n_dof];
    let mut any_fixture = false;
    for fx in input.fixtures.iter().filter(|f| !f.suppressed) {
        if !matches!(fx.kind, FixtureKind::Fixed) {
            return Err(SolveError::NotSupported(format!(
                "'{}': only fully fixed supports can be solved in this version.",
                fx.name
            )));
        }
        let faces = target_faces(&fx.target, input.face_groups, &fx.name)?;
        let mut touched = false;
        for fid in faces {
            for tri in mesh.face_tris.get(&fid).into_iter().flatten() {
                touched = true;
                for n in loads::tri_nodes(tri, edges.as_ref())? {
                    fixed[3 * n..3 * n + 3].fill(true);
                }
            }
        }
        if !touched {
            return Err(SolveError::EmptyTarget(fx.name.clone()));
        }
        any_fixture = true;
    }
    for &(node, dir) in extra {
        if node >= n_nodes || dir > 2 {
            return Err(SolveError::Numerical("bad extra constraint".into()));
        }
        fixed[3 * node + dir] = true;
        any_fixture = true;
    }
    if !any_fixture {
        return Err(SolveError::NoFixtures);
    }

    // Loads.
    let mut f = vec![0.0; n_dof];
    for load in input.loads.iter().filter(|l| !l.suppressed) {
        let (load_of, per_face) = match &load.kind {
            LoadKind::Force {
                direction,
                distribution,
            } => {
                let l = match direction {
                    ForceDirection::Vector { force } => {
                        FaceLoad::Vector([force.x, force.y, force.z])
                    }
                    ForceDirection::Normal { magnitude } => FaceLoad::Normal(*magnitude),
                };
                (l, *distribution == ForceDistribution::PerFace)
            }
            LoadKind::Pressure { value } => (FaceLoad::Pressure(*value), false),
            _ => {
                return Err(SolveError::NotSupported(format!(
                    "'{}': this kind of load cannot be solved in this version.",
                    load.name
                )));
            }
        };
        let faces = target_faces(&load.target, input.face_groups, &load.name)?;
        let faces: BTreeSet<FaceId> = faces.into_iter().collect();
        let groups: Vec<Vec<[usize; 3]>> = if per_face {
            faces
                .iter()
                .filter_map(|id| mesh.face_tris.get(id))
                .cloned()
                .collect()
        } else {
            vec![
                faces
                    .iter()
                    .filter_map(|id| mesh.face_tris.get(id))
                    .flatten()
                    .copied()
                    .collect(),
            ]
        };
        if groups.iter().all(|g| g.is_empty()) {
            return Err(SolveError::EmptyTarget(load.name.clone()));
        }
        for tris in groups.iter().filter(|g| !g.is_empty()) {
            loads::add_face_load(&mesh.nodes, tris, edges.as_ref(), load_of, &mut f)?;
        }
    }
    let mut applied_total = [0.0; 3];
    for n in 0..n_nodes {
        for k in 0..3 {
            applied_total[k] += f[3 * n + k];
        }
    }

    // Equation numbering.
    let mut eq = vec![None; n_dof];
    let mut n_eq = 0;
    for (dof, is_fixed) in fixed.iter().enumerate() {
        if !is_fixed {
            eq[dof] = Some(n_eq);
            n_eq += 1;
        }
    }
    if n_eq == 0 {
        return Err(SolveError::Numerical("every node is fixed".into()));
    }

    // Assembly.
    let mut k = SymCsc::pattern(&conn, nn, n_nodes, &eq, n_eq);
    let mut ke = vec![0.0; MAX_ND * MAX_ND].into_boxed_slice();
    let ke: &mut [f64; MAX_ND * MAX_ND] = (&mut *ke)
        .try_into()
        .map_err(|_| SolveError::Numerical("internal error".into()))?;
    let coords = |nodes: &[usize]| -> [Point; MAX_NN] {
        let mut x = [[0.0; 3]; MAX_NN];
        for (i, &n) in nodes.iter().enumerate() {
            x[i] = mesh.nodes[n];
        }
        x
    };
    for (e, nodes) in conn.chunks(nn).enumerate() {
        if e % CANCEL_STRIDE == 0 {
            check_cancel(control)?;
            set_stage(
                control,
                Stage::Assembling,
                0.30 + 0.20 * e as f64 / mesh.tets.len() as f64,
            );
        }
        element::stiffness(nn, &coords(nodes), &d, ke).ok_or_else(|| {
            SolveError::Numerical(format!("Element {e} is inverted or has no volume."))
        })?;
        for a in 0..nd {
            let Some(r) = eq[3 * nodes[a / 3] + a % 3] else {
                continue;
            };
            for b in 0..nd {
                if let Some(c) = eq[3 * nodes[b / 3] + b % 3] {
                    k.add(r, c, ke[a * nd + b])?;
                }
            }
        }
    }

    // Right-hand side and solve.
    check_cancel(control)?;
    set_stage(control, Stage::Solving, 0.50);
    let mut rhs = vec![0.0; n_eq];
    for (dof, e) in eq.iter().enumerate() {
        if let Some(e) = e {
            rhs[*e] = f[dof];
        }
    }
    let x = solve_cholesky(&k, &rhs)?;
    let mut u = vec![0.0; n_dof];
    for (dof, e) in eq.iter().enumerate() {
        if let Some(e) = e {
            u[dof] = x[*e];
        }
    }
    // A part that can move freely gives a (nearly) singular matrix; rounding may let the
    // factorisation through, so also reject absurd movements (1000 x the part size).
    let size = simplesim_core::run::bounds_of(&mesh.nodes)
        .map(|(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0_f64, f64::max))
        .unwrap_or(1.0);
    if u.iter()
        .any(|v| !v.is_finite() || v.abs() > 1000.0 * size.max(1e-9))
    {
        return Err(SolveError::FreeToMove);
    }
    check_cancel(control)?;
    set_stage(control, Stage::Stresses, 0.85);

    // Stresses at nodes (averaged over the elements around each node) and reactions.
    let mut sum = vec![[0.0; 6]; n_nodes];
    let mut count = vec![0u32; n_nodes];
    let mut internal = vec![0.0; n_dof];
    for (e, nodes) in conn.chunks(nn).enumerate() {
        if e % CANCEL_STRIDE == 0 {
            check_cancel(control)?;
        }
        let x = coords(nodes);
        let mut ue = [0.0; MAX_ND];
        for a in 0..nd {
            ue[a] = u[3 * nodes[a / 3] + a % 3];
        }
        let s = element::nodal_stress(nn, &x, &d, &ue)
            .ok_or_else(|| SolveError::Numerical(format!("Element {e} is inverted.")))?;
        for (i, si) in s.iter().enumerate() {
            let n = nodes[i];
            for c in 0..6 {
                sum[n][c] += si[c];
            }
            count[n] += 1;
        }
        let fe = element::internal_force(nn, &x, &d, &ue)
            .ok_or_else(|| SolveError::Numerical(format!("Element {e} is inverted.")))?;
        for a in 0..nd {
            internal[3 * nodes[a / 3] + a % 3] += fe[a];
        }
    }
    let stress: Vec<[f64; 6]> = sum
        .iter()
        .zip(&count)
        .map(|(s, &c)| {
            let c = f64::from(c.max(1));
            std::array::from_fn(|i| s[i] / c)
        })
        .collect();
    let vm = stress.iter().map(von_mises).collect();
    // Reaction at a constrained dof = internal force − applied force there.
    let mut reaction_total = [0.0; 3];
    for (dof, is_fixed) in fixed.iter().enumerate() {
        if *is_fixed {
            reaction_total[dof % 3] += internal[dof] - f[dof];
        }
    }
    let displacement = u.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
    Ok(SolvedFields {
        displacement,
        stress,
        von_mises: vm,
        reaction_total,
        applied_total,
    })
}

/// Sparse Cholesky (LLT) solve of K x = b with faer.
fn solve_cholesky(k: &SymCsc, b: &[f64]) -> Result<Vec<f64>, SolveError> {
    let symbolic =
        SymbolicSparseColMat::new_checked(k.n, k.n, k.col_ptr.clone(), None, k.row_idx.clone());
    let mat = SparseColMat::new(symbolic, k.val.clone());
    let llt = mat
        .sp_cholesky(Side::Lower)
        .map_err(|_| SolveError::FreeToMove)?;
    let rhs = Mat::from_fn(k.n, 1, |i, _| b[i]);
    let x = llt.solve(&rhs);
    Ok((0..k.n).map(|i| x[(i, 0)]).collect())
}
