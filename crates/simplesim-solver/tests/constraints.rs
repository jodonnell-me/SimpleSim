//! Acceptance tests of rollers, prescribed displacements and torque (issue #36).
//! Reference values cite their sources; tolerances are those of the issue.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveError, SolveInput, SolvedFields, solve};

const PART: PartId = PartId(1);
const E: f64 = 200_000.0;
const NU: f64 = 0.3;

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
            dimension: simplesim_core::Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        },
        &RunControl::new(),
    )
}

fn balance(r: &SolvedFields, scale: f64) {
    for k in 0..3 {
        assert!(
            (r.reaction_total[k] + r.applied_total[k]).abs() < 1e-8 * scale,
            "force balance in direction {k}: {:?} {:?}",
            r.reaction_total,
            r.applied_total
        );
    }
}

/// Stress tensor (xx, yy, zz, xy, yz, zx) rotated into the axes `r` maps from: Rᵀ S R.
fn to_local(s: &[f64; 6], r: &Mat3) -> [f64; 6] {
    let m = [[s[0], s[3], s[5]], [s[3], s[1], s[4]], [s[5], s[4], s[2]]];
    let l = mat_mul(&transpose(r), &mat_mul(&m, r));
    [l[0][0], l[1][1], l[2][2], l[0][1], l[1][2], l[2][0]]
}

fn check_bar_stress(r: &SolvedFields, rot: &Mat3) {
    let mut worst = 0.0_f64;
    for s in &r.stress {
        let l = to_local(s, rot);
        worst = worst.max((l[0] - 100.0).abs() / 100.0);
        for v in &l[1..] {
            worst = worst.max(v.abs() / 100.0);
        }
    }
    assert!(worst < 1e-8, "stress error {worst:e}");
}

/// Bar 100 x 10 x 10 mm pulled by F = 10 000 N (sigma = F / A = 100 MPa, Hooke's law;
/// Gere & Goodno, Mechanics of Materials, eq. 2-3), held only by rollers on x = 0, y = 0
/// and z = 0. The exact field is u = sigma/E (x, -nu y, -nu z) (Zienkiewicz & Taylor,
/// 7th ed., ch. 10, patch test), so stresses and lateral strains are exact to rounding.
#[test]
fn bar_held_by_three_rollers() {
    for quadratic in [false, true] {
        let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], quadratic, 0.3);
        let fixtures = [support(
            "Symmetry",
            PART,
            &[X0, Y0, Z0],
            FixtureKind::Roller,
        )];
        let loads = [force("Pull", PART, &[X1], [10_000.0, 0.0, 0.0])];
        let r = run(&mesh, &fixtures, &loads).unwrap();
        check_bar_stress(&r, &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        let eps = 100.0 / E;
        for (p, u) in mesh.nodes.iter().zip(&r.displacement) {
            assert!((u[0] - eps * p[0]).abs() < 1e-8 * eps * 100.0);
            assert!((u[1] + NU * eps * p[1]).abs() < 1e-8 * eps * 100.0);
            assert!((u[2] + NU * eps * p[2]).abs() < 1e-8 * eps * 100.0);
        }
        balance(&r, 10_000.0);
    }
}

/// The same bar rotated 30 degrees about Z and then 20 degrees about X: rollers on its
/// three inclined faces give the same stresses in the bar's own axes.
#[test]
fn rotated_bar_held_by_three_rollers() {
    let rot = mat_mul(&rot_x(20.0), &rot_z(30.0));
    for quadratic in [false, true] {
        let mut mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], quadratic, 0.3);
        rotate_mesh(&mut mesh, &rot);
        let fixtures = [support(
            "Symmetry",
            PART,
            &[X0, Y0, Z0],
            FixtureKind::Roller,
        )];
        let f = mat_vec(&rot, [10_000.0, 0.0, 0.0]);
        let loads = [force("Pull", PART, &[X1], f)];
        let r = run(&mesh, &fixtures, &loads).unwrap();
        check_bar_stress(&r, &rot);
        balance(&r, 10_000.0);
    }
}

/// Prescribed ux = delta on the end face, rollers on the other three faces:
/// sigma = E delta / L = 200000 * 0.05 / 100 = 100 MPa (Hooke's law), and the support
/// holding the end face carries F = sigma A = 10 000 N.
#[test]
fn prescribed_displacement_end() {
    let delta = 0.05;
    for quadratic in [false, true] {
        let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], quadratic, 0.3);
        let fixtures = [
            support("Symmetry", PART, &[X0, Y0, Z0], FixtureKind::Roller),
            support(
                "Stretch",
                PART,
                &[X1],
                FixtureKind::Displacement {
                    x: Some(delta),
                    y: None,
                    z: None,
                    system: None,
                },
            ),
        ];
        let r = run(&mesh, &fixtures, &[]).unwrap();
        let sigma = E * delta / 100.0;
        check_bar_stress(&r, &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        let a = 100.0;
        let pull = r.support_reactions[1][0];
        assert!(
            (pull - sigma * a).abs() < 1e-8 * sigma * a,
            "reaction {pull}"
        );
        let back = r.support_reactions[0][0];
        assert!(
            (back + sigma * a).abs() < 1e-8 * sigma * a,
            "reaction {back}"
        );
        balance(&r, sigma * a);
    }
}

/// Two supports that ask the same node for different movements (ux = 0.1, uy = 0.2 on
/// the end face against a roller on y = 0, which holds uy = 0 on the shared edge) are
/// refused rather than solved wrongly.
#[test]
fn conflicting_prescribed_movement_is_refused() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [4, 2, 2], false, 0.0);
    let fixtures = [
        support("Symmetry", PART, &[Y0], FixtureKind::Roller),
        support(
            "Push",
            PART,
            &[X1],
            FixtureKind::Displacement {
                x: Some(0.1),
                y: Some(0.2),
                z: Some(0.0),
                system: None,
            },
        ),
        support("Hold", PART, &[X0], FixtureKind::Fixed),
    ];
    assert!(matches!(
        run(&mesh, &fixtures, &[]),
        Err(SolveError::NotSupported(_))
    ));
}

/// A roller on a curved face is refused in plain English.
#[test]
fn roller_on_curved_face_is_refused() {
    let mut mesh = box_mesh([100.0, 10.0, 10.0], [4, 2, 2], false, 0.0);
    // Bend the x = 0 face into a bowl: x = 0.5 ((y - 5)^2 + (z - 5)^2) / 5.
    let ids: Vec<usize> = mesh.face_tris[&X0].iter().flatten().copied().collect();
    for i in ids {
        let [_, y, z] = mesh.nodes[i];
        mesh.nodes[i][0] = 0.1 * ((y - 5.0).powi(2) + (z - 5.0).powi(2)) / 5.0;
    }
    let fixtures = [
        support("Slide", PART, &[X0], FixtureKind::Roller),
        support("Hold", PART, &[X1], FixtureKind::Fixed),
    ];
    let err = run(&mesh, &fixtures, &[]).unwrap_err();
    assert_eq!(
        err,
        SolveError::NotSupported("'Slide': a roller needs flat faces.".into())
    );
}

/// Torque on the end face of a tilted, off-origin bar whose other end is fixed: the
/// load is a pure couple (zero resultant), the run balances, and the end rotates the
/// right way about the axis (right-hand rule).
#[test]
fn torque_on_bar_end() {
    let rot = mat_mul(&rot_x(20.0), &rot_z(30.0));
    for quadratic in [false, true] {
        let mut mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], quadratic, 0.0);
        rotate_mesh(&mut mesh, &rot);
        let centre = mat_vec(&rot, [100.0, 5.0, 5.0]);
        let dir = mat_vec(&rot, [1.0, 0.0, 0.0]);
        let t = 50_000.0;
        let load = Load {
            id: LoadId(2),
            name: "Twist".into(),
            suppressed: false,
            target: Target::Faces {
                part: PART,
                faces: vec![X1],
            },
            kind: LoadKind::Torque {
                value: t,
                axis: Axis {
                    origin: Vec3::new(centre[0], centre[1], centre[2]),
                    direction: Vec3::new(2.0 * dir[0], 2.0 * dir[1], 2.0 * dir[2]),
                },
            },
        };
        let fixtures = [fixture("Wall", PART, &[X0])];
        let r = run(&mesh, &fixtures, &[load]).unwrap();
        let radius = 5.0 * 2.0_f64.sqrt();
        for k in 0..3 {
            assert!(r.applied_total[k].abs() < 1e-10 * t / radius);
        }
        balance(&r, t / radius);
        // A corner of the end face (local y = 0, z = 0) moves in the direction of
        // a x r: with a = +x and r = (0, -5, -5), a x r = (0, 5, -5).
        let corner = nearest(&mesh, mat_vec(&rot, [100.0, 0.0, 0.0]));
        let u = r.displacement[corner];
        let local = mat_vec(&transpose(&rot), u);
        assert!(local[1] > 0.0 && local[2] < 0.0, "{local:?}");
        assert!((local[1] + local[2]).abs() < 1e-6 * local[1].abs());
    }
}

/// Issue #37. A bar held by one fixed face: every check passes and the numbers are at
/// rounding level (the reaction balances the 10 kN pull, residual of the Cholesky solve).
#[test]
fn checks_are_ok_for_a_fixed_bar() {
    for quadratic in [false, true] {
        let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], quadratic, 0.3);
        let fixtures = [fixture("Wall", PART, &[X0])];
        let loads = [force("Pull", PART, &[X1], [10_000.0, 0.0, 0.0])];
        let r = run(&mesh, &fixtures, &loads).unwrap();
        assert!(r.checks.all_ok());
        assert!(r.checks.residual < 1e-9, "residual {:e}", r.checks.residual);
        assert!(
            r.checks.force_balance < 1e-9,
            "balance {:e}",
            r.checks.force_balance
        );
        assert!(r.checks.lines()[0].text.contains("Forces balance"));
        moments_balance(&r.checks);
    }
}

/// A roller on x = 0 only leaves slides in Y and Z and a spin about X free; the run
/// stops before the equations are solved (the progress never reaches "Solving").
#[test]
fn one_roller_leaves_the_part_free() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], false, 0.0);
    let mat = steel();
    let fixtures = [support("Wall", PART, &[X0], FixtureKind::Roller)];
    let loads = [force("Pull", PART, &[X1], [10_000.0, 0.0, 0.0])];
    let control = RunControl::new();
    let err = solve(
        &SolveInput {
            material_orientation: None,
            mesh: &mesh,
            material: &mat,
            fixtures: &fixtures,
            loads: &loads,
            face_groups: &[],
            dimension: simplesim_core::Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        },
        &control,
    )
    .unwrap_err();
    let SolveError::FreeMotion(text) = &err else {
        panic!("expected FreeMotion, got {err:?}");
    };
    assert!(text.contains("slide in Y"), "{text}");
    assert!(text.contains("slide in Z"), "{text}");
    assert!(text.contains("spin about X"), "{text}");
    assert!(!text.contains("slide in X"), "{text}");
    assert!(text.ends_with("add a fixture or roller."), "{text}");
    assert_eq!(err.to_string(), *text);
    assert_eq!(
        control.progress().stage,
        simplesim_core::run::Stage::Assembling
    );
}

/// A fixed face holds everything; so do three rollers on x = 0, y = 0, z = 0.
#[test]
fn three_rollers_and_a_fixed_face_hold_the_part() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], false, 0.0);
    let loads = [force("Pull", PART, &[X1], [10_000.0, 0.0, 0.0])];
    let rollers = [support("R", PART, &[X0, Y0, Z0], FixtureKind::Roller)];
    assert!(run(&mesh, &rollers, &loads).unwrap().checks.all_ok());
    // Two rollers leave only the slide along their common edge direction (Z) free.
    let two = [support("R", PART, &[X0, Y0], FixtureKind::Roller)];
    let SolveError::FreeMotion(text) = run(&mesh, &two, &loads).unwrap_err() else {
        panic!("expected FreeMotion");
    };
    assert!(text.contains("slide in Z"), "{text}");
    assert!(
        !text.contains("slide in X") && !text.contains("slide in Y"),
        "{text}"
    );
}

/// A spin that the supports allow is named: a bar held at one point on its axis can
/// still spin about the axis.
#[test]
fn a_bar_pinned_on_its_axis_can_spin() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], false, 0.0);
    let mat = steel();
    let a = nearest(&mesh, [0.0, 5.0, 5.0]);
    let b = nearest(&mesh, [100.0, 5.0, 5.0]);
    let extra = [(a, 0), (a, 1), (a, 2), (b, 1), (b, 2)];
    let loads = [force("Pull", PART, &[X1], [1.0, 0.0, 0.0])];
    let err = simplesim_solver::solve_with_extra_constraints(
        &SolveInput {
            material_orientation: None,
            mesh: &mesh,
            material: &mat,
            fixtures: &[],
            loads: &loads,
            face_groups: &[],
            dimension: simplesim_core::Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        },
        &extra,
        &RunControl::new(),
    )
    .unwrap_err();
    let SolveError::FreeMotion(text) = err else {
        panic!("expected FreeMotion");
    };
    assert!(
        text.contains("spin about X") && !text.contains("slide"),
        "{text}"
    );
}

/// Checks stay OK when the applied forces cancel: a pure torque, and a study driven only
/// by a prescribed displacement (no applied load at all).
#[test]
fn checks_ok_for_torque_and_prescribed_displacement() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [6, 2, 2], true, 0.0);
    let twist = Load {
        id: LoadId(2),
        name: "Twist".into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: vec![X1],
        },
        kind: LoadKind::Torque {
            value: 50_000.0,
            axis: Axis {
                origin: Vec3::new(100.0, 5.0, 5.0),
                direction: Vec3::new(1.0, 0.0, 0.0),
            },
        },
    };
    let r = run(&mesh, &[fixture("Wall", PART, &[X0])], &[twist]).unwrap();
    assert!(r.checks.all_ok(), "{:?}", r.checks);
    moments_balance(&r.checks);
    assert!(
        r.checks.force_balance < 1e-8,
        "{:e}",
        r.checks.force_balance
    );
    let fixtures = [
        support("Symmetry", PART, &[X0, Y0, Z0], FixtureKind::Roller),
        support(
            "Stretch",
            PART,
            &[X1],
            FixtureKind::Displacement {
                x: Some(0.05),
                y: None,
                z: None,
                system: None,
            },
        ),
    ];
    let r = run(&mesh, &fixtures, &[]).unwrap();
    assert!(r.checks.all_ok(), "{:?}", r.checks);
    moments_balance(&r.checks);
    assert!(
        r.checks.force_balance < 1e-8,
        "{:e}",
        r.checks.force_balance
    );
}
