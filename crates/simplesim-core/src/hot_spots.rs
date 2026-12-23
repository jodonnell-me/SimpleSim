//! Hot spots: the highest (or lowest) nodal values of a result, kept apart from each
//! other (issue #156). A view of a run; nothing here changes the project.
//!
//! Method: the nodes are sorted by value (largest first, or smallest first), ties by node
//! number; a node is taken when it is at least the separation distance from every node
//! already taken, until `count` are taken (a greedy non-maximum suppression). Values that
//! are not finite (NaN; the factor of safety's "no limit") are skipped. The result is
//! therefore sorted, separated and the same every time for the same input.
//!
//! Each hot spot names the nearest CAD face (3D, from the mesh's boundary triangles) or
//! edge (2D, from its boundary segments) by the smallest distance to them (point–triangle
//! distance: Ericson, *Real-Time Collision Detection*, 2005, §5.1.5 — to be checked).

use crate::ids::{EdgeId, FaceId, PartId};
use crate::results_sampling::{add, dot, is_positive, mesh_size, norm, scale, sub};
use crate::run::{FeMesh, Point};

/// The default separation of hot spots: 5 % of the part size (bounding-box diagonal).
pub const DEFAULT_SEPARATION_SHARE: f64 = 0.05;

/// Which end of the range is "hot".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Extreme {
    /// The largest values (stress, displacement).
    #[default]
    Largest,
    /// The smallest values (the factor of safety, the most negative P3).
    Smallest,
}

/// One hot spot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HotSpot {
    /// The node (index into the mesh's nodes).
    pub node: usize,
    /// Its position (mm).
    pub point: Point,
    /// The value there (the field's units).
    pub value: f64,
    /// Studies with several parts: the part of the node, which `face` belongs to.
    pub part: Option<PartId>,
    /// 3D: the nearest CAD face of that part (its own id).
    pub face: Option<FaceId>,
    /// 2D: the nearest edge of the 2D shape.
    pub edge: Option<EdgeId>,
    /// Distance from the node to that face or edge (mm); 0 on it.
    pub distance_to_boundary: f64,
}

/// The default separation for `mesh`: [`DEFAULT_SEPARATION_SHARE`] of its size.
pub fn default_separation(mesh: &FeMesh) -> f64 {
    DEFAULT_SEPARATION_SHARE * mesh_size(mesh)
}

/// Up to `count` hot spots of the per-node `values`, each at least `separation` (mm)
/// from the others (`None`: [`default_separation`]), sorted hottest first.
pub fn hot_spots(
    mesh: &FeMesh,
    values: &[f64],
    count: usize,
    separation: Option<f64>,
    extreme: Extreme,
) -> Result<Vec<HotSpot>, String> {
    if values.len() != mesh.nodes.len() {
        return Err("The results do not match the mesh (value count).".into());
    }
    if count == 0 || count > 1000 {
        return Err("Ask for 1 to 1000 hot spots.".into());
    }
    let separation = separation.unwrap_or_else(|| default_separation(mesh));
    if !(separation.is_finite() && separation >= 0.0) {
        return Err("The separation must be a distance of 0 or more.".into());
    }
    let mut order: Vec<usize> = (0..values.len())
        .filter(|&i| values[i].is_finite())
        .collect();
    order.sort_by(|&a, &b| {
        let by = match extreme {
            Extreme::Largest => values[b].total_cmp(&values[a]),
            Extreme::Smallest => values[a].total_cmp(&values[b]),
        };
        by.then(a.cmp(&b))
    });
    let sep2 = separation * separation;
    let mut taken: Vec<usize> = Vec::new();
    for i in order {
        let p = mesh.nodes[i];
        if taken.iter().all(|&j| {
            let d = sub(p, mesh.nodes[j]);
            dot(d, d) >= sep2
        }) {
            taken.push(i);
            if taken.len() == count {
                break;
            }
        }
    }
    Ok(taken
        .into_iter()
        .map(|i| {
            let point = mesh.nodes[i];
            let (face, edge, distance) = nearest_boundary(mesh, i);
            HotSpot {
                node: i,
                point,
                value: values[i],
                part: mesh.part_of_node(i),
                face,
                edge,
                distance_to_boundary: distance,
            }
        })
        .collect())
}

/// The CAD face (3D, of the node's own part) or edge (2D) nearest to a node, and the
/// distance.
fn nearest_boundary(mesh: &FeMesh, at: usize) -> (Option<FaceId>, Option<EdgeId>, f64) {
    let (p, part) = (mesh.nodes[at], mesh.part_of_node(at));
    let node = |i: usize| mesh.nodes.get(i).copied();
    let mut best = (None, None, f64::INFINITY);
    if mesh.is_2d() {
        for (edge, segs) in &mesh.edge_segs {
            for s in segs {
                let (Some(a), Some(b)) = (node(s[0]), node(s[1])) else {
                    continue;
                };
                let d = norm(sub(p, closest_on_segment(p, a, b)));
                if d < best.2 {
                    best = (None, Some(*edge), d);
                }
            }
        }
    } else {
        for (key, tris) in &mesh.face_tris {
            let (on, face) = mesh.cad_face(*key);
            if on != part {
                continue;
            }
            for t in tris {
                let (Some(a), Some(b), Some(c)) = (node(t[0]), node(t[1]), node(t[2])) else {
                    continue;
                };
                let d = norm(sub(p, closest_on_triangle(p, a, b, c)));
                if d < best.2 {
                    best = (Some(face), None, d);
                }
            }
        }
    }
    best
}

/// The point of segment AB closest to `p`.
pub(crate) fn closest_on_segment(p: Point, a: Point, b: Point) -> Point {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    if !is_positive(l2) {
        return a;
    }
    add(a, scale(ab, (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)))
}

/// The point of triangle ABC closest to `p` (Ericson 2005, §5.1.5, by Voronoi regions —
/// section to be checked).
pub(crate) fn closest_on_triangle(p: Point, a: Point, b: Point, c: Point) -> Point {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = va + vb + vc;
    if !is_positive(denom.abs()) {
        return a;
    }
    let v = vb / denom;
    let w = vc / denom;
    add(a, add(scale(ab, v), scale(ac, w)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::results_sampling::test_meshes::*;
    use crate::run::PlaneFrame;

    /// Three bumps of heights 10, 7 and 4 on a 20 × 10 × 10 box; the field is
    /// Σ hᵢ exp(−|x − cᵢ|² / 2) (a smooth synthetic field).
    fn bumps(p: Point) -> f64 {
        let b = [
            ([4.0, 5.0, 5.0], 10.0),
            ([16.0, 5.0, 10.0], 7.0),
            ([10.0, 0.0, 0.0], 4.0),
        ];
        b.iter()
            .map(|(c, h)| {
                let d = sub(p, *c);
                h * (-dot(d, d) / 2.0).exp()
            })
            .sum()
    }

    #[test]
    fn hot_spots_are_sorted_separated_and_deterministic() {
        let mesh = box_mesh([20.0, 10.0, 10.0], [20, 10, 10], false, 0.0);
        let values: Vec<f64> = mesh.nodes.iter().map(|&p| bumps(p)).collect();
        let sep = default_separation(&mesh);
        assert!((sep - 0.05 * (600f64).sqrt()).abs() < 1e-12);
        let spots = hot_spots(&mesh, &values, 3, None, Extreme::Largest).unwrap();
        assert_eq!(spots.len(), 3);
        let want = [[4.0, 5.0, 5.0], [16.0, 5.0, 10.0], [10.0, 0.0, 0.0]];
        for (s, w) in spots.iter().zip(want) {
            assert!(norm(sub(s.point, w)) < 1e-12, "{:?} vs {w:?}", s.point);
            assert_eq!(s.value, values[s.node]);
        }
        // Faces: (4,5,5) is 5 mm from the y and z faces and 4 from x = 0 → face 1.
        assert_eq!(spots[0].face, Some(FaceId(1)));
        assert!((spots[0].distance_to_boundary - 4.0).abs() < 1e-12);
        // (16,5,10) is on the top face z = 10 (6); (10,0,0) is on an edge: y=0 (3) or z=0 (5)
        // are both 0 away; the first face in id order wins.
        assert_eq!(spots[1].face, Some(FaceId(6)));
        assert_eq!(spots[2].face, Some(FaceId(3)));
        for w in spots.windows(2) {
            assert!(w[0].value >= w[1].value);
        }
        for (i, a) in spots.iter().enumerate() {
            for b in &spots[i + 1..] {
                assert!(norm(sub(a.point, b.point)) >= sep);
            }
        }
        assert_eq!(
            hot_spots(&mesh, &values, 3, None, Extreme::Largest).unwrap(),
            spots
        );
        // With no separation, the top 5 are the 5 largest nodal values.
        let top = hot_spots(&mesh, &values, 5, Some(0.0), Extreme::Largest).unwrap();
        let mut sorted = values.clone();
        sorted.sort_by(|a, b| b.total_cmp(a));
        for (s, v) in top.iter().zip(&sorted) {
            assert_eq!(s.value, *v);
        }
    }

    #[test]
    fn smallest_skips_infinite_and_ties_go_by_node_number() {
        let mesh = box_mesh([4.0, 2.0, 2.0], [2, 1, 1], false, 0.0);
        let mut values = vec![5.0; mesh.nodes.len()];
        values[0] = f64::INFINITY;
        values[3] = f64::NAN;
        values[7] = 1.0;
        let s = hot_spots(&mesh, &values, 3, Some(0.0), Extreme::Smallest).unwrap();
        assert_eq!(s.iter().map(|h| h.node).collect::<Vec<_>>(), [7, 1, 2]);
        assert!(hot_spots(&mesh, &values, 0, None, Extreme::Largest).is_err());
        assert!(hot_spots(&mesh, &values[1..], 1, None, Extreme::Largest).is_err());
    }

    #[test]
    fn two_d_hot_spots_name_the_nearest_edge() {
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let mesh = rect_mesh(frame, [10.0, 4.0], [10, 4], false, 0.0);
        let values: Vec<f64> = mesh.nodes.iter().map(|p| p[0] + 0.1 * p[1]).collect();
        let s = hot_spots(&mesh, &values, 1, None, Extreme::Largest).unwrap();
        assert_eq!(s[0].point, [10.0, 4.0, 0.0]);
        assert!(s[0].edge.is_some() && s[0].face.is_none());
        assert_eq!(s[0].distance_to_boundary, 0.0);
    }

    #[test]
    fn closest_point_on_triangle_regions() {
        let (a, b, c) = ([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
        assert_eq!(
            closest_on_triangle([0.5, 0.5, 3.0], a, b, c),
            [0.5, 0.5, 0.0]
        );
        assert_eq!(closest_on_triangle([-1.0, -1.0, 0.0], a, b, c), a);
        assert_eq!(closest_on_triangle([3.0, -1.0, 0.0], a, b, c), b);
        assert_eq!(
            closest_on_triangle([1.0, -1.0, 1.0], a, b, c),
            [1.0, 0.0, 0.0]
        );
        let p = closest_on_triangle([2.0, 2.0, 0.0], a, b, c);
        assert!(norm(sub(p, [1.0, 1.0, 0.0])) < 1e-15);
    }
}
