//! STEP/IGES import: face facts and a coarse display mesh.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use simplesim_core::run::DisplayMesh;
use simplesim_core::{Axis, Face, FaceId, FaceKind, Part, PartEdge, PartEdgeId, Vec3};

use crate::MeshError;
use crate::fit::{
    EdgeFingerprintInput, FingerprintInput, V, add, cross, dot, edge_fingerprint, fingerprint,
    fit_cylinder, fit_sphere, norm, scale, sub, unit,
};
use crate::loose::without_lines;
use crate::session::Session;

/// A CAD part read from a STEP or IGES file.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedPart {
    /// One entry per CAD face; the face id is Gmsh's surface tag.
    pub faces: Vec<Face>,
    /// One entry per CAD edge (curve); the edge id is Gmsh's curve tag, as in
    /// [`topology`](crate::topology) and the volume mesh's `edge_lines`.
    pub edges: Vec<PartEdge>,
    /// Coarse triangulated surface for drawing and picking.
    pub display: DisplayMesh,
}

/// Import a STEP or IGES file from memory. `file_name` is the original name; its
/// extension (`.step`, `.stp`, `.iges`, `.igs`) picks the format. Lengths come out in mm
/// whatever unit the file uses. The file must hold exactly one solid body.
///
/// Face facts:
/// * `area` and `centroid`: OpenCASCADE's exact surface area and centre of area
///   (`gmsh/model/occ/getMass`, `getCenterOfMass`);
/// * `kind`: Gmsh's entity type (`gmsh/model/getType`): Plane, Cylinder, Cone, Sphere,
///   anything else is `Other`;
/// * `normal` (planes): `gmsh/model/getNormal` at the middle of the face's parameter
///   range, signed to point out of the solid (the sign comes from the outward direction of
///   the display triangles, found with `gmsh/model/isInside`);
/// * `axis` and `radius` (cylinders) and `radius` (spheres): fitted to points and normals
///   sampled on the surface (Gmsh 4.13 does not report them); see `fit.rs`. Cones get
///   neither (their radius varies and the fit is not implemented), so both are `None`;
/// * `fingerprint`: kind, area, centroid and normal / axis / radius rounded to 1e-6
///   relative, so re-importing the same file gives the same text.
///
/// Edge facts (see [`part_edge_facts`]): kind, exact length, ends, the point halfway
/// along the parameter range and a fingerprint.
pub fn import_cad(file_name: &str, bytes: &[u8]) -> Result<ImportedPart, MeshError> {
    let ext = cad_extension(file_name, bytes)?;
    let file = TempFile::write(&ext, bytes)?;
    read_logged(|s| import_in_session(s, file.path()))
}

/// Runs `f` in a Gmsh session, clears the model, and adds what Gmsh logged to its errors.
pub(crate) fn read_logged<T>(
    f: impl FnOnce(&mut Session) -> Result<T, MeshError>,
) -> Result<T, MeshError> {
    let mut s = Session::new()?;
    s.logger_start()?;
    let result = f(&mut s);
    let log = s.logger_take();
    let _ = s.clear();
    if result.is_err() {
        // A failed read can leave the STEP parser unusable for later files.
        let _ = s.reset();
    }
    result.map_err(|e| match e {
        // Gmsh's last error is often generic; add the logged errors.
        MeshError::Gmsh(msg) => {
            let errors: Vec<&str> = log
                .iter()
                .filter(|l| l.starts_with("Error"))
                .map(String::as_str)
                .collect();
            if errors.is_empty() {
                MeshError::Gmsh(msg)
            } else {
                MeshError::Gmsh(errors.join("; "))
            }
        }
        other => other,
    })
}

/// The lower-case extension of a STEP/IGES file name, or an error in plain English when
/// the name has another extension or the file is empty.
pub(crate) fn cad_extension(file_name: &str, bytes: &[u8]) -> Result<String, MeshError> {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !matches!(ext.as_str(), "step" | "stp" | "iges" | "igs") {
        return Err(MeshError::Input(format!(
            "SimpleSim opens STEP and IGES files (.step, .stp, .iges, .igs), not \"{file_name}\"."
        )));
    }
    if bytes.is_empty() {
        return Err(MeshError::Input(format!(
            "The file \"{file_name}\" is empty."
        )));
    }
    Ok(ext)
}

/// A temporary file, removed when dropped.
pub(crate) struct TempFile(PathBuf);

static COUNTER: AtomicU64 = AtomicU64::new(0);

impl TempFile {
    pub(crate) fn write(ext: &str, bytes: &[u8]) -> Result<TempFile, MeshError> {
        use std::io::Write;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let name = format!(
            "simplesim-import-{}-{}-{nanos}.{ext}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        let io = |e: std::io::Error| {
            MeshError::Input(format!("SimpleSim could not write a temporary file: {e}"))
        };
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io)?;
        let guard = TempFile(path);
        f.write_all(bytes).map_err(io)?;
        drop(f);
        Ok(guard)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn open_solid(
    s: &mut Session,
    path: &Path,
    heal: bool,
) -> Result<Vec<(i32, i32)>, MeshError> {
    s.clear()?;
    // Gmsh options persist, so set every one we rely on.
    s.set_string("Geometry.OCCTargetUnit", "MM")?;
    let h = if heal { 1.0 } else { 0.0 };
    s.set_number("Geometry.OCCSewFaces", h)?;
    s.set_number("Geometry.OCCMakeSolids", h)?;
    s.open(path)?;
    s.entities(3)
}

/// Opens `part`'s CAD file and returns its solids. For a part that is one body of a file
/// with several, or that was moved, only that solid is left in the model, at its place in
/// the project; its faces and curves are then numbered 1, 2, … in the order of the file, as
/// `Part::faces` and `Part::edges` are. Loose lines beside the only solid of a file are left out too
/// (owner decision 2026-12-23), as the element size goes by the size of the model. Every reader of a part's
/// CAD file opens it here, but for the measuring tool ([`open_with_lines`]).
///
/// The faces and edges are compared with the stored ones, so an unexpected order in the
/// CAD kernel gives an error and never loads on the wrong face.
pub(crate) fn open_part_file(
    s: &mut Session,
    path: &Path,
    part: &Part,
) -> Result<Vec<(i32, i32)>, MeshError> {
    let volumes = open_with_lines(s, path, part)?;
    without_lines(s)?;
    Ok(volumes)
}

/// [`open_part_file`] with the loose lines beside the only solid of a file, which can be measured too.
pub(crate) fn open_with_lines(
    s: &mut Session,
    path: &Path,
    part: &Part,
) -> Result<Vec<(i32, i32)>, MeshError> {
    let mut volumes = open_solid(s, path, false)?;
    if volumes.is_empty() {
        volumes = open_solid(s, path, true)?;
    }
    if part.body.is_none() && part.placement.is_none() {
        return Ok(volumes);
    }
    let volume = match &part.body {
        Some(b) => volumes.get(b.index as usize).copied(),
        None => volumes.first().copied().filter(|_| volumes.len() == 1),
    }
    .ok_or_else(|| {
        MeshError::Input(format!(
            "The body of part '{}' is not in its CAD file. Replace the CAD file.",
            part.name
        ))
    })?;
    isolate(s, volume)?;
    place_volume(s, volume.1, part)?;
    s.occ_synchronize()?;
    let (faces, edges) = solid_tags(s, volume.1)?;
    let in_order = |tags: &[i32]| tags.iter().zip(1..).all(|(t, n)| *t == n);
    if !in_order(&faces) || !in_order(&edges) {
        return Err(MeshError::Gmsh(
            "the CAD reader numbered the faces of a part in an unexpected way".into(),
        ));
    }
    check_numbers(s, volume.1, part, &faces, &edges)?;
    Ok(vec![volume])
}

/// Turns and moves the solid `volume` from its place in the file to the part's. Its faces and
/// edges get new tags, in the order of the old ones; also when the part was not moved.
pub(crate) fn place_volume(s: &mut Session, volume: i32, part: &Part) -> Result<(), MeshError> {
    if let Some((axis, angle)) = part.placement.and_then(|p| p.axis_angle()) {
        s.occ_rotate(&[(3, volume)], axis.to_array(), angle)?;
    }
    let by = part.placement.map_or([0.0; 3], |p| p.offset.to_array());
    s.occ_translate(&[(3, volume)], by)
}

/// The tags of the faces and of the edges of a solid, in order.
pub(crate) fn solid_tags(s: &mut Session, volume: i32) -> Result<(Vec<i32>, Vec<i32>), MeshError> {
    let faces: std::collections::BTreeSet<i32> = (s.boundary(3, volume, false)?.iter())
        .map(|(_, t)| t.abs())
        .collect();
    let edges = solid_curves(s, volume)?;
    Ok((faces.into_iter().collect(), edges.into_iter().collect()))
}

/// Removes everything from the model that is not part of `volume`.
pub(crate) fn isolate(s: &mut Session, volume: (i32, i32)) -> Result<(), MeshError> {
    for dim in [3, 2, 1, 0] {
        let own: std::collections::BTreeSet<i32> = match dim {
            3 => [volume.1].into(),
            2 => {
                let faces = s.boundary(3, volume.1, false)?;
                faces.iter().map(|(_, t)| t.abs()).collect()
            }
            1 => solid_curves(s, volume.1)?,
            _ => {
                let mut points = std::collections::BTreeSet::new();
                for c in solid_curves(s, volume.1)? {
                    points.extend(s.boundary(1, c, false)?.iter().map(|(_, t)| t.abs()));
                }
                points
            }
        };
        let mut others = s.entities(dim)?;
        others.retain(|(_, t)| !own.contains(t));
        if !others.is_empty() {
            s.occ_remove(&others, true)?;
            s.occ_synchronize()?;
        }
    }
    Ok(())
}

/// Compares the open solid, face by face and edge by edge, with what the project stores: face
/// `n` of the part is `face_tags[n - 1]`, and edges likewise.
pub(crate) fn check_numbers(
    s: &mut Session,
    volume: i32,
    part: &Part,
    face_tags: &[i32],
    edge_tags: &[i32],
) -> Result<(), MeshError> {
    let changed = || {
        MeshError::Input(format!(
            "The faces of part '{}' do not match its CAD file. Replace the CAD file.",
            part.name
        ))
    };
    let (lo, hi) = s.bounding_box(3, volume)?;
    let tiny = 1e-5 * norm(sub(hi, lo));
    let same = |s: &mut Session, dim: i32, id: u32, mass: f64, at: Option<Vec3>| {
        let tags = if dim == 2 { face_tags } else { edge_tags };
        let place = (id as usize).checked_sub(1).ok_or_else(changed)?;
        let tag = *tags.get(place).ok_or_else(changed)?;
        let now = s.occ_mass(dim, tag)?;
        let there = match at {
            Some(p) => norm(sub(s.occ_center_of_mass(dim, tag)?, p.to_array())) <= tiny,
            None => true,
        };
        let size = if dim == 2 { tiny * mass.sqrt() } else { tiny };
        if there && (now - mass).abs() <= size.max(1e-6 * mass) {
            Ok(())
        } else {
            Err(changed())
        }
    };
    let faces = part.whole_faces();
    if face_tags.len() != faces.len() {
        return Err(changed());
    }
    for f in faces.iter() {
        same(s, 2, f.id.0, f.area, Some(f.centroid))?;
    }
    let edges = part.whole_edges();
    if edges.is_empty() {
        return Ok(()); // not known (an old project)
    }
    if edge_tags.len() != edges.len() {
        return Err(changed());
    }
    for e in edges.iter() {
        // The middle of a straight edge is its centre; of others only the length is known.
        let at = (e.kind == simplesim_core::EdgeKind::Line).then_some(e.midpoint);
        same(s, 1, e.id.0, e.length, at)?;
    }
    Ok(())
}

fn v3(v: V) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

fn import_in_session(s: &mut Session, path: &Path) -> Result<ImportedPart, MeshError> {
    let mut volumes = open_solid(s, path, false)?;
    if volumes.is_empty() {
        // Surface-only files: try to sew the faces into a solid.
        volumes = open_solid(s, path, true)?;
    }
    if volumes.is_empty() {
        return Err(MeshError::Input(
            "SimpleSim could not find a solid body in this file. Export the part as a solid \
             (not just surfaces) and try again."
                .into(),
        ));
    }
    if volumes.len() > 1 {
        return Err(MeshError::Input(format!(
            "This file has {} solid bodies. SimpleSim 0.1 handles one body per part.",
            volumes.len()
        )));
    }
    import_opened(s, volumes[0].1)
}

/// The facts and drawing of the only solid in the open model.
pub(crate) fn import_opened(s: &mut Session, volume: i32) -> Result<ImportedPart, MeshError> {
    let (lo, hi) = s.bounding_box(-1, -1)?;
    let diag = norm(sub(hi, lo));
    if !(diag > 0.0 && diag.is_finite()) {
        return Err(MeshError::Input(
            "The part in this file has no size.".into(),
        ));
    }
    let surfaces: Vec<i32> = s.entities(2)?.into_iter().map(|(_, t)| t).collect();
    if surfaces.is_empty() {
        return Err(MeshError::Input("This part has no faces.".into()));
    }

    let node_xyz = coarse_mesh(s, diag)?;

    let mut faces = Vec::with_capacity(surfaces.len());
    let mut display = DisplayMesh::default();
    for &tag in &surfaces {
        let id = FaceId(tag as u32);
        let (tris, outward) = face_triangles(s, tag, volume, diag, &node_xyz)?;
        let face = face_facts(s, tag, id, diag, outward)?;
        add_face_to_display(&mut display, id, &tris);
        faces.push(face);
    }
    let edges = part_edge_facts(s, volume, diag)?;
    add_curves_to_display(s, &node_xyz, &mut display)?;
    Ok(ImportedPart {
        faces,
        edges,
        display,
    })
}

/// Coarse surface mesh for display: about diagonal/50, finer on curves. Returns the nodes.
pub(crate) fn coarse_mesh(s: &mut Session, diag: f64) -> Result<HashMap<usize, V>, MeshError> {
    let size = diag / 50.0;
    s.set_number("Mesh.MeshSizeMax", size)?;
    s.set_number("Mesh.MeshSizeMin", size / 20.0)?;
    s.set_number("Mesh.MeshSizeFactor", 1.0)?;
    s.set_number("Mesh.MeshSizeFromCurvature", 24.0)?;
    s.set_number("Mesh.MeshSizeExtendFromBoundary", 1.0)?;
    s.set_number("Mesh.ElementOrder", 1.0)?;
    crate::skin::limit_triangles(s, size / 20.0, size, crate::skin::DRAWING)?;
    s.generate(2, &mut Vec::new())?;
    let (node_tags, coords) = s.nodes()?;
    Ok(node_tags.into_iter().zip(coords).collect())
}

/// The drawing of the solid `volume` open in `s`, whose faces are the given Gmsh surfaces
/// (a piece of a split round face can be several).
pub(crate) fn display_of(
    s: &mut Session,
    volume: i32,
    diag: f64,
    faces: &[(FaceId, Vec<i32>)],
) -> Result<DisplayMesh, MeshError> {
    let node_xyz = coarse_mesh(s, diag)?;
    let mut display = DisplayMesh::default();
    for (id, tags) in faces {
        let mut all = Vec::new();
        for &tag in tags {
            all.append(&mut face_triangles(s, tag, volume, diag, &node_xyz)?.0);
        }
        add_face_to_display(&mut display, *id, &all);
    }
    add_curves_to_display(s, &node_xyz, &mut display)?;
    Ok(display)
}

/// Adds the lines of every curve in the model to the drawing.
fn add_curves_to_display(
    s: &mut Session,
    node_xyz: &HashMap<usize, V>,
    display: &mut DisplayMesh,
) -> Result<(), MeshError> {
    let curves = s.entities(1)?.into_iter().map(|(_, t)| t).collect();
    add_curves(s, &curves, node_xyz, display)
}

/// Adds the lines of the given curves to the drawing.
pub(crate) fn add_curves(
    s: &mut Session,
    curves: &std::collections::BTreeSet<i32>,
    node_xyz: &HashMap<usize, V>,
    display: &mut DisplayMesh,
) -> Result<(), MeshError> {
    for &curve in curves {
        let seg: Vec<[usize; 2]> = s
            .element_nodes(1, curve)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| [c[0], c[1]])
            .collect();
        for line in chain(&seg) {
            let pts: Vec<[f64; 3]> = line
                .iter()
                .filter_map(|n| node_xyz.get(n).copied())
                .collect();
            if pts.len() >= 2 {
                display.edges.push(pts);
            }
        }
    }
    Ok(())
}

/// The CAD edges (curves) of the solid `volume` open in `s` (see [`solid_curves`]), with
/// the facts stored in `Part::edges`:
/// * `id`: Gmsh's curve tag;
/// * `kind`: a straight line (`gmsh/model/getType` "Line"), an arc or full circle (65
///   samples on one circle, the Measure tool's test), or any other curve;
/// * `length`: OpenCASCADE's exact length (`gmsh/model/occ/getMass`);
/// * `start`, `end`, `midpoint`: the curve at the start, end and middle of its
///   parameter range (`gmsh/model/getValue`);
/// * `fingerprint`: kind, length, midpoint and both ends (in either order) rounded to
///   1e-6 of the part's diagonal `diag`, as for section edges.
pub(crate) fn part_edge_facts(
    s: &mut Session,
    volume: i32,
    diag: f64,
) -> Result<Vec<PartEdge>, MeshError> {
    let tags = solid_curves(s, volume)?;
    part_edge_facts_as(s, tags.into_iter().map(|t| (t as u32, t)), diag)
}

/// [`part_edge_facts`] of the given curves under the given ids.
pub(crate) fn part_edge_facts_as(
    s: &mut Session,
    curves: impl IntoIterator<Item = (u32, i32)>,
    diag: f64,
) -> Result<Vec<PartEdge>, MeshError> {
    let mut out = Vec::new();
    for (id, tag) in curves {
        let cad = crate::measure::read_edge(s, tag)?;
        let (t0, t1) = s.curve_bounds(tag)?;
        let pts = s.curve_points(tag, &[t0, t1, 0.5 * (t0 + t1)])?;
        let [start, end, midpoint] = pts.as_slice() else {
            return Err(MeshError::Gmsh(format!(
                "the CAD reader gave no points on edge {tag}"
            )));
        };
        let kind = match cad.kind {
            crate::measure::EdgeKind::Line => simplesim_core::EdgeKind::Line,
            crate::measure::EdgeKind::Circle => simplesim_core::EdgeKind::Arc,
            crate::measure::EdgeKind::Other => simplesim_core::EdgeKind::Other,
        };
        let fingerprint = edge_fingerprint(&EdgeFingerprintInput {
            kind,
            length: cad.length,
            midpoint: *midpoint,
            ends: [*start, *end],
            scale: diag,
        });
        out.push(PartEdge {
            id: PartEdgeId(id),
            kind,
            length: cad.length,
            start: v3(*start),
            end: v3(*end),
            midpoint: v3(*midpoint),
            fingerprint,
            circle: cad.circle.map(|c| simplesim_core::EdgeCircle {
                centre: v3(c.centre),
                normal: v3(c.normal),
                radius: c.radius,
            }),
        });
    }
    Ok(out)
}

/// The face's surface triangles (corner coordinates), wound counter-clockwise seen from
/// outside the solid, and the outward unit normal of its largest triangle.
pub(crate) fn face_triangles(
    s: &mut Session,
    tag: i32,
    volume: i32,
    diag: f64,
    node_xyz: &HashMap<usize, V>,
) -> Result<(Vec<[V; 3]>, Option<V>), MeshError> {
    let mut tris: Vec<[V; 3]> = Vec::new();
    for c in s.element_nodes(2, tag)?.as_chunks::<3>().0 {
        let pts: Option<Vec<V>> = c.iter().map(|n| node_xyz.get(n).copied()).collect();
        if let Some(p) = pts {
            tris.push([p[0], p[1], p[2]]);
        }
    }
    // Largest triangle: its centroid certainly lies on the (trimmed) face.
    let tri_normal = |t: &[V; 3]| cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let Some(big) = tris
        .iter()
        .max_by(|a, b| norm(tri_normal(a)).total_cmp(&norm(tri_normal(b))))
    else {
        return Ok((tris, None));
    };
    let Some(n) = unit(tri_normal(big)) else {
        return Ok((tris, None));
    };
    let c = scale(add(add(big[0], big[1]), big[2]), 1.0 / 3.0);
    let eps = 1e-4 * diag;
    let ahead = s.is_inside(volume, add(c, scale(n, eps)))?;
    let behind = s.is_inside(volume, sub(c, scale(n, eps)))?;
    // The normal points into the solid when stepping forward is inside and back is out.
    let flip = ahead && !behind;
    if flip {
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    let outward = if flip { scale(n, -1.0) } else { n };
    Ok((tris, Some(outward)))
}

pub(crate) fn add_face_to_display(display: &mut DisplayMesh, id: FaceId, tris: &[[V; 3]]) {
    // Vertices are not shared between faces, so creases stay sharp. Within a face they
    // are merged by position and get an area-weighted average normal.
    let base = display.positions.len();
    let mut index: HashMap<[u64; 3], usize> = HashMap::new();
    let mut local_pos: Vec<V> = Vec::new();
    let mut local_nrm: Vec<V> = Vec::new();
    let mut local_tris: Vec<[usize; 3]> = Vec::new();
    for t in tris {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0])); // length = 2 x area
        let mut idx = [0usize; 3];
        for (k, p) in t.iter().enumerate() {
            let key = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
            let i = *index.entry(key).or_insert_with(|| {
                local_pos.push(*p);
                local_nrm.push([0.0; 3]);
                local_pos.len() - 1
            });
            local_nrm[i] = add(local_nrm[i], n);
            idx[k] = i;
        }
        local_tris.push(idx);
    }
    for (p, n) in local_pos.iter().zip(&local_nrm) {
        display.positions.push(*p);
        display.normals.push(unit(*n).unwrap_or([0.0, 0.0, 1.0]));
    }
    for t in local_tris {
        display.triangles.push([
            (base + t[0]) as u32,
            (base + t[1]) as u32,
            (base + t[2]) as u32,
        ]);
        display.triangle_faces.push(id);
    }
}

/// The curves that bound the faces of the solid `volume`, in tag order. A STEP file may
/// also hold curves that are not part of the solid (sketch or construction lines, or the
/// section wires a loft was made from); Gmsh reads and meshes those too, but no element
/// of the solid touches them, so they are not edges of the part.
pub(crate) fn solid_curves(
    s: &mut Session,
    volume: i32,
) -> Result<std::collections::BTreeSet<i32>, MeshError> {
    let mut out = std::collections::BTreeSet::new();
    for (_, face) in s.boundary(3, volume, false)? {
        for (_, curve) in s.boundary(2, face.abs(), false)? {
            out.insert(curve.abs());
        }
    }
    Ok(out)
}

/// Join line segments (node pairs) into polylines.
fn chain(segments: &[[usize; 2]]) -> Vec<Vec<usize>> {
    let mut at: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, s) in segments.iter().enumerate() {
        at.entry(s[0]).or_default().push(i);
        at.entry(s[1]).or_default().push(i);
    }
    let mut used = vec![false; segments.len()];
    let mut lines = Vec::new();
    // Start at open ends first so open curves are one polyline; closed loops after.
    let order: Vec<usize> = {
        let ends = (0..segments.len()).filter(|&i| {
            segments[i]
                .iter()
                .any(|n| at.get(n).is_some_and(|v| v.len() == 1))
        });
        ends.chain(0..segments.len()).collect()
    };
    for start in order {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut line = vec![segments[start][0], segments[start][1]];
        loop {
            let tail = line[line.len() - 1];
            let next = at
                .get(&tail)
                .and_then(|v| v.iter().copied().find(|&i| !used[i]));
            let Some(i) = next else { break };
            used[i] = true;
            let other = if segments[i][0] == tail {
                segments[i][1]
            } else {
                segments[i][0]
            };
            line.push(other);
        }
        lines.push(line);
    }
    lines
}

/// Parametric sample points strictly inside the bounds.
pub(crate) fn sample_uv(lo: [f64; 2], hi: [f64; 2]) -> Vec<[f64; 2]> {
    let fr = [0.1, 0.3, 0.5, 0.7, 0.9];
    let mut out = Vec::new();
    for a in fr {
        for b in fr {
            out.push([lo[0] + a * (hi[0] - lo[0]), lo[1] + b * (hi[1] - lo[1])]);
        }
    }
    out
}

pub(crate) fn face_facts(
    s: &mut Session,
    tag: i32,
    id: FaceId,
    diag: f64,
    outward: Option<V>,
) -> Result<Face, MeshError> {
    let type_name = s.entity_type(2, tag)?;
    let kind = match type_name.to_ascii_lowercase().as_str() {
        "plane" => FaceKind::Plane,
        "cylinder" => FaceKind::Cylinder,
        "cone" => FaceKind::Cone,
        "sphere" => FaceKind::Sphere,
        _ => FaceKind::Other,
    };
    let area = s.occ_mass(2, tag)?;
    let centroid = s.occ_center_of_mass(2, tag)?;
    let (lo, hi) = s.parametrization_bounds(tag)?;

    let mut normal: Option<V> = None;
    let mut axis: Option<(V, V)> = None;
    let mut radius: Option<f64> = None;
    match kind {
        FaceKind::Plane => {
            let mid = [[(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]];
            let n = s.normals(tag, &mid)?;
            if let Some(mut n) = n.first().copied().and_then(unit) {
                // Sign: agree with the outward direction of the display triangles.
                if outward.is_some_and(|o| dot(o, n) < 0.0) {
                    n = scale(n, -1.0);
                }
                normal = Some(n);
            }
        }
        FaceKind::Cylinder | FaceKind::Sphere => {
            let uv = sample_uv(lo, hi);
            let pts = s.surface_points(tag, &uv)?;
            let nrm = s.normals(tag, &uv)?;
            if kind == FaceKind::Cylinder {
                if let Some(f) = fit_cylinder(&pts, &nrm) {
                    axis = Some((f.origin, f.direction));
                    radius = Some(f.radius);
                }
            } else if let Some((_, r)) = fit_sphere(&pts, &nrm) {
                radius = Some(r);
            }
        }
        FaceKind::Cone | FaceKind::Other => {}
    }
    let fp = fingerprint(&FingerprintInput {
        kind,
        area,
        centroid,
        normal,
        axis_direction: axis.map(|(_, d)| d),
        radius,
        scale: diag,
    });
    Ok(Face {
        id,
        kind,
        area,
        centroid: v3(centroid),
        normal: normal.map(v3),
        axis: axis.map(|(o, d)| Axis {
            origin: v3(o),
            direction: v3(d),
        }),
        radius,
        fingerprint: fp,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_joins_a_curve_and_a_loop() {
        let open = chain(&[[1, 2], [3, 2], [3, 4]]);
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].len(), 4);
        let closed = chain(&[[1, 2], [2, 3], [3, 1]]);
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].len(), 4);
    }

    #[test]
    fn rejects_unknown_extensions_and_empty_files() {
        assert!(matches!(
            import_cad("a.stl", b"x"),
            Err(MeshError::Input(_))
        ));
        assert!(matches!(
            import_cad("a.step", b""),
            Err(MeshError::Input(_))
        ));
    }
}
