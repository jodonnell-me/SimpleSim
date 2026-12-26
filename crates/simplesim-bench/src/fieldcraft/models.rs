//! The three models of the comparison, with the sizes both tools are run at.

use super::program::{FacePredicate, FieldcraftModel, Load, Reading, Support};
use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use crate::cases;
use simplesim_core::{FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};
use std::path::PathBuf;

/// Where a model's reference value comes from.
pub enum Reference {
    /// The case's own published or textbook value (measure 0).
    Case,
    /// SimpleSim's own result on a very fine Tet10 mesh of this element size (mm), the
    /// same quantity read the same way.
    FineSimpleSim(f64),
}

/// One model of the comparison.
pub struct Model {
    /// Name on the scoreboard.
    pub name: &'static str,
    /// The quantity read, on the scoreboard.
    pub quantity: &'static str,
    /// Its unit.
    pub unit: &'static str,
    /// SimpleSim's set-up.
    pub case: Case,
    /// Indices of the case's measures whose mean is the quantity.
    pub measures: Vec<usize>,
    /// Where the reference comes from.
    pub reference: Reference,
    /// Element sizes (mm), coarse to fine.
    pub sizes: Vec<f64>,
    /// How the two runs were set up, for the scoreboard.
    pub note: &'static str,
    /// The same model for FieldCraft.
    pub fieldcraft: Result<FieldcraftModel, String>,
}

/// The STEP bytes of a case's geometry (a built solid or a file under
/// `verification/models/`).
pub fn step_bytes(case: &Case) -> Result<Vec<u8>, String> {
    match &case.geometry {
        Geometry::Surfaces { .. } => Err("FieldCraft has no shells".into()),
        Geometry::Built(solid) => simplesim_mesh::build_step(solid).map_err(|e| e.to_string()),
        Geometry::StepFile(name) => {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
            let path = root.join("verification").join("models").join(name);
            std::fs::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))
        }
    }
}

fn on_plane(axis: usize, value: f64) -> FacePredicate {
    Box::new(move |pts| pts.len() >= 3 && pts.iter().all(|p| (p[axis] - value).abs() < 1e-3))
}

fn material(case: &Case) -> (f64, f64, f64) {
    let m = &case.material;
    (m.youngs_modulus, m.poisson_ratio, m.density)
}

/// Cantilever 200 x 20 x 20 mm, tip deflection (the four tip corners, averaged, so that
/// both programs read mesh nodes), against the Timoshenko value.
fn cantilever() -> Model {
    let mut case = cases::cantilever();
    let reference = case.measures[0].clone();
    let (l, w) = (200.0, 20.0);
    case.measures = [[0.0, 0.0], [w, 0.0], [0.0, w], [w, w]]
        .iter()
        .map(|c| Measure {
            location: Location::Point([l, c[0], c[1]]),
            name: format!("tip corner ({}, {})", c[0], c[1]),
            ..reference.clone()
        })
        .collect();
    let step = step_bytes(&case);
    let (e, nu, rho) = material(&case);
    let fieldcraft = step.map(|step| FieldcraftModel {
        step,
        youngs_modulus: e,
        poisson_ratio: nu,
        density: rho,
        supports: vec![Support::Held(on_plane(0, 0.0), [true; 3])],
        loads: vec![Load::Force(on_plane(0, l), [0.0, 0.0, -1000.0])],
        probes: vec![[l, 0.0, 0.0], [l, w, 0.0], [l, 0.0, w], [l, w, w]],
        reading: Reading::Displacement(2),
    });
    Model {
        name: "cantilever",
        quantity: "tip deflection (UZ), mean of the four tip corners",
        unit: "mm",
        case,
        measures: vec![0, 1, 2, 3],
        reference: Reference::Case,
        sizes: vec![14.0, 10.0, 7.0, 5.0, 3.5],
        note: "Beam 200 x 20 x 20 mm, steel, one end fixed, 1000 N down on the free end. \
               The reference is the Timoshenko beam value (bending plus shear); a 3D model \
               with a fully clamped root is about 0.7 % stiffer than that formula, so no \
               mesh gets closer than that. Both programs read the mean over the four corner \
               nodes of the free end.",
        fieldcraft,
    }
}

/// NAFEMS LE10 with the same supports as the benchmark case, line support included.
fn le10() -> Model {
    let case = cases::nafems_le10();
    let (e, nu, rho) = material(&case);
    let (a, b) = (3250.0, 2750.0);
    let outer = move || -> FacePredicate {
        Box::new(move |pts| {
            pts.len() >= 2
                && pts
                    .iter()
                    .all(|p| ((p[0] / a).powi(2) + (p[1] / b).powi(2) - 1.0).abs() < 1e-6)
        })
    };
    let fieldcraft = step_bytes(&case).map(|step| FieldcraftModel {
        step,
        youngs_modulus: e,
        poisson_ratio: nu,
        density: rho,
        supports: vec![
            Support::Frictionless(on_plane(0, 0.0)),
            Support::Frictionless(on_plane(1, 0.0)),
            Support::Held(outer(), [true, true, false]),
            Support::HeldOnEdgesBetween(outer(), [false, false, true]),
        ],
        loads: vec![Load::Pressure(on_plane(2, 300.0), 1.0)],
        probes: vec![[2000.0, 0.0, 300.0]],
        reading: Reading::Stress(1),
    });
    Model {
        name: "nafems-le10",
        quantity: "stress in Y at D (SY)",
        unit: "MPa",
        case,
        measures: vec![0],
        reference: Reference::Case,
        sizes: vec![700.0, 500.0, 280.0, 200.0, 140.0],
        note: "NAFEMS LE10 thick elliptic plate, 1 MPa on the top face, the same supports as the \
               benchmark case (no movement across the two symmetry planes, none in X or Y on the \
               outer face, none in Z on the line where the outer face meets the mid-plane); the \
               part is the same STEP file with its faces split at the mid-plane so that line \
               exists. Reference -5.38 MPa (NAFEMS). Both programs read the stress at the point D, but \
               they get a point stress differently: SimpleSim interpolates the stress field of \
               the element that holds the point, FieldCraft extrapolates the element stresses to \
               the mesh node at the point (probe points are checked to be that node). That \
               alone can make the two disagree by a fraction of a percent at a given mesh. \
               \"High quality\" for FieldCraft means its default mesh options: second-order \
               (Tet10) elements, quality improvement on, curvature angle 22.5 degrees, geometry \
               tolerance 1e-3 of the part diagonal; only the element size is set. The number of \
               unknowns of every run is in the table of runs.",
        fieldcraft,
    }
}

/// The bracket (an L-bracket with fillet and three holes) from the mesher's test data.
/// The example in `crates/simplesim-cli/examples` is an empty stub, so this is the real
/// STEP file that lives next to the mesher's tests.
fn bracket() -> Model {
    let (l, f) = (60.0, 1000.0);
    let case = Case {
        name: "bracket".into(),
        description: "An L-shaped bracket fixed on its base with a sideways force on the top \
                      of its upright plate."
            .into(),
        geometry: Geometry::StepFile("../../crates/simplesim-mesh/tests/data/bracket.step".into()),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: 200_000.0,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: vec![FixtureSpec {
            name: "Base".into(),
            faces: vec![FacePick::plane([0.0, 0.0, -1.0], 0.0)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![LoadSpec {
            name: "Push".into(),
            faces: vec![FacePick::plane([0.0, 0.0, 1.0], l)],
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(f, 0.0, 0.0),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        }],
        measures: vec![Measure {
            name: "top corner displacement (UX)".into(),
            component: Component::Ux,
            location: Location::Point([0.0, 0.0, l]),
            // Replaced by the fine SimpleSim run; never used as a published value.
            reference: 1.0,
            source: "SimpleSim Tet10 on a very fine mesh".into(),
        }],
        gated: false,
        sizes: [8.0, 5.0, 3.0],
        level: Level::Nightly,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    };
    let (e, nu, rho) = material(&case);
    let fieldcraft = step_bytes(&case).map(|step| FieldcraftModel {
        step,
        youngs_modulus: e,
        poisson_ratio: nu,
        density: rho,
        supports: vec![Support::Held(on_plane(2, 0.0), [true; 3])],
        loads: vec![Load::Force(on_plane(2, l), [f, 0.0, 0.0])],
        probes: vec![[0.0, 0.0, l]],
        reading: Reading::Displacement(0),
    });
    Model {
        name: "bracket",
        quantity: "top corner displacement (UX)",
        unit: "mm",
        case,
        measures: vec![0],
        reference: Reference::FineSimpleSim(1.0),
        sizes: vec![12.0, 8.0, 5.7, 4.0, 2.8],
        note: "L-shaped bracket (80 x 40 x 60 mm, fillet and three holes), steel, the underside of \
               the base fixed, 1000 N along X spread over the top end of the upright. Both \
               programs read the X displacement of the top corner (0, 0, 60). The reference is \
               SimpleSim's own Tet10 result at an element size of 1 mm, not a published value: \
               it shows which tool reaches that answer faster, and is biased towards SimpleSim \
               if the two programs would converge to slightly different answers. A displacement \
               is used because the stress at a point is recovered differently by each program.",
        fieldcraft,
    }
}

/// Every model of the comparison.
pub fn all() -> Vec<Model> {
    vec![cantilever(), le10(), bracket()]
}
