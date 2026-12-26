//! Bars on an elastic support (issue #152): 3D, plane stress and axisymmetric.
//!
//! Reference (statics and Hooke's law): the springs of the elastic support carry the
//! whole pull F, spread evenly over the end area A, so the end moves F / (k A) (k the
//! stiffness per area, N/mm³); the bar itself stretches by F L / (E A) (Gere & Goodno,
//! *Mechanics of Materials*, 8th ed., section 2.2). The two are springs in series, so
//! the far end moves F / (k A) + F L / (E A). The exact fields are linear, which the
//! elements reproduce, so the errors are round-off (the bench counts them as exact).
//!
//! Because the answer is exact on any mesh, the mesh sizes are coarse (the fine size is
//! half the bar's thickness or less): finer meshes would only spend the pull-request
//! time budget without testing anything more. The sizes were coarsened in #155 for that
//! budget; no reference value or tolerance changed.

use crate::case::{
    Case, Component, EdgeFixtureSpec, EdgeLoadSpec, EdgePick, FacePick, FixtureSpec, Geometry,
    Level, LoadSpec, Location, MaterialSpec, Measure, SectionFrom, SectionSpec, TwoD,
};
use simplesim_core::{Dimension, FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};
use simplesim_mesh::Solid;
use std::f64::consts::PI;

const E: f64 = 200_000.0;

fn steel() -> MaterialSpec {
    MaterialSpec {
        orthotropic: None,
        youngs_modulus: E,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
    }
}

/// End movement of a bar of length `l` and end area `a` on springs `k`, pulled by `f`:
/// F / (k A) + F L / (E A) (mm).
fn end_movement(f: f64, k: f64, a: f64, l: f64, e: f64) -> f64 {
    f / (k * a) + f * l / (e * a)
}

fn pull(f: [f64; 3]) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(f[0], f[1], f[2]),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

fn springs(k: f64) -> FixtureKind {
    FixtureKind::Elastic {
        stiffness_per_area: k,
    }
}

const SOURCE: &str = "Statics and Hooke's law (Gere & Goodno, Mechanics of Materials, 8th \
                      ed., section 2.2): springs and bar in series, F/(k A) + F L/(E A)";

/// Bar 100 x 10 x 10 mm (A = 100 mm²) on an elastic support of 2000 N/mm³ over its end
/// x = 0, rollers on y = 0 and z = 0 (stop the sideways motions only), pulled by
/// 10 000 N on x = 100: the end x = 100 moves 0.05 + 0.05 = 0.1 mm.
pub fn elastic_bar() -> Case {
    let (f, k, a, l) = (10_000.0, 2000.0, 100.0, 100.0);
    let roller = |name: &str, normal: [f64; 3]| FixtureSpec {
        name: name.into(),
        faces: vec![FacePick::plane(normal, 0.0)],
        kind: FixtureKind::Roller,
    };
    Case {
        name: "elastic-bar".into(),
        description: "A straight bar standing on springs at one end and pulled at the other: \
                      the springs give way, then the bar stretches."
            .into(),
        geometry: Geometry::Built(Solid::cuboid([0.0; 3], [l, 10.0, 10.0])),
        material: steel(),
        fixtures: vec![
            FixtureSpec {
                name: "Springs".into(),
                faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
                kind: springs(k),
            },
            roller("Y wall", [0.0, -1.0, 0.0]),
            roller("Z wall", [0.0, 0.0, -1.0]),
        ],
        loads: vec![LoadSpec {
            name: "Pull".into(),
            faces: vec![FacePick::plane([1.0, 0.0, 0.0], l)],
            kind: pull([f, 0.0, 0.0]),
        }],
        measures: vec![Measure {
            name: "end movement (UX)".into(),
            component: Component::Ux,
            location: Location::Point([l, 5.0, 5.0]),
            reference: end_movement(f, k, a, l, E),
            source: format!("{SOURCE} = 0.1 mm"),
        }],
        gated: true,
        sizes: [20.0, 10.0, 5.0],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// The 2D version in plane stress: the flat face z = 2 of a 100 x 10 x 2 mm plate
/// (thickness 2 mm, end area A = 20 mm²), springs of 400 N/mm³ on the edge x = 0, a
/// roller on y = 0, 1000 N pull on x = 100: 0.125 + 0.025 = 0.15 mm.
pub fn elastic_bar_2d() -> Case {
    let (f, k, t, h, l) = (1000.0, 400.0, 2.0, 10.0, 100.0);
    let edge = |name: &str, normal: [f64; 3], offset: f64, kind: FixtureKind| EdgeFixtureSpec {
        name: name.into(),
        edges: vec![EdgePick::OnPlane { normal, offset }],
        kind,
    };
    Case {
        name: "elastic-bar-2d".into(),
        description: "A flat strip (plane stress) standing on springs at one end and pulled \
                      at the other."
            .into(),
        geometry: Geometry::Built(Solid::cuboid([0.0; 3], [l, h, t])),
        material: steel(),
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: vec![Measure {
            name: "end movement (UX)".into(),
            component: Component::Ux,
            location: Location::Point([l, h / 2.0, t]),
            reference: end_movement(f, k, t * h, l, E),
            source: format!("{SOURCE}, A = thickness x height = 20 mm^2: 0.15 mm"),
        }],
        gated: true,
        sizes: [10.0, 5.0, 2.5],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: Some(TwoD {
            dimension: Dimension::PlaneStress { thickness: t },
            section: SectionSpec {
                from: SectionFrom::FlatFace(FacePick::plane([0.0, 0.0, 1.0], t)),
                axes: Some(([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])),
                axis: None,
            },
            fixtures: vec![
                edge("Springs", [1.0, 0.0, 0.0], 0.0, springs(k)),
                edge("Floor", [0.0, 1.0, 0.0], 0.0, FixtureKind::Roller),
            ],
            loads: vec![EdgeLoadSpec {
                name: "Pull".into(),
                edges: vec![EdgePick::OnPlane {
                    normal: [1.0, 0.0, 0.0],
                    offset: l,
                }],
                kind: pull([f, 0.0, 0.0]),
            }],
        }),
    }
}

/// The axisymmetric version: a round bar of radius 5 mm and length 100 mm along Z (end
/// area A = 25π mm²) standing on springs of 400 N/mm³ over its bottom end, pulled by
/// 10 000 N (total) along the axis at the top: 0.31831 + 0.063662 = 0.38197 mm.
pub fn elastic_rod_axisym() -> Case {
    let (f, k, r, l) = (10_000.0, 400.0, 5.0, 100.0);
    let end = |normal_offset: f64| {
        vec![EdgePick::OnPlane {
            normal: [0.0, 0.0, 1.0],
            offset: normal_offset,
        }]
    };
    Case {
        name: "elastic-rod-axisym".into(),
        description: "A round rod (axisymmetric) standing on springs at its foot and pulled \
                      up at the top."
            .into(),
        geometry: Geometry::Built(Solid::cylinder([0.0; 3], [0.0, 0.0, l], r)),
        material: steel(),
        fixtures: Vec::new(),
        loads: Vec::new(),
        measures: vec![Measure {
            name: "top movement (UZ)".into(),
            component: Component::Uz,
            location: Location::Point([r / 2.0, 0.0, l]),
            reference: end_movement(f, k, PI * r * r, l, E),
            source: format!("{SOURCE}, A = pi R^2 = 78.54 mm^2: 0.38197 mm"),
        }],
        gated: true,
        sizes: [5.0, 2.5, 1.25],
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
            fixtures: vec![EdgeFixtureSpec {
                name: "Springs".into(),
                edges: end(0.0),
                kind: springs(k),
            }],
            loads: vec![EdgeLoadSpec {
                name: "Pull".into(),
                edges: end(l),
                kind: pull([0.0, 0.0, f]),
            }],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_values_match_the_hand_calculation() {
        // 10000 / (2000 * 100) = 0.05; 10000 * 100 / (200000 * 100) = 0.05.
        assert!((end_movement(1e4, 2000.0, 100.0, 100.0, E) - 0.1).abs() < 1e-15);
        // 1000 / (400 * 20) = 0.125; 1000 * 100 / (200000 * 20) = 0.025.
        assert!((end_movement(1e3, 400.0, 20.0, 100.0, E) - 0.15).abs() < 1e-15);
        // A = 78.5398; 10000 / (400 A) = 0.318310; 1e6 / (2e5 A) = 0.0636620.
        let u = end_movement(1e4, 400.0, PI * 25.0, 100.0, E);
        assert!((u - 0.381_972).abs() < 1e-6, "{u}");
    }
}
