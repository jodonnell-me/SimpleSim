//! NAFEMS LE10, the thick plate under pressure.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure, PartEdgeFixtureSpec, PartEdgePick,
};
use simplesim_core::run::FeMesh;
use simplesim_core::{FaceKind, FixtureKind, LoadKind};

/// Half-axes of the outer ellipse (mm): 3250 along X, 2750 along Y.
const OUTER_A: f64 = 3250.0;
const OUTER_B: f64 = 2750.0;

/// The nodes of the line EE' found by their position, each with direction 2 (Z): where
/// the outer curved face meets the mid-plane z = 0.
///
/// The case holds EE' with a support on that CAD edge ([`nafems_le10`]), through the
/// normal app path. Before the app could hold edges (format version 5) the case added
/// exactly these constraints itself (as `extra_constraints`); the tests use this function
/// to check that the edge support holds the same nodes, and nothing else.
///
/// The outer face has no CAD edge at z = 0, so the case uses the same part with every
/// face split there (`nafems_le10_split.step`, made from `nafems_le10.step` by
/// `simplesim_mesh::testing::split_step_at_z`; the shape is unchanged). Gmsh then puts
/// mesh nodes exactly on that edge. A node is on the line when it is on the mid-plane and
/// on the outer ellipse (both to a few thousandths of a millimetre; the mesh is built
/// from the exact curves, so the real nodes are within a millionth of a millimetre).
pub fn line_support(mesh: &FeMesh) -> Vec<(usize, usize)> {
    const TOLERANCE_MM: f64 = 5e-3;
    mesh.nodes
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            // Distance from the ellipse, to first order: (q - 1) / |grad q| with
            // q = (x / a)^2 + (y / b)^2.
            let q = (p[0] / OUTER_A).powi(2) + (p[1] / OUTER_B).powi(2);
            let grad = 2.0
                * ((p[0] / (OUTER_A * OUTER_A)).powi(2) + (p[1] / (OUTER_B * OUTER_B)).powi(2))
                    .sqrt();
            p[2].abs() <= TOLERANCE_MM && (q - 1.0).abs() / grad <= TOLERANCE_MM
        })
        .map(|(i, _)| (i, 2))
        .collect()
}

/// NAFEMS LE10: the LE1 outline as a solid plate 600 mm thick (z from -300 to +300 mm),
/// steel (E = 210 000 MPa, nu = 0.3), pushed down by 1 MPa on the top face. Target:
/// sigma_yy at D = (2000, 0, 300), on the top face, = -5.38 MPa.
///
/// Case sheet
///
/// * Geometry: `verification/models/nafems_le10_split.step`: the unchanged
///   `nafems_le10.step` with its faces split at the mid-plane z = 0 (the total face area is
///   identical; only extra CAD edges are added, so the line EE' can be supported).
/// * Supports, as in NAFEMS: the face x = 0 has no movement in X; the face y = 0 has no
///   movement in Y; the outer curved face has no movement in X or Y; and the line EE'
///   where the outer face meets the mid-plane has no movement in Z. The line is held by
///   a support on that CAD edge ("Set movement" Z = 0 on the outer curved edge at
///   z = 0), so every mesh node on EE' (Tet10 mid-edge nodes too) is held in Z, exactly
///   the nodes [`line_support`] finds.
/// * Load: `Pressure { value: 1 }` on the top face z = +300 (positive pushes into the
///   face, so the plate is pressed down).
/// * Reference: -5.38 MPa is the NAFEMS target for sigma_yy at D, quoted in the Abaqus
///   Benchmarks Manual (LE10 thick plate, section 4.2.10), the COMSOL Application
///   Library ("Thick Plate") and Altair OptiStruct verification OS-V 0060. The original
///   is *The Standard NAFEMS Benchmarks*, TNSB Rev. 3, NAFEMS, 1990 (referenced, not
///   copied). Section numbers come from secondary listings; the manuals were not
///   available when this sheet was written.
/// * Known published solid results for comparison (secondary listings): Abaqus C3D20
///   fine mesh -5.64 MPa, COMSOL -5.57 MPa. Those are larger in magnitude than the
///   target and than our fine Tet10 result (about -5.35); the reason is not established
///   (D is about 1.25 m from the line support, so its singularity is not an obvious
///   explanation). This case is gated at the same bands as every
///   other (docs/BENCHMARKS.md); a failure is reported, never tuned away.
pub fn nafems_le10() -> Case {
    Case {
        name: "nafems-le10".into(),
        description: "NAFEMS LE10: a thick elliptic plate pressed down by 1 MPa on its top \
                      face; stress in Y at the point D on the top face."
            .into(),
        geometry: Geometry::StepFile("nafems_le10_split.step".into()),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: 210_000.0,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            yield_strength: None,
        },
        fixtures: vec![
            FixtureSpec {
                name: "No X movement on x = 0".into(),
                faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
                kind: FixtureKind::Roller,
            },
            FixtureSpec {
                name: "No Y movement on y = 0".into(),
                faces: vec![FacePick::plane([0.0, -1.0, 0.0], 0.0)],
                kind: FixtureKind::Roller,
            },
            FixtureSpec {
                name: "No X or Y movement on the outer face".into(),
                faces: vec![outer_half(150.0), outer_half(-150.0)],
                kind: FixtureKind::Displacement {
                    x: Some(0.0),
                    y: Some(0.0),
                    z: None,
                    system: None,
                },
            },
        ],
        loads: vec![LoadSpec {
            name: "Pressure on the top".into(),
            faces: vec![FacePick::plane([0.0, 0.0, 1.0], 300.0)],
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        }],
        measures: vec![Measure {
            name: "stress in Y at D (SY)".into(),
            component: Component::Syy,
            location: Location::Point([2000.0, 0.0, 300.0]),
            reference: -5.38,
            source: "NAFEMS LE10 (The Standard NAFEMS Benchmarks, TNSB Rev. 3, 1990), target \
                     -5.38 MPa as quoted in the Abaqus Benchmarks Manual (LE10, section \
                     4.2.10), the COMSOL Application Library 'Thick Plate' and Altair \
                     OptiStruct verification OS-V 0060 (section numbers from secondary \
                     listings)"
                .into(),
        }],
        gated: true,
        // Sizes in mm; the plate is 600 mm thick.
        sizes: [450.0, 130.0, 75.0],
        level: Level::Nightly,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: vec![PartEdgeFixtureSpec {
            name: "No Z movement on the line EE'".into(),
            edges: vec![line_ee()],
            kind: FixtureKind::Displacement {
                x: None,
                y: None,
                z: Some(0.0),
                system: None,
            },
        }],
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// The line EE': of the curved CAD edges on the mid-plane z = 0 (the inner and the outer
/// ellipse), the one farthest from the centre.
pub fn line_ee() -> PartEdgePick {
    PartEdgePick::CurvedOnPlane {
        normal: [0.0, 0.0, 1.0],
        offset: 0.0,
        centre: [0.0, 0.0, 0.0],
        farthest: true,
    }
}

/// One half (above or below the mid-plane) of the outer curved face, by its centre of
/// area; `z` is the mid-height of that half.
fn outer_half(z: f64) -> FacePick {
    FacePick::any().with_kind(FaceKind::Other).with_centre([
        2011.9256351124277,
        1799.4141924303176,
        z,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_support_picks_only_nodes_on_the_outer_edge_at_mid_plane() {
        let on = |t: f64, z: f64| [OUTER_A * t.cos(), OUTER_B * t.sin(), z];
        let mesh = FeMesh {
            nodes: vec![
                on(0.0, 0.0),        // 0: on the line (corner E)
                on(0.7, 0.0),        // 1: on the line
                on(0.7, 1e-9),       // 2: on the line (round-off)
                on(0.7, 150.0),      // 3: outer face but off the mid-plane
                [2000.0, 0.0, 0.0],  // 4: mid-plane, inner edge
                [3200.0, 0.0, 0.0],  // 5: mid-plane, 50 mm inside the outer edge
                [OUTER_A, 0.0, 0.2], // 6: 0.2 mm above the mid-plane
            ],
            ..FeMesh::default()
        };
        let got = line_support(&mesh);
        assert_eq!(got, vec![(0, 2), (1, 2), (2, 2)]);
    }

    #[test]
    fn the_case_sheet_numbers_are_the_published_ones() {
        let c = nafems_le10();
        assert_eq!(c.measures[0].reference, -5.38);
        // The line support is an app support on the CAD edge, not a bench-only hook.
        assert!(c.extra_constraints.is_none());
        assert_eq!(c.part_edge_fixtures.len(), 1);
        assert_eq!(
            c.part_edge_fixtures[0].kind,
            FixtureKind::Displacement {
                x: None,
                y: None,
                z: Some(0.0),
                system: None
            }
        );
        let l = crate::cases::nafems_le1();
        assert_eq!(l.measures[0].reference, 92.7);
        assert!(l.extra_constraints.is_none());
    }
}
