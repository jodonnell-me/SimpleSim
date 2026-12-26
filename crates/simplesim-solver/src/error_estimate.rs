//! The Zienkiewicz–Zhu (ZZ) error estimate: the element integrals behind
//! [`simplesim_core::error_estimate::ErrorEstimate`].
//!
//! **A guide only: nothing here changes a result.** It reads the solved displacements and
//! the nodal stresses and works out, for each element K,
//! ‖e‖²_K = ∫_K (σ* − σ_h)ᵀ D⁻¹ (σ* − σ_h) dV and ∫_K σ_hᵀ D⁻¹ σ_h dV, where σ_h = D B u is
//! the element's own stress and σ* = Σ N_i σ*_i the nodal stress interpolated with the
//! element's shape functions (O. C. Zienkiewicz, J. Z. Zhu, Int. J. Numer. Meth. Eng. 24
//! (1987) 337–357; see `simplesim_core::error_estimate` for the formulas of the
//! percentages and the choice of recovery). σ*_i is the solver's averaged nodal stress
//! for Tet4 and Tri3, and the superconvergent patch recovery of `patch_recovery` for
//! Tet10 and Tri6.
//!
//! Integration:
//! - Straight-sided Tet4 and Tet10 (every Tet4; a Tet10 whose mid-edge nodes sit at the
//!   middle of their edges): σ_h is constant (Tet4) or linear (Tet10) and σ* linear or
//!   quadratic, so σ* − σ_h lies in the element's own shape-function space and equals
//!   Σ N_k e_k with e_k its value at node k. Then ∫ eᵀ C e dV = det J Σ_kl M_kl e_kᵀ C e_l
//!   with M_kl = ∫ N_k N_l over the reference tetrahedron, worked out once by the rule
//!   below (exact: the integrand is of degree 4 at most). Exact, and about as cheap as the
//!   stress recovery.
//! - Curved Tet10: a 36-point collapsed (conical) product Gauss rule, exact for
//!   polynomials of degree 4 on a straight tetrahedron: the Duffy map x = a,
//!   y = b(1 − a), z = c(1 − a)(1 − b) of the unit cube, Jacobian (1 − a)²(1 − b), with
//!   4 × 3 × 3 Gauss–Legendre points in (a, b, c) (A. H. Stroud, *Approximate Calculation
//!   of Multiple Integrals*, 1971, conical product formulas — section to be checked;
//!   Gauss–Legendre points and weights in closed form, e.g. Abramowitz & Stegun table
//!   25.4 — to be checked). A test checks the rule on every monomial up to degree 4
//!   against ∫ L0^a L1^b L2^c L3^d dV = 6V a! b! c! d! / (a + b + c + d + 3)!.
//! - Triangles (2D): the Dunavant degree-4, 6-point rule of `element2d` (exact for the
//!   plane Tri3 and straight Tri6 integrands; a close approximation with the
//!   axisymmetric r and 1/r and on curved Tri6).
//!
//! Energy in 2D uses only the components that carry strain energy: (uu, vv, uv) in plane
//! stress (σ_nn = 0) and plane strain (ε_nn = 0), all four (with the hoop component) in
//! axisymmetric studies; D⁻¹ is the inverse of that block of D. Volumes are t dA, 1 mm ×
//! dA or 2πr dA as in the stiffness.

use crate::element::{self, MAX_ND, MAX_NN, Mat6};
use crate::element2d::{self, Kind2d, MAX_ND2, MAX_NN2, Mat4, Pt2, TriPoint};
use crate::solve::{SolveError, SolveInput, SolvedFields};
use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::run::{PlaneFrame, Point, TET_EDGES};

/// The ZZ error estimate of a solved study: `input` as given to [`crate::solve`] and
/// `fields` what it returned. Changes nothing; the solve's results stay exactly as they
/// are. Fails only when the fields do not belong to the mesh or an element cannot be
/// computed (which the solve would already have refused).
pub fn error_estimate(
    input: &SolveInput,
    fields: &SolvedFields,
) -> Result<ErrorEstimate, SolveError> {
    let i = integrate(input, fields, None)?;
    Ok(ErrorEstimate::from_energies(i.error, i.energy, i.volume))
}

/// For checking the estimate against a problem with a known answer: the squared energy
/// norm of the true error, Σ_K ∫_K (σ_exact − σ_h)ᵀ D⁻¹ (σ_exact − σ_h) dV (N·mm), with
/// `exact` giving the exact stress (world axes, xx, yy, zz, xy, yz, zx; MPa) at a world
/// point. The effectivity index of the estimate is
/// √(Σ element_error_energy) / √(this). Integrated with a finer rule than the estimate
/// (2D: each triangle cut into four; 3D: the 36-point rule on every element), since the
/// exact field is not a polynomial.
pub fn energy_error_against(
    input: &SolveInput,
    fields: &SolvedFields,
    exact: &dyn Fn(Point) -> [f64; 6],
) -> Result<f64, SolveError> {
    let i = integrate(input, fields, Some(exact))?;
    Ok(i.error.iter().sum())
}

type Exact<'a> = Option<&'a dyn Fn(Point) -> [f64; 6]>;

/// Per-element integrals, in element order.
struct Integrals {
    /// ∫ (σ_ref − σ_h)ᵀ D⁻¹ (σ_ref − σ_h) dV (N·mm).
    error: Vec<f64>,
    /// ∫ σ_hᵀ D⁻¹ σ_h dV (N·mm).
    energy: Vec<f64>,
    /// ∫ dV with the same volume measure (mm³; 2D: t·A, 1 mm·A or 2πr·A).
    volume: Vec<f64>,
}

/// Per-element (error, energy) integrals; with `exact`, the error is against it.
fn integrate(
    input: &SolveInput,
    fields: &SolvedFields,
    exact: Exact,
) -> Result<Integrals, SolveError> {
    let mesh = input.mesh;
    let n = mesh.nodes.len();
    if fields.displacement.len() != n || fields.stress.len() != n {
        return Err(SolveError::Numerical(
            "The results do not belong to this mesh.".into(),
        ));
    }
    match &mesh.plane {
        Some(frame) => integrate_2d(input, fields, frame, exact),
        None => integrate_3d(input, fields, exact),
    }
}

// ---------------------------------------------------------------------------------------
// Quadrature

/// Gauss–Legendre points and weights on [0, 1] (closed forms, Abramowitz & Stegun table
/// 25.4 — to be checked): 3 points ±√(3/5), 0 with weights 5/9, 8/9; 4 points
/// ±√(3/7 ∓ (2/7)√(6/5)) with weights (18 ± √30)/36; mapped from [−1, 1].
fn gauss_legendre_01(n: usize) -> Vec<(f64, f64)> {
    let pairs: Vec<(f64, f64)> = if n == 3 {
        let x = (3.0_f64 / 5.0).sqrt();
        vec![(-x, 5.0 / 9.0), (0.0, 8.0 / 9.0), (x, 5.0 / 9.0)]
    } else {
        let r = (6.0_f64 / 5.0).sqrt();
        let inner = (3.0 / 7.0 - 2.0 / 7.0 * r).sqrt();
        let outer = (3.0 / 7.0 + 2.0 / 7.0 * r).sqrt();
        let wi = (18.0 + 30.0_f64.sqrt()) / 36.0;
        let wo = (18.0 - 30.0_f64.sqrt()) / 36.0;
        vec![(-outer, wo), (-inner, wi), (inner, wi), (outer, wo)]
    };
    pairs
        .into_iter()
        .map(|(x, w)| (0.5 * (1.0 + x), 0.5 * w))
        .collect()
}

/// The 36-point collapsed product rule on the reference tetrahedron, in volume
/// coordinates (L0..L3) with weights summing to 1/6; exact to degree 4 (module notes).
pub(crate) fn tet_rule_36() -> Vec<([f64; 4], f64)> {
    let ga = gauss_legendre_01(4);
    let gb = gauss_legendre_01(3);
    let mut out = Vec::with_capacity(36);
    for &(a, wa) in &ga {
        for &(b, wb) in &gb {
            for &(c, wc) in &gb {
                let x = a;
                let y = b * (1.0 - a);
                let z = c * (1.0 - a) * (1.0 - b);
                let w = wa * wb * wc * (1.0 - a) * (1.0 - a) * (1.0 - b);
                out.push(([1.0 - x - y - z, x, y, z], w));
            }
        }
    }
    out
}

/// M_kl = ∫ N_k N_l over the reference tetrahedron (volume 1/6) for `nn` nodes.
fn reference_mass(nn: usize, rule: &[([f64; 4], f64)]) -> [[f64; MAX_NN]; MAX_NN] {
    let mut m = [[0.0; MAX_NN]; MAX_NN];
    for (l, w) in rule {
        let n = element::shape_values(nn, l);
        for k in 0..nn {
            for j in 0..nn {
                m[k][j] += w * n[k] * n[j];
            }
        }
    }
    m
}

/// The four sub-triangles of the reference triangle (corners in area coordinates).
const SUB_TRIANGLES: [[[f64; 3]; 3]; 4] = [
    [[1.0, 0.0, 0.0], [0.5, 0.5, 0.0], [0.5, 0.0, 0.5]],
    [[0.0, 1.0, 0.0], [0.0, 0.5, 0.5], [0.5, 0.5, 0.0]],
    [[0.0, 0.0, 1.0], [0.5, 0.0, 0.5], [0.0, 0.5, 0.5]],
    [[0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5]],
];

/// The degree-4 triangle rule, or (`fine`) the same rule on each of four sub-triangles.
fn tri_rule(fine: bool) -> Vec<TriPoint> {
    let base = element2d::tri_rule_degree4();
    if !fine {
        return base.to_vec();
    }
    let mut out = Vec::with_capacity(4 * base.len());
    for sub in &SUB_TRIANGLES {
        for (l, w) in base {
            let p: [f64; 3] =
                std::array::from_fn(|i| (0..3).map(|k| l[k] * sub[k][i]).sum::<f64>());
            out.push((p, w / 4.0));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Small linear algebra

fn quad_form<const N: usize>(c: &[[f64; N]; N], a: &[f64; N], b: &[f64; N]) -> f64 {
    let mut s = 0.0;
    for i in 0..N {
        let mut row = 0.0;
        for j in 0..N {
            row += c[i][j] * b[j];
        }
        s += a[i] * row;
    }
    s
}

fn not_invertible() -> SolveError {
    SolveError::Numerical(
        "The material's stiffness cannot be inverted, so the error estimate cannot be worked out."
            .into(),
    )
}

// ---------------------------------------------------------------------------------------
// Recovery for quadratic elements

/// Monomials of degree ≤ 2 in `dim` (2 or 3) coordinates at `x`: 1, x, y, x², xy, y²
/// (6 terms) or 1, x, y, z, x², y², z², xy, yz, zx (10 terms). Returns the count.
pub(crate) fn quadratic_basis(dim: usize, x: [f64; 3]) -> ([f64; 10], usize) {
    let mut p = [0.0; 10];
    if dim == 2 {
        p[..6].copy_from_slice(&[1.0, x[0], x[1], x[0] * x[0], x[0] * x[1], x[1] * x[1]]);
        (p, 6)
    } else {
        p = [
            1.0,
            x[0],
            x[1],
            x[2],
            x[0] * x[0],
            x[1] * x[1],
            x[2] * x[2],
            x[0] * x[1],
            x[1] * x[2],
            x[2] * x[0],
        ];
        (p, 10)
    }
}

/// Solves the `n × n` system `a x = b` (each of `C` right-hand sides) by Gaussian
/// elimination with partial pivoting; `None` when a pivot is not above 1e-10 × the
/// largest diagonal entry (the patch's points do not fix a quadratic).
pub(crate) fn solve_small<const C: usize>(
    n: usize,
    mut a: [[f64; 10]; 10],
    mut b: [[f64; C]; 10],
) -> Option<[[f64; C]; 10]> {
    let scale = (0..n).map(|i| a[i][i].abs()).fold(0.0_f64, f64::max);
    if !(scale > 0.0 && scale.is_finite()) {
        return None;
    }
    for col in 0..n {
        let piv = (col..n).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
        let pivot = a[piv][col].abs();
        if pivot.is_nan() || pivot <= 1e-10 * scale {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in col + 1..n {
            let f = a[r][col] / a[col][col];
            if f != 0.0 {
                for k in col..n {
                    a[r][k] -= f * a[col][k];
                }
                for k in 0..C {
                    b[r][k] -= f * b[col][k];
                }
            }
        }
    }
    let mut x = [[0.0; C]; 10];
    for r in (0..n).rev() {
        for k in 0..C {
            let mut v = b[r][k];
            for j in r + 1..n {
                v -= a[r][j] * x[j][k];
            }
            x[r][k] = v / a[r][r];
        }
    }
    Some(x)
}

/// The recovered nodal stress of a quadratic mesh by superconvergent patch recovery
/// (O. C. Zienkiewicz, J. Z. Zhu, "The superconvergent patch recovery and a posteriori
/// error estimates. Part 1: The recovery technique", Int. J. Numer. Meth. Eng. 33 (1992)
/// 1331–1364): round each corner node, a complete quadratic is fitted by least squares
/// to the element stresses at the elements' sampling points (the interior Gauss points of
/// the stiffness rule), in coordinates centred on the node and scaled by the patch size.
/// Every node of the patch's elements (mid-edge and boundary nodes too) takes the value
/// of that quadratic at its position; a node in several patches takes their weighted mean
/// (the "conjoint" use of the patch polynomials, N. Blacker, T. Belytschko, Int. J.
/// Numer. Meth. Eng. 37 (1994) 517–536 — to be checked). A patch with fewer than twice as
/// many points as terms (a corner of the part) is not fitted; a node no patch reaches
/// keeps its `fallback` (the averaged nodal stress).
///
/// The weight of a patch at a node is 1/ℓ with ℓ = pᵀ (PᵀP)⁻¹ p, p the monomials at the
/// node and P those of the sampling points: ℓ is the variance of the fitted value there
/// for unit scatter in the samples, so the mean is the inverse-variance one (least-squares
/// prediction variance and minimum-variance weighting: e.g. N. R. Draper, H. Smith,
/// *Applied Regression Analysis*, 3rd ed. — section to be checked). A patch with few,
/// one-sided points that has to extrapolate far to a node counts little there. With a
/// plain mean, single badly placed patches on the surface of a Gmsh mesh raised the whole
/// estimate (issue #329; numbers in docs/BENCHMARKS.md, section 10). Every patch that
/// holds a quadratic exactly gives the same value, so exact cases stay exact.
///
/// `conn` holds `nn` nodes per element with the `corners` corner nodes first;
/// `samples` holds `q` (position, stress) pairs per element; positions are in `dim`
/// coordinates (2D: (u, v, 0)).
#[allow(clippy::too_many_arguments)]
fn patch_recovery<const C: usize>(
    dim: usize,
    nodes: &[[f64; 3]],
    conn: &[usize],
    nn: usize,
    corners: usize,
    samples: &[([f64; 3], [f64; C])],
    q: usize,
    fallback: &[[f64; C]],
) -> Vec<[f64; C]> {
    let n_nodes = nodes.len();
    let n_elems = conn.len() / nn;
    // Corner node -> elements (compressed rows).
    let mut start = vec![0usize; n_nodes + 1];
    for e in 0..n_elems {
        for &v in &conn[e * nn..e * nn + corners] {
            start[v + 1] += 1;
        }
    }
    for i in 0..n_nodes {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut list = vec![0usize; start[n_nodes]];
    for e in 0..n_elems {
        for &v in &conn[e * nn..e * nn + corners] {
            list[fill[v]] = e;
            fill[v] += 1;
        }
    }
    let mut sum = vec![[0.0; C]; n_nodes];
    let mut weight = vec![0.0_f64; n_nodes];
    // The right-hand sides that give the inverse of the normal matrix.
    let identity: [[f64; 10]; 10] =
        std::array::from_fn(|i| std::array::from_fn(|j| if i == j { 1.0 } else { 0.0 }));
    let mut touched: Vec<usize> = Vec::new();
    for v in 0..n_nodes {
        let elems = &list[start[v]..start[v + 1]];
        let terms = if dim == 2 { 6 } else { 10 };
        if elems.len() * q < 2 * terms {
            continue;
        }
        let centre = nodes[v];
        let mut h: f64 = 0.0;
        for &e in elems {
            for (x, _) in &samples[e * q..(e + 1) * q] {
                let d2: f64 = (0..dim).map(|i| (x[i] - centre[i]).powi(2)).sum();
                h = h.max(d2.sqrt());
            }
        }
        if !(h > 0.0 && h.is_finite()) {
            continue;
        }
        let local = |x: [f64; 3]| -> [f64; 3] {
            std::array::from_fn(|i| if i < dim { (x[i] - centre[i]) / h } else { 0.0 })
        };
        let mut a = [[0.0; 10]; 10];
        let mut b = [[0.0; C]; 10];
        for &e in elems {
            for (x, sig) in &samples[e * q..(e + 1) * q] {
                let (p, n) = quadratic_basis(dim, local(*x));
                for i in 0..n {
                    for j in 0..n {
                        a[i][j] += p[i] * p[j];
                    }
                    for k in 0..C {
                        b[i][k] += p[i] * sig[k];
                    }
                }
            }
        }
        let (Some(coef), Some(inverse)) =
            (solve_small(terms, a, b), solve_small(terms, a, identity))
        else {
            continue;
        };
        // With a constant term ℓ is at least 1 / (number of points); the bound only
        // guards against round-off.
        let least = 1.0 / (elems.len() * q) as f64;
        touched.clear();
        for &e in elems {
            touched.extend_from_slice(&conn[e * nn..(e + 1) * nn]);
        }
        touched.sort_unstable();
        touched.dedup();
        for &node in &touched {
            let (p, n) = quadratic_basis(dim, local(nodes[node]));
            let spread: f64 = (0..n)
                .map(|i| p[i] * (0..n).map(|j| inverse[i][j] * p[j]).sum::<f64>())
                .sum();
            let w = 1.0 / spread.max(least);
            for k in 0..C {
                sum[node][k] += w * (0..n).map(|i| p[i] * coef[i][k]).sum::<f64>();
            }
            weight[node] += w;
        }
    }
    (0..n_nodes)
        .map(|i| {
            if weight[i] > 0.0 {
                std::array::from_fn(|k| sum[i][k] / weight[i])
            } else {
                fallback[i]
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------
// 3D

/// True when every mid-edge node of a Tet10 sits at the middle of its edge (to 1e-9 of
/// the edge length); always true for a Tet4.
fn is_straight(nn: usize, x: &[Point; MAX_NN]) -> bool {
    if nn == 4 {
        return true;
    }
    TET_EDGES.iter().enumerate().all(|(k, &[a, b])| {
        let len2: f64 = (0..3).map(|i| (x[a][i] - x[b][i]).powi(2)).sum();
        let off2: f64 = (0..3)
            .map(|i| (x[4 + k][i] - 0.5 * (x[a][i] + x[b][i])).powi(2))
            .sum();
        off2 <= 1e-18 * len2
    })
}

fn integrate_3d(
    input: &SolveInput,
    fields: &SolvedFields,
    exact: Exact,
) -> Result<Integrals, SolveError> {
    let mesh = input.mesh;
    let nn = if mesh.is_quadratic() { 10 } else { 4 };
    let d: Mat6 = crate::orthotropic::elasticity_3d(input.material, input.material_orientation)?;
    let c: Mat6 = crate::orthotropic::invert(&d).ok_or_else(not_invertible)?;
    let rule = tet_rule_36();
    let mass = reference_mass(nn, &rule);
    let inverted = |e: usize| SolveError::Numerical(format!("Element {e} is inverted."));
    let mut conn = Vec::with_capacity(mesh.tets.len() * nn);
    for (e, t) in mesh.tets.iter().enumerate() {
        conn.extend_from_slice(t);
        if nn == 10 {
            conn.extend_from_slice(mesh.mid.get(e).ok_or_else(|| inverted(e))?);
        }
    }
    let element_data = |e: usize| -> ([usize; MAX_NN], [Point; MAX_NN], [f64; MAX_ND]) {
        let mut ids = [0usize; MAX_NN];
        ids[..nn].copy_from_slice(&conn[e * nn..(e + 1) * nn]);
        let x: [Point; MAX_NN] = std::array::from_fn(|i| mesh.nodes[ids[i]]);
        let mut ue = [0.0; MAX_ND];
        for a in 0..3 * nn {
            ue[a] = fields.displacement[ids[a / 3]][a % 3];
        }
        (ids, x, ue)
    };
    // The recovered nodal stress σ*: the averaged nodal stress (Tet4), or by patch
    // recovery from the stiffness rule's Gauss points (Tet10).
    let recovered: Vec<[f64; 6]> = if nn == 10 {
        let gauss = element::quadrature(10);
        let mut samples = Vec::with_capacity(mesh.tets.len() * gauss.len());
        for e in 0..mesh.tets.len() {
            let (_, x, ue) = element_data(e);
            for (l, _) in &gauss {
                let (_, eps) =
                    element::strain_with_det(nn, &x, l, &ue).ok_or_else(|| inverted(e))?;
                let n = element::shape_values(nn, l);
                let pos: Point = std::array::from_fn(|i| (0..nn).map(|k| n[k] * x[k][i]).sum());
                samples.push((pos, element::stress_from_strain(&d, &eps)));
            }
        }
        patch_recovery(
            3,
            &mesh.nodes,
            &conn,
            nn,
            4,
            &samples,
            gauss.len(),
            &fields.stress,
        )
    } else {
        fields.stress.clone()
    };
    let mut error = Vec::with_capacity(mesh.tets.len());
    let mut energy = Vec::with_capacity(mesh.tets.len());
    let mut volume = Vec::with_capacity(mesh.tets.len());
    for e in 0..mesh.tets.len() {
        let (ids, x, ue) = element_data(e);
        let star: [[f64; 6]; MAX_NN] = std::array::from_fn(|i| recovered[ids[i]]);
        let (err, en, vol) = if exact.is_none() && is_straight(nn, &x) {
            // Exact through the nodal values (module notes).
            let (det, _) = element::gradients(nn, &x, &[0.25; 4]).ok_or_else(|| inverted(e))?;
            let eps = element::nodal_strain(nn, &x, &ue).ok_or_else(|| inverted(e))?;
            let sh: Vec<[f64; 6]> = eps
                .iter()
                .map(|ei| element::stress_from_strain(&d, ei))
                .collect();
            let diff: Vec<[f64; 6]> = (0..nn)
                .map(|k| std::array::from_fn(|i| star[k][i] - sh[k][i]))
                .collect();
            let (mut err, mut en) = (0.0, 0.0);
            for k in 0..nn {
                for j in 0..nn {
                    err += mass[k][j] * quad_form(&c, &diff[k], &diff[j]);
                    en += mass[k][j] * quad_form(&c, &sh[k], &sh[j]);
                }
            }
            // The reference tetrahedron's volume is 1/6.
            (det * err, det * en, det / 6.0)
        } else {
            let (mut err, mut en, mut vol) = (0.0, 0.0, 0.0);
            for (l, w) in &rule {
                let (det, eps) =
                    element::strain_with_det(nn, &x, l, &ue).ok_or_else(|| inverted(e))?;
                let sh = element::stress_from_strain(&d, &eps);
                let n = element::shape_values(nn, l);
                let reference: [f64; 6] = match exact {
                    Some(f) => {
                        let p: Point =
                            std::array::from_fn(|i| (0..nn).map(|k| n[k] * x[k][i]).sum());
                        f(p)
                    }
                    None => std::array::from_fn(|i| (0..nn).map(|k| n[k] * star[k][i]).sum()),
                };
                let diff: [f64; 6] = std::array::from_fn(|i| reference[i] - sh[i]);
                err += w * det * quad_form(&c, &diff, &diff);
                en += w * det * quad_form(&c, &sh, &sh);
                vol += w * det;
            }
            (err, en, vol)
        };
        error.push(err);
        energy.push(en);
        volume.push(vol);
    }
    Ok(Integrals {
        error,
        energy,
        volume,
    })
}

// ---------------------------------------------------------------------------------------
// 2D

/// The compliance of the components that carry strain energy (module notes), as a 4×4
/// matrix in the [uu, vv, nn, uv] order with zero rows and columns for the others.
fn compliance_2d(kind: Kind2d, d: &Mat4) -> Result<Mat4, SolveError> {
    let mut c = [[0.0; 4]; 4];
    if kind.is_axisymmetric() {
        c = crate::orthotropic::invert(d).ok_or_else(not_invertible)?;
    } else {
        let idx = [0, 1, 3];
        let block: [[f64; 3]; 3] =
            std::array::from_fn(|i| std::array::from_fn(|j| d[idx[i]][idx[j]]));
        let inv = crate::orthotropic::invert(&block).ok_or_else(not_invertible)?;
        for i in 0..3 {
            for j in 0..3 {
                c[idx[i]][idx[j]] = inv[i][j];
            }
        }
    }
    Ok(c)
}

fn integrate_2d(
    input: &SolveInput,
    fields: &SolvedFields,
    frame: &PlaneFrame,
    exact: Exact,
) -> Result<Integrals, SolveError> {
    let mesh = input.mesh;
    let kind = Kind2d::from_dimension(input.dimension).ok_or_else(|| {
        SolveError::NotSupported(
            "This 3D study was given a 2D mesh. Run it again to make a 3D mesh.".into(),
        )
    })?;
    let nn = if mesh.is_quadratic() { 6 } else { 3 };
    let d: Mat4 = crate::orthotropic::elasticity_for_2d(
        input.material,
        input.material_orientation,
        kind,
        frame,
    )?;
    let c = compliance_2d(kind, &d)?;
    let rule = tri_rule(exact.is_some());
    let dot = |a: Point, b: Point| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let bad = |e: usize| SolveError::Numerical(format!("Element {e} is inverted."));
    let mut conn = Vec::with_capacity(mesh.tris.len() * nn);
    for (e, t) in mesh.tris.iter().enumerate() {
        conn.extend_from_slice(t);
        if nn == 6 {
            conn.extend_from_slice(mesh.tri_mid.get(e).ok_or_else(|| bad(e))?);
        }
    }
    let local: Vec<Pt2> = mesh.nodes.iter().map(|p| frame.to_local(*p)).collect();
    let element_data = |e: usize| -> ([usize; MAX_NN2], [Pt2; MAX_NN2], [f64; MAX_ND2]) {
        let mut ids = [0usize; MAX_NN2];
        ids[..nn].copy_from_slice(&conn[e * nn..(e + 1) * nn]);
        let x: [Pt2; MAX_NN2] =
            std::array::from_fn(|i| if i < nn { local[ids[i]] } else { [0.0; 2] });
        let mut ue = [0.0; MAX_ND2];
        for i in 0..nn {
            let u = fields.displacement[ids[i]];
            ue[2 * i] = dot(u, frame.u);
            ue[2 * i + 1] = dot(u, frame.v);
        }
        (ids, x, ue)
    };
    // The recovered nodal stress σ* in section components: the averaged nodal stress
    // (Tri3), or by patch recovery from the 3 interior Gauss points (Tri6).
    let averaged: Vec<[f64; 4]> = fields
        .stress
        .iter()
        .map(|s| frame.stress_to_section(s))
        .collect();
    let recovered: Vec<[f64; 4]> = if nn == 6 {
        let gauss = element2d::tri_rule_degree2();
        let mut samples = Vec::with_capacity(mesh.tris.len() * gauss.len());
        for e in 0..mesh.tris.len() {
            let (_, x, ue) = element_data(e);
            for (l, _) in gauss {
                let p = element2d::geometry(nn, &x, l).map_err(|_| bad(e))?;
                let eps = element2d::strain_at_2d(nn, kind, &x, l, &ue).map_err(|_| bad(e))?;
                samples.push((
                    [p.x[0], p.x[1], 0.0],
                    element2d::stress_from_strain_2d(&d, &eps),
                ));
            }
        }
        let positions: Vec<[f64; 3]> = local.iter().map(|p| [p[0], p[1], 0.0]).collect();
        patch_recovery(
            2,
            &positions,
            &conn,
            nn,
            3,
            &samples,
            gauss.len(),
            &averaged,
        )
    } else {
        averaged
    };
    let mut error = Vec::with_capacity(mesh.tris.len());
    let mut energy = Vec::with_capacity(mesh.tris.len());
    let mut volume = Vec::with_capacity(mesh.tris.len());
    for e in 0..mesh.tris.len() {
        let (ids, x, ue) = element_data(e);
        let star: [[f64; 4]; MAX_NN2] =
            std::array::from_fn(|i| if i < nn { recovered[ids[i]] } else { [0.0; 4] });
        let (mut err, mut en, mut vol) = (0.0, 0.0, 0.0);
        for (l, w) in &rule {
            let p = element2d::geometry(nn, &x, l).map_err(|_| bad(e))?;
            if kind.is_axisymmetric() && (p.x[0].is_nan() || p.x[0] <= 0.0) {
                return Err(bad(e));
            }
            let eps = element2d::strain_at_2d(nn, kind, &x, l, &ue).map_err(|_| bad(e))?;
            let sh = element2d::stress_from_strain_2d(&d, &eps);
            let reference: [f64; 4] = match exact {
                Some(f) => frame.stress_to_section(&f(frame.to_world(p.x))),
                None => std::array::from_fn(|i| (0..nn).map(|k| p.n[k] * star[k][i]).sum()),
            };
            let diff: [f64; 4] = std::array::from_fn(|i| reference[i] - sh[i]);
            let wd = w * p.det * kind.weight(p.x[0]);
            err += wd * quad_form(&c, &diff, &diff);
            en += wd * quad_form(&c, &sh, &sh);
            vol += wd;
        }
        error.push(err);
        energy.push(en);
        volume.push(vol);
    }
    Ok(Integrals {
        error,
        energy,
        volume,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::needless_range_loop)]
mod tests {
    use super::*;

    fn factorial(n: usize) -> f64 {
        (1..=n).map(|k| k as f64).product()
    }

    /// The 36-point rule integrates every monomial L0^a L1^b L2^c L3^d of degree ≤ 4
    /// exactly: ∫ = 6V a! b! c! d! / (a+b+c+d+3)! with V = 1/6 (the standard formula for
    /// volume coordinates, e.g. Zienkiewicz & Taylor, *The Finite Element Method*, 7th
    /// ed., ch. 9 — to be checked; it gives V/4 for one L and V/10, V/20 for L_i², L_i L_j,
    /// the Tet4 mass matrix).
    #[test]
    fn tet_rule_is_exact_to_degree_four() {
        let rule = tet_rule_36();
        let total: f64 = rule.iter().map(|(_, w)| w).sum();
        assert!((total - 1.0 / 6.0).abs() < 1e-15);
        for a in 0..=4usize {
            for b in 0..=4 - a {
                for c in 0..=4 - a - b {
                    for d in 0..=4 - a - b - c {
                        let got: f64 = rule
                            .iter()
                            .map(|(l, w)| {
                                w * l[0].powi(a as i32)
                                    * l[1].powi(b as i32)
                                    * l[2].powi(c as i32)
                                    * l[3].powi(d as i32)
                            })
                            .sum();
                        let want = factorial(a) * factorial(b) * factorial(c) * factorial(d)
                            / factorial(a + b + c + d + 3);
                        assert!((got - want).abs() < 1e-15, "{a}{b}{c}{d}: {got} vs {want}");
                    }
                }
            }
        }
        // The Tet4 mass matrix: V/10 on the diagonal, V/20 off it (V = 1/6).
        let m = reference_mass(4, &rule);
        for i in 0..4 {
            for j in 0..4 {
                let want = if i == j { 1.0 / 60.0 } else { 1.0 / 120.0 };
                assert!((m[i][j] - want).abs() < 1e-15);
            }
        }
    }

    /// The fine triangle rule still integrates degree-4 polynomials exactly
    /// (∫ L0^a L1^b L2^c dA = 2A a! b! c! / (a+b+c+2)!, A = 1/2).
    #[test]
    fn fine_triangle_rule_is_exact_to_degree_four() {
        for fine in [false, true] {
            let rule = tri_rule(fine);
            for a in 0..=4usize {
                for b in 0..=4 - a {
                    for c in 0..=4 - a - b {
                        let got: f64 = rule
                            .iter()
                            .map(|(l, w)| {
                                w * l[0].powi(a as i32) * l[1].powi(b as i32) * l[2].powi(c as i32)
                            })
                            .sum();
                        let want =
                            factorial(a) * factorial(b) * factorial(c) / factorial(a + b + c + 2);
                        assert!((got - want).abs() < 1e-14, "{fine} {a}{b}{c}");
                    }
                }
            }
        }
    }

    /// On a straight Tet10 the exact nodal-value integral and the 36-point quadrature
    /// agree to round-off for any displacement and nodal stresses.
    #[test]
    fn straight_shortcut_matches_quadrature() {
        let d = element::elasticity(200_000.0, 0.3);
        let c = crate::orthotropic::invert(&d).unwrap();
        let mut x = [[0.0; 3]; MAX_NN];
        x[1] = [2.0, 0.1, 0.0];
        x[2] = [0.3, 1.5, 0.2];
        x[3] = [0.1, 0.4, 1.8];
        for (k, [a, b]) in TET_EDGES.iter().enumerate() {
            x[4 + k] = std::array::from_fn(|i| 0.5 * (x[*a][i] + x[*b][i]));
        }
        let mut seed = 7u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
        };
        let mut ue = [0.0; MAX_ND];
        for v in ue.iter_mut().take(30) {
            *v = 1e-3 * rnd();
        }
        let star: [[f64; 6]; MAX_NN] =
            std::array::from_fn(|_| std::array::from_fn(|_| 100.0 * rnd()));
        let rule = tet_rule_36();
        let mass = reference_mass(10, &rule);
        assert!(is_straight(10, &x));
        let (det, _) = element::gradients(10, &x, &[0.25; 4]).unwrap();
        let eps = element::nodal_strain(10, &x, &ue).unwrap();
        let sh: Vec<[f64; 6]> = eps
            .iter()
            .map(|e| element::stress_from_strain(&d, e))
            .collect();
        let diff: Vec<[f64; 6]> = (0..10)
            .map(|k| std::array::from_fn(|i| star[k][i] - sh[k][i]))
            .collect();
        let mut fast = 0.0;
        for k in 0..10 {
            for j in 0..10 {
                fast += det * mass[k][j] * quad_form(&c, &diff[k], &diff[j]);
            }
        }
        let mut slow = 0.0;
        for (l, w) in &rule {
            let (dj, e) = element::strain_with_det(10, &x, l, &ue).unwrap();
            let s = element::stress_from_strain(&d, &e);
            let n = element::shape_values(10, l);
            let r: [f64; 6] = std::array::from_fn(|i| (0..10).map(|k| n[k] * star[k][i]).sum());
            let df: [f64; 6] = std::array::from_fn(|i| r[i] - s[i]);
            slow += w * dj * quad_form(&c, &df, &df);
        }
        assert!((fast - slow).abs() < 1e-12 * slow, "{fast} vs {slow}");
        // A mid node moved off its edge is curved.
        x[4][2] += 0.01;
        assert!(!is_straight(10, &x));
    }
}
