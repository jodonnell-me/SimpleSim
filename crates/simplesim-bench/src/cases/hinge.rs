//! Thick tubes held by a hinge in their bore (issue #152).
//!
//! A hinge holds the radial and axial movement of its round faces and leaves the turn
//! about the axis free. Both cases below have closed-form plane strain answers that the
//! hinge's conditions match exactly (the tube's ends are on rollers, so u_z = 0):
//!
//! * `hinge-torsion`: the bore turns under a torque while the outside is held. General
//!   solution of circumferential shear in a ring: u_θ = A r + B / r with the only stress
//!   τ_rθ = −2 μ B / r² (equilibrium dτ/dr + 2τ/r = 0 checked by substitution in the
//!   unit test). The torque T on the bore over the length h gives B = T / (4π μ h);
//!   u_θ(b) = 0 gives A = −B / b². The bore turns by u_θ(a) = B (1/a − a/b²). This needs
//!   the hinge to leave the turn free.
//! * `hinge-lame`: a quarter tube squeezed by outside pressure p with the bore on the
//!   hinge (u_r(a) = 0). Radially symmetric plane strain solution u_r = C₁ r + C₂ / r,
//!   σ_r = 2(λ+μ)C₁ − 2μC₂/r², σ_θ = 2(λ+μ)C₁ + 2μC₂/r²; u_r(a) = 0 gives C₂ = −C₁ a²
//!   and σ_r(b) = −p gives C₁ = −p / (2(λ+μ) + 2μ a²/b²). This needs the hinge to hold
//!   the bore radially.
//!
//! The general solutions are those of Timoshenko & Goodier, *Theory of Elasticity*,
//! 3rd ed. (thick cylinder and ring problems; section numbers to be checked against the
//! book); the constants above are worked out here for these boundary conditions and
//! checked by substitution in the unit tests.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{Axis, FixtureKind, LoadKind, Vec3};
use simplesim_mesh::Solid;
use std::f64::consts::PI;

const E: f64 = 200_000.0;
const NU: f64 = 0.3;
const A: f64 = 10.0;
const B: f64 = 20.0;
const H: f64 = 10.0;

fn steel() -> MaterialSpec {
    MaterialSpec {
        orthotropic: None,
        youngs_modulus: E,
        poisson_ratio: NU,
        density: 7.85e-9,
        yield_strength: Some(250.0),
    }
}

/// Lamé constants λ, μ (MPa).
fn lame_constants(e: f64, nu: f64) -> (f64, f64) {
    (
        e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu)),
        e / (2.0 * (1.0 + nu)),
    )
}

/// Turn of the bore (mm, round the axis) of a ring a..b, length h, held outside, torque
/// t on the bore: B (1/a − a/b²), B = T / (4π μ h).
fn bore_turn(t: f64, a: f64, b: f64, h: f64, e: f64, nu: f64) -> f64 {
    let (_, mu) = lame_constants(e, nu);
    t / (4.0 * PI * mu * h) * (1.0 / a - a / (b * b))
}

/// (u_r(b) in mm, σ_θ(a) in MPa) of a ring a..b in plane strain with u_r(a) = 0 and
/// outside pressure p.
fn pinned_lame(p: f64, a: f64, b: f64, e: f64, nu: f64) -> (f64, f64) {
    let (lambda, mu) = lame_constants(e, nu);
    let c1 = -p / (2.0 * (lambda + mu) + 2.0 * mu * a * a / (b * b));
    let c2 = -c1 * a * a;
    (
        c1 * b + c2 / b,
        2.0 * (lambda + mu) * c1 + 2.0 * mu * c2 / (a * a),
    )
}

fn tube() -> Solid {
    Solid::cylinder([0.0; 3], [0.0, 0.0, H], B).cut(Solid::cylinder(
        [0.0, 0.0, -1.0],
        [0.0, 0.0, H + 2.0],
        A,
    ))
}

fn ends() -> FixtureSpec {
    FixtureSpec {
        name: "Ends".into(),
        faces: vec![
            FacePick::plane([0.0, 0.0, -1.0], 0.0),
            FacePick::plane([0.0, 0.0, 1.0], H),
        ],
        kind: FixtureKind::Roller,
    }
}

fn pin() -> FixtureSpec {
    FixtureSpec {
        name: "Pin".into(),
        faces: vec![FacePick::cylinder(A)],
        kind: FixtureKind::Hinge,
    }
}

/// Tube r = 10..20 mm, 10 mm long along Z, steel; hinge on the bore, outside fixed,
/// rollers on both ends; torque 100 000 N·mm about +Z on the bore. Reads the bore's turn
/// UY at (10, 0, 5): 7.7588e-4 mm.
///
/// The fine mesh (1.5 mm, about 67 000 equations) runs nightly only, to keep the
/// pull-request run within its time budget; the pull-request run gates the coarse,
/// medium and automatic meshes (`Case::fine_level`). Pass bands unchanged.
pub fn hinge_torsion() -> Case {
    let t = 100_000.0;
    Case {
        name: "hinge-torsion".into(),
        description: "A thick ring held round the outside, with a hinge in its bore turned by \
                      a torque: the bore turns, the ring shears."
            .into(),
        geometry: Geometry::Built(tube()),
        material: steel(),
        fixtures: vec![
            pin(),
            FixtureSpec {
                name: "Rim".into(),
                faces: vec![FacePick::cylinder(B)],
                kind: FixtureKind::Fixed,
            },
            ends(),
        ],
        loads: vec![LoadSpec {
            name: "Turn".into(),
            faces: vec![FacePick::cylinder(A)],
            kind: LoadKind::Torque {
                value: t,
                axis: Axis {
                    origin: Vec3::new(0.0, 0.0, 0.0),
                    direction: Vec3::new(0.0, 0.0, 1.0),
                },
            },
        }],
        measures: vec![Measure {
            name: "bore turn (UY)".into(),
            component: Component::Uy,
            location: Location::Point([A, 0.0, H / 2.0]),
            reference: bore_turn(t, A, B, H, E, NU),
            source: "Closed form worked out for this case from the ring shear solution \
                     u_theta = A r + B / r (Timoshenko & Goodier, Theory of Elasticity, 3rd \
                     ed., section to be checked): u_theta(a) = T/(4 pi mu h) (1/a - a/b^2) \
                     = 7.7588e-4 mm"
                .into(),
        }],
        gated: true,
        sizes: [6.0, 3.0, 1.5],
        level: Level::Pr,
        fine_level: Level::Nightly,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// Quarter tube r = 10..20 mm, 10 mm long, steel; hinge on the bore, rollers on the cut
/// planes x = 0 and y = 0 and on both ends; 100 MPa pressure on the outside. Reads the
/// outside's movement UX at (20, 0, 5) = −3.5455e-3 mm and the hoop stress SY at the
/// bore (10, 0, 5) = −54.545 MPa.
///
/// The bore point lies on the edge where the hinge meets the cut-plane roller, and the
/// Tet10 nodal stress there moves by a few tenths of a percent from mesh to mesh (at
/// sizes 4 / 2 / 1 mm: 0.47 %, 0.53 %, 0.08 %; at 1.5 mm it read 1.08 %). The sizes are
/// 4 / 2 / 1 mm, as first designed; the displacement converges smoothly (0.006 % to
/// 0.0001 %).
pub fn hinge_lame() -> Case {
    let p = 100.0;
    let (u_b, hoop_a) = pinned_lame(p, A, B, E, NU);
    let quarter = tube().intersect(Solid::cuboid([0.0; 3], [B, B, H]));
    let cut = |name: &str, normal: [f64; 3]| FixtureSpec {
        name: name.into(),
        faces: vec![FacePick::plane(normal, 0.0)],
        kind: FixtureKind::Roller,
    };
    let source = "Closed form worked out for this case from the radially symmetric plane \
                  strain solution u_r = C1 r + C2 / r (Timoshenko & Goodier, Theory of \
                  Elasticity, 3rd ed., thick cylinder, section to be checked) with u_r(a) = 0 \
                  and sigma_r(b) = -p";
    Case {
        name: "hinge-lame".into(),
        description: "A thick pipe squeezed from outside with a hinge in its bore that stops \
                      the bore shrinking: movement and hoop stress."
            .into(),
        geometry: Geometry::Built(quarter),
        material: steel(),
        fixtures: vec![
            pin(),
            cut("Cut x = 0", [-1.0, 0.0, 0.0]),
            cut("Cut y = 0", [0.0, -1.0, 0.0]),
            ends(),
        ],
        loads: vec![LoadSpec {
            name: "Squeeze".into(),
            faces: vec![FacePick::cylinder(B)],
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(p),
            },
        }],
        measures: vec![
            Measure {
                name: "outside movement (UX)".into(),
                component: Component::Ux,
                location: Location::Point([B, 0.0, H / 2.0]),
                reference: u_b,
                source: format!("{source}: u_r(b) = C1 (b - a^2/b) = -3.5455e-3 mm"),
            },
            Measure {
                name: "hoop stress at bore (SY)".into(),
                component: Component::Syy,
                location: Location::Point([A, 0.0, H / 2.0]),
                reference: hoop_a,
                source: format!("{source}: sigma_theta(a) = 2 lambda C1 = -54.545 MPa"),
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

    /// The constants satisfy the boundary conditions and equilibrium (checked here by
    /// substitution, not taken from a book), and the numbers quoted in the sources.
    #[test]
    fn reference_values_match_the_hand_calculation() {
        let (lambda, mu) = lame_constants(E, NU);
        // Ring shear: tau(r) = -2 mu B / r^2; torque on a circle tau 2 pi r^2 h = -T.
        let t = 100_000.0;
        let bb = t / (4.0 * PI * mu * H);
        for r in [A, 15.0, B] {
            let tau = -2.0 * mu * bb / (r * r);
            assert!((tau * 2.0 * PI * r * r * H + t).abs() < 1e-9 * t);
            // d tau / dr + 2 tau / r = 0, by a central difference.
            let d = 1e-4;
            let tau_at = |x: f64| -2.0 * mu * bb / (x * x);
            let dt = (tau_at(r + d) - tau_at(r - d)) / (2.0 * d);
            assert!((dt + 2.0 * tau / r).abs() < 1e-6 * tau.abs() / r);
        }
        let u = bore_turn(t, A, B, H, E, NU);
        assert!((u - 7.7588e-4).abs() < 1e-8, "{u}");
        // u_theta(b) = 0.
        assert!((-bb / (B * B) * B + bb / B).abs() < 1e-15);

        let p = 100.0;
        let (u_b, hoop_a) = pinned_lame(p, A, B, E, NU);
        let c1 = -p / (2.0 * (lambda + mu) + 2.0 * mu * A * A / (B * B));
        let c2 = -c1 * A * A;
        let sr = |r: f64| 2.0 * (lambda + mu) * c1 - 2.0 * mu * c2 / (r * r);
        let st = |r: f64| 2.0 * (lambda + mu) * c1 + 2.0 * mu * c2 / (r * r);
        assert!((c1 * A + c2 / A).abs() < 1e-15, "u_r(a) = 0");
        assert!((sr(B) + p).abs() < 1e-9, "sigma_r(b) = -p");
        for r in [A, 15.0, B] {
            let d = 1e-4;
            let dsr = (sr(r + d) - sr(r - d)) / (2.0 * d);
            assert!((dsr + (sr(r) - st(r)) / r).abs() < 1e-6 * p / r);
        }
        assert!((u_b + 3.5455e-3).abs() < 1e-7, "{u_b}");
        assert!((hoop_a + 54.545).abs() < 1e-3, "{hoop_a}");
    }
}
