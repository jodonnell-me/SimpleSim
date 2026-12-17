//! The case model: everything that defines one benchmark, as plain data.
//!
//! A [`Case`] names its geometry, material, fixtures and loads (faces are picked by
//! geometric predicates on the face facts that CAD import gives, never by id), the
//! quantities to measure with their reference values and sources, and the mesh sizes.
//! The runner turns it into a project through `simplesim_core` commands, exactly as a
//! user (or the command line) would.

use serde::{Deserialize, Serialize};
use simplesim_core::run::FeMesh;
use simplesim_core::{Face, FaceId, FaceKind, FixtureKind, LoadKind};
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
    /// Bench-only constraints, if the case needs them.
    pub extra_constraints: Option<ExtraConstraints>,
}

impl Case {
    /// Checks the case itself is well formed (used by the tests and by the runner before
    /// it starts): sizes strictly decreasing and positive, sources present, at least one
    /// fixture, load and measure.
    pub fn check(&self) -> Result<(), String> {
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
        if self.fixtures.is_empty() || self.loads.is_empty() || self.measures.is_empty() {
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
