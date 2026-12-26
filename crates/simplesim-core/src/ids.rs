//! Identifier types. All object ids come from one counter, `Project::next_id`,
//! so an id is unique across the whole project. `FaceId`, `EdgeId`, `PartEdgeId`,
//! `BeamPointId` and `BeamId` are local.

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! global_id {
    ($($(#[$m:meta])* $name:ident),* $(,)?) => {$(
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    )*};
}

global_id! {
    /// Id of a part.
    PartId,
    /// Id of a face group.
    FaceGroupId,
    /// Id of a material.
    MaterialId,
    /// Id of a material cell.
    MaterialCellId,
    /// Id of a mesh cell.
    MeshCellId,
    /// Id of a fixture cell.
    FixtureCellId,
    /// Id of a load cell.
    LoadCellId,
    /// Id of a 2D section.
    SectionId,
    /// Id of an edge group.
    EdgeGroupId,
    /// Id of a study.
    StudyId,
    /// Id of a fixture.
    FixtureId,
    /// Id of a load.
    LoadId,
    /// Id of a local coordinate system (file format 7).
    CsId,
    /// Id of a design study (file format 7).
    DesignStudyId,
    /// Id of a split line of a part or a split point of a 2D section (file format 9).
    SplitId,
    /// Id of a joint of a study (file format version 10).
    JointId,
    /// Id of a connector of a study (file format version 10).
    ConnectorId,
    /// Id of a frame of beams (file format version 12).
    FrameId,
    /// Id of a cross-section of beams (file format version 12).
    CrossSectionId,
    /// Id of a fine model of a study (file format version 11).
    FineModelId,
}

/// Id of a CAD face, local to its part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FaceId(pub u32);

/// Id of an edge of a 2D section, local to that section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EdgeId(pub u32);

/// Id of a CAD edge (curve) of a 3D part, local to that part (the CAD reader's curve
/// number, as in `Part::edges`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PartEdgeId(pub u32);

/// Id of a point of a frame, local to that frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BeamPointId(pub u32);

/// Id of a beam, local to its frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BeamId(pub u32);
