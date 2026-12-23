//! What adaptive meshing needs for shells (0.9.6, issue #369): the element sizes of a pass as a
//! Gmsh field, and the angles at the corners of the sheets.
//!
//! # Sizes on a sheet
//! The sizes are given at the corners of the elements of the pass before, as for solids
//! ([`crate::controls::add_size_field`]). But a point of a curved face is not on any of these flat
//! triangles, and Gmsh would then take the size of the nearest corner, in steps. So each triangle
//! becomes a thin wedge along the normals at its corners, thick enough to hold the curved face, and
//! the size is linear inside. Only a point outside all wedges takes that of the nearest corner.
//!
//! # Angles
//! [`CadAngles::corners`] and [`CadAngles::of_faces`]: at every corner of a shell's faces the angle of the sheet around it, from the
//! CAD edges and not from the mesh, in which the first element of a rounding looks like a corner.
//! Two edges of a face that meet at θ leave θ or 360° − θ of the sheet; the elements there tell
//! which. The angles of all faces at a corner add up, also over a fold.

use std::collections::{BTreeMap, HashSet};

use simplesim_core::adaptive::SizeField;
use simplesim_core::run::{CadAngles, FeMesh};
use simplesim_core::{PartEdgeId, PartId};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::session::Session;

/// How thick a wedge is on each side, as a share of the longest edge, on a flat face.
const FLAT: f64 = 0.05;
/// And how many times the height of the curved face over the triangle.
const ROOM: f64 = 1.5;

/// The sizes of a pass on the shell `part` as a field, and the smallest of them. `None` when the
/// mesh of the pass before does not have this shell.
pub(crate) fn add_sizes(
    s: &mut Session,
    field: &SizeField,
    part: PartId,
) -> Result<Option<(f64, f64)>, MeshError> {
    let mesh = &field.mesh;
    let shells = &mesh.shells;
    let Some(own) = shells.parts.iter().find(|p| p.part == part) else {
        return Ok(None);
    };
    let wrong = || MeshError::Gmsh("the element sizes do not belong to their mesh".into());
    if field.node_size.len() != mesh.nodes.len() {
        return Err(wrong());
    }
    let mut smallest = f64::INFINITY;
    let mut data: Vec<f64> = Vec::with_capacity(48 * own.elements.len());
    for e in own.elements.clone() {
        let (t, n) = (shells.tris[e], shells.normals[e]);
        let x = t.map(|i| mesh.nodes[i]);
        let h = t.map(|i| field.node_size[i]);
        if !h.iter().all(|h| *h > 0.0 && h.is_finite()) {
            return Err(wrong());
        }
        smallest = h.iter().copied().fold(smallest, f64::min);
        // The rise of an arc over its chord: L²/8R, with R = L / angle.
        let (mut longest, mut rise) = (0.0_f64, 0.0_f64);
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let length = norm(sub(x[j], x[i]));
            let turn = norm(cross(n[i], n[j])).atan2(dot(n[i], n[j]));
            longest = longest.max(length);
            rise = rise.max(length * turn / 8.0);
        }
        let by = (FLAT * longest).max(ROOM * rise);
        let below: [V; 3] = std::array::from_fn(|i| add(x[i], scale(n[i], -by)));
        let above: [V; 3] = std::array::from_fn(|i| add(x[i], scale(n[i], by)));
        let all = [below[0], below[1], below[2], above[0], above[1], above[2]];
        // A wedge is three tetrahedra.
        for tet in [[0, 1, 2, 3], [1, 2, 3, 4], [2, 3, 4, 5]] {
            for axis in 0..3 {
                data.extend(tet.iter().map(|i: &usize| all[*i][axis]));
            }
            data.extend(tet.iter().map(|i| h[*i % 3]));
        }
    }
    let view = s.view_of_simplices("adaptive sizes", 4, data.len() / 16, &data)?;
    let f = s.field_add("PostView")?;
    s.field_set_number(f, "ViewTag", f64::from(view))?;
    s.field_set_number(f, "UseClosest", 1.0)?;
    Ok(Some((f64::from(f), smallest)))
}

/// The angles at the corners of the mesh of one shell, and whether some could not be read. `curves`:
/// the CAD edges in the open model.
pub(crate) fn angles(
    s: &mut Session,
    mesh: &FeMesh,
    curves: &[(PartEdgeId, i32)],
) -> (CadAngles, bool) {
    // For every node the CAD edges that end there: the direction away from the node.
    let mut ends: BTreeMap<usize, Vec<(PartEdgeId, V)>> = BTreeMap::new();
    let mut unread = false;
    for (id, tag) in curves {
        let pieces = mesh.edge_lines.get(id).map_or(&[][..], Vec::as_slice);
        let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for [a, b] in pieces {
            next.entry(*a).or_default().push(*b);
            next.entry(*b).or_default().push(*a);
        }
        for (node, others) in next {
            let &[other] = others.as_slice() else {
                continue;
            };
            let p = mesh.nodes[node];
            let chord = sub(mesh.nodes[other], p);
            let mut read = || -> Option<V> {
                let (t, _) = *s.closest_on_curve(*tag, &[p]).ok()?.first()?;
                let along = unit(*s.curve_directions(*tag, &[t]).ok()?.first()?)?;
                Some(if dot(along, chord) < 0.0 {
                    scale(along, -1.0)
                } else {
                    along
                })
            };
            match read() {
                Some(d) => ends.entry(node).or_default().push((*id, d)),
                None => unread = true,
            }
        }
    }

    let shells = &mesh.shells;
    let mut out = CadAngles::default();
    let mut bad: Vec<usize> = Vec::new();
    for face in &shells.faces {
        // The edges of this face, and its angle at every corner as the elements have it.
        let mut on_edge: HashSet<(usize, usize)> = HashSet::new();
        let mut angle: BTreeMap<usize, f64> = BTreeMap::new();
        for t in &shells.tris[face.elements.clone()] {
            for i in 0..3 {
                let (a, b, c) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
                on_edge.insert((a.min(b), a.max(b)));
                if ends.contains_key(&a) {
                    let p = mesh.nodes[a];
                    *angle.entry(a).or_default() +=
                        between(sub(mesh.nodes[b], p), sub(mesh.nodes[c], p));
                }
            }
        }
        for (node, seen) in angle {
            let own: Vec<V> = (ends[&node].iter())
                .filter(|(id, _)| {
                    let pieces = mesh.edge_lines.get(id).into_iter().flatten();
                    (pieces.filter(|p| p.contains(&node)))
                        .any(|[a, b]| on_edge.contains(&(*a.min(b), *a.max(b))))
                })
                .map(|(_, d)| *d)
                .collect();
            let exact = match own.as_slice() {
                [a, b] => {
                    let inside = between(*a, *b);
                    let around = 360.0 - inside;
                    if (seen - inside).abs() <= (seen - around).abs() {
                        inside
                    } else {
                        around
                    }
                }
                _ => {
                    bad.push(node);
                    continue;
                }
            };
            *out.corners.entry(node).or_default() += exact;
            out.of_faces.insert((node, face.face), exact);
        }
    }
    for n in &bad {
        out.corners.remove(n);
        out.of_faces.retain(|(node, _), _| node != n);
    }
    // One edge alone is the seam of a round face, not a corner.
    unread |= bad.iter().any(|n| ends[n].len() > 1);
    (out, unread)
}

/// The angle between two directions, in degrees.
fn between(a: V, b: V) -> f64 {
    norm(cross(a, b)).atan2(dot(a, b)).to_degrees()
}
