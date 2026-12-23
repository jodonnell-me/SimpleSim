//! The angle of the material at every CAD edge (3D) and at every corner of a 2D shape,
//! from the exact CAD geometry: what tells a sharp inside corner from a rounding.
//!
//! The mesh cannot tell them apart: over a small rounding one flat facet can stand for the
//! whole turn, and then its border looks like a corner. The CAD shape can: where a rounding
//! meets its neighbour both faces have the same normal, so the angle there is 180°.
//!
//! 3D: at the middle of each mesh piece of an edge, the outward normals n₁ and n₂ of the two
//! CAD faces turn by the angle t between them. The material has 180° + t when face 1 goes
//! up from the edge on the outer side of face 2 (an inside corner), and 180° − t otherwise.
//! 2D: the angle between the two edges' tangents, on the side where the mesh is.
//!
//! Adaptive meshing and fine models read the angles, so only their meshes have them. Reading
//! them does not touch the mesh.

use std::collections::{BTreeMap, HashMap};

use simplesim_core::run::{CadAngles, FeMesh, Point};
use simplesim_core::{EdgeId, FaceId, PartEdgeId};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::session::Session;

/// How far (as a share of the piece's length) a point may be from the CAD geometry it was
/// looked up on; farther, the angle there is not known.
const OFF: f64 = 1e-2;
/// The note on a mesh with edges whose angle could not be read.
pub(crate) const UNREAD_NOTE: &str = "The exact shape could not be read at some edges, so a \
     sharp corner there is not found: check the highest stress yourself.";
/// Below this sine two sides are back to back, or in one plane: the chords of the mesh
/// say which side the material is on.
const PARALLEL: f64 = 1e-3;

pub(crate) fn degrees_between(a: V, b: V) -> f64 {
    norm(cross(a, b)).atan2(dot(a, b)).to_degrees()
}

/// A mesh triangle at a piece of an edge: its CAD face, its outward normal (not of unit
/// length), and the way from the edge to its third corner.
type Beside = (FaceId, [V; 2]);

/// One side of a piece of an edge: the CAD face, its (not yet oriented) normal there, and
/// the mesh triangle.
struct Side {
    surface: i32,
    normal: V,
    /// Outward normal of the mesh triangle.
    facet: V,
    /// From the edge to the triangle's third corner.
    into: V,
}

/// 3D: the angle at every piece of `mesh.edge_lines`, and whether some could not be read
/// (`None`, like the seams of round faces, which are not real edges). In the piece of a fine
/// model several curves can have one edge id: each mesh piece is read on the nearest of them.
pub(crate) fn of_solid(
    s: &mut Session,
    mesh: &FeMesh,
    surfaces: &[(FaceId, Vec<i32>)],
    curves: &[(PartEdgeId, i32)],
) -> Result<(CadAngles, bool), MeshError> {
    // The CAD faces at each curve.
    let mut faces_at: HashMap<i32, Vec<(FaceId, i32)>> = HashMap::new();
    for (face, tags) in surfaces {
        for &tag in tags {
            for (_, curve) in s.boundary(2, tag, false)? {
                let list = faces_at.entry(curve.abs()).or_default();
                if !list.contains(&(*face, tag)) {
                    list.push((*face, tag));
                }
            }
        }
    }
    // The boundary triangles at each piece.
    let pair = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut tris: HashMap<(usize, usize), Vec<Beside>> = HashMap::new();
    for &[a, b] in mesh.edge_lines.values().flatten() {
        tris.insert(pair(a, b), Vec::new());
    }
    for (&face, list) in &mesh.face_tris {
        for t in list {
            let p = t.map(|n| mesh.nodes[n]);
            for i in 0..3 {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                if let Some(v) = tris.get_mut(&pair(t[i], t[j])) {
                    let facet = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                    v.push((face, [facet, sub(p[k], p[i])]));
                }
            }
        }
    }
    let mut curves_of: BTreeMap<PartEdgeId, Vec<i32>> = BTreeMap::new();
    for (id, curve) in curves {
        curves_of.entry(*id).or_default().push(*curve);
    }
    let mut unread = false;
    let mut sides: BTreeMap<PartEdgeId, Vec<Option<[Side; 2]>>> = BTreeMap::new();
    for (id, curves) in &curves_of {
        let Some(pieces) = mesh.edge_lines.get(id) else {
            continue;
        };
        let nearest = nearest_curves(s, curves, mesh, pieces);
        let mut list: Vec<Option<[Side; 2]>> = pieces.iter().map(|_| None).collect();
        for curve in curves {
            let at = faces_at.get(curve).map_or(&[][..], Vec::as_slice);
            // Exactly two faces meet at an edge of a solid; the seam of a closed face has one.
            if let &[a, b] = at
                && let Some(points) = on_curve(s, *curve, mesh, pieces)
            {
                let at = [a, b].map(|(_, tag)| normals_along(s, *curve, tag, &points));
                for (i, &[m, n]) in pieces.iter().enumerate() {
                    if nearest.get(i).is_some_and(|c| c != curve) {
                        continue;
                    }
                    let near = tris.get(&pair(m, n)).map_or(&[][..], Vec::as_slice);
                    let side = |j: usize| -> Option<Side> {
                        let (face, surface) = [a, b][j];
                        let (_, [facet, into]) = *near.iter().find(|t| t.0 == face)?;
                        Some(Side {
                            surface,
                            normal: (*at[j].get(i)?)?,
                            facet: unit(facet)?,
                            into,
                        })
                    };
                    if near.len() == 2
                        && a.0 != b.0
                        && let (Some(p), Some(q)) = (side(0), side(1))
                    {
                        list[i] = Some([p, q]);
                    }
                }
            }
        }
        unread |= pieces.iter().zip(&list).any(|(&[m, n], two)| {
            let beside = tris.get(&pair(m, n)).map_or(&[][..], Vec::as_slice);
            two.is_none() && !matches!(beside, [a, b] if a.0 == b.0)
        });
        sides.insert(*id, list);
    }
    // Gmsh gives the normals of one CAD face all outward or all inward: the mesh, whose
    // triangles all face outward, tells which. (All pieces together, because one coarse
    // facet of a small face can be far from the normal.)
    let mut outward: HashMap<i32, f64> = HashMap::new();
    for x in sides.values().flatten().flatten().flatten() {
        *outward.entry(x.surface).or_insert(0.0) += dot(x.normal, x.facet);
    }
    let sign = |x: &Side| match outward.get(&x.surface) {
        Some(v) if *v < 0.0 => -1.0,
        _ => 1.0,
    };
    let mut out = CadAngles::default();
    for (id, list) in &sides {
        let pieces = mesh.edge_lines.get(id).into_iter().flatten();
        let angles = list
            .iter()
            .zip(pieces)
            .map(|(two, &[a, b])| {
                let [p, q] = two.as_ref()?;
                let along = sub(mesh.nodes[b], mesh.nodes[a]);
                Some(material(
                    scale(p.normal, sign(p)),
                    scale(q.normal, sign(q)),
                    along,
                    p.into,
                ))
            })
            .collect();
        out.lines.insert(*id, angles);
    }
    Ok((out, unread))
}

/// The angle of the material (degrees) between two faces with outward normals `n1` and
/// `n2` that meet along `along`; `into` goes from the edge into face 1.
fn material(n1: V, n2: V, along: V, into: V) -> f64 {
    let turn = degrees_between(n1, n2);
    // The direction in face 1 straight away from the edge.
    let mut away = cross(n1, along);
    if dot(away, into) < 0.0 {
        away = scale(away, -1.0);
    }
    let mut up = unit(away).map_or(0.0, |d| dot(d, n2));
    if up.abs() < PARALLEL {
        up = dot(into, n2);
    }
    if up > 0.0 { 180.0 + turn } else { 180.0 - turn }
}

/// Which of `curves` each of `pieces` lies on; empty when there is only one, or when Gmsh
/// cannot tell.
fn nearest_curves(
    s: &mut Session,
    curves: &[i32],
    mesh: &FeMesh,
    pieces: &[[usize; 2]],
) -> Vec<i32> {
    if curves.len() < 2 {
        return Vec::new();
    }
    let mut best: Vec<(f64, i32)> = vec![(f64::INFINITY, 0); pieces.len()];
    for &curve in curves {
        let Some(points) = on_curve(s, curve, mesh, pieces) else {
            continue;
        };
        for ((best, (_, p, _)), &[a, b]) in best.iter_mut().zip(points).zip(pieces) {
            let middle = scale(add(mesh.nodes[a], mesh.nodes[b]), 0.5);
            let off = norm(sub(p, middle));
            if off < best.0 {
                *best = (off, curve);
            }
        }
    }
    best.into_iter().map(|b| b.1).collect()
}

/// The curve parameters of the points on `curve` nearest to the middles of `pieces`, with
/// the points. `None` when Gmsh cannot give them.
fn on_curve(
    s: &mut Session,
    curve: i32,
    mesh: &FeMesh,
    pieces: &[[usize; 2]],
) -> Option<Vec<(f64, V, f64)>> {
    let middles: Vec<V> = pieces
        .iter()
        .map(|&[a, b]| scale(add(mesh.nodes[a], mesh.nodes[b]), 0.5))
        .collect();
    let found = s.closest_on_curve(curve, &middles).ok()?;
    (found.len() == pieces.len()).then(|| {
        found
            .into_iter()
            .zip(pieces)
            .map(|((t, p), &[a, b])| (t, p, norm(sub(mesh.nodes[b], mesh.nodes[a]))))
            .collect()
    })
}

/// The unit normal of `surface` at each point of its border curve; `None` where it cannot
/// be read.
fn normals_along(
    s: &mut Session,
    curve: i32,
    surface: i32,
    points: &[(f64, V, f64)],
) -> Vec<Option<V>> {
    let t: Vec<f64> = points.iter().map(|p| p.0).collect();
    let mut read = || -> Result<_, MeshError> {
        let uv = s.curve_on_surface(curve, &t, surface)?;
        let back = s.surface_points(surface, &uv)?;
        Ok((s.normals(surface, &uv)?, back))
    };
    let Ok((normals, back)) = read() else {
        return vec![None; points.len()];
    };
    points
        .iter()
        .enumerate()
        .map(|(i, (_, p, length))| {
            let there = norm(sub(*back.get(i)?, *p)) <= OFF * length;
            unit(*normals.get(i)?).filter(|_| there)
        })
        .collect()
}

/// 2D: the angle at every corner node where two different edges of the shape meet, and
/// whether some could not be read.
pub(crate) fn of_section(
    s: &mut Session,
    mesh: &FeMesh,
    curves: &[(EdgeId, i32)],
) -> (CadAngles, bool) {
    let tags: HashMap<EdgeId, i32> = curves.iter().copied().collect();
    let mut ends: BTreeMap<usize, Vec<(EdgeId, usize)>> = BTreeMap::new();
    for (&edge, segs) in &mesh.edge_segs {
        for &[a, b] in segs {
            ends.entry(a).or_default().push((edge, b));
            ends.entry(b).or_default().push((edge, a));
        }
    }
    ends.retain(|_, v| matches!(v.as_slice(), [(a, _), (b, _)] if a != b));
    // The third corner of the triangle on the first edge.
    let mut third: HashMap<usize, Point> = HashMap::new();
    for t in &mesh.tris {
        for i in 0..3 {
            let Some([(_, next), _]) = ends.get(&t[i]).map(Vec::as_slice) else {
                continue;
            };
            let (j, k) = (t[(i + 1) % 3], t[(i + 2) % 3]);
            if j == *next || k == *next {
                third.insert(t[i], mesh.nodes[if j == *next { k } else { j }]);
            }
        }
    }
    let mut out = CadAngles::default();
    let corners = ends.len();
    for (node, v) in ends {
        let [(ea, na), (eb, nb)] = v[..] else {
            continue;
        };
        let p = mesh.nodes[node];
        let mut side = |edge: EdgeId, next: usize| -> Option<(V, V)> {
            let chord = sub(mesh.nodes[next], p);
            let tag = *tags.get(&edge)?;
            let (t, q) = *s.closest_on_curve(tag, &[p]).ok()?.first()?;
            if norm(sub(p, q)) > OFF * norm(chord) {
                return None;
            }
            let d = unit(*s.curve_directions(tag, &[t]).ok()?.first()?)?;
            // Away from the corner.
            let d = if dot(d, chord) < 0.0 {
                scale(d, -1.0)
            } else {
                d
            };
            Some((d, chord))
        };
        let (Some((da, ca)), Some((db, cb))) = (side(ea, na), side(eb, nb)) else {
            continue;
        };
        let Some(inside) = third.get(&node).map(|q| cross(ca, sub(*q, p))) else {
            continue;
        };
        let angle = degrees_between(da, db);
        let sine = unit(inside).map_or(0.0, |n| dot(cross(da, db), n));
        // Back to back edges: the chords tell a needle from a slit.
        let same_side = if sine.abs() < PARALLEL {
            dot(cross(ca, cb), inside)
        } else {
            sine
        };
        let material = if same_side >= 0.0 {
            angle
        } else {
            360.0 - angle
        };
        out.corners.insert(node, material);
    }
    let unread = out.corners.len() < corners;
    (out, unread)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_material_angle_of_two_faces() {
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} is not {b}");
        let x = [1.0, 0.0, 0.0];
        // A floor (y = 0, outward +y) that ends at a wall going up from it: 270 degrees of
        // material. Face 1 is the floor (it goes to -z), face 2 the wall (outward -z).
        let (up, back) = ([0.0, 1.0, 0.0], [0.0, 0.0, -1.0]);
        close(material(up, back, x, [0.3, 0.0, -1.0]), 270.0);
        close(material(back, up, x, [0.3, 1.0, 0.0]), 270.0);
        // The outer edge of a box, and a smooth join.
        let front = [0.0, 0.0, 1.0];
        close(material(up, front, x, [0.3, 0.0, -1.0]), 90.0);
        close(material(up, up, x, [0.3, 0.0, -1.0]), 180.0);
        // The direction along the edge does not matter.
        close(
            material(up, back, [-1.0, 0.0, 0.0], [0.3, 0.0, -1.0]),
            270.0,
        );
    }
}
