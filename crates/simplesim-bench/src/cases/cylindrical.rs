//! A thick tube whose bore is pushed out by a cylindrical fixture (issue #301).
//!
//! `cylindrical-lame`: a quarter tube r = a..b with the bore on a cylindrical fixture
//! that moves it outwards by a given δ (round the axis and along it free), a pressure q
//! on the outside, rollers on the two cut planes (symmetry) and on both ends (ε_z = 0,
//! plane strain). (A study needs a load, so the outside carries the pressure; the bore
//! is held only by the fixture's given movement.) The Lamé solution of the thick
//! cylinder (Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., thick cylinder, §33
//! per issue #301; Roark's *Formulas for Stress and Strain*, 8th ed., Table 13.5 —
//! section and table numbers to be checked): σ_r = A − B/r², σ_θ = A + B/r², and with
//! ε_z = 0, u_r = r ε_θ = (1 + ν)/E ((1 − 2ν) A r + B/r). The two conditions
//! σ_r(b) = −q and u_r(a) = δ give A and B (a 2 × 2 linear system, solved below). The
//! unit test checks the result by substitution (equilibrium, both boundary conditions,
//! compatibility), so no number is taken from memory.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FixtureKind, LoadKind, Movement};
use simplesim_mesh::Solid;

const E: f64 = 200_000.0;
const NU: f64 = 0.3;
const A: f64 = 10.0;
const B: f64 = 20.0;
const H: f64 = 10.0;
/// The given radial movement of the bore (mm).
const DELTA: f64 = 0.01;

/// The outside pressure (MPa).
const Q: f64 = 50.0;

/// The Lamé constants (A, B) (MPa, MPa·mm²) with σ_r(b) = −q and u_r(a) = δ:
/// A − B/b² = −q and (1 + ν)/E ((1 − 2ν) A a + B/a) = δ, by Cramer's rule.
fn constants() -> (f64, f64) {
    let k = (1.0 + NU) / E;
    // [1, −1/b²; k (1 − 2ν) a, k / a] (A, B) = (−q, δ).
    let (m11, m12, m21, m22) = (1.0, -1.0 / (B * B), k * (1.0 - 2.0 * NU) * A, k / A);
    let det = m11 * m22 - m12 * m21;
    (
        (-Q * m22 - m12 * DELTA) / det,
        (m11 * DELTA - m21 * -Q) / det,
    )
}

/// (σ_r, σ_θ, u_r) at radius r.
fn lame(r: f64) -> (f64, f64, f64) {
    let (aa, bb) = constants();
    (
        aa - bb / (r * r),
        aa + bb / (r * r),
        (1.0 + NU) / E * ((1.0 - 2.0 * NU) * aa * r + bb / r),
    )
}

/// Quarter tube r = 10..20 mm, 10 mm long along Z, steel; the bore moved out by
/// δ = 0.01 mm by a cylindrical fixture; 50 MPa on the outside; rollers on the cut planes
/// and ends. Reads the outside's movement UX at (20, 0, 5) = 4.5909e-3 mm and the hoop stress
/// SY at the bore (10, 0, 5) = 147.552 MPa (values checked in the unit test).
pub fn cylindrical_lame() -> Case {
    let quarter = Solid::cylinder([0.0; 3], [0.0, 0.0, H], B)
        .cut(Solid::cylinder([0.0, 0.0, -1.0], [0.0, 0.0, H + 2.0], A))
        .intersect(Solid::cuboid([0.0; 3], [B, B, H]));
    let roller = |name: &str, faces: Vec<FacePick>| FixtureSpec {
        name: name.into(),
        faces,
        kind: FixtureKind::Roller,
    };
    let source = "Lame thick cylinder (Timoshenko & Goodier, Theory of Elasticity, 3rd ed., \
                  thick cylinder, section 33 per issue #301; Roark 8th ed., Table 13.5; \
                  section and table to be checked): sigma_r = A - B/r^2, sigma_theta = \
                  A + B/r^2, u_r = (1+nu)/E ((1-2nu) A r + B/r) (eps_z = 0), with A and B \
                  from sigma_r(b) = -q and u_r(a) = delta";
    Case {
        name: "cylindrical-lame".into(),
        description: "A thick pipe squeezed from outside while its bore is pushed outwards \
                      by a set amount with a cylindrical fixture: movement of the outside \
                      and hoop stress at the bore."
            .into(),
        geometry: Geometry::Built(quarter),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: E,
            poisson_ratio: NU,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: vec![
            FixtureSpec {
                name: "Bore".into(),
                faces: vec![FacePick::cylinder(A)],
                kind: FixtureKind::Cylindrical {
                    radial: Movement::Given { value: DELTA },
                    tangential: Movement::Free,
                    axial: Movement::Free,
                },
            },
            roller("Cut x = 0", vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)]),
            roller("Cut y = 0", vec![FacePick::plane([0.0, -1.0, 0.0], 0.0)]),
            roller(
                "Ends",
                vec![
                    FacePick::plane([0.0, 0.0, -1.0], 0.0),
                    FacePick::plane([0.0, 0.0, 1.0], H),
                ],
            ),
        ],
        loads: vec![LoadSpec {
            name: "Squeeze".into(),
            faces: vec![FacePick::cylinder(B)],
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(Q),
            },
        }],
        measures: vec![
            Measure {
                name: "outside movement (UX)".into(),
                component: Component::Ux,
                location: Location::Point([B, 0.0, H / 2.0]),
                reference: lame(B).2,
                source: format!("{source}: u_r(b) = 4.5909e-3 mm"),
            },
            Measure {
                name: "hoop stress at bore (SY)".into(),
                component: Component::Syy,
                location: Location::Point([A, 0.0, H / 2.0]),
                reference: lame(A).1,
                source: format!("{source}: sigma_theta(a) = 147.552 MPa"),
            },
        ],
        gated: true,
        sizes: [4.0, 2.0, 1.0],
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

    /// u_r(b) quoted in the source text (mm).
    const UB_VALUE: f64 = 4.5909e-3;
    /// σ_θ(a) quoted in the source text (MPa).
    const HOOP_VALUE: f64 = 147.552;

    /// The constants satisfy both boundary conditions, equilibrium and plane strain
    /// compatibility (by substitution), and the numbers quoted above.
    #[test]
    fn reference_values_match_the_hand_calculation() {
        assert!((lame(B).0 + Q).abs() < 1e-12, "sigma_r(b) = -q");
        assert!((lame(A).2 - DELTA).abs() < 1e-15, "u_r(a) = delta");
        for r in [A, 15.0, B] {
            let d = 1e-4;
            let dsr = (lame(r + d).0 - lame(r - d).0) / (2.0 * d);
            let (sr, st, ur) = lame(r);
            assert!((dsr + (sr - st) / r).abs() < 1e-6 * Q / r);
            let eps_t = ((1.0 - NU * NU) * st - NU * (1.0 + NU) * sr) / E;
            assert!((ur / r - eps_t).abs() < 1e-15);
        }
        assert!((lame(B).2 - UB_VALUE).abs() < 1e-7, "{}", lame(B).2);
        assert!((lame(A).1 - HOOP_VALUE).abs() < 1e-3, "{}", lame(A).1);
    }
}
