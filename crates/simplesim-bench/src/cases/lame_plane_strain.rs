//! Lamé thick-walled cylinder under internal pressure, as a plane strain quarter ring.

use super::lame::{hoop_at_bore, radial_at_bore};
use crate::case::{
    Case, Component, EdgeFixtureSpec, EdgeLoadSpec, EdgePick, FacePick, Geometry, Level, Location,
    MaterialSpec, Measure, SectionFrom, SectionSpec, TwoD,
};
use simplesim_core::{Dimension, FixtureKind, LoadKind};
use simplesim_mesh::Solid;

/// The Lamé cylinder as a plane strain quarter ring: inner radius 10 mm, outer radius
/// 20 mm, steel (E 200 GPa, nu 0.3), inner pressure 100 MPa. Same radii, pressure and
/// reference as the 3D `lame` case.
///
/// Case sheet
///
/// * Geometry: the quarter ring in the +X, +Y quadrant, axis along Z, 10 mm long (the
///   same solid as the 3D case). The 2D shape is its flat end face at z = 10 mm; the
///   in-plane axes are the ones the mesher suggests.
/// * Type: plane strain (`eps_z = 0`, per 1 mm of length).
/// * Supports: rollers on the two straight edges (x = 0 and y = 0), the symmetry lines of
///   the ring.
/// * Load: 100 MPa pressure on the inner arc.
/// * Reference: Lamé's solution with `eps_z = 0`. Hoop stress at the bore,
///   `p (b^2 + a^2) / (b^2 - a^2)` = 166.67 MPa (independent of the end condition), and
///   radial displacement `u = (1 + nu) / E * [(1 - 2 nu) A r + B / r]` at `r = a`, with
///   `A = p a^2 / (b^2 - a^2)` and `B = A b^2` (the plane stress formula with
///   `E -> E / (1 - nu^2)`, `nu -> nu / (1 - nu)`) = 0.009533 mm. Source: Timoshenko &
///   Goodier, *Theory of Elasticity*, 3rd ed., section 28 and chapter 2 (section numbers
///   from memory, to be checked against the book).
/// * Reading: SY (hoop stress) and UX at the bore point (10, 0, 10) on the section plane.
///
/// Gated, run on every pull request. Tri6 is gated; Tri3 is only recorded.
pub fn lame_plane_strain() -> Case {
    let (a, b, l, p, e, nu) = (10.0, 20.0, 10.0, 100.0, 200_000.0, 0.3);
    let ring = Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, l], b)
        .cut(Solid::cylinder([0.0, 0.0, -1.0], [0.0, 0.0, l + 2.0], a))
        .intersect(Solid::cuboid([0.0, 0.0, 0.0], [b, b, l]));
    let roller = |name: &str, normal: [f64; 3]| EdgeFixtureSpec {
        name: name.into(),
        edges: vec![EdgePick::OnPlane {
            normal,
            offset: 0.0,
        }],
        kind: FixtureKind::Roller,
    };
    Case {
        name: "lame-plane-strain".into(),
        description: "A thick-walled pipe pushed from the inside by pressure, as a flat slice \
                      (plane strain): hoop stress and outward movement of the bore."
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
                location: Location::Point([a, 0.0, l]),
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
                location: Location::Point([a, 0.0, l]),
                reference: radial_at_bore(p, a, b, e, nu),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 and \
                         chapter 2 (section numbers from memory, to be checked against the \
                         book), radial displacement of a thick cylinder with the plane strain \
                         substitution (eps_z = 0): 0.009533 mm"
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
            dimension: Dimension::PlaneStrain,
            section: SectionSpec {
                from: SectionFrom::FlatFace(FacePick::plane([0.0, 0.0, 1.0], l)),
                axes: None,
                axis: None,
            },
            fixtures: vec![
                roller("Symmetry line x = 0", [1.0, 0.0, 0.0]),
                roller("Symmetry line y = 0", [0.0, 1.0, 0.0]),
            ],
            loads: vec![EdgeLoadSpec {
                name: "Bore pressure".into(),
                edges: vec![EdgePick::MidpointRadius {
                    centre: [0.0, 0.0, l],
                    radius: a,
                }],
                kind: LoadKind::Pressure { value: simplesim_core::Magnitude::Value(p) },
            }],
        }),
    }
}
