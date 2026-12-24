//! The probe in Compare: a point clicked in one pane is read in every pane.
//!
//! Each pane reads the value of its nearest node to the point (the single view's probe
//! also shows a node's value). When that node is more than 1 % of the part size away, the
//! distance is shown; when the pane's part does not reach the point, the pane says "—".
//!
//! A 2D result stands for a 3D body, so the point is first taken into its plane:
//! * axisymmetric: turned round the axis into the section (radius and height kept);
//! * plane strain (a long body): moved straight onto the plane;
//! * plane stress (a plate of thickness t): moved onto the plane, and outside the part
//!   when it is more than t / 2 off the plane.
//!
//! Units: mm. Pure geometry, unit-tested here.

use std::collections::HashMap;

use simplesim_core::run::{FeMesh, PlaneFrame, Point};
use simplesim_core::{Dimension, PartId};

use crate::results::plots::{self, Plot};

/// A node further from the point than this share of the part size has its distance shown;
/// a part that stays further away than this does not reach the point.
pub const NEAR_SHARE: f64 = 0.01;

/// What one pane reads at the probed point.
#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    /// The value of the nearest node.
    Value {
        /// The node (into the result mesh's nodes).
        node: usize,
        /// The plotted value at the node.
        value: f64,
        /// Distance from the point (taken into the pane's plane for 2D) to the node (mm).
        distance: f64,
        /// True when `distance` is more than [`NEAR_SHARE`] of the part size, so the
        /// distance is shown with the value.
        far: bool,
    },
    /// The pane's part does not reach the point.
    Outside,
}

/// Reads `values` (one per node of `mesh`) at the world point `point` (mm). `dimension`
/// is the kind of study of the result. With several parts, `part` is the part the point was
/// clicked on: parts that touch have nodes at the same place with different values, so only
/// that part's nodes are read when this mesh has it.
pub fn read_at(
    mesh: &FeMesh,
    dimension: Dimension,
    values: &[f64],
    point: Point,
    part: Option<PartId>,
) -> Reading {
    let own = part.and_then(|id| mesh.parts.iter().find(|p| p.keys.part == id));
    let size = part_size(mesh);
    if size <= 0.0 {
        return Reading::Outside;
    }
    let tolerance = NEAR_SHARE * size;
    let (q, off_plane) = match mesh.plane {
        Some(frame) => into_plane(&frame, dimension, point),
        None => (point, 0.0),
    };
    let to_body = if mesh.is_2d() {
        distance_to_area(mesh, q)
    } else if mesh.tets.is_empty() {
        // Shells and beams have no volume to be inside: the nearest drawn node answers,
        // with its distance when it is far.
        0.0
    } else {
        distance_to_solid(mesh, q)
    };
    if off_plane.hypot(to_body) > tolerance {
        return Reading::Outside;
    }
    let nearest = mesh
        .nodes
        .iter()
        .enumerate()
        .filter(|(n, _)| values.get(*n).is_some_and(|v| v.is_finite()))
        .filter(|(n, _)| own.is_none_or(|p| p.nodes.contains(n)))
        .map(|(n, p)| (n, dist(*p, q)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match nearest {
        Some((node, distance)) => Reading::Value {
            node,
            value: values[node],
            distance,
            far: distance > tolerance,
        },
        None => Reading::Outside,
    }
}

/// "2: 149 MPa", "2: 149 MPa (nearest node 0.8 mm away)" or "3: —" for the line under the
/// panes; `number` is the pane's number (1 to 4).
pub fn reading_text(number: usize, plot: Plot, reading: &Reading) -> String {
    match reading {
        Reading::Value {
            value,
            distance,
            far,
            ..
        } => {
            let value = plots::value_text(plot, *value);
            if *far {
                format!(
                    "{number}: {value} (nearest node {} mm away)",
                    plots::format_value(*distance)
                )
            } else {
                format!("{number}: {value}")
            }
        }
        Reading::Outside => format!("{number}: \u{2014}"),
    }
}

/// The diagonal of the box round the mesh's nodes (mm): the "part size".
pub fn part_size(mesh: &FeMesh) -> f64 {
    let Some(first) = mesh.nodes.first() else {
        return 0.0;
    };
    let (mut lo, mut hi) = (*first, *first);
    for p in &mesh.nodes {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    dist(lo, hi)
}

/// Takes a world point into a 2D result's plane: returns the point on the plane and how
/// far outside the body the point is across the plane (0 when it is inside).
pub fn into_plane(frame: &PlaneFrame, dimension: Dimension, point: Point) -> (Point, f64) {
    let rel = sub(point, frame.origin);
    let n = frame.normal();
    let (s, a, w) = (dot(rel, frame.u), dot(rel, frame.v), dot(rel, n));
    let on_plane = |s: f64, a: f64| add(frame.origin, add(scale(frame.u, s), scale(frame.v, a)));
    match dimension {
        // The section turns round the v axis through the origin: the point's radius from
        // the axis is its u coordinate in the section.
        Dimension::Axisymmetric => (on_plane(s.hypot(w), a), 0.0),
        Dimension::PlaneStress { thickness } => (
            on_plane(s, a),
            (w.abs() - 0.5 * thickness.max(0.0)).max(0.0),
        ),
        Dimension::PlaneStrain | Dimension::Solid3d => (on_plane(s, a), 0.0),
    }
}

/// Distance from a point to a 3D mesh's solid (mm): 0 inside an element, otherwise the
/// distance to the nearest boundary triangle (corner nodes).
fn distance_to_solid(mesh: &FeMesh, q: Point) -> f64 {
    let at = |n: usize| mesh.nodes.get(n).copied().unwrap_or([f64::NAN; 3]);
    if mesh
        .tets
        .iter()
        .any(|t| inside_tet([at(t[0]), at(t[1]), at(t[2]), at(t[3])], q))
    {
        return 0.0;
    }
    let mut boundary: Vec<[usize; 3]> = mesh.face_tris.values().flatten().copied().collect();
    if boundary.is_empty() {
        boundary = tet_boundary(&mesh.tets);
    }
    boundary
        .iter()
        .map(|t| point_triangle_distance(q, [at(t[0]), at(t[1]), at(t[2])]))
        .fold(f64::INFINITY, f64::min)
}

/// Distance from a point on the plane to a 2D mesh's area (mm): 0 inside a triangle,
/// otherwise the distance to the nearest boundary segment (corner nodes).
fn distance_to_area(mesh: &FeMesh, q: Point) -> f64 {
    let at = |n: usize| mesh.nodes.get(n).copied().unwrap_or([f64::NAN; 3]);
    let Some(frame) = mesh.plane else {
        return f64::INFINITY;
    };
    let local = |p: Point| {
        let r = sub(p, frame.origin);
        [dot(r, frame.u), dot(r, frame.v)]
    };
    let ql = local(q);
    if mesh
        .tris
        .iter()
        .any(|t| inside_triangle_2d([local(at(t[0])), local(at(t[1])), local(at(t[2]))], ql))
    {
        return 0.0;
    }
    let mut boundary: Vec<[usize; 2]> = mesh.edge_segs.values().flatten().copied().collect();
    if boundary.is_empty() {
        boundary = tri_boundary(&mesh.tris);
    }
    boundary
        .iter()
        .map(|s| point_segment_distance(q, at(s[0]), at(s[1])))
        .fold(f64::INFINITY, f64::min)
}

/// Relative tolerance of the inside tests (on barycentric coordinates).
const INSIDE_TOLERANCE: f64 = 1e-9;

/// True when `q` lies in the tetrahedron (or on its faces): its four barycentric
/// coordinates, the signed volumes of the sub-tetrahedra over the whole volume, are all
/// non-negative (standard barycentric coordinates; e.g. Ericson, "Real-Time Collision
/// Detection", 2005, §3.4 — to be checked).
fn inside_tet(t: [Point; 4], q: Point) -> bool {
    let volume =
        |a: Point, b: Point, c: Point, d: Point| dot(sub(b, a), cross(sub(c, a), sub(d, a)));
    let whole = volume(t[0], t[1], t[2], t[3]);
    if whole.abs() <= f64::MIN_POSITIVE || !whole.is_finite() {
        return false;
    }
    let parts = [
        volume(q, t[1], t[2], t[3]),
        volume(t[0], q, t[2], t[3]),
        volume(t[0], t[1], q, t[3]),
        volume(t[0], t[1], t[2], q),
    ];
    parts.iter().all(|v| v / whole >= -INSIDE_TOLERANCE)
}

/// True when the plane point `q` lies in the triangle (or on its edges), by the signs of
/// its barycentric coordinates (signed areas over the whole area).
fn inside_triangle_2d(t: [[f64; 2]; 3], q: [f64; 2]) -> bool {
    let area = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let whole = area(t[0], t[1], t[2]);
    if whole.abs() <= f64::MIN_POSITIVE || !whole.is_finite() {
        return false;
    }
    [
        area(q, t[1], t[2]),
        area(t[0], q, t[2]),
        area(t[0], t[1], q),
    ]
    .iter()
    .all(|v| v / whole >= -INSIDE_TOLERANCE)
}

/// Distance from `p` to the segment a–b: the nearest point is the projection of `p` on the
/// line, clamped to the ends.
fn point_segment_distance(p: Point, a: Point, b: Point) -> f64 {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    let t = if len2 > 0.0 {
        (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist(p, add(a, scale(ab, t)))
}

/// Distance from `p` to the triangle: the closest point by the Voronoi regions of the
/// corners, edges and face (Ericson, "Real-Time Collision Detection", 2005, §5.1.5,
/// `ClosestPtPointTriangle` — to be checked).
fn point_triangle_distance(p: Point, [a, b, c]: [Point; 3]) -> f64 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return dist(p, a);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return dist(p, b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return dist(p, add(a, scale(ab, v)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return dist(p, c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return dist(p, add(a, scale(ac, w)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return dist(p, add(b, scale(sub(c, b), w)));
    }
    let denom = va + vb + vc;
    if denom.abs() <= f64::MIN_POSITIVE {
        // A flat (zero-area) triangle: the nearest of its edges.
        return point_segment_distance(p, a, b)
            .min(point_segment_distance(p, b, c))
            .min(point_segment_distance(p, c, a));
    }
    let (v, w) = (vb / denom, vc / denom);
    dist(p, add(a, add(scale(ab, v), scale(ac, w))))
}

/// The faces of the tetrahedra that belong to one tetrahedron only (the outer surface).
fn tet_boundary(tets: &[[usize; 4]]) -> Vec<[usize; 3]> {
    let mut count: HashMap<[usize; 3], ([usize; 3], u32)> = HashMap::new();
    for t in tets {
        for f in [
            [t[0], t[1], t[2]],
            [t[0], t[1], t[3]],
            [t[0], t[2], t[3]],
            [t[1], t[2], t[3]],
        ] {
            let mut key = f;
            key.sort_unstable();
            count.entry(key).or_insert((f, 0)).1 += 1;
        }
    }
    count
        .into_values()
        .filter(|(_, n)| *n == 1)
        .map(|(f, _)| f)
        .collect()
}

/// The edges of the triangles that belong to one triangle only (the outline).
fn tri_boundary(tris: &[[usize; 3]]) -> Vec<[usize; 2]> {
    let mut count: HashMap<[usize; 2], u32> = HashMap::new();
    for t in tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *count.entry([a.min(b), a.max(b)]).or_insert(0) += 1;
        }
    }
    count
        .into_iter()
        .filter(|(_, n)| *n == 1)
        .map(|(e, _)| e)
        .collect()
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: Point, s: f64) -> Point {
    [a[0] * s, a[1] * s, a[2] * s]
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

fn dist(a: Point, b: Point) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::BTreeMap;

    use super::*;

    /// A box `lx` × `ly` × `lz` (mm) from the origin, cut into `n` × `n` × `n` cubes of six
    /// tetrahedra each.
    fn box_mesh(n: usize, l: [f64; 3]) -> FeMesh {
        let id = |i: usize, j: usize, k: usize| i + (n + 1) * (j + (n + 1) * k);
        let mut nodes = Vec::new();
        for k in 0..=n {
            for j in 0..=n {
                for i in 0..=n {
                    nodes.push([
                        l[0] * i as f64 / n as f64,
                        l[1] * j as f64 / n as f64,
                        l[2] * k as f64 / n as f64,
                    ]);
                }
            }
        }
        let mut tets = Vec::new();
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    for order in [
                        [0, 1, 2],
                        [0, 2, 1],
                        [1, 0, 2],
                        [1, 2, 0],
                        [2, 0, 1],
                        [2, 1, 0],
                    ] {
                        let mut c = [i, j, k];
                        let mut t = [id(i, j, k), 0, 0, 0];
                        for (s, &axis) in order.iter().enumerate() {
                            c[axis] += 1;
                            t[s + 1] = id(c[0], c[1], c[2]);
                        }
                        tets.push(t);
                    }
                }
            }
        }
        FeMesh {
            nodes,
            tets,
            ..Default::default()
        }
    }

    /// A value per node that grows with x (MPa), so every node's value is known.
    fn values(mesh: &FeMesh) -> Vec<f64> {
        mesh.nodes.iter().map(|p| 100.0 + p[0]).collect()
    }

    #[test]
    fn two_studies_on_the_same_mesh_read_the_same_node() {
        let mesh = box_mesh(4, [40.0, 20.0, 20.0]);
        let steel = values(&mesh);
        let aluminium: Vec<f64> = steel.iter().map(|v| 2.0 * v).collect();
        // The probe point is the clicked pane's node: node 7 of the shared mesh.
        let point = mesh.nodes[7];
        let a = read_at(&mesh, Dimension::Solid3d, &steel, point, None);
        let b = read_at(&mesh, Dimension::Solid3d, &aluminium, point, None);
        match (a, b) {
            (
                Reading::Value {
                    node: na,
                    value: va,
                    distance: da,
                    far: fa,
                },
                Reading::Value {
                    node: nb,
                    value: vb,
                    distance: db,
                    far: fb,
                },
            ) => {
                assert_eq!((na, nb), (7, 7));
                assert_eq!((va, vb), (steel[7], aluminium[7]));
                assert_eq!((da, db), (0.0, 0.0));
                assert!(!fa && !fb);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_different_mesh_reads_its_nearest_node_and_says_how_far_it_is() {
        let fine = box_mesh(8, [40.0, 20.0, 20.0]);
        let coarse = box_mesh(2, [40.0, 20.0, 20.0]);
        // A node of the fine mesh at (15, 7.5, 10): the coarse nodes are 20 × 10 × 10 apart,
        // so the nearest is (20, 10, 10), sqrt(25 + 6.25) = 5.59 mm away. The part size is
        // the box diagonal, sqrt(40² + 20² + 20²) = 48.99 mm, so 1 % is 0.49 mm.
        let point = [15.0, 7.5, 10.0];
        assert!(fine.nodes.contains(&point));
        let reading = read_at(&coarse, Dimension::Solid3d, &values(&coarse), point, None);
        let Reading::Value {
            node,
            value,
            distance,
            far,
        } = reading.clone()
        else {
            panic!("{reading:?}");
        };
        assert_eq!(coarse.nodes[node], [20.0, 10.0, 10.0]);
        assert_eq!(value, 120.0);
        assert!((distance - 31.25_f64.sqrt()).abs() < 1e-12);
        assert!(far);
        assert_eq!(
            reading_text(2, Plot::VonMises, &reading),
            "2: 120 MPa (nearest node 5.59 mm away)"
        );
        // A node closer than 1 % of the part size is shown without a distance.
        let near = read_at(
            &coarse,
            Dimension::Solid3d,
            &values(&coarse),
            [20.3, 10.0, 10.0],
            None,
        );
        assert!(matches!(near, Reading::Value { far: false, .. }));
        assert_eq!(reading_text(1, Plot::VonMises, &near), "1: 120 MPa");
    }

    #[test]
    fn a_point_outside_the_other_part_reads_a_dash() {
        let short = box_mesh(2, [20.0, 20.0, 20.0]);
        // 10 mm beyond the end of the short box (part size 34.6 mm, 1 % = 0.35 mm).
        let reading = read_at(
            &short,
            Dimension::Solid3d,
            &values(&short),
            [30.0, 10.0, 10.0],
            None,
        );
        assert_eq!(reading, Reading::Outside);
        assert_eq!(reading_text(3, Plot::VonMises, &reading), "3: \u{2014}");
        // A point on the surface, or just off it within 1 %, still reads.
        for p in [[20.0, 10.0, 10.0], [20.2, 10.0, 10.0], [10.0, 10.0, 10.0]] {
            let r = read_at(&short, Dimension::Solid3d, &values(&short), p, None);
            assert!(matches!(r, Reading::Value { .. }), "{p:?}: {r:?}");
        }
        // Boundary from the CAD face triangles gives the same answer.
        let mut with_faces = short.clone();
        with_faces.face_tris =
            BTreeMap::from([(simplesim_core::FaceId(1), tet_boundary(&short.tets))]);
        assert_eq!(
            read_at(
                &with_faces,
                Dimension::Solid3d,
                &values(&short),
                [30.0, 10.0, 10.0],
                None
            ),
            Reading::Outside
        );
    }

    /// A 2D mesh of the rectangle 0 ≤ u ≤ 10, 0 ≤ v ≤ 20 on the plane through `origin`
    /// with in-plane directions u = X, v = Z (normal −Y).
    fn plate(origin: Point) -> FeMesh {
        let frame = PlaneFrame {
            origin,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let at = |u: f64, v: f64| add(origin, [u, 0.0, v]);
        FeMesh {
            nodes: vec![at(0.0, 0.0), at(10.0, 0.0), at(10.0, 20.0), at(0.0, 20.0)],
            tris: vec![[0, 1, 2], [0, 2, 3]],
            plane: Some(frame),
            ..Default::default()
        }
    }

    #[test]
    fn a_2d_pane_reads_the_point_taken_into_its_plane() {
        let mesh = plate([0.0; 3]);
        let v = vec![1.0, 2.0, 3.0, 4.0];
        // Axisymmetric (axis = Z through the origin): a point at radius 10 on the far side
        // of the axis, at height 20, is the section's node 2 (u = 10, v = 20).
        let r = read_at(&mesh, Dimension::Axisymmetric, &v, [-6.0, 8.0, 20.0], None);
        assert!(
            matches!(r, Reading::Value { node: 2, distance, .. } if distance < 1e-12),
            "{r:?}"
        );
        // Plane stress, 4 mm thick: 1.5 mm off the plane is inside the plate, 3 mm is not.
        let plate_stress = Dimension::PlaneStress { thickness: 4.0 };
        let inside = read_at(&mesh, plate_stress, &v, [10.0, 1.5, 0.0], None);
        assert!(
            matches!(inside, Reading::Value { node: 1, .. }),
            "{inside:?}"
        );
        assert_eq!(
            read_at(&mesh, plate_stress, &v, [10.0, 3.0, 0.0], None),
            Reading::Outside
        );
        // Plane strain is a long body: any distance off the plane is inside.
        let long = read_at(&mesh, Dimension::PlaneStrain, &v, [0.0, 500.0, 20.0], None);
        assert!(matches!(long, Reading::Value { node: 3, .. }), "{long:?}");
        // Beyond the shape's edge (u = 15 > 10) is outside for every kind.
        for d in [
            Dimension::Axisymmetric,
            plate_stress,
            Dimension::PlaneStrain,
        ] {
            assert_eq!(
                read_at(&mesh, d, &v, [15.0, 0.0, 10.0], None),
                Reading::Outside
            );
        }
    }

    #[test]
    fn point_triangle_distance_matches_hand_values() {
        let t = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
        // Above the face, beyond an edge, beyond a corner, and beyond the slanted edge.
        assert!((point_triangle_distance([1.0, 1.0, 3.0], t) - 3.0).abs() < 1e-12);
        assert!((point_triangle_distance([2.0, -3.0, 4.0], t) - 5.0).abs() < 1e-12);
        assert!((point_triangle_distance([-3.0, -4.0, 0.0], t) - 5.0).abs() < 1e-12);
        let d = point_triangle_distance([3.0, 3.0, 0.0], t);
        assert!((d - 2.0_f64.sqrt()).abs() < 1e-12, "{d}");
        assert!(
            (point_segment_distance([5.0, 1.0, 0.0], [0.0; 3], [4.0, 0.0, 0.0]) - 2.0_f64.sqrt())
                .abs()
                < 1e-12
        );
    }

    /// Two parts that touch have nodes at the same place: the value read is that of the
    /// part clicked on.
    #[test]
    fn a_point_where_parts_touch_is_read_on_the_clicked_part() {
        let tet = |z: f64| {
            [
                [0.0, 0.0, z],
                [10.0, 0.0, z],
                [0.0, 10.0, z],
                [0.0, 0.0, z + 10.0],
            ]
        };
        let mut mesh = FeMesh {
            nodes: [tet(0.0), tet(10.0)].concat(),
            tets: vec![[0, 1, 2, 3], [4, 5, 6, 7]],
            ..FeMesh::default()
        };
        for (i, id) in [1, 2].into_iter().enumerate() {
            mesh.parts.push(simplesim_core::run::MeshPart {
                keys: simplesim_core::run::PartKeys {
                    part: PartId(id),
                    faces: 0,
                    edges: 0,
                },
                nodes: i * 4..i * 4 + 4,
                elements: i..i + 1,
            });
        }
        let values: Vec<f64> = (0..8).map(f64::from).collect();
        let at = [0.0, 0.0, 10.0];
        for (part, node) in [(1, 3), (2, 4)] {
            let read = read_at(&mesh, Dimension::Solid3d, &values, at, Some(PartId(part)));
            assert!(
                matches!(read, Reading::Value { node: n, .. } if n == node),
                "{read:?}"
            );
        }
    }
}
