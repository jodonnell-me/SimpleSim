//! The case model: everything that defines one benchmark, as plain data.
//!
//! A [`Case`] names its geometry, material, fixtures and loads (faces are picked by
//! geometric predicates on the face facts that CAD import gives, never by id), the
//! quantities to measure with their reference values and sources, and the mesh sizes.
//! The runner turns it into a project through `simplesim_core` commands, exactly as a
//! user (or the command line) would.

use serde::{Deserialize, Serialize};
use simplesim_core::run::FeMesh;
use simplesim_core::{
    Dimension, EdgeId, EdgeKind, Face, FaceId, FaceKind, FixtureKind, LoadKind, PartEdge,
    PartEdgeId, SectionEdge,
};
use simplesim_mesh::Solid;

/// How much of the suite a run covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Every pull request: small, fast meshes.
    Pr,
    /// The nightly run: everything.
    Nightly,
}

impl Level {
    /// Reads "pr" or "nightly".
    pub fn parse(text: &str) -> Option<Level> {
        match text {
            "pr" => Some(Level::Pr),
            "nightly" => Some(Level::Nightly),
            _ => None,
        }
    }

    /// "pr" or "nightly".
    pub fn name(self) -> &'static str {
        match self {
            Level::Pr => "pr",
            Level::Nightly => "nightly",
        }
    }
}

/// Where the part comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    /// Built in Rust with [`simplesim_mesh::build_step`] (analytical cases).
    Built(Solid),
    /// A STEP file under `verification/models/` in the repository (e.g. `"le10.step"`).
    StepFile(String),
    /// Surfaces written in Gmsh's script language, in mm (see
    /// [`simplesim_mesh::testing::cad_of_script`]), imported from a STEP file and calculated as a
    /// shell. The surface is the middle of the sheet.
    Surfaces {
        /// The script.
        script: String,
        /// Thickness of all faces (mm).
        thickness: f64,
    },
}

/// Constraints on a face's facts. A face is picked when it meets every constraint that is
/// set. Build one with [`FacePick::plane`], [`FacePick::cylinder`] or [`FacePick::any`]
/// and narrow it with the `with_*` methods.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FacePick {
    /// Required geometric type.
    pub kind: Option<FaceKind>,
    /// Required outward unit normal (planes), compared within 1e-6 per component.
    pub normal: Option<[f64; 3]>,
    /// Required plane offset: centre of area dotted with `normal`, in mm (e.g. 0 for
    /// "the face at x = 0" with normal -X). Needs `normal`.
    pub offset: Option<f64>,
    /// Required radius (cylinders and spheres), in mm.
    pub radius: Option<f64>,
    /// Required centre of area (mm).
    pub centre: Option<[f64; 3]>,
}

/// Distance (mm) within which CAD face facts count as equal.
const GEOMETRY_TOLERANCE: f64 = 1e-4;

impl FacePick {
    /// Any face (narrow it down with the `with_*` methods).
    pub fn any() -> FacePick {
        FacePick::default()
    }

    /// A plane with outward `normal` whose centre lies at `offset` along it:
    /// `plane([-1.0, 0.0, 0.0], 0.0)` is "the plane facing -X at x = 0";
    /// `plane([1.0, 0.0, 0.0], 100.0)` is the plane facing +X at x = 100.
    pub fn plane(normal: [f64; 3], offset: f64) -> FacePick {
        FacePick {
            kind: Some(FaceKind::Plane),
            normal: Some(normal),
            offset: Some(offset),
            ..FacePick::default()
        }
    }

    /// A cylindrical face of the given radius (mm).
    pub fn cylinder(radius: f64) -> FacePick {
        FacePick {
            kind: Some(FaceKind::Cylinder),
            radius: Some(radius),
            ..FacePick::default()
        }
    }

    /// Also require the face's centre of area to be at `centre` (mm).
    pub fn with_centre(mut self, centre: [f64; 3]) -> FacePick {
        self.centre = Some(centre);
        self
    }

    /// Also require the geometric type.
    pub fn with_kind(mut self, kind: FaceKind) -> FacePick {
        self.kind = Some(kind);
        self
    }

    /// Whether `face` meets every constraint.
    pub fn matches(&self, face: &Face) -> bool {
        let close = |a: f64, b: f64| (a - b).abs() <= GEOMETRY_TOLERANCE;
        if self.kind.is_some_and(|k| k != face.kind) {
            return false;
        }
        if let Some(n) = self.normal {
            let Some(fn_) = face.normal else {
                return false;
            };
            if !(close(fn_.x, n[0]) && close(fn_.y, n[1]) && close(fn_.z, n[2])) {
                return false;
            }
            if let Some(d) = self.offset
                && !close(
                    fn_.x * face.centroid.x + fn_.y * face.centroid.y + fn_.z * face.centroid.z,
                    d,
                )
            {
                return false;
            }
        }
        if let Some(r) = self.radius
            && !face.radius.is_some_and(|fr| close(fr, r))
        {
            return false;
        }
        if let Some(c) = self.centre
            && !(close(face.centroid.x, c[0])
                && close(face.centroid.y, c[1])
                && close(face.centroid.z, c[2]))
        {
            return false;
        }
        true
    }

    /// Short text for error messages.
    pub fn describe(&self) -> String {
        format!("{self:?}")
    }
}

/// Which faces a fixture, load or measurement refers to: the union of its picks. Each
/// pick must match at least one face.
pub type FaceSet = Vec<FacePick>;

/// A material (the benchmark's own, not from the starter library).
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialSpec {
    /// Young's modulus E (MPa).
    pub youngs_modulus: f64,
    /// Poisson's ratio.
    pub poisson_ratio: f64,
    /// Density (t/mm³).
    pub density: f64,
    /// Yield strength (MPa), if the case needs a factor of safety.
    pub yield_strength: Option<f64>,
    /// Orthotropic values, for a case with a material stiffer in one direction (the
    /// default material directions are used: 1 along X, 3 along Z). `None`: the same in
    /// every direction.
    pub orthotropic: Option<simplesim_core::Orthotropic>,
}

/// A support, by the faces it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct FixtureSpec {
    /// Name shown in the project.
    pub name: String,
    /// The faces it holds.
    pub faces: FaceSet,
    /// What it does (`Fixed`, `Roller`, `Displacement`, ...).
    pub kind: FixtureKind,
}

/// A load, by the faces it acts on.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadSpec {
    /// Name shown in the project.
    pub name: String,
    /// The faces it acts on.
    pub faces: FaceSet,
    /// What it does (`Force`, `Pressure`, `Torque`, ...).
    pub kind: LoadKind,
}

/// A result component to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Component {
    /// Displacement in X (mm).
    Ux,
    /// Displacement in Y (mm).
    Uy,
    /// Displacement in Z (mm).
    Uz,
    /// Length of the displacement vector (mm).
    DisplacementMagnitude,
    /// Normal stress in X (MPa).
    Sxx,
    /// Normal stress in Y (MPa).
    Syy,
    /// Normal stress in Z (MPa).
    Szz,
    /// Shear stress in the XY plane (MPa).
    Sxy,
    /// Shear stress in the YZ plane (MPa).
    Syz,
    /// Shear stress in the ZX plane (MPa).
    Szx,
    /// Von Mises stress (MPa).
    VonMises,
}

/// Whether a quantity is a displacement or a stress: they have different pass bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuantityKind {
    /// A displacement.
    Displacement,
    /// A stress.
    Stress,
}

impl Component {
    /// Displacement or stress.
    pub fn kind(self) -> QuantityKind {
        match self {
            Component::Ux | Component::Uy | Component::Uz | Component::DisplacementMagnitude => {
                QuantityKind::Displacement
            }
            _ => QuantityKind::Stress,
        }
    }

    /// The component's value at a node, from the solved fields.
    pub fn at_node(self, fields: &Fields, node: usize) -> f64 {
        let u = fields.displacement[node];
        let s = fields.stress[node];
        match self {
            Component::Ux => u[0],
            Component::Uy => u[1],
            Component::Uz => u[2],
            Component::DisplacementMagnitude => (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt(),
            Component::Sxx => s[0],
            Component::Syy => s[1],
            Component::Szz => s[2],
            Component::Sxy => s[3],
            Component::Syz => s[4],
            Component::Szx => s[5],
            Component::VonMises => fields.von_mises[node],
        }
    }
}

/// Where a quantity is read.
#[derive(Debug, Clone, PartialEq)]
pub enum Location {
    /// At a point (mm), interpolated with the element shape functions. Points on the
    /// surface are fine.
    Point([f64; 3]),
    /// The value of greatest size (sign kept) among the corner nodes of the picked faces.
    MaxOnFaces(FaceSet),
}

/// One measured quantity with its published reference value.
#[derive(Debug, Clone, PartialEq)]
pub struct Measure {
    /// Short name, e.g. "tip deflection".
    pub name: String,
    /// What to read.
    pub component: Component,
    /// Where to read it.
    pub location: Location,
    /// The reference value (mm or MPa, with sign).
    pub reference: f64,
    /// Where the reference value comes from: book and page, or document section. Never
    /// empty.
    pub source: String,
}

/// The solved fields a measurement reads, indexed like `mesh.nodes`.
#[derive(Debug, Clone, PartialEq)]
pub struct Fields {
    /// Displacement of each node (mm).
    pub displacement: Vec<[f64; 3]>,
    /// Stress of each node (MPa; xx, yy, zz, xy, yz, zx).
    pub stress: Vec<[f64; 6]>,
    /// Von Mises stress of each node (MPa).
    pub von_mises: Vec<f64>,
}

/// Extra bench-only zero-displacement constraints `(node, direction 0..=2)` for a mesh,
/// for set-ups the app cannot express (for example NAFEMS LE10's line support). A case
/// that sets this is solved with `simplesim_solver::solve_with_extra_constraints`.
pub type ExtraConstraints = fn(&FeMesh) -> Vec<(usize, usize)>;

/// Which edges of a 2D section a fixture or load refers to. Edges are found by their
/// geometry (never by id), like faces in 3D.
#[derive(Debug, Clone, PartialEq)]
pub enum EdgePick {
    /// Edges whose start, end and midpoint all lie on the plane `normal . p = offset`
    /// (mm, `normal` a unit vector): "the straight edge at x = 0" is
    /// `OnPlane { normal: [1, 0, 0], offset: 0 }`.
    OnPlane {
        /// Unit normal of the plane.
        normal: [f64; 3],
        /// Offset of the plane along the normal (mm).
        offset: f64,
    },
    /// The edge whose midpoint is `radius` (mm) from the point `centre`, to within 1e-3 mm
    /// (arcs of a circle about `centre`).
    MidpointRadius {
        /// Centre (mm).
        centre: [f64; 3],
        /// Distance of the edge's midpoint from the centre (mm).
        radius: f64,
    },
    /// Among the curved (not straight) edges, the one whose midpoint is farthest from, or
    /// nearest to, `centre`.
    Curved {
        /// Reference point (mm).
        centre: [f64; 3],
        /// True: the farthest curved edge; false: the nearest.
        farthest: bool,
    },
}

/// Distance (mm) within which section edge facts count as equal.
const EDGE_TOLERANCE: f64 = 1e-3;

impl EdgePick {
    /// Short text for error messages.
    pub fn describe(&self) -> String {
        format!("{self:?}")
    }

    /// The ids of the edges of `edges` this pick selects (empty when none).
    pub fn select(&self, edges: &[SectionEdge]) -> Vec<EdgeId> {
        let p = |v: &simplesim_core::Vec3| [v.x, v.y, v.z];
        let dist = |a: [f64; 3], b: [f64; 3]| {
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
        };
        match self {
            EdgePick::OnPlane { normal, offset } => {
                let off = |q: [f64; 3]| q[0] * normal[0] + q[1] * normal[1] + q[2] * normal[2];
                edges
                    .iter()
                    .filter(|e| {
                        [&e.start, &e.end, &e.midpoint]
                            .iter()
                            .all(|v| (off(p(v)) - offset).abs() <= EDGE_TOLERANCE)
                    })
                    .map(|e| e.id)
                    .collect()
            }
            EdgePick::MidpointRadius { centre, radius } => edges
                .iter()
                .filter(|e| (dist(p(&e.midpoint), *centre) - radius).abs() <= EDGE_TOLERANCE)
                .map(|e| e.id)
                .collect(),
            EdgePick::Curved { centre, farthest } => {
                let mut best: Option<(EdgeId, f64)> = None;
                for e in edges.iter().filter(|e| e.kind != EdgeKind::Line) {
                    let d = dist(p(&e.midpoint), *centre);
                    let better = best.is_none_or(|(_, b)| if *farthest { d > b } else { d < b });
                    if better {
                        best = Some((e.id, d));
                    }
                }
                best.into_iter().map(|(id, _)| id).collect()
            }
        }
    }
}

/// The ids of the edges picked by `set`. Each pick must match at least one edge.
pub fn resolve_edges(edges: &[SectionEdge], set: &[EdgePick]) -> Result<Vec<EdgeId>, String> {
    let mut out: Vec<EdgeId> = Vec::new();
    for pick in set {
        let found = pick.select(edges);
        if found.is_empty() {
            return Err(format!(
                "no edge of the 2D shape matches {}",
                pick.describe()
            ));
        }
        for id in found {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    Ok(out)
}

/// Which CAD edges of a 3D part a support holds. Edges are found by their geometry
/// (never by id), like faces.
#[derive(Debug, Clone, PartialEq)]
pub enum PartEdgePick {
    /// Among the curved (not straight) edges whose start, end and midpoint all lie on the
    /// plane `normal . p = offset` (mm, `normal` a unit vector, within 1e-3 mm), the one
    /// whose midpoint is farthest from (or nearest to) `centre`.
    CurvedOnPlane {
        /// Unit normal of the plane.
        normal: [f64; 3],
        /// Offset of the plane along the normal (mm).
        offset: f64,
        /// Reference point (mm).
        centre: [f64; 3],
        /// True: the farthest such edge; false: the nearest.
        farthest: bool,
    },
    /// Every edge whose start, end and midpoint all lie on each of these planes
    /// `normal . p = offset` (mm, `normal` a unit vector, within 1e-3 mm).
    OnPlanes(Vec<([f64; 3], f64)>),
}

impl PartEdgePick {
    /// Short text for error messages.
    pub fn describe(&self) -> String {
        format!("{self:?}")
    }

    /// The ids of the edges of `edges` this pick selects (empty when none).
    pub fn select(&self, edges: &[PartEdge]) -> Vec<PartEdgeId> {
        let p = |v: &simplesim_core::Vec3| [v.x, v.y, v.z];
        match self {
            PartEdgePick::CurvedOnPlane {
                normal,
                offset,
                centre,
                farthest,
            } => {
                let off = |q: [f64; 3]| q[0] * normal[0] + q[1] * normal[1] + q[2] * normal[2];
                let dist = |a: [f64; 3]| {
                    ((a[0] - centre[0]).powi(2)
                        + (a[1] - centre[1]).powi(2)
                        + (a[2] - centre[2]).powi(2))
                    .sqrt()
                };
                let mut best: Option<(PartEdgeId, f64)> = None;
                for e in edges.iter().filter(|e| {
                    e.kind != EdgeKind::Line
                        && [&e.start, &e.end, &e.midpoint]
                            .iter()
                            .all(|v| (off(p(v)) - offset).abs() <= EDGE_TOLERANCE)
                }) {
                    let d = dist(p(&e.midpoint));
                    let better = best.is_none_or(|(_, b)| if *farthest { d > b } else { d < b });
                    if better {
                        best = Some((e.id, d));
                    }
                }
                best.into_iter().map(|(id, _)| id).collect()
            }
            PartEdgePick::OnPlanes(planes) => (edges.iter())
                .filter(|e| {
                    let ends = [&e.start, &e.end, &e.midpoint].map(p);
                    planes.iter().all(|(n, offset)| {
                        let off = |q: &[f64; 3]| q[0] * n[0] + q[1] * n[1] + q[2] * n[2];
                        ends.iter()
                            .all(|q| (off(q) - offset).abs() <= EDGE_TOLERANCE)
                    })
                })
                .map(|e| e.id)
                .collect(),
        }
    }
}

/// The ids of the part edges picked by `set`. Each pick must match at least one edge.
pub fn resolve_part_edges(
    edges: &[PartEdge],
    set: &[PartEdgePick],
) -> Result<Vec<PartEdgeId>, String> {
    let mut out: Vec<PartEdgeId> = Vec::new();
    for pick in set {
        let found = pick.select(edges);
        if found.is_empty() {
            return Err(format!("no edge of the part matches {}", pick.describe()));
        }
        for id in found {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    Ok(out)
}

/// A load on CAD edges of a shell.
#[derive(Debug, Clone, PartialEq)]
pub struct PartEdgeLoadSpec {
    /// Name shown in the project.
    pub name: String,
    /// The edges it acts on.
    pub edges: Vec<PartEdgePick>,
    /// What it does.
    pub kind: LoadKind,
}

/// A support on CAD edges of a 3D part (a support along a line).
#[derive(Debug, Clone, PartialEq)]
pub struct PartEdgeFixtureSpec {
    /// Name shown in the project.
    pub name: String,
    /// The edges it holds.
    pub edges: Vec<PartEdgePick>,
    /// What it does (`Fixed` or `Displacement`).
    pub kind: FixtureKind,
}

/// A support on section edges.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeFixtureSpec {
    /// Name shown in the project.
    pub name: String,
    /// The edges it holds.
    pub edges: Vec<EdgePick>,
    /// What it does (`Fixed`, `Roller`, ...).
    pub kind: FixtureKind,
}

/// A load on section edges.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeLoadSpec {
    /// Name shown in the project.
    pub name: String,
    /// The edges it acts on.
    pub edges: Vec<EdgePick>,
    /// What it does (`Pressure`, `Force`, ...).
    pub kind: LoadKind,
}

/// How the 2D section is cut from the part.
#[derive(Debug, Clone, PartialEq)]
pub enum SectionFrom {
    /// A flat face of the part (found by its facts); the in-plane axes are suggested.
    FlatFace(FacePick),
    /// The upright plane through the symmetry axis (`SectionSpec::axis` must be set).
    ThroughAxis,
}

/// The 2D section of a case.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionSpec {
    /// Where the section comes from.
    pub from: SectionFrom,
    /// In-plane axes `(u, v)` (unit vectors); `None` lets the mesher suggest them. For an
    /// axisymmetric section `v` is along the axis and `u` points to the kept side.
    pub axes: Option<([f64; 3], [f64; 3])>,
    /// Symmetry axis `(origin, direction)` for an axisymmetric section.
    pub axis: Option<([f64; 3], [f64; 3])>,
}

/// The 2D set-up of a case: dimension, section, edge fixtures and edge loads. A case
/// with this set runs through `simplesim_mesh::mesh_section` and
/// `simplesim_solver::run_study_2d` on Tri3 (draft) and Tri6 (high quality) meshes; its
/// `fixtures` and `loads` (face based) stay empty.
#[derive(Debug, Clone, PartialEq)]
pub struct TwoD {
    /// Plane stress (with its thickness), plane strain or axisymmetric.
    pub dimension: Dimension,
    /// The section.
    pub section: SectionSpec,
    /// Supports on edges.
    pub fixtures: Vec<EdgeFixtureSpec>,
    /// Loads on edges.
    pub loads: Vec<EdgeLoadSpec>,
}

/// One benchmark.
#[derive(Debug, Clone)]
pub struct Case {
    /// Unique short name, used with `--case`, e.g. "bar".
    pub name: String,
    /// One plain-English sentence.
    pub description: String,
    /// The part.
    pub geometry: Geometry,
    /// The material.
    pub material: MaterialSpec,
    /// Supports.
    pub fixtures: Vec<FixtureSpec>,
    /// Loads.
    pub loads: Vec<LoadSpec>,
    /// What to measure and compare.
    pub measures: Vec<Measure>,
    /// Gated cases fail the run when the Tet10 results leave the pass bands. Tet4 is only
    /// ever recorded.
    pub gated: bool,
    /// Element sizes (mm) for the coarse, medium and fine mesh: strictly decreasing.
    pub sizes: [f64; 3],
    /// The lowest level that runs the case (`Pr` cases also run nightly).
    pub level: Level,
    /// The lowest level that runs the case's fine mesh. Normally `Pr`. A case whose fine
    /// mesh is `Nightly` runs only its coarse, medium and automatic meshes at the
    /// pull-request level, to keep that run within its time budget. Its fine-mesh band and
    /// "error falls from medium to fine" checks then run in the nightly benchmarks only,
    /// and the pull-request report says so. The bands themselves are the same.
    pub fine_level: Level,
    /// Bench-only constraints, if the case needs them.
    pub extra_constraints: Option<ExtraConstraints>,
    /// Supports on CAD edges of the part (a support along a line, `Target::PartEdges`),
    /// added like `fixtures` through the normal app path. 3D cases only.
    pub part_edge_fixtures: Vec<PartEdgeFixtureSpec>,
    /// Loads on CAD edges of the part (`Target::PartEdges`). Shells only.
    pub part_edge_loads: Vec<PartEdgeLoadSpec>,
    /// Set for a 2D case (plane stress, plane strain, axisymmetric): the section, edge
    /// fixtures and edge loads. Gated on Tri6; Tri3 is only recorded.
    pub two_d: Option<TwoD>,
}

impl Case {
    /// Whether the part is calculated as a shell.
    pub fn is_shell(&self) -> bool {
        matches!(self.geometry, Geometry::Surfaces { .. })
    }

    /// Name of the high quality element the case is gated on: "Tri6" (2D), "Shell6" (shells) or
    /// "Tet10".
    pub fn high_element(&self) -> &'static str {
        if self.two_d.is_some() {
            "Tri6"
        } else if self.is_shell() {
            "Shell6"
        } else {
            "Tet10"
        }
    }

    /// Name of the draft element: "Tri3" (2D), "Shell3" (shells) or "Tet4".
    pub fn draft_element(&self) -> &'static str {
        if self.two_d.is_some() {
            "Tri3"
        } else if self.is_shell() {
            "Shell3"
        } else {
            "Tet4"
        }
    }

    /// Checks the case itself is well formed (used by the tests and by the runner before
    /// it starts): sizes strictly decreasing and positive, sources present, at least one
    /// fixture, load and measure.
    pub fn check(&self) -> Result<(), String> {
        if self.two_d.is_some() && !self.part_edge_fixtures.is_empty() {
            return Err(format!(
                "case '{}': supports on part edges are for 3D cases",
                self.name
            ));
        }
        if !self.is_shell() && !self.part_edge_loads.is_empty() {
            return Err(format!(
                "case '{}': loads on part edges are for shells",
                self.name
            ));
        }
        let [a, b, c] = self.sizes;
        if !(a > b && b > c && c > 0.0 && a.is_finite()) {
            return Err(format!(
                "case '{}': mesh sizes must fall (coarse > medium > fine > 0)",
                self.name
            ));
        }
        if self.name.is_empty() || self.description.is_empty() {
            return Err("a case needs a name and a description".into());
        }
        let (n_fixtures, n_loads) = match &self.two_d {
            Some(t) => (t.fixtures.len(), t.loads.len()),
            None => (
                self.fixtures.len() + self.part_edge_fixtures.len(),
                self.loads.len() + self.part_edge_loads.len(),
            ),
        };
        if self.two_d.is_some() && !(self.fixtures.is_empty() && self.loads.is_empty()) {
            return Err(format!(
                "case '{}': a 2D case holds its fixtures and loads in `two_d`",
                self.name
            ));
        }
        if n_fixtures == 0 || n_loads == 0 || self.measures.is_empty() {
            return Err(format!(
                "case '{}': needs a fixture, a load and a measure",
                self.name
            ));
        }
        for m in &self.measures {
            if m.source.trim().is_empty() {
                return Err(format!(
                    "case '{}', measure '{}': the reference value has no source",
                    self.name, m.name
                ));
            }
            if self.two_d.is_some() && !matches!(m.location, Location::Point(_)) {
                return Err(format!(
                    "case '{}', measure '{}': a 2D case reads values at points",
                    self.name, m.name
                ));
            }
            if !m.reference.is_finite() {
                return Err(format!(
                    "case '{}', measure '{}': the reference value is not a number",
                    self.name, m.name
                ));
            }
        }
        Ok(())
    }
}

/// The ids of the faces picked by `set`. Each pick must match at least one face.
pub fn resolve_faces(faces: &[Face], set: &[FacePick]) -> Result<Vec<FaceId>, String> {
    let mut out: Vec<FaceId> = Vec::new();
    for pick in set {
        let found: Vec<FaceId> = faces
            .iter()
            .filter(|f| pick.matches(f))
            .map(|f| f.id)
            .collect();
        if found.is_empty() {
            return Err(format!("no face of the part matches {}", pick.describe()));
        }
        for id in found {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use simplesim_core::Vec3;

    fn plane(id: u32, normal: [f64; 3], centre: [f64; 3]) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 1.0,
            centroid: Vec3::new(centre[0], centre[1], centre[2]),
            normal: Some(Vec3::new(normal[0], normal[1], normal[2])),
            axis: None,
            radius: None,
            fingerprint: format!("f{id}"),
        }
    }

    #[test]
    fn face_picks_use_the_face_facts() {
        let faces = vec![
            plane(1, [-1.0, 0.0, 0.0], [0.0, 5.0, 5.0]),
            plane(2, [1.0, 0.0, 0.0], [100.0, 5.0, 5.0]),
            plane(3, [1.0, 0.0, 0.0], [50.0, 5.0, 5.0]),
        ];
        let got = resolve_faces(&faces, &[FacePick::plane([-1.0, 0.0, 0.0], 0.0)]).unwrap();
        assert_eq!(got, vec![FaceId(1)]);
        // Offset along the normal: +X at x = 100 is face 2 only.
        let got = resolve_faces(&faces, &[FacePick::plane([1.0, 0.0, 0.0], 100.0)]).unwrap();
        assert_eq!(got, vec![FaceId(2)]);
        // A union, without repeats.
        let got = resolve_faces(
            &faces,
            &[
                FacePick::any().with_kind(FaceKind::Plane),
                FacePick::plane([1.0, 0.0, 0.0], 50.0),
            ],
        )
        .unwrap();
        assert_eq!(got.len(), 3);
        // Nothing matches: a clear error.
        assert!(resolve_faces(&faces, &[FacePick::cylinder(10.0)]).is_err());
    }

    fn edge(id: u32, kind: EdgeKind, start: [f64; 3], end: [f64; 3], mid: [f64; 3]) -> SectionEdge {
        let v = |p: [f64; 3]| Vec3::new(p[0], p[1], p[2]);
        SectionEdge {
            id: EdgeId(id),
            kind,
            length: 1.0,
            start: v(start),
            end: v(end),
            midpoint: v(mid),
            fingerprint: format!("e{id}"),
        }
    }

    #[test]
    fn edge_picks_use_the_edge_facts() {
        let edges = vec![
            edge(
                1,
                EdgeKind::Line,
                [0.0, 1.0, 0.0],
                [0.0, 5.0, 0.0],
                [0.0, 3.0, 0.0],
            ),
            edge(
                2,
                EdgeKind::Line,
                [1.0, 0.0, 0.0],
                [5.0, 0.0, 0.0],
                [3.0, 0.0, 0.0],
            ),
            edge(
                3,
                EdgeKind::Arc,
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.8, 0.6, 0.0],
            ),
            edge(
                4,
                EdgeKind::Other,
                [5.0, 0.0, 0.0],
                [0.0, 5.0, 0.0],
                [3.5, 3.5, 0.0],
            ),
        ];
        let on = |n: [f64; 3], d: f64| EdgePick::OnPlane {
            normal: n,
            offset: d,
        };
        assert_eq!(on([1.0, 0.0, 0.0], 0.0).select(&edges), vec![EdgeId(1)]);
        assert_eq!(on([0.0, 1.0, 0.0], 0.0).select(&edges), vec![EdgeId(2)]);
        let r = EdgePick::MidpointRadius {
            centre: [0.0; 3],
            radius: 1.0,
        };
        assert_eq!(r.select(&edges), vec![EdgeId(3)]);
        let far = EdgePick::Curved {
            centre: [0.0; 3],
            farthest: true,
        };
        let near = EdgePick::Curved {
            centre: [0.0; 3],
            farthest: false,
        };
        assert_eq!(far.select(&edges), vec![EdgeId(4)]);
        assert_eq!(near.select(&edges), vec![EdgeId(3)]);
        // A union without repeats; a pick that matches nothing is an error.
        let got = resolve_edges(&edges, &[far.clone(), far, near]).unwrap();
        assert_eq!(got, vec![EdgeId(4), EdgeId(3)]);
        assert!(resolve_edges(&edges, &[on([0.0, 0.0, 1.0], 9.0)]).is_err());
    }

    #[test]
    fn two_d_cases_hold_their_setup_in_two_d() {
        for c in [
            crate::cases::nafems_le1_2d(),
            crate::cases::lame_axisym(),
            crate::cases::lame_plane_strain(),
            crate::cases::kirsch_2d(),
        ] {
            assert!(c.check().is_ok(), "{:?}", c.check());
            assert_eq!((c.high_element(), c.draft_element()), ("Tri6", "Tri3"));
            assert!(c.gated);
        }
        let mut c = crate::cases::kirsch_2d();
        c.fixtures = crate::cases::bar().fixtures;
        assert!(c.check().unwrap_err().contains("two_d"));
        let mut c = crate::cases::kirsch_2d();
        if let Some(t) = c.two_d.as_mut() {
            t.loads.clear();
        }
        assert!(c.check().unwrap_err().contains("needs a fixture"));
    }

    #[test]
    fn case_check_catches_mistakes() {
        let mut c = crate::cases::bar();
        assert!(c.check().is_ok());
        c.sizes = [5.0, 5.0, 2.0];
        assert!(c.check().unwrap_err().contains("mesh sizes"));
        let mut c = crate::cases::bar();
        c.measures[0].source = "  ".into();
        assert!(c.check().unwrap_err().contains("no source"));
    }

    #[test]
    fn level_text_round_trips() {
        for l in [Level::Pr, Level::Nightly] {
            assert_eq!(Level::parse(l.name()), Some(l));
        }
        assert_eq!(Level::parse("weekly"), None);
        assert!(Level::Pr < Level::Nightly);
    }
}
