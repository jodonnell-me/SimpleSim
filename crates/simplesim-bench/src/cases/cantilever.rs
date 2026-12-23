//! Cantilever beam with a tip load.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};
use simplesim_mesh::Solid;

/// Tip deflection of a square-section cantilever, bending plus shear:
/// `F L^3 / (3 E I) + F L / (kappa G A)`, with the shear coefficient of a square section
/// `kappa = 10 (1 + nu) / (12 + 11 nu)` (G. R. Cowper, "The shear coefficient in
/// Timoshenko's beam theory", J. Appl. Mech. 33(2), 1966, 335-340; Timoshenko & Goodier,
/// *Theory of Elasticity*, 3rd ed., for the bending term). Units: mm, N, MPa.
fn timoshenko_tip(e: f64, nu: f64, length: f64, width: f64, force: f64) -> f64 {
    let i = width.powi(4) / 12.0;
    let a = width * width;
    let g = e / (2.0 * (1.0 + nu));
    let kappa = 10.0 * (1.0 + nu) / (12.0 + 11.0 * nu);
    force * length.powi(3) / (3.0 * e * i) + force * length / (kappa * g * a)
}

/// Cantilever 200 x 20 x 20 mm (L / h = 10), steel, wall at x = 0, 1000 N down (-Z) on
/// the free end. Gated measure: the tip deflection against the Timoshenko value.
///
/// Case sheet: the tip error is 0.94 %, 0.79 %, 0.75 % on the coarse, medium and fine
/// meshes and then stays near 0.75 % however fine the mesh gets. That plateau is not mesh
/// error: Timoshenko's formula is a beam theory with a perfectly rigid root, while the
/// 3D model's clamped root face is also held against sideways (Poisson) movement and
/// warping, which makes the 3D beam about 0.7 % stiffer than the formula. The
/// Tet10 result has converged to the 3D answer, and that answer happens to lie inside
/// the 1 % displacement band, so the band is met with little room to spare. The error
/// still falls at every step (checked locally on six different size sets, 8 to 12 mm down to 2.5 to 4.5 mm).
pub fn cantilever() -> Case {
    let mut c = base();
    c.measures.truncate(1);
    c
}

/// The same cantilever, measuring the bending stress in the top fibre at mid-length
/// against the flexure formula. Gated at the stress bands. The Tet10 error of a stress
/// read at one surface point is only 0.02 to 0.3 %, and it moves by that much from mesh
/// to mesh with where Gmsh happens to place elements (it differs between machines), so a
/// strict "error must fall" would pass or fail by luck. Since the owner decision of
/// 2026-12-17 a rise of up to 0.75 percentage points is allowed once the error is inside
/// the 3 % stress band (see `gate.rs`), which makes this case meaningful to gate. The
/// pass bands themselves are untouched.
pub fn cantilever_stress() -> Case {
    let mut c = base();
    c.name = "cantilever-stress".into();
    c.description = "The same beam: bending stress in the top fibre at mid-length \
                     (stress bands)."
        .into();
    c.measures.remove(0);
    c
}

fn base() -> Case {
    let (e, nu, l, w, f) = (200_000.0, 0.3, 200.0, 20.0, 1000.0);
    Case {
        name: "cantilever".into(),
        description: "A square beam fixed at one end with a force pushing its free end down: \
                      tip deflection and bending stress."
            .into(),
        geometry: Geometry::Built(Solid::cuboid([0.0; 3], [l, w, w])),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: e,
            poisson_ratio: nu,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: vec![FixtureSpec {
            name: "Wall".into(),
            faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![LoadSpec {
            name: "Tip load".into(),
            faces: vec![FacePick::plane([1.0, 0.0, 0.0], l)],
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(0.0, 0.0, -f),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        }],
        measures: vec![
            Measure {
                name: "tip deflection (UZ)".into(),
                component: Component::Uz,
                location: Location::Point([l, w / 2.0, w / 2.0]),
                reference: -timoshenko_tip(e, nu, l, w, f),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., beam bending \
                         term, plus the shear term with the Cowper (1966) shear coefficient, \
                         J. Appl. Mech. 33(2), 335-340"
                    .into(),
            },
            Measure {
                name: "bending stress at L/2 (SX)".into(),
                component: Component::Sxx,
                location: Location::Point([l / 2.0, w / 2.0, w]),
                // sigma = M c / I = F (L / 2) (h / 2) / (h^4 / 12) = 75 MPa (tension, top).
                reference: f * (l / 2.0) * (w / 2.0) / (w.powi(4) / 12.0),
                source: "Gere & Goodno, Mechanics of Materials, 8th ed., flexure formula \
                         (eq. 5-13), sigma = M c / I = 75 MPa"
                    .into(),
            },
        ],
        gated: true,
        sizes: [10.0, 6.0, 4.0],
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
        // E = 200000, I = 20^4 / 12, so F L^3 / (3 E I) = 1000 * 8e6 / (3 * 200000 * 13333.3) = 1 mm,
        // plus shear F L / (kappa G A) with kappa = 13 / 15.3 and G = 76923.1: 0.0153 * ... = 0.00763 mm.
        let tip = timoshenko_tip(200_000.0, 0.3, 200.0, 20.0, 1000.0);
        assert!((tip - 1.0076).abs() < 1e-3, "{tip}");
        let c = cantilever();
        assert!((cantilever_stress().measures[0].reference - 75.0).abs() < 1e-12);
        assert!((c.measures[0].reference + tip).abs() < 1e-15);
    }
}
