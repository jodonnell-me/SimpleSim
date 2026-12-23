//! The project data model. See `docs/DATA_MODEL.md`.
//!
//! Units: mm, N, MPa, t, s; Z is up. Every numeric field documents its unit.

use crate::beams::BeamFrame;
use crate::coords::CoordinateSystem;
use crate::cross_section::CrossSection;
use crate::design::DesignStudy;
use crate::geom::{Axis, STANDARD_GRAVITY, Vec3};
use crate::ids::*;
use crate::units::DisplayUnits;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Current `.ssim` format version.
pub const FORMAT_VERSION: u32 = 12;

/// A whole SimpleSim project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// File format version.
    pub format_version: u32,
    /// Project name.
    pub name: String,
    /// Units shown to the user (values are always stored in mm, N, MPa).
    pub display_units: DisplayUnits,
    /// The next unused global id. All objects share this one counter.
    pub next_id: u64,
    /// CAD parts.
    pub parts: Vec<Part>,
    /// Named sets of faces.
    pub face_groups: Vec<FaceGroup>,
    /// Materials copied into this project.
    pub materials: Vec<Material>,
    /// Material cells.
    pub material_cells: Vec<MaterialCell>,
    /// Mesh cells.
    pub mesh_cells: Vec<MeshCell>,
    /// Fixture cells.
    pub fixture_cells: Vec<FixtureCell>,
    /// Load cells.
    pub load_cells: Vec<LoadCell>,
    /// 2D sections.
    pub sections: Vec<Section>,
    /// Named sets of section edges.
    pub edge_groups: Vec<EdgeGroup>,
    /// Studies.
    pub studies: Vec<Study>,
    /// The direction and colour of each link between the cells of two studies (format
    /// version 6). Kept in step with the sharing of cells by [`crate::links::reconcile`].
    #[serde(default)]
    pub links: Vec<crate::links::CellLink>,
    /// Local coordinate systems (file format version 7).
    #[serde(default)]
    pub coordinate_systems: Vec<crate::coords::CoordinateSystem>,
    /// Design studies: one setting of a study run over a range (file format version 7).
    #[serde(default)]
    pub design_studies: Vec<crate::design::DesignStudy>,
    /// Settings of the PDF report (file format version 7).
    #[serde(default)]
    pub report: crate::report::ReportSettings,
    /// Frames of beams (file format version 12). Left out of the file when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<crate::beams::BeamFrame>,
    /// Cross-sections of beams, shared by the frames (file format version 12). Left out of
    /// the file when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cross_sections: Vec<crate::cross_section::CrossSection>,
}

/// An embedded STEP file. The bytes are stored in `parts/<id>.step`, not in JSON; parts
/// made from the same file share them (once in memory, once in the project file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepFile {
    /// Original file name.
    pub file_name: String,
    /// SHA-256 of the bytes, lower-case hex.
    pub sha256: String,
    /// Size in bytes.
    pub size_bytes: u64,
    /// The file contents (not serialized; empty after loading JSON).
    #[serde(skip)]
    pub bytes: Arc<Vec<u8>>,
}

impl StepFile {
    /// Wraps file bytes, computing the hash and size.
    pub fn new(file_name: impl Into<String>, bytes: Vec<u8>) -> Self {
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        Self {
            file_name: file_name.into(),
            sha256,
            size_bytes: bytes.len() as u64,
            bytes: Arc::new(bytes),
        }
    }
}

/// One CAD part: one solid body of a CAD file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// Part id.
    pub id: PartId,
    /// Part name.
    pub name: String,
    /// The embedded CAD file.
    pub step: StepFile,
    /// Faces of the part (shared cheaply between undo states).
    pub faces: Arc<Vec<Face>>,
    /// CAD edges (curves) of the part, for supports along a line (shared cheaply
    /// between undo states). Empty when not known: a file from before format version 5
    /// has none until the part's CAD file is next imported or replaced.
    #[serde(default)]
    pub edges: Arc<Vec<PartEdge>>,
    /// The part's split lines (file format version 9, see [`crate::split`]). While it has
    /// any, `faces` and `edges` are the divided lists. Left out of the file when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub split_lines: Vec<crate::split::SplitLine>,
    /// How the split lines divide the part: the whole faces and edges of the CAD file
    /// and their pieces. `None` when there are no split lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub division: Option<Arc<crate::split::PartDivision>>,
    /// Which solid body of the CAD file this part is; `None`: the only one (file format
    /// version 10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<PartBody>,
    /// Where the part stands, when it was moved from its place in the CAD file (file
    /// format version 10). `faces` and `edges` are at this place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<crate::placement::Placement>,
    /// The faces and edges as they are in the CAD file, kept while the part is moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_geometry: Option<Arc<FileGeometry>>,
    /// Set when the part is calculated as a shell: a surface with a thickness (file format
    /// version 12, see [`crate::shell`]). `None` for a solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<crate::shell::Shell>,
}

/// One solid body of a CAD file with several.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartBody {
    /// Its number in the file, in the CAD reader's order, from 0.
    pub index: u32,
    /// Its name in the CAD file, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Faces and edges of a part at their place in the CAD file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileGeometry {
    /// As [`Part::faces`].
    pub faces: Arc<Vec<Face>>,
    /// As [`Part::edges`].
    pub edges: Arc<Vec<PartEdge>>,
}

impl Part {
    /// The faces at their place in the CAD file (the same as `faces` unless moved).
    pub fn file_faces(&self) -> &Arc<Vec<Face>> {
        self.file_geometry
            .as_ref()
            .map_or(&self.faces, |g| &g.faces)
    }

    /// A direction as it points now, in the part's own axes (as in its CAD file): the
    /// opposite of [`MaterialOrientation::on`], for an edge picked on a turned part.
    pub fn own_direction(&self, d: Vec3) -> Vec3 {
        (self.placement.as_ref()).map_or(d, |place| place.inverse().direction(d))
    }

    /// The edges at their place in the CAD file.
    pub fn file_edges(&self) -> &Arc<Vec<PartEdge>> {
        self.file_geometry
            .as_ref()
            .map_or(&self.edges, |g| &g.edges)
    }

    /// Moves the part to `placement`, always starting from the facts of the CAD file.
    pub(crate) fn place(&mut self, placement: Option<crate::placement::Placement>) {
        let (faces, edges) = (self.file_faces().clone(), self.file_edges().clone());
        self.placement = placement;
        match placement {
            None => {
                self.faces = faces;
                self.edges = edges;
                self.file_geometry = None;
            }
            Some(x) => {
                self.faces = Arc::new(faces.iter().map(|f| x.face(f)).collect());
                self.edges = Arc::new(edges.iter().map(|e| x.edge(e)).collect());
                self.file_geometry = Some(Arc::new(FileGeometry { faces, edges }));
            }
        }
    }

    /// Finds a CAD edge by id.
    pub fn edge(&self, id: PartEdgeId) -> Option<&PartEdge> {
        self.edges.iter().find(|e| e.id == id)
    }
}

/// A CAD edge (curve) of a 3D part, with geometric facts. Computed by the caller (the
/// app, the command line or the AI connection, through `simplesim-mesh`) when the CAD
/// file is read, and stored with the part like [`Part::faces`]. Added in file format
/// version 5.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartEdge {
    /// Id, local to the part (the CAD reader's curve number).
    pub id: PartEdgeId,
    /// Geometric type.
    pub kind: EdgeKind,
    /// Length (mm).
    pub length: f64,
    /// Start point (mm).
    pub start: Vec3,
    /// End point (mm); the same as `start` for a closed curve (a full circle).
    pub end: Vec3,
    /// Point halfway along the curve's parameter range (mm).
    pub midpoint: Vec3,
    /// Text built from the facts above, used to find "the same edge" when the CAD file
    /// is replaced.
    pub fingerprint: String,
    /// The circle of a round edge (an arc or a full circle), from the CAD reader. Added
    /// in file format version 7; `None` for other edges and for edges read before
    /// (they are filled in when the part's CAD file is next imported or replaced).
    /// Left out of the file when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle: Option<EdgeCircle>,
}

/// The circle a round CAD edge lies on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EdgeCircle {
    /// Centre (mm).
    pub centre: Vec3,
    /// Unit normal of the circle's plane (its sign is arbitrary): the edge's axis.
    pub normal: Vec3,
    /// Radius (mm).
    pub radius: f64,
}

/// The geometric type of a face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceKind {
    /// Flat.
    Plane,
    /// Cylindrical.
    Cylinder,
    /// Conical.
    Cone,
    /// Spherical.
    Sphere,
    /// Anything else.
    Other,
}

/// A CAD face with geometric facts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Face {
    /// Id, local to the part.
    pub id: FaceId,
    /// Geometric type.
    pub kind: FaceKind,
    /// Area (mm²).
    pub area: f64,
    /// Centre of area (mm).
    pub centroid: Vec3,
    /// Outward unit normal for planes.
    pub normal: Option<Vec3>,
    /// Axis for cylinders and cones (mm).
    pub axis: Option<Axis>,
    /// Radius for cylinders and spheres (mm).
    pub radius: Option<f64>,
    /// Text built from the facts above, used to find "the same face" later.
    pub fingerprint: String,
}

/// A named set of faces on one part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceGroup {
    /// Group id.
    pub id: FaceGroupId,
    /// Group name.
    pub name: String,
    /// The part the faces belong to.
    pub part: PartId,
    /// Member faces.
    pub faces: Vec<FaceId>,
}

/// Where a material came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MaterialSource {
    /// Shipped with SimpleSim, with a source note.
    BuiltIn {
        /// Where the values come from.
        reference: String,
    },
    /// Made by the user.
    User,
}

/// A material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// Material id.
    pub id: MaterialId,
    /// Name.
    pub name: String,
    /// Young's modulus E (MPa).
    pub youngs_modulus: f64,
    /// Poisson's ratio (dimensionless).
    pub poisson_ratio: f64,
    /// Density (t/mm³).
    pub density: f64,
    /// Yield strength (MPa).
    pub yield_strength: Option<f64>,
    /// Ultimate (tensile) strength (MPa).
    pub ultimate_strength: Option<f64>,
    /// Ultimate compressive strength (MPa), as a positive number. Used by the
    /// factor-of-safety criteria for brittle materials. `None` when not known.
    /// Added in file format version 3.
    pub compressive_strength: Option<f64>,
    /// Free-form notes.
    pub notes: String,
    /// Origin of the material.
    pub source: MaterialSource,
    /// Direction-dependent stiffness (wood, 3D-printed parts), or `None` for a material
    /// that is the same in every direction. When set, `youngs_modulus` is E1 and
    /// `poisson_ratio` is ν12 (the commands keep them in step, see
    /// [`Material::keep_in_step`]). Added in file format version 4.
    #[serde(default)]
    pub orthotropic: Option<Orthotropic>,
}

impl Material {
    /// Copies E1 and ν12 of an orthotropic material into `youngs_modulus` and
    /// `poisson_ratio`, so code that reads only those sees direction 1. Does nothing for
    /// a material that is the same in every direction.
    pub fn keep_in_step(&mut self) {
        if let Some(o) = &self.orthotropic {
            self.youngs_modulus = o.e1;
            self.poisson_ratio = o.nu12;
        }
    }
}

/// The nine elastic constants of an orthotropic material, in its own directions 1, 2
/// and 3 (for wood: along the grain, across it, and through the growth rings; for a
/// 3D-printed part: along the print path, across it, and through the layers).
///
/// ν_ij is the contraction in direction j when pulled in direction i (ε_j = −ν_ij ε_i);
/// the other three ratios follow from symmetry, ν_ji = ν_ij E_j / E_i. Shear moduli use
/// engineering shear strain. See `crate::orthotropic` for the checks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Orthotropic {
    /// Young's modulus in direction 1, E1 (MPa).
    pub e1: f64,
    /// Young's modulus in direction 2, E2 (MPa).
    pub e2: f64,
    /// Young's modulus in direction 3, E3 (MPa).
    pub e3: f64,
    /// Shear modulus in the 1-2 plane, G12 (MPa).
    pub g12: f64,
    /// Shear modulus in the 1-3 plane, G13 (MPa).
    pub g13: f64,
    /// Shear modulus in the 2-3 plane, G23 (MPa).
    pub g23: f64,
    /// Poisson's ratio ν12 (dimensionless).
    pub nu12: f64,
    /// Poisson's ratio ν13 (dimensionless).
    pub nu13: f64,
    /// Poisson's ratio ν23 (dimensionless).
    pub nu23: f64,
}

/// A cell holding the material choice for studies that link to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialCell {
    /// Cell id.
    pub id: MaterialCellId,
    /// Cell name.
    pub name: String,
    /// The chosen material, if any.
    pub material: Option<MaterialId>,
    /// Which way the material's directions 1, 2 and 3 point in this cell's studies
    /// (only matters for an orthotropic material). Default: direction 1 along the part's
    /// X, direction 3 along Z. In each part's own axes. Added in file format version 4.
    #[serde(default)]
    pub orientation: MaterialOrientation,
    /// Parts with their own material (file format version 10). Read the material of a part
    /// with `Project::part_material`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<PartMaterial>,
    /// Frames with their own material (file format version 12). Read the material of a
    /// frame with `Project::frame_material`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_frames: Vec<FrameMaterial>,
}

/// The material of one frame of beams, instead of its study's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameMaterial {
    /// The frame.
    pub frame: FrameId,
    /// Its material.
    pub material: MaterialId,
}

/// The material of one part, instead of its study's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartMaterial {
    /// The part.
    pub part: PartId,
    /// Its material.
    pub material: MaterialId,
    /// Which way the material's directions point (the part's own axes, as
    /// [`MaterialCell::orientation`]).
    #[serde(default)]
    pub orientation: MaterialOrientation,
}

impl MaterialCell {
    /// The directions of the study's material, then those of each part's own.
    pub fn orientations(&self) -> impl Iterator<Item = &MaterialOrientation> {
        std::iter::once(&self.orientation).chain(self.own.iter().map(|o| &o.orientation))
    }

    pub(crate) fn orientations_mut(&mut self) -> impl Iterator<Item = &mut MaterialOrientation> {
        std::iter::once(&mut self.orientation)
            .chain(self.own.iter_mut().map(|o| &mut o.orientation))
    }
}

/// One of the part's (world) axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartAxis {
    /// X.
    X,
    /// Y.
    Y,
    /// Z (up).
    Z,
}

impl PartAxis {
    /// The unit vector along the axis.
    pub fn unit(self) -> Vec3 {
        match self {
            Self::X => Vec3::new(1.0, 0.0, 0.0),
            Self::Y => Vec3::new(0.0, 1.0, 0.0),
            Self::Z => Vec3::new(0.0, 0.0, 1.0),
        }
    }

    /// "X", "Y" or "Z".
    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
}

/// Which material direction a picked face's normal gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalIs {
    /// The face normal is direction 1 (grain or print path).
    Direction1,
    /// The face normal is direction 3 (layers stacked along it, e.g. the print bed).
    Direction3,
}

/// How the user chose the material directions of a material cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OrientationSource {
    /// Along the part's axes: direction 1 along `direction1`, direction 3 along
    /// `stacked` ("layers stacked in Z" for 3D printing). The two must differ.
    PartAxes {
        /// The axis of direction 1 (grain or print path).
        direction1: PartAxis,
        /// The axis the layers are stacked along (direction 3).
        stacked: PartAxis,
    },
    /// Direction 1 along a picked straight edge; direction 3 is the `stacked` axis made
    /// square to it.
    Edge {
        /// Direction of the edge in the part's own axes (need not be unit length; must not
        /// be zero). An edge picked on a turned part is turned back first.
        direction: Vec3,
        /// The axis the layers are stacked along (direction 3, made square to the edge).
        stacked: PartAxis,
    },
    /// From the normal of a picked flat face: the normal is direction 1 or 3
    /// (`normal_is`), and the other of those two is the `other` axis made square to the
    /// normal.
    Face {
        /// The part the face is on.
        part: PartId,
        /// The face; `None` when a re-imported CAD file no longer has it (the
        /// directions are then kept as they were, and `Project::warnings` says so).
        face: Option<FaceId>,
        /// Which direction the normal gives.
        normal_is: NormalIs,
        /// The part axis that gives the other direction (3 when the normal is 1, 1 when
        /// the normal is 3), made square to the normal.
        other: PartAxis,
    },
}

/// The material directions of a material cell: how they were chosen, and the resolved
/// unit vectors (at right angles, right-handed: direction 1 × direction 2 = direction 3).
/// They are in the part's own axes, as in its CAD file, so that they turn with the part
/// (owner decision 2026-12-22); for a part that is not turned these are the world axes.
/// `Project::part_directions` gives them as they point now. Built by
/// `crate::orthotropic::resolve_orientation`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialOrientation {
    /// How the directions were chosen.
    pub source: OrientationSource,
    /// Direction 1 (unit).
    pub direction1: Vec3,
    /// Direction 2 (unit).
    pub direction2: Vec3,
    /// Direction 3 (unit).
    pub direction3: Vec3,
}

impl Default for MaterialOrientation {
    /// Direction 1 along X, direction 3 along Z (so direction 2 along Y).
    fn default() -> Self {
        Self {
            source: OrientationSource::PartAxes {
                direction1: PartAxis::X,
                stacked: PartAxis::Z,
            },
            direction1: PartAxis::X.unit(),
            direction2: PartAxis::Y.unit(),
            direction3: PartAxis::Z.unit(),
        }
    }
}

impl MaterialOrientation {
    /// True for the default (direction 1 along X, direction 3 along Z).
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The directions as they point on `part` where it stands now. Exactly the same for a
    /// part that is not turned.
    pub fn on(&self, part: &Part) -> Self {
        let Some(place) = &part.placement else {
            return self.clone();
        };
        Self {
            source: self.source.clone(),
            direction1: place.direction(self.direction1),
            direction2: place.direction(self.direction2),
            direction3: place.direction(self.direction3),
        }
    }
}

/// Element order. Tet4/Tri3 are linear; Tet10/Tri6 are quadratic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementOrder {
    /// Tet4 / Tri3 (draft, default).
    #[default]
    Linear,
    /// Tet10 / Tri6 (high quality).
    Quadratic,
}

/// Mesh size choice.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MeshSize {
    /// Chosen automatically.
    #[default]
    Auto,
    /// Fixed target element size.
    Value {
        /// Element size (mm).
        size: f64,
    },
}

/// Where a mesh control applies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MeshRegion {
    /// Faces or edges.
    Target {
        /// What to refine.
        target: Target,
    },
    /// A ball.
    Sphere {
        /// Centre (mm).
        centre: Vec3,
        /// Radius (mm).
        radius: f64,
    },
    /// An axis-aligned box.
    Box {
        /// Minimum corner (mm).
        min: Vec3,
        /// Maximum corner (mm).
        max: Vec3,
    },
}

/// A local mesh refinement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshControl {
    /// Region it applies to.
    pub region: MeshRegion,
    /// Element size in the region (mm).
    pub size: f64,
    /// Growth rate away from the region (dimensionless, > 1).
    pub growth: f64,
}

/// Meshing options.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MeshSettings {
    /// Element order.
    pub element: ElementOrder,
    /// Global size.
    pub size: MeshSize,
    /// Smallest allowed element size (mm).
    pub min_size: Option<f64>,
    /// Elements per full circle on curved edges.
    pub curvature: Option<u32>,
    /// Local refinements.
    pub controls: Vec<MeshControl>,
    /// Adaptive meshing: run, make the mesh finer where the error is large, run again
    /// (file format version 9). `None` = off (left out of the file). The other settings
    /// are the mesh the first pass starts from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptive: Option<AdaptiveSettings>,
    /// Draft elements (Tri3) for the parts calculated as shells. They have high-quality
    /// elements (Tri6) unless this is set, whatever `element` says for the solids (owner
    /// decision 2026-12-23; file format version 12). Left out of the file when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft_shells: bool,
}

/// When adaptive meshing stops: at the target error, or at a limit, whichever comes
/// first (owner decision 2026-12-21, `docs/UI.md`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AdaptiveSettings {
    /// Stop when the estimated error of the whole model is at most this (%).
    pub target_percent: f64,
    /// Most passes (runs), the first one included.
    pub max_passes: u32,
    /// Most nodes in the mesh of a pass.
    pub max_nodes: u64,
}

impl Default for AdaptiveSettings {
    fn default() -> Self {
        Self {
            target_percent: 5.0,
            max_passes: 5,
            max_nodes: 300_000,
        }
    }
}

impl AdaptiveSettings {
    /// Largest target error that can be asked for (%).
    pub const MAX_TARGET_PERCENT: f64 = 50.0;
    /// Largest number of passes that can be asked for.
    pub const MAX_PASSES: u32 = 20;
    /// Range of the node limit that can be asked for.
    pub const NODE_RANGE: (u64, u64) = (1_000, 10_000_000);

    /// What is wrong with the values, in plain English (one entry each); empty = fine.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !(self.target_percent > 0.0 && self.target_percent <= Self::MAX_TARGET_PERCENT) {
            out.push(format!(
                "the target error of adaptive meshing must be above 0 % and at most {} %",
                Self::MAX_TARGET_PERCENT
            ));
        }
        if !(1..=Self::MAX_PASSES).contains(&self.max_passes) {
            out.push(format!(
                "the most passes of adaptive meshing must be from 1 to {}",
                Self::MAX_PASSES
            ));
        }
        let (lo, hi) = Self::NODE_RANGE;
        if !(lo..=hi).contains(&self.max_nodes) {
            out.push(format!(
                "the most nodes of adaptive meshing must be from {lo} to {hi}"
            ));
        }
        out
    }
}

/// A cell holding mesh settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshCell {
    /// Cell id.
    pub id: MeshCellId,
    /// Cell name.
    pub name: String,
    /// The settings.
    pub settings: MeshSettings,
}

/// What a fixture, load or mesh control acts on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Target {
    /// Faces of a part (3D).
    Faces {
        /// The part.
        part: PartId,
        /// The faces.
        faces: Vec<FaceId>,
    },
    /// A face group (3D).
    FaceGroup {
        /// The group.
        group: FaceGroupId,
    },
    /// Edges of a section (2D).
    Edges {
        /// The section.
        section: SectionId,
        /// The edges.
        edges: Vec<EdgeId>,
    },
    /// An edge group (2D).
    EdgeGroup {
        /// The group.
        group: EdgeGroupId,
    },
    /// The whole part or section (used by gravity).
    Body,
    /// CAD edges (curves) of a 3D part: a support along a line. Only fixtures of kind
    /// fixed and prescribed displacement may use it (see `Project::validate`). Added in
    /// file format version 5. On a part calculated as a shell also a force along the edges
    /// (see [`crate::validate::load_target_problem`]).
    PartEdges {
        /// The part.
        part: PartId,
        /// The edges.
        edges: Vec<PartEdgeId>,
    },
    /// Beams of a frame, along their whole length (3D; file format version 12).
    Beams {
        /// The frame.
        frame: FrameId,
        /// The beams.
        beams: Vec<BeamId>,
    },
    /// Points of a frame (3D; file format version 12).
    BeamPoints {
        /// The frame.
        frame: FrameId,
        /// The points.
        points: Vec<BeamPointId>,
    },
}

/// What a fixture does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FixtureKind {
    /// No movement at all. On a shell or a beam no turning either.
    Fixed,
    /// Slides in the face plane.
    Roller,
    /// Rotates about a cylinder axis (3D only).
    Hinge,
    /// Prescribed movement; `None` leaves that direction free. On a shell or a beam it never
    /// stops turning, so 0 in all three directions is "held in place, free to turn".
    Displacement {
        /// X (or u / r) displacement (mm).
        x: Option<f64>,
        /// Y (or v / a) displacement (mm).
        y: Option<f64>,
        /// Z displacement (mm), 3D only.
        z: Option<f64>,
        /// The coordinate system whose x, y and z axes the movements are along; `None`
        /// = the global axes (2D: as before). Added in file format version 7; left out
        /// of the file when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        system: Option<CsId>,
    },
    /// A spring support.
    Elastic {
        /// Stiffness per unit area (N/mm³).
        stiffness_per_area: f64,
    },
    /// Holds a round face (a cylinder) in its own directions about the face's axis:
    /// radial, round the axis (tangential) and along the axis. 3D only. Added in file
    /// format version 7.
    Cylindrical {
        /// Radial movement (mm when given).
        radial: Movement,
        /// Movement round the axis (degrees when given: the face turns about the axis).
        tangential: Movement,
        /// Movement along the axis (mm when given).
        axial: Movement,
    },
}

/// What a cylindrical fixture does in one direction.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Movement {
    /// The face may move freely this way.
    Free,
    /// The face cannot move this way.
    Fixed,
    /// The face moves by this amount (mm, or degrees round the axis).
    Given {
        /// The movement (mm; degrees for round the axis).
        value: f64,
    },
}

/// A support.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fixture {
    /// Fixture id.
    pub id: FixtureId,
    /// Name.
    pub name: String,
    /// Temporarily switched off.
    pub suppressed: bool,
    /// What it acts on.
    pub target: Target,
    /// What it does.
    pub kind: FixtureKind,
}

/// A cell holding fixtures.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixtureCell {
    /// Cell id.
    pub id: FixtureCellId,
    /// Cell name.
    pub name: String,
    /// The fixtures.
    pub fixtures: Vec<Fixture>,
}

/// How a force is spread over several faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForceDistribution {
    /// The value is shared between all selected faces.
    Total,
    /// The value applies to each face.
    PerFace,
}

/// Direction of a force load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ForceDirection {
    /// A fixed vector.
    Vector {
        /// Force (N), in global components, or along the axes of `system` when given.
        force: Vec3,
        /// The coordinate system whose axes the components are along; `None` = global.
        /// Added in file format version 7; left out of the file when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        system: Option<CsId>,
    },
    /// Along the face normal.
    Normal {
        /// Magnitude (N); positive pushes into the face.
        magnitude: f64,
    },
}

/// What a load does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LoadKind {
    /// A force.
    Force {
        /// Direction and size.
        direction: ForceDirection,
        /// Total or per face.
        distribution: ForceDistribution,
    },
    /// Pressure.
    Pressure {
        /// Pressure (MPa), a number or an equation of position; positive pushes into the
        /// face. A number is stored as a plain JSON number, as before format version 7.
        value: Magnitude,
    },
    /// Gravity (body load).
    Gravity {
        /// Acceleration (mm/s²); default is `STANDARD_GRAVITY`.
        acceleration: Vec3,
    },
    /// Torque about an axis (3D only). On several points of a frame it is the total, shared
    /// equally; at a point only the direction of the axis matters.
    Torque {
        /// Torque (N·mm).
        value: f64,
        /// The axis.
        axis: Axis,
    },
    /// Bearing load (3D only).
    Bearing {
        /// Force (N).
        force: Vec3,
    },
    /// Remote force/moment/mass (3D only).
    Remote {
        /// Point of application (mm).
        point: Vec3,
        /// Force (N).
        force: Vec3,
        /// Moment (N·mm).
        moment: Vec3,
        /// Point mass (t).
        mass: Option<f64>,
        /// How the point is joined to the faces. Added in file format version 4
        /// (older files: rigid). Left out when saved while it is rigid, so a remote
        /// load from a version 3 file keeps its inputs hash.
        #[serde(default, skip_serializing_if = "RemoteConnection::is_rigid")]
        connection: RemoteConnection,
    },
    /// A force spread over the faces whose size per area may change with position
    /// (file format version 7). Faces (3D) or edges (2D).
    ForcePerArea {
        /// Force per area (MPa = N/mm²), a number or an equation of position.
        value: Magnitude,
        /// Which way it pushes.
        direction: AreaDirection,
    },
    /// A spinning part: the body force of rotation about an axis, from each part's
    /// density, like gravity (file format version 7). Target: the whole part
    /// ([`Target::Body`]).
    Centrifugal {
        /// Speed (revolutions per minute); ω = rpm · 2π / 60 rad/s.
        rpm: f64,
        /// The axis it spins about.
        axis: SpinAxis,
        /// Angular acceleration (rad/s²), positive speeding up in the turning direction
        /// (right-handed about the axis direction). Default 0.
        #[serde(default)]
        angular_acceleration: f64,
    },
}

/// The size of a pressure or force per area: one number, or an equation of position
/// (see [`crate::expr`]). Saved untagged: a number is a plain JSON number (so files from
/// before format version 7 read unchanged), an equation an object with its text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Magnitude {
    /// The same value everywhere.
    Value(f64),
    /// An equation of x, y, z and r (mm) giving the value at each point.
    Equation {
        /// The equation as typed, e.g. `0.1 + 0.02*z`.
        text: String,
        /// The coordinate system the equation's x, y, z and r are in; `None` = global
        /// (r is then the distance from the global Z axis).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        system: Option<CsId>,
    },
}

impl From<f64> for Magnitude {
    fn from(v: f64) -> Self {
        Self::Value(v)
    }
}

impl Magnitude {
    /// The value when it is one number, `None` for an equation.
    pub fn constant(&self) -> Option<f64> {
        match self {
            Self::Value(v) => Some(*v),
            Self::Equation { .. } => None,
        }
    }

    /// The coordinate system of an equation, if it names one.
    pub fn system(&self) -> Option<CsId> {
        match self {
            Self::Value(_) => None,
            Self::Equation { system, .. } => *system,
        }
    }

    /// Checks the value: a finite number, or an equation that parses. Plain message on
    /// error (the equation's message, see [`crate::expr::ExprError`]).
    pub fn check(&self) -> Result<(), String> {
        match self {
            Self::Value(v) if v.is_finite() => Ok(()),
            Self::Value(_) => Err("the value must be a number".into()),
            Self::Equation { text, .. } => crate::expr::Expr::parse(text)
                .map(|_| ())
                .map_err(|e| e.message),
        }
    }

    /// Parses the value into something that can be evaluated at points, with the frame
    /// its variables are in. Refused when the equation does not parse or its coordinate
    /// system does not exist.
    pub fn compile(&self, project: &Project) -> Result<CompiledMagnitude, String> {
        match self {
            Self::Value(v) => Ok(CompiledMagnitude::Value(*v)),
            Self::Equation { text, system } => {
                let expr = crate::expr::Expr::parse(text).map_err(|e| e.message)?;
                let frame = crate::coords::frame_of(project, *system).ok_or_else(|| {
                    format!(
                        "The equation uses coordinate system {}, which does not exist.",
                        system.map_or(0, |s| s.0)
                    )
                })?;
                Ok(CompiledMagnitude::Equation { expr, frame })
            }
        }
    }
}

/// A [`Magnitude`] ready to evaluate at points (see [`Magnitude::compile`]).
#[derive(Debug, Clone, PartialEq)]
pub enum CompiledMagnitude {
    /// The same value everywhere.
    Value(f64),
    /// A parsed equation and the frame its x, y, z, r are in.
    Equation {
        /// The parsed equation.
        expr: crate::expr::Expr,
        /// The frame of its variables.
        frame: crate::coords::Frame,
    },
}

impl CompiledMagnitude {
    /// The value at the global point `p` (mm). May be NaN for an equation (see
    /// [`crate::expr::Expr::eval`]).
    pub fn at(&self, p: Vec3) -> f64 {
        match self {
            Self::Value(v) => *v,
            Self::Equation { expr, frame } => expr.eval(&frame.vars_at(p)),
        }
    }
}

/// Which way a force per area pushes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AreaDirection {
    /// Along the face normal; a positive value pushes into the face (like a pressure).
    Normal,
    /// Along a fixed direction (made unit length): in global components, or along the
    /// axes of `system` when given.
    Vector {
        /// The direction (not zero; its length does not matter).
        direction: Vec3,
        /// The coordinate system of the components; `None` = global.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        system: Option<CsId>,
    },
}

/// The axis a centrifugal load spins about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpinAxis {
    /// The axis of a round face (cylinder or cone).
    Face {
        /// The part.
        part: PartId,
        /// The face.
        face: FaceId,
    },
    /// The axis of a round CAD edge (arc or circle).
    Edge {
        /// The part.
        part: PartId,
        /// The edge.
        edge: PartEdgeId,
    },
    /// A global axis through the origin.
    Global {
        /// Which axis.
        axis: PartAxis,
    },
    /// The Z axis of a local coordinate system.
    System {
        /// The coordinate system.
        system: CsId,
    },
    /// A typed line. A face or edge axis becomes this when a replaced CAD file loses
    /// the picked face or edge (the axis is kept where it was).
    Line {
        /// The line (its direction need not be unit length).
        axis: Axis,
    },
}

/// How a remote load's point is joined to its faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteConnection {
    /// The faces move as one rigid body with the point (they cannot deform).
    #[default]
    Rigid,
    /// The faces may deform; the load is shared out so that it adds up to the same
    /// force and moment about the point.
    Flexible,
}

impl RemoteConnection {
    /// True for [`RemoteConnection::Rigid`] (the default).
    pub fn is_rigid(&self) -> bool {
        *self == Self::Rigid
    }
}

impl LoadKind {
    /// Gravity pointing down (-Z) at standard strength.
    pub fn standard_gravity() -> Self {
        Self::Gravity {
            acceleration: STANDARD_GRAVITY,
        }
    }
}

/// A load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Load {
    /// Load id.
    pub id: LoadId,
    /// Name.
    pub name: String,
    /// Temporarily switched off.
    pub suppressed: bool,
    /// What it acts on.
    pub target: Target,
    /// What it does.
    pub kind: LoadKind,
}

/// A cell holding loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadCell {
    /// Cell id.
    pub id: LoadCellId,
    /// Cell name.
    pub name: String,
    /// The loads.
    pub loads: Vec<Load>,
}

/// Where a 2D section comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SectionSource {
    /// The part cut by a plane.
    Plane {
        /// A point on the plane (mm).
        origin: Vec3,
        /// Plane normal.
        normal: Vec3,
    },
    /// A flat face of the part.
    FlatFace {
        /// The face.
        face: FaceId,
    },
}

/// In-plane axis directions of a section, in world coordinates.
///
/// Both are unit vectors, at right angles, lying in the section plane; the section
/// normal is u × v. For an axisymmetric section `v` points along the symmetry axis and
/// `u` is the radial direction: a point p has r = (p − o)·u and a = (p − o)·v, where o
/// is the axis origin, and the kept half of the shape is where r ≥ 0.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct InPlaneAxes {
    /// First in-plane direction (unit). Axisymmetric: the radial direction.
    pub u: Vec3,
    /// Second in-plane direction (unit). Axisymmetric: along the symmetry axis.
    pub v: Vec3,
}

/// The geometric type of a section edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    /// Straight.
    Line,
    /// Part of a circle.
    Arc,
    /// Anything else.
    Other,
}

/// An edge of a 2D section's shape, with geometric facts. Computed by the caller (the
/// app or CLI, through `simplesim-mesh`) and stored with the section, like
/// [`Part::faces`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionEdge {
    /// Id, local to the section.
    pub id: EdgeId,
    /// Geometric type.
    pub kind: EdgeKind,
    /// Length (mm).
    pub length: f64,
    /// Start point in world coordinates (mm).
    pub start: Vec3,
    /// End point in world coordinates (mm).
    pub end: Vec3,
    /// Point halfway along the edge in world coordinates (mm).
    pub midpoint: Vec3,
    /// Text built from the facts above, used to find "the same edge" when the section
    /// changes.
    pub fingerprint: String,
}

/// A 2D section of a part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Section id.
    pub id: SectionId,
    /// Name.
    pub name: String,
    /// The part it is cut from.
    pub part: PartId,
    /// How it was made.
    pub source: SectionSource,
    /// In-plane axes.
    pub axes: InPlaneAxes,
    /// Symmetry axis (axisymmetric studies only). Lies in the section plane, parallel
    /// to `axes.v` (either sign).
    pub axis: Option<Axis>,
    /// Edges of the 2D shape (shared cheaply between undo states). Empty when not
    /// known (for example in a file from before format version 2).
    pub edges: Arc<Vec<SectionEdge>>,
    /// The section's split points (file format version 9, see [`crate::split`]). While it
    /// has any, `edges` is the divided list. Left out of the file when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub split_points: Vec<crate::split::SplitPoint>,
    /// How the split points divide the shape: its whole edges and their pieces. `None`
    /// when there are no split points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub division: Option<Arc<crate::split::SectionDivision>>,
}

impl Section {
    /// Finds an edge by id.
    pub fn edge(&self, id: EdgeId) -> Option<&SectionEdge> {
        self.edges.iter().find(|e| e.id == id)
    }
}

/// A named set of section edges.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeGroup {
    /// Group id.
    pub id: EdgeGroupId,
    /// Name.
    pub name: String,
    /// The section.
    pub section: SectionId,
    /// Member edges.
    pub edges: Vec<EdgeId>,
}

/// The kind of study.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyKind {
    /// Linear static stress.
    StaticStress,
}

/// Problem dimension.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Dimension {
    /// Full 3D.
    Solid3d,
    /// Thin plate.
    PlaneStress {
        /// Plate thickness (mm).
        thickness: f64,
    },
    /// Long body, per 1 mm of thickness.
    PlaneStrain,
    /// Body of revolution.
    Axisymmetric,
}

impl Dimension {
    /// True for the 2D kinds (everything except `Solid3d`).
    pub fn is_2d(&self) -> bool {
        !matches!(self, Self::Solid3d)
    }
}

/// Where a study stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyStatus {
    /// Results match the setup.
    UpToDate,
    /// Setup changed or never run.
    #[default]
    NeedsReRun,
    /// Currently solving.
    Running,
    /// The last run failed.
    Failed,
}

/// What a run does when the fixtures do not stop the part from moving freely
/// (owner decision 2026-12-18: stop by default; the other two are opt-in, and a run that
/// uses one says so).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FreeParts {
    /// Stop and say what is missing (default).
    #[default]
    Stop,
    /// Add very soft springs to the ground so the run can finish.
    SoftSprings,
    /// Balance the loads with the part's own inertia (inertia relief).
    InertiaRelief,
}

impl FreeParts {
    /// True for [`FreeParts::Stop`] (the default).
    pub fn is_stop(&self) -> bool {
        *self == Self::Stop
    }
}

/// Solver options of a study. A default field is left out when saved, so the default
/// settings are written as `{}`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SolverSettings {
    /// "Parts without enough fixtures": what a run does when the part can move freely.
    /// Added in file format version 4 (older files: stop).
    #[serde(default, skip_serializing_if = "FreeParts::is_stop")]
    pub free_parts: FreeParts,
}

/// A study: one analysis set-up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Study {
    /// Study id.
    pub id: StudyId,
    /// Name.
    pub name: String,
    /// Kind of analysis.
    pub kind: StudyKind,
    /// 3D or 2D flavour.
    pub dimension: Dimension,
    /// The section (2D studies only).
    pub section: Option<SectionId>,
    /// The part analysed; the first one of a study with several (see
    /// [`crate::Study::parts`]).
    pub part: Option<PartId>,
    /// Material cell used.
    pub material_cell: MaterialCellId,
    /// Mesh cell used.
    pub mesh_cell: MeshCellId,
    /// Fixture cell used.
    pub fixture_cell: FixtureCellId,
    /// Load cell used.
    pub load_cell: LoadCellId,
    /// Solver options.
    pub solver_settings: SolverSettings,
    /// Current status.
    pub status: StudyStatus,
    /// More parts, joints and connectors (file format version 10). Left out of the file
    /// for a study with one part and no connectors.
    #[serde(default, skip_serializing_if = "crate::assembly::Assembly::is_empty")]
    pub assembly: crate::assembly::Assembly,
    /// Its fine models, each a small area with its own fine mesh (file format version 11).
    /// Left out of the file when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fine_models: Vec<crate::fine_model::FineModel>,
}

macro_rules! lookups {
    ($($field:ident, $ty:ident, $idty:ident, $get:ident, $get_mut:ident);* $(;)?) => {
        impl Project {$(
            /// Finds an object by id.
            pub fn $get(&self, id: $idty) -> Option<&$ty> {
                self.$field.iter().find(|o| o.id == id)
            }
            /// Finds an object by id, for editing.
            pub fn $get_mut(&mut self, id: $idty) -> Option<&mut $ty> {
                self.$field.iter_mut().find(|o| o.id == id)
            }
        )*}
    };
}

lookups! {
    parts, Part, PartId, part, part_mut;
    face_groups, FaceGroup, FaceGroupId, face_group, face_group_mut;
    materials, Material, MaterialId, material, material_mut;
    material_cells, MaterialCell, MaterialCellId, material_cell, material_cell_mut;
    mesh_cells, MeshCell, MeshCellId, mesh_cell, mesh_cell_mut;
    fixture_cells, FixtureCell, FixtureCellId, fixture_cell, fixture_cell_mut;
    load_cells, LoadCell, LoadCellId, load_cell, load_cell_mut;
    sections, Section, SectionId, section, section_mut;
    edge_groups, EdgeGroup, EdgeGroupId, edge_group, edge_group_mut;
    studies, Study, StudyId, study, study_mut;
    coordinate_systems, CoordinateSystem, CsId, coordinate_system, coordinate_system_mut;
    design_studies, DesignStudy, DesignStudyId, design_study, design_study_mut;
    frames, BeamFrame, FrameId, frame, frame_mut;
    cross_sections, CrossSection, CrossSectionId, cross_section, cross_section_mut;
}

impl Project {
    /// An empty project in mm-N-MPa.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            name: name.into(),
            display_units: DisplayUnits::MmNMpa,
            next_id: 1,
            parts: Vec::new(),
            face_groups: Vec::new(),
            materials: Vec::new(),
            material_cells: Vec::new(),
            mesh_cells: Vec::new(),
            fixture_cells: Vec::new(),
            load_cells: Vec::new(),
            sections: Vec::new(),
            edge_groups: Vec::new(),
            studies: Vec::new(),
            links: Vec::new(),
            coordinate_systems: Vec::new(),
            design_studies: Vec::new(),
            report: crate::report::ReportSettings::default(),
            frames: Vec::new(),
            cross_sections: Vec::new(),
        }
    }

    /// Hands out the next unused global id (1, 2, 3, ...).
    pub fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Finds the name of any object (including fixtures and loads) by global id.
    pub fn name_of(&self, id: u64) -> Option<&str> {
        macro_rules! find {
            ($($f:ident),*) => {$(
                if let Some(o) = self.$f.iter().find(|o| o.id.0 == id) { return Some(&o.name); }
            )*};
        }
        find!(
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
        for c in &self.fixture_cells {
            if let Some(f) = c.fixtures.iter().find(|f| f.id.0 == id) {
                return Some(&f.name);
            }
        }
        for c in &self.load_cells {
            if let Some(l) = c.loads.iter().find(|l| l.id.0 == id) {
                return Some(&l.name);
            }
        }
        for s in &self.studies {
            if let Some(j) = s.joint(JointId(id)) {
                return Some(&j.name);
            }
            if let Some(c) = s.connector(ConnectorId(id)) {
                return Some(&c.name);
            }
            if let Some(f) = s.fine_model(FineModelId(id)) {
                return Some(&f.name);
            }
        }
        self.split_names()
            .into_iter()
            .find(|(i, _)| i.0 == id)
            .map(|(_, name)| name)
    }
}
