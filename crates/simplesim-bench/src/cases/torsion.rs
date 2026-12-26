//! Solid round shaft in torsion.
//!
//! The book, section and equation numbers cited in this file are from memory (the books
//! could not be opened when it was written) and are to be checked against the books; the
//! formulas themselves are checked by hand in the unit tests below.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{Axis, FixtureKind, LoadKind, Vec3};
use simplesim_mesh::Solid;
use std::f64::consts::PI;

/// Polar moment of a solid circle, `J = pi R^4 / 2` (mm^4).
fn polar_moment(r: f64) -> f64 {
    PI * r.powi(4) / 2.0
}

/// Maximum shear stress `tau = T R / J` (Timoshenko & Goodier, *Theory of Elasticity*,
/// 3rd ed., section 101 "Torsion of circular shafts" eq. for the stress; Gere & Goodno,
/// *Mechanics of Materials*, 8th ed., eq. 3-11). Units: MPa.
fn shear_stress(t: f64, r: f64) -> f64 {
    t * r / polar_moment(r)
}

/// Twist angle `phi = T L / (G J)` (Timoshenko & Goodier section 101; Gere & Goodno eq.
/// 3-15) times `R`: the sideways movement of a point on the rim, in mm.
fn rim_movement(t: f64, r: f64, len: f64, e: f64, nu: f64) -> f64 {
    let g = e / (2.0 * (1.0 + nu));
    t * len / (g * polar_moment(r)) * r
}

/// Shaft of radius 10 mm and length 100 mm along Z, steel (E 200 GPa, nu 0.3), fixed at
/// z = 0 and twisted by 100 000 N mm (right-hand about +Z) spread over the free end.
///
/// Case sheet: reference - Saint-Venant torsion of a circular section (formulas above);
/// the end torque is applied as the exact traction `T r / J` (so only the fixed end
/// disturbs the field, and that dies out within about one radius). Measures - the sideways
/// movement `UY` of the rim point (10, 0, 100) on the loaded end, and the shear stress
/// `SYZ` at the surface at mid-length (10, 0, 50), ten radii from either end.
pub fn torsion() -> Case {
    let (r, len, t, e, nu) = (10.0, 100.0, 100_000.0, 200_000.0, 0.3);
    Case {
        name: "torsion".into(),
        description: "A round steel shaft held at one end and twisted at the other: twist \
                      and shear stress (Saint-Venant)."
            .into(),
        geometry: Geometry::Built(Solid::cylinder([0.0; 3], [0.0, 0.0, len], r)),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: e,
            poisson_ratio: nu,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: vec![FixtureSpec {
            name: "Fixed end".into(),
            faces: vec![FacePick::plane([0.0, 0.0, -1.0], 0.0)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![
            LoadSpec {
                name: "Twist".into(),
                faces: vec![FacePick::plane([0.0, 0.0, 1.0], len)],
                kind: LoadKind::Torque {
                    value: t,
                    axis: Axis {
                        origin: Vec3::new(0.0, 0.0, len),
                        direction: Vec3::new(0.0, 0.0, 1.0),
                    },
                },
            },
        ],
        measures: vec![
            Measure {
                name: "rim movement at the end (UY)".into(),
                component: Component::Uy,
                location: Location::Point([r, 0.0, len]),
                reference: rim_movement(t, r, len, e, nu),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 101 (section number from memory, to be checked against the book), \
                         twist phi = T L / (G J), rim movement phi R = 0.08276 mm; \
                         Gere & Goodno, Mechanics of Materials, 8th ed., eq. 3-15"
                    .into(),
            },
            Measure {
                name: "shear stress at the surface (SYZ)".into(),
                component: Component::Syz,
                location: Location::Point([r, 0.0, len / 2.0]),
                reference: shear_stress(t, r),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 101 (section number from memory, to be checked against the book), \
                         tau = T R / J = 63.66 MPa; Gere & Goodno, Mechanics of Materials, \
                         8th ed., eq. 3-11"
                    .into(),
            },
        ],
        gated: true,
        sizes: [9.0, 4.5, 2.5],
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
        // J = pi * 10^4 / 2 = 15707.96 mm^4; tau = 1e5 * 10 / J = 63.662 MPa.
        assert!((shear_stress(100_000.0, 10.0) - 63.661_977).abs() < 1e-5);
        // G = 76923.08; phi = 1e5 * 100 / (G * J) = 0.0082760 rad; times R = 0.082760 mm.
        let u = rim_movement(100_000.0, 10.0, 100.0, 200_000.0, 0.3);
        assert!((u - 0.082_76).abs() < 1e-5, "{u}");
    }
}
