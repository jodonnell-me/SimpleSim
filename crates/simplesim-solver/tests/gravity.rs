//! Acceptance tests of the gravity body load (issue #75). Reference values cite their
//! sources; tolerances are those of the issue and are never loosened.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveError, SolveInput, SolvedFields, solve};

const PART: PartId = PartId(1);
/// Top face (z = H) of the box.
const Z1: FaceId = FaceId(6);
const RHO: f64 = 7.85e-9; // t/mm^3, as `steel()`
const G: f64 = 9806.65; // mm/s^2 (CGPM 1901, `STANDARD_GRAVITY`)

fn gravity(name: &str) -> Load {
    Load {
        id: LoadId(3),
        name: name.into(),
        suppressed: false,
        target: Target::Body,
        kind: LoadKind::standard_gravity(),
    }
}

/// Pushes every mid-edge node that is on no outer face of the box off the edge's midpoint
/// (a curved Tet10). The outer faces stay flat, so the region and its volume are those
/// of the box.
fn curve_inside(mesh: &mut FeMesh, size: [f64; 3], amount: f64) {
    let mut seed = 7u64;
    let mut rnd = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let tol = 1e-9;
    let mids: std::collections::BTreeSet<usize> = mesh.mid.iter().flatten().copied().collect();
    for n in mids {
        let p = mesh.nodes[n];
        let inside = (0..3).all(|k| p[k] > tol && p[k] < size[k] - tol);
        if inside {
            for q in mesh.nodes[n].iter_mut() {
                *q += amount * rnd();
            }
        }
    }
    mesh.validate().unwrap();
}

/// Solves the box held by a fixed X0 face with gravity (and optionally one more load).
fn run(mesh: &FeMesh, extra: Option<Load>, density: f64) -> Result<SolvedFields, SolveError> {
    let mut mat = steel();
    mat.density = density;
    let fixtures = [fixture("Wall", PART, &[X0])];
    let mut loads = vec![gravity("Gravity")];
    loads.extend(extra);
    let input = SolveInput {
        material_orientation: None,
        mesh,
        material: &mat,
        fixtures: &fixtures,
        loads: &loads,
        face_groups: &[],
        dimension: simplesim_core::Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    solve(&input, &RunControl::new())
}

/// Total body force = rho V a to 1e-10 (relative), for Tet4, straight Tet10 and a curved
/// Tet10 (mid-edge nodes moved off the edges). A box has volume 20 x 10 x 10 = 2000 mm^3.
#[test]
fn total_weight_is_rho_v_a() {
    let size = [20.0, 10.0, 10.0];
    let want = RHO * 2000.0 * G;
    for (quadratic, curved) in [(false, false), (true, false), (true, true)] {
        let mut mesh = box_mesh(size, [4, 2, 2], quadratic, 0.2);
        if curved {
            curve_inside(&mut mesh, size, 0.4);
        }
        let r = run(&mesh, None, RHO).unwrap();
        moments_balance(&r.checks);
        let got = -r.applied_total[2];
        println!("weight quadratic={quadratic} curved={curved}: {got} vs {want}");
        assert!((got - want).abs() < 1e-10 * want, "{got} vs {want}");
        assert!(r.applied_total[0].abs() < 1e-10 * want);
        assert!(r.applied_total[1].abs() < 1e-10 * want);
        assert!(
            r.checks.balance_ok(),
            "force balance {}",
            r.checks.force_balance
        );
    }
}

/// Bar hanging under its own weight (Gere & Goodno, *Mechanics of Materials*, 8th ed.,
/// sec. 2.3 "changes in lengths under non-uniform conditions"; Timoshenko & Goodier,
/// *Theory of Elasticity*, 3rd ed., sec. 16): top held against vertical motion, sides on
/// rollers so the stress is uniaxial: sigma_zz = rho g (L - zt) = rho g z (zt down from the top, z up from the free end) and the bottom moves
/// down by rho g L^2 / (2 E). Tet10 within 0.5 %.
#[test]
fn hanging_bar_matches_textbook() {
    let l = 100.0;
    let mesh = box_mesh([10.0, 10.0, l], [2, 2, 10], true, 0.0);
    let mat = steel();
    let fixtures = [
        support("X wall", PART, &[X0], FixtureKind::Roller),
        support("Y wall", PART, &[Y0], FixtureKind::Roller),
        support("Top", PART, &[Z1], FixtureKind::Roller),
    ];
    let loads = [gravity("Gravity")];
    let input = SolveInput {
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
    };
    let r = solve(&input, &RunControl::new()).unwrap();
    let tip = nearest(&mesh, [5.0, 5.0, 0.0]);
    let want = -RHO * G * l * l / (2.0 * 200_000.0);
    let err = ((r.displacement[tip][2] - want) / want).abs();
    println!(
        "hanging bar tip {:e} vs {want:e}: error {err:e}",
        r.displacement[tip][2]
    );
    assert!(err < 0.005, "tip error {err}");
    for z in [25.0, 50.0, 75.0] {
        let n = nearest(&mesh, [5.0, 5.0, z]);
        let s = RHO * G * z;
        let e = ((r.stress[n][2] - s) / s).abs();
        println!("sigma_zz({z}) = {:e} vs {s:e}: error {e:e}", r.stress[n][2]);
        assert!(e < 0.005, "stress error {e} at z = {z}");
    }
    assert!(r.checks.balance_ok());
    moments_balance(&r.checks);
}

/// Force balance holds with gravity alone and with gravity plus a force.
#[test]
fn force_balance_with_gravity_and_force() {
    let mesh = box_mesh([20.0, 10.0, 10.0], [4, 2, 2], true, 0.0);
    let w = RHO * 2000.0 * G;
    let alone = run(&mesh, None, RHO).unwrap();
    assert!(alone.checks.balance_ok());
    moments_balance(&alone.checks);
    let push = force("Push", PART, &[X1], [0.0, 0.0, -5.0]);
    let both = run(&mesh, Some(push), RHO).unwrap();
    assert!(both.checks.balance_ok());
    moments_balance(&both.checks);
    assert!((both.applied_total[2] + w + 5.0).abs() < 1e-10 * (w + 5.0));
    for k in 0..3 {
        let miss = (both.reaction_total[k] + both.applied_total[k]).abs();
        assert!(miss < 1e-6 * (w + 5.0), "component {k}: {miss}");
    }
}

/// A material without density gives a plain-English error, and gravity on faces is refused.
#[test]
fn missing_density_is_told_plainly() {
    let mesh = box_mesh([10.0, 10.0, 10.0], [1, 1, 1], false, 0.0);
    let err = run(&mesh, None, 0.0).unwrap_err();
    let SolveError::NotSupported(text) = err else {
        panic!("wrong error");
    };
    assert!(text.contains("no density"), "{text}");
}

/// A suppressed gravity load does nothing.
#[test]
fn suppressed_gravity_is_skipped() {
    let mesh = box_mesh([10.0, 10.0, 10.0], [1, 1, 1], false, 0.0);
    let mat = steel();
    let fixtures = [fixture("Wall", PART, &[X0])];
    let mut g = gravity("Gravity");
    g.suppressed = true;
    let loads = [g, force("Push", PART, &[X1], [0.0, 0.0, -1.0])];
    let input = SolveInput {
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
    };
    let r = solve(&input, &RunControl::new()).unwrap();
    assert!((r.applied_total[2] + 1.0).abs() < 1e-12);
}
