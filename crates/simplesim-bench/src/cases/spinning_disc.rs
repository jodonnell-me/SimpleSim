//! Rotating solid disc (issue #300): the centrifugal load in plane stress,
//! axisymmetric and 3D.
//!
//! Reference: a disc of uniform thickness, outer radius b, spinning at ω (rad/s), with
//! density ρ (S. P. Timoshenko, J. N. Goodier, *Theory of Elasticity*, 3rd ed., §32
//! "Rotating disks of uniform thickness" — formulas written from memory, to be checked
//! against the book), plane stress (a thin disc):
//!
//! - radial stress σr = (3 + ν)/8 · ρω² (b² − r²),
//! - hoop stress σθ = (3 + ν)/8 · ρω² b² − (1 + 3ν)/8 · ρω² r²,
//! - radial movement u = r (σθ − ν σr) / E (Hooke's law with ε_θ = u / r).
//!
//! The unit test [`tests::formulas_satisfy_elasticity`] checks these satisfy radial
//! equilibrium dσr/dr + (σr − σθ)/r + ρω² r = 0, compatibility du/dr = (σr − ν σθ)/E and
//! the free rim σr(b) = 0, so they are the exact solution whatever the book's numbering.
//!
//! A long cylinder whose ends cannot move along the axis (ε_z = 0, plane strain) has the
//! same solution with E → E/(1 − ν²) and ν → ν/(1 − ν) (the plane strain substitution
//! of Timoshenko & Goodier, ch. 2 — section to be checked; with ε_z = 0, Hooke's law in
//! r and θ takes exactly this form and equilibrium is unchanged). The axisymmetric and 3D
//! cases put rollers on both ends of a 10 mm thick disc, so they meet that condition
//! exactly: a thin 3D disc with free faces would only approach the plane stress answer.
//!
//! Steel, 10 000 rpm (ω = 1047.2 rad/s), b = 100 mm: ρω² b² = 86.08 MPa. Values are
//! read at r = 50 mm (stresses) and at the rim (movement); at a point on the X axis the
//! radial direction is X and the hoop direction Y.

use crate::case::{
    Case, Component, EdgeFixtureSpec, EdgeLoadSpec, EdgePick, FacePick, FixtureSpec, Geometry,
    Level, Location, MaterialSpec, Measure, SectionFrom, SectionSpec, TwoD,
};
use simplesim_core::{Dimension, FixtureKind, LoadKind, PartAxis, SpinAxis};
use simplesim_mesh::Solid;

const E: f64 = 200_000.0;
const NU: f64 = 0.3;
const RHO: f64 = 7.85e-9;
const RPM: f64 = 10_000.0;
const B: f64 = 100.0;
const H: f64 = 10.0;

fn steel() -> MaterialSpec {
    MaterialSpec {
        orthotropic: None,
        youngs_modulus: E,
        poisson_ratio: NU,
        density: RHO,
        yield_strength: Some(250.0),
    }
}

fn omega() -> f64 {
    simplesim_core::coords::rpm_to_rad_per_s(RPM)
}

/// (σr, σθ, u) at radius `r` of a solid disc of radius `b` (plane stress formulas with
/// the given E and ν; see the module notes).
fn disc(r: f64, b: f64, w: f64, e: f64, nu: f64) -> (f64, f64, f64) {
    let q = RHO * w * w;
    let sr = (3.0 + nu) / 8.0 * q * (b * b - r * r);
    let st = (3.0 + nu) / 8.0 * q * b * b - (1.0 + 3.0 * nu) / 8.0 * q * r * r;
    (sr, st, r * (st - nu * sr) / e)
}

/// Plane stress (thin disc).
fn plane_stress(r: f64) -> (f64, f64, f64) {
    disc(r, B, omega(), E, NU)
}

/// Plane strain (ε_z = 0): E → E/(1 − ν²), ν → ν/(1 − ν).
fn plane_strain(r: f64) -> (f64, f64, f64) {
    disc(r, B, omega(), E / (1.0 - NU * NU), NU / (1.0 - NU))
}

fn spin() -> LoadKind {
    LoadKind::Centrifugal {
        rpm: RPM,
        axis: SpinAxis::Global { axis: PartAxis::Z },
        angular_acceleration: 0.0,
    }
}

const PLANE_STRESS_SOURCE: &str = "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., \
     sec. 32 (rotating disk of uniform thickness; section and formulas from memory, to be \
     checked; they are checked to satisfy equilibrium, compatibility and the free rim by a \
     unit test), plane stress";
const PLANE_STRAIN_SOURCE: &str = "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., \
     sec. 32 (rotating disk; to be checked) with the plane strain substitution E/(1 - nu^2), \
     nu/(1 - nu) for eps_z = 0 (ends on rollers)";

/// The three readings: radial and hoop stress at r = 50 mm, rim movement, at height `z`.
fn measures(z: f64, f: fn(f64) -> (f64, f64, f64), source: &str) -> Vec<Measure> {
    let r = B / 2.0;
    vec![
        Measure {
            name: "radial stress at r = 50 (SX)".into(),
            component: Component::Sxx,
            location: Location::Point([r, 0.0, z]),
            reference: f(r).0,
            source: source.into(),
        },
        Measure {
            name: "hoop stress at r = 50 (SY)".into(),
            component: Component::Syy,
            location: Location::Point([r, 0.0, z]),
            reference: f(r).1,
            source: source.into(),
        },
        Measure {
            name: "rim grows (UX)".into(),
            component: Component::Ux,
            location: Location::Point([B, 0.0, z]),
            reference: f(B).2,
            source: format!("{source}; u = r (sigma_t - nu sigma_r) / E"),
        },
    ]
}

/// The quarter disc in the +X, +Y quadrant, r ≤ 100 mm, z from 0 to 10.
fn quarter_disc() -> Solid {
    Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, H], B)
        .intersect(Solid::cuboid([0.0, 0.0, 0.0], [B, B, H]))
}

fn edge_roller(name: &str, normal: [f64; 3], offset: f64) -> EdgeFixtureSpec {
    EdgeFixtureSpec {
        name: name.into(),
        edges: vec![EdgePick::OnPlane { normal, offset }],
        kind: FixtureKind::Roller,
    }
}

fn spin_2d() -> EdgeLoadSpec {
    EdgeLoadSpec {
        name: "Spin".into(),
        edges: Vec::new(),
        kind: spin(),
    }
}

/// Plane stress quarter disc (the flat face z = 10 of the quarter cylinder, thickness
/// 10 mm), rollers on the two straight edges, 10 000 rpm about Z. Gated (Tri6), every
/// pull request.
pub fn spinning_disc_2d() -> Case {
    Case {
        name: "spinning-disc-2d".into(),
        description: "A thin steel disc spinning at 10 000 rpm (plane stress): the radial \
                      and hoop stress and the growth of the rim, against the textbook \
                      rotating-disc formulas."
            .into(),
        geometry: Geometry::Built(quarter_disc()),
        material: steel(),
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: measures(H, plane_stress, PLANE_STRESS_SOURCE),
        gated: true,
        sizes: [20.0, 10.0, 5.0],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: Some(TwoD {
            dimension: Dimension::PlaneStress { thickness: H },
            section: SectionSpec {
                from: SectionFrom::FlatFace(FacePick::plane([0.0, 0.0, 1.0], H)),
                axes: None,
                axis: None,
            },
            fixtures: vec![
                edge_roller("Cut x = 0", [1.0, 0.0, 0.0], 0.0),
                edge_roller("Cut y = 0", [0.0, 1.0, 0.0], 0.0),
            ],
            loads: vec![spin_2d()],
        }),
    }
}

/// Axisymmetric solid cylinder r ≤ 100 mm, 10 mm long (the wall section in the plane
/// y = 0, radial X, axial Z), rollers on both ends (ε_z = 0), 10 000 rpm about its axis.
/// Gated (Tri6), every pull request.
pub fn spinning_disc_axisym() -> Case {
    Case {
        name: "spinning-disc-axisym".into(),
        description: "A steel disc spinning at 10 000 rpm with its faces held flat, as a spun \
                      section (axisymmetric): radial and hoop stress and the growth of the \
                      rim."
            .into(),
        geometry: Geometry::Built(Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, H], B)),
        material: steel(),
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: measures(H / 2.0, plane_strain, PLANE_STRAIN_SOURCE),
        gated: true,
        sizes: [20.0, 10.0, 5.0],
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
            fixtures: vec![
                edge_roller("Bottom face", [0.0, 0.0, 1.0], 0.0),
                edge_roller("Top face", [0.0, 0.0, 1.0], H),
            ],
            loads: vec![spin_2d()],
        }),
    }
}

/// 3D quarter disc r ≤ 100 mm, 10 mm thick, rollers on the two cuts and on both faces
/// (ε_z = 0), 10 000 rpm about Z. Gated (Tet10), nightly (the fine 3D mesh is too slow
/// for the pull-request budget), like the 3D `lame` case.
pub fn spinning_disc_3d() -> Case {
    let roller = |name: &str, normal: [f64; 3], offset: f64| FixtureSpec {
        name: name.into(),
        faces: vec![FacePick::plane(normal, offset)],
        kind: FixtureKind::Roller,
    };
    Case {
        name: "spinning-disc-3d".into(),
        description: "A steel disc spinning at 10 000 rpm with its faces held flat (3D \
                      quarter model): radial and hoop stress and the growth of the rim."
            .into(),
        geometry: Geometry::Built(quarter_disc()),
        material: steel(),
        fixtures: vec![
            roller("Cut x = 0", [-1.0, 0.0, 0.0], 0.0),
            roller("Cut y = 0", [0.0, -1.0, 0.0], 0.0),
            roller("Bottom face", [0.0, 0.0, -1.0], 0.0),
            roller("Top face", [0.0, 0.0, 1.0], H),
        ],
        loads: vec![crate::case::LoadSpec {
            name: "Spin".into(),
            faces: Vec::new(),
            kind: spin(),
        }],
        measures: measures(H / 2.0, plane_strain, PLANE_STRAIN_SOURCE),
        gated: true,
        sizes: [20.0, 10.0, 5.0],
        level: Level::Nightly,
        fine_level: Level::Nightly,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Radial equilibrium, compatibility (central differences, 1e-7 of ρω² b) and the
    /// free rim, for the plane stress and plane strain forms; and the hand values of the
    /// module notes (ρω² b² = 86.08 MPa).
    #[test]
    fn formulas_satisfy_elasticity() {
        let w = omega();
        let q = RHO * w * w;
        assert!((q * B * B - 86.08).abs() < 0.01, "{}", q * B * B);
        for (e, nu) in [(E, NU), (E / (1.0 - NU * NU), NU / (1.0 - NU))] {
            for i in 1..10 {
                let r = B * f64::from(i) / 10.0;
                let h = 1e-4;
                let (sr, st, _) = disc(r, B, w, e, nu);
                let (srp, _, up) = disc(r + h, B, w, e, nu);
                let (srm, _, um) = disc(r - h, B, w, e, nu);
                let eq = (srp - srm) / (2.0 * h) + (sr - st) / r + q * r;
                assert!(eq.abs() < 1e-7 * q * B, "r {r}: {eq}");
                let compat = (up - um) / (2.0 * h) - (sr - nu * st) / e;
                assert!(compat.abs() < 1e-7 * q * B / e, "r {r}: {compat}");
            }
            assert!(disc(B, B, w, e, nu).0.abs() < 1e-12);
        }
    }
}
