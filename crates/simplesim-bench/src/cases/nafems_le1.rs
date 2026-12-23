//! NAFEMS LE1, the elliptic membrane, modelled as a thin solid.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FaceKind, FixtureKind, LoadKind};

/// Where the 92.7 MPa reference comes from (shared with the 2D case).
pub(super) const SOURCE: &str = "NAFEMS LE1 (The Standard NAFEMS Benchmarks, TNSB Rev. 3, 1990), target \
     92.7 MPa as quoted in the Abaqus Benchmarks Manual section 4.2.1, the \
     COMSOL Application Library 'Elliptic Membrane' and Altair OptiStruct \
     verification OS-V 0010 (section numbers from secondary listings)";

/// NAFEMS LE1: a quarter of an elliptic ring (inner ellipse 2000 x 1000 mm, outer ellipse
/// 3250 x 2750 mm), 100 mm thick, steel (E = 210 000 MPa, nu = 0.3), pulled outward by
/// 10 MPa on the outer curved face. Target: sigma_yy at D = (2000, 0) = 92.7 MPa.
///
/// Case sheet
///
/// * Geometry: `verification/models/nafems_le1.step` (z from 0 to 100 mm), unchanged.
/// * Supports: the face x = 0 and the face y = 0 are rollers (symmetry planes of the
///   full ellipse). The bottom face z = 0 is also a roller. NAFEMS LE1 is a plane-stress
///   problem; the solid model reproduces it as *generalised* plane stress: the bottom
///   roller stops the part drifting in Z but lets the bottom face slide sideways freely,
///   and the top face is free, so the part is free to thicken or thin and the stress is
///   uniform through the thickness (a roller on the mid-plane would hold only one plane
///   against Z and give the same answer; the bottom face is simpler to pick and does not
///   put a line support in the middle of the part). Because the part is thin (100 mm
///   against 2750 mm) the solid answer is the plane-stress answer to well under 1 %.
/// * Load: `Pressure { value: -10 }` on the outer curved face. In SimpleSim positive
///   pressure pushes into the face, so -10 pulls outward (tension), as in the benchmark.
/// * Reference: 92.7 MPa is the NAFEMS target for sigma_yy at D, stated in the Abaqus
///   Benchmarks Manual (section 4.2.1, "Elliptic membrane"), the COMSOL Application
///   Library ("Elliptic Membrane") and the Altair OptiStruct verification problem
///   OS-V 0010. The original is *The Standard NAFEMS Benchmarks*, TNSB Rev. 3, NAFEMS,
///   1990 (referenced, not copied). The section numbers here come from secondary
///   listings; the manuals were not available when this sheet was written.
/// * Reading: stress is sampled at the point D on the y = 0 face at mid-thickness
///   (z = 50 mm) with the element shape functions, then compared with 92.7 MPa.
pub fn nafems_le1() -> Case {
    Case {
        name: "nafems-le1".into(),
        description: "NAFEMS LE1: a thin elliptic ring pulled outward by 10 MPa; stress in Y \
                      at the point D on the inner edge."
            .into(),
        geometry: Geometry::StepFile("nafems_le1.step".into()),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: 210_000.0,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            yield_strength: None,
        },
        fixtures: vec![
            FixtureSpec {
                name: "Symmetry plane x = 0".into(),
                faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
                kind: FixtureKind::Roller,
            },
            FixtureSpec {
                name: "Symmetry plane y = 0".into(),
                faces: vec![FacePick::plane([0.0, -1.0, 0.0], 0.0)],
                kind: FixtureKind::Roller,
            },
            FixtureSpec {
                name: "Bottom face".into(),
                faces: vec![FacePick::plane([0.0, 0.0, -1.0], 0.0)],
                kind: FixtureKind::Roller,
            },
        ],
        loads: vec![LoadSpec {
            name: "Outward pull on the outer edge".into(),
            faces: vec![outer_face(50.0)],
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(-10.0),
            },
        }],
        measures: vec![Measure {
            name: "stress in Y at D (SY)".into(),
            component: Component::Syy,
            location: Location::Point([2000.0, 0.0, 50.0]),
            reference: 92.7,
            source: SOURCE.into(),
        }],
        gated: true,
        // Sizes in mm; the part is 100 mm thick.
        sizes: [300.0, 180.0, 50.0],
        level: Level::Nightly,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// The outer curved face of the quarter ring, found by its centre of area (the face has
/// no simple radius: it is part of an ellipse). `z` is the mid-height of the part.
fn outer_face(z: f64) -> FacePick {
    FacePick::any().with_kind(FaceKind::Other).with_centre([
        2011.9256351123045,
        1799.4141924301941,
        z,
    ])
}
