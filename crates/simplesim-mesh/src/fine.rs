//! The mesh of a fine model (issue #354): the piece of a part inside a box, meshed finely,
//! with the faces that the box cut (submodelling; `simplesim_solver::submodel` solves it).
//!
//! # Method
//! 1. The part is opened as for its own mesh: at its place, its faces divided by its split
//!    lines.
//! 2. A copy of the solid is intersected with the box by OpenCASCADE. The part itself stays
//!    in the model until step 4, to compare with.
//! 3. Every face and edge of the piece is recognised (below), and what cannot be meshed well
//!    is refused in plain words.
//! 4. The piece alone is meshed, by the same steps as a whole part.
//!
//! # A box side on a face of the part
//! OpenCASCADE takes points closer than 1e-7 mm as the same. A box side that is a little
//! further than that from a face of the part would cut off a sliver, or leave one. So a side
//! within [`split::SAME`](crate::split) (1e-6) of the part's diagonal, but at least 1e-7 mm,
//! of a flat face, or of any edge that lies along the side, is moved exactly onto it. The
//! box that was used is returned. The face is then the part's own face, not a cut face: with
//! the box on the material's side of it, it is in the piece as a whole; with the box on the
//! other side, it is outside.
//!
//! # Which face is which
//! Gmsh gives OpenCASCADE's history only for the shapes that go into the operation, not for
//! their faces, and its list is not reliable for shapes that were left alone. So faces are
//! recognised by geometry. Up to 9 points spread over the inside of each face of the piece
//! are measured against the part's trimmed faces and the box sides:
//! * all on one face of the part: a piece of that face, also when it lies on a box side;
//! * on no face, but all on one box side: a cut face;
//! * anything else is an error, never a guess.
//!
//! This is checked by a second calculation: the area that the piece has of each face of the
//! part must be the area of that face less what is left of it when the box is cut away.
//! Edges are recognised in the same way; an edge that only the cut made has no id.
//!
//! # Element size (starting values, to be tuned with experience)
//! A typed size is the largest element size, as in the mesh settings. The automatic size at a
//! place is the smallest of:
//! * 1/25 of the piece's diagonal ([`auto_size`]: about 25 000 elements in a cube);
//! * the thinnest wall of the piece over 2.5, as for whole parts;
//! * **half** the size that the full run's elements have at that place; without a full run,
//!   half the automatic size of the whole part;
//! * on a small face, half its mean width, but not under 1/20 of the overall size.
//!
//! Round faces get 24 elements per full circle (whole parts: 12), typed size or not.
//!
//! All automatic sizes are then made larger together until the estimate (volume over that of
//! a regular tetrahedron) is at most [`MAX_ESTIMATE`] elements: about 90 000 high-quality
//! nodes. That is four times the limit of a whole part's automatic mesh, so halving the size
//! fits for a box with up to half of such a mesh. When it costs more than a quarter of the
//! fineness, [`LIMITED_NOTE`] says so. A mesh that still passes the node limit of adaptive
//! meshing (300 000) is made again, coarser.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use simplesim_core::adaptive::SizeField;
use simplesim_core::run::{FeMesh, Point, RunControl, Stage, tet_volume};
use simplesim_core::{
    AdaptiveSettings, ElementOrder, FaceId, MeshSettings, MeshSize, Part, PartEdgeId, timing,
};

use crate::MeshError;
use crate::angles::degrees_between;
use crate::controls;
use crate::estimate::{Band, estimate_tets};
use crate::fit::{norm, scale, sub, unit};
use crate::import::{TempFile, cad_extension, isolate, open_part_file, read_logged, solid_tags};
use crate::joints::{inner_points, outward_sign};
use crate::session::Session;
use crate::split::{Fragment, SAME, THINNEST, divide_opened, on_face, read_fragment};
use crate::thickness;
use crate::volume::{
    ELEMENTS_THROUGH_WALL, MESHING_SHARE, UNMEASURED_NOTE, auto_size, automatic_size_in,
    check_cancel, check_settings, read_elements, round2, set_options, set_progress,
};

/// The ids of cut faces start here (the faces of a part are numbered from 1).
pub const CUT_FACES_FROM: u32 = 4_000_000_000;
/// Note of a mesh whose automatic size was held back to limit the number of elements.
pub const LIMITED_NOTE: &str = "The automatic mesh of this area is coarser than it should be, to keep the run short \u{2014} make the area smaller, or type a smaller element size, for better accuracy.";

/// Points closer than this (mm) are the same for OpenCASCADE (`Precision::Confusion`).
const CONFUSION: f64 = 1e-7;
/// Relative difference allowed between the two calculations of an area. They compare which
/// face is which, not digits: OpenCASCADE integrates areas with curved borders numerically.
const SAME_AREA: f64 = 1e-3;
/// A face with no more than this share outside the box is in it as a whole.
const NOTHING_LEFT: f64 = 1e-6;
/// The piece must be at least this share of its diagonal long in each direction it was cut in.
const THINNEST_SLICE: f64 = 1e-2;
/// The least distance from a cut face to a face it does not meet, as a share of the piece's
/// diagonal.
const SMALLEST_GAP: f64 = 1e-3;
/// The least angle (degrees) of the material between a cut face and a face it meets. Less is
/// a side that touches a round face from inside the box, or almost does.
const SHARPEST_WEDGE: f64 = 2.0;

/// Elements per full circle on curved faces (starting value).
const CURVATURE: u32 = 24;
/// The size in the full run over the automatic size at the same place (starting value).
const FINER: f64 = 2.0;
/// Elements across the mean width of a small face (starting value).
const ACROSS_FACE: f64 = 2.0;
/// The smallest size a small face can ask for, as a share of the overall size.
const FACE_FLOOR: f64 = 0.05;
/// Growth from element to element next to a small face, for the estimate only.
const GROWTH: f64 = 1.5;
/// Most elements by the estimate (starting value). Gmsh makes about 0.6 times as many.
const MAX_ESTIMATE: f64 = 1.0e5;
/// Coarser than the rule by more than this: [`LIMITED_NOTE`].
const MUCH_COARSER: f64 = 1.25;
/// The edge of a regular tetrahedron with the volume of Gmsh's elements, over the size asked
/// for (measured: `GMSH_TET` in `simplesim_solver::adaptive::sizes`).
const GMSH_TET: f64 = 1.2;

/// The area of a fine model and how to mesh it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FineArea<'a> {
    /// The corner of the box with the lowest coordinates (mm, global).
    pub low: Point,
    /// The corner with the highest coordinates.
    pub high: Point,
    /// The largest element size (mm); `None` for the automatic size (see the module notes).
    pub size: Option<f64>,
    /// Tet4 (draft) or Tet10 (high quality).
    pub element: ElementOrder,
    /// The mesh of the full run, which the automatic size is measured against; `None` when
    /// there is none yet. Not used with a typed size.
    pub full_mesh: Option<&'a FeMesh>,
}

/// A side of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BoxSide {
    /// The side at the lowest X.
    XLow,
    /// The side at the highest X.
    XHigh,
    /// The side at the lowest Y.
    YLow,
    /// The side at the highest Y.
    YHigh,
    /// The side at the lowest Z.
    ZLow,
    /// The side at the highest Z.
    ZHigh,
}

impl BoxSide {
    /// All six.
    pub const ALL: [Self; 6] = [
        Self::XLow,
        Self::XHigh,
        Self::YLow,
        Self::YHigh,
        Self::ZLow,
        Self::ZHigh,
    ];

    /// 0, 1 or 2: the side is square to X, Y or Z.
    pub fn axis(self) -> usize {
        match self {
            Self::XLow | Self::XHigh => 0,
            Self::YLow | Self::YHigh => 1,
            Self::ZLow | Self::ZHigh => 2,
        }
    }

    /// Whether it is the side at the higher coordinate.
    pub fn is_high(self) -> bool {
        matches!(self, Self::XHigh | Self::YHigh | Self::ZHigh)
    }

    /// For messages, for example "low X side".
    pub fn words(self) -> &'static str {
        match self {
            Self::XLow => "low X side",
            Self::XHigh => "high X side",
            Self::YLow => "low Y side",
            Self::YHigh => "high Y side",
            Self::ZLow => "low Z side",
            Self::ZHigh => "high Z side",
        }
    }
}

/// A face that the box cut through the part. One side of the box can have several.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutFace {
    /// Its id in the mesh's `face_tris` ([`CUT_FACES_FROM`] and up; never one of the part's).
    pub id: FaceId,
    /// The side of the box it lies on.
    pub side: BoxSide,
    /// Its area in the CAD shape (mm²).
    pub area: f64,
}

/// How much of a face of the part is in the piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceInBox {
    /// All of it.
    Whole,
    /// Some of it.
    Partly,
    /// Nothing: the mesh has no triangles for it.
    Outside,
}

/// A face of the part (a piece, for a face with split lines) and its share in the piece. To
/// keep the force per area, a total force on it is multiplied by `area / whole_area`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceShare {
    /// Whole, partly or outside.
    pub place: FaceInBox,
    /// The area inside the box (mm², from the CAD shape, not from the mesh).
    pub area: f64,
    /// The area of the whole face (mm², likewise).
    pub whole_area: f64,
}

/// The mesh of the piece of a part inside a box.
#[derive(Debug, Clone, PartialEq)]
pub struct FineAreaMesh {
    /// The mesh, of one 3D part. `face_tris` and `edge_lines` have the part's own ids for all
    /// that is left of the part, and the ids of `cut_faces`.
    pub mesh: FeMesh,
    /// The faces the box cut, by side.
    pub cut_faces: Vec<CutFace>,
    /// Every face of the part that a load can be on.
    pub faces: BTreeMap<FaceId, FaceShare>,
    /// The box that was used: as asked for, except that a side almost on a face or an edge of
    /// the part was moved onto it (see the module notes).
    pub low: Point,
    /// Its other corner.
    pub high: Point,
    /// The volume of the piece in the CAD shape (mm³).
    pub volume: f64,
    /// The largest element size asked of the mesher (mm).
    pub element_size: f64,
}

fn refuse<T>(text: impl Into<String>) -> Result<T, MeshError> {
    Err(MeshError::Input(text.into()))
}

fn lost(what: &str) -> MeshError {
    MeshError::Input(format!(
        "SimpleSim could not follow {what} when the box was cut out of the part. Move the sides \
         of the box a little."
    ))
}

/// Cuts the box of `area` out of `part` and meshes the piece (see the module notes).
/// Progress and Cancel work as in [`crate::mesh_part`]. Errors in plain English: the box
/// misses the part, holds all of it, cuts it into separate pieces, or leaves a sliver.
pub fn mesh_fine_area(
    part: &Part,
    area: &FineArea,
    control: &RunControl,
) -> Result<FineAreaMesh, MeshError> {
    let limits = Limits {
        elements: MAX_ESTIMATE,
        nodes: AdaptiveSettings::default().max_nodes as usize,
    };
    mesh_limited(part, area, limits, control)
}

/// What an automatic mesh may have.
#[derive(Clone, Copy)]
struct Limits {
    /// Elements by the estimate.
    elements: f64,
    /// Nodes in the end.
    nodes: usize,
}

fn mesh_limited(
    part: &Part,
    area: &FineArea,
    limits: Limits,
    control: &RunControl,
) -> Result<FineAreaMesh, MeshError> {
    check_cancel(control)?;
    set_progress(control, 0.0);
    let settings = MeshSettings {
        element: area.element,
        size: area
            .size
            .map_or(MeshSize::Auto, |size| MeshSize::Value { size }),
        ..MeshSettings::default()
    };
    check_settings(&settings)?;
    if !(area.low.iter().chain(&area.high)).all(|v| v.is_finite())
        || (0..3).any(|k| area.low[k] >= area.high[k])
    {
        return refuse("The lengths of the box along X, Y and Z must be more than zero.");
    }
    if (area.full_mesh).is_some_and(|m| m.is_2d() || !m.parts.is_empty()) {
        return refuse("A fine model of one area works for 3D studies with one part only.");
    }
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    let mut coarser = 1.0;
    let mut tries = 0;
    let out = loop {
        let out = read_logged(|s| {
            let whole = open(s, file.path(), part, area)?;
            let cut = cut_out(s, &whole, area)?;
            check_cancel(control)?;
            set_progress(control, 0.1);
            mesh_piece(s, &whole, cut, area, limits, coarser, control)
        })?;
        let nodes = out.mesh.nodes.len();
        tries += 1;
        if area.size.is_some() || nodes <= limits.nodes || tries == 4 {
            break out;
        }
        coarser *= 1.1 * (nodes as f64 / limits.nodes as f64).cbrt();
    };
    check_cancel(control)?;
    out.mesh.validate().map_err(MeshError::Gmsh)?;
    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = MESHING_SHARE;
        p.nodes = Some(out.mesh.nodes.len());
        p.elements = Some(out.mesh.tets.len());
    });
    Ok(out)
}

// ---------------------------------------------------------------------------------
// The part.

/// A surface or curve of the part with the box round it.
struct Known<Id> {
    id: Id,
    tag: i32,
    low: Point,
    high: Point,
}

impl<Id: Copy> Known<Id> {
    fn read(s: &mut Session, dim: i32, id: Id, tag: i32) -> Result<Self, MeshError> {
        let (low, high) = s.bounding_box(dim, tag)?;
        Ok(Self { id, tag, low, high })
    }
}

/// The part, open in Gmsh.
struct Whole {
    volume: i32,
    diag: f64,
    low: Point,
    high: Point,
    /// Lengths up to this (mm) are nothing.
    tolerance: f64,
    faces: Vec<Known<FaceId>>,
    edges: Vec<Known<PartEdgeId>>,
    /// The automatic element size of the whole part; only read when it is needed.
    size: Option<f64>,
}

fn open(
    s: &mut Session,
    path: &std::path::Path,
    part: &Part,
    area: &FineArea,
) -> Result<Whole, MeshError> {
    let volumes = open_part_file(s, path, part)?;
    let volume = match volumes.as_slice() {
        [(_, tag)] => *tag,
        _ => {
            return refuse(format!(
                "A fine model needs a part with one solid body; this one has {}.",
                volumes.len()
            ));
        }
    };
    let (low, high) = s.bounding_box(3, volume)?;
    let diag = norm(sub(high, low));
    if !(diag > 0.0 && diag.is_finite()) {
        return refuse("The part has no size.");
    }
    let size = match (area.size, area.full_mesh) {
        (None, None) => Some(automatic_size_in(s, volume, diag, &mut Vec::new())?),
        _ => None,
    };
    let mut faces = Vec::new();
    let mut edges = Vec::new();
    let volume = match divide_opened(s, part, volume)? {
        Some(tags) => {
            for (id, list) in tags.faces {
                for tag in list {
                    faces.push(Known::read(s, 2, id, tag)?);
                }
            }
            for (id, tag) in tags.edges {
                edges.push(Known::read(s, 1, id, tag)?);
            }
            tags.volume
        }
        None => {
            let (f, e) = solid_tags(s, volume)?;
            for tag in f {
                faces.push(Known::read(s, 2, FaceId(tag as u32), tag)?);
            }
            for tag in e {
                edges.push(Known::read(s, 1, PartEdgeId(tag as u32), tag)?);
            }
            volume
        }
    };
    if faces.iter().any(|f| f.id.0 >= CUT_FACES_FROM) {
        return refuse("A face of this part has a number that is too large for a fine model.");
    }
    Ok(Whole {
        volume,
        diag,
        low,
        high,
        tolerance: (SAME * diag).max(CONFUSION),
        faces,
        edges,
        size,
    })
}

// ---------------------------------------------------------------------------------
// The cut.

/// A box by its two corners.
#[derive(Clone, Copy)]
struct Bounds {
    low: Point,
    high: Point,
}

impl Bounds {
    fn at(&self, side: BoxSide) -> f64 {
        let corner = if side.is_high() { self.high } else { self.low };
        corner[side.axis()]
    }

    /// The side that all `points` lie on.
    fn side_of(&self, points: &[Point], tolerance: f64) -> Option<BoxSide> {
        BoxSide::ALL.into_iter().find(|side| {
            let at = self.at(*side);
            (points.iter()).all(|p| (p[side.axis()] - at).abs() <= tolerance)
        })
    }
}

/// The piece, recognised.
struct Cut {
    volume: i32,
    used: Bounds,
    /// Its surfaces by face of the part.
    kept: BTreeMap<FaceId, Vec<Fragment>>,
    cut: Vec<(BoxSide, Fragment)>,
    /// Its curves on edges of the part.
    edges: Vec<(PartEdgeId, i32)>,
    faces: BTreeMap<FaceId, FaceShare>,
    diag: f64,
}

/// Moves box sides that are almost on a flat face or an edge of the part onto it.
fn snapped(s: &mut Session, whole: &Whole, area: &FineArea) -> Result<Bounds, MeshError> {
    let mut nearest = [(whole.tolerance, None); 6];
    for e in &whole.edges {
        let (t0, t1) = s.curve_bounds(e.tag)?;
        let ts: Vec<f64> = (0..=8)
            .map(|i| t0 + (t1 - t0) * f64::from(i) / 8.0)
            .collect();
        let points = s.curve_points(e.tag, &ts)?;
        if points.is_empty() || s.occ_mass(1, e.tag)? <= whole.tolerance {
            continue;
        }
        for (side, best) in BoxSide::ALL.into_iter().zip(&mut nearest) {
            let k = side.axis();
            let at = if side.is_high() { area.high } else { area.low }[k];
            let off = (points.iter()).fold(0.0, |m: f64, p| m.max((p[k] - at).abs()));
            if off <= best.0 {
                let mean = points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64;
                *best = (off, Some(mean));
            }
        }
    }
    let mut out = Bounds {
        low: area.low,
        high: area.high,
    };
    for (side, (_, to)) in BoxSide::ALL.into_iter().zip(nearest) {
        if let Some(to) = to {
            let corner = if side.is_high() {
                &mut out.high
            } else {
                &mut out.low
            };
            corner[side.axis()] = to;
        }
    }
    Ok(out)
}

const TOO_SMALL: &str = "The box is too small to mesh the part inside it. Make the box larger.";

fn cut_out(s: &mut Session, whole: &Whole, area: &FineArea) -> Result<Cut, MeshError> {
    let used = snapped(s, whole, area)?;
    if (0..3).any(|k| used.high[k] - used.low[k] < THINNEST * whole.diag) {
        return refuse(TOO_SMALL);
    }
    // A side far outside the part does not matter, but large numbers would cost digits.
    let room = 0.1 * whole.diag;
    let tool = Bounds {
        low: std::array::from_fn(|k| used.low[k].max(whole.low[k] - room)),
        high: std::array::from_fn(|k| used.high[k].min(whole.high[k] + room)),
    };
    let misses = || {
        refuse(
            "The box misses the part: there is nothing inside it to mesh. Move the box onto the \
             part.",
        )
    };
    if (0..3).any(|k| tool.low[k] >= tool.high[k]) {
        return misses();
    }
    let copy = s.occ_copy(&[(3, whole.volume)])?;
    let cutter = s.occ_add_box(tool.low, sub(tool.high, tool.low))?;
    let out = s.occ_boolean_entities(2, &copy, &[(3, cutter)], true, true)?;
    s.occ_synchronize()?;
    let volumes: BTreeSet<i32> = out.iter().filter(|e| e.0 == 3).map(|e| e.1).collect();
    let volume = match volumes.len() {
        0 => return misses(),
        1 => volumes.into_iter().next().unwrap_or_default(),
        n => {
            return refuse(format!(
                "The box cuts the part into {n} separate pieces. A fine model needs one \
                 connected piece: make the box larger, or move it."
            ));
        }
    };

    let mut kept: BTreeMap<FaceId, Vec<Fragment>> = BTreeMap::new();
    let mut cut: Vec<(BoxSide, Fragment)> = Vec::new();
    let (surfaces, curves) = solid_tags(s, volume)?;
    for tag in surfaces {
        let fragment = read_fragment(s, tag, 1e-3 * whole.tolerance)?;
        match place_of(s, whole, &used, tag)? {
            Place::Face(id) => kept.entry(id).or_default().push(fragment),
            Place::Side(side) => cut.push((side, fragment)),
        }
    }
    if cut.is_empty() {
        return refuse(
            "The box holds the whole part, so there is nothing to cut out. Make the box \
             smaller, or make the mesh of the full study finer.",
        );
    }
    // An order that depends on the geometry only.
    cut.sort_by(|(a, x), (b, y)| {
        let place = |f: &Fragment| crate::fit::snapped(f.centroid, whole.tolerance);
        let by_place = (place(x).partial_cmp(&place(y))).unwrap_or(std::cmp::Ordering::Equal);
        a.cmp(b).then(by_place).then(x.area.total_cmp(&y.area))
    });
    let faces = shares(s, whole, &used, &tool, &kept)?;
    let mut edges = Vec::new();
    for tag in curves {
        if let Some(id) = edge_of(s, whole, &used, tag)? {
            edges.push((id, tag));
        }
    }
    let (low, high) = s.bounding_box(3, volume)?;
    let out = Cut {
        volume,
        used,
        kept,
        cut,
        edges,
        faces,
        diag: norm(sub(high, low)),
    };
    refuse_slivers(s, whole, &out, sub(high, low))?;
    isolate(s, (3, volume))?;
    Ok(out)
}

/// What a surface of the piece is.
enum Place {
    Face(FaceId),
    Side(BoxSide),
}

/// The entities among `known` that all `points` lie on.
fn holders<Id: Copy + PartialEq>(
    s: &mut Session,
    dim: i32,
    known: &[Known<Id>],
    points: &[Point],
    tolerance: f64,
) -> Result<Vec<Id>, MeshError> {
    let mut out = Vec::new();
    for k in known {
        let room = 1e-3 * norm(sub(k.high, k.low)) + tolerance;
        let near = (points.iter())
            .all(|p| (0..3).all(|i| p[i] >= k.low[i] - room && p[i] <= k.high[i] + room));
        if !near {
            continue;
        }
        let mut all = true;
        for p in points {
            all = if dim == 2 {
                on_face(s, *p, k.tag, tolerance)?
            } else {
                let point = s.occ_add_point(*p)?;
                let off = s.occ_distance((0, point), (1, k.tag))?.0;
                s.occ_remove(&[(0, point)], false)?;
                off <= tolerance
            };
            if !all {
                break;
            }
        }
        if all && !out.contains(&k.id) {
            out.push(k.id);
        }
    }
    Ok(out)
}

/// Which face of the part, or side of the box, surface `tag` of the piece lies on.
fn place_of(s: &mut Session, whole: &Whole, used: &Bounds, tag: i32) -> Result<Place, MeshError> {
    let points: Vec<Point> = inner_points(s, tag, 9)?.into_iter().map(|p| p.2).collect();
    if points.is_empty() {
        return Err(lost("a very narrow face"));
    }
    let step = points.len().div_ceil(9);
    let points: Vec<Point> = points.into_iter().step_by(step).collect();
    let on = holders(s, 2, &whole.faces, &points, whole.tolerance)?;
    match (on.as_slice(), used.side_of(&points, whole.tolerance)) {
        ([id], _) => Ok(Place::Face(*id)),
        ([], Some(side)) => Ok(Place::Side(side)),
        ([], None) => Err(lost("a face")),
        ([a, b, ..], _) => Err(lost(&format!("faces {} and {}", a.0, b.0))),
    }
}

/// Which edge of the part curve `tag` of the piece lies on; `None` for one of the cut.
fn edge_of(
    s: &mut Session,
    whole: &Whole,
    used: &Bounds,
    tag: i32,
) -> Result<Option<PartEdgeId>, MeshError> {
    if s.occ_mass(1, tag)? <= whole.tolerance {
        return Ok(None); // the tip of a cone, the pole of a ball
    }
    let (t0, t1) = s.curve_bounds(tag)?;
    let points = s.curve_points(tag, &[0.1, 0.3, 0.5, 0.7, 0.9].map(|x| t0 + x * (t1 - t0)))?;
    let on = holders(s, 1, &whole.edges, &points, whole.tolerance)?;
    match on.as_slice() {
        [id] => Ok(Some(*id)),
        [] if used.side_of(&points, whole.tolerance).is_some() => Ok(None),
        [] => Err(lost("an edge")),
        [a, b, ..] => Err(lost(&format!("edges {} and {}", a.0, b.0))),
    }
}

/// The share of every face of the part, checked by a second calculation (module notes).
fn shares(
    s: &mut Session,
    whole: &Whole,
    used: &Bounds,
    tool: &Bounds,
    kept: &BTreeMap<FaceId, Vec<Fragment>>,
) -> Result<BTreeMap<FaceId, FaceShare>, MeshError> {
    // (whole area, area outside the box, area that must be in the piece)
    let mut sums: BTreeMap<FaceId, (f64, f64, f64)> = BTreeMap::new();
    for f in &whole.faces {
        let all = s.occ_mass(2, f.tag)?;
        let t = whole.tolerance;
        let apart = |k: usize| f.high[k] < used.low[k] - t || f.low[k] > used.high[k] + t;
        let within = |k: usize| f.low[k] >= used.low[k] - t && f.high[k] <= used.high[k] + t;
        let left = if (0..3).any(apart) {
            all
        } else if (0..3).all(within) {
            0.0
        } else {
            let face = s.occ_copy(&[(2, f.tag)])?;
            let cutter = s.occ_add_box(tool.low, sub(tool.high, tool.low))?;
            let rest = s.occ_boolean_entities(0, &face, &[(3, cutter)], true, true)?;
            let mut area = 0.0;
            for (_, tag) in rest.iter().filter(|e| e.0 == 2) {
                area += s.occ_mass(2, *tag)?;
            }
            if !rest.is_empty() {
                s.occ_remove(&rest, true)?;
            }
            area
        };
        let mut inside = all - left;
        if inside > 0.0 && !material_inside(s, whole, used, f)? {
            inside = 0.0;
        }
        let sum = sums.entry(f.id).or_default();
        *sum = (sum.0 + all, sum.1 + left, sum.2 + inside);
    }
    s.occ_synchronize()?;
    let mut out = BTreeMap::new();
    for (id, (all, left, expected)) in sums {
        let area: f64 = kept.get(&id).into_iter().flatten().map(|f| f.area).sum();
        if (area - expected).abs() > SAME_AREA * all + whole.tolerance * all.sqrt() {
            return Err(lost(&format!("face {}", id.0)));
        }
        let (place, area) = if !kept.contains_key(&id) {
            (FaceInBox::Outside, 0.0)
        } else if left <= NOTHING_LEFT * all {
            (FaceInBox::Whole, all)
        } else {
            (FaceInBox::Partly, area)
        };
        out.insert(
            id,
            FaceShare {
                place,
                area,
                whole_area: all,
            },
        );
    }
    Ok(out)
}

/// Whether the material behind face `f` is on the box's side of it: false only for a face
/// that lies in a side of the box and looks into the box.
fn material_inside(
    s: &mut Session,
    whole: &Whole,
    used: &Bounds,
    f: &Known<FaceId>,
) -> Result<bool, MeshError> {
    let points: Vec<Point> = inner_points(s, f.tag, 9)?
        .into_iter()
        .map(|p| p.2)
        .collect();
    let Some(side) = used.side_of(&points, whole.tolerance) else {
        return Ok(true);
    };
    let Some(mut p) = points.get(points.len() / 2).copied() else {
        return Ok(true);
    };
    let step = 10.0 * whole.tolerance;
    p[side.axis()] += if side.is_high() { -step } else { step };
    s.is_inside(whole.volume, p)
}

/// Refuses a piece that is too thin somewhere because of the cut.
fn refuse_slivers(
    s: &mut Session,
    whole: &Whole,
    piece: &Cut,
    lengths: Point,
) -> Result<(), MeshError> {
    if piece.diag < THINNEST * whole.diag {
        return refuse(TOO_SMALL);
    }
    for (side, _) in &piece.cut {
        let k = side.axis();
        if lengths[k] < THINNEST_SLICE * piece.diag {
            return refuse(format!(
                "The box holds only a very thin slice of the part along {}. Make the box larger \
                 in that direction.",
                ["X", "Y", "Z"][k]
            ));
        }
    }
    let narrow = |f: &Fragment| 2.0 * f.area < THINNEST * piece.diag * f.border;
    if let Some((side, _)) = piece.cut.iter().find(|(_, f)| narrow(f)) {
        return refuse(format!(
            "The {} of the box cuts only a sliver of the part. Move that side a little.",
            side.words()
        ));
    }
    for (id, list) in &piece.kept {
        if piece.faces.get(id).map(|f| f.place) == Some(FaceInBox::Partly)
            && list.iter().any(narrow)
        {
            return refuse(format!(
                "The box leaves only a sliver of face {}. Move the side of the box that goes \
                 through that face a little.",
                id.0
            ));
        }
    }
    // Every surface with its corners and the box round it.
    let kept = (piece.kept.iter()).flat_map(|(id, l)| l.iter().map(move |f| (Some(*id), f.tag)));
    let cut = piece.cut.iter().map(|(_, f)| (None, f.tag));
    let mut all = Vec::new();
    for (id, tag) in kept.chain(cut) {
        let mut corners = BTreeSet::new();
        let mut border = BTreeSet::new();
        for (_, c) in s.boundary(2, tag, false)? {
            border.insert(c.abs());
            corners.extend(s.boundary(1, c.abs(), false)?.iter().map(|p| p.1.abs()));
        }
        all.push((id, corners, border, Known::read(s, 2, (), tag)?));
    }
    let limit = SMALLEST_GAP * piece.diag;
    for (side, f) in &piece.cut {
        let Some((_, corners, border, a)) = all.iter().find(|x| x.3.tag == f.tag) else {
            continue;
        };
        for (id, others, lines, b) in &all {
            let far = (0..3).any(|k| b.low[k] > a.high[k] + limit || b.high[k] < a.low[k] - limit);
            if a.tag == b.tag || far {
                continue;
            }
            let sliver = if corners.is_disjoint(others) {
                s.occ_distance((2, a.tag), (2, b.tag))?.0 < limit
            } else {
                let mut shared = border.intersection(lines);
                shared.try_fold(false, |thin, curve| {
                    Ok(thin || (id.is_some() && is_wedge(s, piece, *side, *curve, b.tag)?))
                })?
            };
            if sliver {
                let what = id.map_or("another side of the box".into(), |i| {
                    format!("face {}", i.0)
                });
                return refuse(format!(
                    "The {} of the box leaves only a sliver of the part next to {what}. Move \
                     that side a little.",
                    side.words()
                ));
            }
        }
    }
    Ok(())
}

/// Whether the material between a cut face on `side` and the surface `other` of the piece is
/// a very thin wedge at `curve`, where they meet. The piece is on one side of the cut, so
/// the angle of the material is 180° less the turn between the outward normals.
fn is_wedge(
    s: &mut Session,
    piece: &Cut,
    side: BoxSide,
    curve: i32,
    other: i32,
) -> Result<bool, MeshError> {
    let (t0, t1) = s.curve_bounds(curve)?;
    let ts = [0.1, 0.5, 0.9].map(|x| t0 + x * (t1 - t0));
    let uv = s.curve_on_surface(curve, &ts, other)?;
    let sign = outward_sign(s, piece.volume, other, piece.diag)?;
    let mut out = [0.0; 3];
    out[side.axis()] = if side.is_high() { 1.0 } else { -1.0 };
    Ok((s.normals(other, &uv)?.into_iter())
        .filter_map(unit)
        .any(|n| 180.0 - degrees_between(out, scale(n, sign)) < SHARPEST_WEDGE))
}

// ---------------------------------------------------------------------------------
// The mesh.

/// The sizes of an automatic mesh, before the limit on its elements.
struct Sizes {
    overall: f64,
    /// Small faces: Gmsh's surface, size, area.
    small: Vec<(i32, f64, f64)>,
    /// The full run's elements round the box, with the size wanted at their nodes.
    field: Option<(FeMesh, Vec<f64>)>,
}

impl Sizes {
    /// The estimated number of elements with all sizes `k` times larger.
    fn estimate(&self, volume: f64, k: f64, used: &Bounds) -> f64 {
        let overall = k * self.overall;
        let bands: Vec<Band> = (self.small.iter())
            .map(|&(_, size, area)| Band {
                size: k * size,
                growth: GROWTH,
                area,
                inside: 0.0,
            })
            .collect();
        let plain = estimate_tets(volume, overall, &bands);
        let Some((mesh, size)) = &self.field else {
            return plain;
        };
        // How many more elements the full run's sizes ask for than the overall size alone.
        let (mut held, mut wanted) = (0.0, 0.0);
        for t in &mesh.tets {
            let mean = |i: usize| t.iter().map(|&n| mesh.nodes[n][i]).sum::<f64>() / 4.0;
            if (0..3).any(|i| mean(i) < used.low[i] || mean(i) > used.high[i]) {
                continue;
            }
            let v = tet_volume(&mesh.nodes, t).abs();
            let h = t.iter().map(|&n| size[n]).sum::<f64>() / 4.0;
            held += v;
            wanted += v * (overall / (k * h).min(overall)).powi(3);
        }
        if held > 0.0 {
            plain + estimate_tets(volume, overall, &[]) * (wanted / held - 1.0)
        } else {
            plain
        }
    }
}

/// The elements of the full run's mesh round the box, with `1 / FINER` of their size at the
/// nodes; `None` when no element is there.
fn full_run_sizes(full: &FeMesh, used: &Bounds) -> Option<(FeMesh, Vec<f64>)> {
    let mut index: HashMap<usize, usize> = HashMap::new();
    let mut mesh = FeMesh::default();
    let mut sums: Vec<(f64, f64)> = Vec::new();
    for t in &full.tets {
        let along = |k: usize| t.iter().map(move |&n| full.nodes[n][k]);
        let apart = |k: usize| {
            along(k).fold(f64::NEG_INFINITY, f64::max) < used.low[k]
                || along(k).fold(f64::INFINITY, f64::min) > used.high[k]
        };
        if (0..3).any(apart) {
            continue;
        }
        // Regular tetrahedron: volume = a³ / (6√2).
        let edge = (tet_volume(&full.nodes, t).abs() * 6.0 * 2f64.sqrt()).cbrt();
        let own = t.map(|n| {
            *index.entry(n).or_insert_with(|| {
                mesh.nodes.push(full.nodes[n]);
                sums.push((0.0, 0.0));
                mesh.nodes.len() - 1
            })
        });
        for n in own {
            sums[n] = (sums[n].0 + edge / GMSH_TET / FINER, sums[n].1 + 1.0);
        }
        mesh.tets.push(own);
    }
    let sizes = sums.iter().map(|(sum, n)| sum / n).collect();
    (!mesh.tets.is_empty()).then_some((mesh, sizes))
}

/// The automatic sizes of the piece, alone in the model (see the module notes).
fn automatic(
    s: &mut Session,
    whole: &Whole,
    piece: &Cut,
    full: Option<&FeMesh>,
    notes: &mut Vec<String>,
) -> Result<Sizes, MeshError> {
    let mut overall = auto_size(piece.diag);
    match thickness::min_wall_thickness(s, piece.volume, piece.diag) {
        Ok(Some(wall)) => overall = overall.min(wall / ELEMENTS_THROUGH_WALL),
        Ok(None) => {}
        Err(MeshError::Cancelled) => return Err(MeshError::Cancelled),
        Err(_) => notes.push(UNMEASURED_NOTE.to_owned()),
    }
    if let Some(size) = whole.size {
        overall = overall.min(size / FINER);
    }
    let overall = round2(overall);
    let mut small = Vec::new();
    for f in (piece.kept.values().flatten()).chain(piece.cut.iter().map(|c| &c.1)) {
        let width = if f.border > 0.0 {
            2.0 * f.area / f.border
        } else {
            f.area.sqrt()
        };
        let size = (width / ACROSS_FACE).max(FACE_FLOOR * overall);
        if size < overall {
            small.push((f.tag, size, f.area));
        }
    }
    Ok(Sizes {
        overall,
        small,
        field: full.and_then(|m| full_run_sizes(m, &piece.used)),
    })
}

fn mesh_piece(
    s: &mut Session,
    whole: &Whole,
    piece: Cut,
    area: &FineArea,
    limits: Limits,
    coarser: f64,
    control: &RunControl,
) -> Result<FineAreaMesh, MeshError> {
    let mut notes = Vec::new();
    let volume = s.occ_mass(3, piece.volume)?;
    let (size, min_size) = match area.size {
        Some(size) => (size, size / 10.0),
        None => {
            let sizes = automatic(s, whole, &piece, area.full_mesh, &mut notes)?;
            let mut k = 1.0;
            while sizes.estimate(volume, k, &piece.used) > limits.elements {
                k *= 1.02;
            }
            k *= coarser;
            if k > MUCH_COARSER {
                notes.push(LIMITED_NOTE.to_owned());
            }
            add_sizes(s, sizes, k)?
        }
    };
    let quadratic = area.element == ElementOrder::Quadratic;
    set_options(s, size, min_size, CURVATURE, quadratic)?;
    check_cancel(control)?;
    timing::time("mesh: Gmsh generate", || s.generate(3))?;
    check_cancel(control)?;
    set_progress(control, 0.8);

    let (tags, coords) = s.nodes()?;
    let xyz: HashMap<usize, Point> = tags.into_iter().zip(coords).collect();
    let mut surfaces: Vec<(FaceId, Vec<i32>)> = (piece.kept.iter())
        .map(|(id, list)| (*id, list.iter().map(|f| f.tag).collect()))
        .collect();
    let mut cut_faces = Vec::with_capacity(piece.cut.len());
    for (id, (side, f)) in (CUT_FACES_FROM..).map(FaceId).zip(&piece.cut) {
        surfaces.push((id, vec![f.tag]));
        cut_faces.push(CutFace {
            id,
            side: *side,
            area: f.area,
        });
    }
    let mut raw = read_elements(s, piece.volume, &surfaces, &piece.edges, quadratic, control)?;
    // An edge can be in several pieces.
    let mut lines: BTreeMap<PartEdgeId, Vec<usize>> = BTreeMap::new();
    for (id, nodes) in std::mem::take(&mut raw.lines) {
        lines.entry(id).or_default().extend(nodes);
    }
    raw.lines = lines.into_iter().collect();
    let mut mesh = raw.build(&xyz)?;
    mesh.edge_lines = raw.edge_lines(&mesh);
    mesh.notes = notes;
    Ok(FineAreaMesh {
        mesh,
        cut_faces,
        faces: piece.faces,
        low: piece.used.low,
        high: piece.used.high,
        volume,
        element_size: size,
    })
}

/// Gives Gmsh the automatic sizes, `k` times larger; returns the largest and smallest.
fn add_sizes(s: &mut Session, sizes: Sizes, k: f64) -> Result<(f64, f64), MeshError> {
    let overall = k * sizes.overall;
    let mut smallest = overall / 10.0;
    let mut fields = Vec::new();
    for (tag, size, _) in &sizes.small {
        // On the face and its border; the elements grow from there into the piece.
        let f = s.field_add("Constant")?;
        s.field_set_numbers(f, "SurfacesList", &[f64::from(*tag)])?;
        s.field_set_number(f, "VIn", k * size)?;
        s.field_set_number(f, "VOut", overall)?;
        fields.push(f64::from(f));
        smallest = smallest.min(k * size);
    }
    if let Some((mesh, node_size)) = sizes.field {
        let node_size: Vec<f64> = node_size.iter().map(|h| (k * h).min(overall)).collect();
        smallest = node_size.iter().copied().fold(smallest, f64::min);
        let field = SizeField {
            mesh: Arc::new(mesh),
            node_size,
            coarsest: 1.0,
        };
        fields.push(controls::add_size_field(s, &field)?);
    }
    controls::set_background(s, &fields)?;
    Ok((overall, smallest))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Solid, build_step, import_cad};
    use simplesim_core::{PartId, StepFile};

    fn block() -> Part {
        let bytes = build_step(&Solid::cuboid([0.0; 3], [40.0, 20.0, 10.0])).unwrap();
        let cad = import_cad("part.step", &bytes).unwrap();
        Part {
            body: None,
            placement: None,
            file_geometry: None,
            id: PartId(1),
            name: "Block".into(),
            step: StepFile::new("part.step", bytes),
            faces: Arc::new(cad.faces),
            edges: Arc::new(cad.edges),
            division: None,
            split_lines: Vec::new(),
        }
    }

    #[test]
    fn automatic_meshes_keep_to_the_limits() {
        if !crate::is_available() {
            let must = std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1");
            assert!(!must, "Gmsh is required but could not be loaded");
            return;
        }
        let part = block();
        let area = FineArea {
            low: [-1.0; 3],
            high: [20.0, 21.0, 11.0],
            size: None,
            element: ElementOrder::Quadratic,
            full_mesh: None,
        };
        let mesh = |elements, nodes, area: &FineArea| {
            let limits = Limits { elements, nodes };
            mesh_limited(&part, area, limits, &RunControl::new()).unwrap()
        };
        let limited = |out: &FineAreaMesh| out.mesh.notes.iter().any(|n| n == LIMITED_NOTE);
        let free = mesh(MAX_ESTIMATE, 300_000, &area);
        assert!(!limited(&free));
        // Held back by the estimate, which is not too low.
        let few = mesh(3000.0, 300_000, &area);
        assert!(few.mesh.tets.len() <= 3000 && limited(&few));
        assert!(few.element_size > free.element_size);
        // Held back by the nodes it really has.
        let nodes = free.mesh.nodes.len() / 3;
        let again = mesh(MAX_ESTIMATE, nodes, &area);
        assert!(again.mesh.nodes.len() <= nodes && limited(&again));
        // A typed size is never changed.
        let typed = FineArea {
            size: Some(3.0),
            ..area
        };
        let out = mesh(10.0, 10, &typed);
        assert_eq!(out.element_size, 3.0);
        assert!(out.mesh.notes.is_empty());
    }
}
