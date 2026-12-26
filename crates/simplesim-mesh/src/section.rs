//! The 2D shape of a 2D study: the part cut by a plane (or one of its flat faces), its
//! edges, and its triangle mesh (Tri3 draft / Tri6 high quality).
//!
//! Method, all in OpenCASCADE through Gmsh's OCC kernel:
//! * **Plane:** the common part of the solid and a large flat rectangle on the cutting
//!   plane is the cut face(s). **Flat face:** the common part of that face and the same
//!   kind of rectangle (a copy of the face that no longer belongs to the solid).
//! * **Axisymmetric:** every piece of the cut is cut again at the axis; what lies on the
//!   near side, `(p − o)·u ≥ 0`, is kept and the far side is dropped (owner decision,
//!   `docs/UI.md`). The shape is refused ([`CROSSES_AXIS`]) only when nothing is left on
//!   the near side or the axis does not lie in the plane. The far side is then reflected
//!   across the axis and compared with the near side; when they differ by more than 1e-6
//!   of the kept area the shape still uses the near side, with the plain-English note
//!   [`NOT_SYMMETRIC_NOTE`] (never silently).
//! * The solid and everything else is then removed, so only the 2D shape is left.
//!
//! Edges are numbered in an order that depends on geometry only (their midpoints, rounded
//! to 1e-6 of the part size, then length), never on Gmsh's tag numbers, so the same part
//! and section always give the same [`EdgeId`]s and fingerprints. [`mesh_section`] and
//! [`section_shape`] share that code, so the mesh's `edge_segs` use the same ids.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use simplesim_core::adaptive::SizeField;
use simplesim_core::run::{FeMesh, PlaneFrame, Point, RunControl, Stage, tri_area};
use simplesim_core::split::SplitPoint;
use simplesim_core::timing;
use simplesim_core::{
    Axis, EdgeId, EdgeKind, ElementOrder, InPlaneAxes, MeshSettings, MeshSize, Part, Section,
    SectionEdge, SectionSource, Vec3,
};

use crate::MeshError;
use crate::controls;
use crate::fit::{
    EdgeFingerprintInput, V, add, cross, dot, edge_fingerprint, norm, scale, snapped, sub, unit,
};
use crate::import::{TempFile, cad_extension, open_part_file};
use crate::section_size::{COARSE_NOTE_2D, EdgeLine, GRADING, Spot, auto_size_2d};
use crate::session::Session;
use crate::split_points::{self, LiveSection};
use crate::volume::{DEFAULT_CURVATURE, MESHING_SHARE, check_cancel, check_settings, set_progress};

/// The message for an axisymmetric shape that does not lie on one side of its axis.
pub const CROSSES_AXIS: &str = "The 2D shape crosses the axis. Pick another axis or cut plane.";

/// Gmsh element type numbers (gmsh.model.mesh.getElementsByType).
const GMSH_LINE2: i32 = 1;
const GMSH_TRI3: i32 = 2;
const GMSH_LINE3: i32 = 8;
const GMSH_TRI6: i32 = 9;
/// Directions closer than this (sine of the angle) count as parallel / in the plane; the
/// same value as `simplesim_core::validate::DIRECTION_TOLERANCE`.
const DIRECTION_TOLERANCE: f64 = 1e-6;
/// Area (relative to the part diagonal squared) below which a piece of a cut is a sliver.
const EMPTY_AREA: f64 = 1e-9;
/// Note when the two sides of the axis differ (the far side is still dropped).
pub const NOT_SYMMETRIC_NOTE: &str = "The part is not the same on both sides of the axis. The 2D shape uses the side you picked only.";
/// Relative tolerance (of the kept area) of the check that the two sides are mirror
/// images.
const MIRROR_TOLERANCE: f64 = 1e-6;

/// The 2D shape of a section, for drawing and picking edges in the app, and the edge
/// list stored with the section ([`Section::edges`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SectionShape {
    /// The section plane: origin (the axis origin for axisymmetric sections, else the
    /// cutting plane's origin or the flat face's centre) and the in-plane axes.
    pub frame: PlaneFrame,
    /// Exact area of the shape (mm²), from OpenCASCADE.
    pub area: f64,
    /// The edges, with ids 1, 2, 3, ... in a stable geometric order.
    pub edges: Vec<SectionEdge>,
    /// One polyline per edge (same order as `edges`), world mm.
    pub outline: Vec<Vec<Point>>,
    /// Vertex positions of a coarse triangulation of the shape (world mm).
    pub positions: Vec<Point>,
    /// Triangles (indices into `positions`), counter-clockwise in the (u, v) plane.
    pub triangles: Vec<[u32; 3]>,
    /// Plain-English notes for the user, for example [`NOT_SYMMETRIC_NOTE`]. Empty when
    /// there is nothing to say.
    pub notes: Vec<String>,
}

/// An edge of the cut found in Gmsh: its curve tag and facts.
pub(crate) struct CutEdge {
    pub tag: i32,
    pub edge: SectionEdge,
    pub outline: Vec<Point>,
}

/// The cut, left alone in the Gmsh model.
pub(crate) struct Cut {
    frame: PlaneFrame,
    pub faces: Vec<i32>,
    pub edges: Vec<CutEdge>,
    /// Bounding-box diagonal of the part (mm).
    pub part_diag: f64,
    /// Plain-English notes about the cut.
    notes: Vec<String>,
}

fn v3(p: V) -> Vec3 {
    Vec3::new(p[0], p[1], p[2])
}

/// `source` with a piece of a split face replaced by its whole face: split lines of the
/// part do not act in 2D.
fn on_whole_face(part: &Part, source: &SectionSource) -> SectionSource {
    match source {
        SectionSource::FlatFace { face } => SectionSource::FlatFace {
            face: part.whole_face_of(*face).unwrap_or(*face),
        },
        other => other.clone(),
    }
}

/// The plane (point, unit normal) of a section source. Flat faces are looked up in the
/// part's face list, like `Project::section_plane`.
fn plane_of(part: &Part, source: &SectionSource) -> Result<(V, V), MeshError> {
    match source {
        SectionSource::Plane { origin, normal } => {
            let n = unit(normal.to_array()).ok_or_else(|| {
                MeshError::Input("The cutting plane needs a direction (its normal is zero).".into())
            })?;
            Ok((origin.to_array(), n))
        }
        SectionSource::FlatFace { face } => {
            let mut whole = part.whole_faces().iter();
            let f = whole.find(|f| f.id == *face).ok_or_else(|| {
                MeshError::Input(format!(
                    "Face {} is not on the part '{}'.",
                    face.0, part.name
                ))
            })?;
            let n = f.normal.and_then(|n| unit(n.to_array())).ok_or_else(|| {
                MeshError::Input(format!(
                    "Face {} is not flat, so it cannot be the 2D shape.",
                    face.0
                ))
            })?;
            Ok((f.centroid.to_array(), n))
        }
    }
}

/// A unit vector at right angles to `n`.
pub(crate) fn perpendicular(n: V) -> V {
    let helper = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    unit(cross(n, helper)).unwrap_or([0.0, 0.0, 1.0])
}

/// `v` with its sign chosen so its first clearly non-zero component is positive.
fn canonical_sign(v: V) -> V {
    match v.iter().find(|c| c.abs() > 1e-9) {
        Some(c) if *c < 0.0 => scale(v, -1.0),
        _ => v,
    }
}

/// The axis direction (unit), checked to lie in the plane (`point`, `n`): otherwise the
/// shape is said to cross the axis.
fn axis_in_plane(axis: &Axis, point: V, n: V, part_diag: f64) -> Result<V, MeshError> {
    let d = unit(axis.direction.to_array())
        .ok_or_else(|| MeshError::Input("The axis needs a direction (it is zero).".into()))?;
    let off = dot(sub(axis.origin.to_array(), point), n).abs();
    if dot(d, n).abs() > DIRECTION_TOLERANCE || off > DIRECTION_TOLERANCE * part_diag.max(1.0) {
        return Err(MeshError::Input(CROSSES_AXIS.into()));
    }
    Ok(d)
}

/// Checks that `axes` are unit, at right angles and in the plane with normal `n` (and,
/// with an axis, `v` along it); returns the frame.
fn frame_of(
    axes: &InPlaneAxes,
    n: V,
    origin: V,
    axis_dir: Option<V>,
) -> Result<PlaneFrame, MeshError> {
    let (u, v) = (axes.u.to_array(), axes.v.to_array());
    let tol = DIRECTION_TOLERANCE;
    let ok = (norm(u) - 1.0).abs() <= tol
        && (norm(v) - 1.0).abs() <= tol
        && dot(u, v).abs() <= tol
        && dot(u, n).abs() <= tol
        && dot(v, n).abs() <= tol
        && axis_dir.is_none_or(|d| norm(cross(d, v)) <= tol);
    if !ok {
        return Err(MeshError::Input(
            "The 2D shape's in-plane directions must be two unit directions at right angles \
             in its plane (and, for a round body, the second one along the axis)."
                .into(),
        ));
    }
    Ok(PlaneFrame { origin, u, v })
}

/// Load the part's CAD file and return its one solid and its bounding-box diagonal.
fn open_part(s: &mut Session, path: &Path, part: &Part) -> Result<(i32, f64), MeshError> {
    let volumes = open_part_file(s, path, part)?;
    let volume = match volumes.as_slice() {
        [] => {
            return Err(MeshError::Input(
                "SimpleSim could not find a solid body in this part.".into(),
            ));
        }
        [(_, tag)] => *tag,
        many => {
            return Err(MeshError::Input(format!(
                "This part has {} solid bodies. SimpleSim handles one body per part.",
                many.len()
            )));
        }
    };
    let (lo, hi) = s.bounding_box(3, volume)?;
    let diag = norm(sub(hi, lo));
    if !(diag > 0.0 && diag.is_finite()) {
        return Err(MeshError::Input("The part has no size.".into()));
    }
    Ok((volume, diag))
}

/// A square of half-size `half` on the plane through `centre` spanned by `a` and `b`.
pub(crate) fn square(s: &mut Session, centre: V, a: V, b: V, half: f64) -> Result<i32, MeshError> {
    let corner = |i: f64, j: f64| add(centre, add(scale(a, i * half), scale(b, j * half)));
    s.occ_add_polygon_surface(&[
        corner(-1.0, -1.0),
        corner(1.0, -1.0),
        corner(1.0, 1.0),
        corner(-1.0, 1.0),
    ])
}

/// Sum of the areas (mm²) of OpenCASCADE surfaces.
fn total_area(s: &mut Session, faces: &[i32]) -> Result<f64, MeshError> {
    let mut a = 0.0;
    for &f in faces {
        a += s.occ_mass(2, f)?;
    }
    Ok(a)
}

fn surfaces(pairs: &[(i32, i32)]) -> Vec<i32> {
    pairs
        .iter()
        .filter(|(d, _)| *d == 2)
        .map(|(_, t)| *t)
        .collect()
}

/// Cut the part loaded in `s` (solid `volume`) and leave only the 2D shape in the model.
/// With `axis` (origin, unit direction, unit radial direction u), the far half is dropped
/// (see the module notes). Returns the kept faces and plain-English notes.
///
/// Gmsh's intersection of two flat faces returns nothing when one lies wholly inside the
/// other, so the halves are found with cuts: the near part of a piece is the piece minus
/// the far half plane, and the other way round.
fn cut_faces(
    s: &mut Session,
    volume: i32,
    part_diag: f64,
    source: &SectionSource,
    point: V,
    n: V,
    axis: Option<(V, V, V)>,
) -> Result<(Vec<i32>, Vec<String>), MeshError> {
    let (lo, hi) = s.bounding_box(3, volume)?;
    let centre = scale(add(lo, hi), 0.5);
    let full = match source {
        SectionSource::Plane { .. } => {
            // The square's centre: the part's centre moved onto the plane.
            let on_plane = sub(centre, scale(n, dot(sub(centre, point), n)));
            let a = perpendicular(n);
            let rect = square(s, on_plane, a, cross(n, a), 2.0 * part_diag)?;
            surfaces(&s.occ_boolean_entities(2, &[(3, volume)], &[(2, rect)], false, true)?)
        }
        SectionSource::FlatFace { face } => {
            let tag = face.0 as i32;
            if !s.entities(2)?.contains(&(2, tag)) {
                return Err(MeshError::Input(format!(
                    "Face {} is not on this part's CAD model.",
                    face.0
                )));
            }
            vec![tag]
        }
    };
    let mut kept: Vec<i32> = Vec::new();
    let mut extra: Vec<i32> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    match axis {
        None => kept = full,
        Some((o, d, u)) => {
            // The two half planes: r from 0 to well past the part, along the whole axis.
            let reach = 2.0 * part_diag + norm(sub(centre, o));
            let a0 = dot(sub(centre, o), d);
            let mut half_plane = |side: f64| {
                let corner = |r: f64, t: f64| add(o, add(scale(u, side * r), scale(d, a0 + t)));
                s.occ_add_polygon_surface(&[
                    corner(0.0, -reach),
                    corner(reach, -reach),
                    corner(reach, reach),
                    corner(0.0, reach),
                ])
            };
            let near_tool = half_plane(1.0)?;
            let far_tool = half_plane(-1.0)?;
            extra.extend([near_tool, far_tool]);
            extra.extend(full.iter().copied());
            // Every piece is cut at the axis: the near part is kept, the far part dropped.
            let mut far_all: Vec<i32> = Vec::new();
            for piece in full {
                let tool = |t: i32| [(2, t)];
                let near = surfaces(&s.occ_boolean_entities(
                    0,
                    &[(2, piece)],
                    &tool(far_tool),
                    false,
                    false,
                )?);
                let far = surfaces(&s.occ_boolean_entities(
                    0,
                    &[(2, piece)],
                    &tool(near_tool),
                    false,
                    false,
                )?);
                // Slivers along the axis (numerical left-overs) are not part of either side.
                let sliver = EMPTY_AREA * part_diag * part_diag;
                for t in near {
                    if s.occ_mass(2, t)? > sliver {
                        kept.push(t)
                    } else {
                        extra.push(t)
                    }
                }
                for t in far {
                    if s.occ_mass(2, t)? > sliver {
                        far_all.push(t)
                    } else {
                        extra.push(t)
                    }
                }
            }
            extra.extend(far_all.iter().copied());
            // Is the far half the mirror image of the near half? Reflect a copy of it
            // across the plane through the axis at right angles to the section, and
            // measure what the two halves do not share.
            if !kept.is_empty() && !far_all.is_empty() {
                let near_area = total_area(s, &kept)?;
                let far_pairs: Vec<(i32, i32)> = far_all.iter().map(|t| (2, *t)).collect();
                let mirrored = surfaces(&s.occ_copy(&far_pairs)?);
                extra.extend(mirrored.iter().copied());
                let m: Vec<(i32, i32)> = mirrored.iter().map(|t| (2, *t)).collect();
                s.occ_mirror(&m, [u[0], u[1], u[2], -dot(u, o)])?;
                let k: Vec<(i32, i32)> = kept.iter().map(|t| (2, *t)).collect();
                let near_only = surfaces(&s.occ_boolean_entities(0, &k, &m, false, false)?);
                let far_only = surfaces(&s.occ_boolean_entities(0, &m, &k, false, false)?);
                let differ = total_area(s, &near_only)? + total_area(s, &far_only)?;
                extra.extend(
                    near_only
                        .iter()
                        .chain(&far_only)
                        .filter(|t| !kept.contains(t) && !mirrored.contains(t)),
                );
                if differ > MIRROR_TOLERANCE * near_area {
                    notes.push(NOT_SYMMETRIC_NOTE.to_owned());
                }
            }
        }
    }
    if kept.is_empty() {
        return Err(MeshError::Input(match (source, axis) {
            (_, Some(_)) => CROSSES_AXIS.into(),
            (SectionSource::Plane { .. }, None) => {
                "The cutting plane does not go through the part.".into()
            }
            (SectionSource::FlatFace { .. }, None) => {
                "SimpleSim could not make a 2D shape from this face.".into()
            }
        }));
    }
    // Copy the kept faces (a kept face may still belong to the solid, like a flat face
    // used as it is), then remove everything else.
    kept.sort_unstable();
    kept.dedup();
    let originals: Vec<(i32, i32)> = kept.iter().map(|t| (2, *t)).collect();
    let copies = surfaces(&s.occ_copy(&originals)?);
    s.occ_remove(&[(3, volume)], true)?;
    let mut leftovers: Vec<(i32, i32)> = kept.iter().chain(&extra).map(|t| (2, *t)).collect();
    leftovers.sort_unstable();
    leftovers.dedup();
    s.occ_synchronize()?;
    let present: BTreeSet<(i32, i32)> = s.entities(2)?.into_iter().collect();
    leftovers.retain(|e| present.contains(e));
    if !leftovers.is_empty() {
        s.occ_remove(&leftovers, true)?;
    }
    s.occ_synchronize()?;
    let keep: BTreeSet<i32> = copies.iter().copied().collect();
    let stray: Vec<(i32, i32)> = s
        .entities(2)?
        .into_iter()
        .filter(|(_, t)| !keep.contains(t))
        .collect();
    if !stray.is_empty() {
        return Err(MeshError::Gmsh(format!(
            "{} surface(s) of the part were left over after the cut",
            stray.len()
        )));
    }
    Ok((copies, notes))
}

/// Facts of curve `tag`: kind, length, ends (in a direction-free order), midpoint by
/// arc length, and a polyline.
pub(crate) fn curve_facts(
    s: &mut Session,
    tag: i32,
    q: f64,
) -> Result<(SectionEdge, Vec<Point>), MeshError> {
    let kind = match s.entity_type(1, tag)?.to_ascii_lowercase().as_str() {
        "line" => EdgeKind::Line,
        "circle" => EdgeKind::Arc,
        _ => EdgeKind::Other,
    };
    let (t0, t1) = s.curve_bounds(tag)?;
    let point_at = |s: &mut Session, t: f64| -> Result<V, MeshError> {
        s.curve_points(tag, &[t])?
            .first()
            .copied()
            .ok_or_else(|| MeshError::Gmsh(format!("Gmsh gave no point on edge {tag}")))
    };
    let sample = |s: &mut Session, segments: usize| -> Result<(Vec<f64>, Vec<V>), MeshError> {
        let ts: Vec<f64> = (0..=segments)
            .map(|i| t0 + (t1 - t0) * i as f64 / segments as f64)
            .collect();
        let pts = s.curve_points(tag, &ts)?;
        if pts.len() != ts.len() {
            return Err(MeshError::Gmsh(format!(
                "Gmsh gave no points for edge {tag}"
            )));
        }
        Ok((ts, pts))
    };
    let (length, midpoint, mut outline) = match kind {
        // Lines and circles: OpenCASCADE's length is exact, and the parameter is in
        // proportion to arc length.
        EdgeKind::Line | EdgeKind::Arc => {
            let segments = if kind == EdgeKind::Line {
                1
            } else {
                ((t1 - t0).abs() / std::f64::consts::TAU * 72.0)
                    .ceil()
                    .max(4.0) as usize
            };
            let (_, outline) = sample(s, segments)?;
            let midpoint = point_at(s, 0.5 * (t0 + t1))?;
            (s.occ_mass(1, tag)?, midpoint, outline)
        }
        // Other curves (ellipses, splines): OpenCASCADE's length uses a fixed Gauss rule
        // and can be off by 1e-4, so the length is the fine polyline length improved by
        // Richardson extrapolation (chord error goes as h²: L = (4·L(h/2) − L(h)) / 3),
        // and the midpoint is halfway along the fine polyline.
        EdgeKind::Other => {
            const FINE: usize = 1024;
            const DRAWN: usize = 128;
            let (ts, pts) = sample(s, FINE)?;
            let mut acc = vec![0.0];
            for w in pts.windows(2) {
                acc.push(acc[acc.len() - 1] + norm(sub(w[1], w[0])));
            }
            let fine = acc[acc.len() - 1];
            let coarse: f64 = pts
                .iter()
                .step_by(2)
                .collect::<Vec<_>>()
                .windows(2)
                .map(|w| norm(sub(*w[1], *w[0])))
                .sum();
            let length = (4.0 * fine - coarse) / 3.0;
            let i = acc
                .iter()
                .position(|l| *l >= fine / 2.0)
                .unwrap_or(0)
                .max(1);
            let span = (acc[i] - acc[i - 1]).max(1e-300);
            let f = ((fine / 2.0 - acc[i - 1]) / span).clamp(0.0, 1.0);
            let midpoint = point_at(s, ts[i - 1] + f * (ts[i] - ts[i - 1]))?;
            let outline = pts.into_iter().step_by(FINE / DRAWN).collect();
            (length, midpoint, outline)
        }
    };
    let (mut start, mut end) = (outline[0], outline[outline.len() - 1]);
    let key = |p: V| snapped(p, q);
    if key(end) < key(start) {
        std::mem::swap(&mut start, &mut end);
        outline.reverse();
    }
    let fingerprint = edge_fingerprint(&EdgeFingerprintInput {
        kind,
        length,
        midpoint,
        ends: [start, end],
        scale: q / 1e-6,
    });
    Ok((
        SectionEdge {
            id: EdgeId(0),
            kind,
            length,
            start: v3(start),
            end: v3(end),
            midpoint: v3(midpoint),
            fingerprint,
        },
        outline,
    ))
}

/// The edges of the kept faces, numbered in a stable geometric order.
fn cut_edges(s: &mut Session, faces: &[i32], part_diag: f64) -> Result<Vec<CutEdge>, MeshError> {
    let mut curves: BTreeSet<i32> = BTreeSet::new();
    for &f in faces {
        for (d, t) in s.boundary(2, f, false)? {
            if d == 1 {
                curves.insert(t.abs());
            }
        }
    }
    let q = 1e-6 * part_diag;
    let mut edges = Vec::with_capacity(curves.len());
    for tag in curves {
        let (edge, outline) = curve_facts(s, tag, q)?;
        edges.push(CutEdge { tag, edge, outline });
    }
    let sort_key = |e: &CutEdge| {
        let m = snapped(e.edge.midpoint.to_array(), q);
        let st = snapped(e.edge.start.to_array(), q);
        let l = (e.edge.length / q).round();
        (m, l, st)
    };
    edges.sort_by(|a, b| {
        let (ka, kb) = (sort_key(a), sort_key(b));
        ka.0.partial_cmp(&kb.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(ka.1.total_cmp(&kb.1))
            .then(ka.2.partial_cmp(&kb.2).unwrap_or(std::cmp::Ordering::Equal))
    });
    for (i, e) in edges.iter_mut().enumerate() {
        e.edge.id = EdgeId(i as u32 + 1);
    }
    Ok(edges)
}

/// Load `part`, cut it as `source` / `axes` / `axis` say, and leave only the 2D shape in
/// the Gmsh model.
fn make_cut(
    s: &mut Session,
    path: &Path,
    part: &Part,
    source: &SectionSource,
    axes: &InPlaneAxes,
    axis: Option<&Axis>,
) -> Result<Cut, MeshError> {
    let source = &on_whole_face(part, source);
    let (point, n) = plane_of(part, source)?;
    let (volume, part_diag) = open_part(s, path, part)?;
    let axis_dir = match axis {
        Some(a) => Some(axis_in_plane(a, point, n, part_diag)?),
        None => None,
    };
    let origin = axis.map_or(point, |a| a.origin.to_array());
    let frame = frame_of(axes, n, origin, axis_dir)?;
    let axis_frame = axis_dir.map(|d| (origin, d, frame.u));
    let (faces, notes) = cut_faces(s, volume, part_diag, source, point, n, axis_frame)?;
    let edges = cut_edges(s, &faces, part_diag)?;
    Ok(Cut {
        frame,
        faces,
        edges,
        part_diag,
        notes,
    })
}

/// Runs `f` with the part's CAD file loaded in a Gmsh session, then clears the model.
fn with_part<T>(
    part: &Part,
    f: impl FnOnce(&mut Session, &Path) -> Result<T, MeshError>,
) -> Result<T, MeshError> {
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    let mut s = Session::new()?;
    s.logger_start()?;
    let result = f(&mut s, file.path());
    let log = s.logger_take();
    let _ = s.clear();
    if matches!(result, Err(MeshError::Gmsh(_))) {
        // A failed read can leave the STEP parser unusable for later files.
        let _ = s.reset();
    }
    result.map_err(|e| match e {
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

/// The 2D shape of `part` for a section made from `source`, with in-plane directions
/// `axes` and, for an axisymmetric study, the symmetry `axis` (it must lie in the plane;
/// `axes.v` along it and `axes.u` pointing to the kept side).
///
/// The edges (ids, kind, length, ends, midpoint, fingerprint) are the list to store with
/// the section ([`Section::edges`]); the same part and inputs always give the same ids
/// and fingerprints. Errors are in plain English, for example [`CROSSES_AXIS`].
pub fn section_shape(
    part: &Part,
    source: &SectionSource,
    axes: &InPlaneAxes,
    axis: Option<&Axis>,
) -> Result<SectionShape, MeshError> {
    let nothing = |_: &mut Session, _: &Cut| Ok(None);
    Ok(shape_and(part, source, axes, axis, nothing)?.0)
}

/// The shape of `section` before its edges are divided, its edges divided by `points`
/// (`None` without points), and the part's diagonal.
pub(crate) fn shape_with_points(
    part: &Part,
    section: &Section,
    points: &[SplitPoint],
) -> Result<(SectionShape, Option<LiveSection>, f64), MeshError> {
    shape_and(
        part,
        &section.source,
        &section.axes,
        section.axis.as_ref(),
        |s, cut| {
            check_stored_edges(section, &cut.edges)?;
            split_points::divide(s, cut, points)
        },
    )
}

/// Like [`shape_with_points`], without the shape.
pub(crate) fn edges_with_points(
    part: &Part,
    section: &Section,
    points: &[SplitPoint],
) -> Result<(Option<LiveSection>, f64), MeshError> {
    with_part(part, |s, path| {
        let axis = section.axis.as_ref();
        let cut = make_cut(s, path, part, &section.source, &section.axes, axis)?;
        check_stored_edges(section, &cut.edges)?;
        Ok((split_points::divide(s, &cut, points)?, cut.part_diag))
    })
}

/// The 2D shape, and what `after` makes of the cut once the shape is read.
fn shape_and(
    part: &Part,
    source: &SectionSource,
    axes: &InPlaneAxes,
    axis: Option<&Axis>,
    after: impl FnOnce(&mut Session, &Cut) -> Result<Option<LiveSection>, MeshError>,
) -> Result<(SectionShape, Option<LiveSection>, f64), MeshError> {
    with_part(part, |s, path| {
        let cut = make_cut(s, path, part, source, axes, axis)?;
        let area = total_area(s, &cut.faces)?;
        // A coarse triangulation for drawing: about 50 elements along the diagonal.
        let diag = outline_diagonal(&cut.edges).unwrap_or(cut.part_diag);
        let size = diag / 50.0;
        s.set_number("Mesh.MeshSizeMax", size)?;
        s.set_number("Mesh.MeshSizeMin", size / 20.0)?;
        s.set_number("Mesh.MeshSizeFactor", 1.0)?;
        s.set_number("Mesh.MeshSizeFromCurvature", 24.0)?;
        s.set_number("Mesh.MeshSizeExtendFromBoundary", 1.0)?;
        s.set_number("Mesh.ElementOrder", 1.0)?;
        s.set_number("Mesh.HighOrderOptimize", 0.0)?;
        s.set_number("Mesh.SaveAll", 0.0)?;
        // Straight elements for the drawing: there is nothing to note.
        s.generate(2, &mut Vec::new())?;
        let (tags, coords) = s.nodes()?;
        let xyz: HashMap<usize, Point> = tags.into_iter().zip(coords).collect();
        let mut index: HashMap<usize, u32> = HashMap::new();
        let mut positions: Vec<Point> = Vec::new();
        let mut triangles: Vec<[u32; 3]> = Vec::new();
        for &f in &cut.faces {
            for c in s.element_nodes(GMSH_TRI3, f)?.as_chunks::<3>().0 {
                let mut t = [0u32; 3];
                for (k, tag) in c.iter().enumerate() {
                    let p = *xyz.get(tag).ok_or_else(|| {
                        MeshError::Gmsh(format!("Gmsh gave no position for node {tag}"))
                    })?;
                    t[k] = *index.entry(*tag).or_insert_with(|| {
                        positions.push(p);
                        (positions.len() - 1) as u32
                    });
                }
                let corners = [t[0] as usize, t[1] as usize, t[2] as usize];
                if tri_area(&cut.frame, &positions, &corners) < 0.0 {
                    t.swap(1, 2);
                }
                triangles.push(t);
            }
        }
        let live = after(s, &cut)?;
        let part_diag = cut.part_diag;
        let (edges, outline) = cut.edges.into_iter().map(|e| (e.edge, e.outline)).unzip();
        let shape = SectionShape {
            frame: cut.frame,
            area,
            edges,
            outline,
            positions,
            triangles,
            notes: cut.notes,
        };
        Ok((shape, live, part_diag))
    })
}

/// Diagonal (mm) of the bounding box of the edges' polylines.
fn outline_diagonal(edges: &[CutEdge]) -> Option<f64> {
    let pts: Vec<Point> = edges
        .iter()
        .flat_map(|e| e.outline.iter().copied())
        .collect();
    let (lo, hi) = simplesim_core::run::bounds_of(&pts)?;
    let d = norm(sub(hi, lo));
    (d > 0.0 && d.is_finite()).then_some(d)
}

/// Suggested in-plane directions for a section made from `source`.
///
/// Without an axis, `v` is the world's up direction (Z) laid onto the plane (Y when the
/// plane is level) and `u` is at right angles to it in the plane, pointing the positive
/// way. With an axis (axisymmetric), `v` points along the axis as given and `u` is the
/// radial direction towards the side where most of the cut part lies; this needs Gmsh
/// (the cut is made to find that side). The axis must lie in the plane, otherwise the
/// result is the [`CROSSES_AXIS`] error.
pub fn suggest_axes(
    part: &Part,
    source: &SectionSource,
    axis: Option<&Axis>,
) -> Result<InPlaneAxes, MeshError> {
    let source = &on_whole_face(part, source);
    let (point, n) = plane_of(part, source)?;
    let Some(axis) = axis else {
        let up = [0.0, 0.0, 1.0];
        let lay = sub(up, scale(n, dot(up, n)));
        let v = unit(lay).filter(|_| norm(lay) > 1e-3).unwrap_or_else(|| {
            let y = [0.0, 1.0, 0.0];
            unit(sub(y, scale(n, dot(y, n)))).unwrap_or_else(|| perpendicular(n))
        });
        let u = canonical_sign(cross(v, n));
        return Ok(InPlaneAxes { u: v3(u), v: v3(v) });
    };
    with_part(part, |s, path| {
        let (volume, part_diag) = open_part(s, path, part)?;
        let d = axis_in_plane(axis, point, n, part_diag)?;
        let o = axis.origin.to_array();
        let w = cross(n, d);
        let (faces, _) = cut_faces(s, volume, part_diag, source, point, n, None)?;
        // Area-weighted centre of the whole cut.
        let (mut a, mut c) = (0.0, [0.0; 3]);
        for f in faces {
            let af = s.occ_mass(2, f)?;
            c = add(c, scale(s.occ_center_of_mass(2, f)?, af));
            a += af;
        }
        let r = if a > 0.0 {
            dot(sub(scale(c, 1.0 / a), o), w)
        } else {
            0.0
        };
        let u = if r < -1e-9 * part_diag {
            scale(w, -1.0)
        } else {
            w
        };
        Ok(InPlaneAxes { u: v3(u), v: v3(d) })
    })
}

/// The cutting plane for the "Through axis" option: the plane that contains `axis` and
/// stands upright where it can (it contains the world's up direction Z, or, for an axis
/// along Z, the X direction). The plane's origin is the axis origin. `None` when the axis
/// has no direction.
pub fn plane_from_axis(axis: &Axis) -> Option<SectionSource> {
    let d = unit(axis.direction.to_array())?;
    let helper = if dot(d, [0.0, 0.0, 1.0]).abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let n = canonical_sign(unit(cross(d, helper))?);
    Some(SectionSource::Plane {
        origin: axis.origin,
        normal: v3(n),
    })
}

/// Make the 2D triangle mesh of `section` of `part` with `settings`.
///
/// * The shape is cut exactly as [`section_shape`] cuts it, and `edge_segs` uses the same
///   [`EdgeId`]s as `section_shape(...).edges` (matched by Gmsh curve). When
///   `section.edges` is not empty, every stored edge must still be found with the same id
///   and fingerprint; otherwise the result is a plain-English error asking the user to
///   edit the section again.
/// * [`ElementOrder::Linear`] gives Tri3; [`ElementOrder::Quadratic`] gives Tri6 whose
///   mid-edge nodes on curved edges lie on the true CAD curve; `tri_mid` holds the mid
///   nodes of edges (0,1), (1,2), (2,0).
/// * Nodes are in world coordinates on the section plane; `plane` is the section frame
///   (axisymmetric: origin on the axis, u radial, v along the axis). Triangles run
///   counter-clockwise in (u, v). Axisymmetric nodes within 1e-9 of the section size of
///   the axis are put exactly on it (r = 0).
/// * Size: [`MeshSize::Auto`] starts from [`auto_size`](crate::auto_size) of the shape's
///   diagonal, caps it at the narrowest width / 2.5 and makes the mesh finer close to
///   curved edges (3 times the curvature setting's elements per full circle, growing away
///   from the edge), within an element-count guard (see the `section_size` module).
///   `Value { size }` is used as given. `min_size` and `curvature` as in
///   [`mesh_part`](crate::mesh_part).
/// * `notes` carries the shape's notes (for example [`NOT_SYMMETRIC_NOTE`]) and
///   [`COARSE_NOTE_2D`] when the guard kept the automatic mesh coarser.
/// * Progress and Cancel as in [`mesh_part`](crate::mesh_part): Cancel is checked between
///   the steps. The returned mesh has passed [`FeMesh::validate`].
pub fn mesh_section(
    part: &Part,
    section: &Section,
    settings: &MeshSettings,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    mesh_section_sized(part, section, settings, None, control)
}

/// [`mesh_section`] with the element sizes of an adaptive pass on top, as in
/// [`mesh_part_sized`](crate::mesh_part_sized). With `None` this is exactly
/// [`mesh_section`].
pub fn mesh_section_sized(
    part: &Part,
    section: &Section,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    check_cancel(control)?;
    set_progress(control, 0.0);
    check_settings(settings)?;
    let mesh = with_part(part, |s, path| {
        let cut_stage = timing::Stage::begin("mesh 2D: read the part and cut the section");
        let cut = make_cut(
            s,
            path,
            part,
            &section.source,
            &section.axes,
            section.axis.as_ref(),
        )?;
        check_stored_edges(section, &cut.edges)?;
        cut_stage.end();
        check_cancel(control)?;
        set_progress(control, 0.1);
        let mut mesh = mesh_cut(s, &cut, section, settings, sizes, control)?;
        let mut notes = cut.notes;
        notes.append(&mut mesh.notes);
        mesh.notes = notes;
        Ok(mesh)
    })?;
    check_cancel(control)?;
    mesh.validate().map_err(MeshError::Gmsh)?;
    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = MESHING_SHARE;
        p.nodes = Some(mesh.nodes.len());
        p.elements = Some(mesh.tris.len());
    });
    Ok(mesh)
}

/// Refuses to mesh when the section's stored edges (which fixtures and loads refer to)
/// are not the edges the cut gives now, so a load can never land on another edge. An
/// empty stored list means "not known yet" and is accepted.
fn check_stored_edges(section: &Section, found: &[CutEdge]) -> Result<(), MeshError> {
    let same = section.whole_edges().iter().all(|stored| {
        found
            .iter()
            .any(|f| f.edge.id == stored.id && f.edge.fingerprint == stored.fingerprint)
    });
    if same {
        Ok(())
    } else {
        Err(MeshError::Input(format!(
            "The 2D shape of section '{}' no longer matches the part. Edit the section and \
             press OK to find its edges again.",
            section.name
        )))
    }
}

fn mesh_cut(
    s: &mut Session,
    cut: &Cut,
    section: &Section,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    let quadratic = settings.element == ElementOrder::Quadratic;
    let diag = outline_diagonal(&cut.edges).unwrap_or(cut.part_diag);
    let curvature = settings.curvature.unwrap_or(DEFAULT_CURVATURE);
    let mut notes: Vec<String> = Vec::new();
    let (size, spots) = match settings.size {
        MeshSize::Auto => {
            let lines: Vec<EdgeLine> = cut
                .edges
                .iter()
                .map(|e| EdgeLine {
                    pts: e.outline.iter().map(|p| cut.frame.to_local(*p)).collect(),
                    curved: e.edge.kind != EdgeKind::Line,
                })
                .collect();
            let area = total_area(s, &cut.faces)?;
            let plan = auto_size_2d(&lines, area, diag, curvature);
            if plan.coarse {
                notes.push(COARSE_NOTE_2D.to_owned());
            }
            (plan.size, plan.spots)
        }
        MeshSize::Value { size } => (size, Vec::new()),
    };
    // The size above belongs to the whole shape; split points do not change it.
    let (faces, edges) = match split_points::divide(s, cut, &section.split_points)? {
        None => {
            let edges: Vec<(EdgeId, i32)> = cut.edges.iter().map(|e| (e.edge.id, e.tag)).collect();
            (cut.faces.clone(), edges)
        }
        Some(live) => {
            let ids = split_points::stored_ids(section, &live, cut.part_diag)?;
            let tags = live.edges.iter().map(|e| e.edge.tag);
            (live.faces, ids.into_iter().zip(tags).collect())
        }
    };
    if sizes.is_some() {
        // The adaptive sizes make the mesh finer where it matters.
        notes.retain(|n| n != COARSE_NOTE_2D);
    }
    let (size, min_size) = controls::sizes_with_field(settings, size, sizes);
    let mut fields = spot_fields(s, &cut.frame, &spots, size, min_size)?;
    let scope = controls::Scope::Section {
        section: section.id,
        edges: edges.clone(),
    };
    fields.extend(controls::add_fields(
        s,
        &scope,
        &settings.controls,
        size,
        min_size,
        &mut notes,
    )?);
    if let Some(f) = sizes {
        fields.push(controls::add_size_field(s, f)?);
    }
    controls::set_background(s, &fields)?;
    // Gmsh options persist between runs, so set every one we rely on.
    s.set_number("Mesh.MeshSizeMax", size)?;
    s.set_number("Mesh.MeshSizeMin", min_size)?;
    s.set_number("Mesh.MeshSizeFactor", 1.0)?;
    s.set_number("Mesh.MeshSizeFromCurvature", f64::from(curvature))?;
    s.set_number("Mesh.MeshSizeExtendFromBoundary", 1.0)?;
    s.set_number("Mesh.ElementOrder", if quadratic { 2.0 } else { 1.0 })?;
    // Mid nodes follow the CAD geometry, not the straight chords.
    s.set_number("Mesh.SecondOrderLinear", 0.0)?;
    // Smooth only the bad curved elements (1: optimisation of elements with poor or negative
    // Jacobians), not every curved node by the elastic analogy (2, used up to 0.8.x). Owner
    // decision 2026-12-20 (docs/OPEN_QUESTIONS.md item 12): about 9 times faster Tet10
    // meshing (475 000-unknown bracket: 41 s to 4.6 s); the mesh changes, so results move a
    // little, all inside their benchmark bands.
    s.set_number("Mesh.HighOrderOptimize", if quadratic { 1.0 } else { 0.0 })?;
    s.set_number("Mesh.Optimize", 1.0)?;
    s.set_number("Mesh.SaveAll", 0.0)?;
    check_cancel(control)?;
    timing::time("mesh 2D: Gmsh generate", || s.generate(2, &mut notes))?;
    check_cancel(control)?;
    set_progress(control, 0.8);

    let fetch = timing::Stage::begin("mesh 2D: read nodes and elements from Gmsh");
    let (tags, coords) = s.nodes()?;
    let xyz: HashMap<usize, Point> = tags.into_iter().zip(coords).collect();
    let (tri_type, tri_n, line_type, line_n) = if quadratic {
        (GMSH_TRI6, 6, GMSH_LINE3, 3)
    } else {
        (GMSH_TRI3, 3, GMSH_LINE2, 2)
    };
    let mut raw_tris: Vec<usize> = Vec::new();
    for &f in &faces {
        raw_tris.extend(s.element_nodes(tri_type, f)?);
    }
    let mut raw_lines: Vec<(EdgeId, Vec<usize>)> = Vec::with_capacity(edges.len());
    for &(id, tag) in &edges {
        raw_lines.push((id, s.element_nodes(line_type, tag)?));
    }
    fetch.end();
    check_cancel(control)?;
    let snap = section.axis.is_some().then_some(1e-9 * diag);
    let _convert = timing::Stage::begin("mesh 2D: convert to our mesh");
    let mut mesh = build_mesh(&xyz, &raw_tris, tri_n, &raw_lines, line_n, cut.frame, snap)?;
    if settings.adaptive.is_some() {
        let (angles, unread) = crate::angles::of_section(s, &mesh, &edges);
        mesh.cad_angles = angles;
        if unread {
            notes.push(crate::angles::UNREAD_NOTE.to_owned());
        }
    }
    mesh.notes = notes;
    Ok(mesh)
}

/// Make one Gmsh ball field per finer spot of the automatic 2D size (its size inside,
/// growing by [`GRADING`] of the distance to `size` outside) and return their tags; the
/// caller makes the smallest of them (and of the mesh controls) the background size.
/// Spots are never finer than `min_size`. The fields belong to the model, which
/// `with_part` clears afterwards.
fn spot_fields(
    s: &mut Session,
    frame: &PlaneFrame,
    spots: &[Spot],
    size: f64,
    min_size: f64,
) -> Result<Vec<f64>, MeshError> {
    let mut balls: Vec<f64> = Vec::with_capacity(spots.len());
    for spot in spots {
        let inner = spot.size.max(min_size);
        if inner >= size {
            continue;
        }
        let c = frame.to_world(spot.at);
        let b = s.field_add("Ball")?;
        s.field_set_number(b, "Radius", spot.radius)?;
        s.field_set_number(b, "Thickness", (size - inner) / GRADING)?;
        s.field_set_number(b, "VIn", inner)?;
        s.field_set_number(b, "VOut", size)?;
        s.field_set_number(b, "XCenter", c[0])?;
        s.field_set_number(b, "YCenter", c[1])?;
        s.field_set_number(b, "ZCenter", c[2])?;
        balls.push(f64::from(b));
    }
    Ok(balls)
}

/// Convert Gmsh's nodes and elements into a 2D [`FeMesh`]: compact node numbers (in tag
/// order, so the result is deterministic), counter-clockwise triangles in the frame,
/// boundary segments per edge. With `snap_axis`, nodes closer than that to the axis
/// (r = 0 in the frame) are put on it.
fn build_mesh(
    xyz: &HashMap<usize, Point>,
    raw_tris: &[usize],
    tri_n: usize,
    raw_lines: &[(EdgeId, Vec<usize>)],
    line_n: usize,
    frame: PlaneFrame,
    snap_axis: Option<f64>,
) -> Result<FeMesh, MeshError> {
    let mut used: Vec<usize> = raw_tris.to_vec();
    used.sort_unstable();
    used.dedup();
    let mut index: HashMap<usize, usize> = HashMap::with_capacity(used.len());
    let mut nodes: Vec<Point> = Vec::with_capacity(used.len());
    for tag in used {
        let mut p = *xyz
            .get(&tag)
            .ok_or_else(|| MeshError::Gmsh(format!("Gmsh gave no position for node {tag}")))?;
        if let Some(tol) = snap_axis {
            let r = frame.to_local(p)[0];
            if r.abs() <= tol {
                p = sub(p, scale(frame.u, r));
            }
        }
        index.insert(tag, nodes.len());
        nodes.push(p);
    }
    let node = |tag: usize| -> Result<usize, MeshError> {
        index.get(&tag).copied().ok_or_else(|| {
            MeshError::Gmsh(format!("an edge uses node {tag}, which no element has"))
        })
    };
    let quadratic = tri_n == 6;
    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(raw_tris.len() / tri_n.max(1));
    let mut tri_mid: Vec<[usize; 3]> = Vec::new();
    for c in raw_tris.chunks_exact(tri_n) {
        let mut t = [node(c[0])?, node(c[1])?, node(c[2])?];
        // Gmsh's Tri6 lists the mid nodes of edges (0,1), (1,2), (2,0) after the corners.
        let mut m = if quadratic {
            [node(c[3])?, node(c[4])?, node(c[5])?]
        } else {
            [0; 3]
        };
        if tri_area(&frame, &nodes, &t) < 0.0 {
            // Corners (0, 2, 1): edges (0,2), (2,1), (1,0).
            t.swap(1, 2);
            m = [m[2], m[1], m[0]];
        }
        tris.push(t);
        if quadratic {
            tri_mid.push(m);
        }
    }
    let mut edge_segs: BTreeMap<EdgeId, Vec<[usize; 2]>> = BTreeMap::new();
    for (id, flat) in raw_lines {
        let mut segs = Vec::with_capacity(flat.len() / line_n.max(1));
        for c in flat.chunks_exact(line_n) {
            segs.push([node(c[0])?, node(c[1])?]);
        }
        edge_segs.insert(*id, segs);
    }
    Ok(FeMesh {
        nodes,
        tris,
        tri_mid,
        edge_segs,
        plane: Some(frame),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_from_axis_is_upright() {
        let a = Axis {
            origin: Vec3::new(1.0, 2.0, 3.0),
            direction: Vec3::new(0.0, 0.0, -5.0),
        };
        let Some(SectionSource::Plane { origin, normal }) = plane_from_axis(&a) else {
            panic!("expected a plane");
        };
        assert_eq!(origin, a.origin);
        assert!((normal.y - 1.0).abs() < 1e-12);
        let a = Axis {
            origin: Vec3::default(),
            direction: Vec3::new(1.0, 0.0, 0.0),
        };
        let Some(SectionSource::Plane { normal, .. }) = plane_from_axis(&a) else {
            panic!("expected a plane");
        };
        assert!((normal.y - 1.0).abs() < 1e-12);
        let zero = Axis {
            origin: Vec3::default(),
            direction: Vec3::default(),
        };
        assert!(plane_from_axis(&zero).is_none());
    }

    #[test]
    fn mesh_conversion_orients_triangles_and_keeps_mid_nodes() {
        // Two triangles of the unit square in the XZ plane, one given clockwise.
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let xyz: HashMap<usize, Point> = [
            (1, [0.0, 0.0, 0.0]),
            (2, [1.0, 0.0, 0.0]),
            (3, [1.0, 0.0, 1.0]),
            (4, [0.0, 0.0, 1.0]),
        ]
        .into_iter()
        .collect();
        let raw = [1, 2, 3, 1, 3, 4, 1, 4, 3];
        let lines = vec![(EdgeId(1), vec![1, 2]), (EdgeId(2), vec![4, 1])];
        let m = build_mesh(&xyz, &raw[..6], 3, &lines, 2, frame, None).expect("mesh");
        assert!(m.validate().is_ok());
        let m2 = build_mesh(&xyz, &raw[3..], 3, &[], 2, frame, None).expect("mesh");
        // Nodes 1, 3, 4 become 0, 1, 2; the triangle (1, 4, 3) is clockwise in (u, v)
        // and gets turned round.
        assert_eq!(m2.tris, vec![[0, 1, 2], [0, 1, 2]]);
        assert!(m2.validate().is_ok());
        assert_eq!(m.edge_segs[&EdgeId(2)], vec![[3, 0]]);

        // Tri6: a clockwise triangle's mid nodes follow its corners.
        let mut xyz6 = xyz.clone();
        xyz6.insert(5, [0.0, 0.0, 0.5]); // mid of 1-4
        xyz6.insert(6, [0.5, 0.0, 1.0]); // mid of 4-3
        xyz6.insert(7, [0.5, 0.0, 0.5]); // mid of 3-1
        let m6 = build_mesh(&xyz6, &[1, 4, 3, 5, 6, 7], 6, &[], 3, frame, None).expect("mesh");
        let [a, b, c] = m6.tris[0];
        let mids = m6.tri_mid[0];
        for (k, (p, q)) in [(a, b), (b, c), (c, a)].into_iter().enumerate() {
            let mid = m6.nodes[mids[k]];
            let half = scale(add(m6.nodes[p], m6.nodes[q]), 0.5);
            assert!(norm(sub(mid, half)) < 1e-12, "edge {k}");
        }
    }

    #[test]
    fn suggested_axes_without_an_axis_stand_upright() {
        let part = Part {
            body: None,
            placement: None,
            file_geometry: None,
            shell: None,
            id: simplesim_core::PartId(1),
            name: "p".into(),
            step: simplesim_core::StepFile::new("p.step", Vec::new()),
            faces: std::sync::Arc::new(Vec::new()),
            edges: Default::default(),
            division: None,
            split_lines: Vec::new(),
        };
        let plane = |n: Vec3| SectionSource::Plane {
            origin: Vec3::default(),
            normal: n,
        };
        // Plane y = 0: u = +X, v = up (+Z).
        let a = suggest_axes(&part, &plane(Vec3::new(0.0, -2.0, 0.0)), None).expect("axes");
        assert_eq!(
            (a.u, a.v),
            (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0))
        );
        // Level plane: u = +X, v = +Y.
        let a = suggest_axes(&part, &plane(Vec3::new(0.0, 0.0, 1.0)), None).expect("axes");
        assert_eq!(
            (a.u, a.v),
            (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0))
        );
        // Plane x = 0: u = +Y.
        let a = suggest_axes(&part, &plane(Vec3::new(3.0, 0.0, 0.0)), None).expect("axes");
        assert_eq!(a.u, Vec3::new(0.0, 1.0, 0.0));
        // A missing face is a plain-English error, not a panic.
        let face = SectionSource::FlatFace {
            face: simplesim_core::FaceId(4),
        };
        assert!(matches!(
            suggest_axes(&part, &face, None),
            Err(MeshError::Input(_))
        ));
    }

    #[test]
    fn axis_nodes_are_snapped() {
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let xyz: HashMap<usize, Point> = [
            (1, [-1e-13, 0.0, 0.0]),
            (2, [1.0, 0.0, 0.0]),
            (3, [1e-13, 0.0, 1.0]),
        ]
        .into_iter()
        .collect();
        let m = build_mesh(&xyz, &[1, 2, 3], 3, &[], 2, frame, Some(1e-9)).expect("mesh");
        assert_eq!(m.nodes[0][0], 0.0);
        assert_eq!(m.nodes[2][0], 0.0);
    }
}
