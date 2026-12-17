//! Axial bar in tension.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};
use simplesim_mesh::Solid;

/// Bar 100 x 10 x 10 mm held at x = 0 and pulled by 10 000 N on the end face.
///
/// Hooke's law (Gere & Goodno, *Mechanics of Materials*, 8th ed., eq. 2-3 and
/// section 2.2): sigma = F / A = 10 000 / 100 = 100 MPa and delta = F L / (E A) =
/// 10 000 * 100 / (200 000 * 100) = 0.05 mm.
///
/// Poisson's ratio is 0 so that the fully fixed end cannot hold back the sideways
/// contraction: only then are both answers exact for a bar with a fixed end. (A bar with
/// nu = 0.3 needs a roller support; that variant comes with the roller fixture.)
pub fn bar() -> Case {
    Case {
        name: "bar".into(),
        description: "A straight bar pulled along its length: stress is force over area and \
                      the stretch is force times length over stiffness."
            .into(),
        geometry: Geometry::Built(Solid::cuboid([0.0; 3], [100.0, 10.0, 10.0])),
        material: MaterialSpec {
            youngs_modulus: 200_000.0,
            poisson_ratio: 0.0,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: vec![FixtureSpec {
            name: "Wall".into(),
            faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![LoadSpec {
            name: "Pull".into(),
            faces: vec![FacePick::plane([1.0, 0.0, 0.0], 100.0)],
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(10_000.0, 0.0, 0.0),
                },
                distribution: ForceDistribution::Total,
            },
        }],
        measures: vec![
            Measure {
                name: "end stretch (UX)".into(),
                component: Component::Ux,
                location: Location::Point([100.0, 5.0, 5.0]),
                reference: 0.05,
                source: "Gere & Goodno, Mechanics of Materials, 8th ed., section 2.2, \
                         delta = F L / (E A) = 0.05 mm"
                    .into(),
            },
            Measure {
                name: "stress at middle (SX)".into(),
                component: Component::Sxx,
                location: Location::Point([50.0, 5.0, 5.0]),
                reference: 100.0,
                source: "Gere & Goodno, Mechanics of Materials, 8th ed., section 1.2, \
                         sigma = F / A = 100 MPa"
                    .into(),
            },
        ],
        gated: true,
        sizes: [10.0, 5.0, 2.5],
        level: Level::Pr,
        extra_constraints: None,
    }
}
