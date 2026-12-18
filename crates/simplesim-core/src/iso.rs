//! Iso-surfaces, iso-lines and clip masks of a nodal result (issue #156). Views of a
//! run; nothing here changes the project.
//!
//! # Method
//! Marching tetrahedra (3D) and marching triangles (2D): inside a linear simplex the
//! field is linear, so the set where it equals the level is a plane (a line in 2D),
//! found where it crosses the simplex's edges (Doi & Koide, "An efficient method of
//! triangulating equi-valued surfaces by using tetrahedral cells", IEICE Trans. E74(1),
//! 1991 — to be checked). A Tet10 is split into 8 linear tetrahedra through its mid-edge
//! nodes (4 at the corners, 4 around one diagonal of the inner octahedron) and a Tri6
//! into 4 linear triangles, so the mid-edge values are used. A field that is linear over
//! the part gives an exact plane.
//!
//! A node at exactly the level counts as above it (the same rule everywhere), so
//! neighbouring elements agree and the surface has no cracks. Crossing points are shared
//! between elements (keyed by the two mesh nodes of the edge). Triangles face towards
//! higher values. A node value that is NaN skips its sub-element.
//!
//! # Clip mask
//! An element is kept for "at or above the level" when any of its nodes (corner or
//! mid-edge) has a value ≥ the level, and for "at or below" when any has a value ≤ the
//! level, so the kept elements cover every node that meets the test and every piece of
//! the iso-surface.

use crate::results_sampling::{cross, dot, is_positive, lerp, norm, sub};
use crate::run::{FeMesh, Point};
use std::collections::HashMap;

/// Which side of the level a clip keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipSide {
    /// Keep where the value is at or above the level (≥).
    AtOrAbove,
    /// Keep where the value is at or below the level (≤).
    AtOrBelow,
}

/// An iso-surface: shared vertices and triangles (facing higher values).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IsoSurface {
    /// Vertex positions (mm).
    pub positions: Vec<Point>,
    /// Triangles (indices into `positions`).
    pub triangles: Vec<[u32; 3]>,
}

/// Iso-lines of a 2D mesh: shared vertices and segments.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IsoLines {
    /// Vertex positions (mm), on the section plane.
    pub positions: Vec<Point>,
    /// Segments (indices into `positions`).
    pub segments: Vec<[u32; 2]>,
}

/// The nodes of each element (corners then mid-edge nodes).
fn element_nodes(mesh: &FeMesh, e: usize) -> Vec<usize> {
    let mut n: Vec<usize> = if mesh.is_2d() {
        mesh.tris.get(e).map(|t| t.to_vec()).unwrap_or_default()
    } else {
        mesh.tets.get(e).map(|t| t.to_vec()).unwrap_or_default()
    };
    if mesh.is_2d() {
        if let Some(m) = mesh.tri_mid.get(e) {
            n.extend_from_slice(m);
        }
    } else if let Some(m) = mesh.mid.get(e) {
        n.extend_from_slice(m);
    }
    n
}

/// Per element (tetrahedra in 3D, triangles in 2D): `true` when the element is kept by
/// the clip (see the module notes).
pub fn clip_mask(mesh: &FeMesh, values: &[f64], level: f64, side: ClipSide) -> Vec<bool> {
    (0..mesh.element_count())
        .map(|e| {
            element_nodes(mesh, e).iter().any(|&i| {
                values.get(i).is_some_and(|&v| match side {
                    ClipSide::AtOrAbove => v >= level,
                    ClipSide::AtOrBelow => v <= level,
                })
            })
        })
        .collect()
}

/// The linear sub-tetrahedra of a tetrahedron's node list (4 corners, or 4 corners and 6
/// mid-edge nodes in `TET_EDGES` order: 01, 12, 02, 03, 13, 23).
fn sub_tets(n: &[usize]) -> Vec<[usize; 4]> {
    if n.len() < 10 {
        return vec![[n[0], n[1], n[2], n[3]]];
    }
    let (m01, m12, m02, m03, m13, m23) = (n[4], n[5], n[6], n[7], n[8], n[9]);
    vec![
        [n[0], m01, m02, m03],
        [n[1], m01, m12, m13],
        [n[2], m02, m12, m23],
        [n[3], m03, m13, m23],
        // Inner octahedron around the diagonal m02–m13; its equator runs
        // m01 → m12 → m23 → m03.
        [m02, m13, m01, m12],
        [m02, m13, m12, m23],
        [m02, m13, m23, m03],
        [m02, m13, m03, m01],
    ]
}

/// The linear sub-triangles of a triangle's node list (3 corners, or with the 3 mid-edge
/// nodes of edges 01, 12, 20).
fn sub_tris(n: &[usize]) -> Vec<[usize; 3]> {
    if n.len() < 6 {
        return vec![[n[0], n[1], n[2]]];
    }
    let (m01, m12, m20) = (n[3], n[4], n[5]);
    vec![
        [n[0], m01, m20],
        [n[1], m12, m01],
        [n[2], m20, m12],
        [m01, m12, m20],
    ]
}

/// Shared crossing points, keyed by the edge's two mesh nodes.
struct Crossings<'a> {
    mesh: &'a FeMesh,
    values: &'a [f64],
    level: f64,
    index: HashMap<(usize, usize), u32>,
    positions: Vec<Point>,
}

impl Crossings<'_> {
    fn at(&mut self, a: usize, b: usize) -> u32 {
        let key = (a.min(b), a.max(b));
        if let Some(&i) = self.index.get(&key) {
            return i;
        }
        // Always from the smaller node, so the point is the same bit for bit.
        let (fa, fb) = (self.values[key.0], self.values[key.1]);
        let t = (self.level - fa) / (fb - fa);
        let p = lerp(self.mesh.nodes[key.0], self.mesh.nodes[key.1], t);
        let i = self.positions.len() as u32;
        self.positions.push(p);
        self.index.insert(key, i);
        i
    }
}

fn check(mesh: &FeMesh, values: &[f64], level: f64) -> Result<(), String> {
    if values.len() != mesh.nodes.len() {
        return Err("The results do not match the mesh (value count).".into());
    }
    if !level.is_finite() {
        return Err("The level is not a finite number.".into());
    }
    Ok(())
}

/// The iso-surface `values` = `level` of a 3D mesh.
pub fn iso_surface(mesh: &FeMesh, values: &[f64], level: f64) -> Result<IsoSurface, String> {
    check(mesh, values, level)?;
    if mesh.is_2d() {
        return Err("A 2D study has iso-lines, not an iso-surface.".into());
    }
    let mut c = Crossings {
        mesh,
        values,
        level,
        index: HashMap::new(),
        positions: Vec::new(),
    };
    let mut triangles = Vec::new();
    for e in 0..mesh.tets.len() {
        for t in sub_tets(&element_nodes(mesh, e)) {
            let f = t.map(|i| values[i]);
            if f.iter().any(|v| v.is_nan()) {
                continue;
            }
            let up: Vec<usize> = (0..4).filter(|&k| f[k] >= level).collect();
            let down: Vec<usize> = (0..4).filter(|&k| f[k] < level).collect();
            let quads: Vec<Vec<u32>> = match (up.as_slice(), down.as_slice()) {
                ([a], [b, cc, d]) | ([b, cc, d], [a]) => vec![vec![
                    c.at(t[*a], t[*b]),
                    c.at(t[*a], t[*cc]),
                    c.at(t[*a], t[*d]),
                ]],
                ([a, b], [cc, d]) => vec![vec![
                    c.at(t[*a], t[*cc]),
                    c.at(t[*a], t[*d]),
                    c.at(t[*b], t[*d]),
                    c.at(t[*b], t[*cc]),
                ]],
                _ => continue,
            };
            // A point on the higher side, to face the triangles towards it.
            let hi = (0..4)
                .max_by(|&a, &b| f[a].total_cmp(&f[b]))
                .map_or(t[0], |k| t[k]);
            for poly in quads {
                for k in 1..poly.len() - 1 {
                    let mut tri = [poly[0], poly[k], poly[k + 1]];
                    let p = tri.map(|i| c.positions[i as usize]);
                    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                    if !is_positive(norm(n)) {
                        continue;
                    }
                    if dot(n, sub(mesh.nodes[hi], p[0])) < 0.0 {
                        tri.swap(1, 2);
                    }
                    triangles.push(tri);
                }
            }
        }
    }
    Ok(IsoSurface {
        positions: c.positions,
        triangles,
    })
}

/// The iso-lines `values` = `level` of a 2D mesh.
pub fn iso_lines(mesh: &FeMesh, values: &[f64], level: f64) -> Result<IsoLines, String> {
    check(mesh, values, level)?;
    if !mesh.is_2d() {
        return Err("A 3D study has an iso-surface, not iso-lines.".into());
    }
    let mut c = Crossings {
        mesh,
        values,
        level,
        index: HashMap::new(),
        positions: Vec::new(),
    };
    let mut segments = Vec::new();
    for e in 0..mesh.tris.len() {
        for t in sub_tris(&element_nodes(mesh, e)) {
            let f = t.map(|i| values[i]);
            if f.iter().any(|v| v.is_nan()) {
                continue;
            }
            let up: Vec<usize> = (0..3).filter(|&k| f[k] >= level).collect();
            let down: Vec<usize> = (0..3).filter(|&k| f[k] < level).collect();
            let seg = match (up.as_slice(), down.as_slice()) {
                ([a], [b, d]) | ([b, d], [a]) => [c.at(t[*a], t[*b]), c.at(t[*a], t[*d])],
                _ => continue,
            };
            if seg[0] != seg[1] {
                segments.push(seg);
            }
        }
    }
    Ok(IsoLines {
        positions: c.positions,
        segments,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::results_sampling::test_meshes::*;
    use crate::run::tet_volume;

    #[test]
    fn tet10_split_fills_the_tetrahedron() {
        let mesh = box_mesh([1.0, 1.0, 1.0], [1, 1, 1], true, 0.0);
        for e in 0..mesh.tets.len() {
            let whole = tet_volume(&mesh.nodes, &mesh.tets[e]);
            let parts: f64 = sub_tets(&element_nodes(&mesh, e))
                .iter()
                .map(|t| tet_volume(&mesh.nodes, t).abs())
                .sum();
            assert!((parts - whole).abs() < 1e-15, "{parts} vs {whole}");
        }
    }

    /// The iso-surface of a linear field g·x is the plane g·x = level: every vertex lies
    /// on it to round-off, and the triangles face along +g.
    #[test]
    fn iso_surface_of_a_linear_field_is_a_plane() {
        let g = [0.6, -0.48, 0.64];
        for quadratic in [false, true] {
            let mesh = box_mesh([10.0, 6.0, 4.0], [5, 3, 2], quadratic, 0.25);
            let values: Vec<f64> = mesh.nodes.iter().map(|&p| dot(g, p)).collect();
            let level = 2.3;
            let s = iso_surface(&mesh, &values, level).unwrap();
            assert!(!s.triangles.is_empty());
            let mut worst = 0.0_f64;
            for p in &s.positions {
                worst = worst.max((dot(g, *p) - level).abs());
            }
            assert!(worst < 1e-12, "off-plane {worst:e}");
            let mut area = 0.0;
            for t in &s.triangles {
                let p = t.map(|i| s.positions[i as usize]);
                let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                assert!(dot(n, g) > 0.0, "triangle faces the wrong way");
                area += 0.5 * norm(n);
            }
            println!(
                "{}: {} triangles, area {area}",
                mesh.element_name(),
                s.triangles.len()
            );
            // Each edge shared: no duplicate vertex positions.
            let mut keys: Vec<_> = s.positions.iter().map(|p| p.map(f64::to_bits)).collect();
            keys.sort_unstable();
            let n = keys.len();
            keys.dedup();
            assert_eq!(keys.len(), n);
        }
    }

    /// The clip mask matches a brute-force check of the definition, and every
    /// iso-surface triangle lies in kept elements on both sides.
    #[test]
    fn clip_mask_matches_brute_force() {
        let mesh = box_mesh([10.0, 6.0, 4.0], [5, 3, 2], true, 0.2);
        let values: Vec<f64> = mesh
            .nodes
            .iter()
            .map(|p| (p[0] * 0.7).sin() * 5.0 + p[1] - 0.3 * p[2] * p[2])
            .collect();
        for level in [-3.0, 0.0, 1.7, 4.0] {
            for side in [ClipSide::AtOrAbove, ClipSide::AtOrBelow] {
                let mask = clip_mask(&mesh, &values, level, side);
                assert_eq!(mask.len(), mesh.tets.len());
                for (e, &kept) in mask.iter().enumerate() {
                    let mut nodes: Vec<usize> = mesh.tets[e].to_vec();
                    nodes.extend(mesh.mid[e]);
                    let mut brute = false;
                    for n in nodes {
                        let ok = match side {
                            ClipSide::AtOrAbove => values[n] >= level,
                            ClipSide::AtOrBelow => values[n] <= level,
                        };
                        brute |= ok;
                    }
                    assert_eq!(kept, brute, "element {e}, level {level}, {side:?}");
                }
            }
            // An element that holds iso-surface pieces is kept by both clips.
            let above = clip_mask(&mesh, &values, level, ClipSide::AtOrAbove);
            let below = clip_mask(&mesh, &values, level, ClipSide::AtOrBelow);
            for e in 0..mesh.tets.len() {
                let n = element_nodes(&mesh, e);
                let lo = n.iter().map(|&i| values[i]).fold(f64::INFINITY, f64::min);
                let hi = n
                    .iter()
                    .map(|&i| values[i])
                    .fold(f64::NEG_INFINITY, f64::max);
                if lo <= level && hi >= level {
                    assert!(above[e] && below[e]);
                }
            }
        }
    }

    #[test]
    fn iso_lines_of_a_linear_field_are_straight() {
        let frame = tilted_frame();
        for quadratic in [false, true] {
            let mesh = rect_mesh(frame, [10.0, 5.0], [6, 3], quadratic, 0.2);
            let values: Vec<f64> = mesh
                .nodes
                .iter()
                .map(|&p| {
                    let st = frame.to_local(p);
                    0.8 * st[0] + 0.6 * st[1]
                })
                .collect();
            let l = iso_lines(&mesh, &values, 4.0).unwrap();
            assert!(!l.segments.is_empty());
            let mut length = 0.0;
            for p in &l.positions {
                let st = frame.to_local(*p);
                assert!((0.8 * st[0] + 0.6 * st[1] - 4.0).abs() < 1e-12);
                assert!(dot(sub(*p, frame.origin), frame.normal()).abs() < 1e-12);
            }
            for s in &l.segments {
                length += norm(sub(l.positions[s[0] as usize], l.positions[s[1] as usize]));
            }
            // The line 0.8 s + 0.6 t = 4 across the 10 × 5 rectangle: from (5, 0) to
            // (1.25, 5), length 6.25.
            assert!((length - 6.25).abs() < 1e-12, "length {length}");
            assert!(iso_surface(&mesh, &values, 4.0).is_err());
        }
    }
}
