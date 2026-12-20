//! Acceptance tests for supports on CAD edges of a 3D part (issue #227): a fixed
//! support or a prescribed movement on `Target::PartEdges` holds exactly the mesh
//! nodes on those edges (Tet10 mid-edge nodes too), and matches the face supports where
//! theory says they give the same answer.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, RunControl, TET_EDGES};
use simplesim_core::*;
use simplesim_solver::{SolveError, SolveInput, SolvedFields, solve};
use std::collections::BTreeSet;

const PART: PartId = PartId(1);
/// Box faces 5 (z = 0) and 6 (z = H).
const Z1: FaceId = FaceId(6);

fn run(mesh: &FeMesh, fixtures: &[Fixture], loads: &[Load]) -> Result<SolvedFields, SolveError> {
    let mat = steel();
    solve(
        &SolveInput {
            material_orientation: None,
            mesh,
            material: &mat,
            fixtures,
            loads,
            face_groups: &[],
            dimension: Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        },
        &RunControl::new(),
    )
}

fn pressure(name: &str, face: FaceId, value: f64) -> Load {
    Load {
        id: LoadId(50),
        name: name.into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: vec![face],
        },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(value),
        },
    }
}

fn roller(name: &str, face: FaceId) -> Fixture {
    Fixture {
        kind: FixtureKind::Roller,
        ..fixture(name, PART, &[face])
    }
}

fn hold(x: bool, y: bool, z: bool) -> FixtureKind {
    let v = |b: bool| b.then_some(0.0);
    FixtureKind::Displacement {
        x: v(x),
        y: v(y),
        z: v(z),
        system: None,
    }
}

/// Every node on the line where `axis_a = 0` and `axis_b = 0` (corner and mid nodes).
fn nodes_on_line(mesh: &FeMesh, fixed: [(usize, f64); 2]) -> BTreeSet<usize> {
    (0..mesh.nodes.len())
        .filter(|&i| {
            fixed
                .iter()
                .all(|(k, v)| (mesh.nodes[i][*k] - v).abs() < 1e-9)
        })
        .collect()
}

/// A 100 x 10 x 10 mm steel bar pulled along X by 100 MPa on x = 100.
///
/// Hand result (uniaxial stress, e.g. Timoshenko & Goodier, *Theory of Elasticity*, 3rd
/// ed., sec. 1 and 5; to be checked): u_x = sigma x / E, u_y = -nu sigma y / E,
/// u_z = -nu sigma z / E, so the end x = 100 moves 100 x 100 / 200 000 = 0.05 mm and the
/// side y = 10 moves -0.3 x 100 x 10 / 200 000 = -0.0015 mm. The field is linear, so Tet4
/// and Tet10 reproduce it exactly (patch test).
///
/// Held two ways that the exact field satisfies, so both must give it:
/// * faces: rollers on x = 0, y = 0 and z = 0 (symmetry planes);
/// * edges: a roller on x = 0, the edge x = 0, y = 0 (along Z) held in Y and the edge
///   x = 0, z = 0 (along Y) held in Z. On those lines the exact u_y and u_z are zero.
#[test]
fn a_bar_held_by_edges_matches_the_hand_result_and_the_face_supports() {
    let sigma = 100.0;
    let (e, nu, l, w) = (200_000.0, 0.3, 100.0, 10.0);
    for quadratic in [false, true] {
        let mesh = box_mesh([l, w, w], [10, 2, 2], quadratic, 0.2);
        let loads = [pressure("Pull", X1, -sigma)];
        let by_faces = [
            roller("x = 0", X0),
            roller("y = 0", Y0),
            roller("z = 0", Z0),
        ];
        let by_edges = [
            roller("x = 0", X0),
            edge_fixture("Line along Z", PART, &[9], hold(false, true, false)),
            edge_fixture("Line along Y", PART, &[5], hold(false, false, true)),
        ];
        let a = run(&mesh, &by_faces, &loads).unwrap();
        let b = run(&mesh, &by_edges, &loads).unwrap();
        for (i, p) in mesh.nodes.iter().enumerate() {
            let exact = [
                sigma * p[0] / e,
                -nu * sigma * p[1] / e,
                -nu * sigma * p[2] / e,
            ];
            for k in 0..3 {
                assert!(
                    (b.displacement[i][k] - exact[k]).abs() < 1e-9,
                    "edges, Tet10 {quadratic}, node {i} dir {k}: {} vs {}",
                    b.displacement[i][k],
                    exact[k]
                );
                assert!((a.displacement[i][k] - b.displacement[i][k]).abs() < 1e-9);
            }
        }
        let tip = nearest(&mesh, [l, w, w]);
        assert!((b.displacement[tip][0] - 0.05).abs() < 1e-9);
        assert!((b.displacement[tip][1] + 0.0015).abs() < 1e-9);
        // The edge supports carry (almost) nothing: the roller takes the whole pull.
        let pull = sigma * w * w;
        assert!((b.support_reactions[0][0] + pull).abs() < 1e-6 * pull);
        for r in &b.support_reactions[1..] {
            assert!(r.iter().all(|v| v.abs() < 1e-6 * pull), "{r:?}");
        }
        assert!(b.checks.balance_ok(), "{:?}", b.checks);
        moments_balance(&b.checks);
    }
}

/// A 100 x 20 x 10 plate fixed along its two bottom long edges (y = 0 and y = 20 at
/// z = 0) and pressed on top. The fixture holds exactly the nodes on those two lines:
/// they do not move at all, while the rest of the bottom face (z = 0) does.
#[test]
fn a_fixed_edge_holds_only_the_nodes_on_that_edge() {
    for quadratic in [false, true] {
        let mesh = box_mesh([100.0, 20.0, 10.0], [10, 4, 2], quadratic, 0.0);
        let r = run(
            &mesh,
            &[edge_fixture("Two lines", PART, &[1, 2], FixtureKind::Fixed)],
            &[pressure("Top", Z1, 1.0)],
        )
        .unwrap();
        let mut held = nodes_on_line(&mesh, [(1, 0.0), (2, 0.0)]);
        held.extend(nodes_on_line(&mesh, [(1, 20.0), (2, 0.0)]));
        // Tet4: 11 corners per line; Tet10: 11 corners and 10 mid nodes per line.
        assert_eq!(held.len(), if quadratic { 42 } else { 22 });
        if quadratic {
            // The mid nodes of the line segments are among them.
            let on = |n: usize| mesh.nodes[n][1].abs() < 1e-9 && mesh.nodes[n][2].abs() < 1e-9;
            let mut mid_on_line = BTreeSet::new();
            for (t, m) in mesh.tets.iter().zip(&mesh.mid) {
                for (k, [a, b]) in TET_EDGES.iter().enumerate() {
                    if on(t[*a]) && on(t[*b]) {
                        mid_on_line.insert(m[k]);
                    }
                }
            }
            assert_eq!(mid_on_line.len(), 10);
            assert!(mid_on_line.is_subset(&held));
        }
        for &n in &held {
            assert_eq!(r.displacement[n], [0.0; 3], "node {n} on a held line moved");
        }
        let bottom_free_moves = (0..mesh.nodes.len())
            .filter(|n| !held.contains(n) && mesh.nodes[*n][2].abs() < 1e-9)
            .any(|n| r.displacement[n].iter().any(|v| v.abs() > 1e-9));
        assert!(bottom_free_moves, "the rest of the bottom face must move");
        // The two lines carry the whole push: 1 MPa on 100 x 20 mm = 2000 N down.
        assert!((r.support_reactions[0][2] - 2000.0).abs() < 1e-6 * 2000.0);
        assert!(r.checks.balance_ok());
        moments_balance(&r.checks);
    }
}

/// A prescribed movement on an edge moves exactly those nodes by the set amount.
#[test]
fn a_set_movement_on_an_edge_moves_its_nodes_by_that_amount() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [10, 2, 2], true, 0.0);
    let r = run(
        &mesh,
        &[
            fixture("x = 0", PART, &[X0]),
            edge_fixture(
                "Lift",
                PART,
                &[10],
                FixtureKind::Displacement {
                    x: None,
                    y: None,
                    z: Some(0.25),
                    system: None,
                },
            ),
        ],
        &[pressure("Top", Z1, 1.0)],
    )
    .unwrap();
    let line = nodes_on_line(&mesh, [(0, 100.0), (1, 0.0)]);
    assert_eq!(
        line.len(),
        5,
        "3 corners and 2 mid nodes on the edge x = L, y = 0"
    );
    for n in line {
        assert!((r.displacement[n][2] - 0.25).abs() < 1e-12);
    }
}

#[test]
fn kinds_that_need_faces_and_edges_with_no_mesh_are_refused_in_plain_words() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [4, 1, 1], false, 0.0);
    let loads = [pressure("Top", Z1, 1.0)];
    let err = run(
        &mesh,
        &[edge_fixture("Slide", PART, &[1], FixtureKind::Roller)],
        &loads,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("'Slide' is on edges, but a roller"), "{err}");
    let err = run(
        &mesh,
        &[edge_fixture("Ghost", PART, &[99], FixtureKind::Fixed)],
        &loads,
    )
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("'Ghost' is on edge 99, which is not an edge of the meshed part"),
        "{err}"
    );
    // One usable edge and one without mesh segments: refused, never held on the usable
    // edge alone (a used edge is never dropped silently).
    let err = run(
        &mesh,
        &[edge_fixture("Half", PART, &[1, 77], FixtureKind::Fixed)],
        &loads,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("'Half' is on edge 77"), "{err}");
}
