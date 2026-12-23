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
/// Poisson's ratio is 0.3. The bar is held by rollers on its faces at x = 0, y = 0 and
/// z = 0 (each face slides in its own plane), so it contracts sideways freely and both
/// answers are exact.
pub fn bar() -> Case {
    Case {
        name: "bar".into(),
        description: "A straight bar pulled along its length: stress is force over area and \
                      the stretch is force times length over stiffness."
            .into(),
        geometry: Geometry::Built(Solid::cuboid([0.0; 3], [100.0, 10.0, 10.0])),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: 200_000.0,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            yield_strength: Some(250.0),
        },
        fixtures: [
            ("X wall", [-1.0, 0.0, 0.0]),
            ("Y wall", [0.0, -1.0, 0.0]),
            ("Z wall", [0.0, 0.0, -1.0]),
        ]
        .into_iter()
        .map(|(name, normal)| FixtureSpec {
            name: name.into(),
            faces: vec![FacePick::plane(normal, 0.0)],
            kind: FixtureKind::Roller,
        })
        .collect(),
        loads: vec![LoadSpec {
            name: "Pull".into(),
            faces: vec![FacePick::plane([1.0, 0.0, 0.0], 100.0)],
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(10_000.0, 0.0, 0.0),
                    system: None,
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
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}
