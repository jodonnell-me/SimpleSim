//! Acceptance tests of nodal strain and per-fixture reactions in 3D (issue #155).
//! Reference values are worked out in the comments from Hooke's law and statics;
//! patch-test cases are exact for the elements, so they are held to round-off.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, Point, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveInput, SolvedFields, solve, solve_with_extra_constraints};

const PART: PartId = PartId(1);
const E: f64 = 200_000.0;
const NU: f64 = 0.3;

fn input<'a>(
    mesh: &'a FeMesh,
    mat: &'a Material,
    fx: &'a [Fixture],
    loads: &'a [Load],
) -> SolveInput<'a> {
    SolveInput {
        material_orientation: None,
        mesh,
        material: mat,
        fixtures: fx,
        loads,
        face_groups: &[],
        dimension: Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    }
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Bar 100 x 10 x 10 on rollers at x = 0, y = 0, z = 0, pulled by σ = 100 MPa. Hooke's
/// law for uniaxial stress (Gere & Goodno, *Mechanics of Materials*, 8th ed., sections
/// 1.6 and 2.2 — to be checked): εxx = σ/E = 5e-4, εyy = εzz = −ν σ/E = −1.5e-4, no
/// shear. The field is linear (patch test, Zienkiewicz & Taylor, 7th ed., ch. 10), so
/// every node matches to round-off (1e-9 of σ/E), Tet4 and Tet10, on a distorted mesh.
/// Equivalent strain (simplesim_core::strain): 2 (1 + ν)/3 · σ/E = 4.3333e-4.
#[test]
fn uniaxial_bar_strain() {
    let eps = 100.0 / E;
    for quadratic in [false, true] {
        let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], quadratic, 0.3);
        let mat = steel();
        let fixtures = [support("Walls", PART, &[X0, Y0, Z0], FixtureKind::Roller)];
        let loads = [force("Pull", PART, &[X1], [10_000.0, 0.0, 0.0])];
        let r = solve(&input(&mesh, &mat, &fixtures, &loads), &RunControl::new()).unwrap();
        let want = [eps, -NU * eps, -NU * eps, 0.0, 0.0, 0.0];
        let mut worst = 0.0_f64;
        for e in &r.strain {
            for k in 0..6 {
                worst = worst.max((e[k] - want[k]).abs() / eps);
            }
            let eq = simplesim_core::strain::equivalent_strain(e);
            worst = worst.max((eq - 2.0 * (1.0 + NU) / 3.0 * eps).abs() / eps);
        }
        println!("uniaxial strain {}: worst {worst:e}", mesh.element_name());
        assert_eq!(r.strain.len(), mesh.nodes.len());
        assert!(worst < 1e-9, "{worst:e}");
    }
}

/// Pure shear patch: a 10 mm cube with shear tractions τ = 50 MPa on its four side
/// faces (forces τ A = 5000 N along the faces, in balance), held only against rigid
/// motion (origin fixed; (10, 0, 0) held in y and z; (0, 10, 0) held in z). The exact
/// field is the simple shear u = (γ y, 0, 0) with γxy = τ / G, G = E / (2 (1 + ν)) =
/// 76 923 MPa, γ = 6.5e-4 (Hooke's law in shear, Gere & Goodno section 1.7 — to be
/// checked), every other strain zero. Linear, so exact to round-off.
#[test]
fn pure_shear_patch() {
    let (tau, a) = (50.0, 100.0);
    let g = E / (2.0 * (1.0 + NU));
    let gamma = tau / g;
    let y1 = FaceId(4);
    for quadratic in [false, true] {
        let mesh = box_mesh([10.0, 10.0, 10.0], [3, 3, 3], quadratic, 0.3);
        let mat = steel();
        let f = tau * a;
        let loads = [
            force("Top", PART, &[y1], [f, 0.0, 0.0]),
            force("Bottom", PART, &[Y0], [-f, 0.0, 0.0]),
            force("Right", PART, &[X1], [0.0, f, 0.0]),
            force("Left", PART, &[X0], [0.0, -f, 0.0]),
        ];
        let o = nearest(&mesh, [0.0; 3]);
        let px = nearest(&mesh, [10.0, 0.0, 0.0]);
        let py = nearest(&mesh, [0.0, 10.0, 0.0]);
        let extra = [(o, 0), (o, 1), (o, 2), (px, 1), (px, 2), (py, 2)];
        let r = solve_with_extra_constraints(
            &input(&mesh, &mat, &[], &loads),
            &extra,
            &RunControl::new(),
        )
        .unwrap();
        let mut worst = 0.0_f64;
        for e in &r.strain {
            for k in 0..6 {
                let want = if k == 3 { gamma } else { 0.0 };
                worst = worst.max((e[k] - want).abs() / gamma);
            }
        }
        println!(
            "pure shear {}: gamma {gamma:e}, worst {worst:e}",
            mesh.element_name()
        );
        assert!(worst < 1e-9, "{worst:e}");
    }
}

/// Cantilever 200 x 20 x 20 fixed at x = 0, tip force (0, 0, −1000) N spread evenly
/// over x = 200, whose centre is (200, 10, 10). Statics: the wall's reaction force is
/// (0, 0, 1000) N and its moment about the origin cancels that of the load,
/// −(200, 10, 10) × (0, 0, −1000) = (10 000, −200 000, 0) N·mm. The discrete system is in
/// moment balance exactly (K is blind to rigid turns), so to 1e-9.
#[test]
fn cantilever_reaction_moment() {
    let mesh = box_mesh([200.0, 20.0, 20.0], [10, 2, 2], true, 0.0);
    let mat = steel();
    let fixtures = [fixture("Wall", PART, &[X0])];
    let loads = [force("Tip", PART, &[X1], [0.0, 0.0, -1000.0])];
    let r = solve(&input(&mesh, &mat, &fixtures, &loads), &RunControl::new()).unwrap();
    let want_f = [0.0, 0.0, 1000.0];
    let want_m = [10_000.0, -200_000.0, 0.0];
    for k in 0..3 {
        assert!((r.support_reactions[0][k] - want_f[k]).abs() < 1e-9 * 1000.0);
        assert!(
            (r.support_moments[0][k] - want_m[k]).abs() < 1e-9 * 200_000.0,
            "{:?}",
            r.support_moments
        );
    }
    println!("cantilever wall moment {:?} N mm", r.support_moments[0]);
}

/// Two fixtures share a load: the beam of the previous test fixed at x = 0 and on a
/// roller under its bottom face z = 0, pressed by 1 MPa on its top face z = 20 (4000 N
/// down at the face centre (100, 10, 20)). The fixtures' forces add up to
/// `reaction_total` (1e-9 relative) and to −(applied load); their moments add up to
/// −(100, 10, 20) × (0, 0, −4000) = (40 000, −400 000, 0) N·mm.
#[test]
fn two_fixtures_share_a_load() {
    let mesh = box_mesh([200.0, 20.0, 20.0], [10, 2, 2], true, 0.0);
    let mat = steel();
    let fixtures = [
        fixture("Wall", PART, &[X0]),
        support("Floor", PART, &[Z0], FixtureKind::Roller),
    ];
    let loads = [Load {
        id: LoadId(7),
        name: "Press".into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: vec![FaceId(6)],
        },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(1.0),
        },
    }];
    let r = solve(&input(&mesh, &mat, &fixtures, &loads), &RunControl::new()).unwrap();
    let sum: Point = std::array::from_fn(|k| r.support_reactions.iter().map(|f| f[k]).sum());
    let moment: Point = std::array::from_fn(|k| r.support_moments.iter().map(|m| m[k]).sum());
    let want_m = cross([100.0, 10.0, 20.0], [0.0, 0.0, 4000.0]);
    for k in 0..3 {
        assert!(
            (sum[k] - r.reaction_total[k]).abs() < 1e-9 * 4000.0,
            "{sum:?}"
        );
        assert!((sum[k] + r.applied_total[k]).abs() < 1e-9 * 4000.0);
        assert!(
            (moment[k] - want_m[k]).abs() < 1e-9 * 400_000.0,
            "{moment:?}"
        );
    }
    // Both fixtures carry part of it.
    assert!(r.support_reactions[0][2] > 1.0 && r.support_reactions[1][2] > 1.0);
    println!(
        "shared load: wall {:?}, floor {:?}",
        r.support_reactions[0], r.support_reactions[1]
    );
}

/// An elastic support's springs count in its moment: the elastic bar of issue #152
/// (springs on x = 0, rollers on y = 0 and z = 0, 10 000 N pull on x = 100 spread over
/// the end, centre (100, 5, 5)); all moments together cancel the load's
/// (100, 5, 5) × (10 000, 0, 0) = (0, 50 000, −50 000) N·mm.
#[test]
fn spring_moments_count() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], true, 0.0);
    let mat = steel();
    let fixtures = [
        support(
            "Springs",
            PART,
            &[X0],
            FixtureKind::Elastic {
                stiffness_per_area: 2000.0,
            },
        ),
        support("Slides", PART, &[Y0, Z0], FixtureKind::Roller),
    ];
    let loads = [force("Pull", PART, &[X1], [10_000.0, 0.0, 0.0])];
    let r: SolvedFields =
        solve(&input(&mesh, &mat, &fixtures, &loads), &RunControl::new()).unwrap();
    let moment: Point = std::array::from_fn(|k| r.support_moments.iter().map(|m| m[k]).sum());
    let want = cross([100.0, 5.0, 5.0], [-10_000.0, 0.0, 0.0]);
    for k in 0..3 {
        assert!((moment[k] - want[k]).abs() < 1e-9 * 50_000.0, "{moment:?}");
    }
    // The springs' own moment: their force −10 000 N acts at the end's centre (0, 5, 5).
    let springs = cross([0.0, 5.0, 5.0], [-10_000.0, 0.0, 0.0]);
    for k in 0..3 {
        assert!((r.support_moments[0][k] - springs[k]).abs() < 1e-6 * 50_000.0);
    }
}
