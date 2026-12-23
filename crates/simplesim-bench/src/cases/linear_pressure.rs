//! Linearly varying pressure (issue #300): a pressure given by an equation, p = k y on
//! the end of a cantilever, bends it purely, in 3D and as a plane stress 2D case.
//!
//! The bar is 100 mm long (x), with a 10 × 10 mm section centred on the X axis
//! (y and z from −5 to 5), clamped at x = 0, with p = 10·y MPa on its end x = 100
//! (positive pushes into the face, so the end traction is −k y along X).
//!
//! Resultant of the end load (elementary integrals, the resultant and moment of a
//! distributed load, e.g. Beer & Johnston, *Vector Mechanics for Engineers: Statics*,
//! "distributed loads" — section to be checked): force −∫ k y dA = 0 and moment about
//! Z M = ∫ y · k y dA = k I with I = b h³ / 12 = 833.3 mm⁴, so M = 8333 N·mm: a pure
//! bending moment.
//!
//! Exact solution: the stress σxx = −M y / I = −k y everywhere (the flexure formula of
//! pure bending, Gere & Goodno, *Mechanics of Materials*, 8th ed., sec. 5.5; Timoshenko &
//! Goodier, *Theory of Elasticity*, 3rd ed., "pure bending of prismatic bars" — sections
//! to be checked) and the deflection u_y = M x² / (2 E I) = k x² / (2 E). With ν = 0 the
//! displacement field u = (−k x y / E, k x² / (2E), 0) meets the clamp at x = 0 exactly
//! (no Poisson contraction for the clamp to restrain), satisfies equilibrium (σxx depends
//! on y only), leaves the sides free and gives the end traction −k y: it is the exact
//! elasticity solution, and it is quadratic, so Tet10 and Tri6 reproduce it to round-off
//! on any mesh (the bench counts such results as exact). The meshes are therefore coarse.
//!
//! With k = 10 MPa/mm and E = 200 000 MPa: σxx(y = 5) = −50 MPa, σxx(y = −2.5) =
//! 25 MPa, tip u_y = 10 · 100² / 400 000 = 0.25 mm.

use crate::case::{
    Case, Component, EdgeFixtureSpec, EdgeLoadSpec, EdgePick, FacePick, FixtureSpec, Geometry,
    Level, LoadSpec, Location, MaterialSpec, Measure, SectionFrom, SectionSpec, TwoD,
};
use simplesim_core::{Dimension, FixtureKind, LoadKind, Magnitude};
use simplesim_mesh::Solid;

const E: f64 = 200_000.0;
const K: f64 = 10.0;
const L: f64 = 100.0;

fn material() -> MaterialSpec {
    MaterialSpec {
        orthotropic: None,
        youngs_modulus: E,
        poisson_ratio: 0.0,
        density: 7.85e-9,
        yield_strength: Some(250.0),
    }
}

fn pressure() -> LoadKind {
    LoadKind::Pressure {
        value: Magnitude::Equation {
            text: "10*y".into(),
            system: None,
        },
    }
}

fn bar() -> Solid {
    Solid::cuboid([0.0, -5.0, -5.0], [L, 10.0, 10.0])
}

const STRESS_SOURCE: &str = "Flexure formula of pure bending, sigma = -M y / I with M = k I \
     (Gere & Goodno, Mechanics of Materials, 8th ed., sec. 5.5; Timoshenko & Goodier, Theory \
     of Elasticity, 3rd ed., pure bending of prismatic bars; sections to be checked): \
     sigma_xx = -k y, exact with nu = 0";
const DEFLECTION_SOURCE: &str = "Pure bending deflection u_y = M x^2 / (2 E I) = k x^2 / (2 E) \
     (Gere & Goodno, Mechanics of Materials, 8th ed., ch. 9, cantilever with an end moment; \
     to be checked) = 0.25 mm at x = 100";

fn measures(z: f64) -> Vec<Measure> {
    vec![
        Measure {
            name: "top fibre stress at mid-length (SX)".into(),
            component: Component::Sxx,
            location: Location::Point([L / 2.0, 5.0, z]),
            reference: -K * 5.0,
            source: STRESS_SOURCE.into(),
        },
        Measure {
            name: "stress below the middle (SX)".into(),
            component: Component::Sxx,
            location: Location::Point([L / 2.0, -2.5, z]),
            reference: K * 2.5,
            source: STRESS_SOURCE.into(),
        },
        Measure {
            name: "tip deflection (UY)".into(),
            component: Component::Uy,
            location: Location::Point([L, 0.0, z]),
            reference: K * L * L / (2.0 * E),
            source: DEFLECTION_SOURCE.into(),
        },
    ]
}

/// The 3D cantilever with p = 10 y on its end. Gated (Tet10), every pull request.
pub fn linear_pressure_bending() -> Case {
    Case {
        name: "linear-pressure-bending".into(),
        description: "A clamped bar bent by a pressure that grows steadily across its end \
                      (p = 10 y, an equation): pure bending, so the stress and the tip \
                      deflection are known exactly."
            .into(),
        geometry: Geometry::Built(bar()),
        material: material(),
        fixtures: vec![FixtureSpec {
            name: "Clamp".into(),
            faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![LoadSpec {
            name: "Linear pressure".into(),
            faces: vec![FacePick::plane([1.0, 0.0, 0.0], L)],
            kind: pressure(),
        }],
        measures: measures(0.0),
        gated: true,
        sizes: [20.0, 10.0, 5.0],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// The same bar as a plane stress strip (its face z = 5, 10 mm thick), clamped edge
/// x = 0, p = 10 y on the edge x = 100. Gated (Tri6), every pull request.
pub fn linear_pressure_bending_2d() -> Case {
    Case {
        name: "linear-pressure-bending-2d".into(),
        description: "The clamped bar bent by a pressure that grows across its end, as a \
                      plane stress strip: pure bending, known exactly."
            .into(),
        geometry: Geometry::Built(bar()),
        material: material(),
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: measures(5.0),
        gated: true,
        sizes: [5.0, 2.5, 1.25],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: Some(TwoD {
            dimension: Dimension::PlaneStress { thickness: 10.0 },
            section: SectionSpec {
                from: SectionFrom::FlatFace(FacePick::plane([0.0, 0.0, 1.0], 5.0)),
                axes: None,
                axis: None,
            },
            fixtures: vec![EdgeFixtureSpec {
                name: "Clamp".into(),
                edges: vec![EdgePick::OnPlane {
                    normal: [1.0, 0.0, 0.0],
                    offset: 0.0,
                }],
                kind: FixtureKind::Fixed,
            }],
            loads: vec![EdgeLoadSpec {
                name: "Linear pressure".into(),
                edges: vec![EdgePick::OnPlane {
                    normal: [1.0, 0.0, 0.0],
                    offset: L,
                }],
                kind: pressure(),
            }],
        }),
    }
}
