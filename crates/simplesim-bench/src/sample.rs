//! Reading a result at a point: find the element that contains the point and interpolate
//! the nodal field with that element's shape functions.
//!
//! Tet4 uses the linear shape functions; Tet10 the quadratic ones, evaluated on the
//! curved element (Newton iteration on the isoparametric map), so a point on a curved
//! CAD face is found accurately. Shape functions: Zienkiewicz & Taylor, *The Finite
//! Element Method*, 7th ed., vol. 1, section 9.10 (tetrahedron in volume coordinates).

use simplesim_core::run::{FeMesh, TET_EDGES};

/// Where a point sits in the mesh: an element and its volume (barycentric) coordinates
/// `L0..L3` (they add up to 1; a negative value means the point is slightly outside). In
/// a 2D mesh and on a shell the element is a triangle, only `L0..L2` are used and `L3` is 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// Index into `mesh.tets` (`mesh.tris` for a 2D mesh, `mesh.shells.tris` for a shell).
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
    if mesh.is_2d() {
        return locate_2d(mesh, p, tol);
    }
    if mesh.tets.is_empty() {
        return locate_on_shell(mesh, p, tol);
    }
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

/// Barycentric coordinates of the local point `q` in the straight-edged triangle with
/// local corners `c`; `None` for a degenerate triangle.
fn tri_bary(c: [[f64; 2]; 3], q: [f64; 2]) -> Option<[f64; 3]> {
    let det = (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1]);
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let l1 =
        ((q[0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (q[1] - c[0][1])) / det;
    let l2 =
        ((c[1][0] - c[0][0]) * (q[1] - c[0][1]) - (q[0] - c[0][0]) * (c[1][1] - c[0][1])) / det;
    Some([1.0 - l1 - l2, l1, l2])
}

/// Tri6 shape functions at area coordinates `l`: 3 corners, then the mid-edge nodes of
/// edges (0,1), (1,2), (2,0) (Zienkiewicz & Taylor, *The Finite Element Method*, 7th ed.,
/// vol. 1, section 8.5: six-node triangle).
fn shape6(l: [f64; 3]) -> [f64; 6] {
    [
        l[0] * (2.0 * l[0] - 1.0),
        l[1] * (2.0 * l[1] - 1.0),
        l[2] * (2.0 * l[2] - 1.0),
        4.0 * l[0] * l[1],
        4.0 * l[1] * l[2],
        4.0 * l[2] * l[0],
    ]
}

/// Derivatives `dN_i / dL_j` of [`shape6`], treating the three coordinates as independent.
fn dshape6(l: [f64; 3]) -> [[f64; 3]; 6] {
    [
        [4.0 * l[0] - 1.0, 0.0, 0.0],
        [0.0, 4.0 * l[1] - 1.0, 0.0],
        [0.0, 0.0, 4.0 * l[2] - 1.0],
        [4.0 * l[1], 4.0 * l[0], 0.0],
        [0.0, 4.0 * l[2], 4.0 * l[1]],
        [4.0 * l[2], 0.0, 4.0 * l[0]],
    ]
}

/// Finds the triangle of a 2D mesh containing `p` (projected onto the section plane): the
/// one the point lies deepest inside, among those with all area coordinates at least
/// `-tol`; for Tri6 the coordinates are then refined on the curved element.
fn locate_2d(mesh: &FeMesh, p: [f64; 3], tol: f64) -> Option<Found> {
    let frame = mesh.plane?;
    let q = frame.to_local(p);
    let mut best: Option<(usize, [f64; 3], f64)> = None;
    for (e, t) in mesh.tris.iter().enumerate() {
        let c = t.map(|i| frame.to_local(mesh.nodes[i]));
        let Some(l) = tri_bary(c, q) else {
            continue;
        };
        let m = l.iter().copied().fold(f64::INFINITY, f64::min);
        if m >= -tol && best.is_none_or(|(_, _, bm)| m > bm) {
            best = Some((e, l, m));
        }
    }
    let (element, linear, _) = best?;
    let l = if mesh.is_quadratic() {
        refine_quadratic_2d(mesh, element, q, linear)?
    } else {
        linear
    };
    Some(Found {
        element,
        bary: [l[0], l[1], l[2], 0.0],
    })
}

/// Newton iteration for the area coordinates of the local point `q` on the curved Tri6
/// `e`, from the straight-edged coordinates. `None` when it does not converge.
fn refine_quadratic_2d(mesh: &FeMesh, e: usize, q: [f64; 2], start: [f64; 3]) -> Option<[f64; 3]> {
    let t = mesh.tris[e];
    let m = mesh.tri_mid[e];
    let ids = [t[0], t[1], t[2], m[0], m[1], m[2]];
    let frame = mesh.plane?;
    let x: Vec<[f64; 2]> = ids.iter().map(|&i| frame.to_local(mesh.nodes[i])).collect();
    let scale = x
        .iter()
        .map(|a| (a[0] - x[0][0]).hypot(a[1] - x[0][1]))
        .fold(0.0_f64, f64::max)
        .max(f64::MIN_POSITIVE);
    let mut l = start;
    for _ in 0..30 {
        let n = shape6(l);
        let dn = dshape6(l);
        let mut r = [0.0; 2];
        let mut jac = [[0.0; 2]; 2];
        for i in 0..6 {
            for c in 0..2 {
                r[c] += n[i] * x[i][c];
                for k in 0..2 {
                    // d/d(xi_k) with L0 = 1 - xi1 - xi2.
                    jac[c][k] += (dn[i][k + 1] - dn[i][0]) * x[i][c];
                }
            }
        }
        let res = [q[0] - r[0], q[1] - r[1]];
        if res[0].hypot(res[1]) <= 1e-13 * scale {
            return Some(l);
        }
        let det = jac[0][0] * jac[1][1] - jac[0][1] * jac[1][0];
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let d0 = (res[0] * jac[1][1] - jac[0][1] * res[1]) / det;
        let d1 = (jac[0][0] * res[1] - res[0] * jac[1][0]) / det;
        l = [l[0] - d0 - d1, l[1] + d0, l[2] + d1];
        if l.iter().any(|v| !v.is_finite() || v.abs() > 10.0) {
            return None;
        }
    }
    None
}

/// The place on a shell nearest to `p`, if it is within `tol` element sizes of it. By the
/// Gauss-Newton method on the curved element: the smallest |x(L) − p|², with x'(L) for the slope.
fn locate_on_shell(mesh: &FeMesh, p: [f64; 3], tol: f64) -> Option<Found> {
    let shells = &mesh.shells;
    let mut best: Option<(f64, f64, Found)> = None;
    for (element, t) in shells.tris.iter().enumerate() {
        let corners = t.map(|n| mesh.nodes[n]);
        let size = (0..3)
            .map(|k| sub(corners[(k + 1) % 3], corners[k]))
            .map(|d| dot(d, d).sqrt())
            .fold(0.0, f64::max);
        let far = sub(p, corners[0]);
        if dot(far, far).sqrt() > 2.0 * size {
            continue;
        }
        let nodes: Vec<[f64; 3]> = (shells.nodes_of(element).iter())
            .map(|n| mesh.nodes[*n])
            .collect();
        let mut l = [1.0 / 3.0; 3];
        let mut off = [0.0; 3];
        for _ in 0..30 {
            let (n, dn) = if nodes.len() == 6 {
                (shape6(l).to_vec(), dshape6(l).to_vec())
            } else {
                let one = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
                (l.to_vec(), one.to_vec())
            };
            // Along L1 and L2, with L0 = 1 - L1 - L2.
            let mut slope = [[0.0; 3]; 2];
            off = p;
            for ((x, n), dn) in nodes.iter().zip(n).zip(dn) {
                for c in 0..3 {
                    off[c] -= n * x[c];
                    (0..2).for_each(|k| slope[k][c] += (dn[k + 1] - dn[0]) * x[c]);
                }
            }
            let [a, b, c] = [
                dot(slope[0], slope[0]),
                dot(slope[0], slope[1]),
                dot(slope[1], slope[1]),
            ];
            let (r, s) = (dot(slope[0], off), dot(slope[1], off));
            let det = a * c - b * b;
            if det <= 0.0 || !det.is_finite() {
                break;
            }
            let step = [(c * r - b * s) / det, (a * s - b * r) / det];
            l = [l[0] - step[0] - step[1], l[1] + step[0], l[2] + step[1]];
            if step[0].abs() + step[1].abs() < 1e-13 {
                break;
            }
        }
        let inside = l.iter().copied().fold(f64::INFINITY, f64::min);
        let off = dot(off, off).sqrt() / size;
        if !(inside >= -tol && off <= tol) {
            continue;
        }
        // The nearest one, and of those that share the point the one it is deepest inside.
        let better = best.is_none_or(|(o, i, _)| off < o - 1e-9 || (off <= o + 1e-9 && inside > i));
        if better {
            let bary = [l[0], l[1], l[2], 0.0];
            best = Some((off, inside, Found { element, bary }));
        }
    }
    best.map(|b| b.2)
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
    if mesh.is_2d() {
        let t = mesh.tris[loc.element];
        let l = [loc.bary[0], loc.bary[1], loc.bary[2]];
        if mesh.is_quadratic() {
            let m = mesh.tri_mid[loc.element];
            let n = shape6(l);
            return [t[0], t[1], t[2], m[0], m[1], m[2]]
                .into_iter()
                .zip(n)
                .collect();
        }
        return t.into_iter().zip(l).collect();
    }
    if mesh.tets.is_empty() {
        let l = [loc.bary[0], loc.bary[1], loc.bary[2]];
        let nodes = mesh.shells.nodes_of(loc.element);
        return match nodes.len() {
            6 => nodes.into_iter().zip(shape6(l)).collect(),
            _ => nodes.into_iter().zip(l).collect(),
        };
    }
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

    /// A Tri6 on a plane tilted in space, with one curved edge: the coordinate field
    /// interpolates to the point itself only if the curved element was located exactly,
    /// and a quadratic field is reproduced exactly on the straight element.
    #[test]
    fn tri6_is_located_exactly_in_a_tilted_plane() {
        use simplesim_core::run::PlaneFrame;
        let frame = PlaneFrame {
            origin: [1.0, 2.0, 3.0],
            u: [0.6, 0.8, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let corners = [[0.0, 0.0], [4.0, 0.0], [0.0, 3.0]];
        let mut pts: Vec<[f64; 2]> = corners.to_vec();
        for [a, b] in [[0, 1], [1, 2], [2, 0]] {
            pts.push([
                0.5 * (corners[a][0] + corners[b][0]),
                0.5 * (corners[a][1] + corners[b][1]),
            ]);
        }
        let straight = FeMesh {
            nodes: pts.iter().map(|&q| frame.to_world(q)).collect(),
            tris: vec![[0, 1, 2]],
            tri_mid: vec![[3, 4, 5]],
            plane: Some(frame),
            ..Default::default()
        };
        let field = |q: [f64; 2]| 1.0 + q[0] * q[0] - 2.0 * q[0] * q[1] + 3.0 * q[1] * q[1] + q[1];
        for q in [[1.0, 0.5], [0.2, 1.1], [3.0, 0.2]] {
            let v = sample(&straight, frame.to_world(q), 1e-9, |i| {
                field(frame.to_local(straight.nodes[i]))
            })
            .unwrap();
            assert_abs_diff_eq!(v, field(q), epsilon = 1e-11);
        }
        // Push the mid-node of edge (0,1) off the line: the map is curved.
        let mut curved = straight.clone();
        curved.nodes[3] = frame.to_world([2.0, -0.2]);
        for q in [[2.0, 0.3], [1.0, 0.4]] {
            let p = frame.to_world(q);
            let loc = locate(&curved, p, 1e-6).unwrap();
            for c in 0..3 {
                let v: f64 = weights(&curved, loc)
                    .iter()
                    .map(|(i, w)| w * curved.nodes[*i][c])
                    .sum();
                assert_abs_diff_eq!(v, p[c], epsilon = 1e-10);
            }
        }
        // Outside the triangle: not found. Tri3 reproduces a linear field.
        assert!(locate(&straight, frame.to_world([5.0, 5.0]), 1e-6).is_none());
        let tri3 = FeMesh {
            tri_mid: vec![],
            nodes: straight.nodes[..3].to_vec(),
            ..straight.clone()
        };
        let lin = |q: [f64; 2]| 2.0 + 3.0 * q[0] - q[1];
        let v = sample(&tri3, frame.to_world([1.0, 1.0]), 1e-9, |i| {
            lin(frame.to_local(tri3.nodes[i]))
        })
        .unwrap();
        assert_abs_diff_eq!(v, lin([1.0, 1.0]), epsilon = 1e-12);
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
