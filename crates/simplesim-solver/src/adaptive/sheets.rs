//! The places of a shell where the stress may not settle: what `sharp` looks at there (0.9.6, issue
//! #369).
//!
//! A sheet has two kinds of them:
//! * **Points**: an inside corner of its outline, a corner of a held face with more than half of the
//!   sheet round it free, or where the border of a fixture meets a free edge. There the exact stress of the shell model has no limit, like that of a flat 2D shape
//!   with this corner: the turns of the normal follow equations with the same leading terms as the
//!   movements in the plane (A. Rössle, A.-M. Sändig, "Corner singularities and regularity results for
//!   the Reissner/Mindlin plate model", J. Elasticity 103 (2011) 113–135 — to be checked). So the
//!   angles are those that `sharp` has for 2D and solids.
//! * **Lines**: folds and T-joints, the borders of fixtures and of loads, and edges that are held.
//!   Along those the stress of the model usually has a limit. So their shape alone never says that it
//!   has not; the passes must show it, twice. A load on the outline of a sheet is no such line: it goes
//!   into the sheet as an even stress.
//!
//! The edges of joints are not here. The results name the area of every joint
//! ([`simplesim_core::assembly_results::UnreliableArea`]), and that is left out as a whole.
//!
//! A step in the thickness is no such place: the stress jumps there, to a value that settles, and
//! the estimate does not average over it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use simplesim_core::adaptive::SharpKind;
use simplesim_core::run::{FeMesh, PartKeys, Point};
use simplesim_core::{FaceId, PartEdgeId, Project, Study, Target};

use super::sharp::{Found, Hold, INSIDE_ANGLE, Key, border_is_singular, hold_of, pair};
use crate::surface::dot;

/// Sheets that meet at more than this angle (degrees) make a fold, as in the results
/// (`crate::thin::report`).
const FOLD: f64 = 1.0;

/// A face at a piece of an edge, with its normals at both ends.
type Beside = (FaceId, [Point; 2]);

/// The faces and edges of the shells of a study (their keys in the mesh) that fixtures and loads are
/// on.
#[derive(Debug, Default)]
pub(crate) struct OnSheets {
    held_faces: BTreeMap<FaceId, Hold>,
    held_edges: BTreeMap<PartEdgeId, Hold>,
    loaded_faces: BTreeSet<FaceId>,
    loaded_edges: BTreeSet<PartEdgeId>,
}

impl OnSheets {
    pub(crate) fn of(project: &Project, study: &Study) -> Self {
        let mut out = Self::default();
        let keys = PartKeys::of(study.parts().into_iter().filter_map(|p| project.part(p)));
        let places = |t: &Target| -> (Vec<FaceId>, Vec<PartEdgeId>) {
            let part = project.target_part(t).filter(|p| project.is_shell(*p));
            let Some(k) = part.and_then(|part| keys.iter().find(|k| k.part == part)) else {
                return Default::default();
            };
            let edges = match t {
                Target::PartEdges { edges, .. } => edges.iter().map(|e| k.edge(*e)).collect(),
                _ => Vec::new(),
            };
            let faces = project.target_faces(t);
            (faces.iter().map(|f| k.face(f.id)).collect(), edges)
        };
        let fixtures = project.fixture_cell(study.fixture_cell);
        for f in fixtures.iter().flat_map(|c| &c.fixtures) {
            let Some(hold) = hold_of(&f.kind, false).filter(|_| !f.suppressed) else {
                continue;
            };
            let (faces, edges) = places(&f.target);
            for id in faces {
                let h = out.held_faces.entry(id).or_insert(hold);
                *h = (*h).max(hold);
            }
            for id in edges {
                let h = out.held_edges.entry(id).or_insert(hold);
                *h = (*h).max(hold);
            }
        }
        let loads = project.load_cell(study.load_cell);
        for l in (loads.iter().flat_map(|c| &c.loads)).filter(|l| !l.suppressed) {
            let (faces, edges) = places(&l.target);
            out.loaded_faces.extend(faces);
            out.loaded_edges.extend(edges);
        }
        out
    }
}

/// Whether a node belongs to a shell.
pub(crate) fn on_sheet(mesh: &FeMesh, node: usize) -> bool {
    mesh.shells.parts.iter().any(|p| p.nodes.contains(&node))
}

/// The places of all shells that `sharp` has to look at.
pub(crate) fn places(mesh: &FeMesh, on: &OnSheets) -> Found {
    let shells = &mesh.shells;
    // The faces at each piece of a CAD edge.
    let mut beside: HashMap<(usize, usize), Vec<Beside>> = HashMap::new();
    for &[a, b] in mesh.edge_lines.values().flatten() {
        if on_sheet(mesh, a) {
            beside.insert(pair(a, b), Vec::new());
        }
    }
    if beside.is_empty() {
        return Vec::new();
    }
    for (e, t) in shells.tris.iter().enumerate() {
        for [i, j] in [[0, 1], [1, 2], [2, 0]] {
            if let Some(list) = beside.get_mut(&pair(t[i], t[j]))
                && let Some(face) = shells.face_of(e)
            {
                let (i, j) = if t[i] < t[j] { (i, j) } else { (j, i) };
                list.push((face.face, [shells.normals[e][i], shells.normals[e][j]]));
            }
        }
    }

    let least = FOLD.to_radians().cos();
    let mut out: Found = Vec::new();
    // How the outline is held at its corners: for every edge of it that ends there.
    let mut outline: BTreeMap<usize, Vec<(PartEdgeId, Option<Hold>)>> = BTreeMap::new();
    // The edges between held and free faces that end at a node with a known angle.
    let mut borders: BTreeMap<usize, BTreeSet<PartEdgeId>> = BTreeMap::new();
    for (&edge, pieces) in &mesh.edge_lines {
        let own_hold = on.held_edges.get(&edge).copied();
        for &[a, b] in pieces {
            let Some(there) = beside.get(&pair(a, b)) else {
                continue;
            };
            let hold = |f: &FaceId| on.held_faces.get(f).copied();
            let holds = || there.iter().map(|(f, _)| hold(f));
            if let [(face, _)] = there.as_slice() {
                for n in [a, b] {
                    if mesh.cad_angles.corners.contains_key(&n) {
                        let list = outline.entry(n).or_default();
                        if !list.iter().any(|(e, _)| *e == edge) {
                            list.push((edge, own_hold.max(hold(face))));
                        }
                    }
                }
            }
            let folded = match there.as_slice() {
                [(_, m), (_, n)] => (0..2).any(|k| dot(m[k], n[k]) < least),
                [_] => false,
                _ => true,
            };
            let loaded = |f: &FaceId| on.loaded_faces.contains(f);
            let some_loaded = there.iter().any(|(f, _)| loaded(f));
            let kind = if own_hold.is_some() {
                SharpKind::HeldEdge
            } else if holds().min() != holds().max() {
                SharpKind::FixtureBorder
            } else if folded {
                SharpKind::Fold
            } else if there.len() > 1 && on.loaded_edges.contains(&edge)
                || some_loaded && !there.iter().all(|(f, _)| loaded(f))
            {
                SharpKind::LoadBorder
            } else {
                continue;
            };
            out.push((Key::Line(edge), kind, [a, b]));
            if kind == SharpKind::FixtureBorder {
                for n in [a, b] {
                    if mesh.cad_angles.corners.contains_key(&n) {
                        borders.entry(n).or_default().insert(edge);
                    }
                }
            }
        }
    }
    for (node, edges) in borders.into_iter().filter(|(_, e)| e.len() > 1) {
        // The angle of the sheet that is free. Between two held sides more than 180° is an inside
        // corner.
        let all = mesh
            .cad_angles
            .of_faces
            .range((node, FaceId(0))..(node + 1, FaceId(0)));
        let free: f64 = all
            .filter(|((_, f), _)| on.held_faces.get(f) != Some(&Hold::Held))
            .map(|(_, angle)| angle)
            .sum();
        if free >= INSIDE_ANGLE {
            outline.remove(&node);
            let key = Key::Point(edges.into_iter().collect());
            out.push((key, SharpKind::HeldCorner, [node, node]));
        }
    }
    for (node, mut edges) in outline {
        edges.sort_unstable();
        let (Some(&angle), &[(ea, a), (eb, b)]) =
            (mesh.cad_angles.corners.get(&node), edges.as_slice())
        else {
            continue;
        };
        let kind = if angle >= INSIDE_ANGLE {
            SharpKind::InsideCorner
        } else if border_is_singular(a, b, angle) {
            SharpKind::FixtureBorder
        } else {
            continue;
        };
        out.push((Key::Point(vec![ea, eb]), kind, [node, node]));
    }
    out
}
