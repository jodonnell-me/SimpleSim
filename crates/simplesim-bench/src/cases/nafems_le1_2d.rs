//! NAFEMS LE1, the elliptic membrane, as a true plane stress model.

use super::nafems_le1::SOURCE;
use crate::case::{
    Case, Component, EdgeFixtureSpec, EdgeLoadSpec, EdgePick, FacePick, Geometry, Level, Location,
    MaterialSpec, Measure, SectionFrom, SectionSpec, TwoD,
};
use simplesim_core::{Dimension, FixtureKind, LoadKind};

/// NAFEMS LE1 as plane stress: the same quarter of an elliptic ring as the 3D case (inner
/// ellipse 2000 x 1000 mm, outer ellipse 3250 x 2750 mm), steel (E = 210 000 MPa,
/// nu = 0.3), pulled outward by 10 MPa on the outer elliptic edge. Target: sigma_yy at
/// D = (2000, 0) = 92.7 MPa.
///
/// Case sheet
///
/// * Geometry: `verification/models/nafems_le1.step`, unchanged (the same file as the 3D
///   case). The 2D shape is the flat face at z = 0 of the 100 mm thick quarter ring; the
///   in-plane axes are the ones the mesher suggests (the result does not depend on them:
///   stress and displacement are read as world components).
/// * Type: plane stress, thickness 100 mm (the thickness of the 3D model; with a pressure
///   load it does not change the stresses).
/// * Supports: rollers on the two straight edges (x = 0 and y = 0), the symmetry lines of
///   the full ellipse. No other support is needed: the two rollers stop every rigid-body
///   movement in the plane.
/// * Load: `Pressure { value: -10 }` on the outer elliptic edge (the curved edge whose
///   midpoint is farthest from the origin). In SimpleSim a positive pressure pushes into
///   the edge, so -10 pulls outward (tension), as in the benchmark.
/// * Reference: 92.7 MPa, the same NAFEMS value and citation as the 3D case (see
///   `SOURCE`). The NAFEMS problem is itself a plane stress problem, so this model needs no
///   through-thickness argument.
/// * Reading: world stress in Y (SY) at D = (2000, 0, 0) on the section plane, with the
///   element shape functions.
///
/// Gated, run on every pull request. Tri6 is gated; Tri3 is only recorded.
pub fn nafems_le1_2d() -> Case {
    Case {
        name: "nafems-le1-2d".into(),
        description: "NAFEMS LE1 as a flat plate (plane stress): an elliptic ring pulled \
                      outward by 10 MPa; stress in Y at the point D on the inner edge."
            .into(),
        geometry: Geometry::StepFile("nafems_le1.step".into()),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: 210_000.0,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            yield_strength: None,
        },
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: vec![Measure {
            name: "stress in Y at D (SY)".into(),
            component: Component::Syy,
            location: Location::Point([2000.0, 0.0, 0.0]),
            reference: 92.7,
            source: SOURCE.into(),
        }],
        gated: true,
        // Sizes in mm.
        sizes: [400.0, 200.0, 60.0],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: Some(TwoD {
            dimension: Dimension::PlaneStress { thickness: 100.0 },
            section: SectionSpec {
                from: SectionFrom::FlatFace(FacePick::plane([0.0, 0.0, -1.0], 0.0)),
                axes: None,
                axis: None,
            },
            fixtures: vec![
                EdgeFixtureSpec {
                    name: "Symmetry line x = 0".into(),
                    edges: vec![EdgePick::OnPlane {
                        normal: [1.0, 0.0, 0.0],
                        offset: 0.0,
                    }],
                    kind: FixtureKind::Roller,
                },
                EdgeFixtureSpec {
                    name: "Symmetry line y = 0".into(),
                    edges: vec![EdgePick::OnPlane {
                        normal: [0.0, 1.0, 0.0],
                        offset: 0.0,
                    }],
                    kind: FixtureKind::Roller,
                },
            ],
            loads: vec![EdgeLoadSpec {
                name: "Outward pull on the outer edge".into(),
                edges: vec![EdgePick::Curved {
                    centre: [0.0, 0.0, 0.0],
                    farthest: true,
                }],
                kind: LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(-10.0),
                },
            }],
        }),
    }
}
