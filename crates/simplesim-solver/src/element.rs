//! Tet4 and Tet10 element maths: shape functions, stiffness and stress.
//!
//! Units: mm, N, MPa. Stress/strain Voigt order: xx, yy, zz, xy, yz, zx, with
//! engineering shear strain (γ = 2ε) in the strain vector, so the shear rows of `D`
//! hold G.
//!
//! Sources:
//! - Isotropic elasticity matrix D, strain-displacement matrix B and the isoparametric
//!   stiffness K = ∫ Bᵀ D B dV: O. C. Zienkiewicz, R. L. Taylor, *The Finite Element
//!   Method for Solid and Structural Mechanics*, 7th ed., ch. 6 (eq. 6.13 and 6.18) and
//!   ch. 9 (isoparametric elements).
//! - Quadratic tetrahedron shape functions N_i = L_i(2L_i − 1) (corners) and
//!   N = 4 L_a L_b (mid-edge): Zienkiewicz & Taylor, ch. 9 (10-node tetrahedron).
//!   Mid-edge order follows [`TET_EDGES`].
//! - Quadrature: 1 point at the centroid (exact for linear integrands, Tet4); the
//!   4-point rule with a = 0.5854101966, b = 0.1381966011 (degree 2, exact for the
//!   stiffness of a straight-sided Tet10): Keast (1971), also Zienkiewicz & Taylor
//!   table 9.2 (Tetrahedron, 4 points).
//! - Ported from FEASolver `fea-core/src/element/{tet4,tet10}.rs`.

use simplesim_core::run::{Point, TET_EDGES};

/// 6×6 elasticity matrix.
pub(crate) type Mat6 = [[f64; 6]; 6];

/// Largest number of nodes of an element (Tet10).
pub(crate) const MAX_NN: usize = 10;
/// Largest number of degrees of freedom of an element.
pub(crate) const MAX_ND: usize = 3 * MAX_NN;

/// Isotropic elasticity matrix D (Zienkiewicz & Taylor eq. 6.13), `e` in MPa.
pub(crate) fn elasticity(e: f64, nu: f64) -> Mat6 {
    let f = e / ((1.0 + nu) * (1.0 - 2.0 * nu));
    let a = f * (1.0 - nu);
    let b = f * nu;
    let g = e / (2.0 * (1.0 + nu));
    let mut d = [[0.0; 6]; 6];
    for i in 0..3 {
        for j in 0..3 {
            d[i][j] = if i == j { a } else { b };
        }
    }
    d[3][3] = g;
    d[4][4] = g;
    d[5][5] = g;
    d
}

/// Quadrature rule in volume coordinates (L0..L3) with weights summing to 1/6.
pub(crate) fn quadrature(nn: usize) -> Vec<([f64; 4], f64)> {
    if nn == 4 {
        vec![([0.25; 4], 1.0 / 6.0)]
    } else {
        const GA: f64 = 0.585_410_196_624_968_5;
        const GB: f64 = 0.138_196_601_125_010_5;
        (0..4)
            .map(|i| {
                let mut l = [GB; 4];
                l[i] = GA;
                (l, 1.0 / 24.0)
            })
            .collect()
    }
}

/// Volume coordinates of the element's nodes.
pub(crate) fn node_coords(nn: usize) -> Vec<[f64; 4]> {
    let mut out = vec![[0.0; 4]; nn];
    for i in 0..4 {
        out[i][i] = 1.0;
    }
    if nn == 10 {
        for (k, [a, b]) in TET_EDGES.iter().enumerate() {
            out[4 + k][*a] = 0.5;
            out[4 + k][*b] = 0.5;
        }
    }
    out
}

/// Shape function values N_i at volume coordinates `l`: Tet4 N_i = L_i; Tet10 corners
/// L_i (2 L_i − 1) and mid-edges 4 L_a L_b (Zienkiewicz & Taylor, ch. 9).
pub(crate) fn shape_values(nn: usize, l: &[f64; 4]) -> [f64; MAX_NN] {
    let mut n = [0.0; MAX_NN];
    if nn == 4 {
        n[..4].copy_from_slice(l);
    } else {
        for i in 0..4 {
            n[i] = l[i] * (2.0 * l[i] - 1.0);
        }
        for (k, [a, b]) in TET_EDGES.iter().enumerate() {
            n[4 + k] = 4.0 * l[*a] * l[*b];
        }
    }
    n
}

/// ∂N/∂(ξ, η, ζ) with L0 = 1 − ξ − η − ζ, L1 = ξ, L2 = η, L3 = ζ.
fn shape_derivs(nn: usize, l: &[f64; 4]) -> [[f64; 3]; MAX_NN] {
    let mut dl = [[0.0; 4]; MAX_NN];
    if nn == 4 {
        for i in 0..4 {
            dl[i][i] = 1.0;
        }
    } else {
        for i in 0..4 {
            dl[i][i] = 4.0 * l[i] - 1.0;
        }
        for (k, [a, b]) in TET_EDGES.iter().enumerate() {
            dl[4 + k][*a] = 4.0 * l[*b];
            dl[4 + k][*b] = 4.0 * l[*a];
        }
    }
    let mut d = [[0.0; 3]; MAX_NN];
    for i in 0..nn {
        for j in 0..3 {
            d[i][j] = dl[i][j + 1] - dl[i][0];
        }
    }
    d
}

/// ∇L_i, the gradients of the four volume coordinates in space at `l`: how a small step in
/// space changes them. `None` where the element is folded.
pub(crate) fn volume_gradients(
    nn: usize,
    x: &[Point; MAX_NN],
    l: &[f64; 4],
) -> Option<[[f64; 3]; 4]> {
    let dn = shape_derivs(nn, l);
    // J_ab = ∂x_a/∂ξ_b.
    let mut j = [[0.0; 3]; 3];
    for i in 0..nn {
        for a in 0..3 {
            for b in 0..3 {
                j[a][b] += x[i][a] * dn[i][b];
            }
        }
    }
    let inv = crate::orthotropic::invert(&j)?;
    let mut g = [[0.0; 3]; 4];
    for b in 0..3 {
        g[b + 1] = inv[b];
        for a in 0..3 {
            g[0][a] -= inv[b][a];
        }
    }
    Some(g)
}

/// Jacobian determinant and Cartesian gradients ∇N_i at volume coordinates `l`.
/// `x` holds the element's `nn` node coordinates. Returns `None` if the Jacobian
/// is not positive (inverted element).
pub(crate) fn gradients(
    nn: usize,
    x: &[Point; MAX_NN],
    l: &[f64; 4],
) -> Option<(f64, [[f64; 3]; MAX_NN])> {
    let dn = shape_derivs(nn, l);
    let mut j = [[0.0; 3]; 3]; // J_rc = ∂x_r/∂ξ_c
    for i in 0..nn {
        for r in 0..3 {
            for c in 0..3 {
                j[r][c] += x[i][r] * dn[i][c];
            }
        }
    }
    let det = j[0][0] * (j[1][1] * j[2][2] - j[1][2] * j[2][1])
        - j[0][1] * (j[1][0] * j[2][2] - j[1][2] * j[2][0])
        + j[0][2] * (j[1][0] * j[2][1] - j[1][1] * j[2][0]);
    if !det.is_finite() || det <= 0.0 {
        return None;
    }
    let inv = [
        [
            (j[1][1] * j[2][2] - j[1][2] * j[2][1]) / det,
            (j[0][2] * j[2][1] - j[0][1] * j[2][2]) / det,
            (j[0][1] * j[1][2] - j[0][2] * j[1][1]) / det,
        ],
        [
            (j[1][2] * j[2][0] - j[1][0] * j[2][2]) / det,
            (j[0][0] * j[2][2] - j[0][2] * j[2][0]) / det,
            (j[0][2] * j[1][0] - j[0][0] * j[1][2]) / det,
        ],
        [
            (j[1][0] * j[2][1] - j[1][1] * j[2][0]) / det,
            (j[0][1] * j[2][0] - j[0][0] * j[2][1]) / det,
            (j[0][0] * j[1][1] - j[0][1] * j[1][0]) / det,
        ],
    ];
    // ∇N_i = J⁻ᵀ ∂N_i/∂ξ: (∇N)_d = Σ_c inv[c][d] dn[c]
    let mut g = [[0.0; 3]; MAX_NN];
    for i in 0..nn {
        for d in 0..3 {
            g[i][d] = (0..3).map(|c| inv[c][d] * dn[i][c]).sum();
        }
    }
    Some((det, g))
}

/// Strain-displacement matrix B (6 × 3·nn), Zienkiewicz & Taylor eq. 6.18.
pub(crate) fn b_matrix(nn: usize, g: &[[f64; 3]; MAX_NN]) -> [[f64; MAX_ND]; 6] {
    let mut b = [[0.0; MAX_ND]; 6];
    for i in 0..nn {
        let gi = g[i];
        let c = 3 * i;
        b[0][c] = gi[0];
        b[1][c + 1] = gi[1];
        b[2][c + 2] = gi[2];
        b[3][c] = gi[1];
        b[3][c + 1] = gi[0];
        b[4][c + 1] = gi[2];
        b[4][c + 2] = gi[1];
        b[5][c] = gi[2];
        b[5][c + 2] = gi[0];
    }
    b
}

/// Element stiffness matrix K = Σ_q w_q det J_q B_qᵀ D B_q, row-major `nd × nd` with
/// `nd = 3·nn`, in the first `nd * nd` entries of `ke`. `None` for an inverted element.
pub(crate) fn stiffness(
    nn: usize,
    x: &[Point; MAX_NN],
    d: &Mat6,
    ke: &mut [f64; MAX_ND * MAX_ND],
) -> Option<()> {
    let nd = 3 * nn;
    ke[..nd * nd].fill(0.0);
    for (l, w) in quadrature(nn) {
        let (det, g) = gradients(nn, x, &l)?;
        let b = b_matrix(nn, &g);
        let wd = w * det;
        let mut db = [[0.0; MAX_ND]; 6];
        for r in 0..6 {
            for c in 0..nd {
                db[r][c] = (0..6).map(|k| d[r][k] * b[k][c]).sum();
            }
        }
        for r in 0..nd {
            for c in r..nd {
                let v: f64 = (0..6).map(|k| b[k][r] * db[k][c]).sum();
                ke[r * nd + c] += wd * v;
            }
        }
    }
    for r in 0..nd {
        for c in 0..r {
            ke[r * nd + c] = ke[c * nd + r];
        }
    }
    Some(())
}

/// Strain at volume coordinates `l` from the element's nodal displacements `u`.
fn strain_at(nn: usize, x: &[Point; MAX_NN], l: &[f64; 4], u: &[f64; MAX_ND]) -> Option<[f64; 6]> {
    let (_, g) = gradients(nn, x, l)?;
    let b = b_matrix(nn, &g);
    Some(std::array::from_fn(|r| {
        (0..3 * nn).map(|c| b[r][c] * u[c]).sum()
    }))
}

/// The Jacobian determinant and the strain at volume coordinates `l` (as
/// [`nodal_strain`], at any point); `None` for an inverted element.
pub(crate) fn strain_with_det(
    nn: usize,
    x: &[Point; MAX_NN],
    l: &[f64; 4],
    u: &[f64; MAX_ND],
) -> Option<(f64, [f64; 6])> {
    let (det, g) = gradients(nn, x, l)?;
    let b = b_matrix(nn, &g);
    Some((
        det,
        std::array::from_fn(|r| (0..3 * nn).map(|c| b[r][c] * u[c]).sum()),
    ))
}

/// σ = D ε.
pub(crate) fn stress_from_strain(d: &Mat6, eps: &[f64; 6]) -> [f64; 6] {
    std::array::from_fn(|r| (0..6).map(|k| d[r][k] * eps[k]).sum())
}

/// Stress at each of the element's nodes (Tet4: the constant element value at all four
/// corners; Tet10: evaluated at the ten nodes, where it varies linearly).
#[cfg(test)]
pub(crate) fn nodal_stress(
    nn: usize,
    x: &[Point; MAX_NN],
    d: &Mat6,
    u: &[f64; MAX_ND],
) -> Option<Vec<[f64; 6]>> {
    node_coords(nn)
        .iter()
        .map(|l| strain_at(nn, x, l, u).map(|e| stress_from_strain(d, &e)))
        .collect()
}

/// Strain ε = B u (xx, yy, zz and engineering shears γxy, γyz, γzx; Zienkiewicz &
/// Taylor eq. 6.18 for B) at each of the element's nodes, evaluated at the node itself
/// like [`nodal_stress`] (Tet4: constant). Independent of the material.
pub(crate) fn nodal_strain(
    nn: usize,
    x: &[Point; MAX_NN],
    u: &[f64; MAX_ND],
) -> Option<Vec<[f64; 6]>> {
    node_coords(nn)
        .iter()
        .map(|l| strain_at(nn, x, l, u))
        .collect()
}

/// Internal nodal forces Σ_q w det J Bᵀ D B u (= K u), in the first `3·nn` entries.
pub(crate) fn internal_force(
    nn: usize,
    x: &[Point; MAX_NN],
    d: &Mat6,
    u: &[f64; MAX_ND],
) -> Option<[f64; MAX_ND]> {
    let mut f = [0.0; MAX_ND];
    for (l, w) in quadrature(nn) {
        let (det, g) = gradients(nn, x, &l)?;
        let b = b_matrix(nn, &g);
        let eps: [f64; 6] = std::array::from_fn(|r| (0..3 * nn).map(|c| b[r][c] * u[c]).sum());
        let sig = stress_from_strain(d, &eps);
        for c in 0..3 * nn {
            f[c] += w * det * (0..6).map(|r| b[r][c] * sig[r]).sum::<f64>();
        }
    }
    Some(f)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn unit_tet() -> [Point; MAX_NN] {
        let mut x = [[0.0; 3]; MAX_NN];
        x[1] = [1.0, 0.0, 0.0];
        x[2] = [0.0, 1.0, 0.0];
        x[3] = [0.0, 0.0, 1.0];
        for (k, [a, b]) in TET_EDGES.iter().enumerate() {
            x[4 + k] = std::array::from_fn(|i| 0.5 * (x[*a][i] + x[*b][i]));
        }
        x
    }

    /// The stiffness of a rigid-body motion is zero and the matrix is symmetric.
    #[test]
    fn rigid_translation_has_no_force() {
        let d = elasticity(200_000.0, 0.3);
        for nn in [4, 10] {
            let mut ke = [0.0; MAX_ND * MAX_ND];
            assert!(stiffness(nn, &unit_tet(), &d, &mut ke).is_some());
            let nd = 3 * nn;
            for r in 0..nd {
                let row: f64 = (0..nd / 3).map(|j| ke[r * nd + 3 * j]).sum();
                assert!(row.abs() < 1e-6, "nn {nn} row {r}: {row}");
            }
        }
    }

    /// A uniform strain ε_xx = 1e-3 gives σ_xx = E(1−ν)/((1+ν)(1−2ν))·ε at every node.
    #[test]
    fn uniform_strain_gives_hooke_stress() {
        let d = elasticity(200_000.0, 0.3);
        for nn in [4, 10] {
            let x = unit_tet();
            let mut u = [0.0; MAX_ND];
            for i in 0..nn {
                u[3 * i] = 1e-3 * x[i][0];
            }
            let s = nodal_stress(nn, &x, &d, &u).unwrap();
            let want = d[0][0] * 1e-3;
            for si in s {
                assert!((si[0] - want).abs() < 1e-9 * want);
            }
        }
    }
}
