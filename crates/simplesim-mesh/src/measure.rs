//! The Measure tool's geometry: exact distances, angles, lengths, areas, radii, volume and
//! mass of a part and of the faces, CAD edges and corners picked on it.
//!
//! Measuring changes nothing in the project, so it is not a [`Command`](simplesim_core::Command);
//! the command line (`simplesim-cli measure`) and the app's Measure panel both call
//! [`measure`] and print [`Measurement::sections`], so they always agree.
//!
//! Where each value comes from (nothing here is read off the display mesh):
//! * **volume, face area, edge length** - OpenCASCADE mass properties
//!   (`gmsh/model/occ/getMass`, the exact integral over the CAD shape);
//! * **shortest distance and the two closest points** - OpenCASCADE `BRepExtrema`
//!   (`gmsh/model/occ/getDistance`), exact for any pair of faces, edges and corners;
//! * **perimeter** - the sum of the lengths of the face's boundary edges
//!   (`gmsh/model/getBoundary`), leaving out the seam edge of a cylinder or sphere (the
//!   cut where the surface wraps round), which is not a real boundary;
//! * **circle edges** - centre, radius and plane found from three points on the curve and
//!   checked against 65 more, so an ellipse or spline is never called a circle;
//! * **face normal, cylinder axis and radius** - the face facts found at import;
//! * **angles** - from the face normals, cylinder axes and straight-edge directions;
//! * **mass** - volume times the density of the study's material.
//!
//! Units: the numbers are mm, mm², mm³ and tonnes (internal units); [`Measurement::sections`]
//! converts to the project's display units.

use simplesim_core::{DisplayUnits, FaceId, FaceKind, Part, PartEdgeId, Quantity};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::import::{TempFile, cad_extension, open_with_lines};
use crate::session::Session;
use crate::split::Tags;

/// Something picked on the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pick {
    /// A CAD face (its id is Gmsh's surface number, as in `Part::faces`).
    Face(FaceId),
    /// A CAD edge (Gmsh's curve number; see [`topology`]).
    Edge(u32),
    /// A CAD corner (Gmsh's point number; see [`topology`]).
    Vertex(u32),
}

impl Pick {
    /// Its dimension and id.
    fn dim_id(self) -> (i32, u32) {
        match self {
            Pick::Face(f) => (2, f.0),
            Pick::Edge(e) => (1, e),
            Pick::Vertex(v) => (0, v),
        }
    }

    /// The Gmsh entities it stands for: one with the same number, except on a part with
    /// split lines, whose faces and edges have numbers of their own in Gmsh (`split`).
    /// Empty when the part has no such face or edge.
    fn entities(self, split: Option<&Tags>) -> Vec<(i32, i32)> {
        let (dim, id) = self.dim_id();
        let tags = match (self, split) {
            (Pick::Face(f), Some(t)) => t.faces.get(&f).cloned().unwrap_or_default(),
            (Pick::Edge(e), Some(t)) => t.edges.get(&PartEdgeId(e)).copied().into_iter().collect(),
            _ => vec![id as i32],
        };
        tags.into_iter().map(|t| (dim, t)).collect()
    }
}

/// The shape of a CAD edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// A straight line.
    Line,
    /// A circle or an arc of a circle.
    Circle,
    /// Any other curve (ellipse, spline, ...).
    Other,
}

impl EdgeKind {
    /// Plain-English word for the edge's shape.
    pub fn words(self) -> &'static str {
        match self {
            EdgeKind::Line => "straight",
            EdgeKind::Circle => "circular",
            EdgeKind::Other => "curved",
        }
    }
}

/// A circle found on an edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    /// Centre (mm).
    pub centre: [f64; 3],
    /// Radius (mm).
    pub radius: f64,
    /// Unit normal of the circle's plane (its sign is arbitrary).
    pub normal: [f64; 3],
}

/// A CAD edge of the part.
#[derive(Debug, Clone, PartialEq)]
pub struct CadEdge {
    /// Id (Gmsh's curve number).
    pub id: u32,
    /// Shape.
    pub kind: EdgeKind,
    /// Exact length (mm).
    pub length: f64,
    /// Points along the edge, for drawing and picking (mm): the two ends of a line,
    /// 65 points on a curve.
    pub points: Vec<[f64; 3]>,
    /// The corners at the ends of the edge (empty for none; one for a closed circle).
    pub vertices: Vec<u32>,
    /// The circle, for [`EdgeKind::Circle`].
    pub circle: Option<Circle>,
}

/// A CAD corner of the part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CadVertex {
    /// Id (Gmsh's point number).
    pub id: u32,
    /// Position (mm).
    pub position: [f64; 3],
}

/// The CAD edges and corners of a part, for picking.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CadTopology {
    /// Every CAD edge.
    pub edges: Vec<CadEdge>,
    /// Every CAD corner.
    pub vertices: Vec<CadVertex>,
}

/// Facts about the whole part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartFacts {
    /// Volume (mm³).
    pub volume: f64,
    /// Total surface area (mm²).
    pub surface_area: f64,
    /// Centre of mass for uniform density (mm).
    pub centre_of_mass: [f64; 3],
    /// Mass (t): volume times the material's density; `None` without a material.
    pub mass: Option<f64>,
}

/// Facts about one picked item. A value is `None` when it does not apply to that kind of
/// item (a corner has no length, a flat face no radius).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemFacts {
    /// What was picked.
    pub pick: Pick,
    /// Plain-English name, e.g. "Face 3 (cylindrical)".
    pub title: String,
    /// Area of a face (mm²).
    pub area: Option<f64>,
    /// Length of the outline of a face (mm); an inner hole's outline counts too.
    pub perimeter: Option<f64>,
    /// Length of an edge (mm); for an arc, the arc length.
    pub length: Option<f64>,
    /// Radius of a cylindrical or spherical face or a circular edge (mm).
    pub radius: Option<f64>,
    /// Where the item is: a corner's position, a face's centre of area, a circle's centre
    /// (mm), with a short plain-English name for it.
    pub position: Option<([f64; 3], &'static str)>,
}

/// Facts about two picked items taken together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PairFacts {
    /// Shortest distance between the two (mm); 0 when they touch.
    pub distance: f64,
    /// The closest point on the first pick (mm).
    pub from: [f64; 3],
    /// The closest point on the second pick (mm).
    pub to: [f64; 3],
    /// `to - from` (mm): the X, Y and Z parts of the shortest distance.
    pub delta: [f64; 3],
    /// Angle between them in degrees: between two flat faces, the angle inside the
    /// material (0 to 180; parallel faces 0 whichever way they point); between lines,
    /// axes, circles and planes, the sharper angle (0 to 90).
    pub angle_degrees: Option<f64>,
    /// Distance between the centres of two circles, or the axes of two cylinders, or a
    /// centre and an axis (mm).
    pub centre_distance: Option<f64>,
}

/// The result of [`measure`].
#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
    /// The part's own facts (always filled in).
    pub part: PartFacts,
    /// One entry per pick, in the order picked.
    pub items: Vec<ItemFacts>,
    /// Filled in when exactly two things are picked.
    pub pair: Option<PairFacts>,
    /// Sum of the face areas, when two or more faces are picked (mm²).
    pub total_area: Option<f64>,
    /// Sum of the edge lengths, when two or more edges are picked (mm).
    pub total_length: Option<f64>,
}

/// One row of the report: a plain-English name and a value with its unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// What the value is, e.g. "Shortest distance".
    pub label: String,
    /// The value in display units, e.g. "100 mm".
    pub value: String,
}

/// A titled group of rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// Title, e.g. "Face 3 (flat)".
    pub heading: String,
    /// The values.
    pub rows: Vec<Row>,
}

/// A fingerprint of a part's CAD file, its body, place and split lines, to tell whether Gmsh already
/// holds it.
fn part_key(part: &Part) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    part.step.file_name.hash(&mut h);
    part.step.bytes.hash(&mut h);
    part.body.as_ref().map(|b| b.index).hash(&mut h);
    if let Some(p) = &part.placement {
        let numbers = p.offset.to_array().into_iter().chain(p.angles_deg);
        numbers.map(f64::to_bits).for_each(|x| x.hash(&mut h));
    }
    if let Some(d) = &part.division {
        format!(
            "{:?}{:?}{:?}",
            part.split_lines, d.face_pieces, d.edge_pieces
        )
        .hash(&mut h);
        for e in part.edges.iter() {
            (e.id, &e.fingerprint).hash(&mut h);
        }
    }
    h.finish()
}

/// The part last read into Gmsh by this module, if it has split lines, with the surfaces
/// and curves of its faces and edges.
static SPLIT: std::sync::Mutex<Option<(u64, Tags)>> = std::sync::Mutex::new(None);

/// How many times each part's CAD file has been read into Gmsh by this module (for tests).
static READS: std::sync::Mutex<Vec<(u64, usize)>> = std::sync::Mutex::new(Vec::new());

fn count_read(key: u64) {
    let mut reads = READS.lock().unwrap_or_else(|p| p.into_inner());
    match reads.iter_mut().find(|(k, _)| *k == key) {
        Some((_, n)) => *n += 1,
        None => reads.push((key, 1)),
    }
}

/// How many times `part`'s CAD file has been read into Gmsh for measuring since the
/// program started. Measuring the same part again straight away reads nothing new, so
/// this stays put (tests use it to check that).
#[doc(hidden)]
pub fn cad_reads(part: &Part) -> usize {
    let key = part_key(part);
    let reads = READS.lock().unwrap_or_else(|p| p.into_inner());
    reads.iter().find(|(k, _)| *k == key).map_or(0, |(_, n)| *n)
}

/// Runs `f` with the part's CAD file open in Gmsh, its volume's tag, and for a part with
/// split lines (whose faces are then divided) the tags of its faces and edges.
///
/// Reading the file is the slow part, so the model is left in Gmsh afterwards and the next
/// call for the same part reuses it. The Gmsh lock is still taken for every call; anything
/// else that uses Gmsh clears the model (see [`Session::loaded_key`]), so the next measure
/// then reads the file again. Measuring only reads the model, never changes it.
fn with_solid<T>(
    part: &Part,
    f: impl FnOnce(&mut Session, i32, Option<&Tags>) -> Result<T, MeshError>,
) -> Result<T, MeshError> {
    let bytes: &[u8] = &part.step.bytes;
    if bytes.is_empty() {
        return Err(MeshError::Input(
            "This part's CAD file is not loaded, so it cannot be measured.".into(),
        ));
    }
    let key = part_key(part);
    let ext = cad_extension(&part.step.file_name, bytes)?;
    let mut s = Session::new()?;
    let cached = s.loaded_key() == Some(key);
    let mut volumes = if cached { s.entities(3)? } else { Vec::new() };
    if !cached {
        let file = TempFile::write(&ext, bytes)?;
        count_read(key);
        volumes = open_with_lines(&mut s, file.path(), part)?;
    }
    let Some(&(_, volume)) = volumes.first() else {
        return Err(MeshError::Input(
            "SimpleSim could not find the solid body to measure.".into(),
        ));
    };
    let mut split = SPLIT.lock().unwrap_or_else(|p| p.into_inner());
    if !cached {
        *split = crate::split::divide_opened(&mut s, part, volume)?.map(|t| (key, t));
        s.set_loaded_key(key);
    }
    match split.as_ref().filter(|(k, _)| *k == key) {
        Some((_, tags)) => f(&mut s, tags.volume, Some(tags)),
        None => f(&mut s, volume, None),
    }
}

fn read_vertex(s: &mut Session, tag: i32) -> Result<CadVertex, MeshError> {
    // The corner's own position, not its bounding box (OpenCASCADE pads boxes by the
    // shape's tolerance).
    Ok(CadVertex {
        id: tag as u32,
        position: s.point_position(tag)?,
    })
}

/// Circle through three points (Wikipedia, "Circumscribed circle", 3D formula): with
/// `u = b - a`, `v = c - a`, `w = u x v`, the centre is
/// `a + (|u|^2 (v x w) + |v|^2 (w x u)) / (2 |w|^2)`.
fn circle_through(a: V, b: V, c: V) -> Option<Circle> {
    let u = sub(b, a);
    let v = sub(c, a);
    let w = cross(u, v);
    let w2 = dot(w, w);
    if w2 <= 1e-18 * dot(u, u) * dot(v, v) || w2 == 0.0 {
        return None;
    }
    let off = scale(
        add(scale(cross(v, w), dot(u, u)), scale(cross(w, u), dot(v, v))),
        1.0 / (2.0 * w2),
    );
    let centre = add(a, off);
    Some(Circle {
        centre,
        radius: norm(off),
        normal: unit(w)?,
    })
}

pub(crate) fn read_edge(s: &mut Session, tag: i32) -> Result<CadEdge, MeshError> {
    let type_name = s.entity_type(1, tag)?.to_ascii_lowercase();
    let length = s.occ_mass(1, tag)?;
    let (t0, t1) = s.curve_bounds(tag)?;
    let is_line = type_name == "line";
    let n = if is_line { 2 } else { 65 };
    let ts: Vec<f64> = (0..n)
        .map(|i| t0 + (t1 - t0) * i as f64 / (n - 1) as f64)
        .collect();
    let points = s.curve_points(tag, &ts)?;
    let mut vertices: Vec<u32> = Vec::new();
    for (_, v) in s.boundary(1, tag, false)? {
        let v = v.unsigned_abs();
        if !vertices.contains(&v) {
            vertices.push(v);
        }
    }
    let mut kind = if is_line {
        EdgeKind::Line
    } else {
        EdgeKind::Other
    };
    let mut circle = None;
    if !is_line && points.len() >= 4 {
        // Three points a quarter apart, then every sample must lie on that circle.
        let at = |f: f64| points[((points.len() - 1) as f64 * f).round() as usize];
        if let Some(c) = circle_through(at(0.1), at(0.5), at(0.9)) {
            let tol = 1e-6 * c.radius.max(1e-9);
            let on = points.iter().all(|p| {
                (norm(sub(*p, c.centre)) - c.radius).abs() <= tol
                    && dot(sub(*p, c.centre), c.normal).abs() <= tol
            });
            if on {
                kind = EdgeKind::Circle;
                circle = Some(c);
            }
        }
    }
    Ok(CadEdge {
        id: tag as u32,
        kind,
        length,
        points,
        vertices,
        circle,
    })
}

/// Every CAD edge and corner of the part, with the ids a [`Pick`] uses. Needs Gmsh.
pub fn topology(part: &Part) -> Result<CadTopology, MeshError> {
    with_solid(part, |s, _, split| {
        if let Some(tags) = split {
            return split_topology(s, tags);
        }
        let mut out = CadTopology::default();
        for (_, tag) in s.entities(1)? {
            out.edges.push(read_edge(s, tag)?);
        }
        for (_, tag) in s.entities(0)? {
            out.vertices.push(read_vertex(s, tag)?);
        }
        Ok(out)
    })
}

/// Like [`topology`], but only the CAD edges of the solid itself (the curves that bound
/// its faces) and their corners: loose curves a STEP file may also hold (sketch lines,
/// the sections a loft was made from) are left out. Supports pick from this, since a
/// loose curve is not an edge of the part. Needs Gmsh.
pub fn solid_topology(part: &Part) -> Result<CadTopology, MeshError> {
    with_solid(part, |s, volume, split| {
        if let Some(tags) = split {
            return split_topology(s, tags);
        }
        let mut out = CadTopology::default();
        for tag in crate::import::solid_curves(s, volume)? {
            let edge = read_edge(s, tag)?;
            for v in &edge.vertices {
                if !out.vertices.iter().any(|x| x.id == *v) {
                    out.vertices.push(read_vertex(s, *v as i32)?);
                }
            }
            out.edges.push(edge);
        }
        Ok(out)
    })
}

/// The edges and corners of a part with split lines, under the ids of `Part::edges`.
fn split_topology(s: &mut Session, tags: &Tags) -> Result<CadTopology, MeshError> {
    let mut out = CadTopology::default();
    for (id, tag) in &tags.edges {
        let edge = read_edge(s, *tag)?;
        for v in &edge.vertices {
            if !out.vertices.iter().any(|x| x.id == *v) {
                out.vertices.push(read_vertex(s, *v as i32)?);
            }
        }
        out.edges.push(CadEdge { id: id.0, ..edge });
    }
    Ok(out)
}

/// A direction that angles are measured from.
#[derive(Clone, Copy)]
enum Dir {
    /// A face normal. `outward` is true for a solid's flat face (its sign means something).
    Normal { n: V, outward: bool },
    /// A line or axis (its sign means nothing).
    Axis(V),
}

/// Where the middle of a round feature is.
#[derive(Clone, Copy)]
enum Centre {
    Point(V),
    Line { origin: V, direction: V },
}

fn folded_angle(a: V, b: V) -> f64 {
    (dot(a, b).abs() / (norm(a) * norm(b)))
        .clamp(0.0, 1.0)
        .acos()
        .to_degrees()
}

fn angle_between(a: Dir, b: Dir) -> f64 {
    match (a, b) {
        (
            Dir::Normal {
                n: n1,
                outward: true,
            },
            Dir::Normal {
                n: n2,
                outward: true,
            },
        ) => {
            // The inside angle of two flat faces: 180 degrees minus the angle between
            // the outward normals (a box's neighbouring faces give 90). Parallel faces
            // are 0 whichever way they point (opposite faces of a box, or the two
            // coplanar faces of a step), as SolidWorks reports them.
            if norm(cross(n1, n2)) <= 1e-9 * norm(n1) * norm(n2) {
                return 0.0;
            }
            let c = (dot(n1, n2) / (norm(n1) * norm(n2))).clamp(-1.0, 1.0);
            180.0 - c.acos().to_degrees()
        }
        (Dir::Normal { n: n1, .. }, Dir::Normal { n: n2, .. }) => folded_angle(n1, n2),
        (Dir::Axis(a1), Dir::Axis(a2)) => folded_angle(a1, a2),
        (Dir::Normal { n, .. }, Dir::Axis(a)) | (Dir::Axis(a), Dir::Normal { n, .. }) => {
            // Between a line and a plane: 90 degrees minus the angle to the plane's normal.
            90.0 - folded_angle(n, a)
        }
    }
}

fn centre_distance(a: Centre, b: Centre) -> f64 {
    let line_point = |o: V, d: V, p: V| norm(cross(sub(p, o), d)) / norm(d);
    match (a, b) {
        (Centre::Point(p), Centre::Point(q)) => norm(sub(p, q)),
        (Centre::Point(p), Centre::Line { origin, direction })
        | (Centre::Line { origin, direction }, Centre::Point(p)) => {
            line_point(origin, direction, p)
        }
        (
            Centre::Line {
                origin: o1,
                direction: d1,
            },
            Centre::Line {
                origin: o2,
                direction: d2,
            },
        ) => {
            let n = cross(d1, d2);
            if norm(n) <= 1e-9 * norm(d1) * norm(d2) {
                // Parallel axes (two holes drilled the same way): perpendicular distance.
                line_point(o1, d1, o2)
            } else {
                // Skew lines: distance along the common perpendicular.
                dot(sub(o2, o1), n).abs() / norm(n)
            }
        }
    }
}

/// Plain-English word for a face's shape ("flat", "cylindrical", ...).
pub fn face_kind_words(kind: FaceKind) -> &'static str {
    match kind {
        FaceKind::Plane => "flat",
        FaceKind::Cylinder => "cylindrical",
        FaceKind::Cone => "conical",
        FaceKind::Sphere => "spherical",
        FaceKind::Other => "curved",
    }
}

/// Length of a face's outline: its boundary edges, not counting a seam (an edge the face
/// uses once in each direction).
///
/// A piece of a split round face can be several surfaces: an edge that two of them share
/// is a seam too.
fn face_perimeter(s: &mut Session, tags: &[(i32, i32)]) -> Result<Option<f64>, MeshError> {
    let mut signed: Vec<i32> = Vec::new();
    for (i, &(_, tag)) in tags.iter().enumerate() {
        let mine: Vec<i32> = s.boundary(2, tag, true)?.into_iter().map(|b| b.1).collect();
        if i > 0 {
            // Neighbouring surfaces may use the shared edge in the same direction.
            for &e in &mine {
                if signed.contains(&e) {
                    signed.push(-e);
                }
            }
        }
        signed.extend(mine);
    }
    let mut total = 0.0;
    let mut any = false;
    let mut seen: Vec<i32> = Vec::new();
    for &e in &signed {
        let seam = signed.contains(&-e);
        if seam || seen.contains(&e) {
            continue;
        }
        seen.push(e);
        total += s.occ_mass(1, e.abs())?;
        any = true;
    }
    Ok(any.then_some(total))
}

/// Measures `picks` on `part`. With no picks only [`Measurement::part`] is of interest.
/// `density` is the material's density in t/mm³ (for the mass).
///
/// Needs Gmsh (the part's CAD file is read again so the numbers are exact).
pub fn measure(
    part: &Part,
    picks: &[Pick],
    density: Option<f64>,
) -> Result<Measurement, MeshError> {
    let mut unique: Vec<Pick> = Vec::new();
    for p in picks {
        if !unique.contains(p) {
            unique.push(*p);
        }
    }
    with_solid(part, |s, volume, split| {
        let volume_mm3 = s.occ_mass(3, volume)?;
        let part_facts = PartFacts {
            volume: volume_mm3,
            surface_area: part.faces.iter().map(|f| f.area).sum(),
            centre_of_mass: s.occ_center_of_mass(3, volume)?,
            mass: density.map(|d| d * volume_mm3),
        };
        let mut items = Vec::new();
        let mut dirs: Vec<Option<Dir>> = Vec::new();
        let mut centres: Vec<Option<Centre>> = Vec::new();
        for &pick in &unique {
            let (dim, number) = pick.dim_id();
            let entities = pick.entities(split);
            let present = s.entities(dim)?;
            let tag = match entities.first() {
                Some(e) if present.contains(e) => e.1,
                _ => {
                    let what = match pick {
                        Pick::Face(_) => "face",
                        Pick::Edge(_) => "edge",
                        Pick::Vertex(_) => "corner",
                    };
                    return Err(MeshError::Input(format!(
                        "This part has no {what} number {number}."
                    )));
                }
            };
            let mut item = ItemFacts {
                pick,
                title: String::new(),
                area: None,
                perimeter: None,
                length: None,
                radius: None,
                position: None,
            };
            let (mut dir, mut centre) = (None, None);
            match pick {
                Pick::Face(id) => {
                    let Some(face) = part.faces.iter().find(|f| f.id == id) else {
                        return Err(MeshError::Input(format!(
                            "This part has no face number {}.",
                            id.0
                        )));
                    };
                    item.title = format!("Face {} ({})", id.0, face_kind_words(face.kind));
                    item.area = Some(match entities.len() {
                        1 => s.occ_mass(2, tag)?,
                        _ => face.area,
                    });
                    item.perimeter = face_perimeter(s, &entities)?;
                    item.position = Some((
                        [face.centroid.x, face.centroid.y, face.centroid.z],
                        "Centre of the face",
                    ));
                    match face.kind {
                        FaceKind::Plane => {
                            dir = face.normal.map(|n| Dir::Normal {
                                n: [n.x, n.y, n.z],
                                outward: true,
                            });
                        }
                        FaceKind::Cylinder => {
                            item.radius = face.radius;
                            if let Some(a) = face.axis {
                                let d = [a.direction.x, a.direction.y, a.direction.z];
                                dir = Some(Dir::Axis(d));
                                centre = Some(Centre::Line {
                                    origin: [a.origin.x, a.origin.y, a.origin.z],
                                    direction: d,
                                });
                            }
                        }
                        FaceKind::Sphere => item.radius = face.radius,
                        FaceKind::Cone | FaceKind::Other => {}
                    }
                }
                Pick::Edge(_) => {
                    let e = CadEdge {
                        id: number,
                        ..read_edge(s, tag)?
                    };
                    item.length = Some(e.length);
                    match (e.kind, e.circle) {
                        (EdgeKind::Circle, Some(c)) => {
                            let arc = if e.vertices.len() <= 1 {
                                "circle"
                            } else {
                                "arc"
                            };
                            item.title = format!("Edge {} ({arc})", e.id);
                            item.radius = Some(c.radius);
                            item.position = Some((c.centre, "Centre"));
                            dir = Some(Dir::Normal {
                                n: c.normal,
                                outward: false,
                            });
                            centre = Some(Centre::Point(c.centre));
                        }
                        (EdgeKind::Line, _) => {
                            item.title = format!("Edge {} (straight)", e.id);
                            if let (Some(a), Some(b)) = (e.points.first(), e.points.last()) {
                                dir = unit(sub(*b, *a)).map(Dir::Axis);
                            }
                        }
                        _ => item.title = format!("Edge {} (curved)", e.id),
                    }
                }
                Pick::Vertex(_) => {
                    let v = read_vertex(s, tag)?;
                    item.title = format!("Corner {}", v.id);
                    item.position = Some((v.position, "Position"));
                }
            }
            items.push(item);
            dirs.push(dir);
            centres.push(centre);
        }

        let pair = if let [a, b] = unique.as_slice() {
            let mut nearest: Option<(f64, V, V)> = None;
            for x in a.entities(split) {
                for y in b.entities(split) {
                    let d = s.occ_distance(x, y)?;
                    if nearest.is_none_or(|n| d.0 < n.0) {
                        nearest = Some(d);
                    }
                }
            }
            let (distance, from, to) = nearest.ok_or_else(|| {
                MeshError::Input("SimpleSim could not measure between these two.".into())
            })?;
            let angle_degrees = match (dirs[0], dirs[1]) {
                (Some(x), Some(y)) => Some(angle_between(x, y)),
                _ => None,
            };
            let centre_distance = match (centres[0], centres[1]) {
                (Some(x), Some(y)) => Some(self::centre_distance(x, y)),
                _ => None,
            };
            Some(PairFacts {
                distance,
                from,
                to,
                delta: sub(to, from),
                angle_degrees,
                centre_distance,
            })
        } else {
            None
        };
        let all_faces = unique.len() >= 2 && unique.iter().all(|p| matches!(p, Pick::Face(_)));
        let all_edges = unique.len() >= 2 && unique.iter().all(|p| matches!(p, Pick::Edge(_)));
        Ok(Measurement {
            part: part_facts,
            total_area: all_faces.then(|| items.iter().filter_map(|i| i.area).sum()),
            total_length: all_edges.then(|| items.iter().filter_map(|i| i.length).sum()),
            items,
            pair,
        })
    })
}

/// A number with six significant digits and no trailing zeros ("100", "0.0125", "1.2346e7").
fn sig6(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let a = v.abs();
    if !(1e-4..1e9).contains(&a) {
        return format!("{v:.5e}");
    }
    let decimals = (5 - a.log10().floor() as i32).max(0) as usize;
    let text = format!("{v:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    };
    if text == "-0" { "0".into() } else { text }
}

/// A value with its unit in the project's display units, e.g. "100 mm" (six significant
/// digits).
pub fn with_unit(units: DisplayUnits, q: Quantity, internal: f64) -> String {
    format!(
        "{} {}",
        sig6(units.to_display(q, internal)),
        units.unit_label(q)
    )
}

fn point_text(units: DisplayUnits, p: [f64; 3]) -> String {
    let c = |v: f64| sig6(units.to_display(Quantity::Length, v));
    format!(
        "({}, {}, {}) {}",
        c(p[0]),
        c(p[1]),
        c(p[2]),
        units.unit_label(Quantity::Length)
    )
}

impl Measurement {
    /// The report in plain English and the project's display units: one section per
    /// picked item, one for the pair (two picks), one for totals (several faces or
    /// edges), and the whole part's facts when nothing is picked.
    pub fn sections(&self, units: DisplayUnits) -> Vec<Section> {
        let len = |v: f64| with_unit(units, Quantity::Length, v);
        let row = |label: &str, value: String| Row {
            label: label.to_string(),
            value,
        };
        let mut out = Vec::new();
        for item in &self.items {
            let mut rows = Vec::new();
            if let Some(a) = item.area {
                rows.push(row("Area", with_unit(units, Quantity::Area, a)));
            }
            if let Some(p) = item.perimeter {
                rows.push(row("Perimeter", len(p)));
            }
            if let Some(l) = item.length {
                rows.push(row("Length", len(l)));
            }
            if let Some(r) = item.radius {
                rows.push(row("Radius", len(r)));
                rows.push(row("Diameter", len(2.0 * r)));
            }
            if let Some((p, name)) = item.position {
                rows.push(row(name, point_text(units, p)));
            }
            out.push(Section {
                heading: item.title.clone(),
                rows,
            });
        }
        if let Some(p) = &self.pair {
            let mut rows = vec![
                row("Shortest distance", len(p.distance)),
                row("Distance in X (ΔX)", len(p.delta[0])),
                row("Distance in Y (ΔY)", len(p.delta[1])),
                row("Distance in Z (ΔZ)", len(p.delta[2])),
            ];
            if let Some(a) = p.angle_degrees {
                rows.push(row("Angle", format!("{} °", sig6(a))));
            }
            if let Some(c) = p.centre_distance {
                rows.push(row("Distance between centres", len(c)));
            }
            out.push(Section {
                heading: "Between the two picks".into(),
                rows,
            });
        }
        let mut totals = Vec::new();
        if let Some(a) = self.total_area {
            totals.push(row("Total area", with_unit(units, Quantity::Area, a)));
        }
        if let Some(l) = self.total_length {
            totals.push(row("Total length", len(l)));
        }
        if !totals.is_empty() {
            out.push(Section {
                heading: "Total".into(),
                rows: totals,
            });
        }
        if self.items.is_empty() {
            let p = &self.part;
            let mass = p.mass.map_or_else(
                || "Choose a material to see the mass".to_string(),
                |m| with_unit(units, Quantity::Mass, m),
            );
            out.push(Section {
                heading: "Whole part".into(),
                rows: vec![
                    row("Volume", with_unit(units, Quantity::Volume, p.volume)),
                    row("Mass", mass),
                    row(
                        "Surface area",
                        with_unit(units, Quantity::Area, p.surface_area),
                    ),
                    row("Centre of mass", point_text(units, p.centre_of_mass)),
                ],
            });
        }
        out
    }
}
