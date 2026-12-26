//! An orthotropic plate with a small round hole (issue #158): tracked, not gated.

use crate::case::{
    Case, Component, EdgeFixtureSpec, EdgeLoadSpec, EdgePick, FacePick, Geometry, Level, Location,
    MaterialSpec, Measure, SectionFrom, SectionSpec, TwoD,
};
use simplesim_core::{Dimension, FixtureKind, LoadKind, Orthotropic};
use simplesim_mesh::Solid;

/// The stress concentration factor at a round hole in an infinite orthotropic plate
/// pulled along material direction 1, at the side of the hole across the pull:
/// K = 1 + √(2 (√(E1/E2) − ν12) + E1/G12). Source: S. G. Lekhnitskii, *Anisotropic
/// Plates*, Gordon and Breach, 1968 (formula and section written from memory — to be
/// checked). For an isotropic plate (E1 = E2, G12 = E/(2(1 + ν))) it gives Kirsch's 3,
/// which the unit test checks.
pub(crate) fn lekhnitskii_factor(e1: f64, e2: f64, g12: f64, nu12: f64) -> f64 {
    1.0 + (2.0 * ((e1 / e2).sqrt() - nu12) + e1 / g12).sqrt()
}

/// The Kirsch plate of `kirsch-2d` (quarter of an 80 × 80 mm plate, hole Ø4 mm, plane
/// stress) made of an orthotropic material with direction 1 along the pull (X) and 3
/// along the plate normal (the default material directions).
///
/// Case sheet
///
/// * Material (made up for the case, not a real material): E1 = 40 000, E2 = E3 =
///   10 000, G12 = G13 = 5000, G23 = 4000 MPa, ν12 = ν13 = ν23 = 0.25. Plane stress
///   uses E1, E2, G12 and ν12 only.
/// * Supports and load: as `kirsch-2d` (rollers on the symmetry lines, 100 MPa pull on
///   x = 40).
/// * Reference: Lekhnitskii's infinite-plate factor (to be checked):
///   K = 1 + √(2 (√4 − 0.25) + 8) = 1 + √11.5 = 4.391, so σ_x = 439.1 MPa at (0, 2).
///   The plate is 20 hole diameters wide; the finite-width effect for this material is
///   not known here (for an isotropic plate it is 0.1 %).
/// * Reading: SX at the hole edge across the load, (0, 2, 0).
/// * Seen when the case was added (Tri6, uniform sizes): 0.4 mm 6.9 % low, 0.2 mm 3.6 %,
///   0.1 mm 0.6 % (741 000 nodes, too big to run nightly), so the solver converges to
///   the remembered formula. The automatic mesh is 9 % low: the stress falls away from
///   the hole faster than for an isotropic plate.
///
/// **Tracked, not gated** (owner rule: a reference that is not checked does not gate),
/// nightly only.
pub fn orthotropic_hole_2d() -> Case {
    let (r, half, t, sigma) = (2.0, 40.0, 1.0, 100.0);
    let o = Orthotropic {
        e1: 40_000.0,
        e2: 10_000.0,
        e3: 10_000.0,
        g12: 5_000.0,
        g13: 5_000.0,
        g23: 4_000.0,
        nu12: 0.25,
        nu13: 0.25,
        nu23: 0.25,
    };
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
    let k = lekhnitskii_factor(o.e1, o.e2, o.g12, o.nu12);
    Case {
        name: "orthotropic-hole-2d".into(),
        description: "A wide thin plate (flat, plane stress) of a material that is stiffer \
                      along the pull, with a small round hole: the stress at the side of the \
                      hole is about 4.4 times the pull (Lekhnitskii)."
            .into(),
        geometry: Geometry::Built(quarter),
        material: MaterialSpec {
            orthotropic: Some(o),
            youngs_modulus: o.e1,
            poisson_ratio: o.nu12,
            density: 1.5e-9,
            yield_strength: None,
        },
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: vec![Measure {
            name: "stress at hole edge (SX)".into(),
            component: Component::Sxx,
            location: Location::Point([0.0, r, 0.0]),
            reference: k * sigma,
            source: "Lekhnitskii, Anisotropic Plates (1968), infinite orthotropic plate with \
                     a circular hole, K = 1 + sqrt(2 (sqrt(E1/E2) - nu12) + E1/G12) = 4.391 \
                     (formula and section from memory, to be checked; the plate is 20 hole \
                     diameters wide, finite-width effect not known)"
                .into(),
        }],
        gated: false,
        sizes: [1.0, 0.4, 0.2],
        level: Level::Nightly,
        fine_level: Level::Nightly,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_factor_is_kirschs_three_for_an_isotropic_plate_and_4_391_here() {
        for nu in [0.0, 0.25, 0.3, 0.45] {
            let e = 70_000.0;
            let k = lekhnitskii_factor(e, e, e / (2.0 * (1.0 + nu)), nu);
            assert!((k - 3.0).abs() < 1e-12, "{k}");
        }
        let k = lekhnitskii_factor(40_000.0, 10_000.0, 5_000.0, 0.25);
        assert!((k - (1.0 + 11.5f64.sqrt())).abs() < 1e-12);
        assert!((k - 4.391).abs() < 5e-4);
    }
}
