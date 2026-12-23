//! Split lines on a part (issue #327): working out the pieces of divided faces with
//! OpenCASCADE, through Gmsh's OCC kernel, without changing the shape of the solid.
//!
//! Every reader of a part goes through here, so all of them see the same pieces under the
//! same ids: [`import_part`] (drawing and picking), the volume mesh, the Measure tool and
//! the CAD edges and corners. A part without split lines takes none of this code, so its
//! mesh is the same, bit for bit, as before split lines existed.
//!
//! # Method
//! 1. Each split line gives, for each face it divides, one **cutter**: a plane (plane cut,
//!    line between two points, offset from a straight edge) or a round cylinder square to
//!    the face (circle, offset from a round edge).
//! 2. A copy of the face alone is cut by each cutter (`gmsh/model/occ/fragment`). The
//!    curves between its fragments that lie on the cutter are the split curves.
//! 3. A copy of the solid is fragmented with all split curves. This puts the curves on
//!    its faces; neighbouring faces share the new corners, so the mesh stays joined up.
//! 4. Fragments of one face that meet at a curve which is not on a cutter are one piece:
//!    a cylinder's surface has a seam, and OpenCASCADE cuts there too. A piece can so be
//!    several Gmsh surfaces, and everything else uses ids, never surface numbers.
//!
//! # Which piece is which
//! OpenCASCADE renumbers what it cuts, and its list of what became what is not reliable
//! for faces it leaves alone. So faces are recognised by geometry (kind, area, centre of
//! area and length of border, all exact) and edges by comparing the curves themselves at
//! the same parameters; anything that does not fit exactly one place is an error, never a
//! guess. The same comparison finds the stored ids ([`Part::division`]) of the pieces
//! when a file is opened again.
//!
//! The commands ([`add_line`], [`update_line`], [`delete_line`]) also need to know which
//! old piece shares area with which new one. That is measured: the area of an old piece
//! less what is left of it when the new piece is cut away.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use simplesim_core::split::{
    DividedPart, EdgePieces, FacePiece, FacePieces, SplitLine, SplitLineKind, SplitPlane,
};
use simplesim_core::{
    Command, Face, FaceId, FaceKind, Part, PartAxis, PartEdge, PartEdgeId, PartId, Project, SplitId,
};

use crate::MeshError;
use crate::fit::{
    FingerprintInput, V, add, cross, dot, fingerprint, norm, scale, snapped, sub, unit,
};
use crate::import::{self, ImportedPart, TempFile, cad_extension, open_part_file};
use crate::section::{perpendicular, square};
use crate::session::Session;

pub use crate::split_points::{
    PointPreview, add_point, delete_point, divide_section, divided_section_shape, preview_point,
    update_point,
};

/// Lengths closer than this, as a share of the part's diagonal, are the same (the
/// rounding of the face and edge fingerprints).
pub(crate) const SAME: f64 = 1e-6;
/// Smallest mean width (area over half the border) of a piece, as a share of the part's
/// diagonal: a thinner piece could only be meshed with needle-shaped elements.
pub(crate) const THINNEST: f64 = 1e-4;
/// How far inside the end of an edge along a split line it is tested for being shared
/// with another one, as a share of its length.
const JUST_INSIDE: f64 = 1e-3;

fn refuse<T>(text: impl Into<String>) -> Result<T, MeshError> {
    Err(MeshError::Input(text.into()))
}

fn lost(what: &str) -> MeshError {
    MeshError::Input(format!(
        "SimpleSim could not follow {what} when the faces of this part were divided. Delete the \
         split line, or move it a little."
    ))
}

// ---------------------------------------------------------------------------------
// The solid in Gmsh, and its copy with divided faces.

/// What Gmsh surfaces and curves the ids of a part stand for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tags {
    /// The solid.
    pub volume: i32,
    /// The Gmsh surfaces of every face or piece (more than one for a piece that goes
    /// over the seam of a round face).
    pub faces: BTreeMap<FaceId, Vec<i32>>,
    /// The Gmsh curve of every CAD edge or piece.
    pub edges: BTreeMap<PartEdgeId, i32>,
}

/// One surface or line that cuts a face.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cutter {
    Plane { point: V, normal: V },
    Circle { centre: V, normal: V, radius: f64 },
}

impl Cutter {
    /// Distance of a point from the cutter's surface (mm).
    fn off(&self, p: V) -> f64 {
        match self {
            Self::Plane { point, normal } => dot(sub(p, *point), *normal).abs(),
            Self::Circle {
                centre,
                normal,
                radius,
            } => (norm(cross(sub(p, *centre), *normal)) - radius).abs(),
        }
    }

    /// Adds the cutter to the model, large enough for a part with this middle and
    /// diagonal.
    fn build(&self, s: &mut Session, middle: V, diag: f64) -> Result<(i32, i32), MeshError> {
        match self {
            Self::Plane { point, normal } => {
                let on = sub(middle, scale(*normal, dot(sub(middle, *point), *normal)));
                let a = perpendicular(*normal);
                Ok((2, square(s, on, a, cross(*normal, a), 2.0 * diag)?))
            }
            Self::Circle {
                centre,
                normal,
                radius,
            } => {
                let base = sub(*centre, scale(*normal, diag));
                let t = s.occ_add_cylinder(base, scale(*normal, 2.0 * diag), *radius)?;
                Ok((3, t))
            }
        }
    }
}

/// A curve of the undivided solid, with its parameter range.
struct WholeEdge {
    tag: i32,
    length: f64,
    range: (f64, f64),
}

/// The undivided solid, as read from the file. It is never changed, so its curves can be
/// compared with those of the divided copies.
struct Whole {
    volume: i32,
    diag: f64,
    middle: V,
    faces: Vec<Fragment>,
    edges: Vec<WholeEdge>,
}

/// One Gmsh surface with what tells it apart from others.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fragment {
    pub tag: i32,
    pub kind: String,
    pub area: f64,
    pub centroid: V,
    /// Length of its border, without a seam inside it.
    pub border: f64,
}

/// Several fragments that are one piece of a face.
#[derive(Debug, Clone)]
struct Piece {
    fragments: Vec<Fragment>,
    area: f64,
    centroid: V,
    border: f64,
}

/// A face of the divided solid: a whole face that is not divided, or a piece.
struct LiveFace {
    whole: u32,
    divided: bool,
    tags: Vec<i32>,
    area: f64,
    centroid: V,
    border: f64,
}

/// An edge of the divided solid.
struct LiveEdge {
    tag: i32,
    /// The whole edge it lies on; `None` for an edge along a split line.
    whole: Option<u32>,
    divided: bool,
    /// Where it lies on the whole edge (its parameter range).
    range: (f64, f64),
    facts: PartEdge,
}

/// The divided solid.
struct Live {
    volume: i32,
    faces: Vec<LiveFace>,
    edges: Vec<LiveEdge>,
}

/// The curves around a surface with how often each is used (a seam: twice), without the
/// curves of no length at the poles of a sphere or the tip of a cone.
fn border_curves(s: &mut Session, tag: i32, tiny: f64) -> Result<BTreeMap<i32, usize>, MeshError> {
    let mut out = BTreeMap::new();
    for (_, c) in s.boundary(2, tag, true)? {
        *out.entry(c.abs()).or_insert(0) += 1;
    }
    let mut keep = BTreeMap::new();
    for (c, n) in out {
        if s.occ_mass(1, c)? > tiny {
            keep.insert(c, n);
        }
    }
    Ok(keep)
}

pub(crate) fn read_fragment(s: &mut Session, tag: i32, tiny: f64) -> Result<Fragment, MeshError> {
    let mut border = 0.0;
    for (c, n) in border_curves(s, tag, tiny)? {
        if n == 1 {
            border += s.occ_mass(1, c)?;
        }
    }
    Ok(Fragment {
        tag,
        kind: s.entity_type(2, tag)?,
        area: s.occ_mass(2, tag)?,
        centroid: s.occ_center_of_mass(2, tag)?,
        border,
    })
}

/// Reads the solid that was just opened.
fn read_whole(s: &mut Session, volume: i32) -> Result<Whole, MeshError> {
    let (lo, hi) = s.bounding_box(3, volume)?;
    let diag = norm(sub(hi, lo));
    if !(diag > 0.0 && diag.is_finite()) {
        return refuse("The part has no size.");
    }
    let tiny = 1e-3 * SAME * diag;
    let mut faces = Vec::new();
    let mut tags: Vec<i32> = s
        .boundary(3, volume, false)?
        .iter()
        .map(|f| f.1.abs())
        .collect();
    tags.sort_unstable();
    tags.dedup();
    for t in tags {
        faces.push(read_fragment(s, t, tiny)?);
    }
    let mut edges = Vec::new();
    for tag in import::solid_curves(s, volume)? {
        let length = s.occ_mass(1, tag)?;
        if length > tiny {
            let range = s.curve_bounds(tag)?;
            edges.push(WholeEdge { tag, length, range });
        }
    }
    Ok(Whole {
        volume,
        diag,
        middle: scale(add(lo, hi), 0.5),
        faces,
        edges,
    })
}

impl Whole {
    fn tiny(&self) -> f64 {
        1e-3 * SAME * self.diag
    }
}

/// How different two surfaces or pieces are (0: the same place and size), in mm.
fn difference(a: (f64, V, f64), b: (f64, V, f64), diag: f64) -> f64 {
    ((a.0 - b.0).abs() / diag)
        .max(norm(sub(a.1, b.1)))
        .max((a.2 - b.2).abs())
}

/// Pairs every entry of `found` with one entry of `wanted`, by their difference in mm.
/// `None` when an entry fits no place or more than one, or the numbers differ.
fn pair_up(
    found: usize,
    wanted: usize,
    tolerance: f64,
    difference: impl Fn(usize, usize) -> f64,
) -> Option<Vec<usize>> {
    if found != wanted {
        return None;
    }
    let mut used = vec![false; wanted];
    let mut out = Vec::with_capacity(found);
    for i in 0..found {
        let mut fits = (0..wanted).filter(|&j| difference(i, j) <= tolerance);
        let j = fits.next()?;
        if fits.next().is_some() || used[j] {
            return None;
        }
        used[j] = true;
        out.push(j);
    }
    Some(out)
}

// ---------------------------------------------------------------------------------
// From split lines to cutters.

fn face_of(part: &Part, id: FaceId) -> Result<&Face, MeshError> {
    part.whole_faces()
        .iter()
        .find(|f| f.id == id)
        .ok_or_else(|| MeshError::Input(format!("Face {} is not on part '{}'.", id.0, part.name)))
}

/// Centre and outward normal of a flat face.
fn flat(part: &Part, id: FaceId) -> Result<(V, V), MeshError> {
    let f = face_of(part, id)?;
    match f.normal.and_then(|n| unit(n.to_array())) {
        Some(n) if f.kind == FaceKind::Plane => Ok((f.centroid.to_array(), n)),
        _ => refuse(format!("Face {} is not flat; pick a flat face.", id.0)),
    }
}

/// Whether `p` lies on the (trimmed) Gmsh surface `tag`.
pub(crate) fn on_face(s: &mut Session, p: V, tag: i32, tolerance: f64) -> Result<bool, MeshError> {
    let point = s.occ_add_point(p)?;
    let d = s.occ_distance((0, point), (2, tag))?.0;
    s.occ_remove(&[(0, point)], false)?;
    Ok(d <= tolerance)
}

/// The cutter of each face a split line divides. `kind` names whole faces and edges.
fn cutters(
    s: &mut Session,
    whole: &Whole,
    part: &Part,
    kind: &SplitLineKind,
) -> Result<Vec<(FaceId, Cutter)>, MeshError> {
    let onto = |p: V, (o, n): (V, V)| sub(p, scale(n, dot(sub(p, o), n)));
    match kind {
        SplitLineKind::Plane { faces, plane } => {
            let (point, normal) = match plane {
                SplitPlane::Axis { axis, position } => {
                    let d = match axis {
                        PartAxis::X => [1.0, 0.0, 0.0],
                        PartAxis::Y => [0.0, 1.0, 0.0],
                        PartAxis::Z => [0.0, 0.0, 1.0],
                    };
                    (scale(d, *position), d)
                }
                SplitPlane::Parallel { to, distance } => {
                    let (o, n) = flat(part, *to)?;
                    (sub(o, scale(n, *distance)), n)
                }
            };
            for f in faces {
                face_of(part, *f)?;
            }
            Ok(faces
                .iter()
                .map(|f| (*f, Cutter::Plane { point, normal }))
                .collect())
        }
        SplitLineKind::Circle {
            face,
            centre,
            diameter,
        } => {
            let on = flat(part, *face)?;
            Ok(vec![(
                *face,
                Cutter::Circle {
                    centre: onto(centre.to_array(), on),
                    normal: on.1,
                    radius: 0.5 * diameter,
                },
            )])
        }
        SplitLineKind::Line { face, from, to } => {
            let on = flat(part, *face)?;
            let a = onto(from.to_array(), on);
            let along = sub(onto(to.to_array(), on), a);
            let d = unit(along).filter(|_| norm(along) > SAME * whole.diag);
            let Some(d) = d else {
                return refuse(format!(
                    "The two points of the line are at the same place on face {}. Pick two \
                     different points.",
                    face.0
                ));
            };
            let normal = cross(on.1, d);
            Ok(vec![(*face, Cutter::Plane { point: a, normal })])
        }
        SplitLineKind::Offset {
            face,
            edge,
            distance,
        } => {
            let (_, n) = flat(part, *face)?;
            let (ft, et) = (face.0 as i32, edge.0 as i32);
            if !border_curves(s, ft, whole.tiny())?.contains_key(&et) {
                return refuse(format!(
                    "Edge {} is not an edge of face {}. Pick an edge around that face.",
                    edge.0, face.0
                ));
            }
            let e = crate::measure::read_edge(s, et)?;
            let (t0, t1) = s.curve_bounds(et)?;
            let middle = s.curve_points(et, &[0.5 * (t0 + t1)])?;
            let (Some(&m), Some(&a), Some(&b)) =
                (middle.first(), e.points.first(), e.points.last())
            else {
                return Err(lost("an edge"));
            };
            // Which side of the edge the face is on.
            let step = 1e-4 * whole.diag.min(e.length);
            let mut side = |out: V| -> Result<bool, MeshError> {
                let there = on_face(s, add(m, scale(out, step)), ft, 1e-3 * step)?;
                let back = on_face(s, sub(m, scale(out, step)), ft, 1e-3 * step)?;
                if there == back {
                    return refuse(format!(
                        "SimpleSim could not see which side of edge {} face {} is on.",
                        edge.0, face.0
                    ));
                }
                Ok(there)
            };
            let cutter = match (e.kind, e.circle) {
                (crate::measure::EdgeKind::Line, _) => {
                    let d = unit(sub(b, a)).ok_or_else(|| lost("an edge"))?;
                    let w = cross(n, d);
                    let w = if side(w)? { w } else { scale(w, -1.0) };
                    Cutter::Plane {
                        point: add(m, scale(w, *distance)),
                        normal: w,
                    }
                }
                (crate::measure::EdgeKind::Circle, Some(c)) => {
                    let w = unit(sub(m, c.centre)).ok_or_else(|| lost("an edge"))?;
                    let radius = if side(w)? {
                        c.radius + distance
                    } else {
                        c.radius - distance
                    };
                    if radius <= SAME * whole.diag {
                        return refuse(format!(
                            "The distance must be less than the radius of edge {} ({} mm).",
                            edge.0,
                            (c.radius * 1e4).round() / 1e4
                        ));
                    }
                    Cutter::Circle {
                        centre: c.centre,
                        normal: n,
                        radius,
                    }
                }
                _ => {
                    return refuse(format!(
                        "Edge {} is not straight or round (an arc or a circle), so a split line \
                         cannot follow it.",
                        edge.0
                    ));
                }
            };
            Ok(vec![(*face, cutter)])
        }
    }
}

// ---------------------------------------------------------------------------------
// Dividing.

/// Whether curve `tag` lies on the cutter all along.
fn on_cutter(s: &mut Session, tag: i32, c: &Cutter, tolerance: f64) -> Result<bool, MeshError> {
    let (t0, t1) = s.curve_bounds(tag)?;
    let ts: Vec<f64> = (0..=16)
        .map(|i| t0 + (t1 - t0) * f64::from(i) / 16.0)
        .collect();
    Ok(s.curve_points(tag, &ts)?
        .iter()
        .all(|p| c.off(*p) <= tolerance))
}

/// The surfaces (dimension 2) among entities.
fn surfaces(pairs: &[(i32, i32)]) -> Vec<i32> {
    let mut out: Vec<i32> = pairs.iter().filter(|p| p.0 == 2).map(|p| p.1).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Groups the fragments of one face: two that share a curve that is on none of `cuts`
/// (the seam of a round face) are one piece. Also returns the curves between pieces.
fn join(
    s: &mut Session,
    tags: &[i32],
    cuts: &[Cutter],
    whole: &Whole,
) -> Result<(Vec<Piece>, Vec<i32>), MeshError> {
    let mut users: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    let mut fragments = Vec::with_capacity(tags.len());
    for (i, &t) in tags.iter().enumerate() {
        for c in border_curves(s, t, whole.tiny())?.into_keys() {
            users.entry(c).or_default().push(i);
        }
        fragments.push(read_fragment(s, t, whole.tiny())?);
    }
    let mut group: Vec<usize> = (0..tags.len()).collect();
    let mut between = Vec::new();
    let mut inside: Vec<(usize, f64)> = Vec::new();
    for (curve, by) in users {
        let [a, b] = by.as_slice() else { continue };
        let mut split = false;
        for c in cuts {
            split = split || on_cutter(s, curve, c, SAME * whole.diag)?;
        }
        if split {
            between.push(curve);
        } else {
            let (ga, gb) = (group[*a], group[*b]);
            for g in &mut group {
                if *g == gb {
                    *g = ga;
                }
            }
            inside.push((*a, s.occ_mass(1, curve)?));
        }
    }
    let mut pieces = Vec::new();
    for g in 0..tags.len() {
        let mine: Vec<Fragment> = fragments
            .iter()
            .zip(&group)
            .filter(|(_, x)| **x == g)
            .map(|(f, _)| f.clone())
            .collect();
        if mine.is_empty() {
            continue;
        }
        let area: f64 = mine.iter().map(|f| f.area).sum();
        let moment = mine
            .iter()
            .fold([0.0; 3], |m, f| add(m, scale(f.centroid, f.area)));
        // A seam inside the piece is not border: it was counted on both sides.
        let seam: f64 = inside
            .iter()
            .filter(|(a, _)| group[*a] == g)
            .map(|(_, l)| 2.0 * l)
            .sum();
        pieces.push(Piece {
            area,
            centroid: scale(moment, 1.0 / area),
            border: mine.iter().map(|f| f.border).sum::<f64>() - seam,
            fragments: mine,
        });
    }
    Ok((pieces, between))
}

/// The curves (new, free entities) where a cutter crosses a face, and the number of
/// pieces it makes there by itself.
fn cut_once(
    s: &mut Session,
    whole: &Whole,
    face: i32,
    cutter: &Cutter,
) -> Result<(usize, Vec<i32>), MeshError> {
    let copy = s.occ_copy(&[(2, face)])?;
    let tool = cutter.build(s, whole.middle, whole.diag)?;
    let (out, map) = s.occ_fragment(&copy, &[tool])?;
    s.occ_synchronize()?;
    let tags = surfaces(map.first().map_or(&[], Vec::as_slice));
    let (pieces, between) = join(s, &tags, &[*cutter], whole)?;
    let pairs: Vec<(i32, i32)> = between.iter().map(|c| (1, *c)).collect();
    let curves = if pairs.is_empty() {
        Vec::new()
    } else {
        s.occ_copy(&pairs)?.into_iter().map(|c| c.1).collect()
    };
    s.occ_remove(&out, true)?;
    s.occ_synchronize()?;
    Ok((pieces.len(), curves))
}

/// The pieces of one face cut by `cuts`, and copies of all the split curves.
fn cut_face(
    s: &mut Session,
    whole: &Whole,
    face: i32,
    cuts: &[(String, Cutter)],
) -> Result<(Vec<Piece>, Vec<i32>), MeshError> {
    let mut curves = Vec::new();
    for (name, c) in cuts {
        let (pieces, mut found) = cut_once(s, whole, face, c)?;
        if pieces < 2 {
            return refuse(format!(
                "Split line '{name}' does not divide face {face}. It must go across the face \
                 from edge to edge, or make a closed shape on it."
            ));
        }
        curves.append(&mut found);
    }
    let copy = s.occ_copy(&[(2, face)])?;
    let pairs: Vec<(i32, i32)> = curves.iter().map(|c| (1, *c)).collect();
    let tools = s.occ_copy(&pairs)?;
    let (out, map) = s.occ_fragment(&copy, &tools)?;
    s.occ_synchronize()?;
    let tags = surfaces(map.first().map_or(&[], Vec::as_slice));
    let cutters: Vec<Cutter> = cuts.iter().map(|c| c.1).collect();
    let (pieces, _) = join(s, &tags, &cutters, whole)?;
    s.occ_remove(&out, true)?;
    s.occ_synchronize()?;
    let area: f64 = pieces.iter().map(|p| p.area).sum();
    let had = whole
        .faces
        .iter()
        .find(|f| f.tag == face)
        .map_or(0.0, |f| f.area);
    if pieces.len() < 2 || (area - had).abs() > SAME * had {
        return Err(lost(&format!("the pieces of face {face}")));
    }
    if pieces
        .iter()
        .any(|p| 2.0 * p.area < THINNEST * whole.diag * p.border)
    {
        return refuse(format!(
            "A piece of face {face} would be too narrow to mesh. Move the split line a little \
             further from the edge of the face, or from the other split line."
        ));
    }
    Ok((pieces, curves))
}

/// Cutters by whole face (the Gmsh surface number), each with the name of its split line.
type Cuts = BTreeMap<i32, Vec<(String, Cutter)>>;

fn cuts_of(
    s: &mut Session,
    whole: &Whole,
    part: &Part,
    lines: &[SplitLine],
) -> Result<Cuts, MeshError> {
    let mut out = Cuts::new();
    for l in lines {
        let kind = l.kind.on_whole_faces(part);
        if let Some(why) = kind.problem(part) {
            return refuse(format!("Split line '{}': {why}.", l.name));
        }
        for (f, c) in cutters(s, whole, part, &kind)? {
            out.entry(f.0 as i32).or_default().push((l.name.clone(), c));
        }
    }
    Ok(out)
}

/// Makes a copy of the solid with its faces divided by `cuts`.
fn divide(s: &mut Session, whole: &Whole, cuts: &Cuts) -> Result<Live, MeshError> {
    // What the faces of the divided solid will be.
    let mut wanted: Vec<(u32, bool, Fragment, usize)> = Vec::new();
    let mut faces: Vec<LiveFace> = Vec::new();
    let mut curves: Vec<(i32, i32)> = Vec::new();
    for f in &whole.faces {
        let id = f.tag as u32;
        let mut push = |divided: bool, area, centroid, border, list: &[Fragment]| {
            for x in list {
                wanted.push((id, divided, x.clone(), faces.len()));
            }
            faces.push(LiveFace {
                whole: id,
                divided,
                tags: Vec::new(),
                area,
                centroid,
                border,
            });
        };
        match cuts.get(&f.tag) {
            None => push(false, f.area, f.centroid, f.border, std::slice::from_ref(f)),
            Some(list) => {
                let (mut pieces, found) = cut_face(s, whole, f.tag, list)?;
                curves.extend(found.into_iter().map(|c| (1, c)));
                // An order that depends on the geometry only.
                let q = SAME * whole.diag;
                let key = |p: &Piece| (snapped(p.centroid, q), p.area);
                pieces.sort_by(|a, b| {
                    let (ka, kb) = (key(a), key(b));
                    ka.0.partial_cmp(&kb.0)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(ka.1.total_cmp(&kb.1))
                });
                for p in &pieces {
                    push(true, p.area, p.centroid, p.border, &p.fragments);
                }
            }
        }
    }

    let copy = s.occ_copy(&[(3, whole.volume)])?;
    let before = s.occ_mass(3, whole.volume)?;
    let out = if curves.is_empty() {
        copy
    } else {
        s.occ_fragment(&copy, &curves)?.0
    };
    s.occ_synchronize()?;
    let volumes: Vec<i32> = out.iter().filter(|e| e.0 == 3).map(|e| e.1).collect();
    let [volume] = volumes.as_slice() else {
        return Err(lost("the solid"));
    };
    let volume = *volume;
    if (s.occ_mass(3, volume)? - before).abs() > SAME * before.abs() {
        return Err(lost("the volume"));
    }
    let mut found = Vec::new();
    let tags: BTreeSet<i32> = s
        .boundary(3, volume, false)?
        .iter()
        .map(|f| f.1.abs())
        .collect();
    for t in tags {
        found.push(read_fragment(s, t, whole.tiny())?);
    }
    let values = |f: &Fragment| (f.area, f.centroid, f.border);
    let places = pair_up(found.len(), wanted.len(), SAME * whole.diag, |i, j| {
        if found[i].kind == wanted[j].2.kind {
            difference(values(&found[i]), values(&wanted[j].2), whole.diag)
        } else {
            f64::INFINITY
        }
    })
    .ok_or_else(|| lost("the faces"))?;
    for (f, j) in found.iter().zip(places) {
        faces[wanted[j].3].tags.push(f.tag);
    }
    let edges = read_edges(s, whole, volume)?;
    Ok(Live {
        volume,
        faces,
        edges,
    })
}

/// Whether two curves are the same between two parameters of both.
fn same_curve(
    s: &mut Session,
    a: i32,
    b: i32,
    (p0, p1): (f64, f64),
    tolerance: f64,
) -> Result<bool, MeshError> {
    let ts = [p0, 0.75 * p0 + 0.25 * p1, 0.5 * (p0 + p1), p1];
    let (x, y) = (s.curve_points(a, &ts)?, s.curve_points(b, &ts)?);
    Ok(x.len() == ts.len()
        && y.len() == ts.len()
        && x.iter()
            .zip(&y)
            .all(|(p, q)| norm(sub(*p, *q)) <= tolerance))
}

/// The edges of the divided solid `volume`, each with the whole edge it lies on. A piece
/// of a curve keeps the curve's parameters, so it is found by comparing both at the same
/// parameters; the pieces of an edge must then fill the whole of it.
fn read_edges(s: &mut Session, whole: &Whole, volume: i32) -> Result<Vec<LiveEdge>, MeshError> {
    let tolerance = SAME * whole.diag;
    let slack = |r: (f64, f64)| 1e-7 * (r.1 - r.0).abs();
    let mut out = Vec::new();
    let mut rest = Vec::new();
    // Whole edges first, by range and length, so only the cut ones are searched for.
    let mut by_length: HashMap<i64, Vec<usize>> = HashMap::new();
    let bucket = |l: f64| (l / tolerance).round() as i64;
    for (i, e) in whole.edges.iter().enumerate() {
        by_length.entry(bucket(e.length)).or_default().push(i);
    }
    let mut taken = vec![false; whole.edges.len()];
    for facts in import::part_edge_facts(s, volume, whole.diag)? {
        if facts.length <= whole.tiny() {
            continue;
        }
        let tag = facts.id.0 as i32;
        let range = s.curve_bounds(tag)?;
        let b = bucket(facts.length);
        let near = (b - 1..=b + 1).flat_map(|k| by_length.get(&k).into_iter().flatten());
        let mut hit = None;
        for &i in near {
            let e = &whole.edges[i];
            let same = (e.range.0 - range.0).abs() <= slack(e.range)
                && (e.range.1 - range.1).abs() <= slack(e.range);
            if !taken[i] && same && same_curve(s, e.tag, tag, range, tolerance)? {
                hit = Some(i);
                break;
            }
        }
        match hit {
            Some(i) => {
                taken[i] = true;
                out.push(LiveEdge {
                    tag,
                    whole: Some(whole.edges[i].tag as u32),
                    divided: false,
                    range,
                    facts,
                });
            }
            None => rest.push((tag, range, facts)),
        }
    }
    let mut filled: BTreeMap<usize, Vec<(f64, f64)>> = BTreeMap::new();
    for (tag, range, facts) in rest {
        let mut on = None;
        for (i, e) in whole.edges.iter().enumerate() {
            let within =
                range.0 >= e.range.0 - slack(e.range) && range.1 <= e.range.1 + slack(e.range);
            if !taken[i] && within && same_curve(s, e.tag, tag, range, tolerance)? {
                on = Some(i);
                break;
            }
        }
        if let Some(i) = on {
            filled.entry(i).or_default().push(range);
        }
        out.push(LiveEdge {
            tag,
            whole: on.map(|i| whole.edges[i].tag as u32),
            divided: on.is_some(),
            range,
            facts,
        });
    }
    for (i, e) in whole.edges.iter().enumerate() {
        if taken[i] {
            continue;
        }
        let Some(ranges) = filled.get_mut(&i) else {
            return Err(lost(&format!("edge {}", e.tag)));
        };
        ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut at = e.range.0;
        for r in ranges.iter() {
            if (r.0 - at).abs() > 1e-6 * (e.range.1 - e.range.0) {
                return Err(lost(&format!("edge {}", e.tag)));
            }
            at = r.1;
        }
        if (e.range.1 - at).abs() > 1e-6 * (e.range.1 - e.range.0) {
            return Err(lost(&format!("edge {}", e.tag)));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------
// Ids.

fn edge_difference(a: &PartEdge, b: &PartEdge) -> f64 {
    let d = |p: simplesim_core::Vec3, q: simplesim_core::Vec3| p.minus(q).length();
    let ends =
        (d(a.start, b.start).max(d(a.end, b.end))).min(d(a.start, b.end).max(d(a.end, b.start)));
    (a.length - b.length)
        .abs()
        .max(d(a.midpoint, b.midpoint))
        .max(ends)
}

/// The stored pieces of a part that a divided copy of its solid is compared with.
struct Stored<'a> {
    /// (whole face, face as stored, border).
    faces: Vec<(u32, &'a Face, f64)>,
    /// (whole edge or `None` for an edge along a split line, edge as stored).
    edges: Vec<(Option<u32>, &'a PartEdge)>,
}

fn stored(part: &Part) -> Stored<'_> {
    let mut out = Stored {
        faces: Vec::new(),
        edges: Vec::new(),
    };
    let Some(d) = &part.division else {
        return out;
    };
    for fp in &d.face_pieces {
        for p in &fp.pieces {
            if let Some(f) = part.faces.iter().find(|f| f.id == p.id) {
                out.faces.push((fp.face.0, f, p.border));
            }
        }
    }
    let whole: BTreeSet<PartEdgeId> = d.edges.iter().map(|e| e.id).collect();
    for e in part.edges.iter().filter(|e| !whole.contains(&e.id)) {
        out.edges.push((part.whole_edge_of(e.id).map(|w| w.0), e));
    }
    out
}

impl Stored<'_> {
    /// Which stored pieces a divided face is, by geometry.
    fn face(&self, f: &LiveFace, diag: f64) -> Option<&Face> {
        let mut fits = self.faces.iter().filter(|(w, s, border)| {
            *w == f.whole
                && difference(
                    (f.area, f.centroid, f.border),
                    (s.area, s.centroid.to_array(), *border),
                    diag,
                ) <= SAME * diag
        });
        let first = fits.next()?;
        fits.next().is_none().then_some(first.1)
    }

    fn edge(&self, e: &LiveEdge, diag: f64) -> Option<&PartEdge> {
        let mut fits = self
            .edges
            .iter()
            .filter(|(w, s)| *w == e.whole && edge_difference(s, &e.facts) <= SAME * diag);
        let first = fits.next()?;
        fits.next().is_none().then_some(first.1)
    }
}

/// The ids of a divided solid, from what the part stores.
fn stored_tags(part: &Part, live: &Live, diag: f64) -> Result<Tags, MeshError> {
    let changed = || {
        MeshError::Input(format!(
            "The pieces of the split faces of part '{}' no longer match its CAD file. Edit a \
             split line and press OK to find the pieces again.",
            part.name
        ))
    };
    let pieces = stored(part);
    let mut tags = Tags {
        volume: live.volume,
        faces: BTreeMap::new(),
        edges: BTreeMap::new(),
    };
    for f in &live.faces {
        let id = match f.divided {
            true => pieces.face(f, diag).ok_or_else(changed)?.id,
            false => FaceId(f.whole),
        };
        if tags.faces.insert(id, f.tags.clone()).is_some() {
            return Err(changed());
        }
    }
    // A part from an old file may not know its edges; then nothing refers to them.
    for e in &live.edges {
        let id = match e.whole {
            Some(w) if !e.divided => Some(PartEdgeId(w)),
            _ => pieces.edge(e, diag).map(|s| s.id),
        };
        let id = id.ok_or_else(changed)?;
        if tags.edges.insert(id, e.tag).is_some() {
            return Err(changed());
        }
    }
    if tags.faces.len() != part.faces.len() {
        return Err(changed());
    }
    Ok(tags)
}

/// Divides the faces of the solid `volume`, just opened from `part`'s file, by the part's
/// split lines and leaves only the divided solid in the model. Without split lines the
/// model is left alone and `None` is returned.
pub(crate) fn divide_opened(
    s: &mut Session,
    part: &Part,
    volume: i32,
) -> Result<Option<Tags>, MeshError> {
    if part.split_lines.is_empty() {
        return Ok(None);
    }
    let whole = read_whole(s, volume)?;
    let cuts = cuts_of(s, &whole, part, &part.split_lines)?;
    let live = divide(s, &whole, &cuts)?;
    let tags = stored_tags(part, &live, whole.diag)?;
    s.occ_remove(&[(3, volume)], true)?;
    s.occ_synchronize()?;
    Ok(Some(tags))
}

/// Runs `f` on the part's undivided solid, then clears the model.
fn with_whole<T>(
    part: &Part,
    f: impl FnOnce(&mut Session, &Whole) -> Result<T, MeshError>,
) -> Result<T, MeshError> {
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    let mut s = Session::new()?;
    let result = (|| {
        let volume = open_one(&mut s, &file, part)?;
        let whole = read_whole(&mut s, volume)?;
        f(&mut s, &whole)
    })();
    let _ = s.clear();
    if matches!(result, Err(MeshError::Gmsh(_))) {
        // A failed operation can leave the CAD reader unusable for later files.
        let _ = s.reset();
    }
    result
}

fn open_one(s: &mut Session, file: &TempFile, part: &Part) -> Result<i32, MeshError> {
    let volumes = open_part_file(s, file.path(), part)?;
    match volumes.as_slice() {
        [(_, v)] => Ok(*v),
        _ => refuse("Expected exactly one solid body."),
    }
}

/// The faces, edges and drawing of a part as it is now: [`import_cad`](crate::import_cad)
/// of its CAD file when it has no split lines, else the same with the pieces of the
/// divided faces, under the ids of `Part::faces` and `Part::edges`. Everything that draws
/// or picks on a part of a project uses this.
pub fn import_part(part: &Part) -> Result<ImportedPart, MeshError> {
    let source = part.shell.as_ref().map(|s| s.source);
    if source == Some(simplesim_core::ShellSource::SurfaceFile) {
        return crate::cad_file::import_surface_part(part);
    }
    if part.split_lines.is_empty() {
        if part.body.is_none() && part.placement.is_none() {
            return crate::import_cad(&part.step.file_name, &part.step.bytes);
        }
        return crate::bodies::import_placed(part);
    }
    with_whole(part, |s, whole| {
        let cuts = cuts_of(s, whole, part, &part.split_lines)?;
        let live = divide(s, whole, &cuts)?;
        let tags = stored_tags(part, &live, whole.diag)?;
        s.occ_remove(&[(3, whole.volume)], true)?;
        s.occ_synchronize()?;
        let faces: Vec<(FaceId, Vec<i32>)> = tags.faces.into_iter().collect();
        let display = import::display_of(s, live.volume, whole.diag, &faces)?;
        Ok(ImportedPart {
            faces: part.faces.to_vec(),
            edges: part.edges.to_vec(),
            display,
        })
    })
}

// ---------------------------------------------------------------------------------
// Working out what a command sends.

/// Area (mm²) that two pieces share: the area of `a` less what is left of it when `b` is
/// cut away. (Gmsh's common part of two flat faces is empty when one lies wholly inside
/// the other, so it cannot be used.)
fn shared_area(s: &mut Session, a: &LiveFace, b: &LiveFace) -> Result<f64, MeshError> {
    let pairs = |f: &LiveFace| f.tags.iter().map(|t| (2, *t)).collect::<Vec<_>>();
    let (x, y) = (s.occ_copy(&pairs(a))?, s.occ_copy(&pairs(b))?);
    let left = s.occ_boolean_entities(0, &x, &y, true, true)?;
    let mut area = 0.0;
    for (d, t) in &left {
        if *d == 2 {
            area += s.occ_mass(2, *t)?;
        }
    }
    if !left.is_empty() {
        s.occ_remove(&left, true)?;
    }
    Ok(a.area - area)
}

/// Whether two edges along split lines share a stretch. Where they do, the stretch ends
/// at an end of one of them, so a point just inside that end lies on both.
fn share_a_stretch(s: &mut Session, a: i32, b: i32, tolerance: f64) -> Result<bool, MeshError> {
    for (x, y) in [(a, b), (b, a)] {
        let (t0, t1) = s.curve_bounds(x)?;
        let at = |f: f64| t0 + f * (t1 - t0);
        for p in s.curve_points(x, &[at(JUST_INSIDE), at(1.0 - JUST_INSIDE)])? {
            let point = s.occ_add_point(p)?;
            let d = s.occ_distance((0, point), (1, y))?.0;
            s.occ_remove(&[(0, point)], false)?;
            if d <= tolerance {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// (old, new) pairs that share area or length; an entry in only one place on its side
/// needs no measuring.
fn overlaps(
    old: &[(u32, usize)],
    new: &[(u32, usize)],
    mut shared: impl FnMut(usize, usize) -> Result<bool, MeshError>,
) -> Result<Vec<(u32, u32)>, MeshError> {
    let gone: Vec<_> = old
        .iter()
        .filter(|o| !new.iter().any(|n| n.0 == o.0))
        .collect();
    let made: Vec<_> = new
        .iter()
        .filter(|n| !old.iter().any(|o| n.0 == o.0))
        .collect();
    let mut out = Vec::new();
    for o in &gone {
        for n in &made {
            if gone.len() == 1 || made.len() == 1 || shared(o.1, n.1)? {
                out.push((o.0, n.0));
            }
        }
    }
    Ok(out)
}

/// What the faces of `part` become with the split lines `lines` (all of them, the new or
/// changed one included; `lines` empty: the whole faces). `check` is the split line that
/// was added or changed, which must divide something the others do not.
fn divide_in(
    s: &mut Session,
    whole: &Whole,
    part: &Part,
    lines: &[SplitLine],
    check: Option<SplitId>,
) -> Result<(DividedPart, Vec<i32>), MeshError> {
    let diag = whole.diag;
    let cuts = cuts_of(s, whole, part, lines)?;
    if let Some(line) = lines.iter().find(|l| Some(l.id) == check) {
        adds_something(s, whole, part, lines, line, &cuts)?;
    }
    let new = divide(s, whole, &cuts)?;
    let old = if part.split_lines.is_empty() {
        None
    } else {
        let cuts = cuts_of(s, whole, part, &part.split_lines)?;
        let live = divide(s, whole, &cuts)?;
        Some((stored_tags(part, &live, diag)?, live))
    };
    let whole_edges = match part.whole_edges() {
        [] => import::part_edge_facts(s, whole.volume, diag)?,
        known => known.to_vec(),
    };
    let known = stored(part);

    // Faces.
    let top = |ids: &mut dyn Iterator<Item = u32>| ids.max().unwrap_or(0) + 1;
    let mut next = top(&mut part
        .whole_faces()
        .iter()
        .chain(part.faces.iter())
        .map(|f| f.id.0));
    let mut faces: Vec<Face> = Vec::new();
    let mut face_pieces: Vec<FacePieces> = Vec::new();
    let mut face_ids: Vec<u32> = Vec::new();
    for f in &new.faces {
        let base = face_of(part, FaceId(f.whole))?;
        if !f.divided {
            face_ids.push(f.whole);
            faces.push(base.clone());
            continue;
        }
        let face = match known.face(f, diag) {
            Some(same) => same.clone(),
            None => {
                let id = FaceId(next);
                next += 1;
                piece_face(base, id, f, diag)
            }
        };
        face_ids.push(face.id.0);
        let piece = FacePiece {
            id: face.id,
            border: f.border,
        };
        match face_pieces.iter_mut().find(|p| p.face.0 == f.whole) {
            Some(p) => p.pieces.push(piece),
            None => face_pieces.push(FacePieces {
                face: base.id,
                pieces: vec![piece],
            }),
        }
        faces.push(face);
    }
    let mut face_overlaps = Vec::new();
    for f in &whole.faces {
        let id = f.tag as u32;
        let on = |live: &Live, ids: &[u32]| -> Vec<(u32, usize)> {
            let faces = live.faces.iter().enumerate();
            faces
                .filter(|(_, x)| x.whole == id)
                .map(|(i, _)| (ids[i], i))
                .collect()
        };
        let had = match &old {
            None => vec![(id, 0)],
            Some((tags, live)) => {
                let ids: Vec<u32> = live
                    .faces
                    .iter()
                    .map(|x| {
                        tags.faces
                            .iter()
                            .find(|t| t.1 == &x.tags)
                            .map_or(0, |t| t.0.0)
                    })
                    .collect();
                on(live, &ids)
            }
        };
        let now = on(&new, &face_ids);
        let pairs = overlaps(&had, &now, |o, n| {
            let Some((_, live)) = &old else {
                return Ok(true);
            };
            let area = shared_area(s, &live.faces[o], &new.faces[n])?;
            Ok(area > 1e-2 * SAME * diag * diag)
        })?;
        face_overlaps.extend(pairs.into_iter().map(|(o, n)| (FaceId(o), FaceId(n))));
    }

    // Edges.
    let ids = whole_edges.iter().chain(part.edges.iter()).map(|e| e.id.0);
    let mut next = top(&mut ids.collect::<Vec<_>>().into_iter());
    let mut order: Vec<usize> = (0..new.edges.len()).collect();
    let q = SAME * diag;
    let key = |e: &LiveEdge| (snapped(e.facts.midpoint.to_array(), q), e.facts.length);
    order.sort_by(|a, b| {
        let (a, b) = (&new.edges[*a], &new.edges[*b]);
        // Pieces along their edge; edges along split lines last, by place.
        let whole = a
            .whole
            .unwrap_or(u32::MAX)
            .cmp(&b.whole.unwrap_or(u32::MAX));
        whole.then_with(|| match a.whole {
            Some(_) => a.range.0.total_cmp(&b.range.0),
            None => {
                let (ka, kb) = (key(a), key(b));
                ka.0.partial_cmp(&kb.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(ka.1.total_cmp(&kb.1))
            }
        })
    });
    let mut edge_ids = vec![0u32; new.edges.len()];
    let mut edge_pieces: Vec<EdgePieces> = Vec::new();
    let mut made: Vec<PartEdge> = Vec::new();
    for i in order {
        let e = &new.edges[i];
        if let (Some(w), false) = (e.whole, e.divided) {
            edge_ids[i] = w;
            continue;
        }
        let edge = known.edge(e, diag).cloned().unwrap_or_else(|| {
            let id = PartEdgeId(next);
            next += 1;
            PartEdge {
                id,
                ..e.facts.clone()
            }
        });
        edge_ids[i] = edge.id.0;
        if let Some(w) = e.whole {
            match edge_pieces.iter_mut().find(|p| p.edge.0 == w) {
                Some(p) => p.pieces.push(edge.id),
                None => edge_pieces.push(EdgePieces {
                    edge: PartEdgeId(w),
                    pieces: vec![edge.id],
                }),
            }
        }
        made.push(edge);
    }
    let mut edges: Vec<PartEdge> = whole_edges
        .iter()
        .filter(|e| !edge_pieces.iter().any(|p| p.edge == e.id))
        .cloned()
        .collect();
    edges.append(&mut made);

    let now: Vec<(u32, usize)> = edge_ids
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i))
        .collect();
    let mut had: Vec<(Option<u32>, u32, usize)> = Vec::new();
    match &old {
        None => had.extend(
            whole
                .edges
                .iter()
                .enumerate()
                .map(|(i, e)| (Some(e.tag as u32), e.tag as u32, i)),
        ),
        Some((tags, live)) => {
            for (id, tag) in &tags.edges {
                if let Some(i) = live.edges.iter().position(|e| e.tag == *tag) {
                    had.push((live.edges[i].whole, id.0, i));
                }
            }
        }
    }
    let mut on: BTreeSet<Option<u32>> = whole.edges.iter().map(|e| Some(e.tag as u32)).collect();
    on.insert(None);
    let mut edge_overlaps = Vec::new();
    for w in on {
        let o: Vec<(u32, usize)> = had
            .iter()
            .filter(|x| x.0 == w)
            .map(|x| (x.1, x.2))
            .collect();
        let n: Vec<(u32, usize)> = now
            .iter()
            .filter(|x| new.edges[x.1].whole == w)
            .copied()
            .collect();
        if w.is_some() {
            let pairs = overlaps(&o, &n, |a, b| {
                let Some((_, live)) = &old else {
                    return Ok(true);
                };
                let (a, b) = (live.edges[a].range, new.edges[b].range);
                let shared = a.1.min(b.1) - a.0.max(b.0);
                Ok(shared > 1e-6 * (a.1 - a.0).min(b.1 - b.0))
            })?;
            edge_overlaps.extend(
                pairs
                    .into_iter()
                    .map(|(a, b)| (PartEdgeId(a), PartEdgeId(b))),
            );
        } else if let Some((_, live)) = &old {
            // An edge along a split line can be gone, so nothing is taken for granted.
            for (a, i) in o.iter().filter(|a| !n.iter().any(|b| b.0 == a.0)) {
                for (b, j) in n.iter().filter(|b| !o.iter().any(|a| a.0 == b.0)) {
                    if share_a_stretch(s, live.edges[*i].tag, new.edges[*j].tag, 0.1 * SAME * diag)?
                    {
                        edge_overlaps.push((PartEdgeId(*a), PartEdgeId(*b)));
                    }
                }
            }
        }
    }
    let split_curves = new
        .edges
        .iter()
        .filter(|e| e.whole.is_none())
        .map(|e| e.tag);
    let split_curves = split_curves.collect();
    Ok((
        DividedPart {
            faces,
            edges,
            whole_edges: if part.whole_edges().is_empty() {
                whole_edges
            } else {
                Vec::new()
            },
            face_pieces,
            edge_pieces,
            face_overlaps,
            edge_overlaps,
        },
        split_curves,
    ))
}

/// The face facts of a piece: those of its whole face with its own area, centre and
/// fingerprint.
fn piece_face(base: &Face, id: FaceId, piece: &LiveFace, diag: f64) -> Face {
    let mut f = base.clone();
    f.id = id;
    f.area = piece.area;
    f.centroid = simplesim_core::Vec3::new(piece.centroid[0], piece.centroid[1], piece.centroid[2]);
    f.fingerprint = fingerprint(&FingerprintInput {
        kind: f.kind,
        area: f.area,
        centroid: piece.centroid,
        normal: f.normal.map(|n| n.to_array()),
        axis_direction: f.axis.map(|a| a.direction.to_array()),
        radius: f.radius,
        scale: diag,
    });
    f
}

/// Refuses a split line that only follows lines the other split lines already make.
fn adds_something(
    s: &mut Session,
    whole: &Whole,
    part: &Part,
    lines: &[SplitLine],
    line: &SplitLine,
    cuts: &Cuts,
) -> Result<(), MeshError> {
    let others: Vec<SplitLine> = lines.iter().filter(|l| l.id != line.id).cloned().collect();
    let others = cuts_of(s, whole, part, &others)?;
    for f in line.kind.on_whole_faces(part).faces() {
        let tag = f.0 as i32;
        let (Some(all), Some(rest)) = (cuts.get(&tag), others.get(&tag)) else {
            continue;
        };
        let mut count = |c: &[(String, Cutter)]| -> Result<usize, MeshError> {
            let (pieces, curves) = cut_face(s, whole, tag, c)?;
            let curves: Vec<(i32, i32)> = curves.into_iter().map(|c| (1, c)).collect();
            s.occ_remove(&curves, true)?;
            Ok(pieces.len())
        };
        if count(all)? <= count(rest)? {
            return refuse(format!(
                "Split line '{}' runs along another split line on face {}, so it makes no new \
                 piece.",
                line.name, f.0
            ));
        }
    }
    Ok(())
}

/// What the faces and edges of `part` become with the split lines `lines` (all of them):
/// the pieces with their ids, and which old face or edge became which. The part's own
/// pieces keep their ids where they do not change. Errors are in plain English, for
/// example when a line does not divide its face.
pub fn divide_part(part: &Part, lines: &[SplitLine]) -> Result<DividedPart, MeshError> {
    divided(part, lines, None)
}

fn divided(
    part: &Part,
    lines: &[SplitLine],
    check: Option<SplitId>,
) -> Result<DividedPart, MeshError> {
    if lines.is_empty() && part.split_lines.is_empty() {
        return refuse(format!("Part '{}' has no split lines.", part.name));
    }
    with_whole(part, |s, whole| {
        divide_in(s, whole, part, lines, check).map(|d| d.0)
    })
}

/// A split line that is being made or edited.
#[derive(Debug, Clone, PartialEq)]
pub struct LinePreview {
    /// The pieces of the part's faces with the line applied (to tell the user how many
    /// there are, and their areas).
    pub divided: DividedPart,
    /// The lines of all the part's split lines on the faces, this one included, as
    /// polylines in mm.
    pub lines: Vec<Vec<[f64; 3]>>,
}

/// The split line `id` used for a line that is not in the project yet.
const NEW_LINE: SplitId = SplitId(u64::MAX);

/// `part`'s split lines with `kind` added, or in place of the split line `replacing`.
fn lines_with(
    part: &Part,
    name: &str,
    kind: &SplitLineKind,
    replacing: Option<SplitId>,
) -> Result<(Vec<SplitLine>, SplitId), MeshError> {
    let kind = kind.on_whole_faces(part);
    let mut lines = part.split_lines.clone();
    match replacing {
        Some(id) => {
            let Some(l) = lines.iter_mut().find(|l| l.id == id) else {
                return refuse(format!("Part '{}' has no such split line.", part.name));
            };
            l.kind = kind;
            Ok((lines, id))
        }
        None => {
            lines.push(SplitLine {
                id: NEW_LINE,
                name: name.to_owned(),
                kind,
            });
            Ok((lines, NEW_LINE))
        }
    }
}

/// Works out a split line without changing the project: the new pieces and the lines to
/// draw. `replacing` is the split line being edited. `Err` says in plain English why the
/// line cannot be used; [`add_line`] and [`update_line`] refuse the same ones.
pub fn preview_line(
    part: &Part,
    name: &str,
    kind: &SplitLineKind,
    replacing: Option<SplitId>,
) -> Result<LinePreview, MeshError> {
    let (lines, id) = lines_with(part, name, kind, replacing)?;
    with_whole(part, |s, whole| {
        let (divided, curves) = divide_in(s, whole, part, &lines, Some(id))?;
        let mut drawn = Vec::with_capacity(curves.len());
        for tag in curves {
            drawn.push(crate::measure::read_edge(s, tag)?.points);
        }
        Ok(LinePreview {
            divided,
            lines: drawn,
        })
    })
}

fn part_of(project: &Project, id: PartId) -> Result<&Part, MeshError> {
    project
        .part(id)
        .ok_or_else(|| MeshError::Input("This part is not in the project.".into()))
}

fn line_part(project: &Project, id: SplitId) -> Result<&Part, MeshError> {
    match project.split_line(id) {
        Some((part, _)) => Ok(part),
        None => refuse("This split line is not in the project."),
    }
}

/// The command that adds a split line to a part, with the pieces worked out.
pub fn add_line(
    project: &Project,
    part: PartId,
    name: &str,
    kind: SplitLineKind,
) -> Result<Command, MeshError> {
    let p = part_of(project, part)?;
    let (lines, id) = lines_with(p, name, &kind, None)?;
    Ok(Command::AddSplitLine {
        part,
        name: name.to_owned(),
        kind: kind.on_whole_faces(p),
        divided: divided(p, &lines, Some(id))?,
    })
}

/// The command that changes how a split line divides the faces.
/// `simplesim_core::split::plan` lists the items that would then need faces.
pub fn update_line(
    project: &Project,
    id: SplitId,
    kind: SplitLineKind,
) -> Result<Command, MeshError> {
    let p = line_part(project, id)?;
    let (lines, _) = lines_with(p, "", &kind, Some(id))?;
    Ok(Command::UpdateSplitLine {
        id,
        kind: kind.on_whole_faces(p),
        divided: divided(p, &lines, Some(id))?,
    })
}

/// The command that deletes a split line.
pub fn delete_line(project: &Project, id: SplitId) -> Result<Command, MeshError> {
    let p = line_part(project, id)?;
    let lines: Vec<SplitLine> = p
        .split_lines
        .iter()
        .filter(|l| l.id != id)
        .cloned()
        .collect();
    Ok(Command::DeleteSplitLine {
        id,
        divided: divided(p, &lines, None)?,
    })
}
