//! Reading a result at a point: find the element that contains the point and interpolate
//! the nodal field with that element's shape functions.
//!
//! Tet4 uses the linear shape functions; Tet10 the quadratic ones, evaluated on the
//! curved element (Newton iteration on the isoparametric map), so a point on a curved
//! CAD face is found accurately. Shape functions: Zienkiewicz & Taylor, *The Finite
//! Element Method*, 7th ed., vol. 1, section 9.10 (tetrahedron in volume coordinates).

use simplesim_core::run::{FeMesh, TET_EDGES};

/// Where a point sits in the mesh: an element and its volume (barycentric) coordinates
/// `L0..L3` (they add up to 1; a negative value means the point is slightly outside).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// Index into `mesh.tets`.
    pub element: usize,
    /// Volume coordinates of the point in that element.
    pub bary: [f64; 4],
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Volume coordinates of `p` in the straight-edged tetrahedron `corners`, or `None` for a
/// flat (zero-volume) element.
fn linear_bary(corners: [[f64; 3]; 4], p: [f64; 3]) -> Option<[f64; 4]> {
    let e1 = sub(corners[1], corners[0]);
    let e2 = sub(corners[2], corners[0]);
    let e3 = sub(corners[3], corners[0]);
    let d = sub(p, corners[0]);
    let det = dot(e1, cross(e2, e3));
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let l1 = dot(d, cross(e2, e3)) / det;
    let l2 = dot(e1, cross(d, e3)) / det;
    let l3 = dot(e1, cross(e2, d)) / det;
    Some([1.0 - l1 - l2 - l3, l1, l2, l3])
}

/// Finds the element containing `p`.
///
/// Among all elements whose straight-edged volume coordinates are all at least `-tol`
/// the one the point lies deepest inside is taken (so a point on a shared face gives one
/// of the two elements, and a point on the outer surface works with a small `tol` such as
/// 1e-6). For Tet10 the coordinates are then refined on the curved element.
/// `None` when no element is close enough.
pub fn locate(mesh: &FeMesh, p: [f64; 3], tol: f64) -> Option<Found> {
    let mut best: Option<(usize, [f64; 4], f64)> = None;
    for (e, t) in mesh.tets.iter().enumerate() {
        let corners = [
            mesh.nodes[t[0]],
            mesh.nodes[t[1]],
            mesh.nodes[t[2]],
            mesh.nodes[t[3]],
        ];
        let Some(l) = linear_bary(corners, p) else {
            continue;
        };
        let m = l.iter().copied().fold(f64::INFINITY, f64::min);
        if m >= -tol && best.is_none_or(|(_, _, bm)| m > bm) {
            best = Some((e, l, m));
        }
    }
    let (element, linear, _) = best?;
    let bary = if mesh.is_quadratic() {
        refine_quadratic(mesh, element, p, linear)?
    } else {
        linear
    };
    Some(Found { element, bary })
}

/// Tet10 shape functions at volume coordinates `l`, ordered like the element nodes:
/// 4 corners, then the mid-edge nodes in [`TET_EDGES`] order.
fn shape10(l: [f64; 4]) -> [f64; 10] {
    let mut n = [0.0; 10];
    for i in 0..4 {
        n[i] = l[i] * (2.0 * l[i] - 1.0);
    }
    for (k, [a, b]) in TET_EDGES.iter().enumerate() {
        n[4 + k] = 4.0 * l[*a] * l[*b];
    }
    n
}

/// Derivatives `dN_i / dL_j` of [`shape10`], treating the four coordinates as independent.
fn dshape10(l: [f64; 4]) -> [[f64; 4]; 10] {
    let mut d = [[0.0; 4]; 10];
    for i in 0..4 {
        d[i][i] = 4.0 * l[i] - 1.0;
    }
    for (k, [a, b]) in TET_EDGES.iter().enumerate() {
        d[4 + k][*a] = 4.0 * l[*b];
        d[4 + k][*b] = 4.0 * l[*a];
    }
    d
}

fn element_nodes10(mesh: &FeMesh, e: usize) -> [usize; 10] {
    let t = mesh.tets[e];
    let m = mesh.mid[e];
    [t[0], t[1], t[2], t[3], m[0], m[1], m[2], m[3], m[4], m[5]]
}

/// Newton iteration for the volume coordinates of `p` on the curved Tet10 `e`, starting
/// from the straight-edged coordinates. `None` when the Jacobian is singular or the
/// iteration does not converge: the caller reports that instead of guessing.
fn refine_quadratic(mesh: &FeMesh, e: usize, p: [f64; 3], start: [f64; 4]) -> Option<[f64; 4]> {
    let nodes = element_nodes10(mesh, e);
    let x: Vec<[f64; 3]> = nodes.iter().map(|&i| mesh.nodes[i]).collect();
    let mut l = start;
    for _ in 0..30 {
        let n = shape10(l);
        let dn = dshape10(l);
        let mut r = [0.0; 3];
        let mut jac = [[0.0; 3]; 3];
        for i in 0..10 {
            for c in 0..3 {
                r[c] += n[i] * x[i][c];
                for k in 0..3 {
                    // d/d(xi_k) with L0 = 1 - xi1 - xi2 - xi3.
                    jac[c][k] += (dn[i][k + 1] - dn[i][0]) * x[i][c];
                }
            }
        }
        let res = sub(p, r);
        let scale = x
            .iter()
            .map(|q| dot(sub(*q, x[0]), sub(*q, x[0])))
            .fold(0.0_f64, f64::max)
            .sqrt()
            .max(f64::MIN_POSITIVE);
        if dot(res, res).sqrt() <= 1e-13 * scale {
            return Some(l);
        }
        let dxi = solve3(jac, res)?;
        l = [
            l[0] - dxi[0] - dxi[1] - dxi[2],
            l[1] + dxi[0],
            l[2] + dxi[1],
            l[3] + dxi[2],
        ];
        if l.iter().any(|v| !v.is_finite() || v.abs() > 10.0) {
            return None;
        }
    }
    None
}

/// Solves the 3 x 3 system `a x = b` by Cramer's rule; `None` when singular.
fn solve3(a: [[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    let col = |c: usize| [a[0][c], a[1][c], a[2][c]];
    let det = dot(col(0), cross(col(1), col(2)));
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    Some([
        dot(b, cross(col(1), col(2))) / det,
        dot(col(0), cross(b, col(2))) / det,
        dot(col(0), cross(col(1), b)) / det,
    ])
}

/// The nodes of the element at `loc` with their shape-function values: 4 for Tet4, 10 for
/// Tet10. Interpolating a nodal field is `sum(weight * field[node])`.
pub fn weights(mesh: &FeMesh, loc: Found) -> Vec<(usize, f64)> {
    if mesh.is_quadratic() {
        let nodes = element_nodes10(mesh, loc.element);
        let n = shape10(loc.bary);
        nodes.iter().copied().zip(n).collect()
    } else {
        mesh.tets[loc.element]
            .iter()
            .copied()
            .zip(loc.bary)
            .collect()
    }
}

/// The value of a nodal field at `p`: `field(node)` is the node's value. `None` when `p`
/// is not inside the mesh (within `tol`, see [`locate`]).
pub fn sample(mesh: &FeMesh, p: [f64; 3], tol: f64, field: impl Fn(usize) -> f64) -> Option<f64> {
    let loc = locate(mesh, p, tol)?;
    Some(weights(mesh, loc).iter().map(|(i, w)| w * field(*i)).sum())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use approx::assert_abs_diff_eq;

    /// One tetrahedron with corners (0,0,0), (2,0,0), (0,3,0), (0,0,4) (mm).
    fn tet4() -> FeMesh {
        FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [0.0, 3.0, 0.0],
                [0.0, 0.0, 4.0],
            ],
            tets: vec![[0, 1, 2, 3]],
            mid: vec![],
            face_tris: Default::default(),
            notes: Vec::new(),
            ..Default::default()
        }
    }

    /// The same tetrahedron with straight edges and mid-edge nodes at the edge centres.
    fn tet10() -> FeMesh {
        let mut m = tet4();
        let mut mid = [0usize; 6];
        for (k, [a, b]) in TET_EDGES.iter().enumerate() {
            let p = std::array::from_fn(|c| 0.5 * (m.nodes[*a][c] + m.nodes[*b][c]));
            m.nodes.push(p);
            mid[k] = m.nodes.len() - 1;
        }
        m.mid = vec![mid];
        m
    }

    fn linear(p: [f64; 3]) -> f64 {
        3.0 + 2.0 * p[0] - 5.0 * p[1] + 0.5 * p[2]
    }

    fn quadratic(p: [f64; 3]) -> f64 {
        1.0 + p[0] * p[0] - 2.0 * p[0] * p[1] + 3.0 * p[2] * p[2] + p[1] * p[2] + p[1]
    }

    #[test]
    fn tet4_reproduces_a_linear_field_exactly() {
        let m = tet4();
        for p in [
            [0.3, 0.4, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 1.0],
        ] {
            let v = sample(&m, p, 1e-9, |i| linear(m.nodes[i])).unwrap();
            assert_abs_diff_eq!(v, linear(p), epsilon = 1e-12);
        }
    }

    #[test]
    fn tet10_reproduces_a_quadratic_field_exactly() {
        let m = tet10();
        for p in [
            [0.3, 0.4, 0.5],
            [1.0, 0.0, 0.0],
            [0.2, 1.1, 0.0],
            [0.1, 0.1, 2.0],
        ] {
            let v = sample(&m, p, 1e-9, |i| quadratic(m.nodes[i])).unwrap();
            assert_abs_diff_eq!(v, quadratic(p), epsilon = 1e-11);
        }
    }

    #[test]
    fn points_outside_are_not_found_and_surface_points_are() {
        let m = tet4();
        assert!(locate(&m, [3.0, 3.0, 3.0], 1e-6).is_none());
        // On a face, with the round-off a surface point has.
        assert!(locate(&m, [0.5, 0.5, -1e-12], 1e-6).is_some());
        assert!(locate(&m, [0.5, 0.5, -0.1], 1e-6).is_none());
    }

    /// A curved Tet10: one mid-edge node pushed off the straight line. The coordinate
    /// field `x` interpolates to the point itself only if the curved element was located
    /// exactly (isoparametric map: x = sum N_i x_i).
    #[test]
    fn curved_tet10_is_located_exactly() {
        let mut m = tet10();
        m.nodes[m.mid[0][0]][0] += 0.2; // edge 0-1 bulges along +x
        m.nodes[m.mid[0][3]][1] -= 0.15; // edge 0-3
        for p in [[0.4, 0.5, 0.6], [0.3, 0.2, 0.1], [0.9, 0.3, 0.2]] {
            for c in 0..3 {
                let loc = locate(&m, p, 1e-6).unwrap();
                let v: f64 = weights(&m, loc)
                    .iter()
                    .map(|(i, w)| w * m.nodes[*i][c])
                    .sum();
                assert_abs_diff_eq!(v, p[c], epsilon = 1e-10);
            }
        }
    }

    /// A singular map is reported (as `None`), not replaced by a guess.
    #[test]
    fn a_singular_system_has_no_answer() {
        assert!(solve3([[0.0; 3]; 3], [1.0, 2.0, 3.0]).is_none());
        let id = [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 4.0]];
        assert_eq!(solve3(id, [1.0, 2.0, 4.0]), Some([1.0, 1.0, 1.0]));
    }

    #[test]
    fn the_deepest_element_is_chosen_at_a_shared_face() {
        // Two tets sharing the face 1-2-3.
        let m = FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
            ],
            tets: vec![[0, 1, 2, 3], [1, 2, 3, 4]],
            mid: vec![],
            face_tris: Default::default(),
            notes: Vec::new(),
            ..Default::default()
        };
        let inside_first = locate(&m, [0.1, 0.1, 0.1], 1e-9).unwrap();
        assert_eq!(inside_first.element, 0);
        let inside_second = locate(&m, [0.6, 0.6, 0.6], 1e-9).unwrap();
        assert_eq!(inside_second.element, 1);
    }
}
