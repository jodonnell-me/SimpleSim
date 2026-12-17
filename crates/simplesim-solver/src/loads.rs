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
use simplesim_core::run::Point;
use std::collections::HashMap;

/// Edge (sorted node pair) → mid-edge node, from the tetrahedra of a Tet10 mesh.
pub(crate) type EdgeMap = HashMap<(usize, usize), usize>;

/// What is applied to a set of triangles.
#[derive(Clone, Copy)]
pub(crate) enum FaceLoad {
    /// A force vector (N) spread uniformly over the triangles.
    Vector([f64; 3]),
    /// A force (N) along the face normal; positive pushes into the face.
    Normal(f64),
    /// A pressure (MPa); positive pushes into the face.
    Pressure(f64),
}

/// Dunavant (1985) degree-4, 6-point rule on the reference triangle (area 1/2):
/// points in (L1, L2, L3), weights summing to 1/2.
fn tri_rule() -> [([f64; 3], f64); 6] {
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
fn tri_shape(nn: usize, l: &[f64; 3]) -> ([f64; 6], [[f64; 2]; 6]) {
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
    let rule = tri_rule();
    // Per quadrature point: weight × N_i and the area vector, for one triangle.
    let eval = |tri_nodes: &[usize]| -> Vec<(f64, [f64; 6], [f64; 3])> {
        rule.iter()
            .map(|(l, w)| {
                let (n, d) = tri_shape(nn, l);
                let mut xs = [0.0; 3];
                let mut xt = [0.0; 3];
                for i in 0..nn {
                    for k in 0..3 {
                        xs[k] += d[i][0] * nodes[tri_nodes[i]][k];
                        xt[k] += d[i][1] * nodes[tri_nodes[i]][k];
                    }
                }
                let c = [
                    xs[1] * xt[2] - xs[2] * xt[1],
                    xs[2] * xt[0] - xs[0] * xt[2],
                    xs[0] * xt[1] - xs[1] * xt[0],
                ];
                (*w, n, c)
            })
            .collect()
    };
    let mut prepared = Vec::with_capacity(tris.len());
    let mut area = 0.0;
    for tri in tris {
        let tn = tri_nodes(tri, edges)?;
        let pts = eval(&tn);
        for (w, _, c) in &pts {
            area += w * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        }
        prepared.push((tn, pts));
    }
    if area <= 0.0 || !area.is_finite() {
        return Err(SolveError::Numerical("A loaded face has no area.".into()));
    }
    for (tn, pts) in &prepared {
        for (w, n, c) in pts {
            let cl = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            // Force per unit of the area vector c (N per mm², signed):
            // traction t = (that) · c/|c|; force = w N t |c|.
            let per_c: [f64; 3] = match load {
                // uniform traction F/A: force = w N (F/A) |c|
                FaceLoad::Vector(v) => std::array::from_fn(|k| v[k] / area * cl),
                // pushes into the face: traction = −(mag/A) n, so force = −w N (mag/A) c
                FaceLoad::Normal(m) => std::array::from_fn(|k| -m / area * c[k]),
                FaceLoad::Pressure(p) => std::array::from_fn(|k| -p * c[k]),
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
