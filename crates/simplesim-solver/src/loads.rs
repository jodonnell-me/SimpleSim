//! Consistent nodal loads on boundary triangles (Tri3 for Tet4, Tri6 for Tet10).
//!
//! The load vector of a surface traction t is f_i = ∫ N_i t dA (Zienkiewicz & Taylor,
//! 7th ed., ch. 2, "equivalent nodal forces" for distributed surface tractions). The area element is
//! the cross product of the surface tangents, dA = (∂x/∂s × ∂x/∂t) ds dt, which also
//! carries the outward normal (right-hand rule on the corner order, as stored in
//! `FeMesh::face_tris`), so curved Tri6 faces are handled with their true normal.
//! Quadrature: 6-point degree-4 rule on the triangle (D. A. Dunavant, "High degree efficient
//! symmetrical Gaussian quadrature rules for the triangle", Int. J. Numer. Meth. Eng. 21,
//! 1985, 1129-1148, degree 4).

use crate::SolveError;
use crate::element::{self, MAX_NN};
use simplesim_core::run::Point;
use std::collections::HashMap;

/// Edge (sorted node pair) → mid-edge node, from the tetrahedra of a Tet10 mesh.
pub(crate) type EdgeMap = HashMap<(usize, usize), usize>;

/// One quadrature point: weight, shape functions, area vector, position.
type QuadPoint = (f64, [f64; 6], [f64; 3], [f64; 3]);

/// What is applied to a set of triangles.
#[derive(Clone, Copy)]
pub(crate) enum FaceLoad<'a> {
    /// A force vector (N) spread uniformly over the triangles.
    Vector([f64; 3]),
    /// A force (N) along the face normal; positive pushes into the face.
    Normal(f64),
    /// A pressure (MPa); positive pushes into the face.
    Pressure(f64),
    /// A torque (N·mm) about the line through `origin` with unit direction `axis`,
    /// right-hand rule. Traction t = T (a × r) / J with r the offset of the point from
    /// the axis (perpendicular to it) and J = ∫ |r|² dA over the loaded triangles, the
    /// polar moment of the face about the axis. Then ∫ r × t · a dA = T exactly (with the
    /// same quadrature), and the resultant force is zero for a face symmetric about the
    /// axis. (Torque on a shaft section: Gere & Goodno, *Mechanics of Materials*, sec. 3.3,
    /// τ = T r / J, directed tangentially.)
    Torque {
        /// A point on the axis (mm).
        origin: [f64; 3],
        /// Unit direction of the axis.
        axis: [f64; 3],
        /// The torque (N·mm).
        value: f64,
    },
    /// A force per area (MPa) whose size may change with position (an equation), at
    /// each quadrature point: along `direction` (unit, global) when given, else along
    /// the face normal, positive pushing into the face (a pressure). Integrated with
    /// the higher rule [`crate::field_loads::tri_rule_degree6`] (see `field_loads`).
    Field {
        /// The size at each point.
        value: &'a simplesim_core::CompiledMagnitude,
        /// The unit direction, or `None` along the normal.
        direction: Option<[f64; 3]>,
    },
}

/// Dunavant (1985) degree-4, 6-point rule on the reference triangle (area 1/2):
/// points in (L1, L2, L3), weights summing to 1/2.
pub(crate) fn tri_rule() -> [([f64; 3], f64); 6] {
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
}

/// Shape functions and their derivatives with respect to (s, t), where
/// L = (1 − s − t, s, t). Tri3: N = L. Tri6: corners L(2L − 1), mid-edge 4 L_a L_b on
/// edges (0,1), (1,2), (2,0).
pub(crate) fn tri_shape(nn: usize, l: &[f64; 3]) -> ([f64; 6], [[f64; 2]; 6]) {
    let mut n = [0.0; 6];
    let mut dl = [[0.0; 3]; 6]; // ∂N/∂L_m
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
        for (k, (a, b)) in [(0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
            n[3 + k] = 4.0 * l[a] * l[b];
            dl[3 + k][a] = 4.0 * l[b];
            dl[3 + k][b] = 4.0 * l[a];
        }
    }
    let mut d = [[0.0; 2]; 6];
    for i in 0..nn {
        d[i][0] = dl[i][1] - dl[i][0]; // ∂/∂s
        d[i][1] = dl[i][2] - dl[i][0]; // ∂/∂t
    }
    (n, d)
}

/// The nodes of a boundary triangle: its corners and, for Tet10, its mid-edge nodes
/// (edges 0-1, 1-2, 2-0).
pub(crate) fn tri_nodes(
    tri: &[usize; 3],
    edges: Option<&EdgeMap>,
) -> Result<Vec<usize>, SolveError> {
    let mut v = tri.to_vec();
    if let Some(map) = edges {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (p, q) = (tri[a].min(tri[b]), tri[a].max(tri[b]));
            let mid = map.get(&(p, q)).ok_or_else(|| {
                SolveError::Numerical(
                    "A boundary triangle has an edge that belongs to no element.".into(),
                )
            })?;
            v.push(*mid);
        }
    }
    Ok(v)
}

/// Adds the consistent nodal forces of `load` over `tris` to `f` (3 entries per node).
/// For [`FaceLoad::Vector`] and [`FaceLoad::Normal`] the force is spread over the
/// triangles in proportion to area. Returns the total area (mm²).
pub(crate) fn add_face_load(
    nodes: &[Point],
    tris: &[[usize; 3]],
    edges: Option<&EdgeMap>,
    load: FaceLoad,
    f: &mut [f64],
) -> Result<f64, SolveError> {
    let nn = if edges.is_some() { 6 } else { 3 };
    let rule: Vec<([f64; 3], f64)> = match load {
        FaceLoad::Field { .. } => crate::field_loads::tri_rule_degree6(),
        _ => tri_rule().to_vec(),
    };
    // Per quadrature point: weight × N_i and the area vector, for one triangle.
    let eval = |tri_nodes: &[usize]| -> Vec<QuadPoint> {
        rule.iter()
            .map(|(l, w)| {
                let (n, d) = tri_shape(nn, l);
                let mut xs = [0.0; 3];
                let mut xt = [0.0; 3];
                let mut xq = [0.0; 3];
                for i in 0..nn {
                    for k in 0..3 {
                        xq[k] += n[i] * nodes[tri_nodes[i]][k];
                        xs[k] += d[i][0] * nodes[tri_nodes[i]][k];
                        xt[k] += d[i][1] * nodes[tri_nodes[i]][k];
                    }
                }
                let c = [
                    xs[1] * xt[2] - xs[2] * xt[1],
                    xs[2] * xt[0] - xs[0] * xt[2],
                    xs[0] * xt[1] - xs[1] * xt[0],
                ];
                (*w, n, c, xq)
            })
            .collect()
    };
    let mut prepared = Vec::with_capacity(tris.len());
    let mut area = 0.0;
    for tri in tris {
        let tn = tri_nodes(tri, edges)?;
        let pts = eval(&tn);
        for (w, _, c, _) in &pts {
            area += w * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        }
        prepared.push((tn, pts));
    }
    if area <= 0.0 || !area.is_finite() {
        return Err(SolveError::Numerical("A loaded face has no area.".into()));
    }
    // Torque: J = ∫ |r|² dA with the same rule as the forces below.
    let mut polar_j = 0.0;
    if let FaceLoad::Torque { origin, axis, .. } = load {
        for (_, pts) in &prepared {
            for (w, _, c, x) in pts {
                let cl = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
                polar_j += w * cl * perp_offset(*x, origin, axis).1;
            }
        }
        if polar_j <= 0.0 || !polar_j.is_finite() {
            return Err(SolveError::Numerical(
                "A torque needs faces that are away from its axis.".into(),
            ));
        }
    }
    for (tn, pts) in &prepared {
        for (w, n, c, x) in pts {
            let cl = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            // Force per unit of the area vector c (N per mm², signed):
            // traction t = (that) · c/|c|; force = w N t |c|.
            let per_c: [f64; 3] = match load {
                // pushes into the face like a pressure: −q c; along d: q d |c|
                FaceLoad::Field { value, direction } => {
                    let q = crate::field_loads::value_at(value, *x)?;
                    match direction {
                        None => std::array::from_fn(|k| -q * c[k]),
                        Some(d) => std::array::from_fn(|k| q * d[k] * cl),
                    }
                }
                // uniform traction F/A: force = w N (F/A) |c|
                FaceLoad::Vector(v) => std::array::from_fn(|k| v[k] / area * cl),
                // pushes into the face: traction = −(mag/A) n, so force = −w N (mag/A) c
                FaceLoad::Normal(m) => std::array::from_fn(|k| -m / area * c[k]),
                FaceLoad::Pressure(p) => std::array::from_fn(|k| -p * c[k]),
                // traction T (a × r)/J times |c|; a × r = a × (x − origin)
                FaceLoad::Torque {
                    origin,
                    axis,
                    value,
                } => {
                    let (r, _) = perp_offset(*x, origin, axis);
                    let ar = [
                        axis[1] * r[2] - axis[2] * r[1],
                        axis[2] * r[0] - axis[0] * r[2],
                        axis[0] * r[1] - axis[1] * r[0],
                    ];
                    std::array::from_fn(|k| value / polar_j * ar[k] * cl)
                }
            };
            for i in 0..nn {
                for k in 0..3 {
                    f[3 * tn[i] + k] += w * n[i] * per_c[k];
                }
            }
        }
    }
    Ok(area)
}

/// Adds the consistent nodal forces of a uniform body force per unit volume `b`
/// (N/mm³; for gravity b = ρ a, ρ in t/mm³ and a in mm/s²) over every element:
/// f_i = ∫ N_i b dV (Zienkiewicz & Taylor, 7th ed., ch. 2, "body forces"; ch. 9 for the
/// isoparametric volume element dV = det J dξ dη dζ). `conn` holds `nn` nodes per element
/// (corners, then mid-edge nodes). For a straight Tet4 this is b V / 4 per corner; for a
/// straight Tet10 the corners get −b V / 20 and the mid-edges b V / 5 (Zienkiewicz &
/// Taylor, ch. 9; Cook et al., *Concepts and Applications of Finite Element Analysis*,
/// 4th ed., consistent nodal loads of the quadratic tetrahedron). A curved Tet10 has
/// N_i det J of degree 5, so the integral uses a 4 x 4 x 4 Gauss–Legendre rule on the
/// collapsed (Duffy) cube, exact to degree 7 after the collapse's Jacobian (Stroud,
/// *Approximate Calculation of Multiple Integrals*, 1971, conical product rules). The
/// nodes of Gauss–Legendre n = 4 are ±0.3399810435848563, ±0.8611363115940526 with
/// weights 0.6521451548625461 and 0.3478548451374539 (Abramowitz & Stegun table 25.4).
/// Returns the volume (mm³).
pub(crate) fn add_body_force(
    nodes: &[Point],
    conn: &[usize],
    nn: usize,
    b: [f64; 3],
    f: &mut [f64],
) -> Result<f64, SolveError> {
    const GP: [(f64, f64); 4] = [
        (-0.861_136_311_594_052_6, 0.347_854_845_137_453_9),
        (-0.339_981_043_584_856_3, 0.652_145_154_862_546_1),
        (0.339_981_043_584_856_3, 0.652_145_154_862_546_1),
        (0.861_136_311_594_052_6, 0.347_854_845_137_453_9),
    ];
    // (volume coordinates, weight incl. dV factors) of the rule on the reference tet.
    let mut rule: Vec<([f64; 4], f64)> = Vec::new();
    if nn == 4 {
        rule.push(([0.25; 4], 1.0 / 6.0));
    } else {
        // x = u, y = v (1 − u), z = w (1 − u)(1 − v); dx dy dz = (1 − u)² (1 − v) du dv dw.
        for (gu, wu) in GP {
            let u = 0.5 * (gu + 1.0);
            for (gv, wv) in GP {
                let v = 0.5 * (gv + 1.0);
                for (gw, ww) in GP {
                    let w = 0.5 * (gw + 1.0);
                    let (x, y, z) = (u, v * (1.0 - u), w * (1.0 - u) * (1.0 - v));
                    rule.push((
                        [1.0 - x - y - z, x, y, z],
                        0.125 * wu * wv * ww * (1.0 - u) * (1.0 - u) * (1.0 - v),
                    ));
                }
            }
        }
    }
    let mut volume = 0.0;
    for el in conn.chunks_exact(nn) {
        let mut x = [[0.0; 3]; MAX_NN];
        for (i, &n) in el.iter().enumerate() {
            x[i] = nodes[n];
        }
        for (l, w) in &rule {
            let (det, _) = element::gradients(nn, &x, l).ok_or_else(|| {
                SolveError::Numerical(
                    "An element is inverted, so its weight cannot be found.".into(),
                )
            })?;
            let n = element::shape_values(nn, l);
            volume += w * det;
            for (i, &node) in el.iter().enumerate() {
                for k in 0..3 {
                    f[3 * node + k] += w * det * n[i] * b[k];
                }
            }
        }
    }
    Ok(volume)
}

/// Adds the consistent nodal forces of a body force per unit volume that changes with
/// position, `b(x)` (N/mm³, x the global point), over every element: f_i = ∫ N_i b(x) dV
/// (Zienkiewicz & Taylor, 7th ed., ch. 2, "body forces"), evaluated at the points of
/// [`crate::field_loads::tet_rule_degree5`] for Tet4 and Tet10 alike, so a linear b (the
/// centrifugal load) is integrated exactly on straight elements. Returns the volume
/// (mm³).
pub(crate) fn add_body_force_field(
    nodes: &[Point],
    conn: &[usize],
    nn: usize,
    b: &dyn Fn([f64; 3]) -> [f64; 3],
    f: &mut [f64],
) -> Result<f64, SolveError> {
    let rule = crate::field_loads::tet_rule_degree5();
    let mut volume = 0.0;
    for el in conn.chunks_exact(nn) {
        let mut x = [[0.0; 3]; MAX_NN];
        for (i, &n) in el.iter().enumerate() {
            x[i] = nodes[n];
        }
        for (l, w) in &rule {
            let (det, _) = element::gradients(nn, &x, l).ok_or_else(|| {
                SolveError::Numerical(
                    "An element is inverted, so its weight cannot be found.".into(),
                )
            })?;
            let n = element::shape_values(nn, l);
            let mut xq = [0.0; 3];
            for i in 0..nn {
                for k in 0..3 {
                    xq[k] += n[i] * x[i][k];
                }
            }
            let bq = b(xq);
            volume += w * det;
            for (i, &node) in el.iter().enumerate() {
                for k in 0..3 {
                    f[3 * node + k] += w * det * n[i] * bq[k];
                }
            }
        }
    }
    Ok(volume)
}

/// The offset of `x` from the axis (perpendicular to the unit direction `axis`) and its
/// squared length.
pub(crate) fn perp_offset(x: [f64; 3], origin: [f64; 3], axis: [f64; 3]) -> ([f64; 3], f64) {
    let d = [x[0] - origin[0], x[1] - origin[1], x[2] - origin[2]];
    let along = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
    let r = [
        d[0] - along * axis[0],
        d[1] - along * axis[1],
        d[2] - along * axis[2],
    ];
    (r, r[0] * r[0] + r[1] * r[1] + r[2] * r[2])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    type V = [f64; 3];

    fn cross(a: V, b: V) -> V {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    fn dot(a: V, b: V) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    /// A 10 x 10 mm square centred on `c`, in the plane with unit normal `n` (given by two
    /// in-plane unit vectors `u`, `v`), cut into 4 triangles around the centre. With
    /// `quadratic` the mid-edge nodes are added (Tri6).
    fn square(c: V, u: V, v: V, quadratic: bool) -> (Vec<V>, Vec<[usize; 3]>, Option<EdgeMap>) {
        let at = |a: f64, b: f64| -> V { std::array::from_fn(|k| c[k] + a * u[k] + b * v[k]) };
        let mut nodes = vec![
            at(0.0, 0.0),
            at(5.0, -5.0),
            at(5.0, 5.0),
            at(-5.0, 5.0),
            at(-5.0, -5.0),
        ];
        let tris = vec![[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 1]];
        if !quadratic {
            return (nodes, tris, None);
        }
        let mut map = EdgeMap::new();
        for t in &tris {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (p, q) = (t[a].min(t[b]), t[a].max(t[b]));
                map.entry((p, q)).or_insert_with(|| {
                    let m = std::array::from_fn(|k| 0.5 * (nodes[p][k] + nodes[q][k]));
                    nodes.push(m);
                    nodes.len() - 1
                });
            }
        }
        (nodes, tris, Some(map))
    }

    /// The loads of a torque T about an off-origin, tilted axis through the square's
    /// centre: zero resultant (1e-10 T / R) and moment about the axis equal to T
    /// (1e-10 relative), for Tri3 and Tri6.
    #[test]
    fn torque_is_a_pure_couple() {
        // Tilted plane: rotate the frame (x, y, z) by 30 deg about Z, then 20 deg about X.
        let (s3, c3) = 30.0_f64.to_radians().sin_cos();
        let (s2, c2) = 20.0_f64.to_radians().sin_cos();
        let u = [c3, c2 * s3, s2 * s3];
        let v = [-s3, c2 * c3, s2 * c3];
        let axis = cross(u, v); // plane normal; the axis is perpendicular to the plane
        let centre = [12.0, -7.0, 30.0];
        let t = 123_456.0;
        for quadratic in [false, true] {
            let (nodes, tris, edges) = square(centre, u, v, quadratic);
            let mut f = vec![0.0; 3 * nodes.len()];
            // Origin elsewhere on the axis, to prove only the line matters.
            let origin: V = std::array::from_fn(|k| centre[k] + 40.0 * axis[k]);
            add_face_load(
                &nodes,
                &tris,
                edges.as_ref(),
                FaceLoad::Torque {
                    origin,
                    axis,
                    value: t,
                },
                &mut f,
            )
            .unwrap();
            let mut force = [0.0; 3];
            let mut moment = 0.0;
            for (i, x) in nodes.iter().enumerate() {
                let fi = [f[3 * i], f[3 * i + 1], f[3 * i + 2]];
                for k in 0..3 {
                    force[k] += fi[k];
                }
                let d: V = std::array::from_fn(|k| x[k] - origin[k]);
                moment += dot(cross(d, fi), axis);
            }
            let radius = 5.0 * 2.0_f64.sqrt();
            for k in 0..3 {
                assert!(force[k].abs() < 1e-10 * t / radius, "force {force:?}");
            }
            assert!((moment - t).abs() < 1e-10 * t, "moment {moment} vs {t}");
        }
    }

    /// Mono-variable polynomial (coefficients, lowest power first) product.
    fn pmul(a: &[f64], b: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; a.len() + b.len() - 1];
        for (i, x) in a.iter().enumerate() {
            for (j, y) in b.iter().enumerate() {
                out[i + j] += x * y;
            }
        }
        out
    }

    fn factorial(n: usize) -> f64 {
        (1..=n).map(|i| i as f64).product()
    }

    /// Integral over the unit tetrahedron of the product of three one-variable polynomials
    /// in X, Y, Z, from the exact monomial formula
    /// int X^p Y^q Z^r dV = p! q! r! / (p + q + r + 3)! (Eisenberg & Malvern, "On finite
    /// element integration in natural co-ordinates", Int. J. Numer. Meth. Eng. 7, 1973).
    fn tet_integral(px: &[f64], py: &[f64], pz: &[f64]) -> f64 {
        let mut sum = 0.0;
        for (p, cx) in px.iter().enumerate() {
            for (q, cy) in py.iter().enumerate() {
                for (r, cz) in pz.iter().enumerate() {
                    sum += cx * cy * cz * factorial(p) * factorial(q) * factorial(r)
                        / factorial(p + q + r + 3);
                }
            }
        }
        sum
    }

    /// A Tet10 whose nodes are the exact image of the unit tetrahedron under the quadratic
    /// map x_k = X_k (1 + c_k X_k) (so a curved element whose Jacobian is
    /// det = prod (1 + 2 c_k X_k), of degree 3). The isoparametric element reproduces a
    /// quadratic map exactly, so the true volume and moments are known in closed form.
    /// The nodal forces of a body force e_k must give: sum f = V and sum f x_k =
    /// int x_k dV, both to 1e-12 (the integrand N det is of degree 5).
    #[test]
    fn curved_tet10_body_force_moments_are_exact() {
        let c = [0.3, -0.2, 0.25];
        let map = |p: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| p[k] * (1.0 + c[k] * p[k])) };
        let mut xs: Vec<[f64; 3]> = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        for [a, b] in simplesim_core::run::TET_EDGES {
            let m = std::array::from_fn(|k| 0.5 * (xs[a][k] + xs[b][k]));
            xs.push(m);
        }
        let nodes: Vec<[f64; 3]> = xs.iter().map(|&p| map(p)).collect();
        let conn: Vec<usize> = (0..10).collect();
        // d_k = 1 + 2 c_k t; g_k = t (1 + c_k t)
        let d: Vec<Vec<f64>> = c.iter().map(|ck| vec![1.0, 2.0 * ck]).collect();
        let g: Vec<Vec<f64>> = c.iter().map(|ck| vec![0.0, 1.0, *ck]).collect();
        let volume = tet_integral(&d[0], &d[1], &d[2]);
        for k in 0..3 {
            let mut b = [0.0; 3];
            b[k] = 1.0;
            let mut f = vec![0.0; 30];
            let v = add_body_force(&nodes, &conn, 10, b, &mut f).unwrap();
            assert!(
                (v - volume).abs() < 1e-12 * volume,
                "volume {v} vs {volume}"
            );
            let total: f64 = (0..10).map(|i| f[3 * i + k]).sum();
            assert!((total - volume).abs() < 1e-12 * volume);
            let moment: f64 = (0..10).map(|i| f[3 * i + k] * nodes[i][k]).sum();
            let mut polys = [d[0].clone(), d[1].clone(), d[2].clone()];
            polys[k] = pmul(&g[k], &d[k]);
            let want = tet_integral(&polys[0], &polys[1], &polys[2]);
            assert!(
                (moment - want).abs() < 1e-12,
                "direction {k}: moment {moment} vs {want}"
            );
        }
    }

    /// Straight tetrahedra: Tet4 gives V/4 per corner; Tet10 gives -V/20 per corner and
    /// V/5 per mid-edge node (Zienkiewicz & Taylor, ch. 9).
    #[test]
    fn straight_elements_have_the_textbook_nodal_weights() {
        let mut xs: Vec<[f64; 3]> = vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 3.0, 0.0],
            [0.5, 0.5, 4.0],
        ];
        let v = 2.0 * 3.0 * 4.0 / 6.0;
        let mut f4 = vec![0.0; 12];
        add_body_force(&xs, &[0, 1, 2, 3], 4, [0.0, 0.0, 1.0], &mut f4).unwrap();
        for i in 0..4 {
            assert!((f4[3 * i + 2] - v / 4.0).abs() < 1e-13);
        }
        for [a, b] in simplesim_core::run::TET_EDGES {
            let m = std::array::from_fn(|k| 0.5 * (xs[a][k] + xs[b][k]));
            xs.push(m);
        }
        let conn: Vec<usize> = (0..10).collect();
        let mut f10 = vec![0.0; 30];
        add_body_force(&xs, &conn, 10, [0.0, 0.0, 1.0], &mut f10).unwrap();
        for i in 0..4 {
            assert!((f10[3 * i + 2] + v / 20.0).abs() < 1e-13, "corner {i}");
        }
        for i in 4..10 {
            assert!((f10[3 * i + 2] - v / 5.0).abs() < 1e-13, "mid {i}");
        }
    }
}
