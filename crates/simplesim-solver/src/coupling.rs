//! Remote loads (3D only, issue #153): a force F, a moment M and an optional mass m at a
//! point P away from the part, joined to picked faces rigidly or flexibly.
//!
//! # Rigid (kinematic coupling, the default)
//! The faces move as one rigid body with a reference point at P that has six unknowns,
//! a translation u_P and a small rotation θ_P:
//!
//! ```text
//!   u_i = u_P + θ_P × (x_i − P) = A_i q,   A_i = [ I | −[x_i − P]× ],   q = (u_P, θ_P)
//! ```
//!
//! for every node i of the faces (corner and mid-edge nodes). The faces' own unknowns are
//! eliminated: they become dependent ("slave") on q, the element matrices of the
//! elements touching them are transformed with A (K_q = Aᵀ K A, block by block), their
//! nodal forces with Aᵀ f, and F and M act on q directly. This is the elimination of
//! multipoint constraints by transformation (R. D. Cook, D. S. Malkus, M. E. Plesha,
//! R. J. Witt, *Concepts and Applications of Finite Element Analysis*, 4th ed., ch. 9,
//! "constraints: multipoint constraints by transformation" — section to be checked), the
//! "kinematic coupling" / RBE2 of commercial codes (Abaqus Analysis User's Manual,
//! "Kinematic coupling constraints"; MSC Nastran Quick Reference Guide, RBE2 — both to be
//! checked). K stays symmetric positive definite, so the sparse Cholesky solve is
//! unchanged; the six equations of each reference are numbered last.
//!
//! # Flexible (distributing coupling)
//! No stiffness is added: F and M are shared out over the nodes as forces that add up to
//! F and to the moment M about P, in proportion to weights w_i (the consistent nodal area
//! ∫ N_i dA, so a pure force gives exactly a uniform traction F / A):
//!
//! ```text
//!   c = Σ w_i x_i / W,   r_i = x_i − c,   M_c = M + (P − c) × F,
//!   I_c = Σ w_i (|r_i|² 1 − r_i r_iᵀ),   α = I_c⁻¹ M_c,
//!   f_i = w_i F / W + w_i α × r_i.
//! ```
//!
//! Then Σ f_i = F (Σ w_i r_i = 0) and Σ r_i × f_i = I_c α = M_c, so the moment about P is
//! M. This is the distributing coupling / RBE3 of commercial codes with equal weights
//! per unit area (Abaqus Analysis User's Manual, "Distributing coupling constraints";
//! MSC Nastran Quick Reference Guide, RBE3 — both written from memory, to be checked).
//!
//! # Mass
//! A remote mass m adds the force m · a at P for every (unsuppressed) gravity load a in
//! the same load list, with either connection.

use crate::SolveError;
use crate::constraints::NodeFrame;
use simplesim_core::run::Point;

/// One rigid remote load: the reference point, its load and the nodes that follow it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RigidCoupling {
    /// The reference point P (mm).
    pub point: Point,
    /// Force at P (N), with the weight of a remote mass included.
    pub force: Point,
    /// Moment at P (N·mm).
    pub moment: Point,
    /// The face nodes, each once, sorted.
    pub nodes: Vec<usize>,
}

/// The six unknowns of a rigid coupling when a fixture holds some of its nodes: q = q₀ + T z,
/// where the columns of T are orthonormal (turns measured as a length, see
/// `assembly::hold_couplings`),
/// the first `n_free` entries of z are free and the others are zero.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RefFrame {
    /// The columns of T.
    pub t: [[f64; 6]; 6],
    /// How many are free.
    pub n_free: usize,
    /// q₀: the movement the fixtures ask for.
    pub known: [f64; 6],
}

impl RefFrame {
    /// [`columns`] for z instead of q, and the movement for z = 0.
    pub fn apply(&self, a: &[[f64; 3]; 6]) -> ([[f64; 3]; 6], [f64; 3]) {
        let times = |q: &[f64; 6]| -> [f64; 3] {
            std::array::from_fn(|k| (0..6).map(|j| a[j][k] * q[j]).sum())
        };
        (
            std::array::from_fn(|c| times(&self.t[c])),
            times(&self.known),
        )
    }
}

pub(crate) fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Why a rigid remote load cannot be on points that a support holds.
pub(crate) fn touches_support(name: &str) -> SolveError {
    SolveError::NotSupported(format!(
        "'{name}' is a rigid remote load on faces that touch a support (they share points with \
         it). Pick faces that do not touch a support, or make the remote load flexible."
    ))
}

/// For every node, which coupling (if any) it follows, from the couplings' node lists.
/// Refuses a node in two remote loads or one that a support also holds (named in plain
/// English by the caller's `names`).
pub(crate) fn slave_map(
    couplings: &[RigidCoupling],
    names: &[String],
    frames: &[Option<NodeFrame>],
    n_nodes: usize,
) -> Result<Vec<Option<usize>>, SolveError> {
    let mut of = vec![None; n_nodes];
    for (c, rc) in couplings.iter().enumerate() {
        let name = names.get(c).map_or("A remote load", String::as_str);
        for &n in &rc.nodes {
            if n >= n_nodes {
                return Err(SolveError::Numerical("bad remote load node".into()));
            }
            if frames[n].is_some() {
                return Err(touches_support(name));
            }
            if of[n].is_some() {
                return Err(SolveError::NotSupported(format!(
                    "'{name}' shares faces with another rigid remote load. Give each rigid \
                     remote load its own faces, or make one flexible."
                )));
            }
            of[n] = Some(c);
        }
    }
    Ok(of)
}

/// The columns of A for `node` following coupling `rc`: column j (0..6) is the
/// displacement of the node for a unit value of q_j.
pub(crate) fn columns(rc: &RigidCoupling, x: Point) -> [[f64; 3]; 6] {
    let r = sub(x, rc.point);
    let e = |k: usize| {
        let mut v = [0.0; 3];
        v[k] = 1.0;
        v
    };
    // Translation: e_k. Rotation about axis k: e_k × r.
    [
        e(0),
        e(1),
        e(2),
        cross(e(0), r),
        cross(e(1), r),
        cross(e(2), r),
    ]
}

/// [`columns`] for the turning node of a node that follows a coupling: it turns with it.
pub(crate) const TURNING_COLUMNS: [[f64; 3]; 6] = [
    [0.0; 3],
    [0.0; 3],
    [0.0; 3],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
];

/// The consistent nodal weights w_i = ∫ N_i dA over `tris` (one entry per node of the
/// mesh, zero elsewhere) and the total area, from a unit uniform traction.
pub(crate) fn nodal_weights(
    nodes: &[Point],
    tris: &[[usize; 3]],
    edges: Option<&crate::loads::EdgeMap>,
) -> Result<Vec<f64>, SolveError> {
    let mut f = vec![0.0; 3 * nodes.len()];
    let area = crate::loads::add_face_load(
        nodes,
        tris,
        edges,
        crate::loads::FaceLoad::Vector([1.0, 0.0, 0.0]),
        &mut f,
    )?;
    // Vector(1) spreads 1 N as traction 1/A: the x force at node i is w_i / A.
    Ok(f.chunks(3).map(|c| c[0] * area).collect())
}

/// The distributing-coupling forces (see the module documentation) for a flexible remote
/// load, added to `f` (3 per node). `w` are the nodal weights (zero off the faces).
/// Refuses faces whose nodes lie on one line (no moment can be shared out).
pub(crate) fn add_flexible(
    name: &str,
    nodes: &[Point],
    w: &[f64],
    point: Point,
    force: Point,
    moment: Point,
    f: &mut [f64],
) -> Result<(), SolveError> {
    let total: f64 = w.iter().sum();
    if !(total > 0.0 && total.is_finite()) {
        return Err(SolveError::Numerical(format!(
            "'{name}': the remote load's faces have no area."
        )));
    }
    let mut c = [0.0; 3];
    for (i, wi) in w.iter().enumerate().filter(|(_, w)| **w != 0.0) {
        for k in 0..3 {
            c[k] += wi * nodes[i][k] / total;
        }
    }
    let mut inertia = [[0.0; 3]; 3];
    for (i, wi) in w.iter().enumerate().filter(|(_, w)| **w != 0.0) {
        let r = sub(nodes[i], c);
        let rr = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
        for a in 0..3 {
            for b in 0..3 {
                let delta = if a == b { rr } else { 0.0 };
                inertia[a][b] += wi * (delta - r[a] * r[b]);
            }
        }
    }
    let pc = cross(sub(point, c), force);
    let mc = [moment[0] + pc[0], moment[1] + pc[1], moment[2] + pc[2]];
    let needs_moment = mc.iter().any(|v| *v != 0.0);
    let alpha = if needs_moment {
        solve3(&inertia)
            .map(|inv| mat_vec(&inv, mc))
            .ok_or_else(|| {
                SolveError::NotSupported(format!(
                    "'{name}': a flexible remote load needs faces that are not all on one line \
                 to carry a moment. Pick more faces, or make it rigid."
                ))
            })?
    } else {
        [0.0; 3]
    };
    for (i, wi) in w.iter().enumerate().filter(|(_, w)| **w != 0.0) {
        let r = sub(nodes[i], c);
        let ar = cross(alpha, r);
        for k in 0..3 {
            f[3 * i + k] += wi * force[k] / total + wi * ar[k];
        }
    }
    Ok(())
}

fn mat_vec(a: &[[f64; 3]; 3], v: Point) -> Point {
    std::array::from_fn(|i| (0..3).map(|k| a[i][k] * v[k]).sum())
}

/// Inverse of a symmetric 3 × 3 matrix by cofactors, `None` when its determinant is
/// below 1e-12 × the cube of its largest diagonal entry.
fn solve3(a: &[[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let c = |i: usize, j: usize| {
        let (i1, i2) = ((i + 1) % 3, (i + 2) % 3);
        let (j1, j2) = ((j + 1) % 3, (j + 2) % 3);
        a[i1][j1] * a[i2][j2] - a[i1][j2] * a[i2][j1]
    };
    let det = a[0][0] * c(0, 0) + a[0][1] * c(0, 1) + a[0][2] * c(0, 2);
    let scale = a[0][0].abs().max(a[1][1].abs()).max(a[2][2].abs());
    if !det.is_finite() || det.abs() <= 1e-12 * scale * scale * scale {
        return None;
    }
    Some(std::array::from_fn(|i| {
        std::array::from_fn(|j| c(j, i) / det)
    }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn flexible_forces_add_up_to_the_force_and_the_moment_about_the_point() {
        // Six nodes of a ring of radius 5 in the plane z = 0 with unequal weights.
        let nodes: Vec<Point> = (0..6)
            .map(|k| {
                let t = k as f64 * std::f64::consts::PI / 3.0;
                [5.0 * t.cos(), 5.0 * t.sin(), 0.0]
            })
            .collect();
        let w = [1.0, 2.0, 1.5, 0.5, 1.0, 3.0];
        let point = [1.0, -2.0, 30.0];
        let force = [10.0, -4.0, 7.0];
        let moment = [100.0, 50.0, -80.0];
        let mut f = vec![0.0; 18];
        add_flexible("R", &nodes, &w, point, force, moment, &mut f).unwrap();
        let mut sum = [0.0; 3];
        let mut about_p = [0.0; 3];
        for i in 0..6 {
            let fi = [f[3 * i], f[3 * i + 1], f[3 * i + 2]];
            let m = cross(sub(nodes[i], point), fi);
            for k in 0..3 {
                sum[k] += fi[k];
                about_p[k] += m[k];
            }
        }
        for k in 0..3 {
            assert!((sum[k] - force[k]).abs() < 1e-12, "{sum:?}");
            assert!((about_p[k] - moment[k]).abs() < 1e-9, "{about_p:?}");
        }
    }

    #[test]
    fn nodes_on_a_line_cannot_carry_a_moment() {
        let nodes = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let mut f = vec![0.0; 9];
        let w = [1.0, 1.0, 1.0];
        assert!(
            add_flexible("R", &nodes, &w, [0.0; 3], [0.0; 3], [1.0, 0.0, 0.0], &mut f).is_err()
        );
        // A force through the centroid needs no moment: fine.
        assert!(
            add_flexible(
                "R",
                &nodes,
                &w,
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0; 3],
                &mut f
            )
            .is_ok()
        );
    }

    #[test]
    fn rigid_columns_are_a_rigid_motion() {
        let rc = RigidCoupling {
            point: [1.0, 2.0, 3.0],
            force: [0.0; 3],
            moment: [0.0; 3],
            nodes: vec![],
        };
        let x = [4.0, -1.0, 5.0];
        let a = columns(&rc, x);
        // q = (u, θ) gives u + θ × (x − P).
        let (u, th) = ([0.1, 0.2, -0.3], [0.01, -0.02, 0.03]);
        let q = [u[0], u[1], u[2], th[0], th[1], th[2]];
        let got: Point = std::array::from_fn(|k| (0..6).map(|j| a[j][k] * q[j]).sum());
        let want = cross(th, sub(x, rc.point));
        for k in 0..3 {
            assert!((got[k] - (u[k] + want[k])).abs() < 1e-15);
        }
    }
}
