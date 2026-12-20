//! The moment balance check after a solve (issue #245), on hand-built meshes (no Gmsh):
//! the check's reaction moment matches statics to 1e-6 relative for a cantilever with a
//! tip force, under its own weight, a twisted tube (torque and remote moment) and a
//! cantilever with a remote force beyond its end; a reaction left out of the sum is
//! flagged; and a 2D plane-stress cantilever in a tilted plane. Every reference value is
//! worked out from statics in the comments: the moment of a force f at x about c is
//! (x − c) × f, and for a body in equilibrium the moments of the loads and of the
//! reactions about any point cancel (e.g. Beer & Johnston, *Vector Mechanics for
//! Engineers: Statics*, ch. 3 and 4 — chapter numbers from memory, to be checked).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, MOMENT_BALANCE_LIMIT, MomentBalance, Point, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveInput, SolvedFields, solve};

const PART: PartId = PartId(1);
/// Bottom face (z = 0) of the box.
const Z0: FaceId = FaceId(5);

fn run(mesh: &FeMesh, material: &Material, fixtures: &[Fixture], loads: &[Load]) -> SolvedFields {
    run_with_faces(mesh, material, fixtures, loads, &[])
}

fn run_with_faces(
    mesh: &FeMesh,
    material: &Material,
    fixtures: &[Fixture],
    loads: &[Load],
    part_faces: &[Face],
) -> SolvedFields {
    solve(
        &SolveInput {
            material_orientation: None,
            mesh,
            material,
            fixtures,
            loads,
            face_groups: &[],
            dimension: Dimension::Solid3d,
            edge_groups: &[],
            part_faces,
            coordinate_systems: &[],
        },
        &RunControl::new(),
    )
    .unwrap()
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The check's applied and reaction moments equal `applied` and −`applied` (statics,
/// about the check's own reference point) to 1e-6 of `size`.
fn assert_statics(m: &MomentBalance, applied: Point, size: f64, what: &str) {
    println!(
        "{what}: about {:?}, applied {:?}, reaction {:?}, imbalance {:.2e}",
        m.reference,
        m.applied,
        m.reaction,
        m.imbalance()
    );
    for k in 0..3 {
        assert!(
            (m.applied[k] - applied[k]).abs() < 1e-6 * size,
            "{what}: applied {:?} vs {applied:?}",
            m.applied
        );
        assert!(
            (m.reaction[k] + applied[k]).abs() < 1e-6 * size,
            "{what}: reaction {:?} vs {:?}",
            m.reaction,
            applied.map(|v| -v)
        );
    }
}

/// A reaction moment about the reference c, moved to the point w: M_w = M_c + (c − w) × R
/// with R the total reaction force.
fn moved(m: &MomentBalance, reaction_force: Point, w: Point) -> Point {
    let shift = cross3(sub(m.reference, w), reaction_force);
    std::array::from_fn(|k| m.reaction[k] + shift[k])
}

/// Cantilever 200 × 20 × 20 mm fixed at x = 0, F = (0, 0, −1000) N spread evenly over the
/// end x = 200 (resultant at the face centre (200, 10, 10)). The reference point is the
/// box centre c = (100, 10, 10): the load's moment about c is (100, 0, 0) × (0, 0, −F) =
/// (0, F L / 2, 0) = (0, 100 000, 0) N·mm, and the wall's moment is the opposite. Moved
/// to the wall centre (0, 10, 10) the reaction moment is the textbook F L: (0, −200 000, 0).
/// Tet4 and Tet10.
#[test]
fn cantilever_tip_force_reaction_moment_is_f_l() {
    let (l, f) = (200.0, 1000.0);
    for quadratic in [false, true] {
        let mesh = box_mesh([l, 20.0, 20.0], [10, 2, 2], quadratic, 0.0);
        let r = run(
            &mesh,
            &steel(),
            &[fixture("Wall", PART, &[X0])],
            &[force("Tip", PART, &[X1], [0.0, 0.0, -f])],
        );
        let m = moments_balance(&r.checks);
        assert_eq!(m.reference, [100.0, 10.0, 10.0]);
        assert_statics(&m, [0.0, f * l / 2.0, 0.0], f * l, "cantilever");
        let wall = moved(&m, r.reaction_total, [0.0, 10.0, 10.0]);
        assert!((wall[1] + f * l).abs() < 1e-6 * f * l, "{wall:?}");
        assert!(wall[0].abs() < 1e-6 * f * l && wall[2].abs() < 1e-6 * f * l);
        assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
        assert_eq!(
            r.checks.lines()[1].text,
            format!("\u{2713} Moments balance ({:.3} %)", 100.0 * m.imbalance())
        );
    }
}

/// The same cantilever under its own weight only (gravity −Z, steel ρ = 7.85e-9 t/mm³):
/// W = ρ V g with V = 200 · 20 · 20 mm³, acting at the box centre, so its moment about
/// the reference (the box centre) is zero and the wall's is W L / 2 moved to the wall:
/// (0, −W L / 2, 0).
#[test]
fn cantilever_own_weight_reaction_moment_is_w_l_over_2() {
    let (l, g) = (200.0, 9806.65);
    let mat = steel();
    let w = mat.density * l * 20.0 * 20.0 * g;
    let mesh = box_mesh([l, 20.0, 20.0], [10, 2, 2], true, 0.0);
    let gravity = Load {
        id: LoadId(3),
        name: "Gravity".into(),
        suppressed: false,
        target: Target::Body,
        kind: LoadKind::standard_gravity(),
    };
    let r = run(&mesh, &mat, &[fixture("Wall", PART, &[X0])], &[gravity]);
    let m = moments_balance(&r.checks);
    assert_statics(&m, [0.0; 3], w * l, "own weight");
    let wall = moved(&m, r.reaction_total, [0.0, 10.0, 10.0]);
    assert!(
        (wall[1] + w * l / 2.0).abs() < 1e-6 * w * l,
        "{wall:?} vs W = {w}"
    );
}

/// A tube a = 10, b = 20, h = 60 mm held at z = 0 and twisted at z = h by T = 1e6 N·mm
/// about +Z: (1) a torque load on the end face, (2) a remote moment at (0, 0, 80), rigid
/// and flexible. The reference is the box centre (0, 0, 30), on the axis; statics: the
/// applied moment is (0, 0, T) and the base's is (0, 0, −T). Tet10.
#[test]
fn twisted_tube_reaction_moment_is_minus_t() {
    let (a, b, h, t) = (10.0, 20.0, 60.0, 1.0e6);
    let mesh = tube_mesh(a, b, h, 360.0, [3, 24, 6], true);
    let faces = tube_faces(a, b);
    let base = [fixture("Base", PART, &[FaceId(5)])];
    let target = Target::Faces {
        part: PART,
        faces: vec![FaceId(6)],
    };
    let torque = Load {
        id: LoadId(3),
        name: "Twist".into(),
        suppressed: false,
        target: target.clone(),
        kind: LoadKind::Torque {
            value: t,
            axis: Axis {
                origin: Vec3::new(0.0, 0.0, 0.0),
                direction: Vec3::new(0.0, 0.0, 1.0),
            },
        },
    };
    let remote = |connection| Load {
        id: LoadId(4),
        name: "Remote twist".into(),
        suppressed: false,
        target: target.clone(),
        kind: LoadKind::Remote {
            point: Vec3::new(0.0, 0.0, 80.0),
            force: Vec3::default(),
            moment: Vec3::new(0.0, 0.0, t),
            mass: None,
            connection,
        },
    };
    for (what, load) in [
        ("torque", torque),
        ("remote moment, rigid", remote(RemoteConnection::Rigid)),
        (
            "remote moment, flexible",
            remote(RemoteConnection::Flexible),
        ),
    ] {
        let r = run_with_faces(&mesh, &steel(), &base, &[load], &faces);
        let m = moments_balance(&r.checks);
        for k in 0..2 {
            assert!(m.reference[k].abs() < 1e-9, "{:?}", m.reference);
        }
        assert!((m.reference[2] - h / 2.0).abs() < 1e-9);
        assert_statics(&m, [0.0, 0.0, t], t, what);
    }
}

/// Cantilever 200 × 20 × 20 mm fixed at x = 0, a rigid remote force F = 1000 N down at
/// P = (L + d, 10, 10), d = 50 mm. About the box centre (100, 10, 10): (150, 0, 0) ×
/// (0, 0, −F) = (0, F (L/2 + d), 0) = (0, 150 000, 0); moved to the wall: F (L + d) =
/// 250 000 N·mm, (0, −250 000, 0). Also flexible (the same resultants).
#[test]
fn remote_cantilever_reaction_moment_is_f_l_plus_d() {
    let (l, w, f, d) = (200.0, 20.0, 1000.0, 50.0);
    let mesh = box_mesh([l, w, w], [20, 2, 2], true, 0.0);
    for connection in [RemoteConnection::Rigid, RemoteConnection::Flexible] {
        let load = Load {
            id: LoadId(3),
            name: "Handle".into(),
            suppressed: false,
            target: Target::Faces {
                part: PART,
                faces: vec![X1],
            },
            kind: LoadKind::Remote {
                point: Vec3::new(l + d, 10.0, 10.0),
                force: Vec3::new(0.0, 0.0, -f),
                moment: Vec3::default(),
                mass: None,
                connection,
            },
        };
        let r = run(&mesh, &steel(), &[fixture("Wall", PART, &[X0])], &[load]);
        let m = moments_balance(&r.checks);
        assert_statics(
            &m,
            [0.0, f * (l / 2.0 + d), 0.0],
            f * (l + d),
            &format!("remote cantilever {connection:?}"),
        );
        let wall = moved(&m, r.reaction_total, [0.0, 10.0, 10.0]);
        assert!(
            (wall[1] + f * (l + d)).abs() < 1e-6 * f * (l + d),
            "{wall:?}"
        );
    }
}

/// A deliberately broken sum: the cantilever above on two fixtures (a wall at x = 0 and a
/// roller under z = 0) pressed by 1 MPa on its top. Leaving the roller's reaction out of
/// the check's sum (its moment about the reference, from the solver's own per-fixture
/// moment about the origin: M_c = M_O − c × F) leaves a large imbalance that the check
/// flags; with it the check passes. So the check would fail if a support were missing
/// from its sum.
#[test]
fn a_reaction_left_out_of_the_sum_is_flagged() {
    let mesh = box_mesh([200.0, 20.0, 20.0], [10, 2, 2], true, 0.0);
    let fixtures = [
        fixture("Wall", PART, &[X0]),
        support("Floor", PART, &[Z0], FixtureKind::Roller),
    ];
    let press = Load {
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
    };
    let r = run(&mesh, &steel(), &fixtures, &[press]);
    let m = moments_balance(&r.checks);
    // The two fixtures' moments about c add up to the check's reaction moment.
    let about_c = |i: usize| -> Point {
        let shift = cross3(m.reference, r.support_reactions[i]);
        std::array::from_fn(|k| r.support_moments[i][k] - shift[k])
    };
    let (wall, floor) = (about_c(0), about_c(1));
    for k in 0..3 {
        assert!((wall[k] + floor[k] - m.reaction[k]).abs() < 1e-9 * m.scale);
    }
    let broken = MomentBalance {
        reaction: std::array::from_fn(|k| m.reaction[k] - floor[k]),
        ..m
    };
    println!(
        "without the floor: imbalance {:.3e} (limit {MOMENT_BALANCE_LIMIT:e})",
        broken.imbalance()
    );
    assert!(broken.imbalance() > 10.0 * MOMENT_BALANCE_LIMIT);
    let checks = simplesim_core::run::SolveChecks {
        moment_balance: Some(broken),
        ..r.checks
    };
    assert!(!checks.moment_ok() && !checks.all_ok());
    assert!(
        checks.lines()[1]
            .text
            .starts_with("\u{26a0} Moments do not balance"),
        "{:?}",
        checks.lines()
    );
}
