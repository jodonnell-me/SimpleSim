//! Drawing a 2D (triangle) mesh: the triangles to fill, the mesh edges and the boundary.
//!
//! A 2D result is drawn flat, on its section plane. The surface pipeline has no back-face
//! culling and lights both sides, so each triangle is drawn once and is seen from either
//! side. A Tri6 triangle is split into four through its mid-edge nodes so the colours
//! follow the six node values; its mesh edges are still the three (curved) element edges.
//!
//! The same pieces build the spun and the slab views (see `results::spin`): the
//! sub-triangles are the cut faces and the boundary segments sweep the outer surface.

use std::collections::{BTreeMap, BTreeSet};

use simplesim_core::run::FeMesh;

/// The triangles that draw a 2D mesh, with the element each belongs to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlaneSurface {
    /// Triangles to fill (node indices), counter-clockwise in the section's (u, v) axes.
    /// Tri3: the elements themselves; Tri6: four per element.
    pub tris: Vec<[usize; 3]>,
    /// For each of `tris`, the element (index into `FeMesh::tris`) it belongs to.
    pub element: Vec<usize>,
    /// The mesh edges, each once (Tri6: two pieces per element edge, through its mid node).
    pub edges: Vec<[usize; 2]>,
}

/// The four sub-triangles of a Tri6 element (corners `c`, mid-edge nodes `m` of edges
/// (0,1), (1,2), (2,0)), all with the element's orientation.
fn tri6_split(c: [usize; 3], m: [usize; 3]) -> [[usize; 3]; 4] {
    [
        [c[0], m[0], m[2]],
        [m[0], c[1], m[1]],
        [m[2], m[1], c[2]],
        [m[0], m[1], m[2]],
    ]
}

/// The element edges of triangle `e` as node chains: `[a, b]` for Tri3, `[a, mid, b]` for
/// Tri6, following the triangle's orientation.
fn element_edges(mesh: &FeMesh, e: usize) -> Vec<Vec<usize>> {
    let Some(c) = mesh.tris.get(e) else {
        return Vec::new();
    };
    let mid = mesh.tri_mid.get(e);
    (0..3)
        .map(|k| {
            let (a, b) = (c[k], c[(k + 1) % 3]);
            match mid {
                Some(m) => vec![a, m[k], b],
                None => vec![a, b],
            }
        })
        .collect()
}

/// True if every index of `t` is a node of the mesh.
fn in_range(mesh: &FeMesh, t: &[usize]) -> bool {
    t.iter().all(|&n| n < mesh.nodes.len())
}

/// The filled triangles and mesh edges of a 2D mesh. Elements that name a missing node
/// are left out.
pub fn plane_surface(mesh: &FeMesh) -> PlaneSurface {
    let mut out = PlaneSurface::default();
    let mut seen = BTreeSet::new();
    for (e, c) in mesh.tris.iter().enumerate() {
        let mid = mesh.tri_mid.get(e).copied();
        if !in_range(mesh, c) || mid.is_some_and(|m| !in_range(mesh, &m)) {
            continue;
        }
        match mid {
            Some(m) => {
                for t in tri6_split(*c, m) {
                    out.tris.push(t);
                    out.element.push(e);
                }
            }
            None => {
                out.tris.push(*c);
                out.element.push(e);
            }
        }
        for chain in element_edges(mesh, e) {
            for pair in chain.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if seen.insert((a.min(b), a.max(b))) {
                    out.edges.push([a, b]);
                }
            }
        }
    }
    out
}

/// The boundary of a 2D mesh as short segments `[a, b]`, each followed in the direction
/// of the triangle it belongs to (counter-clockwise in (u, v)), so the inside of the
/// shape is on the left. An element edge is on the boundary when no other element shares
/// it. Tri6 edges are given as two segments through the mid node.
pub fn boundary_segments(mesh: &FeMesh) -> Vec<[usize; 2]> {
    // Count each element edge by its corner pair.
    let mut count: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for c in &mesh.tris {
        for k in 0..3 {
            let (a, b) = (c[k], c[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut out = Vec::new();
    for (e, c) in mesh.tris.iter().enumerate() {
        if !in_range(mesh, c) {
            continue;
        }
        for chain in element_edges(mesh, e) {
            let (a, b) = (chain[0], chain[chain.len() - 1]);
            if count.get(&(a.min(b), a.max(b))) == Some(&1) && in_range(mesh, &chain) {
                for pair in chain.windows(2) {
                    out.push([pair[0], pair[1]]);
                }
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::run::PlaneFrame;

    /// A 2 x 1 rectangle in the XZ plane (u = X, v = Z), two Tri3 elements.
    pub(crate) fn two_tris() -> FeMesh {
        FeMesh {
            nodes: vec![
                [1.0, 0.0, 0.0],
                [3.0, 0.0, 0.0],
                [3.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
            ],
            tris: vec![[0, 1, 2], [0, 2, 3]],
            plane: Some(PlaneFrame {
                origin: [0.0; 3],
                u: [1.0, 0.0, 0.0],
                v: [0.0, 0.0, 1.0],
            }),
            ..Default::default()
        }
    }

    /// The same rectangle as two Tri6 elements (mid nodes 4..8).
    pub(crate) fn two_tri6() -> FeMesh {
        let mut mesh = two_tris();
        let mid = |a: usize, b: usize, m: &FeMesh| {
            let (p, q) = (m.nodes[a], m.nodes[b]);
            [
                0.5 * (p[0] + q[0]),
                0.5 * (p[1] + q[1]),
                0.5 * (p[2] + q[2]),
            ]
        };
        // Edges: 0-1 (4), 1-2 (5), 2-0 (6), 2-3 (7), 3-0 (8).
        for (a, b) in [(0, 1), (1, 2), (2, 0), (2, 3), (3, 0)] {
            let p = mid(a, b, &mesh);
            mesh.nodes.push(p);
        }
        mesh.tri_mid = vec![[4, 5, 6], [6, 7, 8]];
        mesh
    }

    #[test]
    fn a_tri3_mesh_draws_its_elements_and_each_edge_once() {
        let s = plane_surface(&two_tris());
        assert_eq!(s.tris, vec![[0, 1, 2], [0, 2, 3]]);
        assert_eq!(s.element, vec![0, 1]);
        assert_eq!(s.edges.len(), 5, "four sides and the shared diagonal");
    }

    #[test]
    fn a_tri6_element_is_drawn_as_four_triangles_of_the_same_orientation() {
        let mesh = two_tri6();
        let s = plane_surface(&mesh);
        assert_eq!(s.tris.len(), 8);
        assert_eq!(s.element, vec![0, 0, 0, 0, 1, 1, 1, 1]);
        let frame = mesh.plane.unwrap();
        let total: f64 = s
            .tris
            .iter()
            .map(|t| {
                let a = simplesim_core::run::tri_area(&frame, &mesh.nodes, t);
                assert!(a > 0.0, "counter-clockwise");
                a
            })
            .sum();
        assert!((total - 2.0).abs() < 1e-12);
        // Mesh edges: five element edges, two pieces each.
        assert_eq!(s.edges.len(), 10);
    }

    #[test]
    fn the_boundary_leaves_out_shared_edges_and_keeps_the_inside_on_the_left() {
        let mesh = two_tris();
        let b = boundary_segments(&mesh);
        assert_eq!(b.len(), 4);
        assert!(!b.contains(&[0, 2]) && !b.contains(&[2, 0]));
        let frame = mesh.plane.unwrap();
        // Inside on the left: the centre (2, 0.5) is to the left of every segment.
        for [a, c] in b {
            let (p, q) = (frame.to_local(mesh.nodes[a]), frame.to_local(mesh.nodes[c]));
            let cross = (q[0] - p[0]) * (0.5 - p[1]) - (q[1] - p[1]) * (2.0 - p[0]);
            assert!(cross > 0.0);
        }
        // Tri6: each boundary edge in two pieces.
        assert_eq!(boundary_segments(&two_tri6()).len(), 8);
    }
}
