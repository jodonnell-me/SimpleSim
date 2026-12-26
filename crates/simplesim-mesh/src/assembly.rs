//! The mesh of a study with several parts (0.9.4, issue #340): all parts in one
//! [`FeMesh`], each with nodes of its own.
//!
//! # Where parts touch
//! Parts that touch are cut by each other in the CAD kernel (Gmsh's fragment), so that a
//! touching area is one face that belongs to both solids and gets one mesh. The nodes there
//! are then given to each part separately, and [`MatchedFaces`] says which triangles lie on
//! each other: the solver ties them, or not, as the joint says.
//!
//! The cut is only used when it did what was asked: every solid is still in one piece with
//! its own volume. If not (parts that go into each other a little, or a CAD model with loose
//! tolerances), those parts are meshed on their own. The solver ties their joints by
//! calculation.
//!
//! A joint is only one mesh when that covers **all** of its contact ([`shared_faces`]): what
//! is left of its faces beside the shared ones is measured again, and when any of it still
//! touches (one foot of a bridge a hair above the plate), however little, the solver ties the
//! whole joint.
//!
//! # Faces and edges after the cut
//! The cut gives new faces and edges, sometimes several for one of the part's. A copy of
//! every solid, kept aside, tells which face of the part each piece lies on. An edge that
//! only the cut made (the outline of a small part on a large face) is not an edge of the
//! part and is in no list.
//!
//! # Element size
//! With the automatic size every part has its own, as if it were meshed alone; a typed size
//! is for all parts. Where parts share a face the finer one counts.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use simplesim_core::adaptive::{AssemblyToMesh, JointToMesh, SizeField};
use simplesim_core::run::{
    CadAngles, FeMesh, MatchedFaces, MeshPart, PartKeys, Point, RunControl, Stage,
};
use simplesim_core::{ElementOrder, FaceId, MeshSettings, MeshSize, PartEdgeId, PartId, timing};

use crate::MeshError;
use crate::controls::{self, PartSurfaces};
use crate::fit::{norm, sub};
use crate::import::{read_logged, solid_curves, solid_tags};
use crate::joints::{Piece, inner_points, pieces_touch};
use crate::open_parts::{OpenPart, open_parts};
use crate::session::Session;
use crate::volume::{
    COARSE_NOTE, DEFAULT_CURVATURE, MESHING_SHARE, RawMesh, automatic_size_in, check_cancel,
    check_settings, node_index, read_elements, set_options, set_progress,
};

/// Largest difference (share of the area) between the area two parts share after the cut and
/// the area of their joint. Flat faces agree to round-off; a joint of round faces was
/// measured on a grid of points, which is right within a few percent (see `joints`).
/// A first look only: a small foot that is left out is far below it.
const SAME_AREA: f64 = 0.05;
/// Largest change of a solid's volume that the cut may make (share of the volume).
const SAME_VOLUME: f64 = 1e-6;

/// A solid ready to be meshed.
struct Solid {
    part: PartId,
    volume: i32,
    /// Every face of the part with the surfaces that make it up.
    faces: BTreeMap<FaceId, Vec<i32>>,
    /// Every curve that lies on an edge of the part.
    edges: Vec<(PartEdgeId, i32)>,
}

/// Meshes several parts together; see the module notes and
/// [`simplesim_core::adaptive::StudyMesher::mesh_assembly`]. Progress, Cancel, the element
/// order and the local sizes work as in [`crate::mesh_part`].
pub fn mesh_assembly(
    assembly: &AssemblyToMesh,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    check_cancel(control)?;
    set_progress(control, 0.0);
    check_settings(settings)?;
    let mesh = read_logged(|s| mesh_in(s, assembly, settings, sizes, control))?;
    check_cancel(control)?;
    mesh.validate().map_err(MeshError::Gmsh)?;
    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = MESHING_SHARE;
        p.nodes = Some(mesh.nodes.len());
        p.elements = Some(mesh.tets.len());
    });
    Ok(mesh)
}

fn mesh_in(
    s: &mut Session,
    assembly: &AssemblyToMesh,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    match mesh_once(s, assembly, settings, sizes, control, true) {
        // Parts cut by each other are one body for the mesher. If it cannot fill that, each
        // part on its own may still work, with all joints tied (the results say so).
        Err(MeshError::Gmsh(_)) if !assembly.joints.is_empty() => {
            mesh_once(s, assembly, settings, sizes, control, false)
        }
        done => done,
    }
}

/// `together`: cut the parts that touch by each other.
fn mesh_once(
    s: &mut Session,
    assembly: &AssemblyToMesh,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
    together: bool,
) -> Result<FeMesh, MeshError> {
    let quadratic = settings.element == ElementOrder::Quadratic;
    let mut notes: Vec<String> = Vec::new();
    let (solids, shared) = timing::time("mesh: put the parts together", || {
        put_together(s, assembly, together)
    })?;
    check_cancel(control)?;
    set_progress(control, 0.1);

    // The largest element of every part.
    let mut largest = Vec::with_capacity(solids.len());
    for (solid, part) in solids.iter().zip(&assembly.parts) {
        let (lo, hi) = s.bounding_box(3, solid.volume)?;
        let diag = norm(sub(hi, lo));
        if !(diag > 0.0 && diag.is_finite()) {
            return Err(MeshError::Input(format!(
                "Part '{}' has no size.",
                part.name
            )));
        }
        largest.push(match settings.size {
            MeshSize::Auto => {
                let mut own = Vec::new();
                let size = automatic_size_in(s, solid.volume, diag, &mut own)?;
                if sizes.is_some() {
                    own.retain(|n| n != COARSE_NOTE);
                }
                notes.extend(
                    own.into_iter()
                        .map(|n| format!("Part '{}': {n}", part.name)),
                );
                size
            }
            MeshSize::Value { size } => size,
        });
    }
    let finest = largest.iter().copied().fold(f64::INFINITY, f64::min);
    let coarsest = largest.iter().copied().fold(0.0, f64::max);
    let (_, min_size) = controls::sizes_with_field(settings, finest, sizes);
    let (size, _) = controls::sizes_with_field(settings, coarsest, sizes);
    let scope: Vec<PartSurfaces> = solids
        .iter()
        .map(|x| (x.part, x.faces.clone().into_iter().collect()))
        .collect();
    let scope = controls::Scope::Volumes(scope);
    let mut fields =
        controls::add_fields(s, &scope, &settings.controls, size, min_size, &mut notes)?;
    if let Some(f) = sizes {
        fields.push(controls::add_size_field(s, f)?);
    }
    if finest < coarsest {
        for (solid, own) in solids.iter().zip(&largest) {
            // The part's own size inside it, no limit outside.
            let f = s.field_add("Constant")?;
            s.field_set_numbers(f, "VolumesList", &[f64::from(solid.volume)])?;
            s.field_set_number(f, "VIn", size * own / coarsest)?;
            s.field_set_number(f, "VOut", size)?;
            fields.push(f64::from(f));
        }
    }
    controls::set_background(s, &fields)?;
    let curvature = settings.curvature.unwrap_or(DEFAULT_CURVATURE);
    set_options(s, size, min_size, curvature, quadratic)?;
    check_cancel(control)?;
    timing::time("mesh: Gmsh generate", || s.generate(3, &mut notes))?;
    check_cancel(control)?;
    set_progress(control, 0.8);

    let (tags, coords) = s.nodes()?;
    let xyz: HashMap<usize, Point> = tags.into_iter().zip(coords).collect();
    let mut mesh = FeMesh::default();
    let mut raws = Vec::with_capacity(solids.len());
    let mut unread = false;
    for (solid, keys) in solids
        .iter()
        .zip(PartKeys::of(assembly.parts.iter().copied()))
    {
        // Every curve on its own (by its tag), because an edge may be in pieces now.
        let surfaces: Vec<(FaceId, Vec<i32>)> = solid.faces.clone().into_iter().collect();
        let curves: Vec<(PartEdgeId, i32)> = solid
            .edges
            .iter()
            .map(|&(_, tag)| (PartEdgeId(tag as u32), tag))
            .collect();
        let raw = read_elements(s, solid.volume, &surfaces, &curves, quadratic, control)?;
        let mut own = raw.build(&xyz)?;
        own.edge_lines = raw.edge_lines(&own);
        if settings.adaptive.is_some() {
            let (angles, some) = crate::angles::of_solid(s, &own, &surfaces, &curves)?;
            own.cad_angles = angles;
            unread |= some;
        }
        append(&mut mesh, own, keys, &solid.edges);
        raws.push(raw);
    }
    if unread {
        notes.push(crate::angles::UNREAD_NOTE.to_owned());
    }
    for (joint, shared) in assembly.joints.iter().zip(&shared) {
        if let Some(shared) = shared {
            let m = matched(s, joint, shared, &raws, &mesh)?;
            mesh.matched.push(m);
        }
    }
    mesh.notes = notes;
    Ok(mesh)
}

/// Adds the mesh of one part. Its `edge_lines` are by curve tag; `edges` says which edge of
/// the part each curve lies on.
fn append(mesh: &mut FeMesh, own: FeMesh, keys: PartKeys, edges: &[(PartEdgeId, i32)]) {
    let (first, tets) = (mesh.nodes.len(), mesh.tets.len());
    mesh.nodes.extend(own.nodes);
    mesh.tets
        .extend(own.tets.iter().map(|t| t.map(|n| n + first)));
    mesh.mid
        .extend(own.mid.iter().map(|t| t.map(|n| n + first)));
    for (id, tris) in own.face_tris {
        let tris = tris.into_iter().map(|t| t.map(|n| n + first)).collect();
        mesh.face_tris.insert(keys.face(id), tris);
    }
    let mut left_out = BTreeSet::new();
    let mut angles = CadAngles::default();
    for &(id, tag) in edges {
        let curve = PartEdgeId(tag as u32);
        let Some(lines) = own.edge_lines.get(&curve) else {
            left_out.insert(id);
            continue;
        };
        let to = mesh.edge_lines.entry(keys.edge(id)).or_default();
        to.extend(lines.iter().map(|l| l.map(|n| n + first)));
        if let Some(a) = own.cad_angles.lines.get(&curve) {
            let to = angles.lines.entry(keys.edge(id)).or_default();
            to.extend(a);
        }
    }
    // An edge of which a piece could not be read is left out as a whole, as with one part.
    for id in left_out {
        mesh.edge_lines.remove(&keys.edge(id));
        angles.lines.remove(&keys.edge(id));
    }
    mesh.cad_angles.lines.append(&mut angles.lines);
    mesh.parts.push(MeshPart {
        keys,
        nodes: first..mesh.nodes.len(),
        elements: tets..mesh.tets.len(),
    });
}

/// The faces that both parts of a joint have after the cut.
struct Shared {
    /// The places of its two parts.
    parts: [usize; 2],
    surfaces: Vec<i32>,
}

/// The shared faces of a joint; `None` when they are not all of its contact.
fn shared_faces(
    s: &mut Session,
    joint: &JointToMesh,
    solids: &[Solid],
    assembly: &AssemblyToMesh,
) -> Result<Option<Shared>, MeshError> {
    let place = |k: usize| solids.iter().position(|x| x.part == joint.sides[k].0);
    let (Some(a), Some(b)) = (place(0), place(1)) else {
        return Ok(None);
    };
    // Every surface of a side with the face of the part it lies on.
    let surfaces = |i: usize, k: usize| -> BTreeMap<i32, FaceId> {
        (joint.sides[k].1.iter())
            .filter_map(|f| Some((f, solids[i].faces.get(f)?)))
            .flat_map(|(f, tags)| tags.iter().map(|t| (*t, *f)))
            .collect()
    };
    let (on_a, on_b) = (surfaces(a, 0), surfaces(b, 1));
    let shared: Vec<i32> = (on_a.keys().copied())
        .filter(|t| on_b.contains_key(t))
        .collect();
    let mut area = 0.0;
    for tag in &shared {
        area += s.occ_mass(2, *tag)?;
    }
    if shared.is_empty() || (area - joint.area).abs() > SAME_AREA * joint.area {
        return Ok(None);
    }
    let rest = |i: usize, all: &BTreeMap<i32, FaceId>| -> Vec<Piece> {
        (all.iter().filter(|(t, _)| !shared.contains(t)))
            .map(|(tag, id)| {
                let face = assembly.parts[i].find_face(*id);
                Piece {
                    volume: solids[i].volume,
                    tag: *tag,
                    flat: face.and_then(|f| Some((f.normal?.to_array(), f.centroid.to_array()))),
                }
            })
            .collect()
    };
    if pieces_touch(s, &rest(a, &on_a), &rest(b, &on_b), joint.gap_limit)? {
        return Ok(None);
    }
    Ok(Some(Shared {
        parts: [a, b],
        surfaces: shared,
    }))
}

/// The triangles on the shared faces of a joint, in pairs.
fn matched(
    s: &mut Session,
    joint: &JointToMesh,
    shared: &Shared,
    raws: &[RawMesh],
    mesh: &FeMesh,
) -> Result<MatchedFaces, MeshError> {
    let [a, b] = shared.parts;
    let mut nodes: BTreeSet<[usize; 3]> = BTreeSet::new();
    let n = raws[a].triangle_nodes();
    for tag in &shared.surfaces {
        for t in s
            .element_nodes(if n == 6 { 9 } else { 2 }, *tag)?
            .chunks_exact(n)
        {
            nodes.insert(sorted([t[0], t[1], t[2]]));
        }
    }
    let index = [a, b].map(|i| {
        let first = mesh.parts[i].nodes.start;
        let mut list = node_index(&raws[i].tets);
        list.values_mut().for_each(|n| *n += first);
        list
    });
    let lost = || MeshError::Gmsh("the two sides of a joint do not have the same nodes".into());
    let tag_of: HashMap<usize, usize> = index[0].iter().map(|(t, n)| (*n, *t)).collect();
    let mut triangles = Vec::with_capacity(nodes.len());
    for f in &joint.sides[0].1 {
        let key = mesh.parts[a].keys.face(*f);
        for t in mesh.face_tris.get(&key).into_iter().flatten() {
            let [Some(p), Some(q), Some(r)] = t.map(|n| tag_of.get(&n).copied()) else {
                return Err(lost());
            };
            if !nodes.contains(&sorted([p, q, r])) {
                continue;
            }
            let other = [p, q, r].map(|tag| index[1].get(&tag).copied());
            let [Some(p), Some(q), Some(r)] = other else {
                return Err(lost());
            };
            triangles.push([*t, [p, q, r]]);
        }
    }
    if triangles.len() != nodes.len() {
        return Err(lost());
    }
    Ok(MatchedFaces {
        joint: joint.joint,
        triangles,
    })
}

fn sorted(mut t: [usize; 3]) -> [usize; 3] {
    t.sort_unstable();
    t
}

/// Opens the parts, cuts those that touch by each other, and gives the shared faces of every
/// joint that has one mesh. Parts whose joint does not get one mesh are not cut because of
/// it: round faces a hair apart would have facets that cross, which the mesher refuses in
/// one body.
fn put_together(
    s: &mut Session,
    assembly: &AssemblyToMesh,
    together: bool,
) -> Result<(Vec<Solid>, Vec<Option<Shared>>), MeshError> {
    let mut joints: Vec<&JointToMesh> = assembly.joints.iter().filter(|_| together).collect();
    loop {
        let solids = open(s, assembly, &joints)?;
        let shared = (assembly.joints.iter())
            .map(|j| shared_faces(s, j, &solids, assembly))
            .collect::<Result<Vec<_>, MeshError>>()?;
        let one_mesh: Vec<&JointToMesh> = (assembly.joints.iter().zip(&shared))
            .filter(|(_, shared)| shared.is_some())
            .map(|(j, _)| j)
            .collect();
        if groups(assembly, &one_mesh) == groups(assembly, &joints) {
            return Ok((solids, shared));
        }
        joints = one_mesh; // fewer than before, so this ends
    }
}

/// Opens the parts and cuts those that hang together through `joints` by each other. A group of parts for which that
/// does not work is left as it was.
fn open(
    s: &mut Session,
    assembly: &AssemblyToMesh,
    joints: &[&JointToMesh],
) -> Result<Vec<Solid>, MeshError> {
    let mut groups = groups(assembly, joints);
    loop {
        let opened = open_parts(s, &assembly.parts)?;
        let mut failed = None;
        let mut cut: HashMap<usize, Solid> = HashMap::new();
        for (g, group) in groups.iter().enumerate() {
            match cut_group(s, &opened, group) {
                Ok(Some(solids)) => cut.extend(group.iter().copied().zip(solids)),
                Ok(None) | Err(MeshError::Gmsh(_)) => {
                    failed = Some(g);
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        if let Some(g) = failed {
            // The model is not as it was: start again without this group.
            groups.remove(g);
            continue;
        }
        return Ok(opened
            .iter()
            .enumerate()
            .map(|(i, open)| {
                cut.remove(&i).unwrap_or_else(|| Solid {
                    part: open.part.id,
                    volume: open.volume,
                    faces: open.face_ids().map(|(id, t)| (id, vec![t])).collect(),
                    edges: open.edge_ids().collect(),
                })
            })
            .collect());
    }
}

/// The parts (by place) that hang together through `joints`.
fn groups(assembly: &AssemblyToMesh, joints: &[&JointToMesh]) -> Vec<Vec<usize>> {
    let place = |id: PartId| assembly.parts.iter().position(|p| p.id == id);
    let mut group: Vec<usize> = (0..assembly.parts.len()).collect();
    for j in joints {
        if let (Some(a), Some(b)) = (place(j.sides[0].0), place(j.sides[1].0)) {
            let (from, to) = (group[a].max(group[b]), group[a].min(group[b]));
            for g in group.iter_mut().filter(|g| **g == from) {
                *g = to;
            }
        }
    }
    let mut lists: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, g) in group.into_iter().enumerate() {
        lists.entry(g).or_default().push(i);
    }
    lists.into_values().filter(|l| l.len() > 1).collect()
}

/// Cuts the parts of one group by each other; `None` when a solid did not stay whole.
fn cut_group(
    s: &mut Session,
    opened: &[OpenPart],
    group: &[usize],
) -> Result<Option<Vec<Solid>>, MeshError> {
    // Copies to tell the faces and edges by afterwards.
    let mut copies = Vec::with_capacity(group.len());
    let mut before = Vec::with_capacity(group.len());
    for &i in group {
        let copy = s.occ_copy(&[(3, opened[i].volume)])?;
        let Some(&(_, tag)) = copy.first() else {
            return Ok(None);
        };
        copies.push(tag);
        before.push(s.occ_mass(3, opened[i].volume)?);
    }
    let solids: Vec<(i32, i32)> = group.iter().map(|&i| (3, opened[i].volume)).collect();
    let (out, map) = s.occ_fragment(&solids[..1], &solids[1..])?;
    s.occ_synchronize()?;
    if out.iter().filter(|(d, _)| *d == 3).count() != group.len() {
        return Ok(None);
    }
    let mut done = Vec::with_capacity(group.len());
    let mut used = BTreeSet::new();
    for (k, &i) in group.iter().enumerate() {
        let volume = match map.get(k).map(Vec::as_slice) {
            Some(&[(3, tag)]) => tag,
            _ => return Ok(None),
        };
        let after = s.occ_mass(3, volume)?;
        if (after - before[k]).abs() > SAME_VOLUME * before[k] || !used.insert(volume) {
            return Ok(None);
        }
        let (faces, edges) = solid_tags(s, copies[k])?;
        let open = &opened[i];
        // The copy has its faces and edges in the order of the original.
        let faces: Vec<(FaceId, i32)> = open.face_ids().map(|x| x.0).zip(faces).collect();
        let edges: Vec<(PartEdgeId, i32)> = open.edge_ids().map(|x| x.0).zip(edges).collect();
        let Some(solid) = pieces(s, open.part.id, volume, &faces, &edges)? else {
            return Ok(None);
        };
        done.push(solid);
    }
    let copies: Vec<(i32, i32)> = copies.into_iter().map(|t| (3, t)).collect();
    s.occ_remove(&copies, true)?;
    s.occ_synchronize()?;
    Ok(Some(done))
}

/// Which face and edge of the part every surface and curve of `volume` lies on; `None` when
/// a surface lies on none, or a face is not covered.
fn pieces(
    s: &mut Session,
    part: PartId,
    volume: i32,
    faces: &[(FaceId, i32)],
    edges: &[(PartEdgeId, i32)],
) -> Result<Option<Solid>, MeshError> {
    let (lo, hi) = s.bounding_box(3, volume)?;
    let tiny = 1e-6 * norm(sub(hi, lo));
    let mut found: BTreeMap<FaceId, Vec<i32>> = BTreeMap::new();
    for (_, tag) in s.boundary(3, volume, false)? {
        let tag = tag.abs();
        let mut points: Vec<Point> = inner_points(s, tag, 9)?.into_iter().map(|p| p.2).collect();
        // A few spread over the piece.
        let step = (points.len() / 5).max(1);
        points = points.into_iter().step_by(step).collect();
        let mut on = None;
        for &(id, face) in faces {
            if !points.is_empty() && all_on_face(s, face, &points, tiny)? {
                on = Some(id);
                break;
            }
        }
        let Some(id) = on else {
            return Ok(None);
        };
        found.entry(id).or_default().push(tag);
    }
    for (id, face) in faces {
        let mut area = 0.0;
        for t in found.get(id).into_iter().flatten() {
            area += s.occ_mass(2, *t)?;
        }
        let whole = s.occ_mass(2, *face)?;
        if (area - whole).abs() > SAME_VOLUME.max(tiny / whole.sqrt()) * whole {
            return Ok(None);
        }
    }
    let mut lines = Vec::new();
    for tag in solid_curves(s, volume)? {
        let (from, to) = s.curve_bounds(tag)?;
        let t: Vec<f64> = [0.2, 0.5, 0.8].map(|x| from + x * (to - from)).to_vec();
        let points = s.curve_points(tag, &t)?;
        for &(id, edge) in edges {
            // The bounds first: a curve goes on past the ends of the edge.
            let (lo, hi) = s.bounding_box(1, edge)?;
            let room = 1e-3 * norm(sub(hi, lo)) + tiny;
            let inside = points
                .iter()
                .all(|p| (0..3).all(|k| p[k] >= lo[k] - room && p[k] <= hi[k] + room));
            if !inside {
                continue;
            }
            let near = s.closest_on_curve(edge, &points)?;
            if near
                .iter()
                .zip(&points)
                .all(|((_, q), p)| norm(sub(*q, *p)) <= tiny)
            {
                lines.push((id, tag));
                break;
            }
        }
    }
    Ok(Some(Solid {
        part,
        volume,
        faces: found,
        edges: lines,
    }))
}

/// Whether all `points` lie on face `tag`, inside its outline.
fn all_on_face(s: &mut Session, tag: i32, points: &[Point], tiny: f64) -> Result<bool, MeshError> {
    let (lo, hi) = s.bounding_box(2, tag)?;
    let room = 1e-3 * norm(sub(hi, lo)) + tiny;
    let inside = |p: &Point| (0..3).all(|k| p[k] >= lo[k] - room && p[k] <= hi[k] + room);
    if !points.iter().all(inside) {
        return Ok(false);
    }
    let near = s.closest_on_surface(tag, points)?;
    for (q, p) in near.iter().zip(points) {
        if norm(sub(*q, *p)) > tiny || !s.is_on_surface(tag, *q)? {
            return Ok(false);
        }
    }
    Ok(true)
}
