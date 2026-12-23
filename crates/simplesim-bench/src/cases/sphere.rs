//! Thick spherical shell under internal pressure.
//!
//! The book, section and equation numbers cited in this file are from memory (the books
//! could not be opened when it was written) and are to be checked against the books; the
//! formulas themselves are checked by hand in the unit tests below.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FaceKind, FixtureKind, LoadKind};
use simplesim_mesh::Solid;

/// Hoop stress at the inner surface: `p (b^3 + 2 a^3) / (2 (b^3 - a^3))` (Timoshenko &
/// Goodier, *Theory of Elasticity*, 3rd ed., section 141, "Spherical shell", the
/// `sigma_t` equation at `r = a`). Units: MPa.
fn hoop_at_bore(p: f64, a: f64, b: f64) -> f64 {
    p * (b.powi(3) + 2.0 * a.powi(3)) / (2.0 * (b.powi(3) - a.powi(3)))
}

/// Radial displacement at the inner surface:
/// `u = p a^3 r / (E (b^3 - a^3)) * [(1 - 2 nu) + (1 + nu) b^3 / (2 r^3)]` at `r = a`
/// (Timoshenko & Goodier section 141, from `u = r (sigma_t - nu (sigma_r + sigma_t)) / E`
/// with the section 141 stresses). Units: mm.
fn radial_at_bore(p: f64, a: f64, b: f64, e: f64, nu: f64) -> f64 {
    let k = b.powi(3) - a.powi(3);
    p * a.powi(4) / (e * k) * ((1.0 - 2.0 * nu) + (1.0 + nu) * b.powi(3) / (2.0 * a.powi(3)))
}

/// Eighth of a hollow ball, inner radius 10 mm, outer 20 mm, steel (E 200 GPa, nu 0.3),
/// inner pressure 100 MPa.
///
/// Case sheet: geometry - the +X, +Y, +Z octant of the shell; supports - rollers on the
/// three cut planes (x = 0, y = 0, z = 0: spherical symmetry); load - 100 MPa pressure
/// on the inner sphere; reference - Timoshenko & Goodier section 141 (formulas above).
/// Measures are read at the inner surface on the X axis: the radial movement is `UX` and
/// the hoop stress is `SY` (equal to the other hoop stress `SZ` by symmetry).
pub fn sphere() -> Case {
    let (a, b, p, e, nu) = (10.0, 20.0, 100.0, 200_000.0, 0.3);
    let shell = Solid::sphere([0.0; 3], b)
        .cut(Solid::sphere([0.0; 3], a))
        .intersect(Solid::cuboid([0.0; 3], [b, b, b]));
    let roller = |name: &str, normal: [f64; 3]| FixtureSpec {
        name: name.into(),
        faces: vec![FacePick::plane(normal, 0.0)],
        kind: FixtureKind::Roller,
    };
    Case {
        name: "sphere".into(),
        description: "A thick hollow ball pushed from the inside by pressure: hoop stress \
                      and outward movement of the inner surface."
            .into(),
        geometry: Geometry::Built(shell),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: e,
            poisson_ratio: nu,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: vec![
            roller("X cut", [-1.0, 0.0, 0.0]),
            roller("Y cut", [0.0, -1.0, 0.0]),
            roller("Z cut", [0.0, 0.0, -1.0]),
        ],
        loads: vec![LoadSpec {
            name: "Inner pressure".into(),
            faces: vec![FacePick {
                kind: Some(FaceKind::Sphere),
                radius: Some(a),
                ..FacePick::default()
            }],
            kind: LoadKind::Pressure { value: simplesim_core::Magnitude::Value(p) },
        }],
        measures: vec![
            Measure {
                name: "hoop stress at bore (SY)".into(),
                component: Component::Syy,
                location: Location::Point([a, 0.0, 0.0]),
                reference: hoop_at_bore(p, a, b),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 141 (section number from memory, to be checked against the book) \
                         (spherical shell), sigma_t = p (b^3 + 2 a^3) / (2 (b^3 - a^3)) \
                         at r = a = 71.43 MPa"
                    .into(),
            },
            Measure {
                name: "bore growth (UX)".into(),
                component: Component::Ux,
                location: Location::Point([a, 0.0, 0.0]),
                reference: radial_at_bore(p, a, b, e, nu),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 141 (section number from memory, to be checked against the book), \
                         radial displacement of a spherical shell at r = a: 0.004000 mm"
                    .into(),
            },
        ],
        gated: true,
        sizes: [6.0, 2.2, 1.4],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_values_match_the_hand_calculation() {
        // (8000 + 2000) / (2 * 7000) * 100 = 71.4286 MPa.
        assert!((hoop_at_bore(100.0, 10.0, 20.0) - 500.0 / 7.0).abs() < 1e-9);
        // 100 * 1e4 / (200000 * 7000) * (0.4 + 1.3 * 4) = 0.004 mm.
        let u = radial_at_bore(100.0, 10.0, 20.0, 200_000.0, 0.3);
        assert!((u - 0.004).abs() < 1e-12, "{u}");
    }
}
