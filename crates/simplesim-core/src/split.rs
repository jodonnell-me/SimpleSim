//! Split lines and split points (file format version 9, issue #326): a face of a part, or
//! an edge of a 2D shape, divided into pieces that loads, fixtures, mesh controls and
//! groups can use. The shape itself does not change.
//!
//! # Names used here
//! * A **whole** face or edge is one of the CAD file (or of the 2D shape as it is cut).
//!   Its id never changes.
//! * A **piece** is a part of a whole face or edge that a split divides. Pieces have ids
//!   of their own, never used for a whole face or edge.
//!
//! A split always names whole faces and edges, so the order in which splits were made
//! does not matter: the pieces of a face are what is left between the lines of all its
//! splits. A split named on a piece is taken as a split of its whole face.
//!
//! # What is stored
//! While a part has split lines, [`Part::faces`] and [`Part::edges`] are the divided lists
//! (whole faces that no split divides, plus the pieces) and [`Part::division`] keeps the
//! whole ones and which piece belongs to which. [`Section`] does the same with
//! [`Section::edges`] and [`Section::division`]. A part or section without splits stores
//! nothing extra.
//!
//! The core never calls the CAD library. The caller works the pieces out
//! (`simplesim_mesh::split`) and sends them with the command as a [`DividedPart`] or
//! [`DividedSection`], which is checked here.
//!
//! # What happens to loads, fixtures, mesh controls and groups
//! Every command that changes the splits comes with the **overlaps**: which old face
//! shares area with which new one. An item keeps exactly the area it had:
//! * its new faces are those that lie wholly inside the area it had;
//! * when these do not cover that area exactly (it was on only some of the pieces, and
//!   the pieces changed), the item keeps **no** faces and is reported as "needs faces"
//!   (`Project::warnings`), so a run stops until faces are picked. Nothing is moved,
//!   made smaller or deleted silently.
//!
//! So an item on a face stays on all its pieces when the face is split, and goes back to
//! the face when the split is deleted. Items on edges follow the same rule by length.
//!
//! One-face picks that only give a direction or an axis (a spin axis, a material
//! direction, a coordinate system) and the flat face of a 2D shape may name a whole face
//! or a piece; the geometry they give is the same. When a piece they name is gone, they
//! name its whole face; an edge made by a split that is gone leaves the axis as a typed
//! line or three typed points, as when a CAD file is replaced.

use crate::command::{CommandError, Effects};
use crate::coords::CsDefinition;
use crate::geom::Vec3;
use crate::ids::{EdgeId, FaceId, PartEdgeId, PartId, SectionId, SplitId, StudyId};
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Largest difference allowed between a whole face's area (or edge's length) and the sum
/// of its pieces, relative to the whole, in what the caller sends. The mesher checks its
/// pieces more strictly; this catches pieces that belong to something else.
pub const SUM_TOLERANCE: f64 = 1e-3;

/// A named split line on a part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitLine {
    /// Id.
    pub id: SplitId,
    /// Name.
    pub name: String,
    /// How the faces are divided.
    pub kind: SplitLineKind,
}

/// How a split line divides faces. All lengths in mm. Faces and edges are whole ones (see
/// the module documentation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SplitLineKind {
    /// Flat or round faces cut by a plane.
    Plane {
        /// The faces to divide (one or more; the plane must divide each of them).
        faces: Vec<FaceId>,
        /// The plane.
        plane: SplitPlane,
    },
    /// A circle on a flat face. It may run over the border of the face: the part of the
    /// circle that is on the face counts.
    Circle {
        /// The flat face.
        face: FaceId,
        /// Centre (mm). A centre that is off the face's plane is moved onto it square to
        /// the face.
        centre: Vec3,
        /// Diameter (mm).
        diameter: f64,
    },
    /// A straight line through two points on a flat face. It runs on, both ways, to the
    /// edges of the face.
    Line {
        /// The flat face.
        face: FaceId,
        /// First point (mm; moved onto the face's plane square to the face).
        from: Vec3,
        /// Second point (mm; moved in the same way).
        to: Vec3,
    },
    /// A line at a distance from an edge of a flat face, on the side of the face. A
    /// straight edge gives a parallel line that runs on to the edges of the face; a round
    /// edge (arc or circle) gives a full circle about the same centre.
    Offset {
        /// The flat face.
        face: FaceId,
        /// A straight or round edge of that face.
        edge: PartEdgeId,
        /// Distance from the edge into the face (mm, above zero).
        distance: f64,
    },
}

/// The plane of [`SplitLineKind::Plane`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SplitPlane {
    /// Square to a global axis.
    Axis {
        /// The axis the plane is square to.
        axis: PartAxis,
        /// Where it cuts that axis (mm).
        position: f64,
    },
    /// Parallel to a flat face of the part.
    Parallel {
        /// The flat face.
        to: FaceId,
        /// Distance from that face (mm), positive into the part.
        distance: f64,
    },
}

impl SplitLineKind {
    /// The faces it divides.
    pub fn faces(&self) -> Vec<FaceId> {
        match self {
            Self::Plane { faces, .. } => faces.clone(),
            Self::Circle { face, .. } | Self::Line { face, .. } | Self::Offset { face, .. } => {
                vec![*face]
            }
        }
    }

    /// The same split with every piece it names replaced by its whole face or edge.
    pub fn on_whole_faces(&self, part: &Part) -> Self {
        let whole = |f: FaceId| part.whole_face_of(f).unwrap_or(f);
        let mut out = self.clone();
        match &mut out {
            Self::Plane { faces, plane } => {
                let mut list: Vec<FaceId> = Vec::new();
                for f in faces.iter().map(|f| whole(*f)) {
                    if !list.contains(&f) {
                        list.push(f);
                    }
                }
                *faces = list;
                if let SplitPlane::Parallel { to, .. } = plane {
                    *to = whole(*to);
                }
            }
            Self::Circle { face, .. } | Self::Line { face, .. } => *face = whole(*face),
            Self::Offset { face, edge, .. } => {
                *face = whole(*face);
                *edge = part.whole_edge_of(*edge).unwrap_or(*edge);
            }
        }
        out
    }

    /// What is wrong with the split's values on `part`, in plain English (without the
    /// split's name), or `None`. Whether the line really divides the faces needs the CAD
    /// library (`simplesim_mesh::split`).
    pub fn problem(&self, part: &Part) -> Option<String> {
        let whole = part.whole_faces();
        let find = |id: FaceId| whole.iter().find(|f| f.id == id);
        let gone = |id: FaceId| format!("face {} is not on part '{}'", id.0, part.name);
        let flat = |id: FaceId| match find(id) {
            None => Some(gone(id)),
            Some(f) if f.kind == FaceKind::Plane && f.normal.is_some() => None,
            Some(_) => Some(format!("face {} is not flat; pick a flat face", id.0)),
        };
        let finite = |v: Vec3| v.to_array().iter().all(|c| c.is_finite());
        match self {
            Self::Plane { faces, plane } => {
                if faces.is_empty() {
                    return Some("pick at least one face to split".into());
                }
                if let Some(f) = faces.iter().find(|f| find(**f).is_none()) {
                    return Some(gone(*f));
                }
                match plane {
                    SplitPlane::Axis { position, .. } => (!position.is_finite())
                        .then(|| "the position of the plane must be a number".into()),
                    SplitPlane::Parallel { to, distance } => flat(*to).or_else(|| {
                        (!distance.is_finite())
                            .then(|| "the distance of the plane must be a number".into())
                    }),
                }
            }
            Self::Circle {
                face,
                centre,
                diameter,
            } => flat(*face).or_else(|| {
                if !finite(*centre) {
                    Some("the centre of the circle must be numbers".into())
                } else if !(*diameter > 0.0 && diameter.is_finite()) {
                    Some("the diameter of the circle must be above zero".into())
                } else {
                    None
                }
            }),
            Self::Line { face, from, to } => flat(*face).or_else(|| {
                if !finite(*from) || !finite(*to) {
                    Some("the two points of the line must be numbers".into())
                } else if to.minus(*from).length() <= 0.0 {
                    Some("the two points of the line must be different".into())
                } else {
                    None
                }
            }),
            Self::Offset {
                face,
                edge,
                distance,
            } => flat(*face).or_else(|| {
                let found = part.whole_edges().iter().find(|e| e.id == *edge);
                match found {
                    None => Some(format!("edge {} is not on part '{}'", edge.0, part.name)),
                    Some(e) if e.kind == EdgeKind::Other => {
                        Some("the edge must be straight or round (an arc or a circle)".into())
                    }
                    Some(_) if !(*distance > 0.0 && distance.is_finite()) => {
                        Some("the distance from the edge must be above zero".into())
                    }
                    Some(_) => None,
                }
            }),
        }
    }
}

/// Which end of an edge a distance or a percentage is measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeEnd {
    /// The edge's start ([`SectionEdge::start`]).
    #[default]
    Start,
    /// The edge's end ([`SectionEdge::end`]).
    End,
}

/// Where a split point is on its edge, along the edge.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SplitAt {
    /// At a distance (mm).
    Distance {
        /// The distance along the edge (mm), above zero and below its length.
        distance: f64,
    },
    /// At a part of the edge's length.
    Percent {
        /// The percentage of the length, above 0 and below 100.
        percent: f64,
    },
}

/// Where a split point divides an edge of a 2D shape.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SplitPointPlace {
    /// The edge (a whole one, see the module documentation).
    pub edge: EdgeId,
    /// The end it is measured from. A closed edge (a full circle) starts and ends at one
    /// point: from its start one way round, from its end the other way.
    #[serde(default)]
    pub from: EdgeEnd,
    /// How far along.
    pub at: SplitAt,
}

/// A named split point on an edge of a 2D section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitPoint {
    /// Id.
    pub id: SplitId,
    /// Name.
    pub name: String,
    /// Where it is.
    pub place: SplitPointPlace,
}

impl SplitPointPlace {
    /// The same place with a piece replaced by its whole edge. The distance is then
    /// measured on the whole edge.
    pub fn on_whole_edge(&self, section: &Section) -> Self {
        Self {
            edge: section.whole_edge_of(self.edge).unwrap_or(self.edge),
            ..*self
        }
    }

    /// The place as a fraction (0 to 1) of an edge of `length` mm, from its start.
    pub fn fraction(&self, length: f64) -> f64 {
        let f = match self.at {
            SplitAt::Distance { distance } => distance / length,
            SplitAt::Percent { percent } => percent / 100.0,
        };
        match self.from {
            EdgeEnd::Start => f,
            EdgeEnd::End => 1.0 - f,
        }
    }

    /// What is wrong with the place on `section`, in plain English (without the split's
    /// name), or `None`.
    pub fn problem(&self, section: &Section) -> Option<String> {
        let edges = section.whole_edges();
        let Some(e) = edges.iter().find(|e| e.id == self.edge) else {
            return Some(format!(
                "edge {} is not on section '{}'",
                self.edge.0, section.name
            ));
        };
        match self.at {
            SplitAt::Distance { distance } => {
                if !(distance > 0.0 && distance.is_finite()) {
                    Some("the distance along the edge must be above zero".into())
                } else if distance >= e.length {
                    Some("the distance must be less than the length of the edge".into())
                } else {
                    None
                }
            }
            SplitAt::Percent { percent } => (!(percent > 0.0 && percent < 100.0))
                .then(|| "the percentage must be above 0 and below 100".into()),
        }
    }
}

/// One piece of a divided face.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FacePiece {
    /// Id of the piece, in [`Part::faces`].
    pub id: FaceId,
    /// Length of the piece's border (mm). With the area and centre it tells pieces apart
    /// when the CAD file is read again (a disc and the ring round it can have the same
    /// area and centre).
    pub border: f64,
}

/// The pieces of one divided face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FacePieces {
    /// The whole face.
    pub face: FaceId,
    /// Its pieces (two or more).
    pub pieces: Vec<FacePiece>,
}

/// The pieces of one CAD edge that split lines cut.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgePieces {
    /// The whole edge.
    pub edge: PartEdgeId,
    /// Its pieces (two or more).
    pub pieces: Vec<PartEdgeId>,
}

/// How a part with split lines is divided (see the module documentation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartDivision {
    /// The faces of the CAD file, whole.
    pub faces: Vec<Face>,
    /// The CAD edges of the file, whole.
    pub edges: Vec<PartEdge>,
    /// The divided faces.
    pub face_pieces: Vec<FacePieces>,
    /// The divided CAD edges.
    pub edge_pieces: Vec<EdgePieces>,
}

/// The pieces of one divided edge of a 2D shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionEdgePieces {
    /// The whole edge.
    pub edge: EdgeId,
    /// Its pieces, from its start to its end (two or more).
    pub pieces: Vec<EdgeId>,
}

/// How a 2D shape with split points is divided (see the module documentation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionDivision {
    /// The edges of the shape, whole.
    pub edges: Vec<SectionEdge>,
    /// The divided edges.
    pub edge_pieces: Vec<SectionEdgePieces>,
}

/// A part with its split lines applied, worked out by the caller
/// (`simplesim_mesh::split`) and sent with a command that changes the split lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DividedPart {
    /// Every face now: whole faces that are not divided (unchanged) and the pieces.
    pub faces: Vec<Face>,
    /// Every CAD edge now: whole edges that are not cut (unchanged), pieces of the cut
    /// ones, and the new edges along the split lines.
    pub edges: Vec<PartEdge>,
    /// The whole CAD edges. Used only when the part does not know its edges yet (a part
    /// from an old file); must otherwise be empty or the part's own.
    #[serde(default)]
    pub whole_edges: Vec<PartEdge>,
    /// The divided faces.
    pub face_pieces: Vec<FacePieces>,
    /// The cut CAD edges.
    pub edge_pieces: Vec<EdgePieces>,
    /// (old face, new face) pairs that share area, for every face of the part that
    /// changes. A face in both lists that is not named here stays the same face.
    pub face_overlaps: Vec<(FaceId, FaceId)>,
    /// (old edge, new edge) pairs that share length, likewise. An old edge along a split
    /// line that is gone is in no pair.
    pub edge_overlaps: Vec<(PartEdgeId, PartEdgeId)>,
}

impl DividedPart {
    /// Where the picked faces `faces` of `old` go when it is divided like this, by the
    /// rule loads and fixtures follow: the faces that lie wholly inside the area picked.
    /// `None` when no faces cover exactly that area.
    pub fn follow_faces(&self, old: &Part, faces: &[FaceId]) -> Option<Vec<FaceId>> {
        let ids = |f: &[Face]| f.iter().map(|f| f.id.0).collect::<Vec<_>>();
        let pairs: Vec<_> = self.face_overlaps.iter().map(|(a, b)| (a.0, b.0)).collect();
        let overlaps = Overlaps::new(&ids(&old.faces), &ids(&self.faces), &pairs);
        let known = ids(&old.faces).into_iter().collect();
        let picked: Vec<u32> = faces.iter().map(|f| f.0).collect();
        Some(
            overlaps
                .map(&picked, &known)?
                .into_iter()
                .map(FaceId)
                .collect(),
        )
    }

    /// [`DividedPart::follow_faces`] for picked CAD edges.
    pub fn follow_edges(&self, old: &Part, edges: &[PartEdgeId]) -> Option<Vec<PartEdgeId>> {
        let ids = |e: &[PartEdge]| e.iter().map(|e| e.id.0).collect::<Vec<_>>();
        let pairs: Vec<_> = self.edge_overlaps.iter().map(|(a, b)| (a.0, b.0)).collect();
        let overlaps = Overlaps::new(&ids(&old.edges), &ids(&self.edges), &pairs);
        let known = ids(&old.edges).into_iter().collect();
        let picked: Vec<u32> = edges.iter().map(|e| e.0).collect();
        Some(
            overlaps
                .map(&picked, &known)?
                .into_iter()
                .map(PartEdgeId)
                .collect(),
        )
    }
}

impl DividedSection {
    /// [`DividedPart::follow_faces`] for picked edges of a 2D shape.
    pub fn follow_edges(&self, old: &Section, edges: &[EdgeId]) -> Option<Vec<EdgeId>> {
        let ids = |e: &[SectionEdge]| e.iter().map(|e| e.id.0).collect::<Vec<_>>();
        let pairs: Vec<_> = self.edge_overlaps.iter().map(|(a, b)| (a.0, b.0)).collect();
        let overlaps = Overlaps::new(&ids(&old.edges), &ids(&self.edges), &pairs);
        let known = ids(&old.edges).into_iter().collect();
        let picked: Vec<u32> = edges.iter().map(|e| e.0).collect();
        Some(
            overlaps
                .map(&picked, &known)?
                .into_iter()
                .map(EdgeId)
                .collect(),
        )
    }
}

/// A 2D shape with its split points applied (see [`DividedPart`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DividedSection {
    /// Every edge now: whole edges that are not divided (unchanged) and the pieces.
    pub edges: Vec<SectionEdge>,
    /// The divided edges.
    pub edge_pieces: Vec<SectionEdgePieces>,
    /// (old edge, new edge) pairs that share length, for every edge that changes.
    pub edge_overlaps: Vec<(EdgeId, EdgeId)>,
}

impl Part {
    /// The faces of the CAD file, whole: [`Part::faces`] when nothing is split.
    pub fn whole_faces(&self) -> &[Face] {
        self.division.as_ref().map_or(&self.faces, |d| &d.faces)
    }

    /// The CAD edges of the file, whole: [`Part::edges`] when nothing is split.
    pub fn whole_edges(&self) -> &[PartEdge] {
        self.division.as_ref().map_or(&self.edges, |d| &d.edges)
    }

    /// Finds a face by id: a face as it is now, or a whole face that is divided. Use it
    /// for picks that only need the face's plane or axis; the faces a load can act on are
    /// [`Part::faces`].
    pub fn find_face(&self, id: FaceId) -> Option<&Face> {
        let whole = self.division.iter().flat_map(|d| &d.faces);
        self.faces.iter().chain(whole).find(|f| f.id == id)
    }

    /// Finds a CAD edge by id: an edge as it is now, or a whole edge that is cut.
    pub fn find_edge(&self, id: PartEdgeId) -> Option<&PartEdge> {
        let whole = self.division.iter().flat_map(|d| &d.edges);
        self.edges.iter().chain(whole).find(|e| e.id == id)
    }

    /// The whole face a face id belongs to: the face itself when it is a whole one, the
    /// divided face when it is a piece. `None` when the part has no such face.
    pub fn whole_face_of(&self, id: FaceId) -> Option<FaceId> {
        if self.whole_faces().iter().any(|f| f.id == id) {
            return Some(id);
        }
        self.division
            .iter()
            .flat_map(|d| &d.face_pieces)
            .find(|p| p.pieces.iter().any(|x| x.id == id))
            .map(|p| p.face)
    }

    /// The whole CAD edge an edge id belongs to. `None` when the part has no such edge,
    /// or the edge was made by a split line.
    pub fn whole_edge_of(&self, id: PartEdgeId) -> Option<PartEdgeId> {
        if self.whole_edges().iter().any(|e| e.id == id) {
            return Some(id);
        }
        self.division
            .iter()
            .flat_map(|d| &d.edge_pieces)
            .find(|p| p.pieces.contains(&id))
            .map(|p| p.edge)
    }

    /// The pieces of a divided face, or `None` when the face is not divided.
    pub fn pieces_of(&self, whole: FaceId) -> Option<Vec<FaceId>> {
        self.division
            .iter()
            .flat_map(|d| &d.face_pieces)
            .find(|p| p.face == whole)
            .map(|p| p.pieces.iter().map(|x| x.id).collect())
    }

    /// The pieces of a cut CAD edge, or `None` when the edge is not cut.
    pub fn edge_pieces_of(&self, whole: PartEdgeId) -> Option<Vec<PartEdgeId>> {
        self.division
            .iter()
            .flat_map(|d| &d.edge_pieces)
            .find(|p| p.edge == whole)
            .map(|p| p.pieces.clone())
    }

    /// A copy of the part without its split lines: the part as it is in the CAD file.
    pub fn without_splits(&self) -> Part {
        let mut p = self.clone();
        p.split_lines.clear();
        if let Some(d) = p.division.take() {
            p.faces = Arc::new(d.faces.clone());
            p.edges = Arc::new(d.edges.clone());
        }
        p
    }

    /// Finds a split line by id.
    pub fn split_line(&self, id: SplitId) -> Option<&SplitLine> {
        self.split_lines.iter().find(|s| s.id == id)
    }
}

impl Section {
    /// The edges of the 2D shape, whole: [`Section::edges`] when nothing is split.
    pub fn whole_edges(&self) -> &[SectionEdge] {
        self.division.as_ref().map_or(&self.edges, |d| &d.edges)
    }

    /// The whole edge an edge id belongs to (see [`Part::whole_face_of`]).
    pub fn whole_edge_of(&self, id: EdgeId) -> Option<EdgeId> {
        if self.whole_edges().iter().any(|e| e.id == id) {
            return Some(id);
        }
        self.division
            .iter()
            .flat_map(|d| &d.edge_pieces)
            .find(|p| p.pieces.contains(&id))
            .map(|p| p.edge)
    }

    /// The pieces of a divided edge, from its start to its end, or `None` when the edge
    /// is not divided.
    pub fn pieces_of(&self, whole: EdgeId) -> Option<Vec<EdgeId>> {
        self.division
            .iter()
            .flat_map(|d| &d.edge_pieces)
            .find(|p| p.edge == whole)
            .map(|p| p.pieces.clone())
    }

    /// A copy of the section without its split points.
    pub fn without_splits(&self) -> Section {
        let mut s = self.clone();
        s.split_points.clear();
        if let Some(d) = s.division.take() {
            s.edges = Arc::new(d.edges.clone());
        }
        s
    }

    /// Finds a split point by id.
    pub fn split_point(&self, id: SplitId) -> Option<&SplitPoint> {
        self.split_points.iter().find(|s| s.id == id)
    }
}

impl Project {
    /// The part and the split line with this id.
    pub fn split_line(&self, id: SplitId) -> Option<(&Part, &SplitLine)> {
        self.parts
            .iter()
            .find_map(|p| p.split_line(id).map(|s| (p, s)))
    }

    /// The section and the split point with this id.
    pub fn split_point(&self, id: SplitId) -> Option<(&Section, &SplitPoint)> {
        self.sections
            .iter()
            .find_map(|s| s.split_point(id).map(|x| (s, x)))
    }

    /// Every split line and split point as (id, name).
    pub(crate) fn split_names(&self) -> Vec<(SplitId, &str)> {
        let lines = self.parts.iter().flat_map(|p| &p.split_lines);
        let points = self.sections.iter().flat_map(|s| &s.split_points);
        lines
            .map(|s| (s.id, s.name.as_str()))
            .chain(points.map(|s| (s.id, s.name.as_str())))
            .collect()
    }

    /// The name of a split line or split point, for editing.
    pub(crate) fn split_name_mut(&mut self, id: u64) -> Option<&mut String> {
        let lines = self.parts.iter_mut().flat_map(|p| &mut p.split_lines);
        let points = self.sections.iter_mut().flat_map(|s| &mut s.split_points);
        lines
            .map(|s| (s.id, &mut s.name))
            .chain(points.map(|s| (s.id, &mut s.name)))
            .find(|(i, _)| i.0 == id)
            .map(|(_, n)| n)
    }
}

// ---------------------------------------------------------------------------------
// Which new faces (or edges) cover the area an item had.

/// The overlaps between the old and the new pieces of a part or section.
struct Overlaps {
    /// Old id → new ids that share area or length with it.
    to_new: BTreeMap<u32, BTreeSet<u32>>,
    /// New id → old ids.
    to_old: BTreeMap<u32, BTreeSet<u32>>,
}

impl Overlaps {
    /// `pairs` are the overlaps the caller sent; an id in both lists that no pair names
    /// is the same face or edge as before.
    fn new(old: &[u32], new: &[u32], pairs: &[(u32, u32)]) -> Self {
        let mut to_new: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        let mut to_old: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        let mut add = |o: u32, n: u32| {
            to_new.entry(o).or_default().insert(n);
            to_old.entry(n).or_default().insert(o);
        };
        for (o, n) in pairs {
            add(*o, *n);
        }
        let news: BTreeSet<u32> = new.iter().copied().collect();
        for o in old {
            if news.contains(o) && !pairs.iter().any(|(a, b)| a == o || b == o) {
                add(*o, *o);
            }
        }
        Self { to_new, to_old }
    }

    /// The new list of an item that was on `items`, or `None` when no list covers
    /// exactly what it had. An id that is not on the part is kept as it is (it is
    /// reported elsewhere).
    fn map(&self, items: &[u32], known: &BTreeSet<u32>) -> Option<Vec<u32>> {
        let had: BTreeSet<u32> = items.iter().copied().collect();
        let mut out: Vec<u32> = Vec::new();
        for i in items {
            if !known.contains(i) {
                if !out.contains(i) {
                    out.push(*i);
                }
                continue;
            }
            // Every new piece in the item's area must lie wholly in it.
            for n in self.to_new.get(i)? {
                if !self.to_old.get(n)?.is_subset(&had) {
                    return None;
                }
                if !out.contains(n) {
                    out.push(*n);
                }
            }
        }
        Some(out)
    }
}

/// Follows a list of ids; empties it (and says so) when it cannot be followed exactly.
fn follow<T: Copy>(
    list: &mut Vec<T>,
    who: impl FnOnce() -> String,
    lost: &mut Vec<String>,
    overlaps: &Overlaps,
    known: &BTreeSet<u32>,
    get: impl Fn(T) -> u32,
    make: impl Fn(u32) -> T,
) {
    let ids: Vec<u32> = list.iter().map(|x| get(*x)).collect();
    match overlaps.map(&ids, known) {
        Some(new) => *list = new.into_iter().map(make).collect(),
        None => {
            lost.push(who());
            list.clear();
        }
    }
}

/// What a change of the splits does to the items that use the divided faces or edges.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SplitChange {
    /// Plain-English lines, one for each item that keeps no faces or edges because it was
    /// on only some of the pieces, and for each axis or coordinate system that is kept as
    /// typed values. Empty when every item keeps exactly what it had.
    pub lines: Vec<String>,
}

fn needs(who: &str, what: &str) -> String {
    format!(
        "{who} was on only some of the pieces that change. It is kept and marked \"needs \
         {what}\": pick its {what} again or delete it."
    )
}

/// Who owns a target.
pub(crate) struct Owner {
    /// "Fixture 'Base'". Names need not differ, so never tell owners apart by it.
    pub who: String,
    /// Nothing of the user is in it: an automatic joint that was never changed. A search
    /// finds it again.
    pub untouched: bool,
}

/// Every target in the project with who owns it ("Fixture 'Base'"), for editing.
pub(crate) fn targets_mut(p: &mut Project) -> Vec<(String, &mut Target)> {
    (owned_targets_mut(p).into_iter())
        .map(|(owner, t)| (owner.who, t))
        .collect()
}

/// As [`targets_mut`], with what kind of owner it is.
pub(crate) fn owned_targets_mut(p: &mut Project) -> Vec<(Owner, &mut Target)> {
    let user = |who: String| Owner {
        who,
        untouched: false,
    };
    let mut out: Vec<(Owner, &mut Target)> = Vec::new();
    for c in &mut p.fixture_cells {
        for f in &mut c.fixtures {
            out.push((user(format!("Fixture '{}'", f.name)), &mut f.target));
        }
    }
    for c in &mut p.load_cells {
        for l in &mut c.loads {
            out.push((user(format!("Load '{}'", l.name)), &mut l.target));
        }
    }
    for c in &mut p.mesh_cells {
        for m in &mut c.settings.controls {
            if let MeshRegion::Target { target } = &mut m.region {
                out.push((user(format!("A mesh control in '{}'", c.name)), target));
            }
        }
    }
    for a in p.studies.iter_mut().map(|s| &mut s.assembly) {
        for j in &mut a.joints {
            for t in [&mut j.a, &mut j.b] {
                let owner = Owner {
                    who: format!("Joint '{}'", j.name),
                    untouched: !j.by_hand && !j.edited,
                };
                out.push((owner, t));
            }
        }
        for c in &mut a.connectors {
            let who = format!("Connector '{}'", c.name);
            let targets = c.kind.targets_mut().into_iter();
            out.extend(targets.map(|t| (user(who.clone()), t)));
        }
    }
    out
}

fn rejected(msg: impl Into<String>) -> CommandError {
    CommandError::Rejected(msg.into())
}

fn part_missing(id: PartId) -> CommandError {
    CommandError::NotFound {
        kind: "part",
        id: id.0,
    }
}

fn section_missing(id: SectionId) -> CommandError {
    CommandError::NotFound {
        kind: "section",
        id: id.0,
    }
}

// ---------------------------------------------------------------------------------
// Checking what the caller sent.

fn no_match(why: &str) -> String {
    format!("the pieces do not match the part ({why}); work them out again")
}

fn sums_agree(whole: f64, pieces: f64) -> bool {
    (whole - pieces).abs() <= SUM_TOLERANCE * whole.abs()
}

/// Checks that `faces` / `edges` are the whole ones of `division` with exactly the
/// divided ones replaced by their pieces.
fn division_problem(d: &PartDivision, faces: &[Face], edges: &[PartEdge]) -> Option<String> {
    let whole: BTreeSet<FaceId> = d.faces.iter().map(|f| f.id).collect();
    let now: BTreeMap<FaceId, &Face> = faces.iter().map(|f| (f.id, f)).collect();
    if now.len() != faces.len() {
        return Some(no_match("a face number is used twice"));
    }
    let mut seen: BTreeSet<FaceId> = BTreeSet::new();
    let mut divided: BTreeSet<FaceId> = BTreeSet::new();
    for fp in &d.face_pieces {
        let Some(w) = d.faces.iter().find(|f| f.id == fp.face) else {
            return Some(no_match("a divided face is not on the part"));
        };
        if fp.pieces.len() < 2 || !divided.insert(fp.face) {
            return Some(no_match("a divided face needs two or more pieces"));
        }
        let mut area = 0.0;
        for x in &fp.pieces {
            let Some(f) = now.get(&x.id) else {
                return Some(no_match("a piece is missing"));
            };
            if whole.contains(&x.id) || !seen.insert(x.id) {
                return Some(no_match("a piece uses the number of another face"));
            }
            area += f.area;
        }
        if !sums_agree(w.area, area) {
            return Some(no_match("the areas of the pieces do not add up"));
        }
    }
    let kept = d.faces.iter().filter(|f| !divided.contains(&f.id));
    if faces.len() != seen.len() + d.faces.len() - divided.len()
        || kept.into_iter().any(|f| now.get(&f.id) != Some(&f))
    {
        return Some(no_match("a face that is not split has changed"));
    }

    let whole: BTreeSet<PartEdgeId> = d.edges.iter().map(|e| e.id).collect();
    let now: BTreeMap<PartEdgeId, &PartEdge> = edges.iter().map(|e| (e.id, e)).collect();
    if now.len() != edges.len() {
        return Some(no_match("an edge number is used twice"));
    }
    let mut seen: BTreeSet<PartEdgeId> = BTreeSet::new();
    let mut divided: BTreeSet<PartEdgeId> = BTreeSet::new();
    for ep in &d.edge_pieces {
        let Some(w) = d.edges.iter().find(|e| e.id == ep.edge) else {
            return Some(no_match("a cut edge is not on the part"));
        };
        if ep.pieces.len() < 2 || !divided.insert(ep.edge) {
            return Some(no_match("a cut edge needs two or more pieces"));
        }
        let mut length = 0.0;
        for x in &ep.pieces {
            let Some(e) = now.get(x) else {
                return Some(no_match("a piece of an edge is missing"));
            };
            if whole.contains(x) || !seen.insert(*x) {
                return Some(no_match("a piece uses the number of another edge"));
            }
            length += e.length;
        }
        if !sums_agree(w.length, length) {
            return Some(no_match("the lengths of the edge pieces do not add up"));
        }
    }
    let wrong = d.edges.iter().any(|e| match divided.contains(&e.id) {
        true => now.contains_key(&e.id),
        false => now.get(&e.id) != Some(&e),
    });
    wrong.then(|| no_match("an edge that is not cut has changed"))
}

/// Checks that `edges` are the whole edges of `d` with the divided ones replaced by
/// their pieces.
fn section_division_problem(d: &SectionDivision, edges: &[SectionEdge]) -> Option<String> {
    let bad = |why: &str| {
        Some(format!(
            "the pieces do not match the 2D shape ({why}); work them out again"
        ))
    };
    let whole: BTreeSet<EdgeId> = d.edges.iter().map(|e| e.id).collect();
    let now: BTreeMap<EdgeId, &SectionEdge> = edges.iter().map(|e| (e.id, e)).collect();
    if now.len() != edges.len() {
        return bad("an edge number is used twice");
    }
    let mut seen: BTreeSet<EdgeId> = BTreeSet::new();
    let mut divided: BTreeSet<EdgeId> = BTreeSet::new();
    for ep in &d.edge_pieces {
        let Some(w) = d.edges.iter().find(|e| e.id == ep.edge) else {
            return bad("a divided edge is not on the shape");
        };
        if ep.pieces.len() < 2 || !divided.insert(ep.edge) {
            return bad("a divided edge needs two or more pieces");
        }
        let mut length = 0.0;
        for x in &ep.pieces {
            let Some(e) = now.get(x) else {
                return bad("a piece is missing");
            };
            if whole.contains(x) || !seen.insert(*x) {
                return bad("a piece uses the number of another edge");
            }
            length += e.length;
        }
        if !sums_agree(w.length, length) {
            return bad("the lengths of the pieces do not add up");
        }
    }
    let kept = d.edges.iter().filter(|e| !divided.contains(&e.id));
    if edges.len() != seen.len() + d.edges.len() - divided.len()
        || kept.into_iter().any(|e| now.get(&e.id) != Some(&e))
    {
        return bad("an edge that is not split has changed");
    }
    None
}

/// Checks the splits of the whole project (called by `Project::validate`).
pub(crate) fn check_splits(p: &Project, out: &mut Vec<String>) {
    for part in &p.parts {
        let Some(d) = &part.division else {
            if !part.split_lines.is_empty() {
                out.push(format!(
                    "Part '{}' has split lines, but the pieces of its faces are missing.",
                    part.name
                ));
            }
            continue;
        };
        if part.split_lines.is_empty() {
            out.push(format!(
                "Part '{}' has pieces of faces, but no split line.",
                part.name
            ));
        }
        if let Some(why) = division_problem(d, &part.faces, &part.edges) {
            out.push(format!("Part '{}': {why}.", part.name));
        }
        let divided: BTreeSet<FaceId> = d.face_pieces.iter().map(|f| f.face).collect();
        let mut named: BTreeSet<FaceId> = BTreeSet::new();
        for s in &part.split_lines {
            if let Some(why) = s.kind.problem(part) {
                out.push(format!("Split line '{}': {why}.", s.name));
                continue;
            }
            for f in s.kind.faces() {
                named.insert(f);
                if !divided.contains(&f) {
                    out.push(format!(
                        "Split line '{}' does not divide face {}.",
                        s.name, f.0
                    ));
                }
            }
        }
        if let Some(f) = divided.iter().find(|f| !named.contains(f)) {
            out.push(format!(
                "Part '{}': face {} is divided, but no split line is on it.",
                part.name, f.0
            ));
        }
    }
    for sec in &p.sections {
        let Some(d) = &sec.division else {
            if !sec.split_points.is_empty() {
                out.push(format!(
                    "Section '{}' has split points, but the pieces of its edges are missing.",
                    sec.name
                ));
            }
            continue;
        };
        if sec.split_points.is_empty() {
            out.push(format!(
                "Section '{}' has pieces of edges, but no split point.",
                sec.name
            ));
        }
        if let Some(why) = section_division_problem(d, &sec.edges) {
            out.push(format!("Section '{}': {why}.", sec.name));
        }
        for s in &sec.split_points {
            if let Some(why) = s.place.problem(sec) {
                out.push(format!("Split point '{}': {why}.", s.name));
            }
        }
        for whole in d.edges.iter().map(|e| e.id) {
            let points = sec.split_points.iter().filter(|s| s.place.edge == whole);
            let points = points.count();
            let pieces = sec.pieces_of(whole).map_or(1, |v| v.len());
            // One point cuts a closed edge (a full circle) in two pieces as well: the
            // edge already has a corner where it starts and ends.
            if pieces != points + 1 {
                out.push(format!(
                    "Section '{}': edge {} has {pieces} piece(s) for {points} split point(s).",
                    sec.name, whole.0
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------------
// Changing the splits.

/// Gives `part` the split lines `lines` and the geometry `new`, and makes everything
/// that uses the part's faces and edges follow (see the module documentation). Returns
/// the studies that need a run and what could not be followed. On `Err` the caller
/// discards `p`.
fn set_part_splits(
    p: &mut Project,
    part: PartId,
    lines: Vec<SplitLine>,
    new: &DividedPart,
) -> Result<(Vec<StudyId>, SplitChange), CommandError> {
    let old = p.part(part).ok_or_else(|| part_missing(part))?.clone();
    let division = if new.face_pieces.is_empty() {
        None
    } else {
        Some(PartDivision {
            faces: old.whole_faces().to_vec(),
            edges: if old.whole_edges().is_empty() {
                new.whole_edges.clone()
            } else {
                old.whole_edges().to_vec()
            },
            face_pieces: new.face_pieces.clone(),
            edge_pieces: new.edge_pieces.clone(),
        })
    };
    // Checked before anything uses the overlaps.
    if let Some(d) = &division
        && let Some(why) = division_problem(d, &new.faces, &new.edges)
    {
        return Err(rejected(format!("Part '{}': {why}.", old.name)));
    }
    // A number that stays in use must stay the same face or edge.
    let same_faces = new
        .faces
        .iter()
        .all(|f| old.find_face(f.id).is_none_or(|o| o == f));
    let same_edges = new
        .edges
        .iter()
        .all(|e| old.find_edge(e.id).is_none_or(|o| o == e));
    if !same_faces || !same_edges {
        return Err(rejected(format!(
            "Part '{}': {}.",
            old.name,
            no_match("a number was given to another face or edge")
        )));
    }

    let ids = |f: &[Face]| f.iter().map(|f| f.id.0).collect::<Vec<_>>();
    let edge_ids = |e: &[PartEdge]| e.iter().map(|e| e.id.0).collect::<Vec<_>>();
    let pairs: Vec<(u32, u32)> = new.face_overlaps.iter().map(|(a, b)| (a.0, b.0)).collect();
    let faces = Overlaps::new(&ids(&old.faces), &ids(&new.faces), &pairs);
    let old_faces: BTreeSet<u32> = ids(&old.faces).into_iter().collect();
    // Every old face must go somewhere and every new one come from somewhere, else an
    // item could lose area without a word.
    let covered = old_faces.iter().all(|f| faces.to_new.contains_key(f))
        && new.faces.iter().all(|f| faces.to_old.contains_key(&f.id.0))
        && pairs
            .iter()
            .all(|(o, n)| old_faces.contains(o) && new.faces.iter().any(|f| f.id.0 == *n));
    if !old.faces.is_empty() && !covered {
        return Err(rejected(format!(
            "Part '{}': {}.",
            old.name,
            no_match("it is not known where a piece came from")
        )));
    }
    let pairs: Vec<(u32, u32)> = new.edge_overlaps.iter().map(|(a, b)| (a.0, b.0)).collect();
    // With unknown edges (an old file) a used edge number is taken as a whole edge.
    let old_edge_ids = if old.edges.is_empty() {
        edge_ids(&new.whole_edges)
    } else {
        edge_ids(&old.edges)
    };
    let edges = Overlaps::new(&old_edge_ids, &edge_ids(&new.edges), &pairs);
    let old_edges: BTreeSet<u32> = old_edge_ids.into_iter().collect();

    let mut change = SplitChange::default();
    let mut lost = Vec::new();
    for g in p.face_groups.iter_mut().filter(|g| g.part == part) {
        let who = format!("Face group '{}'", g.name);
        follow(
            &mut g.faces,
            || who,
            &mut lost,
            &faces,
            &old_faces,
            |f: FaceId| f.0,
            FaceId,
        );
    }
    let mut lost_edges = Vec::new();
    for (who, t) in targets_mut(p) {
        match t {
            Target::Faces { part: on, faces: f } if *on == part => follow(
                f,
                || who,
                &mut lost,
                &faces,
                &old_faces,
                |f: FaceId| f.0,
                FaceId,
            ),
            Target::PartEdges { part: on, edges: e } if *on == part => follow(
                e,
                || who,
                &mut lost_edges,
                &edges,
                &old_edges,
                |e: PartEdgeId| e.0,
                PartEdgeId,
            ),
            _ => {}
        }
    }
    change.lines.extend(lost.iter().map(|w| needs(w, "faces")));
    change
        .lines
        .extend(lost_edges.iter().map(|w| needs(w, "edges")));

    if let Some(target) = p.part_mut(part) {
        target.faces = Arc::new(new.faces.clone());
        target.edges = Arc::new(new.edges.clone());
        target.division = division.map(Arc::new);
        target.split_lines = lines;
    }
    follow_picks(p, &old, &mut change.lines);

    let touched = p
        .studies
        .iter()
        .filter(|s| s.has_part(part) && !s.dimension.is_2d())
        .map(|s| s.id)
        .collect();
    Ok((touched, change))
}

/// Makes spin axes, material directions and coordinate systems that name a face or edge
/// of `old` that is gone name its whole face or edge instead; the axes themselves never
/// change (see the module documentation).
fn follow_picks(p: &mut Project, old: &Part, lines: &mut Vec<String>) {
    let Some(now) = p.part(old.id).cloned() else {
        return;
    };
    let face_now = |f: FaceId| match now.find_face(f) {
        Some(_) => Some(f),
        None => old.whole_face_of(f),
    };
    let edge_now = |e: PartEdgeId| match now.find_edge(e) {
        Some(_) => Some(e),
        None => old.whole_edge_of(e),
    };
    for c in &mut p.coordinate_systems {
        let CsDefinition::FaceEdge { part, face, edge } = c.definition else {
            continue;
        };
        if part != old.id {
            continue;
        }
        let followed = match (face_now(face), edge_now(edge)) {
            (Some(f), Some(e)) if (f, e) == (face, edge) => continue,
            (Some(f), Some(e)) => now
                .find_face(f)
                .zip(now.find_edge(e))
                .and_then(|(ff, ee)| crate::coords::face_edge_frame(ff, ee).ok())
                .filter(|frame| *frame == c.frame)
                .map(|_| CsDefinition::FaceEdge {
                    part,
                    face: f,
                    edge: e,
                }),
            _ => None,
        };
        c.definition = followed.unwrap_or_else(|| {
            lines.push(format!(
                "Coordinate system '{}' was made from a piece that is gone. It keeps its \
                 axes, now as three typed points.",
                c.name
            ));
            crate::reimport::three_points(&c.frame)
        });
    }
    for l in p.load_cells.iter_mut().flat_map(|c| &mut c.loads) {
        let LoadKind::Centrifugal { axis, .. } = &mut l.kind else {
            continue;
        };
        match axis {
            SpinAxis::Face { part, face } if *part == old.id => {
                if let Some(f) = face_now(*face) {
                    *face = f;
                }
            }
            SpinAxis::Edge { part, edge } if *part == old.id => match edge_now(*edge) {
                Some(e) => *edge = e,
                None => {
                    let line = old
                        .find_edge(*edge)
                        .and_then(|e| crate::coords::edge_axis(e).ok());
                    if let Some(line) = line {
                        *axis = SpinAxis::Line { axis: line };
                        lines.push(format!(
                            "Load '{}' spins about an edge that is gone. It keeps the same \
                             axis, now as a typed line.",
                            l.name
                        ));
                    }
                }
            },
            _ => {}
        }
    }
    for o in p
        .material_cells
        .iter_mut()
        .flat_map(MaterialCell::orientations_mut)
    {
        if let OrientationSource::Face {
            part,
            face: Some(face),
            ..
        } = &mut o.source
            && *part == old.id
            && let Some(f) = face_now(*face)
        {
            *face = f;
        }
    }
}

/// The geometry of `part` without split lines, with what goes back to what.
fn undivided(part: &Part) -> DividedPart {
    let d = part.division.as_deref();
    DividedPart {
        faces: part.whole_faces().to_vec(),
        edges: part.whole_edges().to_vec(),
        whole_edges: Vec::new(),
        face_pieces: Vec::new(),
        edge_pieces: Vec::new(),
        face_overlaps: d
            .iter()
            .flat_map(|d| &d.face_pieces)
            .flat_map(|f| f.pieces.iter().map(|x| (x.id, f.face)))
            .collect(),
        edge_overlaps: d
            .iter()
            .flat_map(|d| &d.edge_pieces)
            .flat_map(|e| e.pieces.iter().map(|x| (*x, e.edge)))
            .collect(),
    }
}

/// Removes every split line of `part` and every split point of its sections (a changed
/// CAD file does this).
pub(crate) fn remove_all_splits(
    p: &mut Project,
    part: PartId,
) -> Result<(Vec<StudyId>, SplitChange), CommandError> {
    let old = p.part(part).ok_or_else(|| part_missing(part))?.clone();
    let mut touched = Vec::new();
    let mut change = SplitChange::default();
    if !old.split_lines.is_empty() || old.division.is_some() {
        (touched, change) = set_part_splits(p, part, Vec::new(), &undivided(&old))?;
    }
    let sections: Vec<SectionId> = p
        .sections
        .iter()
        .filter(|s| s.part == part)
        .map(|s| s.id)
        .collect();
    for id in sections {
        let (t, c) = remove_split_points(p, id)?;
        touched.extend(t);
        change.lines.extend(c.lines);
    }
    Ok((touched, change))
}

/// Removes every split point of section `id`.
pub(crate) fn remove_split_points(
    p: &mut Project,
    id: SectionId,
) -> Result<(Vec<StudyId>, SplitChange), CommandError> {
    let s = p.section(id).ok_or_else(|| section_missing(id))?.clone();
    if s.split_points.is_empty() && s.division.is_none() {
        return Ok(Default::default());
    }
    let new = DividedSection {
        edges: s.whole_edges().to_vec(),
        edge_pieces: Vec::new(),
        edge_overlaps: s
            .division
            .iter()
            .flat_map(|d| &d.edge_pieces)
            .flat_map(|e| e.pieces.iter().map(|x| (*x, e.edge)))
            .collect(),
    };
    set_section_splits(p, id, Vec::new(), &new)
}

/// Gives section `id` the split points `points` and the edges `new` (see
/// [`set_part_splits`]).
fn set_section_splits(
    p: &mut Project,
    id: SectionId,
    points: Vec<SplitPoint>,
    new: &DividedSection,
) -> Result<(Vec<StudyId>, SplitChange), CommandError> {
    let old = p.section(id).ok_or_else(|| section_missing(id))?.clone();
    if old.edges.is_empty() {
        return Err(rejected(format!(
            "The edges of section '{}' are not known yet. Edit the section and press OK \
             first.",
            old.name
        )));
    }
    let division = (!new.edge_pieces.is_empty()).then(|| SectionDivision {
        edges: old.whole_edges().to_vec(),
        edge_pieces: new.edge_pieces.clone(),
    });
    if let Some(d) = &division
        && let Some(why) = section_division_problem(d, &new.edges)
    {
        return Err(rejected(format!("Section '{}': {why}.", old.name)));
    }
    let ids = |e: &[SectionEdge]| e.iter().map(|e| e.id.0).collect::<Vec<_>>();
    let pairs: Vec<(u32, u32)> = new.edge_overlaps.iter().map(|(a, b)| (a.0, b.0)).collect();
    let overlaps = Overlaps::new(&ids(&old.edges), &ids(&new.edges), &pairs);
    let known: BTreeSet<u32> = ids(&old.edges).into_iter().collect();
    let before: Vec<&SectionEdge> = old.edges.iter().chain(old.whole_edges()).collect();
    let covered = known.iter().all(|e| overlaps.to_new.contains_key(e))
        && new
            .edges
            .iter()
            .all(|e| overlaps.to_old.contains_key(&e.id.0))
        && pairs
            .iter()
            .all(|(o, n)| known.contains(o) && new.edges.iter().any(|e| e.id.0 == *n));
    let same = new
        .edges
        .iter()
        .all(|e| before.iter().all(|o| o.id != e.id || *o == e));
    if !covered || !same {
        return Err(rejected(format!(
            "Section '{}': the pieces do not match the 2D shape; work them out again.",
            old.name
        )));
    }
    let mut lost = Vec::new();
    for g in p.edge_groups.iter_mut().filter(|g| g.section == id) {
        let who = format!("Edge group '{}'", g.name);
        follow(
            &mut g.edges,
            || who,
            &mut lost,
            &overlaps,
            &known,
            |e: EdgeId| e.0,
            EdgeId,
        );
    }
    for (who, t) in targets_mut(p) {
        if let Target::Edges { section, edges } = t
            && *section == id
        {
            follow(
                edges,
                || who,
                &mut lost,
                &overlaps,
                &known,
                |e: EdgeId| e.0,
                EdgeId,
            );
        }
    }
    if let Some(s) = p.section_mut(id) {
        s.edges = Arc::new(new.edges.clone());
        s.division = division.map(Arc::new);
        s.split_points = points;
    }
    let touched = p
        .studies
        .iter()
        .filter(|s| s.section == Some(id))
        .map(|s| s.id)
        .collect();
    let lines = lost.iter().map(|w| needs(w, "edges")).collect();
    Ok((touched, SplitChange { lines }))
}

/// Gives section `id` the edges `edges` of its new 2D shape, whole (as the CAD library
/// cuts it). Fixtures, loads, mesh controls and edge groups follow by fingerprint, as do
/// split points and their pieces; refused, naming them, when one uses an edge the new
/// shape does not have. An empty list means "not known" and is refused for a section
/// with split points.
pub(crate) fn update_section_edges(
    p: &mut Project,
    id: SectionId,
    edges: &[SectionEdge],
) -> Result<(), CommandError> {
    let old = p.section(id).ok_or_else(|| section_missing(id))?.clone();
    let Some(d) = &old.division else {
        if !edges.is_empty() {
            crate::command::remap_section_edges(p, &old, edges)?;
        }
        if let Some(s) = p.section_mut(id) {
            s.edges = Arc::new(edges.to_vec());
        }
        return Ok(());
    };
    let same = |list: &[SectionEdge]| {
        list.len() == edges.len()
            && list
                .iter()
                .zip(edges)
                .all(|(a, b)| a.id == b.id && a.fingerprint == b.fingerprint)
    };
    if same(&d.edges) || same(&old.edges) {
        return Ok(());
    }
    if edges.is_empty() {
        return Err(rejected(format!(
            "Section '{}' has split points, so the edges of its new 2D shape are needed.",
            old.name
        )));
    }
    let whole_old = old.without_splits();
    let mut points = old.split_points.clone();
    for s in &mut points {
        s.place.edge =
            crate::command::map_edge(&whole_old, edges, s.place.edge).ok_or_else(|| {
                rejected(format!(
                    "Split point '{}' is on an edge that the new 2D shape does not have. \
                     Change or delete it first.",
                    s.name
                ))
            })?;
    }
    // Same fingerprint = same edge, so its pieces are the same too; they get numbers
    // above those of the new shape.
    let mut next = edges
        .iter()
        .chain(old.edges.iter())
        .map(|e| e.id.0)
        .max()
        .unwrap_or(0);
    let mut all: Vec<SectionEdge> = edges.to_vec();
    let mut pieces = Vec::new();
    for ep in &d.edge_pieces {
        let whole = crate::command::map_edge(&whole_old, edges, ep.edge)
            .ok_or_else(|| rejected(format!("Section '{}': an edge is gone.", old.name)))?;
        all.retain(|e| e.id != whole);
        let mut ids = Vec::new();
        for x in &ep.pieces {
            let Some(e) = old.edge(*x) else { continue };
            next += 1;
            ids.push(EdgeId(next));
            all.push(SectionEdge {
                id: EdgeId(next),
                ..e.clone()
            });
        }
        pieces.push(SectionEdgePieces {
            edge: whole,
            pieces: ids,
        });
    }
    crate::command::remap_section_edges(p, &old, &all)?;
    if let Some(s) = p.section_mut(id) {
        s.edges = Arc::new(all);
        s.split_points = points;
        s.division = Some(Arc::new(SectionDivision {
            edges: edges.to_vec(),
            edge_pieces: pieces,
        }));
    }
    Ok(())
}

/// Lets a face or edge be named by its whole id everywhere: a list that names a divided
/// face means all its pieces, and the flat face of a 2D shape is always a whole face.
/// Called after every command.
pub(crate) fn normalise(p: &mut Project) {
    let parts: Vec<Part> = p
        .parts
        .iter()
        .filter(|x| x.division.is_some())
        .cloned()
        .collect();
    let sections: Vec<Section> = p
        .sections
        .iter()
        .filter(|x| x.division.is_some())
        .cloned()
        .collect();
    if parts.is_empty() && sections.is_empty() {
        return;
    }
    fn expand<T: Copy + PartialEq>(list: &mut Vec<T>, pieces: impl Fn(T) -> Option<Vec<T>>) {
        if !list.iter().any(|x| pieces(*x).is_some()) {
            return;
        }
        let mut out: Vec<T> = Vec::new();
        for x in list.iter() {
            for n in pieces(*x).unwrap_or_else(|| vec![*x]) {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        *list = out;
    }
    let part = |id: PartId| parts.iter().find(|x| x.id == id);
    let section = |id: SectionId| sections.iter().find(|x| x.id == id);
    for g in &mut p.face_groups {
        if let Some(x) = part(g.part) {
            expand(&mut g.faces, |f| x.pieces_of(f));
        }
    }
    for g in &mut p.edge_groups {
        if let Some(x) = section(g.section) {
            expand(&mut g.edges, |e| x.pieces_of(e));
        }
    }
    for (_, t) in targets_mut(p) {
        match t {
            Target::Faces { part: on, faces } => {
                if let Some(x) = part(*on) {
                    expand(faces, |f| x.pieces_of(f));
                }
            }
            Target::PartEdges { part: on, edges } => {
                if let Some(x) = part(*on) {
                    expand(edges, |e| x.edge_pieces_of(e));
                }
            }
            Target::Edges { section: on, edges } => {
                if let Some(x) = section(*on) {
                    expand(edges, |e| x.pieces_of(e));
                }
            }
            Target::FaceGroup { .. }
            | Target::EdgeGroup { .. }
            | Target::Body
            | Target::Beams { .. }
            | Target::BeamPoints { .. } => {}
        }
    }
    for s in &mut p.sections {
        if let SectionSource::FlatFace { face } = &mut s.source
            && let Some(x) = part(s.part)
            && let Some(whole) = x.whole_face_of(*face)
        {
            *face = whole;
        }
    }
}

// ---------------------------------------------------------------------------------
// The commands.

/// A change of the split lines of one part, or of the split points of one section.
pub(crate) enum Change<'a> {
    AddLine(PartId, &'a str, &'a SplitLineKind, &'a DividedPart),
    UpdateLine(SplitId, &'a SplitLineKind, &'a DividedPart),
    DeleteLine(SplitId, &'a DividedPart),
    AddPoint(SectionId, &'a str, SplitPointPlace, &'a DividedSection),
    UpdatePoint(SplitId, SplitPointPlace, &'a DividedSection),
    DeletePoint(SplitId, &'a DividedSection),
}

fn line_missing(id: SplitId) -> CommandError {
    CommandError::NotFound {
        kind: "split line",
        id: id.0,
    }
}

fn point_missing(id: SplitId) -> CommandError {
    CommandError::NotFound {
        kind: "split point",
        id: id.0,
    }
}

/// Applies one of the split commands. Returns what could not be followed.
pub(crate) fn apply(
    p: &mut Project,
    change: &Change<'_>,
    fx: &mut Effects,
) -> Result<SplitChange, CommandError> {
    let named = |name: &str| {
        if name.trim().is_empty() {
            Err(rejected("Give the split a name."))
        } else {
            Ok(())
        }
    };
    let (touched, change) = match change {
        Change::AddLine(part, name, kind, new) => {
            named(name)?;
            let on = p.part(*part).ok_or_else(|| part_missing(*part))?;
            if on.placement.is_some() {
                return Err(rejected(format!(
                    "Part '{}' was moved, and split lines do not work on a moved part yet. Put \
                     it back at its CAD position first.",
                    on.name
                )));
            }
            let kind = kind.on_whole_faces(on);
            let mut lines = on.split_lines.clone();
            line_ok(on, name, &kind)?;
            let id = SplitId(p.allocate_id());
            lines.push(SplitLine {
                id,
                name: name.to_string(),
                kind,
            });
            fx.created.push(id.0);
            set_part_splits(p, *part, lines, new)?
        }
        Change::UpdateLine(id, kind, new) => {
            let (on, line) = p.split_line(*id).ok_or_else(|| line_missing(*id))?;
            let kind = kind.on_whole_faces(on);
            line_ok(on, &line.name, &kind)?;
            let part = on.id;
            let mut lines = on.split_lines.clone();
            if let Some(s) = lines.iter_mut().find(|s| s.id == *id) {
                s.kind = kind;
            }
            set_part_splits(p, part, lines, new)?
        }
        Change::DeleteLine(id, new) => {
            let (on, _) = p.split_line(*id).ok_or_else(|| line_missing(*id))?;
            let part = on.id;
            let mut lines = on.split_lines.clone();
            lines.retain(|s| s.id != *id);
            set_part_splits(p, part, lines, new)?
        }
        Change::AddPoint(section, name, place, new) => {
            named(name)?;
            let on = p
                .section(*section)
                .ok_or_else(|| section_missing(*section))?;
            let place = place.on_whole_edge(on);
            point_ok(on, name, &place)?;
            let mut points = on.split_points.clone();
            let id = SplitId(p.allocate_id());
            points.push(SplitPoint {
                id,
                name: name.to_string(),
                place,
            });
            fx.created.push(id.0);
            set_section_splits(p, *section, points, new)?
        }
        Change::UpdatePoint(id, place, new) => {
            let (on, point) = p.split_point(*id).ok_or_else(|| point_missing(*id))?;
            let place = place.on_whole_edge(on);
            point_ok(on, &point.name, &place)?;
            let section = on.id;
            let mut points = on.split_points.clone();
            if let Some(s) = points.iter_mut().find(|s| s.id == *id) {
                s.place = place;
            }
            set_section_splits(p, section, points, new)?
        }
        Change::DeletePoint(id, new) => {
            let (on, _) = p.split_point(*id).ok_or_else(|| point_missing(*id))?;
            let section = on.id;
            let mut points = on.split_points.clone();
            points.retain(|s| s.id != *id);
            set_section_splits(p, section, points, new)?
        }
    };
    fx.touched = touched;
    Ok(change)
}

fn line_ok(part: &Part, name: &str, kind: &SplitLineKind) -> Result<(), CommandError> {
    match kind.problem(part) {
        Some(why) => Err(rejected(format!("Split line '{name}': {why}."))),
        None => Ok(()),
    }
}

fn point_ok(section: &Section, name: &str, place: &SplitPointPlace) -> Result<(), CommandError> {
    match place.problem(section) {
        Some(why) => Err(rejected(format!("Split point '{name}': {why}."))),
        None => Ok(()),
    }
}

/// Deletes split `id` through the general `Delete` command. The core can do this by
/// itself only when it is the last split of its part or section: then everything goes
/// back to the whole faces. Otherwise the other splits' pieces must be worked out again.
pub(crate) fn delete_last(
    p: &mut Project,
    id: SplitId,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let others = |name: &str, what: &str, on: &str| {
        rejected(format!(
            "'{name}' is not the only {what} on {on}, so the pieces of the others must be \
             worked out again. Delete it with 'delete {what}'."
        ))
    };
    if let Some((part, line)) = p.split_line(id) {
        if part.split_lines.len() > 1 {
            let on = format!("part '{}'", part.name);
            return Err(others(&line.name, "split line", &on));
        }
        let part = part.clone();
        fx.touched = set_part_splits(p, part.id, Vec::new(), &undivided(&part))?.0;
        return Ok(());
    }
    let (section, point) = p.split_point(id).ok_or_else(|| point_missing(id))?;
    if section.split_points.len() > 1 {
        let on = format!("section '{}'", section.name);
        return Err(others(&point.name, "split point", &on));
    }
    let section = section.id;
    fx.touched = remove_split_points(p, section)?.0;
    Ok(())
}

/// What a split command (`AddSplitLine`, `DeleteSplitPoint`, ..., or `Delete` of a
/// split) would do to the loads, fixtures, mesh controls and groups, without changing
/// anything: for the window or the command line to show before (or after) it is applied.
/// `Err` when the command would be refused; another command gives no lines.
pub fn plan(project: &Project, command: &crate::Command) -> Result<SplitChange, CommandError> {
    let mut trial = project.clone();
    let mut fx = Effects::default();
    if let Some(change) = command.split_change() {
        return apply(&mut trial, &change, &mut fx);
    }
    if let crate::Command::Delete { id } = command {
        let id = SplitId(*id);
        if let Some((part, _)) = project.split_line(id)
            && part.split_lines.len() == 1
        {
            return Ok(set_part_splits(&mut trial, part.id, Vec::new(), &undivided(part))?.1);
        }
        if let Some((section, _)) = project.split_point(id)
            && section.split_points.len() == 1
        {
            return Ok(remove_split_points(&mut trial, section.id)?.1);
        }
    }
    Ok(SplitChange::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[u32]) -> BTreeSet<u32> {
        ids.iter().copied().collect()
    }

    #[test]
    fn a_split_face_goes_to_all_its_pieces_and_back() {
        // Face 1 becomes 11 and 12; face 2 stays.
        let o = Overlaps::new(&[1, 2], &[2, 11, 12], &[(1, 11), (1, 12)]);
        assert_eq!(o.map(&[1], &set(&[1, 2])), Some(vec![11, 12]));
        assert_eq!(o.map(&[2, 1], &set(&[1, 2])), Some(vec![2, 11, 12]));
        let back = Overlaps::new(&[2, 11, 12], &[1, 2], &[(11, 1), (12, 1)]);
        let known = set(&[2, 11, 12]);
        assert_eq!(back.map(&[11, 12], &known), Some(vec![1]));
        assert_eq!(back.map(&[2, 12, 11], &known), Some(vec![2, 1]));
        assert_eq!(back.map(&[12], &known), None);
        assert_eq!(back.map(&[2, 12], &known), None);
        assert_eq!(back.map(&[], &known), Some(vec![]));
    }

    #[test]
    fn a_moved_line_keeps_only_what_covers_the_same_area() {
        // Pieces 11 | 12 become 21 | 22 with the line moved into 12; 13 did not change.
        let pairs = [(11, 21), (12, 21), (12, 22)];
        let o = Overlaps::new(&[11, 12, 13], &[13, 21, 22], &pairs);
        let known = set(&[11, 12, 13]);
        assert_eq!(o.map(&[11, 12], &known), Some(vec![21, 22]));
        assert_eq!(o.map(&[11], &known), None);
        assert_eq!(o.map(&[12], &known), None);
        assert_eq!(o.map(&[13], &known), Some(vec![13]));
        // An edge along a deleted split line goes nowhere.
        let o = Overlaps::new(&[5, 6], &[5], &[]);
        assert_eq!(o.map(&[6], &set(&[5, 6])), None);
        assert_eq!(o.map(&[5], &set(&[5, 6])), Some(vec![5]));
    }
}
