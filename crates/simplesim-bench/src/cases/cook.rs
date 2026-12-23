//! Cook's membrane, modelled as a thin solid.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};
use simplesim_mesh::Solid;

/// Cook's membrane: a tapered panel with corners (0, 0), (48, 44), (48, 60), (0, 44),
/// 1 thick, E = 1, nu = 1/3, clamped along the left edge x = 0 and loaded by a total
/// shear force of 1 (in +Y) spread uniformly over the right edge x = 48. Target: the
/// vertical movement of the **middle of the loaded edge**, (48, 52).
///
/// Case sheet
///
/// * Geometry: built in Rust as an extruded polygon (`Solid::prism`), corners above,
///   z from 0 to 1.
/// * The paper units are kept as they are (mm, N, MPa with E = 1 MPa, F = 1 N).
/// * Plane stress: the left edge is held in X and Y only, and the bottom face z = 0 is a
///   roller, so the slab can thicken or thin freely and stays in a state of generalised
///   plane stress (uniform through the thickness; the same device as NAFEMS LE1).
/// * Reference: 23.96 is the commonly quoted converged value of the movement of the
///   middle of the loaded edge, point (48, 52) (R. D. Cook, *Concepts and Applications of Finite Element Analysis*, the membrane
///   example; also quoted in many element papers). **From memory, to be checked against
///   the source; no second source was available when this sheet was written.** Several
///   papers quote 23.91 to 23.97 for the converged value, so the pass bands of the suite
///   (1 % fine) leave only a little room.
/// * Which point: the 23.96 value belongs to the middle of the loaded right edge, point
///   (48, 52), not to the top right corner. This was checked with an independent 2D
///   plane-stress check (a throw-away bilinear-quad script, not kept in the repository):
///   at 8, 16, 32 and 48 elements per side the midpoint moved 22.08, 23.43, 23.82, 23.90
///   (heading for about 23.96), while the corner moved 22.67, 24.27, 24.84, 24.98 and
///   keeps rising, to about 25.2 (SimpleSim gives 25.1 there). The corner is therefore
///   not the target point. The point is read at mid-thickness (z = 0.5).
pub fn cook() -> Case {
    Case {
        name: "cook-membrane".into(),
        description: "Cook's membrane: a tapered panel fixed on the left with a shear force \
                      on the right edge; movement of the middle of the loaded edge."
            .into(),
        geometry: Geometry::Built(Solid::prism(
            vec![[0.0, 0.0], [48.0, 44.0], [48.0, 60.0], [0.0, 44.0]],
            0.0,
            1.0,
        )),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: 1.0,
            poisson_ratio: 1.0 / 3.0,
            density: 7.85e-9,
            yield_strength: None,
        },
        fixtures: vec![
            FixtureSpec {
                name: "Clamped left edge (X and Y)".into(),
                faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
                kind: FixtureKind::Displacement {
                    x: Some(0.0),
                    y: Some(0.0),
                    z: None, system: None },
            },
            FixtureSpec {
                name: "Bottom face (plane stress)".into(),
                faces: vec![FacePick::plane([0.0, 0.0, -1.0], 0.0)],
                kind: FixtureKind::Roller,
            },
        ],
        loads: vec![LoadSpec {
            name: "Shear on the right edge".into(),
            faces: vec![FacePick::plane([1.0, 0.0, 0.0], 48.0)],
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(0.0, 1.0, 0.0), system: None },
                distribution: ForceDistribution::Total,
            },
        }],
        measures: vec![Measure {
            name: "right edge midpoint, vertical movement (UY)".into(),
            component: Component::Uy,
            location: Location::Point([48.0, 52.0, 0.5]),
            reference: 23.96,
            source: "R. D. Cook, Concepts and Applications of Finite Element Analysis, \
                     Cook's membrane (converged movement of the loaded edge midpoint 23.96; from memory, to be \
                     checked against the book and a second source)"
                .into(),
        }],
        gated: true,
        sizes: [8.0, 4.0, 2.0],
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
    fn the_case_is_well_formed() {
        let c = cook();
        assert!(c.check().is_ok());
        assert_eq!(c.measures[0].reference, 23.96);
    }
}
