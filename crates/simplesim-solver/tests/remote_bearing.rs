//! Remote loads (rigid and flexible, with mass) and bearing loads (issue #153), through
//! `solve` on hand-built meshes (no Gmsh). Reference values cite their sources.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, Point, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveError, SolveInput, SolvedFields, solve};

const PART: PartId = PartId(1);

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

fn remote(
    name: &str,
    faces: &[FaceId],
    point: Point,
    force: Point,
    moment: Point,
    mass: Option<f64>,
    connection: RemoteConnection,
) -> Load {
    Load {
        id: LoadId(3),
        name: name.into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: faces.to_vec(),
        },
        kind: LoadKind::Remote {
            point: Vec3::new(point[0], point[1], point[2]),
            force: Vec3::new(force[0], force[1], force[2]),
            moment: Vec3::new(moment[0], moment[1], moment[2]),
            mass,
            connection,
        },
    }
}

fn run(
    mesh: &FeMesh,
    material: &Material,
    fixtures: &[Fixture],
    loads: &[Load],
    part_faces: &[Face],
) -> Result<SolvedFields, SolveError> {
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
}

/// Nodes of a face (corners and, for Tet10, mid-edge nodes: any node on the plane).
fn nodes_with(mesh: &FeMesh, pred: impl Fn(Point) -> bool) -> Vec<usize> {
    (0..mesh.nodes.len())
        .filter(|&i| pred(mesh.nodes[i]))
        .collect()
}

/// Cantilever 200 × 20 × 20 mm (steel), fixed at x = 0, with a rigid remote force
/// F = 1000 N down at P = (L + d, 10, 10), d = 50 mm, joined to the end face x = L. The
/// end carries F and the moment F d, so (Timoshenko beam, as `cantilever_tet10_and_tet4`
/// in `solver.rs`: Cowper's shear coefficient; Gere & Goodno for the end moment
/// M L² / (2 E I) — section to be checked) the tip moves
/// F L³/(3EI) + F d L²/(2EI) + F L/(κ G A), and the bending stress at L/2 is
/// F (L/2 + d) c / I = 112.5 MPa. Tet10 bands of the plain cantilever (2 % and 5 %);
/// the reaction balances F to 1e-6.
#[test]
fn rigid_remote_force_on_a_cantilever() {
    let (e, nu, l, w, f, d): (f64, f64, f64, f64, f64, f64) =
        (200_000.0, 0.3, 200.0, 20.0, 1000.0, 50.0);
    let i = w.powi(4) / 12.0;
    let g = e / (2.0 * (1.0 + nu));
    let kappa = 10.0 * (1.0 + nu) / (12.0 + 11.0 * nu);
    let want =
        f * l.powi(3) / (3.0 * e * i) + f * d * l * l / (2.0 * e * i) + f * l / (kappa * g * w * w);
    let mesh = box_mesh([l, w, w], [40, 4, 4], true, 0.0);
    let loads = [remote(
        "Handle",
        &[X1],
        [l + d, 10.0, 10.0],
        [0.0, 0.0, -f],
        [0.0; 3],
        None,
        RemoteConnection::Rigid,
    )];
    let r = run(
        &mesh,
        &steel(),
        &[fixture("Wall", PART, &[X0])],
        &loads,
        &[],
    )
    .unwrap();
    let tip = nearest(&mesh, [l, 10.0, 10.0]);
    let err_u = rel(-r.displacement[tip][2], want);
    let probe = nearest(&mesh, [l / 2.0, 10.0, 20.0]);
    let sigma = f * (l / 2.0 + d) * (w / 2.0) / i;
    let err_s = rel(r.stress[probe][0], sigma);
    println!(
        "rigid remote cantilever: tip {:.6} vs {want:.6} mm ({:.3} %), sigma(L/2) {:.3} vs \
         {sigma} MPa ({:.3} %)",
        -r.displacement[tip][2],
        100.0 * err_u,
        r.stress[probe][0],
        100.0 * err_s
    );
    assert!(err_u < 0.02, "{err_u}");
    assert!(err_s < 0.05, "{err_s}");
    assert!((r.applied_total[2] + f).abs() < 1e-9 * f);
    for k in 0..3 {
        assert!((r.reaction_total[k] + r.applied_total[k]).abs() < 1e-6 * f);
    }
    assert!(r.checks.all_ok(), "{:?}", r.checks);
    moments_balance(&r.checks);
    // Statics: the wall at x = 0 takes the moment F (L + d) about Y (the origin is on
    // the wall), and the moments balance.
    println!(
        "reaction moment {:?} N·mm, F (L + d) = {}",
        r.reaction_moment,
        f * (l + d)
    );
    assert!((r.reaction_moment[1] + f * (l + d)).abs() < 1e-6 * f * (l + d));
    assert!((r.applied_moment[1] - f * (l + d)).abs() < 1e-9 * f * (l + d));
    for k in 0..3 {
        assert!((r.reaction_moment[k] + r.applied_moment[k]).abs() < 1e-6 * f * (l + d));
    }
    // The end face moves as a rigid body: u = u_P + θ × (x − P) fits every node of it.
    let end = nodes_with(&mesh, |p| (p[0] - l).abs() < 1e-9);
    assert!(rigid_fit_error(&mesh, &end, &r.displacement) < 1e-9 * want);
}

/// The largest distance of the displacements of `nodes` from the best rigid motion
/// u + θ × x (least squares, 6 unknowns).
fn rigid_fit_error(mesh: &FeMesh, nodes: &[usize], u: &[Point]) -> f64 {
    // Normal equations Aᵀ A q = Aᵀ b with A_i = [I | −[x_i]×].
    let mut ata = [[0.0; 6]; 6];
    let mut atb = [0.0; 6];
    let cols = |x: Point| -> [[f64; 3]; 6] {
        [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, -x[2], x[1]],
            [x[2], 0.0, -x[0]],
            [-x[1], x[0], 0.0],
        ]
    };
    let c0 = mesh.nodes[nodes[0]];
    for &n in nodes {
        let x = std::array::from_fn(|k| mesh.nodes[n][k] - c0[k]);
        let a = cols(x);
        for i in 0..6 {
            for j in 0..6 {
                ata[i][j] += (0..3).map(|k| a[i][k] * a[j][k]).sum::<f64>();
            }
            atb[i] += (0..3).map(|k| a[i][k] * u[n][k]).sum::<f64>();
        }
    }
    // Gaussian elimination (positive definite).
    let mut m = ata;
    let mut b = atb;
    for p in 0..6 {
        for r in p + 1..6 {
            let f = m[r][p] / m[p][p];
            for c in p..6 {
                m[r][c] -= f * m[p][c];
            }
            b[r] -= f * b[p];
        }
    }
    let mut q = [0.0; 6];
    for p in (0..6).rev() {
        let s: f64 = (p + 1..6).map(|c| m[p][c] * q[c]).sum();
        q[p] = (b[p] - s) / m[p][p];
    }
    let mut worst = 0.0_f64;
    for &n in nodes {
        let x: Point = std::array::from_fn(|k| mesh.nodes[n][k] - c0[k]);
        let a = cols(x);
        let fit: Point = std::array::from_fn(|k| (0..6).map(|j| a[j][k] * q[j]).sum());
        let d: f64 = (0..3)
            .map(|k| (u[n][k] - fit[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        worst = worst.max(d);
    }
    worst
}

/// Rigid and flexible remote loads with the same F (and a moment) give the same
/// reactions and applied totals; the flexible end face warps, the rigid one does not.
#[test]
fn flexible_and_rigid_give_the_same_resultants() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [10, 2, 2], true, 0.0);
    let p = [140.0, 2.0, 8.0];
    let force = [30.0, -200.0, 150.0];
    let moment = [5000.0, -2000.0, 3000.0];
    let mut results = Vec::new();
    for c in [RemoteConnection::Rigid, RemoteConnection::Flexible] {
        let loads = [remote("R", &[X1], p, force, moment, None, c)];
        let r = run(
            &mesh,
            &steel(),
            &[fixture("Wall", PART, &[X0])],
            &loads,
            &[],
        )
        .unwrap();
        for k in 0..3 {
            assert!(
                (r.applied_total[k] - force[k]).abs() < 1e-9 * 250.0,
                "{c:?}"
            );
            assert!(
                (r.reaction_total[k] + force[k]).abs() < 1e-6 * 250.0,
                "{c:?}"
            );
        }
        assert!(r.checks.all_ok(), "{c:?} {:?}", r.checks);
        moments_balance(&r.checks);
        // Same moment about the origin: M + P × F, balanced by the wall.
        let pf = [
            p[1] * force[2] - p[2] * force[1],
            p[2] * force[0] - p[0] * force[2],
            p[0] * force[1] - p[1] * force[0],
        ];
        for k in 0..3 {
            let want = moment[k] + pf[k];
            assert!((r.applied_moment[k] - want).abs() < 1e-9 * 4e4, "{c:?} {k}");
            assert!(
                (r.reaction_moment[k] + want).abs() < 1e-6 * 4e4,
                "{c:?} {k}"
            );
        }
        results.push(r);
    }
    let end = nodes_with(&mesh, |q| (q[0] - 100.0).abs() < 1e-9);
    let tip = nearest(&mesh, [100.0, 5.0, 5.0]);
    let scale = results[0].displacement[tip]
        .iter()
        .fold(0.0_f64, |m, v| m.max(v.abs()));
    let rigid = rigid_fit_error(&mesh, &end, &results[0].displacement);
    let flexible = rigid_fit_error(&mesh, &end, &results[1].displacement);
    println!("end face off a rigid motion: rigid {rigid:e}, flexible {flexible:e} (tip {scale:e})");
    assert!(rigid < 1e-9 * scale);
    assert!(flexible > 1e-4 * scale);
    // Away from the end (Saint-Venant) the two agree: same resultants.
    let mid = nearest(&mesh, [50.0, 5.0, 5.0]);
    let (a, b) = (results[0].stress[mid], results[1].stress[mid]);
    let smax = a.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    for k in 0..6 {
        assert!((a[k] - b[k]).abs() < 0.02 * smax, "{a:?} vs {b:?}");
    }
}

/// A tube a = 10, b = 20 mm, h = 60 mm, fixed at z = 0, twisted by a remote moment
/// T = 1e6 N·mm about its axis at P = (0, 0, 80), joined to the end z = h. Circular
/// shaft torsion (Gere & Goodno, *Mechanics of Materials*, sec. 3.3, τ = T r / J,
/// J = π (b⁴ − a⁴)/2, twist φ = T h / (G J); the same reference as the shaft-in-torsion
/// bench case): plane sections stay plane, so rigid and flexible both give it. Shear
/// stress at the outside at mid-height within the stress band (3 %), end twist within
/// 1 %; flexible the same.
#[test]
fn remote_moment_twists_a_tube_like_a_torque() {
    let (a, b, h, t) = (10.0f64, 20.0f64, 60.0f64, 1.0e6f64);
    let j = std::f64::consts::PI * (b.powi(4) - a.powi(4)) / 2.0;
    let mat = steel();
    let g = mat.youngs_modulus / (2.0 * (1.0 + mat.poisson_ratio));
    let tau = t * b / j;
    let phi = t * h / (g * j);
    let mesh = tube_mesh(a, b, h, 360.0, [3, 24, 6], true);
    for c in [RemoteConnection::Rigid, RemoteConnection::Flexible] {
        let loads = [remote(
            "Twist",
            &[FaceId(6)],
            [0.0, 0.0, 80.0],
            [0.0; 3],
            [0.0, 0.0, t],
            None,
            c,
        )];
        let r = run(
            &mesh,
            &mat,
            &[fixture("Base", PART, &[FaceId(5)])],
            &loads,
            &tube_faces(a, b),
        )
        .unwrap();
        moments_balance(&r.checks);
        // Shear τ_θz at (b, 0, h/2): σ_yz there.
        let probe = nearest(&mesh, [b, 0.0, h / 2.0]);
        let got = r.stress[probe][4];
        // Twist of the end at radius b: u_θ / b at (b, 0, h) = u_y / b.
        let top = nearest(&mesh, [b, 0.0, h]);
        let twist = r.displacement[top][1] / b;
        println!(
            "remote moment on a tube ({c:?}): tau {got:.3} vs {tau:.3} MPa ({:.2} %), twist \
             {twist:e} vs {phi:e} ({:.2} %)",
            100.0 * rel(got, tau),
            100.0 * rel(twist, phi)
        );
        assert!(rel(got, tau) < 0.03, "{c:?}");
        assert!(rel(twist, phi) < 0.01, "{c:?}");
        for k in 0..3 {
            assert!(
                r.reaction_total[k].abs() < 1e-6 * t / b,
                "{c:?} {:?}",
                r.reaction_total
            );
        }
        // The base takes the torque back.
        assert!(
            (r.reaction_moment[2] + t).abs() < 1e-6 * t,
            "{:?}",
            r.reaction_moment
        );
    }
}

/// A remote mass under gravity: the reaction is the weight of the part plus m g.
#[test]
fn remote_mass_under_gravity_adds_its_weight() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [10, 2, 2], true, 0.0);
    let mat = steel();
    let m = 0.002; // t (2 kg)
    let g = STANDARD_GRAVITY;
    let weight_part = mat.density * 100.0 * 10.0 * 10.0;
    for c in [RemoteConnection::Rigid, RemoteConnection::Flexible] {
        let loads = [
            Load {
                id: LoadId(4),
                name: "Gravity".into(),
                suppressed: false,
                target: Target::Body,
                kind: LoadKind::standard_gravity(),
            },
            remote(
                "Motor",
                &[X1],
                [120.0, 5.0, 5.0],
                [0.0; 3],
                [0.0; 3],
                Some(m),
                c,
            ),
        ];
        let r = run(&mesh, &mat, &[fixture("Wall", PART, &[X0])], &loads, &[]).unwrap();
        let want = (weight_part + m) * g.z;
        println!(
            "remote mass ({c:?}): reaction z {} vs {}",
            r.reaction_total[2], -want
        );
        assert!((r.applied_total[2] - want).abs() < 1e-9 * want.abs());
        assert!((r.reaction_total[2] + want).abs() < 1e-6 * want.abs());
        moments_balance(&r.checks);
        // Without the gravity load the mass weighs nothing.
        let r = run(
            &mesh,
            &mat,
            &[fixture("Wall", PART, &[X0])],
            &loads[1..],
            &[],
        )
        .unwrap();
        assert_eq!(r.applied_total, [0.0; 3]);
    }
}

/// A rigid remote load on faces a support also holds is refused in plain English.
#[test]
fn rigid_remote_on_a_held_face_is_refused() {
    let mesh = box_mesh([20.0, 10.0, 10.0], [2, 1, 1], false, 0.0);
    let loads = [remote(
        "Lever",
        &[X0],
        [-10.0, 5.0, 5.0],
        [0.0, 0.0, 1.0],
        [0.0; 3],
        None,
        RemoteConnection::Rigid,
    )];
    let err = run(
        &mesh,
        &steel(),
        &[fixture("Wall", PART, &[X0])],
        &loads,
        &[],
    )
    .unwrap_err();
    assert_eq!(
        err,
        SolveError::NotSupported(
            "'Lever' is a rigid remote load on faces that touch a support (they share \
             points with it). Pick faces that do not touch a support, or make the remote \
             load flexible."
                .into()
        )
    );
}

/// Bearing load on the bore of a tube held on its outside: the applied total is the
/// bearing force exactly (1e-9), the reaction balances it, and the plain refusals.
#[test]
fn bearing_load_on_a_bore() {
    let (a, b, h) = (10.0, 20.0, 15.0);
    let faces = tube_faces(a, b);
    let force = [300.0, -400.0, 0.0];
    let bearing = |f: Point, on: FaceId| Load {
        id: LoadId(5),
        name: "Pin".into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: vec![on],
        },
        kind: LoadKind::Bearing {
            force: Vec3::new(f[0], f[1], f[2]),
        },
    };
    for quadratic in [false, true] {
        let mesh = tube_mesh(a, b, h, 360.0, [2, 18, 2], quadratic);
        let r = run(
            &mesh,
            &steel(),
            &[fixture("Housing", PART, &[FaceId(2)])],
            &[bearing(force, FaceId(1))],
            &faces,
        )
        .unwrap();
        moments_balance(&r.checks);
        for k in 0..3 {
            assert!(
                (r.applied_total[k] - force[k]).abs() < 1e-9 * 500.0,
                "{:?}",
                r.applied_total
            );
            assert!((r.reaction_total[k] + force[k]).abs() < 1e-6 * 500.0);
        }
        // The pin pushes the bore wall towards the force: the wall on that side moves
        // with the force, the far side hardly at all.
        let dir = [0.6, -0.8, 0.0];
        let near = nearest(&mesh, [a * dir[0], a * dir[1], h / 2.0]);
        let far = nearest(&mesh, [-a * dir[0], -a * dir[1], h / 2.0]);
        let along = |n: usize| (0..3).map(|k| r.displacement[n][k] * dir[k]).sum::<f64>();
        assert!(along(near) > 0.0);
        assert!(along(near) > 5.0 * along(far).abs());
    }
    let mesh = tube_mesh(a, b, h, 360.0, [2, 12, 2], false);
    let err = run(
        &mesh,
        &steel(),
        &[fixture("Housing", PART, &[FaceId(2)])],
        &[bearing([1.0, 0.0, 2.0], FaceId(1))],
        &faces,
    )
    .unwrap_err();
    assert_eq!(
        err,
        SolveError::NotSupported(
            "'Pin': a bearing force must be across the hole, not along it.".into()
        )
    );
    let err = run(
        &mesh,
        &steel(),
        &[fixture("Housing", PART, &[FaceId(2)])],
        &[bearing([1.0, 0.0, 0.0], FaceId(5))],
        &faces,
    )
    .unwrap_err();
    assert!(
        matches!(&err, SolveError::NotSupported(m) if m.starts_with("A bearing load needs round faces")),
        "{err:?}"
    );
}

/// Parts without enough fixtures (#157) with remote loads: soft springs carry a free bar
/// pulled by self-balancing rigid and flexible remote loads; inertia relief with a rigid
/// remote load is refused in plain English (its load acts on the point, not on nodes, so
/// the relief would leave it out).
#[test]
fn remote_loads_with_parts_without_enough_fixtures() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [10, 2, 2], true, 0.0);
    let loads = [
        remote(
            "Left",
            &[X0],
            [-20.0, 5.0, 5.0],
            [-1000.0, 0.0, 0.0],
            [0.0; 3],
            None,
            RemoteConnection::Rigid,
        ),
        remote(
            "Right",
            &[X1],
            [120.0, 5.0, 5.0],
            [1000.0, 0.0, 0.0],
            [0.0; 3],
            None,
            RemoteConnection::Flexible,
        ),
    ];
    let input = SolveInput {
        material_orientation: None,
        mesh: &mesh,
        material: &steel(),
        fixtures: &[],
        loads: &loads,
        face_groups: &[],
        dimension: Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    let soft = SolverSettings {
        free_parts: FreeParts::SoftSprings,
    };
    let r = simplesim_solver::solve_with_settings(&input, &soft, &RunControl::new()).unwrap();
    // A bar in tension: the stress in the middle is F / A = 10 MPa.
    let mid = nearest(&mesh, [50.0, 5.0, 5.0]);
    println!(
        "soft springs, remote pull: sigma_xx(mid) = {}",
        r.stress[mid][0]
    );
    assert!(rel(r.stress[mid][0], 10.0) < 1e-3, "{:?}", r.stress[mid]);
    let relief = SolverSettings {
        free_parts: FreeParts::InertiaRelief,
    };
    let err =
        simplesim_solver::solve_with_settings(&input, &relief, &RunControl::new()).unwrap_err();
    assert_eq!(
        err,
        SolveError::NotSupported(
            "'Left': inertia relief cannot be used with a rigid remote load yet. Make the \
             remote load flexible, or add fixtures."
                .into()
        )
    );
}
