//! Kirsch: a small round hole in a wide plate under tension, as a plane stress model.

use super::kirsch::hole_edge_stress;
use crate::case::{
    Case, Component, EdgeFixtureSpec, EdgeLoadSpec, EdgePick, FacePick, Geometry, Level, Location,
    MaterialSpec, Measure, SectionFrom, SectionSpec, TwoD,
};
use simplesim_core::{Dimension, FixtureKind, LoadKind};
use simplesim_mesh::Solid;

/// Quarter of a plate 80 x 80 mm with a hole of radius 2 mm at the centre (hole diameter
/// 4 mm, plate width 80 mm = 20 diameters), steel, pulled by 100 MPa along X.
///
/// Case sheet
///
/// * Geometry: the +X, +Y quarter, built in Rust (the same solid as the 3D case, 1 mm
///   thick). The 2D shape is its flat face at z = 0, with the quarter hole.
/// * Type: plane stress, thickness 1 mm (the thickness does not change the stresses for a
///   pressure load).
/// * Supports: rollers on the cut lines x = 0 and y = 0 (the symmetry lines).
/// * Load: 100 MPa pull on the end edge x = 40 (`Pressure { value: -100 }`, negative
///   pressure pulls outward).
/// * Plate width: the full plate is 80 mm wide with a 4 mm hole, so `d / W = 0.05`, a
///   plate 20 hole diameters wide. Peterson's finite-width factor is then 3.003 (the
///   polynomial of chart 4.1, as in the 3D case: `Ktn = 3.00 - 3.13 d/W + 3.66 (d/W)^2 -
///   1.53 (d/W)^3`, over `1 - d/W` on the gross section; chart number and polynomial from
///   memory, to be checked against the book), a 0.1 % difference from the infinite-plate
///   value 3, below the 0.5 % limit. The infinite-plate value is used as the reference, so
///   the width correction (0.1 %) is part of the error shown.
/// * Reference: Kirsch's solution, sigma_max = 3 sigma = 300 MPa at the side of the hole
///   across the load (Kirsch 1898, via Timoshenko & Goodier, *Theory of Elasticity*, 3rd
///   ed., section 35; section number from memory, to be checked against the book).
///   Plane stress is the exact assumption of Kirsch's problem, so unlike the thin 3D plate
///   this model has no through-thickness effect.
/// * Reading: SX at the hole edge across the load, (0, 2, 0).
///
/// Gated, run on every pull request. Tri6 is gated; Tri3 is only recorded.
pub fn kirsch_2d() -> Case {
    let (r, half, t, sigma, e, nu) = (2.0, 40.0, 1.0, 100.0, 200_000.0, 0.3);
    let quarter = Solid::cuboid([0.0, 0.0, 0.0], [half, half, t]).cut(Solid::cylinder(
        [0.0, 0.0, -1.0],
        [0.0, 0.0, t + 2.0],
        r,
    ));
    let roller = |name: &str, normal: [f64; 3]| EdgeFixtureSpec {
        name: name.into(),
        edges: vec![EdgePick::OnPlane {
            normal,
            offset: 0.0,
        }],
        kind: FixtureKind::Roller,
    };
    Case {
        name: "kirsch-2d".into(),
        description: "A wide thin plate (flat, plane stress) with a small round hole, pulled \
                      along one direction: the stress at the side of the hole is three times \
                      the pull (Kirsch)."
            .into(),
        geometry: Geometry::Built(quarter),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: e,
            poisson_ratio: nu,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: vec![Measure {
            name: "stress at hole edge (SX)".into(),
            component: Component::Sxx,
            location: Location::Point([0.0, r, 0.0]),
            reference: hole_edge_stress(sigma),
            source: "Kirsch (1898) via Timoshenko & Goodier, Theory of Elasticity, 3rd ed., \
                     section 35 (section number from memory, to be checked against the book), \
                     sigma_max = 3 sigma = 300 MPa (infinite plate); width check: plate 20 \
                     hole diameters wide, Peterson, Stress Concentration Factors, chart 4.1 \
                     (chart number and polynomial from memory, to be checked against the \
                     book), 3.003 at d/W = 0.05 (0.1 % effect)"
                .into(),
        }],
        gated: true,
        sizes: [8.0, 2.0, 0.5],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: Some(TwoD {
            dimension: Dimension::PlaneStress { thickness: t },
            section: SectionSpec {
                from: SectionFrom::FlatFace(FacePick::plane([0.0, 0.0, -1.0], 0.0)),
                axes: None,
                axis: None,
            },
            fixtures: vec![
                roller("Symmetry line x = 0", [1.0, 0.0, 0.0]),
                roller("Symmetry line y = 0", [0.0, 1.0, 0.0]),
            ],
            loads: vec![EdgeLoadSpec {
                name: "Pull".into(),
                edges: vec![EdgePick::OnPlane {
                    normal: [1.0, 0.0, 0.0],
                    offset: half,
                }],
                kind: LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(-sigma),
                },
            }],
        }),
    }
}
