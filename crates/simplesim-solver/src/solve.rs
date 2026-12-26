//! Assembly, sparse solve and stress recovery for a linear static study.
//!
//! Method (Zienkiewicz & Taylor, ch. 1 and 9): K u = f with constrained degrees of
//! freedom eliminated (rollers and prescribed movements by a nodal coordinate
//! transformation, see `constraints`), K assembled from element matrices into a symmetric sparse
//! matrix and factorised by sparse Cholesky (faer), with the equations in nested-dissection
//! order (see `ordering`). Ported from FEASolver `fea-core/src/{assembly,solve,bc,results}.rs`.

use crate::checks;
use crate::constraints::{self, Constraints, NodeFrame};
use crate::coupling::{RefFrame, RigidCoupling};
use crate::element::{self, MAX_ND, MAX_NN, Mat6};
use crate::field_loads;
use crate::free_parts::{self, FreePartsUsed};
use crate::hinge::{self, HingeAxis};
use crate::loads::{self, EdgeMap, FaceLoad};
use crate::local_axes::{self, CylAxis, CylMovements};
use crate::ordering::{self, NodeGraph};
use crate::springs::{self, Spring};
use crate::submodel::CutReaction;
use faer::dyn_stack::{MemBuffer, MemStack};
use faer::linalg::cholesky::ldlt::factor::LdltError;
use faer::linalg::cholesky::llt::factor::LltError;
use faer::sparse::linalg::LltError as SparseLltError;
use faer::sparse::linalg::cholesky::{
    LdltRef, LltRef, SymbolicCholesky, SymbolicCholeskyRaw, SymmetricOrdering,
    factorize_symbolic_cholesky,
};
use faer::sparse::{FaerError, SparseColMatRef, SymbolicSparseColMatRef};
use faer::{Conj, MatMut, Side};
use simplesim_core::run::{FeMesh, Point, RunControl, SolveChecks, Stage, TET_EDGES, von_mises};
use simplesim_core::timing;
use simplesim_core::{
    CompiledMagnitude, CoordinateSystem, Dimension, EdgeGroup, Face, FaceGroup, FaceId, Fixture,
    FixtureKind, ForceDirection, ForceDistribution, FreeParts, Load, LoadKind, Material,
    MaterialOrientation, Target,
};
use std::collections::BTreeSet;
use std::time::Instant;
use thiserror::Error;

/// Everything [`solve`] needs.
#[derive(Debug, Clone, Copy)]
pub struct SolveInput<'a> {
    /// The finite element mesh (Tet4 / Tet10, or Tri3 / Tri6 for 2D studies).
    pub mesh: &'a FeMesh,
    /// The material: E (MPa) and Poisson's ratio, or its orthotropic values.
    pub material: &'a Material,
    /// Which way an orthotropic material's directions 1, 2, 3 point (world axes); `None`
    /// means the default, direction 1 along X and 3 along Z. Ignored for a material that
    /// is the same in every direction.
    pub material_orientation: Option<&'a MaterialOrientation>,
    /// Supports: fixed, roller, hinge (3D), prescribed displacement and elastic support;
    /// suppressed ones are skipped.
    pub fixtures: &'a [Fixture],
    /// Loads: forces, pressure and torque; suppressed ones are skipped.
    pub loads: &'a [Load],
    /// Face groups, to resolve `Target::FaceGroup`.
    pub face_groups: &'a [FaceGroup],
    /// The study's dimension: `Solid3d` for a tetrahedron mesh; plane stress (with its
    /// thickness), plane strain or axisymmetric for a 2D (triangle) mesh.
    pub dimension: Dimension,
    /// Edge groups, to resolve `Target::EdgeGroup` (2D).
    pub edge_groups: &'a [EdgeGroup],
    /// The part's CAD faces (3D), for facts the mesh does not carry: a hinge reads the
    /// axis of its cylinder faces here. May be empty when no hinge is used.
    pub part_faces: &'a [Face],
    /// The project's coordinate systems, for loads given in a local system (an
    /// equation's x, y, z and r, a force per area's direction, a spin axis) and for forces
    /// and set movements along a local system's axes. May be empty when none is used.
    pub coordinate_systems: &'a [CoordinateSystem],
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
    /// Strain at each node (xx, yy, zz, then engineering shears γxy, γyz, γzx): the
    /// average of the element strains B·u at the node, like `stress` (from the
    /// displacements, not from the stress). 2D: in world axes, see
    /// `simplesim_core::run::RunResults::strain` for the out-of-plane strain.
    pub strain: Vec<[f64; 6]>,
    /// Sum of the reaction forces at the supports (N).
    pub reaction_total: Point,
    /// Sum of the applied loads (N).
    pub applied_total: Point,
    /// Moment of all the applied loads about the world origin (N·mm), remote forces and
    /// moments included. 3D only (zero in 2D).
    pub applied_moment: Point,
    /// Moment of all the support reactions about the world origin (N·mm); balances
    /// `applied_moment`. 3D only (zero in 2D).
    pub reaction_moment: Point,
    /// The reaction of each entry of `SolveInput::fixtures` (N, global axes), in the same
    /// order; zero for suppressed ones. Where supports share a node, each constrained
    /// direction counts for the support that introduced it first. An elastic support's
    /// reaction is the force of its springs on the part.
    pub support_reactions: Vec<Point>,
    /// The moment of each entry of `support_reactions` about the world origin (N·mm),
    /// same order and rules. 2D: see `simplesim_core::run::FixtureReaction`.
    pub support_moments: Vec<Point>,
    /// The reaction of each entry of `SolveInput::fixtures` in its own directions (same
    /// order; see `simplesim_core::run::OwnReaction`): for a cylindrical fixture [radial
    /// force N, moment about the axis N·mm, axial force N]; for a set movement along a
    /// local coordinate system the force along that system's x, y, z axes (N); `None`
    /// for the other kinds and for suppressed fixtures.
    pub support_own: Vec<Option<Point>>,
    /// What was checked after solving: residual, force balance and moment balance (see
    /// `simplesim_core::run::MomentBalance`).
    pub checks: SolveChecks,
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
    /// Found before solving: the supports leave these rigid-body motions free. Holds
    /// the full message, e.g. "The part can slide in Y and spin about X \u{2014} add a
    /// fixture or roller."
    #[error("{0}")]
    FreeMotion(String),
    /// A fixture or load acts on faces that do not exist in the mesh. Holds its name.
    #[error("'{0}' does not touch any face of the part. Pick its faces again.")]
    EmptyTarget(String),
    /// The user pressed Cancel.
    #[error("The run was cancelled.")]
    Cancelled,
    /// The equations need more memory than the computer can give.
    #[error(
        "This model is too big for the memory on this computer \u{2014} use a larger element size."
    )]
    TooBig,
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
    /// Pattern for every pair of free equations whose nodes share an element, plus the
    /// `extra` (row, column) pairs (either order; for the equations of rigid remote loads).
    /// `graph` is the node graph of the elements ([`NodeGraph::from_elements`]); `eq` the
    /// equation of each degree of freedom, numbered node after node (the free equations of
    /// a node are consecutive, as [`ordering::number_equations`] gives them).
    ///
    /// The columns are made in order straight into the compressed arrays: the rows of a
    /// node's columns are the sorted equations of the node and its neighbours, so each
    /// column is a tail of that one list. Gives exactly the pattern of building it from the
    /// element lists (test `the_pattern_from_the_node_graph_is_the_same`).
    fn pattern(
        graph: &NodeGraph,
        eq: &[Option<usize>],
        n_eq: usize,
        extra: &[(usize, usize)],
    ) -> Self {
        let n_nodes = graph.len();
        // Extra entries as (column, row), lower triangle, sorted and unique.
        let mut extra_cols: Vec<(usize, usize)> = extra
            .iter()
            .map(|&(a, b)| (a.min(b), a.max(b)))
            .filter(|&(_, r)| r < n_eq)
            .collect();
        extra_cols.sort_unstable();
        extra_cols.dedup();
        // The node whose first free equation each equation is (usize::MAX: none).
        let mut first_of = vec![usize::MAX; n_eq];
        for v in 0..n_nodes {
            if let Some(c) = eq.get(3 * v).copied().flatten()
                && c < n_eq
            {
                first_of[c] = v;
            }
        }
        let mut col_ptr = Vec::with_capacity(n_eq + 1);
        col_ptr.push(0);
        let mut row_idx: Vec<usize> = Vec::new();
        // In one piece if there is room, so that it does not grow by copying.
        let free: Vec<usize> = eq.chunks(3).map(|e| e.iter().flatten().count()).collect();
        let _ = row_idx.try_reserve_exact(entries_of(graph, &free) + extra_cols.len());
        let mut rows: Vec<usize> = Vec::new();
        let mut merged: Vec<usize> = Vec::new();
        let mut x = 0;
        // Adds column `c` from the sorted rows `tail` (all >= c) and its extra entries.
        let mut push_column = |c: usize, tail: &[usize], row_idx: &mut Vec<usize>| {
            let start = x;
            while x < extra_cols.len() && extra_cols[x].0 == c {
                x += 1;
            }
            if start == x {
                row_idx.extend_from_slice(tail);
            } else {
                merged.clear();
                merged.extend_from_slice(tail);
                merged.extend(extra_cols[start..x].iter().map(|&(_, r)| r));
                merged.sort_unstable();
                merged.dedup();
                row_idx.extend_from_slice(&merged);
            }
            col_ptr.push(row_idx.len());
        };
        let mut c = 0;
        while c < n_eq {
            let v = first_of[c];
            if v == usize::MAX {
                // An equation of no node (a rigid remote load's): extra entries only.
                push_column(c, &[], &mut row_idx);
                c += 1;
                continue;
            }
            // A node in some element has neighbours; it then also neighbours itself.
            rows.clear();
            let neighbours = &graph.adj[graph.xadj[v]..graph.xadj[v + 1]];
            if !neighbours.is_empty() {
                for &w in std::iter::once(&v).chain(neighbours) {
                    rows.extend((0..3).filter_map(|k| eq[3 * w + k]));
                }
                rows.sort_unstable();
            }
            let mut nf = 0;
            while nf < 3 && eq[3 * v + nf] == Some(c + nf) {
                nf += 1;
            }
            for cj in c..c + nf {
                let from = rows.partition_point(|&r| r < cj);
                push_column(cj, &rows[from..], &mut row_idx);
            }
            c += nf;
        }
        let nnz = row_idx.len();
        Self {
            n: n_eq,
            col_ptr,
            row_idx,
            val: vec![0.0; nnz],
        }
    }

    /// The pattern as it was built before the node graph was reused (#247): from the
    /// element lists, one list per node and one per column. Kept to check [`Self::pattern`].
    #[cfg(test)]
    fn pattern_reference(
        conn: &[usize],
        nn: usize,
        n_nodes: usize,
        eq: &[Option<usize>],
        n_eq: usize,
        extra: &[(usize, usize)],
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
            }
        }
        for &(a, b) in extra {
            let (r, c) = (a.max(b), a.min(b));
            if c < n_eq && r < n_eq {
                cols[c].push(r);
            }
        }
        for col in cols.iter_mut() {
            col.sort_unstable();
            col.dedup();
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

    /// The pattern of the upper triangle (the transpose of the stored lower one), compressed
    /// sparse column with sorted rows: `(col_ptr, row_idx)`.
    fn upper_pattern(&self) -> (Vec<usize>, Vec<usize>) {
        let mut col_ptr = vec![0usize; self.n + 1];
        for &r in &self.row_idx {
            col_ptr[r + 1] += 1;
        }
        for i in 0..self.n {
            col_ptr[i + 1] += col_ptr[i];
        }
        let mut next = col_ptr.clone();
        let mut row_idx = vec![0usize; self.row_idx.len()];
        // Columns of the lower triangle in increasing order give sorted upper columns.
        for c in 0..self.n {
            for &r in &self.row_idx[self.col_ptr[c]..self.col_ptr[c + 1]] {
                row_idx[next[r]] = c;
                next[r] += 1;
            }
        }
        (col_ptr, row_idx)
    }

    /// y = K x for the symmetric matrix stored as its lower triangle.
    fn mul_vec(&self, x: &[f64]) -> Vec<f64> {
        let mut y = vec![0.0; self.n];
        for c in 0..self.n {
            for p in self.col_ptr[c]..self.col_ptr[c + 1] {
                let (r, v) = (self.row_idx[p], self.val[p]);
                y[r] += v * x[c];
                if r != c {
                    y[c] += v * x[r];
                }
            }
        }
        y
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

/// How many entries the lower triangle of K has, from the node graph and the free equations of every node.
fn entries_of(graph: &NodeGraph, n_free: &[usize]) -> usize {
    let row = |v: usize| {
        let near = &graph.adj[graph.xadj[v]..graph.xadj[v + 1]];
        let others: usize = near.iter().map(|w| n_free[*w]).sum();
        // Half of the entries with other nodes, and the own triangle.
        n_free[v] * others + n_free[v] * (n_free[v] + 1)
    };
    (0..graph.len()).map(row).sum::<usize>() / 2
}

/// Memory of one entry of K while it is made and its factor is looked at: its row twice and its value.
const BYTES_PER_ENTRY: usize = 24;
/// What must stay free for everything else (bytes).
const SPARE: usize = 200 << 20;
/// What each thread of the matrix library asks for at least (bytes): twice the largest cache of the
/// processor, without looking whether it is there. It uses little of it.
const PER_THREAD: usize = 128 << 20;

/// Refuses a model for which the computer cannot give this much more memory. A failed request in the
/// middle of the work would end the whole program, and Linux grants every request and ends the program
/// when it uses the memory; so this asks beforehand.
fn room_for(bytes: usize) -> Result<(), SolveError> {
    let bytes = bytes.saturating_add(SPARE);
    let threads = faer::get_global_parallelism().degree();
    let work = threads.saturating_mul((2 * largest_cache().unwrap_or(0)).max(PER_THREAD));
    let mut probe: Vec<u8> = Vec::new();
    probe
        .try_reserve_exact(bytes.saturating_add(work))
        .map_err(|_| SolveError::TooBig)?;
    drop(probe);
    match free_memory() {
        Some(free) if free < bytes => Err(SolveError::TooBig),
        _ => Ok(()),
    }
}

/// The largest cache of the processor (bytes), if Linux tells it.
fn largest_cache() -> Option<usize> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let path = "/sys/devices/system/cpu/cpu0/cache/index3/size";
    let text = std::fs::read_to_string(path).ok()?;
    let kib: usize = text.trim().strip_suffix('K')?.parse().ok()?;
    kib.checked_mul(1024)
}

/// The memory that Linux can still give (bytes); `None` elsewhere, where a request that cannot be met fails.
fn free_memory() -> Option<usize> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let of = |name: &str| -> Option<usize> {
        let line = text.lines().find(|l| l.starts_with(name))?;
        line.split_whitespace().nth(1)?.parse().ok()
    };
    Some((of("MemAvailable:")? + of("SwapFree:").unwrap_or(0)) << 10)
}

/// How often (in elements) the assembly loops look at the Cancel flag.
pub(crate) const CANCEL_STRIDE: usize = 256;

pub(crate) fn check_cancel(control: &RunControl) -> Result<(), SolveError> {
    if control.is_cancelled() {
        Err(SolveError::Cancelled)
    } else {
        Ok(())
    }
}

pub(crate) fn set_stage(control: &RunControl, stage: Stage, fraction: f64) {
    control.update(|p| {
        p.stage = stage;
        p.fraction = fraction;
    });
}

/// The faces a target stands for.
pub(crate) fn target_faces(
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

/// The conditions (global direction, value in mm) a fixed support or a prescribed
/// movement puts on each of its nodes: all three axes held at 0, or each listed axis
/// moved by its value, along the axes of the movement's coordinate system (the world
/// axes without one; see `local_axes`). Empty for the other kinds, which are not
/// per-node conditions.
pub(crate) fn point_conditions(
    kind: &FixtureKind,
    systems: &[CoordinateSystem],
    name: &str,
) -> Result<Vec<([f64; 3], f64)>, SolveError> {
    Ok(match kind {
        FixtureKind::Fixed => {
            let axes = local_axes::frame_axes(&simplesim_core::coords::Frame::GLOBAL);
            axes.into_iter().map(|e| (e, 0.0)).collect()
        }
        FixtureKind::Displacement { x, y, z, system } => {
            let frame = local_axes::system_frame(systems, *system, name)?;
            let axes = local_axes::frame_axes(&frame);
            [x, y, z]
                .into_iter()
                .zip(axes)
                .filter_map(|(v, e)| v.map(|v| (e, v)))
                .collect()
        }
        _ => Vec::new(),
    })
}

/// Solves the linear static problem. See the module documentation for the method.
///
/// Fixtures of kind `Fixed` hold every node of their faces (mid-edge nodes too) in all
/// three directions; on CAD edges of the part (`Target::PartEdges`) a fixed support or
/// a prescribed movement holds every node on those edges the same way (a movement along a
/// local coordinate system's axes when it names one, see `local_axes`); a hinge holds the
/// radial and axial movement of its cylinder faces (see `hinge`); a cylindrical fixture
/// holds or moves each of its radial, round-the-axis and axial directions (see
/// `local_axes`); an elastic support adds springs along the face normal (see `springs`).
/// A force along a local coordinate system is turned into world components.
/// Forces and pressures become consistent nodal loads. Checks the
/// Cancel flag between stages and while assembling.
pub fn solve(input: &SolveInput, control: &RunControl) -> Result<SolvedFields, SolveError> {
    solve_with_extra_constraints(input, &[], control)
}

/// [`solve`] with extra zero-displacement constraints `(node, direction 0..=2)` (2D
/// meshes: direction 0 = u, 1 = v of the section, in section axes).
/// For tests that need a bar held only against rigid-body motion; not part of the app.
#[doc(hidden)]
pub fn solve_with_extra_constraints(
    input: &SolveInput,
    extra: &[(usize, usize)],
    control: &RunControl,
) -> Result<SolvedFields, SolveError> {
    solve_inner(input, extra, FreeParts::Stop, control)
}

/// The body of every solve: [`solve_with_extra_constraints`] with the study's "Parts
/// without enough fixtures" setting `free` (see `free_parts`).
pub(crate) fn solve_inner(
    input: &SolveInput,
    extra: &[(usize, usize)],
    free: FreeParts,
    control: &RunControl,
) -> Result<SolvedFields, SolveError> {
    solve_with_cut(input, extra, free, None, control).map(|(fields, _)| fields)
}

/// [`solve_inner`], and for a submodel (see `submodel`) the movement (mm) that `cut` gives
/// some nodes: held in the directions no fixture holds. What the cut did comes back apart
/// from the fixtures' reactions; it is `None` without a cut. 3D and `FreeParts::Stop` only.
pub(crate) fn solve_with_cut(
    input: &SolveInput,
    extra: &[(usize, usize)],
    free: FreeParts,
    cut: Option<&[(usize, Point)]>,
    control: &RunControl,
) -> Result<(SolvedFields, Option<CutReaction>), SolveError> {
    check_cancel(control)?;
    if let Some(why) = simplesim_core::run::not_solved_yet(input.fixtures, input.loads) {
        return Err(SolveError::NotSupported(why));
    }
    let mesh = input.mesh;
    mesh.validate().map_err(SolveError::Numerical)?;
    if let Some(frame) = &mesh.plane {
        if cut.is_some() {
            return Err(crate::submodel::only_3d());
        }
        return crate::solve2d::solve_2d(input, frame, extra, free, control).map(|r| (r, None));
    }
    if input.dimension.is_2d() {
        return Err(SolveError::NotSupported(
            "This 2D study was given a 3D mesh. Run it again to make a 2D mesh.".into(),
        ));
    }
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
    let d: Mat6 = crate::orthotropic::elasticity_3d(m, input.material_orientation)?;

    let setup = timing::Stage::begin("solve: connectivity and edge map");
    let (conn, edges) = connectivity(mesh);
    setup.end();

    let supports_and_loads = timing::Stage::begin("solve: supports and loads");
    let part_size = simplesim_core::run::bounds_of(&mesh.nodes)
        .map(|(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0_f64, f64::max))
        .unwrap_or(1.0);
    let Supports {
        mut cons,
        mut springs,
        hinges,
        cylinders,
        any: mut any_fixture,
    } = supports(input, edges.as_ref(), part_size)?;
    for &(node, dir) in extra {
        if node >= n_nodes || dir > 2 {
            return Err(SolveError::Numerical("bad extra constraint".into()));
        }
        let mut e = [0.0; 3];
        e[dir] = 1.0;
        cons.add(node, e, 0.0, None)?;
        any_fixture = true;
    }
    // The cut of a submodel, in its own support slot after the fixtures'.
    let cut_slot = input.fixtures.len();
    let mut cut_difference = None;
    if let Some(cut) = cut {
        if !free.is_stop() {
            return Err(SolveError::Numerical("bad use of a cut".into()));
        }
        cut_difference = crate::submodel::hold_cut(&mut cons, cut, cut_slot)?;
        any_fixture = true;
    }
    if !any_fixture && free.is_stop() {
        return Err(SolveError::NoFixtures);
    }
    if free == FreeParts::InertiaRelief
        && let Some(refusal) = free_parts::inertia_relief_refusal(input, any_fixture)
    {
        return Err(refusal);
    }

    let whole = [Body {
        elements: 0..mesh.tets.len(),
        material: m,
        d,
        part: None,
    }];
    let Loads {
        mut f,
        couplings,
        coupling_names,
    } = nodal_loads(input, &whole, &conn, nn, edges.as_ref(), part_size)?;
    let mut applied_total = [0.0; 3];
    for n in 0..n_nodes {
        for k in 0..3 {
            applied_total[k] += f[3 * n + k];
        }
    }
    // Rigid remote loads act on their reference points, not on nodes.
    for rc in &couplings {
        for k in 0..3 {
            applied_total[k] += rc.force[k];
        }
    }

    // Parts without enough fixtures (see `free_parts`): inertia loads and a 3-2-1 hold,
    // or soft springs in their own support slot after the fixtures'.
    let applied = f.clone();
    let mut relief = None;
    let soft_slot = input.fixtures.len();
    match free {
        FreeParts::Stop => {}
        FreeParts::InertiaRelief => {
            if let Some(name) = coupling_names.first() {
                // The relief balances the nodal loads; a rigid remote load acts on its
                // point instead, so it would be left out: refuse rather than ignore it.
                return Err(SolveError::NotSupported(format!(
                    "'{name}': inertia relief cannot be used with a rigid remote load yet. \
                     Make the remote load flexible, or add fixtures."
                )));
            }
            let r = free_parts::inertia_relief_3d(&mesh.nodes, &[(&conn, m.density)], nn, &f)?;
            for (v, add) in f.iter_mut().zip(&r.loads) {
                *v += add;
            }
            for &(node, dir) in &r.holds {
                cons.add(node, dir, 0.0, None)?;
            }
            relief = Some(r);
        }
        FreeParts::SoftSprings => {
            let k = free_parts::soft_spring_stiffness(m.youngs_modulus * part_size, n_nodes);
            springs.extend(free_parts::soft_springs(
                n_nodes,
                &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                k,
                soft_slot,
            ));
        }
    }
    if let Some(cut) = cut {
        crate::submodel::refuse_rigid_loads(&couplings, &coupling_names, cut)?;
    }
    let frames = cons.into_frames();
    let slave_of = crate::coupling::slave_map(&couplings, &coupling_names, &frames, n_nodes)?;
    supports_and_loads.end();

    // Before any equations are built: do the supports hold the part against all six
    // rigid-body motions? (The check after solving below stays as a backstop.) Skipped
    // when soft springs or inertia relief hold the part.
    if free.is_stop() {
        let _check = timing::Stage::begin("solve: rigid-body motion check");
        let spring_blocks = springs::restraint_blocks(&springs, n_nodes);
        if let Some(message) =
            checks::free_motion_message(&mesh.nodes, &frames, &spring_blocks, &hinges)
        {
            return Err(SolveError::FreeMotion(message));
        }
    }

    let element_count = mesh.tets.len();
    let coords = |nodes: &[usize]| -> [Point; MAX_NN] {
        let mut x = [[0.0; 3]; MAX_NN];
        for (i, &n) in nodes.iter().enumerate() {
            x[i] = mesh.nodes[n];
        }
        x
    };
    let (u, residual) = solve_linear(
        &LinearSystem {
            conn: &conn,
            nn,
            positions: &mesh.nodes,
            frames: &frames,
            f: &f,
            element_count,
            springs: &springs,
            couplings: &couplings,
            slave_of: &slave_of,
            ties: None,
            held: &[],
            turning_from: usize::MAX,
        },
        |e, nodes, ke| {
            element::stiffness(nn, &coords(nodes), &d, ke).ok_or_else(|| {
                SolveError::Numerical(format!("Element {e} is inverted or has no volume."))
            })
        },
        control,
    )
    .map_err(|e| match (e, free) {
        (SolveError::FreeToMove, FreeParts::SoftSprings) => free_parts::soft_springs_cannot_hold(),
        (e, _) => e,
    })?;
    check_cancel(control)?;
    set_stage(control, Stage::Stresses, 0.85);

    // Stresses at nodes (averaged over the elements around each node) and reactions.
    let recover = timing::Stage::begin("recover: element stresses and internal forces");
    let mut sum = vec![[0.0; 6]; n_nodes];
    let mut strain_sum = vec![[0.0; 6]; n_nodes];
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
        // Strain once per node, stress from it (the same σ = D B u as `nodal_stress`).
        let eps = element::nodal_strain(nn, &x, &ue)
            .ok_or_else(|| SolveError::Numerical(format!("Element {e} is inverted.")))?;
        let s: Vec<[f64; 6]> = eps
            .iter()
            .map(|ei| element::stress_from_strain(&d, ei))
            .collect();
        for (i, (si, ei)) in s.iter().zip(&eps).enumerate() {
            let n = nodes[i];
            for c in 0..6 {
                sum[n][c] += si[c];
                strain_sum[n][c] += ei[c];
            }
            count[n] += 1;
        }
        let fe = element::internal_force(nn, &x, &d, &ue)
            .ok_or_else(|| SolveError::Numerical(format!("Element {e} is inverted.")))?;
        for a in 0..nd {
            internal[3 * nodes[a / 3] + a % 3] += fe[a];
        }
    }
    recover.end();
    let averaging = timing::Stage::begin("recover: nodal averaging and von Mises");
    let stress: Vec<[f64; 6]> = sum
        .iter()
        .zip(&count)
        .map(|(s, &c)| {
            let c = f64::from(c.max(1));
            std::array::from_fn(|i| s[i] / c)
        })
        .collect();
    let strain: Vec<[f64; 6]> = strain_sum
        .iter()
        .zip(&count)
        .map(|(s, &c)| {
            let c = f64::from(c.max(1));
            std::array::from_fn(|i| s[i] / c)
        })
        .collect();
    let vm = stress.iter().map(von_mises).collect();
    averaging.end();
    let _reactions = timing::Stage::begin("recover: reactions, moments and checks");
    let slots = input.fixtures.len() + usize::from(free == FreeParts::SoftSprings || cut.is_some());
    let (mut reaction_total, mut support_reactions, mut force_scale) =
        reactions_with_springs(&frames, &springs, &u, &mut internal, &f, slots);
    let mut free_used = None;
    match (&relief, free) {
        (Some(r), _) => {
            // The inertia loads count with the reactions: applied + reactions + inertia = 0.
            for n in 0..n_nodes {
                for k in 0..3 {
                    reaction_total[k] += r.loads[3 * n + k];
                }
            }
            free_used = Some(FreePartsUsed::InertiaRelief {
                support_share: free_parts::hold_share(&r.holds, &internal, &f, &applied),
                acceleration: r.acceleration,
                angular_acceleration: r.angular,
            });
        }
        (None, FreeParts::SoftSprings) => {
            support_reactions.truncate(input.fixtures.len());
            let soft: Vec<Spring> = springs
                .iter()
                .filter(|s| s.owner == soft_slot)
                .cloned()
                .collect();
            let (fs, _) = springs::spring_forces(&soft, &u, n_dof, 0);
            let (rigid_motion, elastic_motion) = free_parts::rigid_split_3d(&mesh.nodes, &u);
            free_used = Some(FreePartsUsed::SoftSprings {
                spring_share: free_parts::spring_share(&fs, &applied),
                rigid_motion,
                elastic_motion,
            });
        }
        _ => {}
    }
    let mut support_own =
        own_axes_reactions(input.fixtures, input.coordinate_systems, &support_reactions);
    for (fi, axis) in &cylinders {
        if let Some(slot) = support_own.get_mut(*fi) {
            *slot = Some(local_axes::cylindrical_reaction(
                &frames,
                &internal,
                &f,
                &mesh.nodes,
                axis,
                *fi,
            ));
        }
    }
    let mut support_moments = crate::reactions::fixture_moments(
        &frames,
        &springs,
        &u,
        &internal,
        &f,
        &mesh.nodes,
        input.fixtures.len() + usize::from(cut.is_some()),
    );
    for rc in &couplings {
        force_scale += dot3(rc.force, rc.force).sqrt();
    }
    let (applied_moment, mut reaction_moment) = moments(
        &mesh.nodes,
        &frames,
        &springs,
        &u,
        &internal,
        &f,
        &couplings,
    );
    let displacement: Vec<Point> = u.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
    // The least force the checks are judged against (0 without a cut).
    let least_force = cut.map_or(0.0, |_| {
        crate::submodel::least_force(&d, &displacement, part_size)
    });
    force_scale = force_scale.max(least_force);
    let mut checks = checks::make_checks(
        residual,
        checks::force_balance(applied_total, reaction_total, force_scale),
    );
    checks.free_parts = free_used;
    let mut moment_balance = checks::moment_balance(
        &checks::MomentTerms {
            positions: &mesh.nodes,
            frames: &frames,
            springs: &springs,
            u: &u,
            internal: &internal,
            f: &f,
            applied: &applied,
            couplings: &couplings,
        },
        checks::box_centre(&mesh.nodes),
        false,
    );
    moment_balance.scale = moment_balance.scale.max(least_force * part_size);
    checks.moment_balance = Some(moment_balance);
    // The checks above count the cut's force with the reactions. The results keep it apart:
    // the reactions are those of the fixtures alone.
    let cut_reaction = cut.map(|_| {
        let force = support_reactions.pop().unwrap_or_default();
        let moment = support_moments.pop().unwrap_or_default();
        let sum = |all: &[Point]| std::array::from_fn(|k| all.iter().map(|v| v[k]).sum());
        reaction_total = sum(&support_reactions);
        reaction_moment = sum(&support_moments);
        CutReaction {
            force,
            moment,
            difference: cut_difference,
        }
    });
    let fields = SolvedFields {
        displacement,
        stress,
        von_mises: vm,
        strain,
        support_moments,
        reaction_total,
        applied_total,
        applied_moment,
        reaction_moment,
        support_reactions,
        support_own,
        checks,
    };
    Ok((fields, cut_reaction))
}

/// Some of the elements, with one material.
pub(crate) struct Body<'a> {
    /// The elements (a stretch of `FeMesh::tets`).
    pub elements: std::ops::Range<usize>,
    pub material: &'a Material,
    /// Its elasticity matrix, world axes.
    pub d: Mat6,
    /// The name of the part, for messages, in a study with several.
    pub part: Option<&'a str>,
}

impl Body<'_> {
    /// Its share of the element connectivity.
    pub fn conn<'c>(&self, conn: &'c [usize], nn: usize) -> &'c [usize] {
        &conn[self.elements.start * nn..self.elements.end * nn]
    }

    /// The error with the part's name in front.
    fn named(&self, e: SolveError) -> SolveError {
        match (e, self.part) {
            (SolveError::NotSupported(why), Some(part)) => {
                SolveError::NotSupported(format!("Part '{part}': {why}"))
            }
            (e, _) => e,
        }
    }
}

/// The nodes of every element of a tetrahedron mesh (corners, then mid-edge nodes), and
/// for Tet10 the mid node of every edge.
pub(crate) fn connectivity(mesh: &FeMesh) -> (Vec<usize>, Option<EdgeMap>) {
    let quadratic = mesh.is_quadratic();
    let nn = if quadratic { 10 } else { 4 };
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
    (conn, edges)
}

/// What the fixtures of a 3D study do.
pub(crate) struct Supports {
    /// Conditions n . u = g per node (see `constraints`).
    pub cons: Constraints,
    /// Springs of elastic supports (see `springs`).
    pub springs: Vec<Spring>,
    /// Hinge axes (see `hinge`).
    pub hinges: Vec<HingeAxis>,
    /// Cylindrical fixtures (fixture index, axis), for their reactions about the axis.
    pub cylinders: Vec<(usize, CylAxis)>,
    /// Whether there is any fixture.
    pub any: bool,
}

/// Works out what the unsuppressed fixtures of `input` do. `part_size` is the longest side
/// of the model's bounding box.
pub(crate) fn supports(
    input: &SolveInput,
    edges: Option<&EdgeMap>,
    part_size: f64,
) -> Result<Supports, SolveError> {
    let mesh = input.mesh;
    let mut cons = Constraints::new(mesh.nodes.len());
    let mut springs: Vec<Spring> = Vec::new();
    let mut hinges: Vec<HingeAxis> = Vec::new();
    let mut cylinders: Vec<(usize, CylAxis)> = Vec::new();
    let mut any = false;
    for (fi, fx) in input
        .fixtures
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.suppressed)
    {
        if let Target::PartEdges { edges: ids, .. } = &fx.target {
            // A support along a line: every mesh node on the CAD edges (mid-edge nodes
            // too) gets the same conditions a fixed support or a prescribed movement
            // gives a face's nodes (see `constraints::edge_nodes`).
            if let Some(why) = simplesim_core::validate::edge_kind_problem(&fx.kind) {
                return Err(SolveError::NotSupported(format!(
                    "'{}' is on edges, but {why}",
                    fx.name
                )));
            }
            let nodes = constraints::edge_nodes(mesh, &fx.name, ids, edges)?;
            if nodes.is_empty() {
                return Err(SolveError::EmptyTarget(fx.name.clone()));
            }
            let per_node = point_conditions(&fx.kind, input.coordinate_systems, &fx.name)?;
            for &node in &nodes {
                for (e, v) in &per_node {
                    cons.add(node, *e, *v, Some(fi))?;
                }
            }
            any = true;
            continue;
        }
        let mut faces = target_faces(&fx.target, input.face_groups, &fx.name)?;
        // A face picked twice counts once (an elastic support would otherwise add its
        // springs twice).
        faces.sort_unstable();
        faces.dedup();
        // (direction, value) applied to every node of the faces.
        let mut per_node: Vec<([f64; 3], f64)> = Vec::new();
        let mut roller = false;
        let mut hinge_axis: Option<HingeAxis> = None;
        let mut cylinder: Option<(CylAxis, CylMovements)> = None;
        let mut elastic: Option<f64> = None;
        match &fx.kind {
            FixtureKind::Fixed | FixtureKind::Displacement { .. } => {
                per_node = point_conditions(&fx.kind, input.coordinate_systems, &fx.name)?;
            }
            FixtureKind::Roller => roller = true,
            FixtureKind::Hinge => {
                let axis = hinge::hinge_axis(&fx.name, &faces, input.part_faces, part_size)?;
                hinges.push(axis);
                hinge_axis = Some(axis);
            }
            FixtureKind::Elastic { stiffness_per_area } => {
                let k = *stiffness_per_area;
                if !(k > 0.0 && k.is_finite()) {
                    return Err(SolveError::NotSupported(format!(
                        "'{}': an elastic support needs a stiffness above zero.",
                        fx.name
                    )));
                }
                elastic = Some(k);
            }
            FixtureKind::Cylindrical {
                radial,
                tangential,
                axial,
            } => {
                let axis =
                    local_axes::cylinder_axis(&fx.name, &faces, input.part_faces, part_size)?;
                cylinders.push((fi, axis));
                cylinder = Some((
                    axis,
                    CylMovements {
                        radial: *radial,
                        tangential: *tangential,
                        axial: *axial,
                    },
                ));
            }
        }
        let mut touched = false;
        for fid in faces {
            let tris = mesh.face_tris.get(&fid).map(Vec::as_slice).unwrap_or(&[]);
            if tris.is_empty() {
                continue;
            }
            touched = true;
            if let Some(k) = elastic {
                springs.extend(springs::face_springs(&mesh.nodes, tris, edges, k, fi)?);
                continue;
            }
            let mut face_nodes = Vec::new();
            for tri in tris {
                face_nodes.extend(loads::tri_nodes(tri, edges)?);
            }
            face_nodes.sort_unstable();
            face_nodes.dedup();
            if let Some(axis) = &hinge_axis {
                hinge::add_hinge(&mut cons, &mesh.nodes, &face_nodes, axis, fi)?;
            } else if let Some((axis, m)) = &cylinder {
                local_axes::add_cylindrical(
                    &mut cons,
                    &mesh.nodes,
                    &face_nodes,
                    axis,
                    *m,
                    &fx.name,
                    fi,
                )?;
            } else if roller {
                let n = constraints::flat_face_normal(mesh, fid).ok_or_else(|| {
                    SolveError::NotSupported(format!("'{}': a roller needs flat faces.", fx.name))
                })?;
                for &node in &face_nodes {
                    cons.add(node, n, 0.0, Some(fi))?;
                }
            } else {
                for &node in &face_nodes {
                    for (e, v) in &per_node {
                        cons.add(node, *e, *v, Some(fi))?;
                    }
                }
            }
        }
        if !touched {
            return Err(SolveError::EmptyTarget(fx.name.clone()));
        }
        any = true;
    }
    Ok(Supports {
        cons,
        springs,
        hinges,
        cylinders,
        any,
    })
}

/// What the loads of a 3D study do.
pub(crate) struct Loads {
    /// Nodal forces (N), 3 per node.
    pub f: Vec<f64>,
    /// Rigid remote loads, which act on their points instead, and their names.
    pub couplings: Vec<RigidCoupling>,
    pub coupling_names: Vec<String>,
}

/// Works out what the unsuppressed loads of `input` do; gravity and spinning act on every
/// one of `bodies` with its own density.
pub(crate) fn nodal_loads(
    input: &SolveInput,
    bodies: &[Body],
    conn: &[usize],
    nn: usize,
    edges: Option<&EdgeMap>,
    part_size: f64,
) -> Result<Loads, SolveError> {
    let mesh = input.mesh;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    // Gravity of the load list, for remote masses (m a at the remote point).
    let mut gravity = [0.0; 3];
    for load in input.loads.iter().filter(|l| !l.suppressed) {
        if let LoadKind::Gravity { acceleration } = &load.kind {
            gravity[0] += acceleration.x;
            gravity[1] += acceleration.y;
            gravity[2] += acceleration.z;
        }
    }
    let mut couplings: Vec<RigidCoupling> = Vec::new();
    let mut coupling_names: Vec<String> = Vec::new();
    for load in input.loads.iter().filter(|l| !l.suppressed) {
        let face_tris = |load: &Load| -> Result<Vec<[usize; 3]>, SolveError> {
            let faces: BTreeSet<FaceId> =
                target_faces(&load.target, input.face_groups, &load.name)?
                    .into_iter()
                    .collect();
            let tris: Vec<[usize; 3]> = faces
                .iter()
                .filter_map(|id| mesh.face_tris.get(id))
                .flatten()
                .copied()
                .collect();
            if tris.is_empty() {
                return Err(SolveError::EmptyTarget(load.name.clone()));
            }
            Ok(tris)
        };
        match &load.kind {
            LoadKind::Bearing { force } => {
                let faces = target_faces(&load.target, input.face_groups, &load.name)?;
                let (origin, axis) =
                    crate::bearing::bearing_axis(&load.name, &faces, input.part_faces, part_size)?;
                let fv = crate::bearing::across(&load.name, [force.x, force.y, force.z], axis)?;
                let tris = face_tris(load)?;
                crate::bearing::add_bearing(
                    &load.name,
                    &mesh.nodes,
                    &tris,
                    edges,
                    origin,
                    axis,
                    fv,
                    &mut f,
                )?;
                continue;
            }
            LoadKind::Remote { connection, .. } => {
                let (p, fv, mv) = remote_values(load, gravity)?;
                let tris = face_tris(load)?;
                if connection.is_rigid() {
                    let mut nodes = Vec::new();
                    for tri in &tris {
                        nodes.extend(loads::tri_nodes(tri, edges)?);
                    }
                    nodes.sort_unstable();
                    nodes.dedup();
                    couplings.push(RigidCoupling {
                        point: p,
                        force: fv,
                        moment: mv,
                        nodes,
                    });
                    coupling_names.push(load.name.clone());
                } else {
                    let w = crate::coupling::nodal_weights(&mesh.nodes, &tris, edges)?;
                    crate::coupling::add_flexible(&load.name, &mesh.nodes, &w, p, fv, mv, &mut f)?;
                }
                continue;
            }
            _ => {}
        }
        if let LoadKind::Gravity { acceleration } = &load.kind {
            // Body force per unit volume b = rho a (t/mm^3 x mm/s^2 = N/mm^3).
            if !matches!(load.target, Target::Body) {
                return Err(SolveError::NotSupported(format!(
                    "'{}': gravity acts on the whole part, not on faces.",
                    load.name
                )));
            }
            let a = [acceleration.x, acceleration.y, acceleration.z];
            if !a.iter().all(|v| v.is_finite()) {
                return Err(SolveError::NotSupported(format!(
                    "'{}': the gravity direction is not a number.",
                    load.name
                )));
            }
            for body in bodies {
                let m = body.material;
                if !(m.density > 0.0 && m.density.is_finite()) {
                    let whose = body.part.map_or("the material".to_owned(), |p| {
                        format!("the material of part '{p}'")
                    });
                    return Err(SolveError::NotSupported(format!(
                        "'{}': {whose} has no density, so gravity has no weight to apply. \
                         Enter a density for the material.",
                        load.name
                    )));
                }
                let b = a.map(|v| m.density * v);
                loads::add_body_force(&mesh.nodes, body.conn(conn, nn), nn, b, &mut f)?;
            }
            continue;
        }
        if let LoadKind::Centrifugal {
            rpm,
            axis,
            angular_acceleration,
        } = &load.kind
        {
            // Body force rho (w^2 r_perp - alpha a x r_perp) at the quadrature points of
            // every element (see `field_loads`).
            if !matches!(load.target, Target::Body) {
                return Err(SolveError::NotSupported(format!(
                    "'{}': a centrifugal load acts on the whole part, not on faces.",
                    load.name
                )));
            }
            let line = field_loads::spin_line(
                axis,
                input.part_faces,
                input.coordinate_systems,
                &load.name,
            )?;
            for body in bodies {
                let rho = body.material.density;
                let (omega, alpha) =
                    field_loads::spin_values(*rpm, *angular_acceleration, rho, &load.name)
                        .map_err(|e| body.named(e))?;
                let b = |x: [f64; 3]| field_loads::centrifugal_force(&line, rho, omega, alpha, x);
                let own = body.conn(conn, nn);
                loads::add_body_force_field(&mesh.nodes, own, nn, &b, &mut f)?;
            }
            continue;
        }
        // An equation's compiled form, borrowed by `FaceLoad::Field` below.
        let compiled = compiled_magnitude(load, input.coordinate_systems)?;
        let (load_of, per_face) = area_load(load, input.coordinate_systems, compiled.as_ref())?;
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
            loads::add_face_load(&mesh.nodes, tris, edges, load_of, &mut f)
                .map_err(field_loads::named(&load.name))?;
        }
    }
    Ok(Loads {
        f,
        couplings,
        coupling_names,
    })
}

/// The point, force (with the weight of a remote mass in `gravity`) and moment of a remote load.
pub(crate) fn remote_values(
    load: &Load,
    gravity: Point,
) -> Result<(Point, Point, Point), SolveError> {
    let LoadKind::Remote {
        point,
        force,
        moment,
        mass,
        ..
    } = &load.kind
    else {
        return Err(SolveError::Numerical("a load is not a remote load".into()));
    };
    let p = [point.x, point.y, point.z];
    let mut fv = [force.x, force.y, force.z];
    let mv = [moment.x, moment.y, moment.z];
    if let Some(m_remote) = mass {
        if !(*m_remote >= 0.0 && m_remote.is_finite()) {
            return Err(SolveError::NotSupported(format!(
                "'{}': the remote mass must be zero or more.",
                load.name
            )));
        }
        for k in 0..3 {
            fv[k] += m_remote * gravity[k];
        }
    }
    if !p.iter().chain(&fv).chain(&mv).all(|v| v.is_finite()) {
        return Err(SolveError::NotSupported(format!(
            "'{}': the remote load has a value that is not a number.",
            load.name
        )));
    }
    Ok((p, fv, mv))
}

/// The compiled value of a pressure or force per area; `None` for the other kinds.
pub(crate) fn compiled_magnitude(
    load: &Load,
    systems: &[CoordinateSystem],
) -> Result<Option<CompiledMagnitude>, SolveError> {
    Ok(match &load.kind {
        LoadKind::Pressure { value } | LoadKind::ForcePerArea { value, .. } => {
            Some(field_loads::compile_magnitude(value, systems, &load.name)?)
        }
        _ => None,
    })
}

/// What a force, pressure, force per area or torque does to the faces it is on, and whether each
/// face gets all of it. `compiled`: from [`compiled_magnitude`].
pub(crate) fn area_load<'c>(
    load: &Load,
    systems: &[CoordinateSystem],
    compiled: Option<&'c CompiledMagnitude>,
) -> Result<(FaceLoad<'c>, bool), SolveError> {
    Ok(match &load.kind {
        LoadKind::Force {
            direction,
            distribution,
        } => {
            let l = match direction {
                ForceDirection::Vector { force, system } => {
                    let frame = local_axes::system_frame(systems, *system, &load.name)?;
                    FaceLoad::Vector(local_axes::to_world(&frame, force.to_array()))
                }
                ForceDirection::Normal { magnitude } => FaceLoad::Normal(*magnitude),
            };
            (l, *distribution == ForceDistribution::PerFace)
        }
        LoadKind::Pressure { .. } | LoadKind::ForcePerArea { .. } => {
            let direction = match &load.kind {
                LoadKind::ForcePerArea { direction, .. } => {
                    field_loads::area_direction(direction, systems, &load.name)?
                }
                _ => None,
            };
            match (compiled, direction) {
                // A plain pressure (or an equation that uses no position) keeps the
                // uniform pressure's rule, so it is solved exactly as before.
                (Some(CompiledMagnitude::Value(v)), None) => (FaceLoad::Pressure(*v), false),
                (Some(c), direction) => (
                    FaceLoad::Field {
                        value: c,
                        direction,
                    },
                    false,
                ),
                (None, _) => {
                    return Err(SolveError::Numerical("a load was not prepared".into()));
                }
            }
        }
        LoadKind::Torque { value, axis } => {
            let d = [axis.direction.x, axis.direction.y, axis.direction.z];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if !(len > 0.0 && len.is_finite()) {
                return Err(SolveError::NotSupported(format!(
                    "'{}': the torque axis has no direction.",
                    load.name
                )));
            }
            (
                FaceLoad::Torque {
                    origin: [axis.origin.x, axis.origin.y, axis.origin.z],
                    axis: [d[0] / len, d[1] / len, d[2] / len],
                    value: *value,
                },
                false,
            )
        }
        _ => {
            return Err(SolveError::NotSupported(format!(
                "'{}': this kind of load cannot be solved in this version.",
                load.name
            )));
        }
    })
}

/// The reaction of each set movement along a local coordinate system in that system's
/// axes (the world reaction turned by the system's unit axes: exact); `None` for every
/// other fixture, for suppressed ones and where the system is missing. Indexed like
/// `fixtures`; `support_reactions` holds the world reactions in the same order.
pub(crate) fn own_axes_reactions(
    fixtures: &[Fixture],
    systems: &[CoordinateSystem],
    support_reactions: &[Point],
) -> Vec<Option<Point>> {
    fixtures
        .iter()
        .enumerate()
        .map(|(i, fx)| match &fx.kind {
            FixtureKind::Displacement {
                system: Some(id), ..
            } if !fx.suppressed => {
                let cs = systems.iter().find(|c| c.id == *id)?;
                let world = *support_reactions.get(i)?;
                let axes = local_axes::frame_axes(&cs.frame);
                Some(axes.map(|e| dot3(e, world)))
            }
            _ => None,
        })
        .collect()
}

/// The equations of a solve after supports and loads are known: 3 unknowns per node
/// (a 2D solve fixes the third, out-of-plane one at every node, see `solve2d`).
pub(crate) struct LinearSystem<'a> {
    /// Element connectivity, `nn` nodes per element.
    pub conn: &'a [usize],
    /// Nodes per element.
    pub nn: usize,
    /// Node positions (mm, world): for the elimination order and error messages.
    pub positions: &'a [Point],
    /// Each node's support frame (see `constraints`).
    pub frames: &'a [Option<NodeFrame>],
    /// Nodal forces, 3 per node, in the same axes as the element matrices.
    pub f: &'a [f64],
    /// Number of elements (for progress).
    pub element_count: usize,
    /// Springs of elastic supports, added to K like element matrices (their nodes all
    /// belong to one element, so they fit the matrix pattern).
    pub springs: &'a [Spring],
    /// Rigid remote loads (see `coupling`); empty for none.
    pub couplings: &'a [RigidCoupling],
    /// For every node, the rigid remote load it follows, if any (empty: none).
    pub slave_of: &'a [Option<usize>],
    /// More matrices to add to K, each over any nodes (the ties of a study with several
    /// parts, see `ties`).
    pub ties: Option<&'a dyn MoreStiffness>,
    /// For every entry of `couplings` which of its movements a fixture stops (see
    /// `coupling::RefFrame`); empty: none.
    pub held: &'a [RefFrame],
    /// Nodes from this one on are turning nodes: their three unknowns are the turns (rad) of a
    /// node of a shell or beam (see `thin`). `usize::MAX`: none.
    pub turning_from: usize,
}

/// Takes the nodes of a matrix and the matrix, by rows.
pub(crate) type TakeMatrix<'a> = &'a mut dyn FnMut(&[usize], &[f64]) -> Result<(), SolveError>;

/// Stiffness besides that of the elements and springs: symmetric matrices, each over any
/// nodes (3 rows per node).
pub(crate) trait MoreStiffness {
    /// The nodes of every matrix.
    fn groups(&self) -> Vec<Vec<usize>>;
    /// Hands over every matrix.
    fn matrices(&self, each: TakeMatrix) -> Result<(), SolveError>;
    /// Conditions that get unknowns of their own.
    fn openings(&self) -> Vec<Opening<'_>> {
        Vec::new()
    }
}

/// Stiff conditions over many nodes: ½ k (c·u)² of energy for every row c, with one more unknown for
/// each of them, its opening g = c·u.
///
/// As a matrix k c cᵀ every node below a condition would be a neighbour of every other one. Where many
/// conditions lie over each other, as in a joint of two faces, that makes the factor many times as large.
/// Instead g is an unknown, with the equations
///
/// ```text
///   K u + Σ cᵀ k g = f          k c·u − k g = 0
/// ```
///
/// Taking g out again gives K + Σ k cᵀ c, so the movements are the same but for the round-off. Now the
/// nodes are neighbours of the condition only. The matrix is not positive definite any more: it is
/// *quasi-definite*, as long as K alone is positive definite, and then it has an LDLᵀ factor in every
/// order, with D below zero at every g and above zero everywhere else (R. J. Vanderbei, "Symmetric
/// quasi-definite matrices", SIAM J. Optim. 5, 1995 — from memory, to be checked; the signs are checked
/// in every run, see [`Factor`]).
pub(crate) struct Opening<'a> {
    /// The nodes below the conditions. None may follow a rigid remote load.
    pub nodes: Vec<usize>,
    /// For every condition its numbers for all unknowns of the nodes.
    pub rows: &'a [Vec<f64>],
    /// For every condition its stiffness.
    pub k: &'a [f64],
    /// About where it is.
    pub at: Point,
}

impl Opening<'_> {
    /// How many places its unknowns take, three in each.
    fn places(&self) -> usize {
        self.rows.len().div_ceil(3)
    }
}

impl LinearSystem<'_> {
    /// The rigid coupling a node follows.
    fn slave(&self, node: usize) -> Option<usize> {
        self.slave_of.get(node).copied().flatten()
    }

    /// Movement of `node` for a unit value of each of the six unknowns of coupling `c`, and
    /// its movement when they are all zero.
    fn columns(&self, c: usize, node: usize) -> ([[f64; 3]; 6], [f64; 3]) {
        let cols = if node >= self.turning_from {
            crate::coupling::TURNING_COLUMNS
        } else {
            crate::coupling::columns(&self.couplings[c], self.positions[node])
        };
        match self.held.get(c) {
            Some(frame) => frame.apply(&cols),
            None => (cols, [0.0; 3]),
        }
    }

    /// How many of the six unknowns of coupling `c` are free (the first ones).
    fn free_of(&self, c: usize) -> usize {
        self.held.get(c).map_or(6, |h| h.n_free)
    }

    /// The force and moment of coupling `c` on its unknowns.
    fn coupling_load(&self, c: usize) -> [f64; 6] {
        let rc = &self.couplings[c];
        let g = [
            rc.force[0],
            rc.force[1],
            rc.force[2],
            rc.moment[0],
            rc.moment[1],
            rc.moment[2],
        ];
        match self.held.get(c) {
            Some(frame) => frame.t.map(|t| (0..6).map(|i| t[i] * g[i]).sum()),
            None => g,
        }
    }
}

/// The equations of a [`LinearSystem`], ready to be solved.
pub(crate) struct Assembled {
    k: SymCsc,
    /// Right-hand side: `f`, the loads of the couplings and the prescribed movements.
    pub rhs: Vec<f64>,
    /// The equation of every degree of freedom.
    eq: Vec<Option<usize>>,
    /// Number of equations of nodes and openings; those of the couplings follow, six each.
    n_own: usize,
    /// The equations of the openings (see [`Opening`]) and their stiffness, in rising order.
    openings: Vec<(usize, f64)>,
}

/// Numbers the free equations and assembles K (element matrices from `element_matrix`,
/// `3·nn` square, row-major) and the right-hand side.
pub(crate) fn assemble(
    sys: &LinearSystem,
    mut element_matrix: impl FnMut(
        usize,
        &[usize],
        &mut [f64; MAX_ND * MAX_ND],
    ) -> Result<(), SolveError>,
    control: &RunControl,
) -> Result<Assembled, SolveError> {
    let (conn, nn, frames) = (sys.conn, sys.nn, sys.frames);
    let nd = 3 * nn;
    // Equation numbering: the free local columns of every node's frame, node after node
    // in the fill-reducing elimination order (see `ordering`), so K is assembled in the
    // order it is factorised and is never copied into another order.
    let slave = |node: usize| sys.slave(node);
    let mut n_free: Vec<usize> = frames
        .iter()
        .enumerate()
        .map(|(node, fr)| {
            if slave(node).is_some() {
                0
            } else {
                fr.as_ref().map_or(3, |fr| fr.n_free)
            }
        })
        .collect();
    // The openings come as more places behind the nodes.
    let openings = sys.ties.map_or_else(Vec::new, MoreStiffness::openings);
    let mut positions = std::borrow::Cow::Borrowed(sys.positions);
    let mut first_place = Vec::with_capacity(openings.len());
    for o in &openings {
        first_place.push(n_free.len());
        for i in 0..o.places() {
            n_free.push((o.rows.len() - 3 * i).min(3));
            positions.to_mut().push(o.at);
        }
    }
    let n_places = n_free.len();
    let active: Vec<bool> = n_free.iter().map(|&f| f > 0).collect();
    let order_stage = timing::Stage::begin("solve: equation order (nested dissection)");
    // The node graph orders the equations and then gives the matrix pattern.
    let mut graph = NodeGraph::from_elements(conn, nn, n_places);
    let tied = sys.ties.map_or_else(Vec::new, MoreStiffness::groups);
    if !tied.is_empty() {
        graph = graph.joined(tied.iter().map(Vec::as_slice));
    }
    if !openings.is_empty() {
        let own = |(o, first): (&Opening, &usize)| *first..*first + o.places();
        let stars = openings.iter().zip(&first_place);
        graph = graph.starred(stars.map(|(o, first)| (own((o, first)), o.nodes.as_slice())));
    }
    let node_order = ordering::nested_dissection(&graph, &positions, &active);
    let (eq, n_eq) = ordering::number_equations(&node_order, &n_free).ok_or_else(|| {
        SolveError::Numerical("internal error: the equation order is incomplete".into())
    })?;
    drop(node_order);
    order_stage.end();
    // The six unknowns (u_P, θ_P) of each rigid remote load come last.
    let n_own = n_eq;
    let n_eq = n_own + 6 * sys.couplings.len();
    let ref_eq = |c: usize| n_own + 6 * c;
    if n_eq == 0 {
        return Err(SolveError::Numerical("every node is fixed".into()));
    }
    // The equations an element (or spring) touches, own and of the remote loads it
    // follows: every pair with a remote-load equation goes into the pattern.
    let mut extra: Vec<(usize, usize)> = Vec::new();
    if !sys.couplings.is_empty() {
        let mut add_group = |nodes: &[usize]| {
            if !nodes.iter().any(|&n| slave(n).is_some()) {
                return;
            }
            let mut own = Vec::new();
            let mut refs = Vec::new();
            for &n in nodes {
                match slave(n) {
                    Some(c) => refs.extend((0..6).map(|j| ref_eq(c) + j)),
                    None => own.extend((0..3).filter_map(|kk| eq[3 * n + kk])),
                }
            }
            refs.sort_unstable();
            refs.dedup();
            for &r in &refs {
                for &o in own.iter().chain(&refs) {
                    extra.push((r, o));
                }
            }
        };
        for nodes in conn.chunks(nn) {
            add_group(nodes);
        }
        for s in sys.springs {
            add_group(&s.nodes);
        }
        for nodes in &tied {
            add_group(nodes);
        }
        for c in 0..sys.couplings.len() {
            // Also the unknowns that a fixture stops: they get a 1 on the diagonal.
            extra.extend((0..6).map(|j| (ref_eq(c) + j, ref_eq(c) + j)));
        }
        extra.sort_unstable();
        extra.dedup();
    }

    // Before the pattern is made: with too little memory the program would stop without a word.
    let entries = entries_of(&graph, &n_free) + extra.len();
    room_for(entries.saturating_mul(BYTES_PER_ENTRY))?;

    // Assembly.
    let mut k = timing::time("solve: matrix pattern", || {
        SymCsc::pattern(&graph, &eq, n_eq, &extra)
    });
    drop(extra);
    drop(graph);
    // Element matrices and adding them in, timed apart only while measuring.
    let timed = timing::is_on();
    let (mut t_element, mut t_scatter) = (0.0, 0.0);
    let mut rhs = vec![0.0; n_eq];
    let mut kq = vec![0.0; MAX_ND * MAX_ND].into_boxed_slice();
    let mut ke = vec![0.0; MAX_ND * MAX_ND].into_boxed_slice();
    let ke: &mut [f64; MAX_ND * MAX_ND] = (&mut *ke)
        .try_into()
        .map_err(|_| SolveError::Numerical("internal error".into()))?;
    for (e, nodes) in conn.chunks(nn).enumerate() {
        if e % CANCEL_STRIDE == 0 {
            check_cancel(control)?;
            set_stage(
                control,
                Stage::Assembling,
                0.30 + 0.20 * e as f64 / sys.element_count as f64,
            );
        }
        let t0 = timed.then(Instant::now);
        element_matrix(e, nodes, ke)?;
        let t1 = timed.then(Instant::now);
        if nodes.iter().any(|&n| slave(n).is_some()) {
            scatter_coupled(nd, nodes, &ke[..], sys, &eq, n_own, &mut k, &mut rhs)?;
        } else {
            scatter(
                nd,
                nodes,
                &ke[..],
                frames,
                &eq,
                &mut k,
                &mut rhs,
                &mut kq[..],
            )?;
        }
        if let (Some(t0), Some(t1)) = (t0, t1) {
            t_element += (t1 - t0).as_secs_f64();
            t_scatter += t1.elapsed().as_secs_f64();
        }
    }
    timing::add("solve: element matrices", t_element);
    timing::add("solve: add element matrices into K", t_scatter);
    let springs_stage = timing::Stage::begin("solve: springs and right-hand side");
    let mut sq = Vec::new();
    let mut add_matrix = |nodes: &[usize], own: &[f64]| {
        let snd = 3 * nodes.len();
        if nodes.iter().any(|&n| slave(n).is_some()) {
            scatter_coupled(snd, nodes, own, sys, &eq, n_own, &mut k, &mut rhs)
        } else {
            sq.resize(snd * snd, 0.0);
            scatter(snd, nodes, own, frames, &eq, &mut k, &mut rhs, &mut sq)
        }
    };
    for s in sys.springs {
        add_matrix(&s.nodes, &s.k)?;
    }
    if let Some(ties) = sys.ties {
        ties.matrices(&mut add_matrix)?;
    }

    let mut signs = Vec::new();
    for (o, first) in openings.iter().zip(&first_place) {
        for (i, (row, stiff)) in o.rows.iter().zip(o.k).enumerate() {
            let Some(g) = eq[3 * first + i] else {
                continue;
            };
            signs.push((g, *stiff));
            k.add(g, g, -stiff)?;
            for (node, c) in o.nodes.iter().zip(row.as_chunks::<3>().0) {
                let c = [stiff * c[0], stiff * c[1], stiff * c[2]];
                for kk in 0..3 {
                    let (v, known) = match &frames[*node] {
                        Some(fr) => (dot3(fr.t[kk], c), fr.g[kk]),
                        None => (c[kk], 0.0),
                    };
                    match eq[3 * node + kk] {
                        Some(e) if v != 0.0 => k.add(g.max(e), g.min(e), v)?,
                        Some(_) => {}
                        None if known != 0.0 => rhs[g] -= v * known,
                        None => {}
                    }
                }
            }
        }
    }
    signs.sort_unstable_by_key(|s| s.0);

    // Right-hand side.
    check_cancel(control)?;
    set_stage(control, Stage::Solving, 0.50);
    for c in 0..sys.couplings.len() {
        for (j, g) in sys.coupling_load(c).into_iter().enumerate() {
            if j < sys.free_of(c) {
                rhs[ref_eq(c) + j] += g;
            } else {
                k.add(ref_eq(c) + j, ref_eq(c) + j, 1.0)?;
            }
        }
    }
    let mut out = Assembled {
        k,
        rhs: Vec::new(),
        eq,
        n_own,
        openings: signs,
    };
    out.add_nodal(sys, sys.f, &mut rhs);
    out.rhs = rhs;
    springs_stage.end();
    Ok(out)
}

impl Assembled {
    fn ref_eq(&self, c: usize) -> usize {
        self.n_own + 6 * c
    }

    /// Number of equations.
    pub fn len(&self) -> usize {
        self.k.n
    }

    /// Adds nodal forces `f` (3 per node) to a right-hand side.
    pub fn add_nodal(&self, sys: &LinearSystem, f: &[f64], rhs: &mut [f64]) {
        for node in 0..sys.positions.len() {
            let fnode = [f[3 * node], f[3 * node + 1], f[3 * node + 2]];
            if let Some(c) = sys.slave(node) {
                let cols = sys.columns(c, node).0;
                for (j, col) in cols.iter().enumerate().take(sys.free_of(c)) {
                    rhs[self.ref_eq(c) + j] += dot3(*col, fnode);
                }
                continue;
            }
            for kk in 0..3 {
                if let Some(e) = self.eq[3 * node + kk] {
                    rhs[e] += match &sys.frames[node] {
                        Some(fr) => dot3(fr.t[kk], fnode),
                        None => fnode[kk],
                    };
                }
            }
        }
    }

    /// The factor of K.
    pub fn factor(&self, sys: &LinearSystem) -> Result<Factor, SolveError> {
        Factor::new(&self.k, &self.openings).map_err(|e| {
            factor_error(e, |row| {
                // The equation of a failed pivot -> its node, to say where.
                let dof = self.eq.iter().position(|&e| e == Some(row))?;
                sys.positions.get(dof / 3).copied()
            })
        })
    }

    /// A right-hand side for the equations of the nodes alone, with the openings taken out:
    ///
    /// ```text
    ///   K u + Σ cᵀ k g = f,  k c·u − k g = r   →   (K + Σ k cᵀ c) u = f + Σ cᵀ r
    /// ```
    ///
    /// r is not zero where a movement is prescribed at a node below the condition: with c₀ the part of c
    /// for the prescribed movements u₀, it is −k c₀·u₀. The sum is what a full matrix of the condition puts
    /// on the right-hand side. The entries of the openings themselves are 0.
    pub fn without_openings(&self, rhs: &[f64]) -> Vec<f64> {
        let mut out = rhs.to_vec();
        if self.openings.iter().all(|(e, _)| rhs[*e] == 0.0) {
            return out;
        }
        // The column of an opening in K is k cᵀ.
        let mut g = vec![0.0; rhs.len()];
        for (e, k) in &self.openings {
            g[*e] = rhs[*e] / k;
        }
        (out.iter_mut().zip(self.k.mul_vec(&g))).for_each(|(o, v)| *o += v);
        for (e, _) in &self.openings {
            out[*e] = 0.0;
        }
        out
    }

    /// K x. The openings are taken from the movements first, so that what is left over is that of the
    /// equations of the nodes with the full stiffness of the conditions.
    fn product(&self, x: &[f64], rhs: &[f64]) -> Vec<f64> {
        let kx = self.k.mul_vec(x);
        if self.openings.is_empty() {
            return kx;
        }
        let mut x = x.to_vec();
        for (e, k) in &self.openings {
            x[*e] += (kx[*e] - rhs[*e]) / k;
        }
        self.k.mul_vec(&x)
    }

    /// Solver accuracy: |K x - b| / |b| on the free equations.
    pub fn residual(&self, x: &[f64], rhs: &[f64]) -> f64 {
        let kx = self.product(x, rhs);
        let r_norm = kx
            .iter()
            .zip(rhs)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f64>()
            .sqrt();
        let b_norm = rhs.iter().map(|b| b * b).sum::<f64>().sqrt();
        checks::relative_residual(r_norm, b_norm)
    }

    /// [`Self::residual`] with forces and moments measured by `size` ([`Self::size_with_turns`]).
    pub fn residual_in(&self, size: impl Fn(&[f64]) -> f64, x: &[f64], rhs: &[f64]) -> f64 {
        let kx = self.product(x, rhs);
        let left: Vec<f64> = kx.iter().zip(rhs).map(|(a, b)| a - b).collect();
        checks::relative_residual(size(&left), size(rhs))
    }

    /// The size of a list of forces and moments, one per equation. Turning nodes make the units mixed,
    /// so the equations of turning node `turning_from + i` are divided by the length `arms[i]`: a
    /// moment counts as a force on that arm.
    pub fn size_with_turns(
        &self,
        turning_from: usize,
        arms: &[f64],
    ) -> impl Fn(&[f64]) -> f64 + use<> {
        let mut scale = vec![1.0; self.k.n];
        for (i, arm) in arms.iter().enumerate() {
            for e in self.eq[3 * (turning_from + i)..][..3].iter().flatten() {
                scale[*e] = 1.0 / arm;
            }
        }
        move |v| {
            let sum = v.iter().zip(&scale).map(|(v, s)| (v * s) * (v * s));
            sum.sum::<f64>().sqrt()
        }
    }

    /// The movement x that K resists least, if that is with less than `limit` of its own diagonal:
    /// xᵀ K x < limit xᵀ D x. By inverse iteration, x ← (K + σD)⁻¹ D x, where the shift σ makes a
    /// singular K fit for the factorisation (G. H. Golub and C. F. Van Loan, *Matrix
    /// Computations*, 4th ed., sec. 8.2.2 — to be checked).
    pub fn weakest(&self, limit: f64) -> Result<Option<Vec<f64>>, SolveError> {
        let k = &self.k;
        let d: Vec<f64> = (0..k.n).map(|c| k.val[k.col_ptr[c]]).collect();
        if let Some(i) = d.iter().position(|v| *v <= 0.0) {
            // Nothing at all is joined to this unknown.
            let mut x = vec![0.0; k.n];
            x[i] = 1.0;
            return Ok(Some(x));
        }
        for shift in [1e-12, 1e-10, 1e-8] {
            let mut val = k.val.clone();
            for c in 0..k.n {
                val[k.col_ptr[c]] *= 1.0 + shift;
            }
            let shifted = SymCsc {
                n: k.n,
                col_ptr: k.col_ptr.clone(),
                row_idx: k.row_idx.clone(),
                val,
            };
            // Round-off can still spoil it; then with a larger shift.
            let Ok(factor) = Factor::new(&shifted, &[]) else {
                continue;
            };
            // Any start that is not square to the wanted movement; always the same one.
            let mut seed = 1_u64;
            let mut x: Vec<f64> = (d.iter())
                .map(|d| {
                    seed = seed
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695);
                    ((seed >> 33) as f64 / f64::from(1_u32 << 31) - 0.5) / d.sqrt()
                })
                .collect();
            let mut share = f64::INFINITY;
            for _ in 0..8 {
                x.iter_mut().zip(&d).for_each(|(x, d)| *x *= d);
                factor.solve(&mut x, 1)?;
                let size = x.iter().zip(&d).map(|(x, d)| x * x * d).sum::<f64>().sqrt();
                x.iter_mut().for_each(|x| *x /= size);
                let kx = k.mul_vec(&x);
                share = x.iter().zip(&kx).map(|(a, b)| a * b).sum();
            }
            return Ok((share.is_nan() || share < limit).then_some(x));
        }
        Err(SolveError::FreeToMove)
    }

    /// The nodal displacements (3 per node) of a solution, prescribed movements included.
    pub fn displacements(&self, sys: &LinearSystem, x: &[f64]) -> Vec<f64> {
        let n_nodes = sys.positions.len();
        let mut u = vec![0.0; 3 * n_nodes];
        for node in 0..n_nodes {
            if let Some(c) = sys.slave(node) {
                let (cols, known) = sys.columns(c, node);
                for kk in 0..3 {
                    u[3 * node + kk] = (0..sys.free_of(c))
                        .map(|j| cols[j][kk] * x[self.ref_eq(c) + j])
                        .sum();
                    if known[kk] != 0.0 {
                        u[3 * node + kk] += known[kk];
                    }
                }
                continue;
            }
            let mut q = [0.0; 3];
            for (kk, qk) in q.iter_mut().enumerate() {
                *qk = match (self.eq[3 * node + kk], &sys.frames[node]) {
                    (Some(e), _) => x[e],
                    (None, Some(fr)) => fr.g[kk],
                    (None, None) => 0.0,
                };
            }
            match &sys.frames[node] {
                Some(fr) => {
                    for c in 0..3 {
                        u[3 * node + c] = (0..3).map(|kk| fr.t[kk][c] * q[kk]).sum();
                    }
                }
                None => u[3 * node..3 * node + 3].copy_from_slice(&q),
            }
        }
        u
    }
}

/// [`assemble`], solved by sparse Cholesky: the nodal displacements (3 per node) and the
/// relative residual. Also rejects absurd movements (a part that can move freely).
pub(crate) fn solve_linear(
    sys: &LinearSystem,
    element_matrix: impl FnMut(usize, &[usize], &mut [f64; MAX_ND * MAX_ND]) -> Result<(), SolveError>,
    control: &RunControl,
) -> Result<(Vec<f64>, f64), SolveError> {
    let system = assemble(sys, element_matrix, control)?;
    let factor = system.factor(sys)?;
    let mut x = system.rhs.clone();
    factor.solve(&mut x, 1)?;
    drop(factor);
    let residual_stage = timing::Stage::begin("solve: residual check and displacements");
    let residual = system.residual(&x, &system.rhs);
    let u = system.displacements(sys, &x);
    residual_stage.end();
    check_movements(sys.positions, &u)?;
    Ok((u, residual))
}

/// A part that can move freely gives a (nearly) singular matrix; rounding may let the
/// factorisation through, so also reject absurd movements (1000 x the part size).
pub(crate) fn check_movements(positions: &[Point], u: &[f64]) -> Result<(), SolveError> {
    let size = simplesim_core::run::bounds_of(positions)
        .map(|(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0_f64, f64::max))
        .unwrap_or(1.0);
    if u.iter()
        .any(|v| !v.is_finite() || v.abs() > 1000.0 * size.max(1e-9))
    {
        return Err(SolveError::FreeToMove);
    }
    Ok(())
}

/// Reactions from the internal forces `internal` (K u) and applied forces `f` (3 per
/// node): the total, the share of each fixture (by the `owner` of each constrained
/// direction), and the force scale the balance check is judged against (sum of the
/// nodal force magnitudes plus the reaction components).
pub(crate) fn reactions(
    frames: &[Option<NodeFrame>],
    internal: &[f64],
    f: &[f64],
    n_fixtures: usize,
) -> (Point, Vec<Point>, f64) {
    // Reaction at a constrained dof = internal force − applied force there.
    // Each constrained direction e carries the reaction (e . (internal - applied)) e.
    let mut reaction_total = [0.0; 3];
    let mut support_reactions = vec![[0.0; 3]; n_fixtures];
    // Sum of the nodal force magnitudes, the scale the force balance is judged against.
    let mut force_scale: f64 = f
        .chunks(3)
        .map(|c| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt())
        .sum();
    for (node, fr) in frames.iter().enumerate() {
        let Some(fr) = fr else { continue };
        let r = [
            internal[3 * node] - f[3 * node],
            internal[3 * node + 1] - f[3 * node + 1],
            internal[3 * node + 2] - f[3 * node + 2],
        ];
        for kk in fr.n_free..3 {
            let c = dot3(fr.t[kk], r);
            force_scale += c.abs();
            for i in 0..3 {
                reaction_total[i] += c * fr.t[kk][i];
                if let Some(o) = fr.owner[kk] {
                    support_reactions[o][i] += c * fr.t[kk][i];
                }
            }
        }
    }
    (reaction_total, support_reactions, force_scale)
}

/// [`reactions`] with elastic supports: adds the spring forces K_s u to `internal` (so the
/// constrained directions see the full K u − f) and counts the force of each support's
/// springs on the part, −K_s u, in its reaction and in the total. With K_e u summing to
/// zero over every element, the total is then −(applied) up to round-off, the balance
/// the check after solving tests. The force scale also gets the spring forces.
pub(crate) fn reactions_with_springs(
    frames: &[Option<NodeFrame>],
    springs: &[Spring],
    u: &[f64],
    internal: &mut [f64],
    f: &[f64],
    n_fixtures: usize,
) -> (Point, Vec<Point>, f64) {
    let (fs, per_fixture) = springs::spring_forces(springs, u, internal.len(), n_fixtures);
    for (i, v) in internal.iter_mut().zip(&fs) {
        *i += v;
    }
    let (mut total, mut supports, mut scale) = reactions(frames, internal, f, n_fixtures);
    for (s, p) in supports.iter_mut().zip(&per_fixture) {
        for i in 0..3 {
            s[i] -= p[i];
            total[i] -= p[i];
        }
    }
    scale += fs
        .chunks(3)
        .map(|c| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt())
        .sum::<f64>();
    (total, supports, scale)
}

/// Adds one element (or spring) matrix `ke` (`nd` square, 3 entries per node of
/// `nodes`, row-major) to K: transformed to the nodes' local frames (identity for
/// unconstrained nodes), with the known constrained values moved to the right-hand side.
/// `kq` is scratch space of at least `nd²` entries.
///
/// The free equations of a node are consecutive (see [`ordering::number_equations`]) and
/// so are their rows in a column of K: each node's rows in a column are found by one
/// search, the rest follow. Every entry gets the same single addition as when each entry
/// is searched alone (`scatter_reference`, test
/// `scatter_adds_the_same_numbers_as_one_search_per_entry`), so K is the same to the bit.
/// The nodes of one element are distinct (as every mesh and spring gives them), so each
/// entry of K gets at most one number from an element.
#[allow(clippy::too_many_arguments)]
fn scatter(
    nd: usize,
    nodes: &[usize],
    ke: &[f64],
    frames: &[Option<NodeFrame>],
    eq: &[Option<usize>],
    k: &mut SymCsc,
    rhs: &mut [f64],
    kq: &mut [f64],
) -> Result<(), SolveError> {
    let kref: &[f64] = if nodes.iter().any(|&n| frames[n].is_some()) {
        transform_element(nd, nodes, frames, ke, kq);
        &kq[..nd * nd]
    } else {
        &ke[..nd * nd]
    };
    let known = |b: usize| -> f64 {
        match &frames[nodes[b / 3]] {
            Some(fr) if b % 3 >= fr.n_free => fr.g[b % 3],
            _ => 0.0,
        }
    };
    // Known (prescribed) values to the right-hand side, in the order of the old loop.
    for a in 0..nd {
        let Some(r) = eq[3 * nodes[a / 3] + a % 3] else {
            continue;
        };
        for b in 0..nd {
            if eq[3 * nodes[b / 3] + b % 3].is_none() {
                let g = known(b);
                if g != 0.0 {
                    rhs[r] -= kref[a * nd + b] * g;
                }
            }
        }
    }
    let outside =
        || SolveError::Numerical("internal error: matrix entry outside its pattern".into());
    let count = nd / 3;
    // Each node's first row in the previous column: (row, its index in that column). The
    // next column of the same node holds the same rows less its first entry (a node's
    // columns are tails of one list, see `SymCsc::pattern`), so every row sits one entry
    // higher: a guess, checked before use.
    const GUESSES: usize = 16;
    let mut guess = [(usize::MAX, 0usize); GUESSES];
    let mut prev_col = usize::MAX;
    for b in 0..nd {
        let Some(c) = eq[3 * nodes[b / 3] + b % 3] else {
            prev_col = usize::MAX;
            continue;
        };
        let follows = b % 3 != 0 && prev_col.checked_add(1) == Some(c);
        prev_col = c;
        let (s, e) = (k.col_ptr[c], k.col_ptr[c + 1]);
        let rows = &k.row_idx[s..e];
        for an in 0..count {
            let base = 3 * nodes[an];
            // The node's free rows r >= c (lower triangle) are consecutive equations, so
            // after the first they are the next entries of the column.
            let mut next: Option<(usize, usize)> = None; // (row, its index in the column)
            for i in 0..3 {
                let Some(r) = eq[base + i] else {
                    continue;
                };
                if r < c {
                    continue;
                }
                let p = match next {
                    Some((nr, np)) if nr == r && rows.get(np) == Some(&r) => np,
                    _ => {
                        let hint = match guess.get(an) {
                            Some(&(gr, gp)) if follows && gr != usize::MAX && r >= gr => {
                                (gp + (r - gr)).checked_sub(1)
                            }
                            _ => None,
                        };
                        match hint {
                            Some(h) if rows.get(h) == Some(&r) => h,
                            _ => rows.binary_search(&r).map_err(|_| outside())?,
                        }
                    }
                };
                if next.is_none()
                    && let Some(g) = guess.get_mut(an)
                {
                    *g = (r, p);
                }
                k.val[s + p] += kref[(3 * an + i) * nd + b];
                next = Some((r + 1, p + 1));
            }
            if next.is_none()
                && let Some(g) = guess.get_mut(an)
            {
                // No row of this node in this column: no guess for the next one.
                *g = (usize::MAX, 0);
            }
        }
    }
    Ok(())
}

/// [`scatter`] as it was before #247, one search per matrix entry. Kept to check
/// [`scatter`].
///
/// Adds one element (or spring) matrix `ke` (`nd` square, 3 entries per node of
/// `nodes`, row-major) to K: transformed to the nodes' local frames (identity for
/// unconstrained nodes), with the known constrained values moved to the right-hand side.
/// `kq` is scratch space of at least `nd²` entries.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn scatter_reference(
    nd: usize,
    nodes: &[usize],
    ke: &[f64],
    frames: &[Option<NodeFrame>],
    eq: &[Option<usize>],
    k: &mut SymCsc,
    rhs: &mut [f64],
    kq: &mut [f64],
) -> Result<(), SolveError> {
    let kref: &[f64] = if nodes.iter().any(|&n| frames[n].is_some()) {
        transform_element(nd, nodes, frames, ke, kq);
        &kq[..nd * nd]
    } else {
        &ke[..nd * nd]
    };
    let known = |b: usize| -> f64 {
        match &frames[nodes[b / 3]] {
            Some(fr) if b % 3 >= fr.n_free => fr.g[b % 3],
            _ => 0.0,
        }
    };
    for a in 0..nd {
        let Some(r) = eq[3 * nodes[a / 3] + a % 3] else {
            continue;
        };
        for b in 0..nd {
            if let Some(c) = eq[3 * nodes[b / 3] + b % 3] {
                k.add(r, c, kref[a * nd + b])?;
            } else {
                let g = known(b);
                if g != 0.0 {
                    rhs[r] -= kref[a * nd + b] * g;
                }
            }
        }
    }
    Ok(())
}

/// The moments about the origin of the applied loads (nodal forces and the forces and
/// moments of rigid remote loads at their points) and of the reactions (the constrained
/// parts of K u − f, `internal` already holding the spring forces as
/// [`reactions_with_springs`] leaves it, plus the forces of the springs on the part).
fn moments(
    positions: &[Point],
    frames: &[Option<NodeFrame>],
    springs: &[Spring],
    u: &[f64],
    internal: &[f64],
    f: &[f64],
    couplings: &[RigidCoupling],
) -> (Point, Point) {
    let cross = crate::coupling::cross;
    let mut applied = [0.0; 3];
    let mut reaction = [0.0; 3];
    let add = |acc: &mut Point, x: Point, v: Point| {
        let c = cross(x, v);
        for k in 0..3 {
            acc[k] += c[k];
        }
    };
    for (node, x) in positions.iter().enumerate() {
        add(
            &mut applied,
            *x,
            [f[3 * node], f[3 * node + 1], f[3 * node + 2]],
        );
        let Some(fr) = &frames[node] else { continue };
        let r = [
            internal[3 * node] - f[3 * node],
            internal[3 * node + 1] - f[3 * node + 1],
            internal[3 * node + 2] - f[3 * node + 2],
        ];
        for kk in fr.n_free..3 {
            let c = dot3(fr.t[kk], r);
            add(&mut reaction, *x, fr.t[kk].map(|t| c * t));
        }
    }
    for rc in couplings {
        add(&mut applied, rc.point, rc.force);
        for k in 0..3 {
            applied[k] += rc.moment[k];
        }
    }
    let (fs, _) = springs::spring_forces(springs, u, internal.len(), 0);
    for (node, x) in positions.iter().enumerate() {
        let v = [fs[3 * node], fs[3 * node + 1], fs[3 * node + 2]];
        if v != [0.0; 3] {
            add(&mut reaction, *x, v.map(|c| -c));
        }
    }
    (applied, reaction)
}

/// [`scatter`] for an element (or spring) with nodes that follow a rigid remote load:
/// every node's displacement is written as a sum of columns times unknowns — the frame
/// columns of a supported node (free ones with their equation, constrained ones with
/// their known value), the axes of a free node, or the six columns of A (see
/// `coupling`) of a node that follows remote load c, with that load's six equations
/// from `n_own + 6c` — and K' = colᵀ K col is added for every pair.
#[allow(clippy::too_many_arguments)]
fn scatter_coupled(
    nd: usize,
    nodes: &[usize],
    ke: &[f64],
    sys: &LinearSystem,
    eq: &[Option<usize>],
    n_own: usize,
    k: &mut SymCsc,
    rhs: &mut [f64],
) -> Result<(), SolveError> {
    // (equation, known value, column) for each unknown of each node.
    type Col = (Option<usize>, f64, [f64; 3]);
    let ident = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let basis = |node: usize| -> Vec<Col> {
        if let Some(c) = sys.slave(node) {
            let (cols, known) = sys.columns(c, node);
            let mut out: Vec<Col> = (0..sys.free_of(c))
                .map(|j| (Some(n_own + 6 * c + j), 0.0, cols[j]))
                .collect();
            if known != [0.0; 3] {
                out.push((None, 1.0, known));
            }
            return out;
        }
        match &sys.frames[node] {
            Some(fr) => (0..3)
                .map(|kk| {
                    if kk < fr.n_free {
                        (eq[3 * node + kk], 0.0, fr.t[kk])
                    } else {
                        (None, fr.g[kk], fr.t[kk])
                    }
                })
                .collect(),
            None => (0..3)
                .map(|kk| (eq[3 * node + kk], 0.0, ident[kk]))
                .collect(),
        }
    };
    let bases: Vec<Vec<Col>> = nodes.iter().map(|&n| basis(n)).collect();
    for (a, ba) in bases.iter().enumerate() {
        for (b, bb) in bases.iter().enumerate() {
            // K_ab times each column of b, then dotted with each column of a.
            for &(rb, gb, cb) in bb {
                let mut kc = [0.0; 3];
                for (p, kcp) in kc.iter_mut().enumerate() {
                    *kcp = (0..3)
                        .map(|q| ke[(3 * a + p) * nd + 3 * b + q] * cb[q])
                        .sum();
                }
                for &(ra, _, ca) in ba {
                    let Some(r) = ra else { continue };
                    let v = dot3(ca, kc);
                    match rb {
                        Some(c) => k.add(r, c, v)?,
                        None if gb != 0.0 => rhs[r] -= v * gb,
                        None => {}
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// K' = Tᵀ K T for one element, block by block: block (a, b) of K' is T_aᵀ K_ab T_b,
/// with T the node's frame (columns `t[k]`) or the identity.
fn transform_element(
    nd: usize,
    nodes: &[usize],
    frames: &[Option<NodeFrame>],
    ke: &[f64],
    out: &mut [f64],
) {
    let ident = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let t_of = |n: usize| frames[n].as_ref().map_or(ident, |fr| fr.t);
    for (a, &na) in nodes.iter().enumerate() {
        let ta = t_of(na);
        for (b, &nb) in nodes.iter().enumerate() {
            let tb = t_of(nb);
            for i in 0..3 {
                for j in 0..3 {
                    // (Tᵀ K T)_ij = t_a[i] . (K_ab t_b[j])
                    let mut s = 0.0;
                    for p in 0..3 {
                        let mut kt = 0.0;
                        for q in 0..3 {
                            kt += ke[(3 * a + p) * nd + 3 * b + q] * tb[j][q];
                        }
                        s += ta[i][p] * kt;
                    }
                    out[(3 * a + i) * nd + 3 * b + j] = s;
                }
            }
        }
    }
}

/// Why the sparse Cholesky factorisation stopped, before it is put in words for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FactorError {
    /// A memory request failed, or the factor has more entries than an index can count.
    OutOfMemory,
    /// The pivot of this row (in the permuted order) was not positive: K is not positive
    /// definite there.
    NotPositive {
        /// Row in the permuted order.
        row: usize,
    },
}

impl From<FaerError> for FactorError {
    fn from(_: FaerError) -> Self {
        // Both kinds (out of memory, index overflow) mean the model is too large.
        FactorError::OutOfMemory
    }
}

impl From<LltError> for FactorError {
    fn from(e: LltError) -> Self {
        match e {
            LltError::NonPositivePivot { index } => FactorError::NotPositive { row: index },
        }
    }
}

impl From<SparseLltError> for FactorError {
    fn from(e: SparseLltError) -> Self {
        match e {
            SparseLltError::Numeric(n) => n.into(),
            SparseLltError::Generic(g) => g.into(),
        }
    }
}

/// The user's message for a failed factorisation (CLAUDE.md rule 6: say what happened).
/// `location` gives the position (mm) of the node behind a permuted row, when known. The
/// free-motion check has already run, so a non-positive pivot is a loose piece or a bad
/// mesh, not a missing fixture.
fn factor_error(e: FactorError, location: impl Fn(usize) -> Option<Point>) -> SolveError {
    match e {
        FactorError::OutOfMemory => SolveError::TooBig,
        FactorError::NotPositive { row } => {
            let near = location(row)
                .map(|p| format!(" near ({:.1}, {:.1}, {:.1}) mm", p[0], p[1], p[2]))
                .unwrap_or_default();
            SolveError::Numerical(format!(
                "the model has no stiffness{near}. A piece of the part may be loose (not held \
                 by a fixture and not joined to the rest), or the mesh there may be bad."
            ))
        }
    }
}

/// The sparse Cholesky factor (LLᵀ) of K with faer, eliminating the equations in their
/// own order (they are numbered in the fill-reducing order, see `ordering`). K is read in
/// place and never copied: without a permutation faer's numeric factorisation reads the
/// lower triangle as it is. The symbolic analysis without a permutation reads the upper
/// triangle (faer 0.24 `factorize_symbolic_cholesky`), so it is given the transposed
/// pattern, indices only, which is dropped before the factor is allocated.
///
/// With openings (see [`Opening`]) it is LDLᵀ, D on the diagonal of L. Its signs show whether the matrix
/// is what it should be: below zero at the openings only.
pub(crate) struct Factor {
    n: usize,
    symbolic: SymbolicCholesky<usize>,
    l_values: Vec<f64>,
    with_signs: bool,
}

impl Factor {
    fn new(k: &SymCsc, openings: &[(usize, f64)]) -> Result<Self, FactorError> {
        let n = k.n;
        let with_signs = !openings.is_empty();
        let symbolic_stage = timing::Stage::begin("solve: symbolic factorisation");
        let symbolic = {
            let (col_ptr, row_idx) = k.upper_pattern();
            let upper = SymbolicSparseColMatRef::new_checked(n, n, &col_ptr, None, &row_idx);
            factorize_symbolic_cholesky(
                upper,
                Side::Upper,
                SymmetricOrdering::Identity,
                Default::default(),
            )?
        };
        symbolic_stage.end();
        let _numeric_stage = timing::Stage::begin("solve: numeric factorisation (all cores)");
        let lower = SymbolicSparseColMatRef::new_checked(n, n, &k.col_ptr, None, &k.row_idx);
        let mat = SparseColMatRef::new(lower, &k.val);
        room_for(symbolic.len_val().saturating_mul(size_of::<f64>()))
            .map_err(|_| FactorError::OutOfMemory)?;
        let mut l_values: Vec<f64> = Vec::new();
        l_values
            .try_reserve_exact(symbolic.len_val())
            .map_err(|_| FactorError::OutOfMemory)?;
        l_values.resize(symbolic.len_val(), 0.0);
        let par = faer::get_global_parallelism();
        if with_signs {
            let mut mem = MemBuffer::try_new(
                symbolic.factorize_numeric_ldlt_scratch::<f64>(par, Default::default()),
            )
            .map_err(|_| FactorError::OutOfMemory)?;
            let done = symbolic.factorize_numeric_ldlt(
                &mut l_values,
                mat,
                Side::Lower,
                Default::default(),
                par,
                MemStack::new(&mut mem),
                Default::default(),
            );
            if let Err(LdltError::ZeroPivot { index }) = done {
                return Err(FactorError::NotPositive { row: index });
            }
            let d = pivots(&symbolic, &l_values);
            let mut next = openings.iter().map(|o| o.0).peekable();
            for (row, d) in d.into_iter().enumerate() {
                let opening = next.next_if_eq(&row).is_some();
                if !(if opening { d < 0.0 } else { d > 0.0 }) {
                    return Err(FactorError::NotPositive { row });
                }
            }
        } else {
            let mut mem = MemBuffer::try_new(
                symbolic.factorize_numeric_llt_scratch::<f64>(par, Default::default()),
            )
            .map_err(|_| FactorError::OutOfMemory)?;
            symbolic.factorize_numeric_llt(
                &mut l_values,
                mat,
                Side::Lower,
                Default::default(),
                par,
                MemStack::new(&mut mem),
                Default::default(),
            )?;
        }
        Ok(Self {
            n,
            symbolic,
            l_values,
            with_signs,
        })
    }

    /// Solves K X = B in place for `columns` right-hand sides, one after another in `x`.
    pub fn solve(&self, x: &mut [f64], columns: usize) -> Result<(), SolveError> {
        let _solve_stage = timing::Stage::begin("solve: forward and back substitution");
        let par = faer::get_global_parallelism();
        let mut mem = MemBuffer::try_new(self.symbolic.solve_in_place_scratch::<f64>(columns, par))
            .map_err(|_| SolveError::TooBig)?;
        let x = MatMut::from_column_major_slice_mut(x, self.n, columns);
        let stack = MemStack::new(&mut mem);
        if self.with_signs {
            let ldlt = LdltRef::new(&self.symbolic, &self.l_values);
            ldlt.solve_in_place_with_conj(Conj::No, x, par, stack);
        } else {
            let llt = LltRef::new(&self.symbolic, &self.l_values);
            llt.solve_in_place_with_conj(Conj::No, x, par, stack);
        }
        Ok(())
    }
}

/// The diagonal of a factor.
fn pivots(symbolic: &SymbolicCholesky<usize>, values: &[f64]) -> Vec<f64> {
    match symbolic.raw() {
        SymbolicCholeskyRaw::Simplicial(s) => {
            let first = &s.col_ptr()[..s.ncols()];
            first.iter().map(|p| values[*p]).collect()
        }
        SymbolicCholeskyRaw::Supernodal(s) => {
            let mut out = Vec::with_capacity(s.nrows());
            for i in 0..s.n_supernodes() {
                let columns = s.supernode_end()[i] - s.supernode_begin()[i];
                let own = &values[s.col_ptr_for_val()[i]..s.col_ptr_for_val()[i + 1]];
                let rows = own.len() / columns.max(1);
                out.extend((0..columns).map(|j| own[j * rows + j]));
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of n³ nodes, each joined to its neighbours in the grid's cubes (8-node
    /// elements), with the coordinates.
    fn grid(n: usize) -> (Vec<usize>, Vec<Point>) {
        let id = |i: usize, j: usize, k: usize| (k * n + j) * n + i;
        let mut conn = Vec::new();
        let mut coords = vec![[0.0; 3]; n * n * n];
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    coords[id(i, j, k)] = [i as f64, j as f64, k as f64];
                    if i + 1 < n && j + 1 < n && k + 1 < n {
                        for (a, b, c) in [(0, 0), (1, 0), (0, 1), (1, 1)]
                            .iter()
                            .flat_map(|&(a, b)| [(a, b, 0), (a, b, 1)])
                            .collect::<Vec<_>>()
                        {
                            conn.push(id(i + a, j + b, k + c));
                        }
                    }
                }
            }
        }
        (conn, coords)
    }

    /// A symmetric positive definite matrix on the grid with equations numbered by `eq`:
    /// a 3 × 3 block for every pair of neighbouring nodes and a diagonal that dominates
    /// each row (Gershgorin: positive definite). The values depend on the nodes only, not
    /// on the numbering.
    fn grid_matrix(conn: &[usize], n_nodes: usize, eq: &[Option<usize>]) -> SymCsc {
        let graph = NodeGraph::from_elements(conn, 8, n_nodes);
        let mut k = SymCsc::pattern(&graph, eq, 3 * n_nodes, &[]);
        for v in 0..n_nodes {
            let nbrs = &graph.adj[graph.xadj[v]..graph.xadj[v + 1]];
            let deg = nbrs.len() as f64;
            for c in 0..3 {
                let e = eq[3 * v + c].expect("every equation is free");
                k.add(e, e, 1.3 * deg + 1.0 + c as f64)
                    .expect("diagonal is in the pattern");
                for &w in nbrs {
                    for d in 0..3 {
                        let f = eq[3 * w + d].expect("every equation is free");
                        let val = if c == d { -1.0 } else { 0.1 };
                        // Each pair is visited from both ends; keep one (lower) copy.
                        if f > e {
                            k.add(f, e, val).expect("pair is in the pattern");
                        }
                    }
                }
            }
        }
        k
    }

    #[test]
    fn nested_dissection_gives_the_same_solution() {
        // 4: faer picks its simplicial factorisation; 9: its supernodal one.
        for n in [4, 9] {
            same_solution_on_grid(n);
        }
    }

    fn same_solution_on_grid(n: usize) {
        let n_nodes = n * n * n;
        let (conn, coords) = grid(n);
        let b: Vec<f64> = (0..3 * n_nodes)
            .map(|i| ((i * 37) % 11) as f64 - 5.0)
            .collect();
        let n_free = vec![3; n_nodes];
        // Natural order, then nested dissection.
        let natural: Vec<usize> = (0..n_nodes).collect();
        let graph = NodeGraph::from_elements(&conn, 8, n_nodes);
        let nd = ordering::nested_dissection(&graph, &coords, &vec![true; n_nodes]);
        assert_ne!(nd, natural);
        let mut solutions = Vec::new();
        for order in [natural, nd] {
            let (eq, n_eq) = ordering::number_equations(&order, &n_free).expect("complete");
            let k = grid_matrix(&conn, n_nodes, &eq);
            let mut rhs = vec![0.0; n_eq];
            for (dof, e) in eq.iter().enumerate() {
                rhs[e.expect("free")] = b[dof];
            }
            let mut x = rhs.clone();
            let factor = Factor::new(&k, &[]).expect("factors");
            factor.solve(&mut x, 1).expect("solves");
            // It is the solution: K x = b.
            for (p, q) in k.mul_vec(&x).iter().zip(&rhs) {
                assert!((p - q).abs() < 1e-9, "{p} vs {q}");
            }
            let by_dof: Vec<f64> = eq.iter().map(|e| x[e.expect("free")]).collect();
            solutions.push(by_dof);
        }
        let scale = solutions[0].iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        for (p, q) in solutions[0].iter().zip(&solutions[1]) {
            assert!((p - q).abs() <= 1e-10 * scale, "{p} vs {q}");
        }
    }

    /// A small pseudo-random number generator (64-bit linear congruential, Knuth's MMIX
    /// constants), so the tests are the same on every run.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 11
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }

        /// A number in [-1, 1).
        fn unit(&mut self) -> f64 {
            (self.next() as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
        }
    }

    /// A random small model: `n_elem` elements of `nn` distinct nodes out of `n_nodes`,
    /// random support frames (some nodes with 0, 1 or 2 free directions and prescribed
    /// values, some nodes following a rigid remote load), numbered in a random node order.
    struct RandomModel {
        conn: Vec<usize>,
        nn: usize,
        frames: Vec<Option<NodeFrame>>,
        eq: Vec<Option<usize>>,
        n_own: usize,
    }

    fn random_model(seed: u64, n_nodes: usize, n_elem: usize, nn: usize) -> RandomModel {
        let mut rng = Lcg(seed);
        let mut conn = Vec::new();
        for _ in 0..n_elem {
            let mut nodes: Vec<usize> = Vec::new();
            while nodes.len() < nn {
                let v = rng.below(n_nodes);
                if !nodes.contains(&v) {
                    nodes.push(v);
                }
            }
            conn.extend(nodes);
        }
        let frames: Vec<Option<NodeFrame>> = (0..n_nodes)
            .map(|_| {
                (rng.below(4) == 0).then(|| {
                    // A rotation about z by a random angle: orthonormal columns.
                    let (sn, cs) = (rng.unit() * 3.0).sin_cos();
                    NodeFrame {
                        t: [[cs, sn, 0.0], [-sn, cs, 0.0], [0.0, 0.0, 1.0]],
                        n_free: rng.below(3),
                        g: [
                            rng.unit(),
                            rng.unit(),
                            if rng.below(2) == 0 { 0.0 } else { rng.unit() },
                        ],
                        owner: [None; 3],
                    }
                })
            })
            .collect();
        let mut n_free: Vec<usize> = frames
            .iter()
            .map(|f| f.as_ref().map_or(3, |f| f.n_free))
            .collect();
        for f in n_free.iter_mut() {
            if rng.below(10) == 0 {
                *f = 0; // follows a remote load, or is fully held
            }
        }
        let mut order: Vec<usize> = (0..n_nodes).collect();
        for i in (1..n_nodes).rev() {
            order.swap(i, rng.below(i + 1));
        }
        let (eq, n_own) = ordering::number_equations(&order, &n_free).expect("complete");
        RandomModel {
            conn,
            nn,
            frames,
            eq,
            n_own,
        }
    }

    /// Large moments (N·mm) do not hide an error in the forces (N) when both are measured as forces.
    #[test]
    fn moments_do_not_hide_an_error_in_the_forces() {
        let system = Assembled {
            k: SymCsc {
                n: 6,
                col_ptr: (0..=6).collect(),
                row_idx: (0..6).collect(),
                val: vec![1.0; 6],
            },
            rhs: Vec::new(),
            eq: (0..6).map(Some).collect(),
            n_own: 6,
            openings: Vec::new(),
        };
        // The second node is a turning node.
        let rhs = [1.0, 0.0, 0.0, 1e6, 0.0, 0.0];
        let mut x = rhs;
        x[0] += 1e-3;
        let size = system.size_with_turns(1, &[1000.0]);
        let found = system.residual_in(size, &x, &rhs);
        assert!((found - 1e-6).abs() < 1e-11, "{found:e}");
        assert!(system.residual(&x, &rhs) < 1e-8);
    }

    #[test]
    fn the_pattern_from_the_node_graph_is_the_same() {
        for seed in 1..=12 {
            let nn = [4, 10, 3, 6][seed as usize % 4];
            let n_nodes = 20 + 7 * seed as usize;
            let m = random_model(seed, n_nodes, 3 * n_nodes / nn + 2, nn);
            let mut rng = Lcg(seed + 100);
            // Some remote-load equations after the own ones, joined to random equations.
            let n_eq = m.n_own + 6 * (seed as usize % 3);
            let mut extra = Vec::new();
            for _ in 0..(seed as usize % 4) * 15 {
                extra.push((rng.below(n_eq), rng.below(n_eq)));
            }
            extra.push((n_eq + 3, 0)); // out of range: left out, as before
            let graph = NodeGraph::from_elements(&m.conn, m.nn, n_nodes);
            let now = SymCsc::pattern(&graph, &m.eq, n_eq, &extra);
            let before = SymCsc::pattern_reference(&m.conn, m.nn, n_nodes, &m.eq, n_eq, &extra);
            assert_eq!(now.n, before.n);
            assert_eq!(now.col_ptr, before.col_ptr, "seed {seed}");
            assert_eq!(now.row_idx, before.row_idx, "seed {seed}");
            assert_eq!(now.val.len(), before.val.len());
        }
    }

    #[test]
    fn scatter_adds_the_same_numbers_as_one_search_per_entry() {
        for seed in 1..=10 {
            let nn = [4, 10, 3][seed as usize % 3];
            let n_nodes = 30 + 5 * seed as usize;
            let m = random_model(seed, n_nodes, 4 * n_nodes / nn + 3, nn);
            let graph = NodeGraph::from_elements(&m.conn, m.nn, n_nodes);
            let mut now = SymCsc::pattern(&graph, &m.eq, m.n_own, &[]);
            let mut before = SymCsc::pattern(&graph, &m.eq, m.n_own, &[]);
            let (mut rhs_now, mut rhs_before) = (vec![0.0; m.n_own], vec![0.0; m.n_own]);
            let nd = 3 * nn;
            let mut rng = Lcg(seed + 7);
            let mut kq = vec![0.0; nd * nd];
            // Twice over every element, so entries get sums of several numbers.
            for nodes in m.conn.chunks(nn).chain(m.conn.chunks(nn)) {
                let mut ke = vec![0.0; nd * nd];
                for a in 0..nd {
                    for b in 0..=a {
                        let v = rng.unit() * 1e3;
                        ke[a * nd + b] = v;
                        ke[b * nd + a] = v;
                    }
                }
                scatter(
                    nd,
                    nodes,
                    &ke,
                    &m.frames,
                    &m.eq,
                    &mut now,
                    &mut rhs_now,
                    &mut kq,
                )
                .expect("in the pattern");
                scatter_reference(
                    nd,
                    nodes,
                    &ke,
                    &m.frames,
                    &m.eq,
                    &mut before,
                    &mut rhs_before,
                    &mut kq,
                )
                .expect("in the pattern");
            }
            let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&now.val), bits(&before.val), "seed {seed}");
            assert_eq!(bits(&rhs_now), bits(&rhs_before), "seed {seed}");
            assert!(now.val.iter().any(|&v| v != 0.0));
        }
    }

    #[test]
    fn scatter_refuses_an_entry_outside_the_pattern() {
        let m = random_model(5, 30, 10, 4);
        let graph = NodeGraph::from_elements(&m.conn, 4, 30);
        let mut k = SymCsc::pattern(&graph, &m.eq, m.n_own, &[]);
        // An element whose nodes share no element: some of its pairs are not in K.
        let mut lonely = Vec::new();
        'outer: for a in 0..30 {
            for b in a + 1..30 {
                let together = m.conn.chunks(4).any(|e| e.contains(&a) && e.contains(&b));
                if !together && m.eq[3 * a].is_some() && m.eq[3 * b].is_some() {
                    lonely = vec![a, b];
                    break 'outer;
                }
            }
        }
        assert_eq!(lonely.len(), 2);
        let ke = vec![1.0; 36];
        let mut rhs = vec![0.0; m.n_own];
        let mut kq = vec![0.0; 36];
        assert!(scatter(6, &lonely, &ke, &m.frames, &m.eq, &mut k, &mut rhs, &mut kq).is_err());
    }

    #[test]
    fn upper_pattern_is_the_transpose() {
        let (conn, _) = grid(3);
        let eq: Vec<Option<usize>> = (0..81).map(Some).collect();
        let k = SymCsc::pattern(&NodeGraph::from_elements(&conn, 8, 27), &eq, 81, &[]);
        let (ptr, idx) = k.upper_pattern();
        let mut lower = Vec::new();
        for c in 0..k.n {
            for &r in &k.row_idx[k.col_ptr[c]..k.col_ptr[c + 1]] {
                lower.push((r, c));
            }
        }
        let mut upper = Vec::new();
        for c in 0..k.n {
            let rows = &idx[ptr[c]..ptr[c + 1]];
            assert!(rows.windows(2).all(|w| w[0] < w[1]));
            upper.extend(rows.iter().map(|&r| (c, r)));
        }
        lower.sort_unstable();
        upper.sort_unstable();
        assert_eq!(lower, upper);
    }

    /// Two plates of springs, the second one held only by stiff conditions over patches of both, as in a
    /// joint of two faces. `every`: every so many conditions stay full matrices, the rest are openings.
    struct Plates {
        side: usize,
        every: usize,
        holds: Vec<Patch>,
    }

    /// Conditions over some nodes: their rows and stiffness.
    struct Patch {
        nodes: Vec<usize>,
        rows: Vec<Vec<f64>>,
        k: Vec<f64>,
    }

    impl Plates {
        fn new(side: usize, every: usize) -> Self {
            let mut rng = Lcg(5);
            let mut holds = Vec::new();
            // As wide as four elements with nodes halfway, so every node is in up to nine of them.
            for i in (0..side - 4).step_by(2) {
                for j in (0..side - 4).step_by(2) {
                    let nodes: Vec<usize> = (0..50)
                        .map(|n| (n / 25 * side + i + n % 25 / 5) * side + j + n % 5)
                        .collect();
                    // Four conditions, so that they do not fill their second place.
                    let mut row = |c: usize| -> Vec<f64> {
                        (0..150)
                            .map(|a| {
                                let sign = if a < 75 { 1.0 } else { -1.0 };
                                let own = if a % 3 == c % 3 { 1.0 } else { 0.0 };
                                sign * own * (0.5 + if c == 3 { rng.unit() } else { 0.5 })
                            })
                            .collect()
                    };
                    let rows = (0..4).map(&mut row).collect();
                    let k = vec![1e4, 1e4, 1e4, 3e3];
                    holds.push(Patch { nodes, rows, k });
                }
            }
            Self { side, every, holds }
        }

        fn springs(&self) -> Vec<[usize; 2]> {
            let n = self.side;
            let at = |p: usize, i: usize, j: usize| (p * n + i) * n + j;
            let mut out = Vec::new();
            for (p, i, j) in (0..2 * n * n).map(|k| (k / n / n, k / n % n, k % n)) {
                if i + 1 < n {
                    out.push([at(p, i, j), at(p, i + 1, j)]);
                }
                if j + 1 < n {
                    out.push([at(p, i, j), at(p, i, j + 1)]);
                }
            }
            out
        }

        /// The conditions with openings, or the others.
        fn patches(&self, apart: bool) -> impl Iterator<Item = &Patch> {
            let every = self.every;
            let own = move |i: usize| every > 0 && !i.is_multiple_of(every);
            let all = self.holds.iter().enumerate();
            all.filter(move |(i, _)| own(*i) == apart).map(|x| x.1)
        }
    }

    impl MoreStiffness for Plates {
        fn groups(&self) -> Vec<Vec<usize>> {
            let full = self.patches(false).map(|h| h.nodes.clone());
            let springs = self.springs();
            springs.iter().map(|s| s.to_vec()).chain(full).collect()
        }

        fn matrices(&self, each: TakeMatrix) -> Result<(), SolveError> {
            for s in self.springs() {
                let k: Vec<f64> = (0..36)
                    .map(|i| match (i / 6 % 3 == i % 3, i / 18 == i % 6 / 3) {
                        (true, true) => 1.0,
                        (true, false) => -1.0,
                        _ => 0.0,
                    })
                    .collect();
                each(&s, &k)?;
            }
            for h in self.patches(false) {
                let n = 3 * h.nodes.len();
                let mut k = vec![0.0; n * n];
                for (row, stiff) in h.rows.iter().zip(&h.k) {
                    for i in 0..n * n {
                        k[i] += stiff * row[i / n] * row[i % n];
                    }
                }
                each(&h.nodes, &k)?;
            }
            Ok(())
        }

        fn openings(&self) -> Vec<Opening<'_>> {
            self.patches(true)
                .map(|h| Opening {
                    nodes: h.nodes.clone(),
                    rows: &h.rows,
                    k: &h.k,
                    at: [
                        (h.nodes[12] / self.side) as f64,
                        (h.nodes[12] % self.side) as f64,
                        0.0,
                    ],
                })
                .collect()
        }
    }

    /// Unknowns of their own for stiff conditions give the same movements as the full matrices, with far
    /// fewer entries in the factor; also with prescribed movements in turned directions.
    #[test]
    fn openings_give_the_same_with_a_smaller_factor() {
        let side = 24;
        let n = side * side;
        let positions: Vec<Point> = (0..2 * n)
            .map(|k| [(k % n / side) as f64, (k % side) as f64, (k / n) as f64])
            .collect();
        // One edge of the first plate is held, partly in turned directions and with a movement.
        let (s, c) = 0.3_f64.sin_cos();
        let frames: Vec<Option<NodeFrame>> = (0..2 * n)
            .map(|k| {
                (k < side).then_some(NodeFrame {
                    t: [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]],
                    n_free: usize::from(k % 3 == 1),
                    g: [0.0, 0.01 * k as f64, -0.2],
                    owner: [None; 3],
                })
            })
            .collect();
        let f: Vec<f64> = (0..6 * n).map(|i| ((i * 7) % 5) as f64 - 1.0).collect();
        let run = |every: usize| {
            let ties = Plates::new(side, every);
            let sys = LinearSystem {
                conn: &[],
                nn: 4,
                positions: &positions,
                frames: &frames,
                f: &f,
                element_count: 1,
                springs: &[],
                couplings: &[],
                slave_of: &[],
                ties: Some(&ties),
                held: &[],
                turning_from: usize::MAX,
            };
            let system = assemble(&sys, |_, _, _| Ok(()), &RunControl::new()).expect("assembles");
            let factor = system.factor(&sys).expect("factors");
            let mut x = system.rhs.clone();
            factor.solve(&mut x, 1).expect("solves");
            let residual = system.residual(&x, &system.rhs);
            assert!(residual < 1e-9, "{residual:e}");
            // The right-hand side without the openings, by node.
            let alone = system.without_openings(&system.rhs);
            let at = |e: &Option<usize>| e.map_or(0.0, |e| alone[e]);
            let alone: Vec<f64> = system.eq[..6 * n].iter().map(at).collect();
            let entries = factor.symbolic.len_val();
            (system.displacements(&sys, &x), entries, alone)
        };
        let (full, entries, with_full) = run(0);
        let (apart, fewer, without) = run(20);
        // The prescribed movements ask for the same forces, whichever way the conditions are written.
        let largest = with_full.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        assert!(largest > 1e3, "the movements matter: {largest}");
        for (a, b) in with_full.iter().zip(&without) {
            assert!((a - b).abs() < 1e-12 * largest, "{a} and {b}");
        }
        let size = full.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        assert!(size > 1.0);
        for (a, b) in full.iter().zip(&apart) {
            assert!((a - b).abs() < 1e-9 * size, "{a} and {b}");
        }
        println!("entries {entries} and {fewer}");
        assert!(3 * fewer < 2 * entries, "{fewer} against {entries}");
    }

    /// Without a full matrix that holds the second plate the signs of the factor are wrong, or it is zero.
    #[test]
    fn a_loose_part_below_openings_is_told() {
        let k = SymCsc {
            n: 3,
            col_ptr: vec![0, 3, 5, 6],
            row_idx: vec![0, 1, 2, 1, 2, 2],
            val: vec![1.0, 0.0, -1.0, 1.0, 1.0, -1.0],
        };
        assert!(Factor::new(&k, &[(2, 1.0)]).is_ok());
        let wrong = Factor::new(&k, &[]).err();
        assert!(matches!(wrong, Some(FactorError::NotPositive { .. })));
        let wrong = Factor::new(&k, &[(1, 1.0), (2, 1.0)]);
        assert_eq!(wrong.err(), Some(FactorError::NotPositive { row: 1 }));
    }

    #[test]
    fn factorisation_errors_are_told_honestly() {
        // Running out of memory (or of index range) is "too big", never "can move freely".
        assert_eq!(
            factor_error(FaerError::OutOfMemory.into(), |_| None),
            SolveError::TooBig
        );
        assert_eq!(
            factor_error(FaerError::IndexOverflow.into(), |_| None),
            SolveError::TooBig
        );
        assert!(
            SolveError::TooBig
                .to_string()
                .starts_with("This model is too big for the memory on this computer")
        );
        // A non-positive pivot names where it happened.
        let e: FactorError =
            SparseLltError::Numeric(LltError::NonPositivePivot { index: 7 }).into();
        assert_eq!(e, FactorError::NotPositive { row: 7 });
        let msg = factor_error(e, |row| (row == 7).then_some([1.0, 2.26, -3.0])).to_string();
        assert!(msg.starts_with("The solver could not finish: the model has no stiffness"));
        assert!(msg.contains("near (1.0, 2.3, -3.0) mm"), "{msg}");
        assert!(!msg.contains("move freely"));
        let msg = factor_error(e, |_| None).to_string();
        assert!(msg.contains("no stiffness. A piece"), "{msg}");
    }
}
