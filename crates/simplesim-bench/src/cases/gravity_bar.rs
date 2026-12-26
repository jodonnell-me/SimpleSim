//! Bar hanging under its own weight.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FixtureKind, LoadKind, STANDARD_GRAVITY};
use simplesim_mesh::Solid;

/// Bar 10 x 10 x 100 mm (long side along Z), steel, hanging from its top face under its
/// own weight (gravity straight down, the default 9806.65 mm/s²).
///
/// Gere & Goodno, *Mechanics of Materials*, 8th ed., sec. 2.3 (bar hanging under its own
/// weight; also Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., sec. 16): the axial
/// stress at height z above the free end is sigma = rho g z (with z measured up from the free end; the same as rho g (L - z) when z is measured down from the top), and the free end moves down by delta = rho g L^2 / (2 E).
///
/// With rho = 7.85e-9 t/mm³, g = 9806.65 mm/s², L = 100 mm and E = 200 000 MPa:
/// delta = 7.85e-9 * 9806.65 * 10 000 / 400 000 = 1.9246e-6 mm and
/// sigma(z = 50 above the free end) = 7.85e-9 * 9806.65 * 50 = 3.8491e-3 MPa.
///
/// (The 0.05 % the solver differs from this at every mesh size is the real Poisson-ratio
/// effect at the roller-held top, which the one-dimensional formula leaves out.)
///
/// The top face is held by a roller against vertical motion and the two side faces at
/// x = 0 and y = 0 by rollers, so the sides move freely and the stress stays uniaxial
/// (the textbook assumption); gravity alone loads the bar.
pub fn gravity_bar() -> Case {
    const RHO: f64 = 7.85e-9;
    const E: f64 = 200_000.0;
    const L: f64 = 100.0;
    let g = -STANDARD_GRAVITY.z;
    let stress_at = |z: f64| RHO * g * z;
    let stress_source = "Gere & Goodno, Mechanics of Materials, 8th ed., sec. 2.3 (bar hanging \
                         under its own weight): sigma = rho g z with z up from the free end, with rho = 7.85e-9 t/mm3 and g = 9806.65 mm/s2";
    Case {
        name: "gravity-bar".into(),
        description: "A steel bar hanging from its top under its own weight: the stress grows \
                      steadily towards the top and the free end sinks by density times \
                      gravity times length squared over two times stiffness."
            .into(),
        geometry: Geometry::Built(Solid::cuboid([0.0; 3], [10.0, 10.0, L])),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: E,
            poisson_ratio: 0.3,
            density: RHO,
            yield_strength: Some(250.0),
        },
        fixtures: [
            ("X wall", [-1.0, 0.0, 0.0], 0.0),
            ("Y wall", [0.0, -1.0, 0.0], 0.0),
            ("Top", [0.0, 0.0, 1.0], L),
        ]
        .into_iter()
        .map(|(name, normal, offset)| FixtureSpec {
            name: name.into(),
            faces: vec![FacePick::plane(normal, offset)],
            kind: FixtureKind::Roller,
        })
        .collect(),
        loads: vec![LoadSpec {
            name: "Own weight".into(),
            faces: vec![],
            kind: LoadKind::standard_gravity(),
        }],
        measures: vec![
            Measure {
                name: "free end sinks (UZ)".into(),
                component: Component::Uz,
                location: Location::Point([5.0, 5.0, 0.0]),
                reference: -RHO * g * L * L / (2.0 * E),
                source: "Gere & Goodno, Mechanics of Materials, 8th ed., sec. 2.3 (bar hanging \
                         under its own weight): delta = rho g L^2 / (2 E) = 1.9246e-6 mm \
                         (downward)"
                    .into(),
            },
            Measure {
                name: "stress at middle (SZ)".into(),
                component: Component::Szz,
                location: Location::Point([5.0, 5.0, 50.0]),
                reference: stress_at(50.0),
                source: stress_source.into(),
            },
            Measure {
                name: "stress near the top (SZ)".into(),
                component: Component::Szz,
                location: Location::Point([5.0, 5.0, 90.0]),
                reference: stress_at(90.0),
                source: stress_source.into(),
            },
        ],
        gated: true,
        sizes: [10.0, 5.0, 2.5],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}
