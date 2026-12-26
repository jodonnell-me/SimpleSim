//! Undoable, serializable commands. Every user action is a [`Command`]; the GUI, MCP
//! and CLI all run them through a [`crate::Session`].
//!
//! Commands carry no new ids: ids are allocated from `Project::next_id` while the
//! command is applied and returned in [`Outcome::created`]. Applying the same commands
//! to the same project therefore always gives the same ids.
//!
//! A command that changes something a study uses (its part, a cell it points at, its
//! section, a material in its material cell, a group its targets use) sets that study's
//! status to `NeedsReRun`. Renames do not (they do not change results); suppressing or
//! un-suppressing a fixture or load does.

use crate::assembly::StudyItem;
use crate::geom::Axis;
use crate::ids::*;
use crate::model::*;
use crate::units::DisplayUnits;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Which "cell" of a study a link, copy or unlink acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellKind {
    /// The part the study analyses (shared by pointing at the same part).
    Geometry,
    /// The material cell.
    Material,
    /// The mesh cell.
    Mesh,
    /// The fixture cell.
    Fixtures,
    /// The load cell.
    Loads,
}

impl CellKind {
    fn noun(self) -> &'static str {
        match self {
            Self::Geometry => "geometry",
            Self::Material => "material",
            Self::Mesh => "mesh settings",
            Self::Fixtures => "fixtures",
            Self::Loads => "loads",
        }
    }
}

/// What a successfully applied command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Global ids of the objects the command created, in creation order.
    pub created: Vec<u64>,
    /// Plain-English label of what was done (also shown in the undo menu).
    pub description: String,
    /// What else changed that the user made: a load that lost faces, beams that no longer
    /// follow their CAD file. One plain-English sentence each, empty for most commands. Every
    /// front end shows them with the result. Commands from before file format 12 do not fill
    /// it yet; they have a plan to show beforehand (`crate::split::plan`,
    /// `crate::reimport::plan`, `crate::bodies::plan`).
    pub notes: Vec<String>,
}

impl Outcome {
    /// The description, with the notes after it: "Set the shell of part 'P'. Load 'L' ...".
    pub fn text(&self) -> String {
        with_notes(&self.description, &self.notes)
    }
}

/// `text`, then the notes as sentences; just `text` when there are none.
pub fn with_notes(text: &str, notes: &[String]) -> String {
    if notes.is_empty() {
        return text.to_string();
    }
    format!("{text}. {}", notes.join(" "))
}

/// Why a command was refused. Messages are plain English; the project is unchanged.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// An id does not exist.
    #[error("There is no {kind} with id {id}.")]
    NotFound {
        /// What was being looked for ("study", "part", "item", ...).
        kind: &'static str,
        /// The id that was not found.
        id: u64,
    },
    /// Something still uses the object being deleted.
    #[error("{0}")]
    InUse(String),
    /// A cell was asked to unlink but is not shared.
    #[error("This cell is not linked.")]
    NotLinked,
    /// The command is not allowed for another reason.
    #[error("{0}")]
    Rejected(String),
    /// The command would leave the project invalid (message from validation).
    #[error("{0}")]
    Invalid(String),
}

/// New edges for one section, sent with [`Command::ReplacePartGeometry`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionEdges {
    /// The section (cut from the part being replaced).
    pub section: SectionId,
    /// The full edge list of the section's new 2D shape (`UpdateSection` rules apply).
    pub edges: Vec<SectionEdge>,
}

/// One undoable action. Serialized as `{"command": "add_fixture", ...}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    /// Renames the project.
    SetProjectName {
        /// New name.
        name: String,
    },
    /// Changes the units shown to the user.
    SetDisplayUnits {
        /// New display units.
        units: DisplayUnits,
    },
    /// Adds a part. `step.bytes` is not serialized, so a deserialized `AddPart` has
    /// no file contents; callers (e.g. the CLI) build it from the real file.
    AddPart {
        /// Part name.
        name: String,
        /// The embedded CAD file.
        step: StepFile,
        /// The part's faces.
        faces: Vec<Face>,
        /// The part's CAD edges (may be empty when not known).
        #[serde(default)]
        edges: Vec<PartEdge>,
    },
    /// Replaces a part's CAD file and faces with a newer version of the file, as one
    /// undo step. `step.bytes` is not serialized (as for `AddPart`).
    ///
    /// Face ids in face groups and in fixture, load and mesh-control targets are carried
    /// over by matching new faces to old ones (`crate::reimport::match_faces`: fingerprint
    /// first, then same kind and nearest within stated tolerances). A face that is not
    /// found is removed from the list; an item that loses all its faces is kept with an
    /// empty list, which `Project::warnings` reports as "needs faces" (never deleted).
    /// Edge ids of fixtures on CAD edges of the part are carried over the same way
    /// (`crate::reimport::match_edges`); one that loses all its edges "needs edges". It
    /// stays valid, so the project can be saved; the solver refuses an empty target. A section
    /// cut on a flat face follows that face; if the face is gone it changes to a cutting
    /// plane at the old face's place. Sections listed in `sections` get their new edges
    /// with the `UpdateSection` rules (refused, naming them, if an edge in use is lost);
    /// other sections of the part keep their edges. A material direction picked on a
    /// face of the part follows that face (its vectors are worked out again); if the face
    /// is gone it keeps its vectors and `Project::warnings` says so. Use
    /// `crate::reimport::plan` first to show the user what will change. Re-importing the
    /// identical file changes nothing.
    ///
    /// A changed file first removes every split line of the part and every split point of
    /// its sections (owner decision 2026-12-21): items on all the pieces go back to the
    /// whole face, items on only some "need faces". Send the whole faces and edges of the
    /// new file, as the CAD library reads it.
    ReplacePartGeometry {
        /// The part.
        part: PartId,
        /// The new CAD file.
        step: StepFile,
        /// The faces of the new file.
        faces: Vec<Face>,
        /// The CAD edges of the new file (may be empty when not known).
        #[serde(default)]
        edges: Vec<PartEdge>,
        /// New edges for sections of the part (may be empty).
        #[serde(default)]
        sections: Vec<SectionEdges>,
    },
    /// Renames any object (including fixtures and loads) by global id.
    Rename {
        /// Global id.
        id: u64,
        /// New name.
        name: String,
    },
    /// Deletes any object by global id; refused while something still uses it.
    Delete {
        /// Global id.
        id: u64,
    },
    /// Suppresses or restores a fixture or load.
    SetSuppressed {
        /// Fixture or load id.
        id: u64,
        /// New state.
        suppressed: bool,
    },
    /// Adds a named set of faces.
    AddFaceGroup {
        /// Group name.
        name: String,
        /// The part the faces are on.
        part: PartId,
        /// Member faces.
        faces: Vec<FaceId>,
    },
    /// Replaces the faces of a face group.
    SetFaceGroupFaces {
        /// The group.
        id: FaceGroupId,
        /// New member faces.
        faces: Vec<FaceId>,
    },
    /// Adds a material. The id inside `material` is ignored and replaced. For an
    /// orthotropic material `youngs_modulus` and `poisson_ratio` are set to E1 and ν12.
    AddMaterial {
        /// The material.
        material: Material,
    },
    /// Replaces a material's values (the id inside `material` is ignored). For an
    /// orthotropic material `youngs_modulus` and `poisson_ratio` are set to E1 and ν12.
    UpdateMaterial {
        /// The material to change.
        id: MaterialId,
        /// New values.
        material: Material,
    },
    /// Creates a study with its own new material, mesh, fixture and load cells.
    NewStudy {
        /// Study name.
        name: String,
        /// 3D or 2D flavour.
        dimension: Dimension,
        /// Part to analyse.
        part: Option<PartId>,
        /// Section (2D only).
        section: Option<SectionId>,
    },
    /// Creates a 2D study in one step: a new section of `part` and a study (with its own
    /// new cells) that uses it. One undo step removes both. Refused for
    /// [`Dimension::Solid3d`]. `Outcome::created` lists the section id first, then the
    /// study and its material, mesh, fixture and load cells (as for `NewStudy`).
    NewStudy2d {
        /// Study name.
        name: String,
        /// The 2D flavour (plane stress, plane strain or axisymmetric).
        dimension: Dimension,
        /// Part to analyse (and cut the section from).
        part: PartId,
        /// Name of the new section.
        section_name: String,
        /// How the section is cut.
        source: SectionSource,
        /// In-plane axes (axisymmetric: `v` along the symmetry axis, `u` radial).
        axes: InPlaneAxes,
        /// Symmetry axis (axisymmetric only).
        axis: Option<Axis>,
        /// Edges of the 2D shape.
        edges: Vec<SectionEdge>,
    },
    /// Changes a study's dimension and section.
    SetStudyDimension {
        /// The study.
        study: StudyId,
        /// New dimension.
        dimension: Dimension,
        /// New section (2D only).
        section: Option<SectionId>,
    },
    /// Changes the part a study analyses. Its other parts leave it; its frames of beams stay.
    SetStudyPart {
        /// The study.
        study: StudyId,
        /// The part.
        part: Option<PartId>,
    },
    /// Chooses the material in the study's material cell.
    SetStudyMaterial {
        /// The study.
        study: StudyId,
        /// The material, or none.
        material: Option<MaterialId>,
    },
    /// Replaces the solver settings of a study (for example what a run does when the
    /// part can move freely).
    SetSolverSettings {
        /// The study.
        study: StudyId,
        /// New settings.
        settings: SolverSettings,
    },
    /// Sets the material directions of a material cell (used by orthotropic
    /// materials). The unit vectors are worked out from `orientation` (a picked face is
    /// looked up on its part); refused, in plain English, when they cannot be (see
    /// `crate::orthotropic::resolve_orientation`). When the cell's material is
    /// orthotropic every study using the cell needs a re-run; an isotropic material's
    /// results do not depend on the directions, so its studies stay as they are.
    SetMaterialOrientation {
        /// The material cell.
        cell: MaterialCellId,
        /// How the directions are chosen.
        orientation: OrientationSource,
    },
    /// Replaces the mesh settings in the study's mesh cell. Adaptive meshing together with draft
    /// elements for shells is refused ([`crate::adaptive::NO_DRAFT_SHELLS`]).
    SetMeshSettings {
        /// The study.
        study: StudyId,
        /// New settings.
        settings: MeshSettings,
    },
    /// Adds a fixture to the study's fixture cell.
    AddFixture {
        /// The study.
        study: StudyId,
        /// Fixture name.
        name: String,
        /// What it acts on.
        target: Target,
        /// What it does.
        kind: FixtureKind,
    },
    /// Replaces a fixture's name, target and kind.
    UpdateFixture {
        /// The fixture.
        id: FixtureId,
        /// New name.
        name: String,
        /// New target.
        target: Target,
        /// New kind.
        kind: FixtureKind,
    },
    /// Adds a load to the study's load cell.
    AddLoad {
        /// The study.
        study: StudyId,
        /// Load name.
        name: String,
        /// What it acts on.
        target: Target,
        /// What it does.
        kind: LoadKind,
    },
    /// Replaces a load's name, target and kind.
    UpdateLoad {
        /// The load.
        id: LoadId,
        /// New name.
        name: String,
        /// New target.
        target: Target,
        /// New kind.
        kind: LoadKind,
    },
    /// Adds a 2D section of a part.
    AddSection {
        /// Section name.
        name: String,
        /// The part.
        part: PartId,
        /// How the section is cut.
        source: SectionSource,
        /// In-plane axes.
        axes: InPlaneAxes,
        /// Symmetry axis (axisymmetric only).
        axis: Option<Axis>,
        /// Edges of the 2D shape.
        edges: Vec<SectionEdge>,
    },
    /// Replaces a section's source, axes, symmetry axis and edges.
    ///
    /// Fixtures, loads, mesh controls and edge groups that use edges of this section are
    /// carried over to the new edges by fingerprint (an edge keeps its place in a target
    /// when the new shape has an edge with the same fingerprint, under its new id). If any
    /// of them uses an edge the new shape does not have, the command is refused and names
    /// them. Always send the full edge list of the new shape: an empty `edges` list
    /// means "not known", clears the section's edges and leaves targets as they are
    /// (they are checked again once edges are known). Send the whole edges of the shape,
    /// as the CAD library cuts it, not split pieces: the section's split points and their
    /// pieces follow in the same way (refused, naming the split point, when its edge is
    /// gone; an empty list is refused while the section has split points).
    UpdateSection {
        /// The section.
        id: SectionId,
        /// New source.
        source: SectionSource,
        /// New axes.
        axes: InPlaneAxes,
        /// New symmetry axis.
        axis: Option<Axis>,
        /// New edges of the 2D shape.
        edges: Vec<SectionEdge>,
    },
    /// Adds a named set of section edges.
    AddEdgeGroup {
        /// Group name.
        name: String,
        /// The section.
        section: SectionId,
        /// Member edges.
        edges: Vec<EdgeId>,
    },
    /// Replaces the edges of an edge group.
    SetEdgeGroupEdges {
        /// The group.
        id: EdgeGroupId,
        /// New member edges.
        edges: Vec<EdgeId>,
    },
    /// Makes `to_study` share `from_study`'s cell of the given kind. A cell no study
    /// uses any more is deleted.
    LinkCell {
        /// The study that owns the cell.
        from_study: StudyId,
        /// The study that will share it.
        to_study: StudyId,
        /// Which cell.
        cell: CellKind,
    },
    /// Gives `to_study` an independent copy (new ids) of `from_study`'s cell.
    /// Geometry cannot be copied (parts are shared); use `LinkCell`.
    CopyCell {
        /// The study to copy from.
        from_study: StudyId,
        /// The study that gets the copy.
        to_study: StudyId,
        /// Which cell.
        cell: CellKind,
    },
    /// Adds a study like `study` (same kind, dimension, part and section) with copies
    /// (new ids) of its material, mesh, fixture and load cells, its joints, connectors and
    /// fine models. One undo step. The new
    /// study's id is first in [`Outcome::created`]; it needs a run.
    DuplicateStudy {
        /// The study to copy.
        study: StudyId,
        /// Name of the new study.
        name: String,
    },
    /// Gives the study its own copy of a cell it shares; an error if not shared.
    UnlinkCell {
        /// The study.
        study: StudyId,
        /// Which cell.
        cell: CellKind,
    },
    /// Adds a local coordinate system. Its frame is worked out from `definition` (see
    /// `crate::coords::resolve`); refused in plain English when it cannot be (points on
    /// one line, a face that is neither flat nor round, ...). Renamed with `Rename`;
    /// deleted with `Delete` (refused while a load, fixture or report plot uses it).
    AddCoordinateSystem {
        /// Name.
        name: String,
        /// How it is made.
        definition: crate::coords::CsDefinition,
    },
    /// Changes how a coordinate system is made; its frame is worked out again. Studies
    /// whose loads or fixtures use it need a re-run.
    UpdateCoordinateSystem {
        /// The coordinate system.
        id: CsId,
        /// How it is made now.
        definition: crate::coords::CsDefinition,
    },
    /// Adds a design study of `study`. Its table gets one row per value, not run.
    /// Renamed with `Rename`; deleted with `Delete`.
    AddDesignStudy {
        /// Name.
        name: String,
        /// The study whose setting is varied.
        study: StudyId,
        /// The setting.
        parameter: crate::design::DesignParameter,
        /// The values.
        values: crate::design::DesignValues,
    },
    /// Replaces a design study's set-up. The table starts again (every row not run),
    /// as its numbers belonged to the old set-up.
    UpdateDesignStudy {
        /// The design study.
        id: DesignStudyId,
        /// The study whose setting is varied.
        study: StudyId,
        /// The setting.
        parameter: crate::design::DesignParameter,
        /// The values.
        values: crate::design::DesignValues,
    },
    /// Records the outcome of one run of a design study in its table (row `index`, in
    /// the order of `crate::design::expand`). Undoable like every change to the project;
    /// a runner that records several rows can apply them as one group
    /// (`Session::apply_group`) so one undo step removes the whole run.
    RecordDesignRow {
        /// The design study.
        id: DesignStudyId,
        /// Which row (0 = first value).
        index: usize,
        /// The outcome. Its `value` must be the row's value.
        row: crate::design::DesignRow,
    },
    /// Sets every row of a design study's table back to "not run".
    ClearDesignTable {
        /// The design study.
        id: DesignStudyId,
    },
    /// Turns adaptive meshing of a study on or off, or changes its limits. Turning it on
    /// (from off) also sets high-quality elements, in the same undo step (owner decision
    /// 2026-12-21); draft elements can be chosen afterwards with `SetMeshSettings`, but not for
    /// shells ([`crate::adaptive::NO_DRAFT_SHELLS`]).
    /// Changing the limits, or turning it off, leaves the element type as it is.
    SetAdaptiveMeshing {
        /// The study.
        study: StudyId,
        /// The limits, or `None` for off.
        adaptive: Option<AdaptiveSettings>,
    },
    /// Sets whether each run of a design study uses adaptive meshing (when its study
    /// does). A change clears the table when its study uses adaptive meshing, as the
    /// numbers belong to the other setting.
    SetDesignStudyAdaptive {
        /// The design study.
        id: DesignStudyId,
        /// Use adaptive meshing in each run.
        on: bool,
    },
    /// Adds a split line to a part (see [`crate::split`]). The caller works `divided` out
    /// with the CAD library (`simplesim_mesh::split`) from the same `kind`. Loads,
    /// fixtures, mesh controls and groups on a split face stay on all its pieces.
    AddSplitLine {
        /// The part.
        part: PartId,
        /// Name.
        name: String,
        /// How the faces are divided.
        kind: crate::split::SplitLineKind,
        /// The part with all its split lines, this one included.
        divided: crate::split::DividedPart,
    },
    /// Changes how a split line divides the faces. Items that were on only some of the
    /// pieces that change "need faces" afterwards (`crate::split::plan` lists them).
    UpdateSplitLine {
        /// The split line.
        id: SplitId,
        /// How the faces are divided now.
        kind: crate::split::SplitLineKind,
        /// The part with all its split lines, this one changed.
        divided: crate::split::DividedPart,
    },
    /// Deletes a split line. Items on all the pieces go back to the whole face; items on
    /// only some "need faces" (`crate::split::plan` lists them). `Delete` does the same
    /// for the last split line of a part.
    DeleteSplitLine {
        /// The split line.
        id: SplitId,
        /// The part with the split lines that are left.
        divided: crate::split::DividedPart,
    },
    /// Adds a split point to an edge of a 2D section (as `AddSplitLine` for faces).
    AddSplitPoint {
        /// The section.
        section: SectionId,
        /// Name.
        name: String,
        /// Where the edge is divided.
        place: crate::split::SplitPointPlace,
        /// The section with all its split points, this one included.
        divided: crate::split::DividedSection,
    },
    /// Moves a split point (as `UpdateSplitLine` for faces).
    UpdateSplitPoint {
        /// The split point.
        id: SplitId,
        /// Where the edge is divided now.
        place: crate::split::SplitPointPlace,
        /// The section with all its split points, this one changed.
        divided: crate::split::DividedSection,
    },
    /// Deletes a split point (as `DeleteSplitLine` for faces).
    DeleteSplitPoint {
        /// The split point.
        id: SplitId,
        /// The section with the split points that are left.
        divided: crate::split::DividedSection,
    },
    /// Adds solid bodies of one CAD file as parts, one part each, at their place in the
    /// file, and those parts to the given 3D studies (after the parts they have). The parts
    /// share the file. `step.bytes` is not serialized (as for `AddPart`).
    AddBodies {
        /// The embedded CAD file.
        step: StepFile,
        /// The bodies to add.
        bodies: Vec<crate::bodies::NewBody>,
        /// 3D studies that get the new parts (may be empty).
        #[serde(default)]
        studies: Vec<StudyId>,
    },
    /// Replaces a CAD file with several bodies by a newer version, as one undo step. Each
    /// part found again follows the rules of `ReplacePartGeometry` and keeps its name, place
    /// and material. A part whose body is gone leaves its 3D studies and stays in the
    /// project; every item on it is kept and "needs faces". New bodies become parts of
    /// `studies`. `crate::bodies::plan` lists all of it beforehand.
    ReplaceBodies {
        /// The new CAD file.
        step: StepFile,
        /// Every part made from the old file.
        parts: Vec<crate::bodies::BodyReplacement>,
        /// Bodies that become new parts.
        #[serde(default)]
        added: Vec<crate::bodies::NewBody>,
        /// 3D studies that get the new parts.
        #[serde(default)]
        studies: Vec<StudyId>,
        /// New edges for 2D sections of the parts, as in `ReplacePartGeometry`.
        #[serde(default)]
        sections: Vec<SectionEdges>,
    },
    /// Moves and turns a part to `placement` (measured from its place in the CAD file, not
    /// from where it is now); `None` puts it back. Coordinate systems, spin axes and
    /// material directions picked on the part follow it; typed values do not. Refused for a
    /// part with split lines or 2D sections.
    SetPartPlacement {
        /// The part.
        part: PartId,
        /// The new place.
        placement: Option<crate::placement::Placement>,
    },
    /// Sets all the parts of a study, the first one first. Several parts need a 3D study
    /// without split lines on its parts and without design studies.
    SetStudyParts {
        /// The study.
        study: StudyId,
        /// The parts.
        parts: Vec<PartId>,
    },
    /// Gives one part of a study its own material, or (`None`) the study's again. Stored in
    /// the study's material cell, so studies that share the cell share it.
    SetPartMaterial {
        /// The study.
        study: StudyId,
        /// The part.
        part: PartId,
        /// Its material.
        material: Option<MaterialId>,
        /// Its material directions; `None`: as they were, or the default ones.
        #[serde(default)]
        orientation: Option<OrientationSource>,
    },
    /// Sets the gap that counts as touching for a study (mm); `None`: the default
    /// (`crate::assembly::default_gap_limit`).
    SetGapLimit {
        /// The study.
        study: StudyId,
        /// The gap.
        gap_limit: Option<f64>,
    },
    /// Brings the automatic joints of a study up to date with a search made by the front
    /// end (`simplesim_mesh::joints`). See `crate::assembly` for what is kept.
    SetFoundJoints {
        /// The study.
        study: StudyId,
        /// What was found.
        found: crate::assembly::FoundJoints,
    },
    /// Adds a joint with picked faces.
    AddJoint {
        /// The study.
        study: StudyId,
        /// Name; empty: named after the parts.
        name: String,
        /// One side: faces of a part ([`Target::Faces`]); for shells and beams see
        /// `crate::assembly::joint_problem`.
        a: Target,
        /// The other side.
        b: Target,
        /// How it holds.
        kind: crate::assembly::JointKind,
        /// Its own gap that counts as touching (mm).
        #[serde(default)]
        gap_limit: Option<f64>,
    },
    /// Changes a joint. An automatic joint whose faces are changed becomes one made by hand.
    UpdateJoint {
        /// The joint.
        id: JointId,
        /// Name.
        name: String,
        /// One side, as in `AddJoint`.
        a: Target,
        /// The other side.
        b: Target,
        /// How it holds.
        kind: crate::assembly::JointKind,
        /// Its own gap that counts as touching (mm).
        #[serde(default)]
        gap_limit: Option<f64>,
    },
    /// Adds a connector to a 3D study.
    AddConnector {
        /// The study.
        study: StudyId,
        /// Name.
        name: String,
        /// What it is.
        kind: crate::assembly::ConnectorKind,
    },
    /// Changes a connector.
    UpdateConnector {
        /// The connector.
        id: ConnectorId,
        /// Name.
        name: String,
        /// What it is.
        kind: crate::assembly::ConnectorKind,
    },
    /// Adds a CAD file with surfaces only as a part calculated as a shell of all its faces,
    /// without a thickness, and the part to the given 3D studies. `step.bytes` is not
    /// serialized (as for `AddPart`).
    AddSurfacePart {
        /// Part name.
        name: String,
        /// The embedded CAD file.
        step: StepFile,
        /// The faces of the file.
        faces: Vec<Face>,
        /// Its CAD edges.
        #[serde(default)]
        edges: Vec<PartEdge>,
        /// 3D studies that get the part (may be empty).
        #[serde(default)]
        studies: Vec<StudyId>,
    },
    /// Calculates a part as a shell of these faces, or changes its shell (send all its
    /// faces). For a thin solid the shell is half the thickness below the picked faces. Items
    /// on faces and edges that are not in the shell lose them, and need faces or edges when
    /// none are left (`crate::shell::plan` lists them).
    SetPartShell {
        /// The part.
        part: PartId,
        /// The faces, with their thickness and position.
        faces: Vec<crate::shell::ShellFace>,
        /// The CAD edges of those faces; empty: not known, and not checked.
        #[serde(default)]
        edges: Vec<PartEdgeId>,
    },
    /// Calculates a part as a solid again. Refused for a file with surfaces only, and while a
    /// load or a joint made by hand needs the shell.
    SetPartSolid {
        /// The part.
        part: PartId,
    },
    /// Adds a frame of beams, drawn or read from the lines of a CAD file, and the frame to
    /// the given 3D studies. The caller numbers the points and beams.
    AddFrame {
        /// Name.
        name: String,
        /// Its points.
        points: Vec<crate::beams::BeamPoint>,
        /// Its beams.
        beams: Vec<crate::beams::Beam>,
        /// The CAD file, whose `step.bytes` is not serialized; `None`: drawn.
        #[serde(default)]
        source: Option<crate::beams::FrameSource>,
        /// 3D studies that get the frame (may be empty).
        #[serde(default)]
        studies: Vec<StudyId>,
    },
    /// Adds points and beams to a frame, with numbers that it does not have yet
    /// (`BeamFrame::next_point`, `next_beam`).
    AddBeams {
        /// The frame.
        frame: FrameId,
        /// New points (may be empty).
        points: Vec<crate::beams::BeamPoint>,
        /// New beams (may be empty).
        beams: Vec<crate::beams::Beam>,
    },
    /// Moves points of a frame. Beams of a CAD line that end there become drawn beams (see
    /// `crate::beams`).
    MoveBeamPoints {
        /// The frame.
        frame: FrameId,
        /// The points at their new places.
        points: Vec<crate::beams::BeamPoint>,
    },
    /// Changes beams, found by their numbers: section, direction, hinges, ends. Their `line`
    /// is ignored; beams that get other ends become drawn ones.
    UpdateBeams {
        /// The frame.
        frame: FrameId,
        /// The beams as they are now.
        beams: Vec<crate::beams::Beam>,
    },
    /// Deletes beams and points of a frame. Refused while a load, a fixture or a joint made
    /// by hand uses one, and for a point where another beam still ends.
    DeleteBeams {
        /// The frame.
        frame: FrameId,
        /// The beams.
        beams: Vec<BeamId>,
        /// The points.
        points: Vec<BeamPointId>,
    },
    /// Deletes a frame of beams and takes it out of the studies that have it. Joints that a
    /// search found on it go too. Refused while a fixture, a load, a joint made by hand or a
    /// design study uses its beams.
    DeleteFrame {
        /// The frame.
        frame: FrameId,
    },
    /// Replaces the CAD file of a frame by a changed one (see `crate::beams` for what is
    /// kept; `crate::beams::plan` lists what changes beforehand).
    ReplaceFrameFile {
        /// The frame.
        frame: FrameId,
        /// The new file, with the points and beams of its lines.
        file: crate::beams::NewFrameFile,
    },
    /// Sets the frames that a 3D study analyses, beside its parts.
    SetStudyFrames {
        /// The study.
        study: StudyId,
        /// The frames.
        frames: Vec<FrameId>,
    },
    /// Gives one frame of a study its own material, or (`None`) the study's again, as
    /// `SetPartMaterial` does for a part.
    SetFrameMaterial {
        /// The study.
        study: StudyId,
        /// The frame.
        frame: FrameId,
        /// Its material.
        material: Option<MaterialId>,
    },
    /// Adds a cross-section for beams.
    AddCrossSection {
        /// Name.
        name: String,
        /// Its kind and sizes.
        shape: crate::cross_section::SectionShape,
    },
    /// Changes the kind or sizes of a cross-section, for every beam that has it.
    UpdateCrossSection {
        /// The cross-section.
        id: CrossSectionId,
        /// Its kind and sizes now.
        shape: crate::cross_section::SectionShape,
    },
    /// Adds a fine model to a 3D study with one part and no connectors (see
    /// [`crate::fine_model`]). The study's own results stay up to date.
    AddFineModel {
        /// The study.
        study: StudyId,
        /// Name; empty: "Fine model 1", 2, ...
        name: String,
        /// The area it covers.
        area: crate::fine_model::FineBox,
        /// Its mesh; when left out: automatic size, high quality.
        #[serde(default)]
        mesh: crate::fine_model::FineMesh,
        /// Limit of the cut check as a fraction; when left out: 0.05.
        #[serde(default = "crate::fine_model::default_cut_limit")]
        cut_limit: f64,
    },
    /// Changes a fine model. Its results are out of date only when the area or the mesh
    /// changed; the study's own never are. Renamed alone with `Rename`; deleted with
    /// `Delete`.
    UpdateFineModel {
        /// The fine model.
        id: FineModelId,
        /// Name.
        name: String,
        /// The area it covers.
        area: crate::fine_model::FineBox,
        /// Its mesh.
        mesh: crate::fine_model::FineMesh,
        /// Limit of the cut check as a fraction.
        cut_limit: f64,
    },
    /// Replaces the report settings (title page texts, notes, plots).
    SetReportSettings {
        /// The new settings.
        settings: crate::report::ReportSettings,
    },
}

impl Command {
    /// The CAD file that the command brings into the project.
    pub fn cad_file(&self) -> Option<&StepFile> {
        match self {
            Self::AddPart { step, .. }
            | Self::ReplacePartGeometry { step, .. }
            | Self::AddBodies { step, .. }
            | Self::ReplaceBodies { step, .. }
            | Self::AddSurfacePart { step, .. } => Some(step),
            Self::AddFrame {
                source: Some(source),
                ..
            } => Some(&source.step),
            Self::ReplaceFrameFile { file, .. } => Some(&file.step),
            _ => None,
        }
    }

    /// Why a command read from JSON cannot be applied: it brings in a CAD file, and the
    /// contents of a file are never in the JSON, so the project could not be saved
    /// afterwards. `None` when it can. Every front end that reads commands from JSON asks
    /// this.
    pub fn refused_from_json(&self) -> Option<String> {
        self.cad_file().map(|step| {
            format!(
                "This command brings in the CAD file '{}', and the contents of a file cannot be \
                 given as JSON. Import the file itself instead.",
                step.file_name
            )
        })
    }

    /// The change of the splits this command makes, if it is a split command.
    pub(crate) fn split_change(&self) -> Option<crate::split::Change<'_>> {
        use crate::split::Change;
        Some(match self {
            Self::AddSplitLine {
                part,
                name,
                kind,
                divided,
            } => Change::AddLine(*part, name, kind, divided),
            Self::UpdateSplitLine { id, kind, divided } => Change::UpdateLine(*id, kind, divided),
            Self::DeleteSplitLine { id, divided } => Change::DeleteLine(*id, divided),
            Self::AddSplitPoint {
                section,
                name,
                place,
                divided,
            } => Change::AddPoint(*section, name, *place, divided),
            Self::UpdateSplitPoint { id, place, divided } => {
                Change::UpdatePoint(*id, *place, divided)
            }
            Self::DeleteSplitPoint { id, divided } => Change::DeletePoint(*id, divided),
            _ => return None,
        })
    }

    /// A plain-English label, e.g. "Add fixture 'Base'". Objects named by id only are
    /// shown as "item 12"; a session uses [`Command::describe_in`] to show real names.
    pub fn description(&self) -> String {
        self.describe_with(None)
    }

    /// Like [`Command::description`] but looks up names of objects in `project`.
    pub fn describe_in(&self, project: &Project) -> String {
        self.describe_with(Some(project))
    }

    fn describe_with(&self, p: Option<&Project>) -> String {
        let l = |id: u64| label(p, id);
        match self {
            Self::SetProjectName { name } => format!("Rename project to '{name}'"),
            Self::SetDisplayUnits { .. } => "Change display units".to_string(),
            Self::AddPart { name, .. } => format!("Add part '{name}'"),
            Self::ReplacePartGeometry { part, .. } => {
                format!("Replace the CAD file of {}", l(part.0))
            }
            Self::Rename { id, name } => format!("Rename {} to '{name}'", l(*id)),
            Self::Delete { id } => format!("Delete {}", l(*id)),
            Self::SetSuppressed { id, suppressed } => format!(
                "{} {}",
                if *suppressed { "Suppress" } else { "Restore" },
                l(*id)
            ),
            Self::AddFaceGroup { name, .. } => format!("Add face group '{name}'"),
            Self::SetFaceGroupFaces { id, .. } => format!("Change the faces of {}", l(id.0)),
            Self::AddMaterial { material } => format!("Add material '{}'", material.name),
            Self::UpdateMaterial { id, .. } => format!("Change {}", l(id.0)),
            Self::NewStudy { name, .. } | Self::NewStudy2d { name, .. } => {
                format!("Add study '{name}'")
            }
            Self::SetStudyDimension { study, .. } => {
                format!("Change the dimension of {}", l(study.0))
            }
            Self::SetStudyPart { study, .. } => format!("Change the part of {}", l(study.0)),
            Self::SetStudyMaterial { study, .. } => {
                format!("Change the material of {}", l(study.0))
            }
            Self::SetMeshSettings { study, .. } => {
                format!("Change the mesh settings of {}", l(study.0))
            }
            Self::SetSolverSettings { study, .. } => {
                format!("Change the solver settings of {}", l(study.0))
            }
            Self::SetMaterialOrientation { cell, .. } => {
                format!("Change the material direction of {}", l(cell.0))
            }
            Self::AddFixture { name, .. } => format!("Add fixture '{name}'"),
            Self::UpdateFixture { id, .. } => format!("Change {}", l(id.0)),
            Self::AddLoad { name, .. } => format!("Add load '{name}'"),
            Self::UpdateLoad { id, .. } => format!("Change {}", l(id.0)),
            Self::AddSection { name, .. } => format!("Add section '{name}'"),
            Self::UpdateSection { id, .. } => format!("Change {}", l(id.0)),
            Self::AddEdgeGroup { name, .. } => format!("Add edge group '{name}'"),
            Self::SetEdgeGroupEdges { id, .. } => format!("Change the edges of {}", l(id.0)),
            Self::LinkCell {
                from_study,
                to_study,
                cell,
            } => format!(
                "Link the {} of {} to {}",
                cell.noun(),
                l(from_study.0),
                l(to_study.0)
            ),
            Self::CopyCell {
                from_study,
                to_study,
                cell,
            } => format!(
                "Copy the {} of {} to {}",
                cell.noun(),
                l(from_study.0),
                l(to_study.0)
            ),
            Self::DuplicateStudy { study, name } => {
                format!("Duplicate {} as '{name}'", l(study.0))
            }
            Self::UnlinkCell { study, cell } => {
                format!("Unlink the {} of {}", cell.noun(), l(study.0))
            }
            Self::AddCoordinateSystem { name, .. } => {
                format!("Add coordinate system '{name}'")
            }
            Self::UpdateCoordinateSystem { id, .. } => format!("Change {}", l(id.0)),
            Self::AddDesignStudy { name, .. } => format!("Add design study '{name}'"),
            Self::UpdateDesignStudy { id, .. } => format!("Change {}", l(id.0)),
            Self::RecordDesignRow { id, index, .. } => {
                format!("Record run {} of {}", index + 1, l(id.0))
            }
            Self::ClearDesignTable { id } => format!("Clear the table of {}", l(id.0)),
            Self::SetAdaptiveMeshing { study, adaptive } => match adaptive {
                Some(_) => format!("Set adaptive meshing of {}", l(study.0)),
                None => format!("Turn off adaptive meshing of {}", l(study.0)),
            },
            Self::SetDesignStudyAdaptive { id, on } => format!(
                "Turn {} adaptive meshing in each run of {}",
                if *on { "on" } else { "off" },
                l(id.0)
            ),
            Self::AddSplitLine { name, .. } => format!("Add split line '{name}'"),
            Self::AddSplitPoint { name, .. } => format!("Add split point '{name}'"),
            Self::UpdateSplitLine { id, .. } | Self::UpdateSplitPoint { id, .. } => {
                format!("Change {}", l(id.0))
            }
            Self::DeleteSplitLine { id, .. } | Self::DeleteSplitPoint { id, .. } => {
                format!("Delete {}", l(id.0))
            }
            Self::AddBodies { bodies, .. } => match bodies.as_slice() {
                [one] => format!("Add part '{}'", one.name),
                many => format!("Add {} parts", many.len()),
            },
            Self::ReplaceBodies { step, .. } => {
                format!("Replace the CAD file by '{}'", step.file_name)
            }
            Self::SetPartPlacement { part, placement } => match placement {
                Some(_) => format!("Move {}", l(part.0)),
                None => format!("Put {} back at its CAD position", l(part.0)),
            },
            Self::SetStudyParts { study, .. } => format!("Change the parts of {}", l(study.0)),
            Self::SetPartMaterial { part, .. } => {
                format!("Change the material of {}", l(part.0))
            }
            Self::SetGapLimit { study, .. } => {
                format!("Change the gap that counts as touching in {}", l(study.0))
            }
            Self::SetFoundJoints { study, .. } => format!("Find the joints of {}", l(study.0)),
            Self::AddJoint { name, .. } if name.trim().is_empty() => "Add joint".to_string(),
            Self::AddJoint { name, .. } => format!("Add joint '{name}'"),
            Self::AddConnector { name, kind, .. } => format!("Add {} '{name}'", kind.noun()),
            Self::UpdateJoint { id, .. } => format!("Change {}", l(id.0)),
            Self::UpdateConnector { id, .. } => format!("Change {}", l(id.0)),
            Self::AddSurfacePart { name, .. } => format!("Add part '{name}'"),
            Self::SetPartShell { part, .. } => format!("Set the shell of {}", l(part.0)),
            Self::SetPartSolid { part } => format!("Calculate {} as a solid", l(part.0)),
            Self::AddFrame { name, .. } => format!("Add beams '{name}'"),
            Self::AddBeams {
                frame,
                points,
                beams,
            } => format!(
                "Add {} to {}",
                beams_and_points(beams.len(), points.len()),
                l(frame.0)
            ),
            Self::MoveBeamPoints { frame, points } => format!(
                "Move {} of {}",
                beams_and_points(0, points.len()),
                l(frame.0)
            ),
            Self::UpdateBeams { frame, beams } => format!(
                "Change {} of {}",
                beams_and_points(beams.len(), 0),
                l(frame.0)
            ),
            Self::DeleteFrame { frame } => format!("Delete {}", l(frame.0)),
            Self::DeleteBeams {
                frame,
                beams,
                points,
            } => format!(
                "Delete {} of {}",
                beams_and_points(beams.len(), points.len()),
                l(frame.0)
            ),
            Self::ReplaceFrameFile { frame, .. } => {
                format!("Replace the CAD file of {}", l(frame.0))
            }
            Self::SetStudyFrames { study, .. } => format!("Change the beams of {}", l(study.0)),
            Self::SetFrameMaterial { frame, .. } => {
                format!("Change the material of {}", l(frame.0))
            }
            Self::AddCrossSection { name, .. } => format!("Add cross-section '{name}'"),
            Self::UpdateCrossSection { id, .. } => format!("Change {}", l(id.0)),
            Self::AddFineModel { name, .. } if name.trim().is_empty() => {
                "Add fine model".to_string()
            }
            Self::AddFineModel { name, .. } => format!("Add fine model '{name}'"),
            Self::UpdateFineModel { id, .. } => format!("Change {}", l(id.0)),
            Self::SetReportSettings { .. } => "Change the report settings".to_string(),
        }
    }
}

/// "1 beam and 2 points"; a kind without any is left out unless both are.
fn beams_and_points(beams: usize, points: usize) -> String {
    let count = |n: usize, one: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    };
    match (beams, points) {
        (b, 0) => count(b, "beam"),
        (0, p) => count(p, "point"),
        (b, p) => format!("{} and {}", count(b, "beam"), count(p, "point")),
    }
}

// ---------------------------------------------------------------------------------
// Looking things up by global id.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Part,
    FaceGroup,
    Material,
    MaterialCell,
    MeshCell,
    FixtureCell,
    LoadCell,
    Section,
    EdgeGroup,
    Study,
    Fixture,
    Load,
    CoordinateSystem,
    DesignStudy,
    SplitLine,
    SplitPoint,
    Joint,
    Connector,
    Frame,
    CrossSection,
    FineModel,
}

impl Kind {
    fn noun(self) -> &'static str {
        match self {
            Self::Part => "part",
            Self::FaceGroup => "face group",
            Self::Material => "material",
            Self::MaterialCell => "material cell",
            Self::MeshCell => "mesh cell",
            Self::FixtureCell => "fixture cell",
            Self::LoadCell => "load cell",
            Self::Section => "section",
            Self::EdgeGroup => "edge group",
            Self::Study => "study",
            Self::Fixture => "fixture",
            Self::Load => "load",
            Self::CoordinateSystem => "coordinate system",
            Self::DesignStudy => "design study",
            Self::SplitLine => "split line",
            Self::SplitPoint => "split point",
            Self::Joint => "joint",
            Self::Connector => "connector",
            Self::Frame => "beams",
            Self::CrossSection => "cross-section",
            Self::FineModel => "fine model",
        }
    }
}

fn find_object(p: &Project, id: u64) -> Option<(Kind, String)> {
    macro_rules! find {
        ($f:ident, $k:expr) => {
            if let Some(o) = p.$f.iter().find(|o| o.id.0 == id) {
                return Some(($k, o.name.clone()));
            }
        };
    }
    find!(parts, Kind::Part);
    find!(face_groups, Kind::FaceGroup);
    find!(materials, Kind::Material);
    find!(material_cells, Kind::MaterialCell);
    find!(mesh_cells, Kind::MeshCell);
    find!(fixture_cells, Kind::FixtureCell);
    find!(load_cells, Kind::LoadCell);
    find!(sections, Kind::Section);
    find!(edge_groups, Kind::EdgeGroup);
    find!(studies, Kind::Study);
    find!(coordinate_systems, Kind::CoordinateSystem);
    find!(design_studies, Kind::DesignStudy);
    find!(frames, Kind::Frame);
    find!(cross_sections, Kind::CrossSection);
    for c in &p.fixture_cells {
        if let Some(f) = c.fixtures.iter().find(|f| f.id.0 == id) {
            return Some((Kind::Fixture, f.name.clone()));
        }
    }
    for c in &p.load_cells {
        if let Some(l) = c.loads.iter().find(|l| l.id.0 == id) {
            return Some((Kind::Load, l.name.clone()));
        }
    }
    if let Some((_, j)) = p.joint(JointId(id)) {
        return Some((Kind::Joint, j.name.clone()));
    }
    if let Some((_, c)) = p.connector(ConnectorId(id)) {
        return Some((Kind::Connector, c.name.clone()));
    }
    if let Some((_, f)) = p.fine_model(FineModelId(id)) {
        return Some((Kind::FineModel, f.name.clone()));
    }
    if let Some((_, s)) = p.split_line(SplitId(id)) {
        return Some((Kind::SplitLine, s.name.clone()));
    }
    if let Some((_, s)) = p.split_point(SplitId(id)) {
        return Some((Kind::SplitPoint, s.name.clone()));
    }
    None
}

/// "study 'Static 1'", or "item 12" when the project is not available.
fn label(p: Option<&Project>, id: u64) -> String {
    match p.and_then(|p| find_object(p, id)) {
        Some((k, name)) => format!("{} '{}'", k.noun(), name),
        None => format!("item {id}"),
    }
}

fn not_found(kind: &'static str, id: u64) -> CommandError {
    CommandError::NotFound { kind, id }
}

fn study(p: &Project, id: StudyId) -> Result<&Study, CommandError> {
    p.study(id).ok_or_else(|| not_found("study", id.0))
}

fn study_mut(p: &mut Project, id: StudyId) -> Result<&mut Study, CommandError> {
    p.study_mut(id).ok_or_else(|| not_found("study", id.0))
}

// ---------------------------------------------------------------------------------
// Which studies are affected by a change.

pub(crate) fn studies_with(p: &Project, f: impl Fn(&Study) -> bool) -> Vec<StudyId> {
    p.studies.iter().filter(|s| f(s)).map(|s| s.id).collect()
}

/// Whether a material cell uses a material, for the whole study or for one part or frame.
fn cell_has_material(c: &crate::model::MaterialCell, id: MaterialId) -> bool {
    c.material == Some(id)
        || c.own.iter().any(|o| o.material == id)
        || c.own_frames.iter().any(|o| o.material == id)
}

/// Every target used by the study's fixtures, loads and mesh controls.
fn study_targets<'a>(p: &'a Project, s: &'a Study) -> Vec<&'a Target> {
    let mut out = Vec::new();
    if let Some(c) = p.fixture_cell(s.fixture_cell) {
        out.extend(c.fixtures.iter().map(|f| &f.target));
    }
    if let Some(c) = p.load_cell(s.load_cell) {
        out.extend(c.loads.iter().map(|l| &l.target));
    }
    if let Some(c) = p.mesh_cell(s.mesh_cell) {
        for m in &c.settings.controls {
            if let MeshRegion::Target { target } = &m.region {
                out.push(target);
            }
        }
    }
    out.extend(s.assembly.joints.iter().flat_map(|j| [&j.a, &j.b]));
    out.extend(s.assembly.connectors.iter().flat_map(|c| c.kind.targets()));
    out
}

fn studies_using_target(p: &Project, pred: impl Fn(&Target) -> bool) -> Vec<StudyId> {
    studies_with(p, |s| study_targets(p, s).into_iter().any(&pred))
}

/// Every target in the project with a description of who owns it.
pub(crate) fn all_targets(p: &Project) -> Vec<(String, &Target)> {
    let mut out = Vec::new();
    for c in &p.fixture_cells {
        for f in &c.fixtures {
            out.push((format!("fixture '{}'", f.name), &f.target));
        }
    }
    for c in &p.load_cells {
        for l in &c.loads {
            out.push((format!("load '{}'", l.name), &l.target));
        }
    }
    for c in &p.mesh_cells {
        for m in &c.settings.controls {
            if let MeshRegion::Target { target } = &m.region {
                out.push((format!("a mesh control in '{}'", c.name), target));
            }
        }
    }
    for s in &p.studies {
        for j in &s.assembly.joints {
            out.extend([&j.a, &j.b].map(|t| (format!("joint '{}'", j.name), t)));
        }
        for c in &s.assembly.connectors {
            let targets = c.kind.targets();
            out.extend(
                targets
                    .into_iter()
                    .map(|t| (format!("connector '{}'", c.name), t)),
            );
        }
    }
    out
}

fn cell_users(p: &Project, kind: CellKind, raw: u64) -> Vec<StudyId> {
    studies_with(p, |s| match kind {
        CellKind::Geometry => s.has_part(PartId(raw)),
        CellKind::Material => s.material_cell.0 == raw,
        CellKind::Mesh => s.mesh_cell.0 == raw,
        CellKind::Fixtures => s.fixture_cell.0 == raw,
        CellKind::Loads => s.load_cell.0 == raw,
    })
}

fn study_cell(s: &Study, kind: CellKind) -> Option<u64> {
    match kind {
        CellKind::Geometry => s.part.map(|p| p.0),
        CellKind::Material => Some(s.material_cell.0),
        CellKind::Mesh => Some(s.mesh_cell.0),
        CellKind::Fixtures => Some(s.fixture_cell.0),
        CellKind::Loads => Some(s.load_cell.0),
    }
}

// ---------------------------------------------------------------------------------
// Applying commands.

#[derive(Default)]
pub(crate) struct Effects {
    pub(crate) created: Vec<u64>,
    pub(crate) touched: Vec<StudyId>,
    /// See [`Outcome::notes`].
    pub(crate) notes: Vec<String>,
}

/// Applies `cmd` to `p`. On `Err` the caller discards `p` (the session works on a copy).
pub(crate) fn apply_command(p: &mut Project, cmd: &Command) -> Result<Outcome, CommandError> {
    let mut fx = Effects::default();
    // Looked up before a split or fine model is gone, so the undo menu can name it.
    let deleted = match cmd {
        Command::DeleteSplitLine { .. } | Command::DeleteSplitPoint { .. } => true,
        Command::Delete { id } => p.fine_model(FineModelId(*id)).is_some(),
        Command::DeleteFrame { .. } => true,
        _ => false,
    }
    .then(|| cmd.describe_in(p));
    run(p, cmd, &mut fx)?;
    // A whole face or edge that is split means all its pieces.
    crate::split::normalise(p);
    crate::assembly::tidy(p);
    // Keep the recorded link directions in step with what is shared now. `LinkCell`
    // already recorded its own direction in `run`.
    crate::links::reconcile(p);
    for id in &fx.touched {
        if let Some(s) = p.study_mut(*id) {
            s.status = StudyStatus::NeedsReRun;
        }
    }
    Ok(Outcome {
        created: fx.created,
        description: deleted.unwrap_or_else(|| cmd.describe_in(p)),
        notes: fx.notes,
    })
}

fn run(p: &mut Project, cmd: &Command, fx: &mut Effects) -> Result<(), CommandError> {
    match cmd {
        Command::SetProjectName { name } => p.name = name.clone(),
        Command::SetDisplayUnits { units } => p.display_units = *units,
        Command::AddPart {
            name,
            step,
            faces,
            edges,
        } => {
            let id = PartId(p.allocate_id());
            p.parts.push(Part {
                id,
                name: name.clone(),
                step: step.clone(),
                faces: Arc::new(faces.clone()),
                edges: Arc::new(edges.clone()),
                split_lines: Vec::new(),
                division: None,
                body: None,
                placement: None,
                file_geometry: None,
                shell: None,
            });
            fx.created.push(id.0);
        }
        Command::ReplacePartGeometry {
            part,
            step,
            faces,
            edges,
            sections,
        } => {
            fx.touched = crate::reimport::replace_part_geometry(
                p,
                *part,
                step,
                None,
                (faces, edges),
                sections,
            )?;
        }
        Command::Rename { id, name } => rename(p, *id, name)?,
        Command::Delete { id } => delete(p, *id, fx)?,
        Command::SetSuppressed { id, suppressed } => set_suppressed(p, *id, *suppressed, fx)?,
        Command::AddFaceGroup { name, part, faces } => {
            let id = FaceGroupId(p.allocate_id());
            p.face_groups.push(FaceGroup {
                id,
                name: name.clone(),
                part: *part,
                faces: faces.clone(),
            });
            fx.created.push(id.0);
        }
        Command::SetFaceGroupFaces { id, faces } => {
            p.face_group_mut(*id)
                .ok_or_else(|| not_found("face group", id.0))?
                .faces = faces.clone();
            let g = *id;
            fx.touched = studies_using_target(
                p,
                |t| matches!(t, Target::FaceGroup { group } if *group == g),
            );
        }
        Command::AddMaterial { material } => {
            let id = MaterialId(p.allocate_id());
            let mut m = material.clone();
            m.id = id;
            m.keep_in_step();
            p.materials.push(m);
            fx.created.push(id.0);
        }
        Command::UpdateMaterial { id, material } => {
            let m = p
                .material_mut(*id)
                .ok_or_else(|| not_found("material", id.0))?;
            *m = Material {
                id: *id,
                ..material.clone()
            };
            m.keep_in_step();
            let mid = *id;
            fx.touched = studies_with(p, |s| {
                p.material_cell(s.material_cell)
                    .is_some_and(|c| cell_has_material(c, mid))
                    || s.assembly
                        .connectors
                        .iter()
                        .any(|c| c.kind.material() == Some(mid))
            });
        }
        Command::NewStudy {
            name,
            dimension,
            part,
            section,
        } => new_study(p, name, *dimension, *part, *section, fx),
        Command::NewStudy2d {
            name,
            dimension,
            part,
            section_name,
            source,
            axes,
            axis,
            edges,
        } => {
            if !dimension.is_2d() {
                return Err(CommandError::Rejected(
                    "A 2D study needs a 2D type: plane stress, plane strain or axisymmetric."
                        .into(),
                ));
            }
            if p.part(*part).is_none() {
                return Err(not_found("part", part.0));
            }
            let sec = SectionId(p.allocate_id());
            p.sections.push(Section {
                id: sec,
                name: section_name.clone(),
                part: *part,
                source: source.clone(),
                axes: *axes,
                axis: *axis,
                edges: Arc::new(edges.clone()),
                split_points: Vec::new(),
                division: None,
            });
            fx.created.push(sec.0);
            new_study(p, name, *dimension, Some(*part), Some(sec), fx);
        }
        Command::SetStudyDimension {
            study: sid,
            dimension,
            section,
        } => {
            let s = study_mut(p, *sid)?;
            s.dimension = *dimension;
            s.section = *section;
            fx.touched.push(*sid);
        }
        Command::SetStudyPart { study: sid, part } => {
            let s = study_mut(p, *sid)?;
            s.part = *part;
            s.assembly.more_parts.clear();
            fx.touched.push(*sid);
        }
        Command::SetStudyMaterial {
            study: sid,
            material,
        } => {
            let s = study(p, *sid)?;
            let (cell, items) = (s.material_cell, s.items());
            let only = items.first().copied().filter(|_| items.len() == 1);
            let c = p
                .material_cell_mut(cell)
                .ok_or_else(|| not_found("material cell", cell.0))?;
            c.material = *material;
            // The one part (or frame) of a study takes the study's material, also when it had its own
            // from an assembly.
            c.own.retain(|o| Some(StudyItem::Part(o.part)) != only);
            c.own_frames
                .retain(|o| Some(StudyItem::Frame(o.frame)) != only);
            fx.touched = cell_users(p, CellKind::Material, cell.0);
        }
        Command::SetSolverSettings {
            study: sid,
            settings,
        } => {
            study_mut(p, *sid)?.solver_settings = settings.clone();
            fx.touched.push(*sid);
        }
        Command::SetMaterialOrientation { cell, orientation } => {
            if p.material_cell(*cell).is_none() {
                return Err(not_found("material cell", cell.0));
            }
            let resolved = crate::orthotropic::resolve_orientation(p, orientation)
                .map_err(CommandError::Rejected)?;
            if let Some(c) = p.material_cell_mut(*cell) {
                c.orientation = resolved;
            }
            // Only an orthotropic material's results depend on the directions (the same
            // rule as `study_inputs_hash`), so only then do the studies need a re-run.
            if cell_is_orthotropic(p, *cell) {
                fx.touched = cell_users(p, CellKind::Material, cell.0);
            }
        }
        Command::SetMeshSettings {
            study: sid,
            settings,
        } => {
            let cell = study(p, *sid)?.mesh_cell;
            let c = p
                .mesh_cell_mut(cell)
                .ok_or_else(|| not_found("mesh cell", cell.0))?;
            if settings.adaptive.is_some() && settings.draft_shells {
                return Err(CommandError::Rejected(
                    crate::adaptive::NO_DRAFT_SHELLS.into(),
                ));
            }
            c.settings = settings.clone();
            fx.touched = cell_users(p, CellKind::Mesh, cell.0);
        }
        Command::AddFixture {
            study: sid,
            name,
            target,
            kind,
        } => {
            let cell = study(p, *sid)?.fixture_cell;
            let id = FixtureId(p.allocate_id());
            let c = p
                .fixture_cell_mut(cell)
                .ok_or_else(|| not_found("fixture cell", cell.0))?;
            c.fixtures.push(Fixture {
                id,
                name: name.clone(),
                suppressed: false,
                target: target.clone(),
                kind: kind.clone(),
            });
            fx.created.push(id.0);
            fx.touched = cell_users(p, CellKind::Fixtures, cell.0);
        }
        Command::UpdateFixture {
            id,
            name,
            target,
            kind,
        } => {
            let mut cell = None;
            for c in &mut p.fixture_cells {
                if let Some(f) = c.fixtures.iter_mut().find(|f| f.id == *id) {
                    f.name = name.clone();
                    f.target = target.clone();
                    f.kind = kind.clone();
                    cell = Some(c.id);
                }
            }
            let cell = cell.ok_or_else(|| not_found("fixture", id.0))?;
            fx.touched = cell_users(p, CellKind::Fixtures, cell.0);
        }
        Command::AddLoad {
            study: sid,
            name,
            target,
            kind,
        } => {
            let cell = study(p, *sid)?.load_cell;
            let id = LoadId(p.allocate_id());
            let c = p
                .load_cell_mut(cell)
                .ok_or_else(|| not_found("load cell", cell.0))?;
            c.loads.push(Load {
                id,
                name: name.clone(),
                suppressed: false,
                target: target.clone(),
                kind: kind.clone(),
            });
            fx.created.push(id.0);
            fx.touched = cell_users(p, CellKind::Loads, cell.0);
        }
        Command::UpdateLoad {
            id,
            name,
            target,
            kind,
        } => {
            let mut cell = None;
            for c in &mut p.load_cells {
                if let Some(l) = c.loads.iter_mut().find(|l| l.id == *id) {
                    l.name = name.clone();
                    l.target = target.clone();
                    l.kind = kind.clone();
                    cell = Some(c.id);
                }
            }
            let cell = cell.ok_or_else(|| not_found("load", id.0))?;
            fx.touched = cell_users(p, CellKind::Loads, cell.0);
        }
        Command::AddSection {
            name,
            part,
            source,
            axes,
            axis,
            edges,
        } => {
            let id = SectionId(p.allocate_id());
            p.sections.push(Section {
                id,
                name: name.clone(),
                part: *part,
                source: source.clone(),
                axes: *axes,
                axis: *axis,
                edges: Arc::new(edges.clone()),
                split_points: Vec::new(),
                division: None,
            });
            fx.created.push(id.0);
        }
        Command::UpdateSection {
            id,
            source,
            axes,
            axis,
            edges,
        } => {
            crate::split::update_section_edges(p, *id, edges)?;
            let s = p
                .section_mut(*id)
                .ok_or_else(|| not_found("section", id.0))?;
            s.source = source.clone();
            s.axes = *axes;
            s.axis = *axis;
            let sid = *id;
            fx.touched = studies_with(p, |s| s.section == Some(sid));
        }
        Command::AddEdgeGroup {
            name,
            section,
            edges,
        } => {
            let id = EdgeGroupId(p.allocate_id());
            p.edge_groups.push(EdgeGroup {
                id,
                name: name.clone(),
                section: *section,
                edges: edges.clone(),
            });
            fx.created.push(id.0);
        }
        Command::SetEdgeGroupEdges { id, edges } => {
            p.edge_group_mut(*id)
                .ok_or_else(|| not_found("edge group", id.0))?
                .edges = edges.clone();
            let g = *id;
            fx.touched = studies_using_target(
                p,
                |t| matches!(t, Target::EdgeGroup { group } if *group == g),
            );
        }
        Command::LinkCell {
            from_study,
            to_study,
            cell,
        } => {
            two_different(*from_study, *to_study, "link")?;
            study(p, *from_study)?;
            let old = study_cell(study(p, *to_study)?, *cell);
            crate::cells::link_check(p, *from_study, *to_study, *cell)
                .map_err(CommandError::Rejected)?;
            crate::cells::apply_link(p, *from_study, *to_study, *cell);
            prune_cell(p, *cell, old);
            crate::links::record(p, *from_study, *to_study, *cell);
            fx.touched.push(*to_study);
        }
        Command::CopyCell {
            from_study,
            to_study,
            cell,
        } => {
            two_different(*from_study, *to_study, "copy")?;
            study(p, *from_study)?;
            let old = study_cell(study(p, *to_study)?, *cell);
            crate::cells::link_check(p, *from_study, *to_study, *cell)
                .map_err(CommandError::Rejected)?;
            let new = copy_cell(p, *from_study, *cell, fx)?;
            assign_cell(p, *to_study, *cell, Some(new))?;
            prune_cell(p, *cell, old);
            fx.touched.push(*to_study);
        }
        Command::DuplicateStudy { study: sid, name } => {
            if name.trim().is_empty() {
                return Err(CommandError::Rejected("Give the new study a name.".into()));
            }
            let src = study(p, *sid)?.clone();
            let id = StudyId(p.allocate_id());
            fx.created.push(id.0);
            let material_cell = MaterialCellId(copy_cell(p, *sid, CellKind::Material, fx)?);
            let mesh_cell = MeshCellId(copy_cell(p, *sid, CellKind::Mesh, fx)?);
            let fixture_cell = FixtureCellId(copy_cell(p, *sid, CellKind::Fixtures, fx)?);
            let load_cell = LoadCellId(copy_cell(p, *sid, CellKind::Loads, fx)?);
            let mut assembly = src.assembly.clone();
            for j in &mut assembly.joints {
                j.id = JointId(p.allocate_id());
                fx.created.push(j.id.0);
            }
            for c in &mut assembly.connectors {
                c.id = ConnectorId(p.allocate_id());
                fx.created.push(c.id.0);
            }
            let mut fine_models = src.fine_models.clone();
            for f in &mut fine_models {
                f.id = FineModelId(p.allocate_id());
                fx.created.push(f.id.0);
            }
            p.studies.push(Study {
                id,
                name: name.clone(),
                material_cell,
                mesh_cell,
                fixture_cell,
                load_cell,
                status: StudyStatus::NeedsReRun,
                assembly,
                fine_models,
                ..src
            });
        }
        Command::UnlinkCell { study: sid, cell } => {
            let raw = study_cell(study(p, *sid)?, *cell).ok_or(CommandError::NotLinked)?;
            let shared = *cell != CellKind::Geometry && cell_users(p, *cell, raw).len() > 1;
            if !shared {
                return Err(CommandError::NotLinked);
            }
            let new = copy_cell(p, *sid, *cell, fx)?;
            assign_cell(p, *sid, *cell, Some(new))?;
            fx.touched.push(*sid);
        }
        Command::AddCoordinateSystem { name, definition } => {
            let frame = crate::coords::resolve(p, definition).map_err(CommandError::Rejected)?;
            let id = CsId(p.allocate_id());
            p.coordinate_systems.push(crate::coords::CoordinateSystem {
                id,
                name: name.clone(),
                definition: definition.clone(),
                frame,
            });
            fx.created.push(id.0);
        }
        Command::UpdateCoordinateSystem { id, definition } => {
            if p.coordinate_system(*id).is_none() {
                return Err(not_found("coordinate system", id.0));
            }
            let frame = crate::coords::resolve(p, definition).map_err(CommandError::Rejected)?;
            if let Some(c) = p.coordinate_system_mut(*id) {
                c.definition = definition.clone();
                c.frame = frame;
            }
            fx.touched = studies_using_system(p, *id);
        }
        Command::AddDesignStudy {
            name,
            study: sid,
            parameter,
            values,
        } => {
            study(p, *sid)?;
            check_design(name, parameter, values)?;
            let id = DesignStudyId(p.allocate_id());
            p.design_studies.push(crate::design::DesignStudy {
                id,
                name: name.clone(),
                study: *sid,
                parameter: parameter.clone(),
                values: values.clone(),
                table: crate::design::empty_table(values),
                adaptive_in_each_run: true,
            });
            fx.created.push(id.0);
        }
        Command::UpdateDesignStudy {
            id,
            study: sid,
            parameter,
            values,
        } => {
            study(p, *sid)?;
            let name = p
                .design_study(*id)
                .ok_or_else(|| not_found("design study", id.0))?
                .name
                .clone();
            check_design(&name, parameter, values)?;
            if let Some(d) = p.design_study_mut(*id) {
                d.study = *sid;
                d.parameter = parameter.clone();
                d.values = values.clone();
                d.table = crate::design::empty_table(values);
            }
        }
        Command::RecordDesignRow { id, index, row } => {
            let d = p
                .design_study_mut(*id)
                .ok_or_else(|| not_found("design study", id.0))?;
            let (name, rows) = (d.name.clone(), d.table.len());
            let slot = d.table.get_mut(*index).ok_or_else(|| {
                CommandError::Rejected(format!(
                    "Design study '{name}' has no run {} (it has {rows}).",
                    index + 1
                ))
            })?;
            if slot.value != row.value {
                return Err(CommandError::Rejected(format!(
                    "Run {} of design study '{name}' is for another value.",
                    index + 1
                )));
            }
            *slot = row.clone();
        }
        Command::ClearDesignTable { id } => {
            let d = p
                .design_study_mut(*id)
                .ok_or_else(|| not_found("design study", id.0))?;
            d.table = crate::design::empty_table(&d.values);
        }
        Command::SetAdaptiveMeshing {
            study: sid,
            adaptive,
        } => {
            let cell = study(p, *sid)?.mesh_cell;
            let c = p
                .mesh_cell_mut(cell)
                .ok_or_else(|| not_found("mesh cell", cell.0))?;
            if c.settings.adaptive.is_none() && adaptive.is_some() {
                c.settings.element = ElementOrder::Quadratic;
                c.settings.draft_shells = false;
            }
            c.settings.adaptive = *adaptive;
            fx.touched = cell_users(p, CellKind::Mesh, cell.0);
        }
        Command::SetDesignStudyAdaptive { id, on } => {
            let d = p
                .design_study(*id)
                .ok_or_else(|| not_found("design study", id.0))?;
            let used = p
                .study(d.study)
                .and_then(|s| p.mesh_cell(s.mesh_cell))
                .is_some_and(|c| c.settings.adaptive.is_some());
            if let Some(d) = p.design_study_mut(*id)
                && d.adaptive_in_each_run != *on
            {
                d.adaptive_in_each_run = *on;
                if used {
                    d.table = crate::design::empty_table(&d.values);
                }
            }
        }
        Command::AddSplitLine { .. }
        | Command::UpdateSplitLine { .. }
        | Command::DeleteSplitLine { .. }
        | Command::AddSplitPoint { .. }
        | Command::UpdateSplitPoint { .. }
        | Command::DeleteSplitPoint { .. } => {
            if let Some(change) = cmd.split_change() {
                crate::split::apply(p, &change, fx)?;
            }
        }
        Command::AddBodies {
            step,
            bodies,
            studies,
        } => {
            if bodies.is_empty() {
                return Err(CommandError::Rejected("Tick at least one part.".into()));
            }
            crate::bodies::add(p, step, bodies, studies, fx)?;
        }
        Command::ReplaceBodies {
            step,
            parts,
            added,
            studies,
            sections,
        } => crate::bodies::replace(p, step, parts, added, studies, sections, fx)?,
        Command::SetPartPlacement { part, placement } => {
            crate::assembly::set_placement(p, *part, placement.as_ref(), fx)?;
        }
        Command::SetStudyParts { study: sid, parts } => {
            crate::assembly::set_parts(p, *sid, parts)?;
            fx.touched.push(*sid);
        }
        Command::SetPartMaterial {
            study: sid,
            part,
            material,
            orientation,
        } => {
            let s = study(p, *sid)?;
            let cell = s.material_cell;
            if !s.has_part(*part) {
                return Err(CommandError::Rejected(format!(
                    "Part '{}' is not in study '{}'.",
                    p.part_name(*part),
                    s.name
                )));
            }
            let direction = match orientation {
                Some(o) => Some(
                    crate::orthotropic::resolve_orientation(p, o)
                        .map_err(CommandError::Rejected)?,
                ),
                None => None,
            };
            let c = p
                .material_cell_mut(cell)
                .ok_or_else(|| not_found("material cell", cell.0))?;
            let old = c.own.iter().position(|o| o.part == *part);
            match (material, old) {
                (None, Some(i)) => {
                    c.own.remove(i);
                }
                (None, None) => {}
                (Some(m), Some(i)) => {
                    c.own[i].material = *m;
                    if let Some(d) = direction {
                        c.own[i].orientation = d;
                    }
                }
                (Some(m), None) => c.own.push(PartMaterial {
                    part: *part,
                    material: *m,
                    orientation: direction.unwrap_or_default(),
                }),
            }
            fx.touched = cell_users(p, CellKind::Material, cell.0);
        }
        Command::SetGapLimit {
            study: sid,
            gap_limit,
        } => {
            study_mut(p, *sid)?.assembly.gap_limit = *gap_limit;
            fx.touched.push(*sid);
        }
        Command::SetFoundJoints { study: sid, found } => {
            crate::assembly::set_found(p, *sid, found, fx)?;
        }
        Command::AddJoint {
            study: sid,
            name,
            a,
            b,
            kind,
            gap_limit,
        } => crate::assembly::add_joint(p, *sid, name, (a, b), *kind, *gap_limit, fx)?,
        Command::UpdateJoint {
            id,
            name,
            a,
            b,
            kind,
            gap_limit,
        } => crate::assembly::update_joint(p, *id, name, (a, b), *kind, *gap_limit, fx)?,
        Command::AddConnector {
            study: sid,
            name,
            kind,
        } => crate::assembly::add_connector(p, *sid, name, kind, fx)?,
        Command::UpdateConnector { id, name, kind } => {
            crate::assembly::update_connector(p, *id, name, kind, fx)?;
        }
        Command::AddSurfacePart {
            name,
            step,
            faces,
            edges,
            studies,
        } => crate::shell::add_surface_part(p, name, step, (faces, edges), studies, fx)?,
        Command::SetPartShell { part, faces, edges } => {
            fx.notes = crate::shell::set(p, *part, faces, edges, fx)?;
        }
        Command::SetPartSolid { part } => crate::shell::make_solid(p, *part, fx)?,
        Command::AddFrame {
            name,
            points,
            beams,
            source,
            studies,
        } => crate::beams::add(p, name, (points, beams), source.as_ref(), studies, fx)?,
        Command::AddBeams {
            frame,
            points,
            beams,
        } => crate::beams::add_beams(p, *frame, points, beams, fx)?,
        Command::MoveBeamPoints { frame, points } => {
            crate::beams::move_points(p, *frame, points, fx)?;
        }
        Command::UpdateBeams { frame, beams } => {
            crate::beams::update_beams(p, *frame, beams, fx)?;
        }
        Command::DeleteBeams {
            frame,
            beams,
            points,
        } => crate::beams::delete_beams(p, *frame, beams, points, fx)?,
        Command::DeleteFrame { frame } => crate::beams::delete_frame(p, *frame, fx)?,
        Command::ReplaceFrameFile { frame, file } => {
            fx.notes = crate::beams::replace_file(p, *frame, file, fx)?.lines();
        }
        Command::SetStudyFrames { study: sid, frames } => {
            study_mut(p, *sid)?.assembly.frames = frames.clone();
            fx.touched.push(*sid);
        }
        Command::SetFrameMaterial {
            study: sid,
            frame,
            material,
        } => {
            let s = study(p, *sid)?;
            let cell = s.material_cell;
            if !s.has_frame(*frame) {
                return Err(CommandError::Rejected(format!(
                    "The set of beams '{}' is not in study '{}'.",
                    p.frame_name(*frame),
                    s.name
                )));
            }
            let c = p
                .material_cell_mut(cell)
                .ok_or_else(|| not_found("material cell", cell.0))?;
            c.own_frames.retain(|o| o.frame != *frame);
            c.own_frames.extend(material.map(|material| FrameMaterial {
                frame: *frame,
                material,
            }));
            c.own_frames.sort_by_key(|o| o.frame);
            fx.touched = cell_users(p, CellKind::Material, cell.0);
        }
        Command::AddCrossSection { name, shape } => {
            if name.trim().is_empty() {
                return Err(CommandError::Rejected(
                    "Give the cross-section a name.".into(),
                ));
            }
            let id = CrossSectionId(p.allocate_id());
            p.cross_sections.push(crate::cross_section::CrossSection {
                id,
                name: name.trim().to_string(),
                shape: *shape,
            });
            fx.created.push(id.0);
        }
        Command::UpdateCrossSection { id, shape } => {
            p.cross_section_mut(*id)
                .ok_or_else(|| not_found("cross-section", id.0))?
                .shape = *shape;
            let has = |f: &FrameId| {
                p.frame(*f)
                    .is_some_and(|f| f.beams.iter().any(|b| b.section == Some(*id)))
            };
            fx.touched = studies_with(p, |s| s.frames().iter().any(has));
        }
        Command::AddFineModel {
            study: sid,
            name,
            area,
            mesh,
            cut_limit,
        } => crate::fine_model::add(p, *sid, name, (*area, *mesh, *cut_limit), fx)?,
        Command::UpdateFineModel {
            id,
            name,
            area,
            mesh,
            cut_limit,
        } => crate::fine_model::update(p, *id, name, (*area, *mesh, *cut_limit))?,
        Command::SetReportSettings { settings } => p.report = settings.clone(),
    }
    Ok(())
}

/// Refuses a design study set-up whose values do not suit its setting.
fn check_design(
    name: &str,
    parameter: &crate::design::DesignParameter,
    values: &crate::design::DesignValues,
) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(CommandError::Rejected(
            "Give the design study a name.".into(),
        ));
    }
    match crate::design::values_problem(parameter, values) {
        Some(why) => Err(CommandError::Rejected(format!(
            "Design study '{name}': {why}."
        ))),
        None => Ok(()),
    }
}

/// True when the material chosen in material cell `cell`, or a part's own, is orthotropic.
pub(crate) fn cell_is_orthotropic(p: &Project, cell: MaterialCellId) -> bool {
    p.material_cell(cell).is_some_and(|c| {
        c.material
            .iter()
            .chain(c.own.iter().map(|o| &o.material))
            .chain(c.own_frames.iter().map(|o| &o.material))
            .filter_map(|m| p.material(*m))
            .any(|m| m.orthotropic.is_some())
    })
}

/// Adds a study with its own new material, mesh, fixture and load cells.
fn new_study(
    p: &mut Project,
    name: &str,
    dimension: Dimension,
    part: Option<PartId>,
    section: Option<SectionId>,
    fx: &mut Effects,
) {
    let id = StudyId(p.allocate_id());
    let material_cell = MaterialCellId(p.allocate_id());
    let mesh_cell = MeshCellId(p.allocate_id());
    let fixture_cell = FixtureCellId(p.allocate_id());
    let load_cell = LoadCellId(p.allocate_id());
    p.material_cells.push(MaterialCell {
        id: material_cell,
        name: "Material".into(),
        material: None,
        orientation: MaterialOrientation::default(),
        own: Vec::new(),
        own_frames: Vec::new(),
    });
    p.mesh_cells.push(MeshCell {
        id: mesh_cell,
        name: "Mesh".into(),
        settings: MeshSettings::default(),
    });
    p.fixture_cells.push(FixtureCell {
        id: fixture_cell,
        name: "Fixtures".into(),
        fixtures: Vec::new(),
    });
    p.load_cells.push(LoadCell {
        id: load_cell,
        name: "Loads".into(),
        loads: Vec::new(),
    });
    p.studies.push(Study {
        id,
        name: name.to_string(),
        kind: StudyKind::StaticStress,
        dimension,
        section,
        part,
        material_cell,
        mesh_cell,
        fixture_cell,
        load_cell,
        solver_settings: SolverSettings::default(),
        status: StudyStatus::NeedsReRun,
        assembly: crate::assembly::Assembly::default(),
        fine_models: Vec::new(),
    });
    fx.created.extend([
        id.0,
        material_cell.0,
        mesh_cell.0,
        fixture_cell.0,
        load_cell.0,
    ]);
}

/// Where an edge of section `old` goes in the new edge list: the new edge with the same
/// fingerprint (if several share it, the one with the same id, else the first); or,
/// when the old edge is not known (old edges empty or missing), the new edge with the
/// same id. `None` when the new shape has no such edge.
pub(crate) fn map_edge(old: &Section, new: &[SectionEdge], e: EdgeId) -> Option<EdgeId> {
    match old.edge(e) {
        Some(o) => {
            let mut same = new.iter().filter(|n| n.fingerprint == o.fingerprint);
            let first = same.next()?;
            if first.id == e {
                return Some(e);
            }
            Some(same.find(|n| n.id == e).map_or(first.id, |n| n.id))
        }
        None => new.iter().find(|n| n.id == e).map(|n| n.id),
    }
}

/// Re-maps every edge list that refers to section `old` (fixture, load and mesh-control
/// targets, and edge groups) onto `new` by fingerprint. Refuses, changing nothing, if any
/// uses an edge the new shape does not have, naming each user.
pub(crate) fn remap_section_edges(
    p: &mut Project,
    old: &Section,
    new: &[SectionEdge],
) -> Result<(), CommandError> {
    let sid = old.id;
    let map_all = |edges: &[EdgeId]| -> Option<Vec<EdgeId>> {
        edges.iter().map(|e| map_edge(old, new, *e)).collect()
    };
    // First pass: find every user that would lose an edge.
    let mut missing: Vec<String> = Vec::new();
    for (who, t) in all_targets(p) {
        if let Target::Edges { section, edges } = t
            && *section == sid
            && map_all(edges).is_none()
        {
            missing.push(capitalise(&who));
        }
    }
    for g in &p.edge_groups {
        if g.section == sid && map_all(&g.edges).is_none() {
            missing.push(format!("Edge group '{}'", g.name));
        }
    }
    if !missing.is_empty() {
        let msg: Vec<String> = missing
            .iter()
            .map(|who| {
                format!(
                    "{who} uses edges that the new 2D shape does not have. Change or delete it first."
                )
            })
            .collect();
        return Err(CommandError::Rejected(msg.join(" ")));
    }
    // Second pass: re-map (every lookup succeeds now).
    let remap = |edges: &mut Vec<EdgeId>| {
        if let Some(m) = map_all(edges) {
            *edges = m;
        }
    };
    let remap_target = |t: &mut Target| {
        if let Target::Edges { section, edges } = t
            && *section == sid
        {
            remap(edges);
        }
    };
    for c in &mut p.fixture_cells {
        for f in &mut c.fixtures {
            remap_target(&mut f.target);
        }
    }
    for c in &mut p.load_cells {
        for l in &mut c.loads {
            remap_target(&mut l.target);
        }
    }
    for c in &mut p.mesh_cells {
        for m in &mut c.settings.controls {
            if let MeshRegion::Target { target } = &mut m.region {
                remap_target(target);
            }
        }
    }
    for g in &mut p.edge_groups {
        if g.section == sid {
            remap(&mut g.edges);
        }
    }
    Ok(())
}

fn two_different(a: StudyId, b: StudyId, verb: &str) -> Result<(), CommandError> {
    if a == b {
        Err(CommandError::Rejected(format!(
            "Choose two different studies to {verb}."
        )))
    } else {
        Ok(())
    }
}

/// Points the study at cell `raw`. Not for geometry: that is shared with
/// `crate::cells::apply_link` (all the parts of the study) and never copied.
fn assign_cell(
    p: &mut Project,
    sid: StudyId,
    kind: CellKind,
    raw: Option<u64>,
) -> Result<(), CommandError> {
    let s = study_mut(p, sid)?;
    match (kind, raw) {
        (CellKind::Material, Some(r)) => s.material_cell = MaterialCellId(r),
        (CellKind::Mesh, Some(r)) => s.mesh_cell = MeshCellId(r),
        (CellKind::Fixtures, Some(r)) => s.fixture_cell = FixtureCellId(r),
        (CellKind::Loads, Some(r)) => s.load_cell = LoadCellId(r),
        _ => {}
    }
    Ok(())
}

/// Deletes a cell that no study uses any more.
fn prune_cell(p: &mut Project, kind: CellKind, raw: Option<u64>) {
    let Some(raw) = raw else { return };
    if kind == CellKind::Geometry || !cell_users(p, kind, raw).is_empty() {
        return;
    }
    match kind {
        CellKind::Geometry => {}
        CellKind::Material => p.material_cells.retain(|c| c.id.0 != raw),
        CellKind::Mesh => p.mesh_cells.retain(|c| c.id.0 != raw),
        CellKind::Fixtures => p.fixture_cells.retain(|c| c.id.0 != raw),
        CellKind::Loads => p.load_cells.retain(|c| c.id.0 != raw),
    }
}

/// Makes an independent copy (new ids) of the study's cell and returns the new cell id.
fn copy_cell(
    p: &mut Project,
    from: StudyId,
    kind: CellKind,
    fx: &mut Effects,
) -> Result<u64, CommandError> {
    let src = study(p, from)?.clone();
    let missing = |what: &'static str, id: u64| not_found(what, id);
    match kind {
        CellKind::Geometry => Err(CommandError::Rejected(
            "A part is shared between studies, not copied. Use link instead.".into(),
        )),
        CellKind::Material => {
            let c = p
                .material_cell(src.material_cell)
                .ok_or_else(|| missing("material cell", src.material_cell.0))?
                .clone();
            let id = MaterialCellId(p.allocate_id());
            p.material_cells.push(MaterialCell { id, ..c });
            fx.created.push(id.0);
            Ok(id.0)
        }
        CellKind::Mesh => {
            let c = p
                .mesh_cell(src.mesh_cell)
                .ok_or_else(|| missing("mesh cell", src.mesh_cell.0))?
                .clone();
            let id = MeshCellId(p.allocate_id());
            p.mesh_cells.push(MeshCell { id, ..c });
            fx.created.push(id.0);
            Ok(id.0)
        }
        CellKind::Fixtures => {
            let mut c = p
                .fixture_cell(src.fixture_cell)
                .ok_or_else(|| missing("fixture cell", src.fixture_cell.0))?
                .clone();
            c.id = FixtureCellId(p.allocate_id());
            fx.created.push(c.id.0);
            for f in &mut c.fixtures {
                f.id = FixtureId(p.allocate_id());
                fx.created.push(f.id.0);
            }
            let id = c.id.0;
            p.fixture_cells.push(c);
            Ok(id)
        }
        CellKind::Loads => {
            let mut c = p
                .load_cell(src.load_cell)
                .ok_or_else(|| missing("load cell", src.load_cell.0))?
                .clone();
            c.id = LoadCellId(p.allocate_id());
            fx.created.push(c.id.0);
            for l in &mut c.loads {
                l.id = LoadId(p.allocate_id());
                fx.created.push(l.id.0);
            }
            let id = c.id.0;
            p.load_cells.push(c);
            Ok(id)
        }
    }
}

fn rename(p: &mut Project, id: u64, name: &str) -> Result<(), CommandError> {
    macro_rules! try_rename {
        ($($f:ident),*) => {$(
            if let Some(o) = p.$f.iter_mut().find(|o| o.id.0 == id) {
                o.name = name.to_string();
                return Ok(());
            }
        )*};
    }
    try_rename!(
        parts,
        face_groups,
        materials,
        material_cells,
        mesh_cells,
        fixture_cells,
        load_cells,
        sections,
        edge_groups,
        studies,
        coordinate_systems,
        design_studies,
        frames,
        cross_sections
    );
    for c in &mut p.fixture_cells {
        if let Some(f) = c.fixtures.iter_mut().find(|f| f.id.0 == id) {
            f.name = name.to_string();
            return Ok(());
        }
    }
    for c in &mut p.load_cells {
        if let Some(l) = c.loads.iter_mut().find(|l| l.id.0 == id) {
            l.name = name.to_string();
            return Ok(());
        }
    }
    for a in p.studies.iter_mut().map(|s| &mut s.assembly) {
        if let Some(j) = a.joints.iter_mut().find(|j| j.id.0 == id) {
            j.name = name.to_string();
            j.edited |= !j.by_hand;
            return Ok(());
        }
        if let Some(c) = a.connectors.iter_mut().find(|c| c.id.0 == id) {
            c.name = name.to_string();
            return Ok(());
        }
    }
    let mut fine = p.studies.iter_mut().flat_map(|s| &mut s.fine_models);
    if let Some(f) = fine.find(|f| f.id.0 == id) {
        f.name = name.to_string();
        return Ok(());
    }
    if let Some(n) = p.split_name_mut(id) {
        *n = name.to_string();
        return Ok(());
    }
    Err(not_found("item", id))
}

fn set_suppressed(
    p: &mut Project,
    id: u64,
    suppressed: bool,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let mut cell = None;
    for c in &mut p.fixture_cells {
        if let Some(f) = c.fixtures.iter_mut().find(|f| f.id.0 == id) {
            f.suppressed = suppressed;
            cell = Some((CellKind::Fixtures, c.id.0));
        }
    }
    for c in &mut p.load_cells {
        if let Some(l) = c.loads.iter_mut().find(|l| l.id.0 == id) {
            l.suppressed = suppressed;
            cell = Some((CellKind::Loads, c.id.0));
        }
    }
    for s in &mut p.studies {
        if let Some(j) = s.assembly.joints.iter_mut().find(|j| j.id.0 == id) {
            j.suppressed = suppressed;
            j.edited |= !j.by_hand;
            fx.touched.push(s.id);
            return Ok(());
        }
        if let Some(c) = s.assembly.connectors.iter_mut().find(|c| c.id.0 == id) {
            c.suppressed = suppressed;
            fx.touched.push(s.id);
            return Ok(());
        }
    }
    let (kind, raw) = cell.ok_or_else(|| not_found("fixture, load, joint or connector", id))?;
    fx.touched = cell_users(p, kind, raw);
    Ok(())
}

/// Who uses the object, as "study 'Static 1'" style phrases.
fn users_of(p: &Project, kind: Kind, id: u64) -> Vec<String> {
    let studies = |f: &dyn Fn(&Study) -> bool| -> Vec<String> {
        p.studies
            .iter()
            .filter(|s| f(s))
            .map(|s| format!("study '{}'", s.name))
            .collect()
    };
    let targets = |f: &dyn Fn(&Target) -> bool| -> Vec<String> {
        all_targets(p)
            .into_iter()
            .filter(|(_, t)| f(t))
            .map(|(who, _)| who)
            .collect()
    };
    match kind {
        Kind::Part => {
            let mut v = studies(&|s| s.has_part(PartId(id)));
            v.extend(
                p.face_groups
                    .iter()
                    .filter(|g| g.part.0 == id)
                    .map(|g| format!("face group '{}'", g.name)),
            );
            v.extend(
                p.sections
                    .iter()
                    .filter(|s| s.part.0 == id)
                    .map(|s| format!("section '{}'", s.name)),
            );
            v.extend(targets(
                &|t| matches!(t, Target::Faces { part, .. } | Target::PartEdges { part, .. } if part.0 == id),
            ));
            v.extend(
                p.material_cells
                    .iter()
                    .filter(|c| {
                        let own = c.own.iter().filter(|o| o.part.0 != id);
                        let mut all =
                            std::iter::once(&c.orientation).chain(own.map(|o| &o.orientation));
                        all.any(|o| {
                            matches!(o.source,
                                OrientationSource::Face { part, .. } if part.0 == id)
                        })
                    })
                    .map(|c| format!("the material direction of material cell '{}'", c.name)),
            );
            v.extend(
                p.coordinate_systems
                    .iter()
                    .filter(|c| {
                        matches!(c.definition,
                            crate::coords::CsDefinition::FaceEdge { part, .. } if part.0 == id)
                    })
                    .map(|c| format!("coordinate system '{}'", c.name)),
            );
            for c in &p.load_cells {
                for l in &c.loads {
                    if let LoadKind::Centrifugal {
                        axis: SpinAxis::Face { part, .. } | SpinAxis::Edge { part, .. },
                        ..
                    } = &l.kind
                        && part.0 == id
                    {
                        v.push(format!("the spin axis of load '{}'", l.name));
                    }
                }
            }
            v.extend(design_users(p, |d| {
                matches!(d.parameter, crate::design::DesignParameter::Thickness { part, .. }
                    if part.0 == id)
            }));
            v
        }
        Kind::FaceGroup => targets(&|t| matches!(t, Target::FaceGroup { group } if group.0 == id)),
        Kind::Material => {
            let mut v: Vec<String> = p
                .material_cells
                .iter()
                .filter(|c| cell_has_material(c, MaterialId(id)))
                .map(|c| format!("material cell '{}'", c.name))
                .collect();
            for c in p.studies.iter().flat_map(|s| &s.assembly.connectors) {
                if c.kind.material() == Some(MaterialId(id)) {
                    v.push(format!("connector '{}'", c.name));
                }
            }
            v.extend(design_users(p, |d| {
                matches!(&d.values, crate::design::DesignValues::Materials { materials }
                    if materials.contains(&MaterialId(id)))
            }));
            v
        }
        Kind::MaterialCell => studies(&|s| s.material_cell.0 == id),
        Kind::MeshCell => studies(&|s| s.mesh_cell.0 == id),
        Kind::FixtureCell => studies(&|s| s.fixture_cell.0 == id),
        Kind::LoadCell => studies(&|s| s.load_cell.0 == id),
        Kind::Section => {
            let mut v = studies(&|s| s.section == Some(SectionId(id)));
            v.extend(
                p.edge_groups
                    .iter()
                    .filter(|g| g.section.0 == id)
                    .map(|g| format!("edge group '{}'", g.name)),
            );
            v.extend(targets(
                &|t| matches!(t, Target::Edges { section, .. } if section.0 == id),
            ));
            v
        }
        Kind::EdgeGroup => targets(&|t| matches!(t, Target::EdgeGroup { group } if group.0 == id)),
        Kind::Study => design_users(p, |d| d.study.0 == id),
        Kind::Fixture => design_users(p, |d| {
            matches!(d.parameter, crate::design::DesignParameter::Fixture { fixture, .. }
                if fixture.0 == id)
        }),
        Kind::Load => design_users(p, |d| {
            matches!(d.parameter, crate::design::DesignParameter::Load { load, .. }
                if load.0 == id)
        }),
        Kind::CoordinateSystem => system_users(p, CsId(id)),
        Kind::Frame => {
            let mut v = studies(&|s| s.has_frame(FrameId(id)));
            v.extend(targets(
                &|t| matches!(t, Target::Beams { frame, .. } | Target::BeamPoints { frame, .. } if frame.0 == id),
            ));
            v
        }
        Kind::CrossSection => (p.frames.iter())
            .filter(|f| {
                f.beams
                    .iter()
                    .any(|b| b.section == Some(CrossSectionId(id)))
            })
            .map(|f| format!("beams '{}'", f.name))
            .chain(design_users(p, |d| {
                matches!(d.parameter, crate::design::DesignParameter::CrossSection { cross_section, .. }
                    if cross_section.0 == id)
            }))
            .collect(),
        Kind::DesignStudy
        | Kind::SplitLine
        | Kind::SplitPoint
        | Kind::Joint
        | Kind::Connector
        | Kind::FineModel => Vec::new(),
    }
}

/// "design study 'D'" for every design study that `f` picks.
fn design_users(p: &Project, f: impl Fn(&crate::design::DesignStudy) -> bool) -> Vec<String> {
    p.design_studies
        .iter()
        .filter(|d| f(d))
        .map(|d| format!("design study '{}'", d.name))
        .collect()
}

/// The coordinate systems a load uses (its equation's, its force direction's, its spin
/// axis').
pub(crate) fn load_systems(kind: &LoadKind) -> Vec<CsId> {
    let mut out = Vec::new();
    match kind {
        LoadKind::Force {
            direction: ForceDirection::Vector {
                system: Some(s), ..
            },
            ..
        } => out.push(*s),
        LoadKind::Pressure { value } => out.extend(value.system()),
        LoadKind::ForcePerArea { value, direction } => {
            out.extend(value.system());
            if let AreaDirection::Vector {
                system: Some(s), ..
            } = direction
            {
                out.push(*s);
            }
        }
        LoadKind::Centrifugal {
            axis: SpinAxis::System { system },
            ..
        } => out.push(*system),
        _ => {}
    }
    out
}

/// The coordinate system a fixture uses, if any.
pub(crate) fn fixture_system(kind: &FixtureKind) -> Option<CsId> {
    match kind {
        FixtureKind::Displacement { system, .. } => *system,
        _ => None,
    }
}

/// Who uses coordinate system `cs`: loads, fixtures and report plots.
fn system_users(p: &Project, cs: CsId) -> Vec<String> {
    let mut v = Vec::new();
    for c in &p.load_cells {
        for l in &c.loads {
            if load_systems(&l.kind).contains(&cs) {
                v.push(format!("load '{}'", l.name));
            }
        }
    }
    for c in &p.fixture_cells {
        for f in &c.fixtures {
            if fixture_system(&f.kind) == Some(cs) {
                v.push(format!("fixture '{}'", f.name));
            }
        }
    }
    if p.report.plots.iter().any(|r| r.system() == Some(cs)) {
        v.push("a plot of the report".into());
    }
    v
}

/// Studies whose (unsuppressed or not) loads or fixtures use coordinate system `cs`.
pub(crate) fn studies_using_system(p: &Project, cs: CsId) -> Vec<StudyId> {
    studies_with(p, |s| {
        let loads = p
            .load_cell(s.load_cell)
            .is_some_and(|c| c.loads.iter().any(|l| load_systems(&l.kind).contains(&cs)));
        let fixtures = p.fixture_cell(s.fixture_cell).is_some_and(|c| {
            c.fixtures
                .iter()
                .any(|f| fixture_system(&f.kind) == Some(cs))
        });
        loads || fixtures
    })
}

/// "a", "a and b" or "a, b and c", for messages.
pub fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [init @ .., last] => format!("{} and {}", init.join(", "), last),
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn delete(p: &mut Project, id: u64, fx: &mut Effects) -> Result<(), CommandError> {
    let (kind, name) = find_object(p, id).ok_or_else(|| not_found("item", id))?;
    let users = users_of(p, kind, id);
    if !users.is_empty() {
        let remedy = if users.iter().all(|u| u.starts_with("study ")) {
            if users.len() == 1 {
                "Delete the study first."
            } else {
                "Delete those studies first."
            }
        } else {
            "Remove those uses first."
        };
        return Err(CommandError::InUse(format!(
            "{} {} used by {}. {remedy}",
            capitalise(&format!("{} '{}'", kind.noun(), name)),
            if kind == Kind::Frame { "are" } else { "is" },
            join_and(&users)
        )));
    }
    match kind {
        Kind::Part => {
            p.parts.retain(|o| o.id.0 != id);
            for c in &mut p.material_cells {
                c.own.retain(|o| o.part.0 != id);
            }
        }
        Kind::Frame => {
            p.frames.retain(|o| o.id.0 != id);
            for c in &mut p.material_cells {
                c.own_frames.retain(|o| o.frame.0 != id);
            }
        }
        Kind::CrossSection => p.cross_sections.retain(|o| o.id.0 != id),
        Kind::Joint => {
            if let Some((s, j)) = p.joint(JointId(id)) {
                let touching = j.facts.is_some() && !j.by_hand;
                if touching && s.active_joints().any(|x| x.id == j.id) {
                    return Err(CommandError::Rejected(format!(
                        "Joint '{name}' was found automatically, so it would come back. Change \
                         it to Not joined, or switch it off."
                    )));
                }
                fx.touched.push(s.id);
            }
            for s in &mut p.studies {
                s.assembly.joints.retain(|j| j.id.0 != id);
            }
        }
        Kind::Connector => {
            for s in &mut p.studies {
                let all = &mut s.assembly.connectors;
                let before = all.len();
                all.retain(|c| c.id.0 != id);
                if all.len() != before {
                    fx.touched.push(s.id);
                }
            }
        }
        Kind::FineModel => {
            for s in &mut p.studies {
                s.fine_models.retain(|f| f.id.0 != id);
            }
        }
        Kind::FaceGroup => p.face_groups.retain(|o| o.id.0 != id),
        Kind::Material => p.materials.retain(|o| o.id.0 != id),
        Kind::MaterialCell => p.material_cells.retain(|o| o.id.0 != id),
        Kind::MeshCell => p.mesh_cells.retain(|o| o.id.0 != id),
        Kind::FixtureCell => p.fixture_cells.retain(|o| o.id.0 != id),
        Kind::LoadCell => p.load_cells.retain(|o| o.id.0 != id),
        Kind::Section => p.sections.retain(|o| o.id.0 != id),
        Kind::EdgeGroup => p.edge_groups.retain(|o| o.id.0 != id),
        Kind::CoordinateSystem => p.coordinate_systems.retain(|o| o.id.0 != id),
        Kind::DesignStudy => p.design_studies.retain(|o| o.id.0 != id),
        Kind::SplitLine | Kind::SplitPoint => crate::split::delete_last(p, SplitId(id), fx)?,
        Kind::Study => {
            let Some(s) = p.studies.iter().find(|s| s.id.0 == id).cloned() else {
                return Err(not_found("study", id));
            };
            p.studies.retain(|o| o.id.0 != id);
            prune_cell(p, CellKind::Material, Some(s.material_cell.0));
            prune_cell(p, CellKind::Mesh, Some(s.mesh_cell.0));
            prune_cell(p, CellKind::Fixtures, Some(s.fixture_cell.0));
            prune_cell(p, CellKind::Loads, Some(s.load_cell.0));
        }
        Kind::Fixture => {
            let mut cell = None;
            for c in &mut p.fixture_cells {
                if let Some(i) = c.fixtures.iter().position(|f| f.id.0 == id) {
                    c.fixtures.remove(i);
                    cell = Some(c.id.0);
                }
            }
            if let Some(c) = cell {
                fx.touched = cell_users(p, CellKind::Fixtures, c);
            }
        }
        Kind::Load => {
            let mut cell = None;
            for c in &mut p.load_cells {
                if let Some(i) = c.loads.iter().position(|l| l.id.0 == id) {
                    c.loads.remove(i);
                    cell = Some(c.id.0);
                }
            }
            if let Some(c) = cell {
                fx.touched = cell_users(p, CellKind::Loads, c);
            }
        }
    }
    Ok(())
}
