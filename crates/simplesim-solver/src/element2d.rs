//! Tri3 and Tri6 element maths for 2D studies: plane stress, plane strain and
//! axisymmetric.
//!
//! Everything here works on section coordinates (u, v) in mm: for plane studies the two
//! in-plane axes, for axisymmetric studies u = r (radius, ≥ 0) and v = a (along the
//! axis). Two unknowns per node, ordered (u, v). Units: mm, N, MPa, t/mm³, mm/s².
//!
//! Strain and stress use a 4-component order [uu, vv, nn, uv] with engineering shear
//! strain γ_uv = 2 ε_uv. The third component is the out-of-plane one: ε_zz = 0 and
//! σ_zz = ν (σ_uu + σ_vv) in plane strain; the hoop strain u_r / r and hoop stress σ_θθ in
//! axisymmetric; zero stress in plane stress (its out-of-plane strain is not needed).
//!
//! Sources (section numbers written from memory, to be checked against the books):
//! - Plane stress, plane strain and axisymmetric elasticity matrices D, the
//!   strain-displacement matrix B with the hoop row N_i / r, and the volume element
//!   t dA, dA or 2πr dA: O. C. Zienkiewicz, R. L. Taylor, J. Z. Zhu, *The Finite Element
//!   Method: Its Basis and Fundamentals*, 7th ed., ch. 6 (plane stress and plane strain,
//!   sec. 6.2; axisymmetric stress analysis, sec. 6.3) — to be checked; R. D. Cook,
//!   D. S. Malkus, M. E. Plesha, R. J. Witt, *Concepts and Applications of Finite Element
//!   Analysis*, 4th ed., sec. 1.7 (plane D matrices) and ch. 7 (axisymmetric solids) —
//!   to be checked. Plane strain and axisymmetric D are the [xx, yy, zz, xy] rows and
//!   columns of the 3D isotropic D in [`crate::element::elasticity`].
//! - Shape functions of the 3-node (N_i = L_i) and 6-node (corners L_i (2 L_i − 1),
//!   mid-edge 4 L_a L_b) triangles and the isoparametric mapping that lets Tri6 edges
//!   curve: Zienkiewicz, Taylor & Zhu, 7th ed., ch. 5 (triangle family) — to be checked.
//!   Mid-edge order: edges (0,1), (1,2), (2,0), as in `FeMesh::tri_mid`.
//! - Triangle quadrature (weights sum to 1/2, the reference triangle's area): 1 point
//!   at the centroid (degree 1); 3 interior points (2/3, 1/6, 1/6) with weight 1/6
//!   (degree 2); 6 points, D. A. Dunavant, "High degree efficient symmetrical Gaussian
//!   quadrature rules for the triangle", Int. J. Numer. Meth. Eng. 21 (1985) 1129–1148,
//!   degree 4 (the same rule as in `loads.rs`).
//!
//! Rules used (no point lies on an edge, so none lies on r = 0):
//! - Tri3 plane stress / plane strain: 1 point (B is constant: exact).
//! - Tri3 axisymmetric: 3 points (the integrand carries r and 1/r).
//! - Tri6, all kinds: 6 points, degree 4. Plane: Bᵀ D B is degree 2 on a straight Tri6
//!   (exact). For patch tests the interior nodal force of a constant stress,
//!   ∫ (adj J ∂N/∂ξ)ᵀ σ (dξ), is a degree-2 polynomial even on curved Tri6 and degree 4
//!   with the axisymmetric r, so constant stress is reproduced exactly on curved meshes.

use simplesim_core::Dimension;

/// Point in section coordinates (u, v), mm.
pub(crate) type Pt2 = [f64; 2];

/// 4×4 elasticity matrix in the order [uu, vv, nn, uv].
pub(crate) type Mat4 = [[f64; 4]; 4];

/// Largest number of nodes of a 2D element (Tri6).
pub(crate) const MAX_NN2: usize = 6;
/// Largest number of unknowns of a 2D element.
pub(crate) const MAX_ND2: usize = 2 * MAX_NN2;

/// Mid-edge node k of a Tri6 sits on the edge between these corners.
pub(crate) const TRI_EDGES: [[usize; 2]; 3] = [[0, 1], [1, 2], [2, 0]];

/// Why a 2D element could not be computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Elem2dError {
    /// The element is turned inside out or has no area at a quadrature point.
    Inverted,
    /// Axisymmetric only: the element reaches the far side of the axis (r < 0) or has a
    /// quadrature point on it.
    CrossesAxis,
}

/// The kind of 2D study, with what it needs from [`Dimension`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Kind2d {
    /// Thin plate of thickness `t` (mm), σ_nn = 0.
    PlaneStress(f64),
    /// Long body, per 1 mm, ε_nn = 0.
    PlaneStrain,
    /// Body of revolution, u = r and v = a; totals are round the full circle.
    Axisymmetric,
}

impl Kind2d {
    /// The 2D kind of a study dimension; `None` for `Solid3d`.
    pub(crate) fn from_dimension(dim: Dimension) -> Option<Self> {
        match dim {
            Dimension::Solid3d => None,
            Dimension::PlaneStress { thickness } => Some(Self::PlaneStress(thickness)),
            Dimension::PlaneStrain => Some(Self::PlaneStrain),
            Dimension::Axisymmetric => Some(Self::Axisymmetric),
        }
    }

    /// The factor that turns an area (or length) in the section into a volume (or
    /// area) at a point at radius `r`: thickness t, 1 mm, or 2πr.
    pub(crate) fn weight(self, r: f64) -> f64 {
        match self {
            Self::PlaneStress(t) => t,
            Self::PlaneStrain => 1.0,
            Self::Axisymmetric => 2.0 * std::f64::consts::PI * r,
        }
    }

    /// True for axisymmetric studies.
    pub(crate) fn is_axisymmetric(self) -> bool {
        matches!(self, Self::Axisymmetric)
    }
}

/// Elasticity matrix D for `kind` (Zienkiewicz, Taylor & Zhu, 7th ed., sec. 6.2–6.3 —
/// to be checked), `e` in MPa.
///
/// Plane stress: E/(1−ν²) [[1, ν], [ν, 1]] in the uu/vv block, G on uv and a zero nn row
/// and column (σ_nn = 0). Plane strain and axisymmetric: the [xx, yy, zz, xy] part of
/// the 3D D, so σ_nn = λ(ε_uu + ε_vv) + (λ + 2G) ε_nn.
pub(crate) fn elasticity_2d(kind: Kind2d, e: f64, nu: f64) -> Mat4 {
    let g = e / (2.0 * (1.0 + nu));
    let mut d = [[0.0; 4]; 4];
    match kind {
        Kind2d::PlaneStress(_) => {
            let f = e / (1.0 - nu * nu);
            d[0][0] = f;
            d[1][1] = f;
            d[0][1] = f * nu;
            d[1][0] = f * nu;
        }
        Kind2d::PlaneStrain | Kind2d::Axisymmetric => {
            let full = crate::element::elasticity(e, nu);
            for i in 0..3 {
                for j in 0..3 {
                    d[i][j] = full[i][j];
                }
            }
        }
    }
    d[3][3] = g;
    d
}

/// One quadrature point in area coordinates (L0, L1, L2) with its weight.
pub(crate) type TriPoint = ([f64; 3], f64);

/// Dunavant (1985) degree-4, 6-point rule; weights sum to 1/2.
const TRI_RULE_6: [TriPoint; 6] = {
    const A: f64 = 0.445_948_490_915_965;
    const B: f64 = 0.091_576_213_509_771;
    const WA: f64 = 0.223_381_589_678_011 / 2.0;
    const WB: f64 = 0.109_951_743_655_322 / 2.0;
    [
        ([1.0 - 2.0 * A, A, A], WA),
        ([A, 1.0 - 2.0 * A, A], WA),
        ([A, A, 1.0 - 2.0 * A], WA),
        ([1.0 - 2.0 * B, B, B], WB),
        ([B, 1.0 - 2.0 * B, B], WB),
        ([B, B, 1.0 - 2.0 * B], WB),
    ]
};

/// Degree-2, 3-point interior rule (2/3, 1/6, 1/6); weights sum to 1/2.
const TRI_RULE_3: [TriPoint; 3] = {
    const A: f64 = 2.0 / 3.0;
    const B: f64 = 1.0 / 6.0;
    [
        ([A, B, B], 1.0 / 6.0),
        ([B, A, B], 1.0 / 6.0),
        ([B, B, A], 1.0 / 6.0),
    ]
};

/// Centroid rule (degree 1); weight 1/2.
const TRI_RULE_1: [TriPoint; 1] = [([1.0 / 3.0; 3], 0.5)];

/// The quadrature rule for an element of `nn` nodes (3 or 6) in a study of `kind`
/// (see the module notes).
pub(crate) fn quadrature_2d(nn: usize, kind: Kind2d) -> &'static [TriPoint] {
    match (nn, kind.is_axisymmetric()) {
        (3, false) => &TRI_RULE_1,
        (3, true) => &TRI_RULE_3,
        _ => &TRI_RULE_6,
    }
}

/// The degree-2, 3-point interior rule (weights sum to 1/2), whatever the element.
pub(crate) fn tri_rule_degree2() -> &'static [TriPoint] {
    &TRI_RULE_3
}

/// The Dunavant degree-4, 6-point rule (weights sum to 1/2), whatever the element.
pub(crate) fn tri_rule_degree4() -> &'static [TriPoint] {
    &TRI_RULE_6
}

/// Area coordinates of the element's nodes (corners, then mid-edges).
pub(crate) fn node_coords_2d(nn: usize) -> Vec<[f64; 3]> {
    let mut out = vec![[0.0; 3]; nn];
    for (i, l) in out.iter_mut().enumerate().take(3) {
        l[i] = 1.0;
    }
    if nn == 6 {
        for (k, [a, b]) in TRI_EDGES.iter().enumerate() {
            out[3 + k][*a] = 0.5;
            out[3 + k][*b] = 0.5;
        }
    }
    out
}

/// Shape functions N_i at area coordinates `l` and their derivatives with respect to
/// (s, t), where L = (1 − s − t, s, t). Tri3: N = L. Tri6: corners L(2L − 1), mid-edges
/// 4 L_a L_b on [`TRI_EDGES`].
pub(crate) fn shape_2d(nn: usize, l: &[f64; 3]) -> ([f64; MAX_NN2], [[f64; 2]; MAX_NN2]) {
    let mut n = [0.0; MAX_NN2];
    let mut dl = [[0.0; 3]; MAX_NN2]; // ∂N/∂L_m
    if nn == 3 {
        for i in 0..3 {
            n[i] = l[i];
            dl[i][i] = 1.0;
        }
    } else {
        for i in 0..3 {
            n[i] = l[i] * (2.0 * l[i] - 1.0);
            dl[i][i] = 4.0 * l[i] - 1.0;
        }
        for (k, [a, b]) in TRI_EDGES.iter().enumerate() {
            n[3 + k] = 4.0 * l[*a] * l[*b];
            dl[3 + k][*a] = 4.0 * l[*b];
            dl[3 + k][*b] = 4.0 * l[*a];
        }
    }
    let mut d = [[0.0; 2]; MAX_NN2];
    for i in 0..nn {
        d[i][0] = dl[i][1] - dl[i][0];
        d[i][1] = dl[i][2] - dl[i][0];
    }
    (n, d)
}

/// The geometry of an element at one point: Jacobian determinant, shape functions,
/// Cartesian gradients ∇N_i = ∂N_i/∂(u, v) and the position.
pub(crate) struct PointGeom {
    /// det ∂(u, v)/∂(s, t) (twice the area for a straight element).
    pub det: f64,
    /// N_i.
    pub n: [f64; MAX_NN2],
    /// ∂N_i/∂u, ∂N_i/∂v.
    pub g: [[f64; 2]; MAX_NN2],
    /// Position (u, v).
    pub x: Pt2,
}

/// Geometry at area coordinates `l` of an element with node coordinates `x`
/// (first `nn` entries). `Err(Inverted)` if the Jacobian is not positive.
pub(crate) fn geometry(
    nn: usize,
    x: &[Pt2; MAX_NN2],
    l: &[f64; 3],
) -> Result<PointGeom, Elem2dError> {
    let (n, dn) = shape_2d(nn, l);
    let mut j = [[0.0; 2]; 2]; // j[r][c] = ∂x_r/∂ξ_c
    let mut pos = [0.0; 2];
    for i in 0..nn {
        for r in 0..2 {
            pos[r] += n[i] * x[i][r];
            for c in 0..2 {
                j[r][c] += x[i][r] * dn[i][c];
            }
        }
    }
    let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    if !det.is_finite() || det <= 0.0 {
        return Err(Elem2dError::Inverted);
    }
    // ∇N = J⁻ᵀ ∂N/∂ξ with J⁻¹ = adj(J) / det.
    let inv = [
        [j[1][1] / det, -j[0][1] / det],
        [-j[1][0] / det, j[0][0] / det],
    ];
    let mut g = [[0.0; 2]; MAX_NN2];
    for i in 0..nn {
        for d in 0..2 {
            g[i][d] = (0..2).map(|c| inv[c][d] * dn[i][c]).sum();
        }
    }
    Ok(PointGeom { det, n, g, x: pos })
}

/// Largest distance between two corners: the element's size, for "on the axis" tests.
fn size(x: &[Pt2; MAX_NN2]) -> f64 {
    let mut h: f64 = 0.0;
    for [a, b] in TRI_EDGES {
        h = h.max(((x[a][0] - x[b][0]).powi(2) + (x[a][1] - x[b][1]).powi(2)).sqrt());
    }
    h
}

/// A node closer to the axis than this fraction of the element size counts as on it.
const ON_AXIS: f64 = 1e-9;

/// Axisymmetric only: refuses an element with a node on the far side of the axis.
fn check_side(nn: usize, kind: Kind2d, x: &[Pt2; MAX_NN2]) -> Result<(), Elem2dError> {
    if kind.is_axisymmetric() {
        let tol = ON_AXIS * size(x);
        if x[..nn].iter().any(|p| p[0] < -tol) {
            return Err(Elem2dError::CrossesAxis);
        }
    }
    Ok(())
}

/// Strain-displacement matrix B (4 × 2·nn) at a point. The hoop row (axisymmetric)
/// is N_i / r and needs r > 0.
fn b_matrix(nn: usize, kind: Kind2d, p: &PointGeom) -> [[f64; MAX_ND2]; 4] {
    let mut b = [[0.0; MAX_ND2]; 4];
    for i in 0..nn {
        let c = 2 * i;
        b[0][c] = p.g[i][0];
        b[1][c + 1] = p.g[i][1];
        if kind.is_axisymmetric() {
            b[2][c] = p.n[i] / p.x[0];
        }
        b[3][c] = p.g[i][1];
        b[3][c + 1] = p.g[i][0];
    }
    b
}

/// Geometry at a quadrature point, refusing a point on or beyond the axis.
fn quad_geometry(
    nn: usize,
    kind: Kind2d,
    x: &[Pt2; MAX_NN2],
    l: &[f64; 3],
) -> Result<PointGeom, Elem2dError> {
    let p = geometry(nn, x, l)?;
    if kind.is_axisymmetric() && (p.x[0].is_nan() || p.x[0] <= 0.0) {
        return Err(Elem2dError::CrossesAxis);
    }
    Ok(p)
}

/// Element stiffness K = Σ_q w_q det J_q B_qᵀ D B_q · weight(r_q) (thickness t, 1 mm or
/// 2πr), row-major `nd × nd` with `nd = 2·nn`, in the first `nd * nd` entries of `ke`.
pub(crate) fn stiffness_2d(
    nn: usize,
    kind: Kind2d,
    x: &[Pt2; MAX_NN2],
    d: &Mat4,
    ke: &mut [f64; MAX_ND2 * MAX_ND2],
) -> Result<(), Elem2dError> {
    check_side(nn, kind, x)?;
    let nd = 2 * nn;
    ke[..nd * nd].fill(0.0);
    for (l, w) in quadrature_2d(nn, kind) {
        let p = quad_geometry(nn, kind, x, l)?;
        let b = b_matrix(nn, kind, &p);
        let wd = w * p.det * kind.weight(p.x[0]);
        let mut db = [[0.0; MAX_ND2]; 4];
        for r in 0..4 {
            for c in 0..nd {
                db[r][c] = (0..4).map(|k| d[r][k] * b[k][c]).sum();
            }
        }
        for r in 0..nd {
            for c in r..nd {
                let v: f64 = (0..4).map(|k| b[k][r] * db[k][c]).sum();
                ke[r * nd + c] += wd * v;
            }
        }
    }
    for r in 0..nd {
        for c in 0..r {
            ke[r * nd + c] = ke[c * nd + r];
        }
    }
    Ok(())
}

/// σ = D ε in the order [uu, vv, nn, uv].
pub(crate) fn stress_from_strain_2d(d: &Mat4, eps: &[f64; 4]) -> [f64; 4] {
    std::array::from_fn(|r| (0..4).map(|k| d[r][k] * eps[k]).sum())
}

/// Strain [ε_uu, ε_vv, ε_nn, γ_uv] at area coordinates `l` from the nodal
/// displacements `u` (2 per node). Axisymmetric: at a point on the axis (r = 0) the hoop
/// strain u_r / r is taken as its limit ∂u_r/∂r, which holds because u_r = 0 there.
pub(crate) fn strain_at_2d(
    nn: usize,
    kind: Kind2d,
    x: &[Pt2; MAX_NN2],
    l: &[f64; 3],
    u: &[f64; MAX_ND2],
) -> Result<[f64; 4], Elem2dError> {
    let p = geometry(nn, x, l)?;
    let mut eps = [0.0; 4];
    for i in 0..nn {
        let (ui, vi) = (u[2 * i], u[2 * i + 1]);
        eps[0] += p.g[i][0] * ui;
        eps[1] += p.g[i][1] * vi;
        eps[3] += p.g[i][1] * ui + p.g[i][0] * vi;
    }
    if kind.is_axisymmetric() {
        let r = p.x[0];
        if r > ON_AXIS * size(x) {
            eps[2] = (0..nn).map(|i| p.n[i] * u[2 * i]).sum::<f64>() / r;
        } else if r >= -ON_AXIS * size(x) {
            eps[2] = eps[0];
        } else {
            return Err(Elem2dError::CrossesAxis);
        }
    }
    Ok(eps)
}

/// Stress [σ_uu, σ_vv, σ_nn, τ_uv] at each of the element's nodes. Tri3: the value at
/// the centroid, the same at all three corners (constant per element, as in 3D; in
/// axisymmetric studies the hoop strain varies across a Tri3, and the centroid value is
/// the usual choice, Cook et al. ch. 7 — to be checked). Tri6: evaluated at the six
/// nodes.
#[cfg(test)]
pub(crate) fn nodal_stress_2d(
    nn: usize,
    kind: Kind2d,
    x: &[Pt2; MAX_NN2],
    d: &Mat4,
    u: &[f64; MAX_ND2],
) -> Result<Vec<[f64; 4]>, Elem2dError> {
    check_side(nn, kind, x)?;
    if nn == 3 {
        let eps = strain_at_2d(nn, kind, x, &[1.0 / 3.0; 3], u)?;
        return Ok(vec![stress_from_strain_2d(d, &eps); 3]);
    }
    node_coords_2d(nn)
        .iter()
        .map(|l| strain_at_2d(nn, kind, x, l, u).map(|e| stress_from_strain_2d(d, &e)))
        .collect()
}

/// Strain [ε_uu, ε_vv, ε_nn, γ_uv] (engineering shear) at each of the element's nodes,
/// at the same points as [`nodal_stress_2d`] (Tri3: the centroid; Tri6: the nodes).
/// ε_nn is the hoop strain u_r / r for axisymmetric studies, 0 for plane strain, and for
/// plane stress the value that makes σ_nn = 0 in an isotropic material,
/// ε_nn = −ν/(1−ν)(ε_uu + ε_vv) (from σ_nn = λ(ε_uu + ε_vv + ε_nn) + 2μ ε_nn = 0 with
/// λ/(λ+2μ) = ν/(1−ν); Hooke's law in Lamé form, e.g. Timoshenko & Goodier, *Theory of
/// Elasticity*, 3rd ed., ch. 1 — section to be checked).
pub(crate) fn nodal_strain_2d(
    nn: usize,
    kind: Kind2d,
    x: &[Pt2; MAX_NN2],
    nu: f64,
    u: &[f64; MAX_ND2],
) -> Result<Vec<[f64; 4]>, Elem2dError> {
    check_side(nn, kind, x)?;
    let out_of_plane = |mut e: [f64; 4]| {
        if let Kind2d::PlaneStress(_) = kind {
            e[2] = -nu / (1.0 - nu) * (e[0] + e[1]);
        }
        e
    };
    if nn == 3 {
        let eps = strain_at_2d(nn, kind, x, &[1.0 / 3.0; 3], u)?;
        return Ok(vec![out_of_plane(eps); 3]);
    }
    node_coords_2d(nn)
        .iter()
        .map(|l| strain_at_2d(nn, kind, x, l, u).map(out_of_plane))
        .collect()
}

/// Internal nodal forces Σ_q w det J weight(r) Bᵀ D B u (= K u), first `2·nn` entries.
pub(crate) fn internal_force_2d(
    nn: usize,
    kind: Kind2d,
    x: &[Pt2; MAX_NN2],
    d: &Mat4,
    u: &[f64; MAX_ND2],
) -> Result<[f64; MAX_ND2], Elem2dError> {
    check_side(nn, kind, x)?;
    let mut f = [0.0; MAX_ND2];
    for (l, w) in quadrature_2d(nn, kind) {
        let p = quad_geometry(nn, kind, x, l)?;
        let b = b_matrix(nn, kind, &p);
        let eps: [f64; 4] = std::array::from_fn(|r| (0..2 * nn).map(|c| b[r][c] * u[c]).sum());
        let sig = stress_from_strain_2d(d, &eps);
        let wd = w * p.det * kind.weight(p.x[0]);
        for c in 0..2 * nn {
            f[c] += wd * (0..4).map(|r| b[r][c] * sig[r]).sum::<f64>();
        }
    }
    Ok(f)
}

/// Consistent nodal body force f_i = ∫ N_i ρ a · weight(r) dA (weight t, 1 mm or 2πr;
/// Zienkiewicz, Taylor & Zhu, 7th ed., ch. 6 — to be checked), added to the first
/// `2·nn` entries of `f`. `rho` in t/mm³, `accel` = (a_u, a_v) in mm/s², so forces are
/// in N. Returns the element's volume ∫ weight dA (mm³; per 1 mm in plane strain).
/// Same rule as the stiffness: exact on straight elements (Tri6 axisymmetric N_i r is
/// degree 3), and the total Σ f_i = ρ a ∫ weight dA is exact on curved Tri6 as well
/// (weight · det J is at most degree 4).
pub(crate) fn body_load_2d(
    nn: usize,
    kind: Kind2d,
    x: &[Pt2; MAX_NN2],
    rho: f64,
    accel: [f64; 2],
    f: &mut [f64; MAX_ND2],
) -> Result<f64, Elem2dError> {
    check_side(nn, kind, x)?;
    let mut vol = 0.0;
    for (l, w) in quadrature_2d(nn, kind) {
        let p = quad_geometry(nn, kind, x, l)?;
        let dv = w * p.det * kind.weight(p.x[0]);
        vol += dv;
        for i in 0..nn {
            f[2 * i] += p.n[i] * rho * accel[0] * dv;
            f[2 * i + 1] += p.n[i] * rho * accel[1] * dv;
        }
    }
    Ok(vol)
}

/// Consistent nodal body force of a force per volume that changes with position,
/// f_i = ∫ N_i b(x) · weight(r) dA (as [`body_load_2d`], with `b` in N/mm³ given at the
/// section point (u, v)), added to the first `2·nn` entries of `f`. Integrated with the
/// 16-point degree-6 rule [`crate::field_loads::tri_rule_degree6`], so a linear `b` (the
/// centrifugal load) is exact on straight elements of every kind (axisymmetric Tri6:
/// N_i (2) · b (1) · r (1) is degree 4). Returns the element's volume ∫ weight dA.
pub(crate) fn body_field_2d(
    nn: usize,
    kind: Kind2d,
    x: &[Pt2; MAX_NN2],
    b: &dyn Fn(Pt2) -> Pt2,
    f: &mut [f64; MAX_ND2],
) -> Result<f64, Elem2dError> {
    check_side(nn, kind, x)?;
    let mut vol = 0.0;
    for (l, w) in crate::field_loads::tri_rule_degree6() {
        let p = quad_geometry(nn, kind, x, &l)?;
        let dv = w * p.det * kind.weight(p.x[0]);
        vol += dv;
        let bq = b(p.x);
        for i in 0..nn {
            f[2 * i] += p.n[i] * bq[0] * dv;
            f[2 * i + 1] += p.n[i] * bq[1] * dv;
        }
    }
    Ok(vol)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn unit_tri(nn: usize, shift: f64) -> [Pt2; MAX_NN2] {
        let mut x = [[0.0; 2]; MAX_NN2];
        x[0] = [shift, 0.0];
        x[1] = [shift + 1.0, 0.0];
        x[2] = [shift, 1.0];
        if nn == 6 {
            for (k, [a, b]) in TRI_EDGES.iter().enumerate() {
                x[3 + k] = [0.5 * (x[*a][0] + x[*b][0]), 0.5 * (x[*a][1] + x[*b][1])];
            }
        }
        x
    }

    /// Symmetric stiffness; a rigid translation along v gives no force for all kinds.
    #[test]
    fn translation_has_no_force() {
        for kind in [
            Kind2d::PlaneStress(2.0),
            Kind2d::PlaneStrain,
            Kind2d::Axisymmetric,
        ] {
            let d = elasticity_2d(kind, 200_000.0, 0.3);
            for nn in [3, 6] {
                let x = unit_tri(nn, 1.0);
                let mut ke = [0.0; MAX_ND2 * MAX_ND2];
                stiffness_2d(nn, kind, &x, &d, &mut ke).unwrap();
                let nd = 2 * nn;
                for r in 0..nd {
                    let row: f64 = (0..nn).map(|j| ke[r * nd + 2 * j + 1]).sum();
                    assert!(row.abs() < 1e-8, "{kind:?} nn {nn} row {r}: {row}");
                    for c in 0..nd {
                        assert_eq!(ke[r * nd + c], ke[c * nd + r]);
                    }
                }
            }
        }
    }

    /// Plane stress D gives σ_nn = 0; plane strain D gives σ_nn = ν(σ_uu + σ_vv).
    #[test]
    fn out_of_plane_rows() {
        let (e, nu) = (70_000.0, 0.33);
        let eps = [1e-3, -4e-4, 0.0, 2e-4];
        let s = stress_from_strain_2d(&elasticity_2d(Kind2d::PlaneStress(1.0), e, nu), &eps);
        assert_eq!(s[2], 0.0);
        let s = stress_from_strain_2d(&elasticity_2d(Kind2d::PlaneStrain, e, nu), &eps);
        assert!((s[2] - nu * (s[0] + s[1])).abs() < 1e-12 * s[0].abs());
    }

    /// An element touching the far side of the axis is refused in axisymmetric studies.
    #[test]
    fn far_side_of_axis_is_refused() {
        let x = unit_tri(3, -0.5);
        let d = elasticity_2d(Kind2d::Axisymmetric, 1.0, 0.3);
        let mut ke = [0.0; MAX_ND2 * MAX_ND2];
        assert_eq!(
            stiffness_2d(3, Kind2d::Axisymmetric, &x, &d, &mut ke),
            Err(Elem2dError::CrossesAxis)
        );
        assert!(stiffness_2d(3, Kind2d::PlaneStrain, &x, &d, &mut ke).is_ok());
    }

    /// A clockwise element is inverted.
    #[test]
    fn clockwise_is_inverted() {
        let mut x = unit_tri(3, 0.0);
        x.swap(1, 2);
        let d = elasticity_2d(Kind2d::PlaneStrain, 1.0, 0.3);
        let mut ke = [0.0; MAX_ND2 * MAX_ND2];
        assert_eq!(
            stiffness_2d(3, Kind2d::PlaneStrain, &x, &d, &mut ke),
            Err(Elem2dError::Inverted)
        );
    }
}
