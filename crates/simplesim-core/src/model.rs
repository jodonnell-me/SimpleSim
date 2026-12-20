//! The project data model. See `docs/DATA_MODEL.md`.
//!
//! Units: mm, N, MPa, t, s; Z is up. Every numeric field documents its unit.

use crate::geom::{Axis, STANDARD_GRAVITY, Vec3};
use crate::ids::*;
use crate::units::DisplayUnits;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Current `.ssim` format version.
pub const FORMAT_VERSION: u32 = 6;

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
}

/// An embedded STEP file. The bytes are stored in `parts/<id>.step`, not in JSON.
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

/// One CAD part (one body in v1).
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
}

impl Part {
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
    /// X, direction 3 along Z. Added in file format version 4.
    #[serde(default)]
    pub orientation: MaterialOrientation,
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
        /// Direction of the edge (need not be unit length; must not be zero).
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
/// unit vectors (in world axes, at right angles, right-handed: direction 1 × direction 2
/// = direction 3), so the solver needs no geometry. Built by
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
    /// file format version 5.
    PartEdges {
        /// The part.
        part: PartId,
        /// The edges.
        edges: Vec<PartEdgeId>,
    },
}

/// What a fixture does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FixtureKind {
    /// No movement at all.
    Fixed,
    /// Slides in the face plane.
    Roller,
    /// Rotates about a cylinder axis (3D only).
    Hinge,
    /// Prescribed movement; `None` leaves that direction free.
    Displacement {
        /// X (or u / r) displacement (mm).
        x: Option<f64>,
        /// Y (or v / a) displacement (mm).
        y: Option<f64>,
        /// Z displacement (mm), 3D only.
        z: Option<f64>,
    },
    /// A spring support.
    Elastic {
        /// Stiffness per unit area (N/mm³).
        stiffness_per_area: f64,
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
        /// Force (N).
        force: Vec3,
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
        /// Pressure (MPa); positive pushes into the face.
        value: f64,
    },
    /// Gravity (body load).
    Gravity {
        /// Acceleration (mm/s²); default is `STANDARD_GRAVITY`.
        acceleration: Vec3,
    },
    /// Torque about an axis (3D only).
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
    /// The part analysed.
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
            studies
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
        None
    }
}
