//! Elastic supports: springs spread over faces (3D) or edges (2D).
//!
//! An elastic support of stiffness k (N/mm³, force per unit area per mm of movement)
//! pushes back on the surface with the traction t = −k (n · u) n, straight along the
//! surface normal n (a "Winkler foundation"). Its work is ½ ∫ k (n · u)² dA, so with
//! u = Σ N_j u_j the stiffness between nodes i and j is the consistent matrix
//!
//!   K_ij = ∫ k N_i N_j (n ⊗ n) dA
//!
//! (the same form as the consistent stiffness of an elastic foundation: R. D. Cook,
//! D. S. Malkus, M. E. Plesha, R. J. Witt, *Concepts and Applications of Finite Element
//! Analysis*, 4th ed., the beam on an elastic foundation, k_f = ∫ Nᵀ k N dx — section
//! number to be checked; O. C. Zienkiewicz, R. L. Taylor, *The Finite Element Method*,
//! 7th ed., ch. 2, boundary terms of the weak form — to be checked). The derivation above
//! (the energy of the springs, differentiated twice) is the check that does not rely on a
//! book: K is symmetric and positive semi-definite, and K u for a uniform u = d n on a
//! flat face gives the total force k A d along n.
//!
//! 3D (Tri3 / Tri6 faces of Tet4 / Tet10): with the area vector c = ∂x/∂s × ∂x/∂t
//! (|c| ds dt = dA, c / |c| = n, see `loads`), n ⊗ n dA = (c ⊗ c) / |c| ds dt. The
//! integral uses the same Dunavant degree-4 rule as the face loads, exact for N_i N_j on
//! a flat Tri6 (degree 4); on a curved face it is a quadrature like the face loads'.
//!
//! 2D (Tri3 / Tri6 edges): the same with the edge's outward normal and the weight of the
//! 2D kind: thickness t (plane stress), 1 mm (plane strain) or 2πr (axisymmetric), as in
//! `loads2d`: K_ij = ∫ k N_i N_j (n ⊗ n) weight ds, with n ds = (dv, −du) dξ. The 3-point
//! Gauss rule is exact for N_i N_j (degree 4) times r (degree 1) on a straight edge.

use crate::SolveError;
use crate::element2d::{Kind2d, Pt2};
use crate::loads::{EdgeMap, tri_nodes, tri_rule, tri_shape};
use crate::loads2d::{Seg, edge_points};
use simplesim_core::run::Point;

/// The spring matrix of one boundary triangle (3D) or edge segment (2D).
#[derive(Debug, Clone)]
pub(crate) struct Spring {
    /// The nodes: a face triangle's corners then mid-edge nodes, or an edge's corners
    /// then mid node.
    pub nodes: Vec<usize>,
    /// Stiffness, 3 entries per node (x, y, z in 3D; u, v, n in 2D, the n row and
    /// column zero), row-major, `3 · nodes.len()` square (N/mm).
    pub k: Vec<f64>,
    /// The fixture it belongs to (index into the fixture list).
    pub owner: usize,
}

/// The springs of an elastic support of stiffness `k` (N/mm³) on the boundary triangles
/// `tris` (3D). `edges` is the Tet10 edge → mid-node map (`None` for Tet4).
pub(crate) fn face_springs(
    nodes: &[Point],
    tris: &[[usize; 3]],
    edges: Option<&EdgeMap>,
    k: f64,
    owner: usize,
) -> Result<Vec<Spring>, SolveError> {
    let nn = if edges.is_some() { 6 } else { 3 };
    let nd = 3 * nn;
    let rule = tri_rule();
    let mut out = Vec::with_capacity(tris.len());
    for tri in tris {
        let ids = tri_nodes(tri, edges)?;
        let mut km = vec![0.0; nd * nd];
        for (l, w) in &rule {
            let (n, d) = tri_shape(nn, l);
            let mut xs = [0.0; 3];
            let mut xt = [0.0; 3];
            for i in 0..nn {
                for c in 0..3 {
                    xs[c] += d[i][0] * nodes[ids[i]][c];
                    xt[c] += d[i][1] * nodes[ids[i]][c];
                }
            }
            let c = [
                xs[1] * xt[2] - xs[2] * xt[1],
                xs[2] * xt[0] - xs[0] * xt[2],
                xs[0] * xt[1] - xs[1] * xt[0],
            ];
            let len = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            if len <= 0.0 || !len.is_finite() {
                return Err(SolveError::Numerical(
                    "A face with an elastic support has a triangle with no area.".into(),
                ));
            }
            // k N_i N_j (c ⊗ c) / |c| · w
            let s = k * w / len;
            for i in 0..nn {
                for j in 0..nn {
                    let nij = s * n[i] * n[j];
                    for p in 0..3 {
                        for q in 0..3 {
                            km[(3 * i + p) * nd + 3 * j + q] += nij * c[p] * c[q];
                        }
                    }
                }
            }
        }
        out.push(Spring {
            nodes: ids,
            k: km,
            owner,
        });
    }
    Ok(out)
}

/// The springs of an elastic support of stiffness `k` (N/mm³) on the edge segments
/// `segs` of a 2D section (`local`: node positions in section coordinates).
pub(crate) fn edge_springs(
    local: &[Pt2],
    segs: &[Seg],
    kind: Kind2d,
    k: f64,
    owner: usize,
) -> Vec<Spring> {
    segs.iter()
        .map(|seg| {
            let (ids, nn, pts) = edge_points(local, seg);
            let nd = 3 * nn;
            let mut km = vec![0.0; nd * nd];
            for p in &pts {
                // n ds/dξ = (dv, −du); n ⊗ n ds = (nds ⊗ nds) / |dx| dξ.
                let nds = [p.dx[1], -p.dx[0]];
                let len = p.dx[0].hypot(p.dx[1]);
                if len <= 0.0 {
                    continue;
                }
                let s = k * p.w * kind.weight(p.x[0]) / len;
                for i in 0..nn {
                    for j in 0..nn {
                        let nij = s * p.n[i] * p.n[j];
                        for a in 0..2 {
                            for b in 0..2 {
                                km[(3 * i + a) * nd + 3 * j + b] += nij * nds[a] * nds[b];
                            }
                        }
                    }
                }
            }
            Spring {
                nodes: ids[..nn].to_vec(),
                k: km,
                owner,
            }
        })
        .collect()
}

/// The forces the springs take, K_s u: 3 entries per node (`n_dof` in all), and the
/// sum for each fixture (`n_fixtures` entries). The springs push on the part with the
/// opposite of these.
pub(crate) fn spring_forces(
    springs: &[Spring],
    u: &[f64],
    n_dof: usize,
    n_fixtures: usize,
) -> (Vec<f64>, Vec<Point>) {
    let mut fs = vec![0.0; n_dof];
    let mut per_fixture = vec![[0.0; 3]; n_fixtures];
    for s in springs {
        let nd = 3 * s.nodes.len();
        for a in 0..nd {
            let mut v = 0.0;
            for b in 0..nd {
                v += s.k[a * nd + b] * u[3 * s.nodes[b / 3] + b % 3];
            }
            fs[3 * s.nodes[a / 3] + a % 3] += v;
            if let Some(t) = per_fixture.get_mut(s.owner) {
                t[a % 3] += v;
            }
        }
    }
    (fs, per_fixture)
}

/// For the free-motion check: at every node with springs, the directions they hold, as
/// the node's 3 x 3 diagonal block of the spring matrices divided by its trace (a flat
/// face gives n ⊗ n, a unit restraint along the normal like a roller's). The blocks are
/// positive semi-definite (∫ k N_i² n ⊗ n dA).
pub(crate) fn restraint_blocks(springs: &[Spring], n_nodes: usize) -> Vec<(usize, [[f64; 3]; 3])> {
    let mut blocks: Vec<Option<[[f64; 3]; 3]>> = vec![None; n_nodes];
    for s in springs {
        let nd = 3 * s.nodes.len();
        for (i, &node) in s.nodes.iter().enumerate() {
            let Some(b) = blocks.get_mut(node) else {
                continue;
            };
            let b = b.get_or_insert([[0.0; 3]; 3]);
            for p in 0..3 {
                for q in 0..3 {
                    b[p][q] += s.k[(3 * i + p) * nd + 3 * i + q];
                }
            }
        }
    }
    blocks
        .into_iter()
        .enumerate()
        .filter_map(|(node, b)| {
            let b = b?;
            let tr = b[0][0] + b[1][1] + b[2][2];
            (tr > 0.0 && tr.is_finite()).then(|| (node, b.map(|row| row.map(|v| v / tr))))
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A flat Tri3 and Tri6 face in the plane z = 0 (area 2): a uniform movement d along
    /// the normal gives the total spring force k A d along it, and nothing sideways; a
    /// movement in the plane gives no force. The matrix is symmetric.
    #[test]
    fn uniform_push_on_a_flat_face() {
        let mut nodes = vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        let tri = [0usize, 1, 2];
        let (k, area, d) = (3.0, 2.0, 0.5);
        for quadratic in [false, true] {
            let mut map = EdgeMap::new();
            if quadratic {
                nodes.truncate(3);
                for (a, b) in [(0usize, 1usize), (1, 2), (0, 2)] {
                    let p = std::array::from_fn(|c| 0.5 * (nodes[a][c] + nodes[b][c]));
                    nodes.push(p);
                    map.insert((a, b), nodes.len() - 1);
                }
            }
            let edges = quadratic.then_some(&map);
            let s = face_springs(&nodes, &[tri], edges, k, 0).unwrap();
            let nd = 3 * s[0].nodes.len();
            for a in 0..nd {
                for b in 0..nd {
                    assert!((s[0].k[a * nd + b] - s[0].k[b * nd + a]).abs() < 1e-12);
                }
            }
            let n_dof = 3 * nodes.len();
            let mut u = vec![0.0; n_dof];
            for i in 0..nodes.len() {
                u[3 * i + 2] = d;
            }
            let (fs, per) = spring_forces(&s, &u, n_dof, 1);
            assert!((per[0][2] - k * area * d).abs() < 1e-12, "{per:?}");
            assert!(per[0][0].abs() < 1e-12 && per[0][1].abs() < 1e-12);
            assert!(fs.iter().step_by(3).all(|v| v.abs() < 1e-12));
            let mut slide = vec![0.0; n_dof];
            for i in 0..nodes.len() {
                slide[3 * i] = 1.0;
                slide[3 * i + 1] = -2.0;
            }
            let (fs, _) = spring_forces(&s, &slide, n_dof, 1);
            assert!(fs.iter().all(|v| v.abs() < 1e-12));
            // The restraint at every node is n ⊗ n.
            for (_, b) in restraint_blocks(&s, nodes.len()) {
                assert!((b[2][2] - 1.0).abs() < 1e-12);
                assert!(b[0][0].abs() < 1e-12 && b[1][1].abs() < 1e-12);
            }
        }
    }

    /// A movement that varies over the face, u_z = x on the triangle (0,0), (2,0),
    /// (0,2) (area A = 2), k = 3: the consistent matrix gives f_i = k ∫ N_i u dA. For
    /// Tri3 that is k A/12 [2 1 1; 1 2 1; 1 1 2] u = (1, 2, 1) for nodal u = (0, 2, 0)
    /// (∫ L_i L_j dA = A/12 (1 + δ_ij), the standard area-coordinate integral), where
    /// lumping (k A / 3 per node) would give (0, 4, 0). For Tri3 and Tri6 alike the
    /// total is k ∫ x dA = k A x̄ = 4 and the first moment Σ f_i x_i = k ∫ x² dA =
    /// k (A/6)(x₁² + x₂² + x₃² + x₁x₂ + x₂x₃ + x₃x₁) = 4 (lumping: 8).
    #[test]
    fn a_varying_push_uses_the_consistent_matrix() {
        let mut nodes = vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        let k = 3.0;
        for quadratic in [false, true] {
            let mut map = EdgeMap::new();
            nodes.truncate(3);
            if quadratic {
                for (a, b) in [(0usize, 1usize), (1, 2), (0, 2)] {
                    let p = std::array::from_fn(|c| 0.5 * (nodes[a][c] + nodes[b][c]));
                    nodes.push(p);
                    map.insert((a, b), nodes.len() - 1);
                }
            }
            let s = face_springs(&nodes, &[[0, 1, 2]], quadratic.then_some(&map), k, 0).unwrap();
            let n_dof = 3 * nodes.len();
            let mut u = vec![0.0; n_dof];
            for (i, p) in nodes.iter().enumerate() {
                u[3 * i + 2] = p[0];
            }
            let (fs, _) = spring_forces(&s, &u, n_dof, 1);
            let fz: Vec<f64> = (0..nodes.len()).map(|i| fs[3 * i + 2]).collect();
            if !quadratic {
                for (got, want) in fz.iter().zip([1.0, 2.0, 1.0]) {
                    assert!((got - want).abs() < 1e-12, "{fz:?}");
                }
            }
            let total: f64 = fz.iter().sum();
            let first: f64 = fz.iter().zip(&nodes).map(|(f, p)| f * p[0]).sum();
            assert!((total - 4.0).abs() < 1e-12, "{total}");
            assert!((first - 4.0).abs() < 1e-12, "{first}");
        }
    }

    /// A straight 2D edge from (3, 0) to (3, 4) (normal along u): a uniform movement d
    /// along u gives k · d · ∫ weight ds: plane stress t · 4, plane strain 4,
    /// axisymmetric 2π · 3 · 4 (all points at r = 3).
    #[test]
    fn uniform_push_on_an_edge() {
        let (k, d, t) = (2.0, 0.25, 5.0);
        for quadratic in [false, true] {
            let mut local = vec![[3.0, 0.0], [3.0, 4.0]];
            let seg = if quadratic {
                local.push([3.0, 2.0]);
                Seg {
                    a: 1,
                    b: 0,
                    mid: Some(2),
                }
            } else {
                Seg {
                    a: 1,
                    b: 0,
                    mid: None,
                }
            };
            for (kind, area) in [
                (Kind2d::PlaneStress(t), t * 4.0),
                (Kind2d::PlaneStrain, 4.0),
                (Kind2d::Axisymmetric, 2.0 * std::f64::consts::PI * 3.0 * 4.0),
            ] {
                let s = edge_springs(&local, &[seg], kind, k, 0);
                let n_dof = 3 * local.len();
                let mut u = vec![0.0; n_dof];
                for i in 0..local.len() {
                    u[3 * i] = d;
                    u[3 * i + 1] = 7.0; // along the edge: no force
                }
                let (_, per) = spring_forces(&s, &u, n_dof, 1);
                assert!(
                    (per[0][0] - k * area * d).abs() < 1e-10 * k * area * d,
                    "{per:?}"
                );
                assert!(per[0][1].abs() < 1e-12 && per[0][2] == 0.0);
            }
        }
    }
}
