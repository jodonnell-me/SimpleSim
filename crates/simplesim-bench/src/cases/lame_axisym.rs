//! Lamé thick-walled cylinder under internal pressure, as an axisymmetric model.

use super::lame::{hoop_at_bore, radial_at_bore};
use crate::case::{
    Case, Component, EdgeFixtureSpec, EdgeLoadSpec, EdgePick, Geometry, Level, Location,
    MaterialSpec, Measure, SectionFrom, SectionSpec, TwoD,
};
use simplesim_core::{Dimension, FixtureKind, LoadKind};
use simplesim_mesh::Solid;

/// The Lamé cylinder as an axisymmetric wall section: inner radius 10 mm, outer radius
/// 20 mm, length 10 mm, steel (E 200 GPa, nu 0.3), inner pressure 100 MPa. Same radii,
/// pressure and reference as the 3D `lame` case.
///
/// Case sheet
///
/// * Geometry: the full ring (outer cylinder minus bore, axis along Z, z from 0 to 10),
///   built in Rust. The 2D shape is the wall section in the plane y = 0, through the axis
///   (axis through the origin along Z); the mesher keeps the half with x >= 0, so the
///   section is the rectangle r from 10 to 20 mm, z from 0 to 10 mm. The in-plane axes
///   are set by hand: radial u = +X, axial v = +Z.
/// * Type: axisymmetric. Stress and displacement are world components; at the point
///   (10, 0, 5) the hoop direction is Y, so the hoop stress is SY and the radial
///   displacement is UX.
/// * Supports: rollers on the bottom (z = 0) and top (z = 10) edges. They hold the ends
///   against axial movement, i.e. `eps_z = 0`, the same end condition as the 3D case.
/// * Load: 100 MPa pressure on the bore edge (r = 10).
/// * Reference: the closed forms of the 3D case, `hoop_at_bore` (independent of the end
///   condition) and `radial_at_bore` (plane strain, `eps_z = 0`): Timoshenko & Goodier,
///   *Theory of Elasticity*, 3rd ed., section 28 (section number from memory, to be
///   checked against the book). With `eps_z = 0` the axisymmetric problem has the same
///   radial displacement as the plane strain problem: `u = (1 + nu) / E *
///   [(1 - 2 nu) A r + B / r]` with `A = p a^2 / (b^2 - a^2)`, `B = A b^2`.
/// * Reading: SY (hoop stress) and UX at the bore (10, 0, 5), mid-length. The end rollers
///   make the field uniform along Z, so the point could be anywhere on the bore.
///
/// Gated, run on every pull request. Tri6 is gated; Tri3 is only recorded.
pub fn lame_axisym() -> Case {
    let (a, b, l, p, e, nu) = (10.0, 20.0, 10.0, 100.0, 200_000.0, 0.3);
    let ring = Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, l], b).cut(Solid::cylinder(
        [0.0, 0.0, -1.0],
        [0.0, 0.0, l + 2.0],
        a,
    ));
    let end = |name: &str, offset: f64| EdgeFixtureSpec {
        name: name.into(),
        edges: vec![EdgePick::OnPlane {
            normal: [0.0, 0.0, 1.0],
            offset,
        }],
        kind: FixtureKind::Roller,
    };
    Case {
        name: "lame-axisym".into(),
        description: "A thick-walled pipe pushed from the inside by pressure, as a spun wall \
                      section (axisymmetric): hoop stress and outward movement of the bore."
            .into(),
        geometry: Geometry::Built(ring),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: e,
            poisson_ratio: nu,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: vec![
            Measure {
                name: "hoop stress at bore (SY)".into(),
                component: Component::Syy,
                location: Location::Point([a, 0.0, l / 2.0]),
                reference: hoop_at_bore(p, a, b),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 \
                         (section number from memory, to be checked against the book) (thick-walled \
                         cylinder), sigma_t = p (b^2 + a^2) / (b^2 - a^2) at r = a = 166.67 MPa; \
                         Roark 8th ed., Table 13.5"
                    .into(),
            },
            Measure {
                name: "bore growth (UX)".into(),
                component: Component::Ux,
                location: Location::Point([a, 0.0, l / 2.0]),
                reference: radial_at_bore(p, a, b, e, nu),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 \
                         (section number from memory, to be checked against the book), radial \
                         displacement of a thick cylinder with eps_z = 0 (ends held by \
                         rollers): 0.009533 mm"
                    .into(),
            },
        ],
        gated: true,
        sizes: [4.0, 2.0, 1.0],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: Some(TwoD {
            dimension: Dimension::Axisymmetric,
            section: SectionSpec {
                from: SectionFrom::ThroughAxis,
                axes: Some(([1.0, 0.0, 0.0], [0.0, 0.0, 1.0])),
                axis: Some(([0.0, 0.0, 0.0], [0.0, 0.0, 1.0])),
            },
            fixtures: vec![end("Bottom end", 0.0), end("Top end", l)],
            loads: vec![EdgeLoadSpec {
                name: "Bore pressure".into(),
                edges: vec![EdgePick::OnPlane {
                    normal: [1.0, 0.0, 0.0],
                    offset: a,
                }],
                kind: LoadKind::Pressure { value: simplesim_core::Magnitude::Value(p) },
            }],
        }),
    }
}
