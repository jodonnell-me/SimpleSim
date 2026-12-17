//! Thick spherical shell under internal pressure.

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
///
/// The radial movement is gated here; the hoop stress is the separate, recorded-only case
/// [`sphere_stress`].
pub fn sphere() -> Case {
    let mut c = base();
    c.measures.remove(0);
    c
}

/// The same shell, measuring the hoop stress at the inner surface. **Not gated**: the
/// Tet10 error of a stress read at one surface node is 0.04 to 4 % and scatters from
/// mesh to mesh (at +-10 % changes of the mesh size the medium mesh gave 1.7 to 3.9 %),
/// which is mesh noise from how Gmsh places elements and how nodal stresses are averaged,
/// so "the error must fall" cannot be asked of it. It is recorded on every run, and the
/// fine and default meshes are within 1 % of the reference.
pub fn sphere_stress() -> Case {
    let mut c = base();
    c.name = "sphere-stress".into();
    c.description = "The same hollow ball: hoop stress at the inner surface (recorded, not \
                     gated)."
        .into();
    c.measures.remove(1);
    c.gated = false;
    c.level = Level::Nightly;
    c
}

fn base() -> Case {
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
            kind: LoadKind::Pressure { value: p },
        }],
        measures: vec![
            Measure {
                name: "hoop stress at bore (SY)".into(),
                component: Component::Syy,
                location: Location::Point([a, 0.0, 0.0]),
                reference: hoop_at_bore(p, a, b),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 141 \
                         (spherical shell), sigma_t = p (b^3 + 2 a^3) / (2 (b^3 - a^3)) \
                         at r = a = 71.43 MPa"
                    .into(),
            },
            Measure {
                name: "bore growth (UX)".into(),
                component: Component::Ux,
                location: Location::Point([a, 0.0, 0.0]),
                reference: radial_at_bore(p, a, b, e, nu),
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 141, \
                         radial displacement of a spherical shell at r = a: 0.004000 mm"
                    .into(),
            },
        ],
        gated: true,
        sizes: [6.0, 3.0, 1.2],
        level: Level::Pr,
        extra_constraints: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_cases_split_the_measures() {
        assert_eq!(sphere().measures.len(), 1);
        assert_eq!(sphere_stress().measures.len(), 1);
        assert!(!sphere_stress().gated && sphere().gated);
    }

    #[test]
    fn reference_values_match_the_hand_calculation() {
        // (8000 + 2000) / (2 * 7000) * 100 = 71.4286 MPa.
        assert!((hoop_at_bore(100.0, 10.0, 20.0) - 500.0 / 7.0).abs() < 1e-9);
        // 100 * 1e4 / (200000 * 7000) * (0.4 + 1.3 * 4) = 0.004 mm.
        let u = radial_at_bore(100.0, 10.0, 20.0, 200_000.0, 0.3);
        assert!((u - 0.004).abs() < 1e-12, "{u}");
    }
}
