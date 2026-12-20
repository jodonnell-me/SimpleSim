//! Acceptance tests of hinges and elastic supports in 3D (issue #152). Every reference
//! value is derived here from statics or from the closed-form elasticity solution named
//! in the comment; tolerances are those of the issue (Tet10, 1 % for displacements) or
//! tighter where the answer is exact for the elements (a linear field).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveError, SolveInput, SolvedFields, solve};
use std::f64::consts::PI;

const PART: PartId = PartId(1);
const E: f64 = 200_000.0;
const NU: f64 = 0.3;

fn run(
    mesh: &FeMesh,
    faces: &[Face],
    fixtures: &[Fixture],
    loads: &[Load],
) -> Result<SolvedFields, SolveError> {
    solve(
        &SolveInput {
            material_orientation: None,
            mesh,
            material: &steel(),
            fixtures,
            loads,
            face_groups: &[],
            dimension: Dimension::Solid3d,
            edge_groups: &[],
            part_faces: faces,
            coordinate_systems: &[],
        },
        &RunControl::new(),
    )
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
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
    assert!(r.checks.force_balance < 1e-8, "{:?}", r.checks);
    moments_balance(&r.checks);
}

fn elastic(name: &str, faces: &[FaceId], k: f64) -> Fixture {
    support(
        name,
        PART,
        faces,
        FixtureKind::Elastic {
            stiffness_per_area: k,
        },
    )
}

fn torque(name: &str, faces: &[FaceId], value: f64) -> Load {
    Load {
        id: LoadId(3),
        name: name.into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: faces.to_vec(),
        },
        kind: LoadKind::Torque {
            value,
            axis: Axis {
                origin: Vec3::new(0.0, 0.0, 0.0),
                direction: Vec3::new(0.0, 0.0, 1.0),
            },
        },
    }
}

/// Bar 100 x 10 x 10 mm (A = 100 mm², L = 100 mm), held only by an elastic support of
/// k = 2000 N/mm³ on the end x = 0 and by rollers on y = 0 and z = 0 (which stop the
/// sideways slides and spins without restraining the stretch), pulled by F = 10 000 N
/// on x = L.
///
/// Statics: the springs on the end carry the whole pull, so their traction is F / A and
/// the end moves by F / (k A) = 10000 / (2000 · 100) = 0.05 mm; the bar stretches by
/// F L / (E A) = 0.05 mm (Hooke's law; Gere & Goodno, *Mechanics of Materials*, eq. 2-3).
/// End displacement = F/(k A) + F L/(E A) = 0.1 mm (springs in series). The exact field
/// u = 0.05 + σ/E x (and −ν σ/E y, z) is linear, so Tet4 and Tet10 reproduce it (patch
/// test, Zienkiewicz & Taylor, 7th ed., ch. 10) and the error is round-off: gated at the
/// issue's 1 % and also at 1e-6.
#[test]
fn bar_on_an_elastic_support() {
    let (f, k, a, l) = (10_000.0, 2000.0, 100.0, 100.0);
    let want = f / (k * a) + f * l / (E * a);
    for quadratic in [false, true] {
        let mesh = box_mesh([l, 10.0, 10.0], [10, 2, 2], quadratic, 0.0);
        let fixtures = [
            elastic("Springs", &[X0], k),
            support("Slides", PART, &[Y0, Z0], FixtureKind::Roller),
        ];
        let loads = [force("Pull", PART, &[X1], [f, 0.0, 0.0])];
        let r = run(&mesh, &[], &fixtures, &loads).unwrap();
        let tip = nearest(&mesh, [l, 5.0, 5.0]);
        let root = nearest(&mesh, [0.0, 5.0, 5.0]);
        let err = rel(r.displacement[tip][0], want);
        let err_root = rel(r.displacement[root][0], f / (k * a));
        println!(
            "elastic bar {}: tip ux = {:.9} mm (expected {want} mm), error {:.2e} %",
            mesh.element_name(),
            r.displacement[tip][0],
            100.0 * err
        );
        // Exact up to round-off, so far inside the issue's 1 %.
        assert!(err < 1e-6, "tip error {err:e}");
        assert!(err_root < 1e-6, "end error {err_root:e}");
        // The springs' reaction is the whole pull, back along −X; the rollers carry none.
        let springs = r.support_reactions[0];
        assert!((springs[0] + f).abs() < 1e-6 * f, "{springs:?}");
        assert!(springs[1].abs() < 1e-6 * f && springs[2].abs() < 1e-6 * f);
        assert!(r.support_reactions[1].iter().all(|v| v.abs() < 1e-6 * f));
        balance(&r, f);
    }
}

/// An elastic support holds the part only along its face normals: on the end alone the
/// bar can still slide in Y and Z and spin about X, which the check before solving
/// names. Zero stiffness is refused.
#[test]
fn elastic_support_alone_leaves_the_sideways_motions_free() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [4, 1, 1], false, 0.0);
    let loads = [force("Pull", PART, &[X1], [1.0, 0.0, 0.0])];
    let err = run(&mesh, &[], &[elastic("Springs", &[X0], 10.0)], &loads).unwrap_err();
    assert_eq!(
        err.to_string(),
        "The part can slide in Y, slide in Z and spin about X \u{2014} add a fixture or roller."
    );
    let err = run(&mesh, &[], &[elastic("Springs", &[X0], 0.0)], &loads).unwrap_err();
    assert!(err.to_string().contains("stiffness above zero"), "{err}");
}

/// Plane strain constants: λ = E ν / ((1 + ν)(1 − 2ν)), μ = E / (2 (1 + ν)).
fn lame_constants() -> (f64, f64) {
    (
        E * NU / ((1.0 + NU) * (1.0 - 2.0 * NU)),
        E / (2.0 * (1.0 + NU)),
    )
}

/// Thick ring in torsion held by a hinge in its bore. Tube r = 10 to 20 mm, 10 mm long,
/// outside fixed, both ends on rollers, hinge on the bore, torque T = 100 000 N·mm about
/// Z applied to the bore.
///
/// Closed form (derived here; the general solution of circumferential shear of a ring,
/// Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., the rotating-disc / ring
/// problems — section to be checked): u_θ = A r + B / r, u_r = u_z = 0, with the only
/// stress τ_rθ = μ (du_θ/dr − u_θ/r) = −2 μ B / r². Check by substitution: equilibrium
/// dτ/dr + 2τ/r = 4μB/r³ − 4μB/r³ = 0; the torque on any circle τ · 2πr · h · r =
/// −4πμBh is the same at every r. Boundary conditions: u_θ(b) = 0 gives A = −B/b²; the
/// bore carries the torque, τ_rθ(a) = −T/(2π a² h) (traction T r/J on the surface with
/// normal −e_r, J = 2π a³ h), so B = T / (4π μ h). Bore movement u_θ(a) =
/// B (1/a − a/b²) = 7.7588e-4 mm. The hinge's conditions (u_r = u_z = 0 on the bore,
/// u_θ free) and the end rollers (u_z = 0, no shear) are those of this solution, so the
/// 3D problem has it exactly. A hinge that wrongly held the turn would give 0.
///
/// Tet10 within 1 % (issue). The bore points move only round the axis.
#[test]
fn hinge_lets_the_bore_turn() {
    let (a, b, h, t) = (10.0, 20.0, 10.0, 100_000.0);
    let (_, mu) = lame_constants();
    let bb = t / (4.0 * PI * mu * h);
    let want = bb * (1.0 / a - a / (b * b));
    let mesh = tube_mesh(a, b, h, 360.0, [4, 48, 2], true);
    let faces = tube_faces(a, b);
    let fixtures = [
        support("Pin", PART, &[FaceId(1)], FixtureKind::Hinge),
        support("Rim", PART, &[FaceId(2)], FixtureKind::Fixed),
        support("Ends", PART, &[FaceId(5), FaceId(6)], FixtureKind::Roller),
    ];
    let loads = [torque("Turn", &[FaceId(1)], t)];
    let r = run(&mesh, &faces, &fixtures, &loads).unwrap();
    let p = nearest(&mesh, [a, 0.0, h / 2.0]);
    let got = r.displacement[p][1];
    let err = rel(got, want);
    println!(
        "hinge torsion Tet10: bore u_theta = {got:.6e} mm (expected {want:.6e} mm), error {:.3} %",
        100.0 * err
    );
    assert!(err < 0.01, "bore turn error {err}");
    // Every bore node: no radial and no axial movement (to round-off).
    let mut bore: Vec<usize> = (0..mesh.nodes.len())
        .filter(|&i| {
            let q = mesh.nodes[i];
            ((q[0] * q[0] + q[1] * q[1]).sqrt() - a).abs() < 1e-9
        })
        .collect();
    bore.sort_unstable();
    assert!(!bore.is_empty());
    for &i in &bore {
        let (q, u) = (mesh.nodes[i], r.displacement[i]);
        let ur = (u[0] * q[0] + u[1] * q[1]) / a;
        assert!(ur.abs() < 1e-12 && u[2].abs() < 1e-12, "{u:?}");
    }
    balance(&r, t / a);
}

/// The same tube with nothing but the hinge: it can turn about the hinge axis, and the
/// check before solving says so in the words of the issue. A hinge on a flat face, or on
/// cylinders on two axes, is refused.
#[test]
fn hinge_alone_can_turn() {
    let (a, b, h) = (10.0, 20.0, 10.0);
    let mesh = tube_mesh(a, b, h, 360.0, [1, 12, 1], false);
    let faces = tube_faces(a, b);
    let loads = [torque("Turn", &[FaceId(2)], 1.0)];
    let pin = [support("Pin", PART, &[FaceId(1)], FixtureKind::Hinge)];
    let err = run(&mesh, &faces, &pin, &loads).unwrap_err();
    assert_eq!(
        err.to_string(),
        "The part can turn about the hinge axis \u{2014} add a fixture or load path to stop it."
    );
    // With end rollers as well the turn is still the only free motion.
    let both = [
        pin[0].clone(),
        support("Ends", PART, &[FaceId(5)], FixtureKind::Roller),
    ];
    let err = run(&mesh, &faces, &both, &loads).unwrap_err();
    assert!(
        err.to_string().contains("turn about the hinge axis"),
        "{err}"
    );

    let flat = [support("Pin", PART, &[FaceId(5)], FixtureKind::Hinge)];
    let err = run(&mesh, &faces, &flat, &loads).unwrap_err();
    assert!(
        err.to_string()
            .starts_with("A hinge needs round faces (cylinders)."),
        "{err}"
    );
    let mut skew = faces.clone();
    skew[1].axis = Some(Axis {
        origin: Vec3::new(1.0, 0.0, 0.0),
        direction: Vec3::new(0.0, 0.0, 1.0),
    });
    let two = [support(
        "Pin",
        PART,
        &[FaceId(1), FaceId(2)],
        FixtureKind::Hinge,
    )];
    let err = run(&mesh, &skew, &two, &loads).unwrap_err();
    assert!(err.to_string().contains("not on one axis"), "{err}");
}

/// Quarter of a thick tube pressed from outside, held by a hinge in its bore. Tube r =
/// 10 to 20 mm, 10 mm long; rollers on the two cut planes (θ = 0, 90°) and on both
/// ends; hinge on the bore; pressure p = 100 MPa on the outside.
///
/// Closed form (plane strain, derived here): u_r = C₁ r + C₂ / r (the general radially
/// symmetric solution, Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., thick
/// cylinder — section to be checked), with σ_r = 2(λ+μ)C₁ − 2μ C₂/r² and
/// σ_θ = 2(λ+μ)C₁ + 2μ C₂/r². Check by substitution: dσ_r/dr + (σ_r − σ_θ)/r =
/// 4μC₂/r³ − 4μC₂/r³ = 0. The hinge holds u_r(a) = 0, so C₂ = −C₁ a²; σ_r(b) = −p gives
/// C₁ = −p / (2(λ+μ) + 2μ a²/b²). Outside movement u_r(b) = C₁ (b − a²/b) =
/// −3.5455e-3 mm; hoop stress at the bore σ_θ(a) = 2λC₁ = −54.545 MPa. The rollers and
/// the hinge's free turn match the solution's u_z = 0, u_θ = 0 and zero shear, so the 3D
/// problem has it exactly. A hinge that left the bore free radially would give a
/// different answer (the same formulas with σ_r(a) = 0 give u_r(b) = −1.127e-2 mm).
///
/// Tet10: displacement within 1 %, stress within 3 % (fine-mesh bands of
/// docs/BENCHMARKS.md).
#[test]
fn hinge_holds_the_bore_radially() {
    let (a, b, h, p) = (10.0, 20.0, 10.0, 100.0);
    let (lambda, mu) = lame_constants();
    let c1 = -p / (2.0 * (lambda + mu) + 2.0 * mu * a * a / (b * b));
    let want_u = c1 * (b - a * a / b);
    let want_hoop = 2.0 * lambda * c1;
    let mesh = tube_mesh(a, b, h, 90.0, [6, 12, 2], true);
    let faces = tube_faces(a, b);
    let fixtures = [
        support("Pin", PART, &[FaceId(1)], FixtureKind::Hinge),
        support(
            "Symmetry",
            PART,
            &[FaceId(3), FaceId(4), FaceId(5), FaceId(6)],
            FixtureKind::Roller,
        ),
    ];
    let loads = [Load {
        id: LoadId(4),
        name: "Squeeze".into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: vec![FaceId(2)],
        },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(p),
        },
    }];
    let r = run(&mesh, &faces, &fixtures, &loads).unwrap();
    let outside = nearest(&mesh, [b, 0.0, h / 2.0]);
    let bore = nearest(&mesh, [a, 0.0, h / 2.0]);
    let err_u = rel(r.displacement[outside][0], want_u);
    let err_s = rel(r.stress[bore][1], want_hoop);
    println!(
        "hinge Lame Tet10: u_r(b) = {:.6e} mm (expected {want_u:.6e}), error {:.3} %; \
         hoop(a) = {:.3} MPa (expected {want_hoop:.3}), error {:.3} %",
        r.displacement[outside][0],
        100.0 * err_u,
        r.stress[bore][1],
        100.0 * err_s
    );
    assert!(err_u < 0.01, "displacement error {err_u}");
    assert!(err_s < 0.03, "stress error {err_s}");
    balance(&r, p * b * h);
}

/// A face picked twice for an elastic support counts once (same answer as above).
#[test]
fn a_face_picked_twice_counts_once() {
    let (f, k, a, l) = (10_000.0, 2000.0, 100.0, 100.0);
    let want = f / (k * a) + f * l / (E * a);
    let mesh = box_mesh([l, 10.0, 10.0], [4, 1, 1], false, 0.0);
    let fixtures = [
        elastic("Springs", &[X0, X0], k),
        support("Slides", PART, &[Y0, Z0], FixtureKind::Roller),
    ];
    let loads = [force("Pull", PART, &[X1], [f, 0.0, 0.0])];
    let r = run(&mesh, &[], &fixtures, &loads).unwrap();
    let tip = nearest(&mesh, [l, 5.0, 5.0]);
    assert!(rel(r.displacement[tip][0], want) < 1e-6);
}
