//! Element quality of a finite element mesh: how far each element is from a regular one.
//!
//! Two numbers per element, both pure maths (no Gmsh needed):
//!
//! * **Aspect ratio** — `R / (3 r)` for a tetrahedron and `R / (2 r)` for a triangle, where
//!   `R` is the circumscribed and `r` the inscribed sphere (circle) radius. A regular
//!   element gives exactly 1; flat or sliver elements give large numbers; a degenerate
//!   element gives infinity. The factors 3 and 2 are the ratio `R / r` of a regular
//!   tetrahedron and triangle. The formulas are the usual textbook ones for the
//!   circumradius and inradius of a simplex (volume and face areas for the inradius);
//!   to be checked against a reference such as the Verdict library report (SAND2007-2853)
//!   — not read from the cloud session.
//! * **Scaled Jacobian of a quadratic element** — the smallest over the largest
//!   determinant of the mapping Jacobian, sampled at the element's nodes. A straight-sided
//!   quadratic element has a constant Jacobian, so it gives exactly 1 whatever its shape
//!   (shape is the aspect ratio's job); bending a mid-edge node away from the straight
//!   line makes the Jacobian vary, so the value drops below 1; 0 or less means the
//!   element is folded over. This is the definition Gmsh calls the "minimum / maximum
//!   Jacobian" (to be checked). Sampling at the nodes is a check, not a proof, because
//!   the determinant is a cubic over the element.
//!
//! Units: coordinates in mm; the results have no unit.

use simplesim_core::run::{FeMesh, Point, TET_EDGES};

/// Quality of every element of a mesh, in element order (`tets` for a 3D mesh, `tris`
/// for a 2D mesh).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MeshQuality {
    /// Aspect ratio of each element (1 = regular, larger is worse).
    pub aspect_ratio: Vec<f64>,
    /// Scaled Jacobian of each element (1 = good, 0 or less = folded). Empty for a
    /// mesh of linear elements (Tet4, Tri3).
    pub scaled_jacobian: Vec<f64>,
}

impl MeshQuality {
    /// Number of elements with an aspect ratio worse (larger) than `limit`. A value that
    /// is not a finite number counts as worse.
    pub fn count_aspect_worse_than(&self, limit: f64) -> usize {
        count_worse_than(&self.aspect_ratio, limit)
    }
}

/// Number of values larger than `limit`, counting infinity and NaN as larger.
pub fn count_worse_than(values: &[f64], limit: f64) -> usize {
    values.iter().filter(|v| v.is_nan() || **v > limit).count()
}

/// Quality of every element of `mesh`. An element that refers to a node that does not
/// exist gets aspect ratio infinity (and a scaled Jacobian of 0), never a panic.
pub fn mesh_quality(mesh: &FeMesh) -> MeshQuality {
    let node = |i: usize| mesh.nodes.get(i).copied();
    let mut quality = MeshQuality::default();
    if !mesh.tets.is_empty() {
        for (e, t) in mesh.tets.iter().enumerate() {
            let corners = four(t.map(node));
            quality
                .aspect_ratio
                .push(corners.map_or(f64::INFINITY, |c| tet_aspect_ratio(&c)));
            if let Some(m) = mesh.mid.get(e) {
                let mids = six(m.map(node));
                let sj = corners
                    .zip(mids)
                    .map_or(0.0, |(c, m)| tet10_scaled_jacobian(&c, &m));
                quality.scaled_jacobian.push(sj);
            }
        }
    } else {
        for (e, t) in mesh.tris.iter().enumerate() {
            let corners = three(t.map(node));
            quality
                .aspect_ratio
                .push(corners.map_or(f64::INFINITY, |c| tri_aspect_ratio(&c)));
            if let Some(m) = mesh.tri_mid.get(e) {
                let mids = three(m.map(node));
                let sj = corners
                    .zip(mids)
                    .map_or(0.0, |(c, m)| tri6_scaled_jacobian(&c, &m));
                quality.scaled_jacobian.push(sj);
            }
        }
    }
    quality
}

fn three(p: [Option<Point>; 3]) -> Option<[Point; 3]> {
    Some([p[0]?, p[1]?, p[2]?])
}

fn four(p: [Option<Point>; 4]) -> Option<[Point; 4]> {
    Some([p[0]?, p[1]?, p[2]?, p[3]?])
}

fn six(p: [Option<Point>; 6]) -> Option<[Point; 6]> {
    Some([p[0]?, p[1]?, p[2]?, p[3]?, p[4]?, p[5]?])
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}

/// Aspect ratio `R / (3 r)` of a tetrahedron with corners `p`: 1 for a regular
/// tetrahedron, infinity for a flat (zero volume) one.
pub fn tet_aspect_ratio(p: &[Point; 4]) -> f64 {
    let a = sub(p[1], p[0]);
    let b = sub(p[2], p[0]);
    let c = sub(p[3], p[0]);
    let bc = cross(b, c);
    let det = dot(a, bc);
    let volume = det.abs() / 6.0;
    let longest = [a, b, c, sub(p[2], p[1]), sub(p[3], p[1]), sub(p[3], p[2])]
        .iter()
        .map(|e| norm(*e))
        .fold(0.0, f64::max);
    if !det.is_finite() || longest <= 0.0 || volume <= 1e-14 * longest.powi(3) {
        return f64::INFINITY;
    }
    // Circumcentre relative to p0: (|a|² b×c + |b|² c×a + |c|² a×b) / (2 a·(b×c)).
    let (ca, ab) = (cross(c, a), cross(a, b));
    let s = [
        dot(a, a) * bc[0] + dot(b, b) * ca[0] + dot(c, c) * ab[0],
        dot(a, a) * bc[1] + dot(b, b) * ca[1] + dot(c, c) * ab[1],
        dot(a, a) * bc[2] + dot(b, b) * ca[2] + dot(c, c) * ab[2],
    ];
    let circumradius = norm(s) / (2.0 * det.abs());
    // Inradius = 3 V / (sum of the four face areas).
    let area = |u: Point, v: Point| 0.5 * norm(cross(u, v));
    let faces = area(b, c) + area(a, c) + area(a, b) + area(sub(p[2], p[1]), sub(p[3], p[1]));
    let inradius = 3.0 * volume / faces;
    circumradius / (3.0 * inradius)
}

/// Aspect ratio `R / (2 r)` of a triangle with corners `p` (in 3D): 1 for an equilateral
/// triangle, infinity for a degenerate one.
pub fn tri_aspect_ratio(p: &[Point; 3]) -> f64 {
    let (a, b, c) = (
        norm(sub(p[1], p[0])),
        norm(sub(p[2], p[1])),
        norm(sub(p[0], p[2])),
    );
    let area = 0.5 * norm(cross(sub(p[1], p[0]), sub(p[2], p[0])));
    let longest = a.max(b).max(c);
    if !area.is_finite() || longest <= 0.0 || area <= 1e-14 * longest * longest {
        return f64::INFINITY;
    }
    // R = abc / 4A and r = A / s, so R / 2r = abc s / 8 A².
    let s = 0.5 * (a + b + c);
    a * b * c * s / (8.0 * area * area)
}

/// The smallest Jacobian determinant of a curved element with 10 or 6 nodes in Gmsh's order, against that of the
/// straight one between its corners: at its nodes, where the stress is worked out, and at the points of the rules that the
/// solver integrates with. 1 for a straight element, 0 or less for one that is folded over. `None` for another number of
/// nodes or an element without a size.
pub(crate) fn smallest_jacobian(x: &[Point]) -> Option<f64> {
    // The middle of an edge, a point near a corner and one near the middle of a side: the rules of 4 points
    // (Tet10), and of 3 and 6 points (Tri6; D. A. Dunavant 1985), as in `simplesim_solver`.
    let (edges, inner): (&[[usize; 2]], &[f64]) = match x.len() {
        10 => (
            &[[0, 1], [1, 2], [2, 0], [0, 3], [2, 3], [1, 3]],
            &[0.585_410_196_624_968_5],
        ),
        6 => (
            &[[0, 1], [1, 2], [2, 0]],
            &[2.0 / 3.0, 0.816_847_572_980_459, 0.108_103_018_168_070],
        ),
        _ => return None,
    };
    let corners = if x.len() == 10 { 4 } else { 3 };
    let dim = corners - 1;
    let mut places: Vec<[f64; 4]> = Vec::new();
    for i in 0..corners {
        let one = |own: f64| {
            let rest = (1.0 - own) / dim as f64;
            let mut l = [0.0; 4];
            l[..corners].fill(rest);
            l[i] = own;
            l
        };
        places.push(one(1.0));
        places.extend(inner.iter().map(|own| one(*own)));
    }
    for [a, b] in edges {
        let mut l = [0.0; 4];
        (l[*a], l[*b]) = (0.5, 0.5);
        places.push(l);
    }
    // ∂L_i/∂ξ_k with L_0 = 1 − Σ ξ.
    let slope = |i: usize, k: usize| match i {
        0 => -1.0,
        i if i == k + 1 => 1.0,
        _ => 0.0,
    };
    let columns = |l: &[f64; 4]| {
        let mut j = [[0.0; 3]; 3];
        for (k, j) in j.iter_mut().enumerate().take(dim) {
            for i in 0..corners {
                let by = (4.0 * l[i] - 1.0) * slope(i, k);
                (0..3).for_each(|d| j[d] += by * x[i][d]);
            }
            for (m, [a, b]) in edges.iter().enumerate() {
                let by = 4.0 * (l[*b] * slope(*a, k) + l[*a] * slope(*b, k));
                (0..3).for_each(|d| j[d] += by * x[corners + m][d]);
            }
        }
        j
    };
    let side = |i: usize| sub(x[i], x[0]);
    let across = cross(side(1), side(2));
    let size = |j: &[Point; 3]| {
        let normal = if dim == 3 { j[2] } else { across };
        dot(cross(j[0], j[1]), normal)
    };
    let straight = if dim == 3 {
        size(&[side(1), side(2), side(3)])
    } else {
        dot(across, across)
    };
    if straight == 0.0 || !straight.is_finite() {
        return None;
    }
    let all = places.iter().map(|l| size(&columns(l)) / straight);
    // A number that is none must not get lost in the smallest one.
    all.reduce(|a, b| if a.is_nan() || a < b { a } else { b })
}

/// Scaled Jacobian of a quadratic tetrahedron: the smallest over the largest Jacobian
/// determinant at its ten nodes. `corners` are the four corner nodes and `mids` the six
/// mid-edge nodes in [`TET_EDGES`] order. 1 for a straight-sided element; 0 or less if
/// it is folded over; 0 if the element has no positive Jacobian anywhere.
pub fn tet10_scaled_jacobian(corners: &[Point; 4], mids: &[Point; 6]) -> f64 {
    // Barycentric coordinates of the ten nodes.
    let mut samples: Vec<[f64; 4]> = Vec::with_capacity(10);
    for i in 0..4 {
        let mut l = [0.0; 4];
        l[i] = 1.0;
        samples.push(l);
    }
    for [i, j] in TET_EDGES {
        let mut l = [0.0; 4];
        l[i] = 0.5;
        l[j] = 0.5;
        samples.push(l);
    }
    // d(L_i)/d(xi, eta, zeta) with L0 = 1 - xi - eta - zeta.
    let dl: [[f64; 3]; 4] = [[-1.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let dets = samples.iter().map(|l| {
        let mut jac = [[0.0; 3]; 3]; // jac[k] = d x / d (xi_k)
        for i in 0..4 {
            let factor = 4.0 * l[i] - 1.0;
            for k in 0..3 {
                for d in 0..3 {
                    jac[k][d] += corners[i][d] * factor * dl[i][k];
                }
            }
        }
        for (m, [i, j]) in TET_EDGES.iter().enumerate() {
            for k in 0..3 {
                let g = 4.0 * (l[*j] * dl[*i][k] + l[*i] * dl[*j][k]);
                for d in 0..3 {
                    jac[k][d] += mids[m][d] * g;
                }
            }
        }
        dot(jac[0], cross(jac[1], jac[2]))
    });
    ratio_min_max(dets)
}

/// Scaled Jacobian of a quadratic triangle (corners, then mid-edge nodes of edges
/// (0,1), (1,2), (2,0)): the smallest over the largest in-plane Jacobian at its six
/// nodes. The sign follows the corner triangle's own normal.
pub fn tri6_scaled_jacobian(corners: &[Point; 3], mids: &[Point; 3]) -> f64 {
    let normal = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
    let mut samples: Vec<[f64; 3]> = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    samples.extend([[0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5]]);
    let dl: [[f64; 2]; 3] = [[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]];
    let edges = [[0, 1], [1, 2], [2, 0]];
    let dets = samples.iter().map(|l| {
        let mut jac = [[0.0; 3]; 2];
        for i in 0..3 {
            let factor = 4.0 * l[i] - 1.0;
            for k in 0..2 {
                for d in 0..3 {
                    jac[k][d] += corners[i][d] * factor * dl[i][k];
                }
            }
        }
        for (m, [i, j]) in edges.iter().enumerate() {
            for k in 0..2 {
                let g = 4.0 * (l[*j] * dl[*i][k] + l[*i] * dl[*j][k]);
                for d in 0..3 {
                    jac[k][d] += mids[m][d] * g;
                }
            }
        }
        dot(cross(jac[0], jac[1]), normal)
    });
    ratio_min_max(dets)
}

/// Smallest over largest of the values; 0 if the largest is not positive or a value is
/// not a number.
fn ratio_min_max(values: impl Iterator<Item = f64>) -> f64 {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in values {
        if v.is_nan() {
            return 0.0;
        }
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if hi > 0.0 { lo / hi } else { 0.0 }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A regular tetrahedron with edge length 2√2 (corners on alternate cube corners),
    /// positively oriented as the mesher makes them.
    fn regular_tet() -> [Point; 4] {
        [
            [1.0, 1.0, 1.0],
            [1.0, -1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [-1.0, 1.0, -1.0],
        ]
    }

    fn midpoints(c: &[Point; 4]) -> [Point; 6] {
        TET_EDGES.map(|[i, j]| {
            [
                0.5 * (c[i][0] + c[j][0]),
                0.5 * (c[i][1] + c[j][1]),
                0.5 * (c[i][2] + c[j][2]),
            ]
        })
    }

    #[test]
    fn a_regular_tetrahedron_has_aspect_ratio_one() {
        assert!((tet_aspect_ratio(&regular_tet()) - 1.0).abs() < 1e-12);
        // Size and position do not matter.
        let moved: [Point; 4] =
            regular_tet().map(|p| [10.0 * p[0] + 5.0, 10.0 * p[1], 10.0 * p[2] - 3.0]);
        assert!((tet_aspect_ratio(&moved) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn the_corner_tetrahedron_has_the_known_aspect_ratio() {
        // Unit corner tet (0,0,0), (1,0,0), (0,1,0), (0,0,1): R = sqrt(3)/2, r = 1/(3+sqrt(3)).
        let p = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let expected = (3.0_f64.sqrt() / 2.0) * (3.0 + 3.0_f64.sqrt()) / 3.0;
        assert!((tet_aspect_ratio(&p) - expected).abs() < 1e-12);
    }

    #[test]
    fn a_flattened_tetrahedron_is_large_and_a_flat_one_is_infinite() {
        let normal = tet_aspect_ratio(&regular_tet());
        // Squash the whole tet along z.
        let flat: [Point; 4] = regular_tet().map(|q| [q[0], q[1], q[2] * 0.001]);
        assert!(tet_aspect_ratio(&flat) > 100.0 * normal);
        let degenerate: [Point; 4] = regular_tet().map(|q| [q[0], q[1], 0.0]);
        assert!(tet_aspect_ratio(&degenerate).is_infinite());
    }

    #[test]
    fn a_regular_triangle_has_aspect_ratio_one_and_a_thin_one_is_large() {
        let h = 3.0_f64.sqrt() / 2.0;
        let t = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, h, 0.0]];
        assert!((tri_aspect_ratio(&t) - 1.0).abs() < 1e-12);
        // Right isosceles triangle: R = sqrt(2)/2, r = (2 - sqrt(2))/2.
        let r = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let expected = (2.0_f64.sqrt() / 2.0) / (2.0 - 2.0_f64.sqrt());
        assert!((tri_aspect_ratio(&r) - expected).abs() < 1e-12);
        let thin = [[0.0; 3], [1.0, 0.0, 0.0], [0.5, 0.01, 0.0]];
        assert!(tri_aspect_ratio(&thin) > 40.0);
        assert!(tri_aspect_ratio(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]).is_infinite());
    }

    #[test]
    fn the_smallest_jacobian() {
        // Unit corners, straight, in both windings, then with one node moved.
        let corners = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mid = |a: Point, b: Point| std::array::from_fn(|k| 0.5 * (a[k] + b[k]));
        let tet = |c: [Point; 4]| {
            let edges = [[0, 1], [1, 2], [2, 0], [0, 3], [2, 3], [1, 3]];
            let mut x = c.to_vec();
            x.extend(edges.map(|[a, b]| mid(c[a], c[b])));
            x
        };
        let [a, b, c, d] = corners;
        for c in [[a, b, c, d], [b, a, c, d]] {
            assert!((smallest_jacobian(&tet(c)).unwrap() - 1.0).abs() < 1e-12);
        }
        // The middle of the edge along x at x = 1/2 + s: dx/dξ at its ends is 1 ± 4 s, zero for s = 1/4.
        for (s, want) in [(0.1, 0.6), (0.25, 0.0), (0.3, -0.2)] {
            let mut x = tet(corners);
            x[4][0] += s;
            assert!((smallest_jacobian(&x).unwrap() - want).abs() < 1e-12);
            let mut tri = vec![a, b, c, x[4], mid(b, c), mid(c, a)];
            assert!((smallest_jacobian(&tri).unwrap() - want).abs() < 1e-12);
            // The other winding is as good.
            tri.swap(1, 0);
            tri.swap(4, 5);
            assert!((smallest_jacobian(&tri).unwrap() - want).abs() < 1e-12);
        }
        assert_eq!(smallest_jacobian(&[a; 10]), None);
        assert_eq!(smallest_jacobian(&corners), None);
        let mut x = tet(corners);
        x[4][0] = f64::NAN;
        assert!(smallest_jacobian(&x).unwrap().is_nan());
    }

    #[test]
    fn a_straight_tet10_has_scaled_jacobian_one() {
        let c = regular_tet();
        assert!((tet10_scaled_jacobian(&c, &midpoints(&c)) - 1.0).abs() < 1e-12);
        // A stretched, skewed straight element is still 1: its shape is the aspect ratio's job.
        let skew: [Point; 4] = [[0.0; 3], [5.0, 0.0, 0.0], [1.0, 2.0, 0.0], [0.5, 0.5, 0.3]];
        assert!((tet10_scaled_jacobian(&skew, &midpoints(&skew)) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_bent_mid_node_lowers_the_scaled_jacobian() {
        let c = regular_tet();
        let mut mids = midpoints(&c);
        mids[0][0] += 0.3; // push one mid-edge node sideways
        let sj = tet10_scaled_jacobian(&c, &mids);
        assert!(sj < 0.95 && sj > 0.0, "{sj}");
        // Pushing it far enough folds the element over.
        let mut folded = midpoints(&c);
        folded[0] = c[2];
        assert!(tet10_scaled_jacobian(&c, &folded) <= 0.0);
    }

    #[test]
    fn tri6_follows_the_same_rule() {
        let c = [[0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        let mids = [[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        assert!((tri6_scaled_jacobian(&c, &mids) - 1.0).abs() < 1e-12);
        let mut bent = mids;
        bent[0][1] = 0.3;
        let sj = tri6_scaled_jacobian(&c, &bent);
        assert!(sj < 0.95 && sj > 0.0, "{sj}");
    }

    #[test]
    fn mesh_quality_covers_every_element_and_counts_the_bad_ones() {
        let r = regular_tet();
        let mut nodes = r.to_vec();
        let mut mesh = FeMesh {
            nodes: nodes.clone(),
            tets: vec![[0, 1, 2, 3]],
            ..Default::default()
        };
        let q = mesh_quality(&mesh);
        assert_eq!(q.aspect_ratio.len(), 1);
        assert!(
            q.scaled_jacobian.is_empty(),
            "Tet4 has no quadratic Jacobian"
        );
        assert_eq!(q.count_aspect_worse_than(10.0), 0);

        // Add the mid-edge nodes and a second, flat element.
        nodes.extend(midpoints(&r));
        nodes.push([0.0, 0.0, 5.0]);
        mesh.nodes = nodes;
        mesh.tets.push([0, 1, 2, 2]);
        mesh.mid = vec![[4, 5, 6, 7, 8, 9], [4, 5, 6, 7, 8, 9]];
        let q = mesh_quality(&mesh);
        assert_eq!(q.aspect_ratio.len(), 2);
        assert_eq!(q.scaled_jacobian.len(), 2);
        assert!((q.scaled_jacobian[0] - 1.0).abs() < 1e-12);
        assert_eq!(q.count_aspect_worse_than(10.0), 1);

        // A node that does not exist is reported as the worst element, not a panic.
        mesh.tets.push([0, 1, 2, 99]);
        let q = mesh_quality(&mesh);
        assert!(q.aspect_ratio[2].is_infinite());
        assert_eq!(
            count_worse_than(&[1.0, f64::NAN, f64::INFINITY, 11.0], 10.0),
            3
        );
    }
}
