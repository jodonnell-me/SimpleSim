//! Lamé thick-walled cylinder under internal pressure (plane strain).
//!
//! The book, section and equation numbers cited in this file are from memory (the books
//! could not be opened when it was written) and are to be checked against the books; the
//! formulas themselves are checked by hand in the unit tests below.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FixtureKind, LoadKind};
use simplesim_mesh::Solid;

/// Hoop stress at the bore of a thick cylinder, `p a^2 (b^2 + a^2) / (r^2 (b^2 - a^2))`
/// at `r = a`, i.e. `p (b^2 + a^2) / (b^2 - a^2)` (Timoshenko & Goodier, *Theory of
/// Elasticity*, 3rd ed., section 28, "Thick-walled cylinder", eq. 3.9 form; same in
/// Roark, 8th ed., Table 13.5). Independent of the end condition. Units: MPa.
pub(super) fn hoop_at_bore(p: f64, a: f64, b: f64) -> f64 {
    p * (b * b + a * a) / (b * b - a * a)
}

/// Radial displacement at the bore for **plane strain** (`eps_z = 0`):
/// `u = (1 + nu) / E * [(1 - 2 nu) A r + B / r]` with `A = p a^2 / (b^2 - a^2)` and
/// `B = p a^2 b^2 / (b^2 - a^2)` at `r = a`. This is the plane-stress result of
/// Timoshenko & Goodier section 28 with `E -> E / (1 - nu^2)`, `nu -> nu / (1 - nu)`
/// (plane-strain substitution, chapter 2; section to be checked). Units: mm.
pub(super) fn radial_at_bore(p: f64, a: f64, b: f64, e: f64, nu: f64) -> f64 {
    let k = b * b - a * a;
    let aa = p * a * a / k;
    let bb = p * a * a * b * b / k;
    (1.0 + nu) / e * ((1.0 - 2.0 * nu) * aa * a + bb / a)
}

/// Quarter of a ring, inner radius 10 mm, outer radius 20 mm, length 10 mm, steel
/// (E 200 GPa, nu 0.3), inner pressure 100 MPa.
///
/// Case sheet: geometry - quarter of the ring in the +X, +Y quadrant, axis along Z;
/// supports - rollers on the two cut planes (x = 0, y = 0: axisymmetry) and on both end
/// faces (z = 0 and z = 10: plane strain, `eps_z = 0`); load - 100 MPa pressure on the
/// bore; reference - Lamé's solution (formulas above). Measures are read at the bore on
/// the y = 0 plane at mid-length (hoop stress is `SY` there, radial displacement `UX`),
/// well away from any end effect because the end rollers make the answer uniform in Z.
///
/// Gated, nightly only. Tet10 is already within 0.3 % on the coarsest mesh the mesher can
/// make (one layer of quadratic elements, 12 elements per circle from the default
/// curvature setting), so every size is inside the bands and the errors scatter by a few
/// tenths of a percent (mesh noise); the "error must fall" rule accepts that through its
/// small allowed rise once the error is inside the band. Checked with every size scaled
/// 0.9 to 1.1.
pub fn lame() -> Case {
    let (a, b, l, p, e, nu) = (10.0, 20.0, 10.0, 100.0, 200_000.0, 0.3);
    let ring = Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, l], b)
        .cut(Solid::cylinder([0.0, 0.0, -1.0], [0.0, 0.0, l + 2.0], a))
        .intersect(Solid::cuboid([0.0, 0.0, 0.0], [b, b, l]));
    let roller = |name: &str, normal: [f64; 3], offset: f64| FixtureSpec {
        name: name.into(),
        faces: vec![FacePick::plane(normal, offset)],
        kind: FixtureKind::Roller,
    };
    Case {
        name: "lame".into(),
        description: "A thick-walled pipe pushed from the inside by pressure: hoop stress \
                      and outward movement of the bore (Lamé)."
            .into(),
        geometry: Geometry::Built(ring),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: e,
            poisson_ratio: nu,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: vec![
            roller("X cut", [-1.0, 0.0, 0.0], 0.0),
            roller("Y cut", [0.0, -1.0, 0.0], 0.0),
            roller("Bottom end", [0.0, 0.0, -1.0], 0.0),
            roller("Top end", [0.0, 0.0, 1.0], l),
        ],
        loads: vec![LoadSpec {
            name: "Bore pressure".into(),
            faces: vec![FacePick::cylinder(a)],
            kind: LoadKind::Pressure { value: simplesim_core::Magnitude::Value(p) },
        }],
        measures: vec![
            Measure {
                name: "hoop stress at bore (SY)".into(),
                component: Component::Syy,
                location: Location::Point([a, 0.0, l / 2.0]),
                reference: hoop_at_bore(p, a, b),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 (section number from memory, to be checked against the book) \
                         (thick-walled cylinder), sigma_t = p (b^2 + a^2) / (b^2 - a^2) \
                         at r = a = 166.67 MPa; Roark 8th ed., Table 13.5"
                    .into(),
            },
            Measure {
                name: "bore growth (UX)".into(),
                component: Component::Ux,
                location: Location::Point([a, 0.0, l / 2.0]),
                reference: radial_at_bore(p, a, b, e, nu),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 28 (section number from memory, to be checked against the book), \
                         radial displacement of a thick cylinder, with the plane-strain \
                         substitution, chapter 2 (eps_z = 0): 0.009533 mm"
                    .into(),
            },
        ],
        gated: true,
        sizes: [6.0, 3.0, 1.5],
        level: Level::Nightly,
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
        // a = 10, b = 20: (400 + 100) / 300 * 100 = 166.667 MPa.
        assert!((hoop_at_bore(100.0, 10.0, 20.0) - 500.0 / 3.0).abs() < 1e-9);
        // 1.3 / 200000 * (0.4 * 33.333 * 10 + 13333.33 / 10) = 0.0095333 mm.
        let u = radial_at_bore(100.0, 10.0, 20.0, 200_000.0, 0.3);
        assert!((u - 0.009_533_333).abs() < 1e-8, "{u}");
        // The plane-strain substitution of plane stress gives the same number.
        let (e2, nu2) = (200_000.0 / (1.0 - 0.09), 0.3 / 0.7);
        let (aa, bb) = (100.0 * 100.0 / 300.0, 100.0 * 100.0 * 400.0 / 300.0);
        let plane_stress = (1.0 - nu2) / e2 * aa * 10.0 + (1.0 + nu2) / e2 * bb / 10.0;
        assert!((plane_stress - u).abs() < 1e-12);
    }
}
