//! What the mesher hands to the solver for a fine model: the piece of the part inside the
//! box, meshed. Neither of them depends on the other, so the types are here. The mesher makes
//! an [`AreaMesh`] ([`crate::adaptive::StudyMesher::mesh_area`]); the solver reads it as a
//! [`FinePiece`].
//!
//! In memory only, never in the project file. Units: mm, mm².

use crate::fine_model::{FineBox, FineMesh};
use crate::fine_results::BoxSide;
use crate::ids::FaceId;
use crate::run::{FeMesh, Point};
use std::collections::BTreeMap;

/// How much of a face of the part is in the piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceInArea {
    /// All of it.
    Whole,
    /// Some of it.
    Partly,
    /// Nothing: the fine mesh has no triangles for it.
    Outside,
}

/// A face of the part and its share in the piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceShare {
    /// Whole, partly or outside.
    pub place: FaceInArea,
    /// Its area inside (mm², from the CAD shape).
    pub area: f64,
    /// The area of the whole face (mm², likewise).
    pub whole_area: f64,
}

/// A face that the box cut through the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CutFace {
    /// Its id in the fine mesh's `face_tris`; not one of the part's.
    pub id: FaceId,
    /// The side of the box it lies on.
    pub side: BoxSide,
}

/// The piece of the part inside the box, meshed finely: what the solver needs of it.
#[derive(Debug, Clone, Copy)]
pub struct FinePiece<'a> {
    /// The mesh, of one 3D part. `face_tris` and `edge_lines` have the part's own ids for
    /// all that is left of the part, and the ids of `cut_faces`.
    pub mesh: &'a FeMesh,
    /// Every face the box cut through the part.
    pub cut_faces: &'a [CutFace],
    /// Every face of the part, also those outside.
    pub faces: &'a BTreeMap<FaceId, FaceShare>,
    /// The corner of the box with the lowest coordinates (mm), as it was used for the mesh.
    pub low: Point,
    /// Its opposite corner.
    pub high: Point,
}

/// A [`FinePiece`] with its own data. `mesh.notes` has the mesher's notes.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaMesh {
    /// See [`FinePiece::mesh`]. Its `cad_angles` are filled in: they tell where the stress has
    /// no limit.
    pub mesh: FeMesh,
    /// See [`FinePiece::cut_faces`].
    pub cut_faces: Vec<CutFace>,
    /// See [`FinePiece::faces`].
    pub faces: BTreeMap<FaceId, FaceShare>,
    /// See [`FinePiece::low`].
    pub low: Point,
    /// Its opposite corner.
    pub high: Point,
}

impl AreaMesh {
    /// As the solver reads it.
    pub fn piece(&self) -> FinePiece<'_> {
        FinePiece {
            mesh: &self.mesh,
            cut_faces: &self.cut_faces,
            faces: &self.faces,
            low: self.low,
            high: self.high,
        }
    }
}

/// What [`crate::adaptive::StudyMesher::mesh_area`] meshes.
#[derive(Debug, Clone, Copy)]
pub struct AreaToMesh<'a> {
    /// The box.
    pub area: FineBox,
    /// Element quality and size.
    pub mesh: FineMesh,
    /// The mesh of the full run: the automatic size is finer than it at each place.
    pub full_mesh: Option<&'a FeMesh>,
}
