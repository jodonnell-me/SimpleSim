//! Acceptance tests of the cylindrical fixture and of local coordinate systems in
//! fixtures, loads and results (issue #301). Meshes are built in code (no Gmsh); every
//! model is turned by a general rotation R so that no direction lines up with a world
//! axis, and the results are read in the coordinate system that follows the part, with
//! `simplesim_core::result_components::component_in` (the path the app and the report
//! use).
//!
//! References:
//! - Lamé thick cylinder (Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., thick
//!   cylinder, §33 per the issue; Roark's *Formulas for Stress and Strain*, 8th ed.,
//!   Table 13.5 — section and table numbers to be checked). With A = p a²/(b² − a²) and
//!   B = A b²: σ_r = A − B/r², σ_θ = A + B/r², and with the ends held (ε_z = 0, plane
//!   strain) u_r = (1 + ν)/E ((1 − 2ν) A r + B/r). The tests also check by substitution
//!   that these satisfy equilibrium and the boundary conditions, so no number is taken
//!   from memory.
//! - Ring shear (the circumferential shear solution u_θ = C r + D / r, same book; derived
//!   and checked by substitution in `hinge_elastic.rs`).
//! - Rotated axes: a linear elastic problem turned by R has the solution turned by R
//!   (u' = R u, σ' = R σ Rᵀ), exactly; the finite element equations are turned the same
//!   way, so the two solves agree to round-off.
//!
//! Tolerances: Tet10 fine-mesh bands of docs/BENCHMARKS.md (displacement 1 %, stress
//! 3 %); exact relations (a held direction, a turned copy, statics) to round-off.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::*;
use simplesim_core::coords::Frame;
use simplesim_core::report::{Component, ComponentQuantity};
use simplesim_core::result_components::component_in;
use simplesim_core::run::{FeMesh, RunControl, RunResults, SolveChecks};
use simplesim_core::*;
use simplesim_solver::{SolveError, SolveInput, SolvedFields, solve};
use std::f64::consts::PI;
use std::sync::Arc;

const PART: PartId = PartId(1);
const E: f64 = 200_000.0;
const NU: f64 = 0.3;
const CS: CsId = CsId(7);

fn run(
    mesh: &FeMesh,
    faces: &[Face],
    systems: &[CoordinateSystem],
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
            coordinate_systems: systems,
        },
        &RunControl::new(),
    )
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

/// A general rotation (no axis lines up with a world axis).
fn turn() -> Mat3 {
    mat_mul(&rot_z(25.0), &mat_mul(&rot_x(40.0), &rot_z(-15.0)))
}

fn v3(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0], p[1], p[2])
}

/// The frame whose axes are the columns of `r` (the world axes turned by `r`).
fn frame_of(r: &Mat3) -> Frame {
    let col = |j: usize| v3([r[0][j], r[1][j], r[2][j]]);
    Frame {
        origin: Vec3::new(0.0, 0.0, 0.0),
        x: col(0),
        y: col(1),
        z: col(2),
    }
}

fn system(frame: Frame) -> CoordinateSystem {
    CoordinateSystem {
        id: CS,
        name: "Turned".into(),
        definition: CsDefinition::Typed {
            origin: frame.origin,
            angles_deg: [0.0; 3],
        },
        frame,
    }
}

/// [`tube_faces`] with the round faces' axis turned by `r`.
fn turned_tube_faces(a: f64, b: f64, r: &Mat3) -> Vec<Face> {
    let mut faces = tube_faces(a, b);
    for f in faces.iter_mut() {
        if let Some(axis) = f.axis.as_mut() {
            axis.direction = v3(mat_vec(r, axis.direction.to_array()));
        }
    }
    faces
}

/// The solve as run results, so the result components are read the way the app reads
/// them.
fn as_results(mesh: &FeMesh, s: &SolvedFields) -> RunResults {
    RunResults {
        study: StudyId(1),
        dimension: Dimension::Solid3d,
        inputs_hash: String::new(),
        mesh: Arc::new(mesh.clone()),
        displacement: s.displacement.clone(),
        stress: s.stress.clone(),
        von_mises: s.von_mises.clone(),
        strain: s.strain.clone(),
        reactions: Vec::new(),
        yield_strength: None,
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: s.reaction_total,
        applied_total: s.applied_total,
        checks: SolveChecks::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
    }
}

fn comp(
    res: &RunResults,
    frame: &Frame,
    quantity: ComponentQuantity,
    component: Component,
) -> Vec<f64> {
    let rc = ResultComponent {
        quantity,
        component,
        system: Some(CS),
    };
    component_in(res, &rc, frame).unwrap()
}

fn cylindrical(radial: Movement, tangential: Movement, axial: Movement) -> FixtureKind {
    FixtureKind::Cylindrical {
        radial,
        tangential,
        axial,
    }
}

fn pressure(name: &str, face: FaceId, p: f64) -> Load {
    Load {
        id: LoadId(4),
        name: name.into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: vec![face],
        },
        kind: LoadKind::Pressure {
            value: Magnitude::Value(p),
        },
    }
}

/// Lamé with ε_z = 0: (σ_r, σ_θ, u_r) at radius r for bore pressure p (see the module
/// documentation).
fn lame(p: f64, a: f64, b: f64, r: f64) -> (f64, f64, f64) {
    let aa = p * a * a / (b * b - a * a);
    let bb = aa * b * b;
    (
        aa - bb / (r * r),
        aa + bb / (r * r),
        (1.0 + NU) / E * ((1.0 - 2.0 * NU) * aa * r + bb / r),
    )
}

/// The Lamé formulas satisfy equilibrium dσ_r/dr + (σ_r − σ_θ)/r = 0, σ_r(a) = −p,
/// σ_r(b) = 0, and plane strain compatibility: u_r/r = ε_θ = ((1 − ν²) σ_θ − ν (1 + ν)
/// σ_r)/E (checked here by substitution, so the reference values below need no book).
#[test]
fn lame_formulas_check_by_substitution() {
    let (p, a, b) = (100.0, 10.0, 20.0);
    assert!((lame(p, a, b, a).0 + p).abs() < 1e-12);
    assert!(lame(p, a, b, b).0.abs() < 1e-12);
    for r in [a, 12.5, 15.0, b] {
        let d = 1e-4;
        let dsr = (lame(p, a, b, r + d).0 - lame(p, a, b, r - d).0) / (2.0 * d);
        let (sr, st, ur) = lame(p, a, b, r);
        assert!((dsr + (sr - st) / r).abs() < 1e-6 * p / r);
        let eps_t = ((1.0 - NU * NU) * st - NU * (1.0 + NU) * sr) / E;
        assert!((ur / r - eps_t).abs() < 1e-15, "{ur} {eps_t}");
    }
    // The values quoted in the test documentation.
    let (_, st, ur) = lame(p, a, b, a);
    assert!((st - 166.6667).abs() < 1e-4 && (ur - 9.5333e-3).abs() < 1e-7);
    assert!((lame(p, a, b, 15.0).0 + 25.9259).abs() < 1e-4);
}

/// **Lamé thick cylinder in 3D, held by a cylindrical fixture.** A whole tube r = 10 to
/// 20 mm, 10 mm long, turned by R; bore pressure p = 100 MPa; rollers on both ends
/// (ε_z = 0); the outside on a cylindrical fixture that holds only the turn round the
/// axis (radial and axial free). Nothing else holds the tube: the fixture's tangential
/// condition stops the turn about the axis and the two sideways slides, and the exact
/// solution has u_θ = 0, so the 3D problem has the Lamé solution exactly.
///
/// Read in the coordinate system that follows the tube (Z = the turned axis): hoop stress
/// at the bore σ_θ(a) = p (b² + a²)/(b² − a²) = 166.667 MPa, radial stress at mid-wall
/// σ_r(15) = −25.926 MPa (stress band 3 %), bore movement u_r(a) = 9.5333e-3 mm
/// (displacement band 1 %). Every outside node has no tangential movement (to round-off).
#[test]
fn lame_tube_held_by_a_cylindrical_fixture() {
    let (a, b, h, p) = (10.0, 20.0, 10.0, 100.0);
    let r = turn();
    let mut mesh = tube_mesh(a, b, h, 360.0, [8, 48, 2], true);
    rotate_mesh(&mut mesh, &r);
    let faces = turned_tube_faces(a, b, &r);
    let frame = frame_of(&r);
    let fixtures = [
        support("Ends", PART, &[FaceId(5), FaceId(6)], FixtureKind::Roller),
        support(
            "Turn stop",
            PART,
            &[FaceId(2)],
            cylindrical(Movement::Free, Movement::Fixed, Movement::Free),
        ),
    ];
    let loads = [pressure("Bore pressure", FaceId(1), p)];
    let s = run(&mesh, &faces, &[], &fixtures, &loads).unwrap();
    let res = as_results(&mesh, &s);
    let hoop = comp(&res, &frame, ComponentQuantity::Stress, Component::Hoop);
    let radial = comp(&res, &frame, ComponentQuantity::Stress, Component::Radial);
    let ur = comp(
        &res,
        &frame,
        ComponentQuantity::Displacement,
        Component::Radial,
    );
    let ut = comp(
        &res,
        &frame,
        ComponentQuantity::Displacement,
        Component::Hoop,
    );

    let bore = nearest(&mesh, mat_vec(&r, [a, 0.0, h / 2.0]));
    let mid = nearest(&mesh, mat_vec(&r, [15.0, 0.0, h / 2.0]));
    let (_, want_hoop, want_u) = lame(p, a, b, a);
    let (want_sr, _, _) = lame(p, a, b, 15.0);
    let (e_h, e_r, e_u) = (
        rel(hoop[bore], want_hoop),
        rel(radial[mid], want_sr),
        rel(ur[bore], want_u),
    );
    println!(
        "cylindrical Lame Tet10: hoop(a) = {:.4} MPa (Lame {want_hoop:.4}), {:.3} %; \
         radial(15) = {:.4} MPa (Lame {want_sr:.4}), {:.3} %; u_r(a) = {:.6e} mm \
         (Lame {want_u:.6e}), {:.4} %",
        hoop[bore],
        100.0 * e_h,
        radial[mid],
        100.0 * e_r,
        ur[bore],
        100.0 * e_u
    );
    assert!(e_h < 0.03, "hoop stress error {e_h}");
    assert!(e_r < 0.03, "radial stress error {e_r}");
    assert!(e_u < 0.01, "bore movement error {e_u}");
    // The held direction is exact at every outside node.
    for (i, q) in mesh.nodes.iter().enumerate() {
        let l = frame.to_local(v3(*q));
        if (l.x.hypot(l.y) - b).abs() < 1e-9 {
            assert!(ut[i].abs() < 1e-12 * want_u, "node {i}: u_theta {}", ut[i]);
        }
    }
    // Statics: no load turns the tube, so the fixture carries no moment about the axis;
    // the pressure is self-balanced, so the outside's radial reaction sums to almost
    // nothing too (its nodes only hold the turn).
    let own = s.support_own[1].unwrap();
    assert!(own[1].abs() < 1e-6 * p * a * a * h, "torque {own:?}");
    assert!(s.support_own[0].is_none());
    moments_balance(&s.checks);
}

/// **Lamé sector with a given radial movement.** A 90° sector of the same tube, turned
/// by R; rollers on the two cut planes (symmetry) and on both ends (ε_z = 0); the bore on
/// a cylindrical fixture with a given radial movement δ = 0.01 mm (round the axis and
/// along it free); the outside free. This is Lamé with the bore pressure p* that moves
/// the bore by δ: p* = δ / (u_r(a) per unit pressure) = 104.895 MPa, so σ_θ(a) =
/// p* (b² + a²)/(b² − a²) = 174.825 MPa and σ_r(15) = −27.195 MPa (stress band 3 %).
/// Every bore node moves outwards by exactly δ (to round-off), and the fixture's radial
/// reaction is the pressure it applies, p* a (π/2) h = 16 477 N (a force from the
/// stresses: stress band 3 %).
#[test]
fn lame_sector_with_a_given_radial_movement() {
    let (a, b, h, delta) = (10.0, 20.0, 10.0, 0.01);
    let r = turn();
    let mut mesh = tube_mesh(a, b, h, 90.0, [8, 12, 2], true);
    rotate_mesh(&mut mesh, &r);
    let faces = turned_tube_faces(a, b, &r);
    let frame = frame_of(&r);
    let fixtures = [
        support(
            "Bore",
            PART,
            &[FaceId(1)],
            cylindrical(
                Movement::Given { value: delta },
                Movement::Free,
                Movement::Free,
            ),
        ),
        support(
            "Symmetry",
            PART,
            &[FaceId(3), FaceId(4), FaceId(5), FaceId(6)],
            FixtureKind::Roller,
        ),
    ];
    let s = run(&mesh, &faces, &[], &fixtures, &[]).unwrap();
    let res = as_results(&mesh, &s);
    let hoop = comp(&res, &frame, ComponentQuantity::Stress, Component::Hoop);
    let radial = comp(&res, &frame, ComponentQuantity::Stress, Component::Radial);
    let ur = comp(
        &res,
        &frame,
        ComponentQuantity::Displacement,
        Component::Radial,
    );

    let p_star = delta / lame(1.0, a, b, a).2;
    let (_, want_hoop, _) = lame(p_star, a, b, a);
    let (want_sr, _, _) = lame(p_star, a, b, 15.0);
    // At 45°, away from the cut planes.
    let c45 = 0.5_f64.sqrt();
    let bore = nearest(&mesh, mat_vec(&r, [a * c45, a * c45, h / 2.0]));
    let mid = nearest(&mesh, mat_vec(&r, [15.0 * c45, 15.0 * c45, h / 2.0]));
    let want_force = p_star * a * PI / 2.0 * h;
    let own = s.support_own[0].unwrap();
    let (e_h, e_r, e_f) = (
        rel(hoop[bore], want_hoop),
        rel(radial[mid], want_sr),
        rel(own[0], want_force),
    );
    println!(
        "cylindrical given radial Tet10: p* = {p_star:.4} MPa; hoop(a) = {:.4} MPa (Lame \
         {want_hoop:.4}), {:.3} %; radial(15) = {:.4} MPa (Lame {want_sr:.4}), {:.3} %; \
         radial reaction {:.2} N (p* a pi/2 h = {want_force:.2}), {:.3} %",
        hoop[bore],
        100.0 * e_h,
        radial[mid],
        100.0 * e_r,
        own[0],
        100.0 * e_f
    );
    assert!(e_h < 0.03, "hoop stress error {e_h}");
    assert!(e_r < 0.03, "radial stress error {e_r}");
    assert!(e_f < 0.03, "radial reaction error {e_f}");
    let mut n_bore = 0;
    for (i, q) in mesh.nodes.iter().enumerate() {
        let l = frame.to_local(v3(*q));
        if (l.x.hypot(l.y) - a).abs() < 1e-9 {
            n_bore += 1;
            assert!((ur[i] - delta).abs() < 1e-12 * delta, "node {i}: {}", ur[i]);
        }
    }
    assert!(n_bore > 20);
    // No load: reactions balance among themselves; nothing turns about the axis.
    for k in 0..3 {
        assert!(
            s.reaction_total[k].abs() < 1e-8 * want_force,
            "{:?}",
            s.reaction_total
        );
    }
    assert!(own[1].abs() < 1e-8 * want_force * a, "torque {own:?}");
}

/// **Given turn round the axis.** A whole tube r = 10 to 20 mm, 10 mm long, turned by R;
/// the outside fixed, both ends on rollers; the bore on a cylindrical fixture held
/// radially and axially and turned by θ = 0.005° round the axis. Every bore node moves
/// by the arc θ a along the hoop direction (the small-displacement rigid turn) and not
/// radially or axially (to round-off). Ring shear: u_θ = C r + D / r with u_θ(b) = 0 and
/// u_θ(a) = θ a gives D = θ a / (1/a − a/b²); the torque on the bore is T = 4π μ h D
/// (`hinge_elastic.rs` derives these by substitution) = 1.1247e5 N·mm. The fixture's
/// moment about its axis, read from its reaction in its own directions, matches T
/// (a force resultant: stress band 3 %) and is balanced exactly by the outside's.
#[test]
fn bore_turned_by_a_given_angle() {
    let (a, b, h, theta_deg) = (10.0, 20.0, 10.0, 0.005);
    let r = turn();
    let mut mesh = tube_mesh(a, b, h, 360.0, [4, 48, 2], true);
    rotate_mesh(&mut mesh, &r);
    let faces = turned_tube_faces(a, b, &r);
    let frame = frame_of(&r);
    let fixtures = [
        support(
            "Bore",
            PART,
            &[FaceId(1)],
            cylindrical(
                Movement::Fixed,
                Movement::Given { value: theta_deg },
                Movement::Fixed,
            ),
        ),
        support("Rim", PART, &[FaceId(2)], FixtureKind::Fixed),
        support("Ends", PART, &[FaceId(5), FaceId(6)], FixtureKind::Roller),
    ];
    let s = run(&mesh, &faces, &[], &fixtures, &[]).unwrap();
    let res = as_results(&mesh, &s);
    let ur = comp(
        &res,
        &frame,
        ComponentQuantity::Displacement,
        Component::Radial,
    );
    let ut = comp(
        &res,
        &frame,
        ComponentQuantity::Displacement,
        Component::Hoop,
    );
    let uz = comp(
        &res,
        &frame,
        ComponentQuantity::Displacement,
        Component::Axial,
    );
    let theta = theta_deg.to_radians();
    let arc = theta * a;
    for (i, q) in mesh.nodes.iter().enumerate() {
        let l = frame.to_local(v3(*q));
        if (l.x.hypot(l.y) - a).abs() < 1e-9 {
            assert!((ut[i] - arc).abs() < 1e-12 * arc, "node {i}: {}", ut[i]);
            assert!(ur[i].abs() < 1e-12 * arc && uz[i].abs() < 1e-12 * arc);
        }
    }
    let mu = E / (2.0 * (1.0 + NU));
    let d = arc / (1.0 / a - a / (b * b));
    let want_t = 4.0 * PI * mu * h * d;
    let own = s.support_own[0].unwrap();
    let err = rel(own[1], want_t);
    println!(
        "cylindrical given turn Tet10: bore torque {:.6e} N mm (ring shear {want_t:.6e}), \
         {:.3} %",
        own[1],
        100.0 * err
    );
    assert!(err < 0.03, "torque error {err}");
    // The outside's moment about the same axis balances it (statics, no load).
    let axis = frame.z.to_array();
    let rim_m: f64 = (0..3).map(|k| s.support_moments[1][k] * axis[k]).sum();
    let ends_m: f64 = (0..3).map(|k| s.support_moments[2][k] * axis[k]).sum();
    assert!(
        (own[1] + rim_m + ends_m).abs() < 1e-8 * want_t,
        "{} {rim_m} {ends_m}",
        own[1]
    );
    // The world moment of the bore fixture about the axis (through the origin) is the
    // same number.
    let bore_m: f64 = (0..3).map(|k| s.support_moments[0][k] * axis[k]).sum();
    assert!((bore_m - own[1]).abs() < 1e-9 * want_t);
    // The exact solution has σ_rr = τ_rz = 0, so the bore's radial and axial reactions
    // are zero; the mesh gives about 1e-4 of T/a.
    println!(
        "bore radial {} N, axial {} N (scale T/a = {} N)",
        own[0],
        own[2],
        want_t / a
    );
    assert!(own[0].abs() < 1e-3 * want_t / a && own[2].abs() < 1e-3 * want_t / a);
}

/// **Rotated-axes check.** A 10 mm cube (Tet10, interior nodes moved) under a uniaxial
/// pull of 1000 N, held by set movements of zero on three faces (x = 0 along x, y = 0
/// along y, z = 0 along z): σ_xx = 10 MPa, a linear field the elements reproduce
/// exactly. The same cube turned by R, with the movements and the force given along a
/// local coordinate system turned by R, has the turned answer: R u = u', R σ Rᵀ = σ'
/// and the stress read along the local axes equals the world case, all to 1e-9; the
/// reactions in the system's axes equal the world case's reactions.
#[test]
fn rotated_axes_give_the_rotated_answer() {
    let f = 1000.0;
    let mesh = box_mesh([10.0, 10.0, 10.0], [3, 3, 3], true, 0.15);
    let r = turn();
    let mut turned = mesh.clone();
    rotate_mesh(&mut turned, &r);
    let frame = frame_of(&r);
    let systems = [system(frame)];
    let set = |name: &str, face: FaceId, k: usize, system: Option<CsId>| {
        let mut v = [None; 3];
        v[k] = Some(0.0);
        support(
            name,
            PART,
            &[face],
            FixtureKind::Displacement {
                x: v[0],
                y: v[1],
                z: v[2],
                system,
            },
        )
    };
    let fixtures = |system: Option<CsId>| {
        vec![
            set("X0", X0, 0, system),
            set("Y0", FaceId(3), 1, system),
            set("Z0", Z0, 2, system),
        ]
    };
    let pull = |system: Option<CsId>| {
        let mut l = force("Pull", PART, &[X1], [f, 0.0, 0.0]);
        if let LoadKind::Force {
            direction: ForceDirection::Vector { system: s, .. },
            ..
        } = &mut l.kind
        {
            *s = system;
        }
        l
    };
    let world = run(&mesh, &[], &[], &fixtures(None), &[pull(None)]).unwrap();
    let local = run(
        &turned,
        &[],
        &systems,
        &fixtures(Some(CS)),
        &[pull(Some(CS))],
    )
    .unwrap();

    let sigma = f / 100.0;
    let umax = world
        .displacement
        .iter()
        .map(|u| dot3(*u, *u).sqrt())
        .fold(0.0, f64::max);
    let mut worst_s: f64 = 0.0;
    let mut worst_u: f64 = 0.0;
    for i in 0..mesh.nodes.len() {
        // Uniaxial: σxx = F/A, the rest zero (exact for the elements).
        let s = world.stress[i];
        assert!((s[0] - sigma).abs() < 1e-9 * sigma, "{s:?}");
        for k in 1..6 {
            assert!(s[k].abs() < 1e-9 * sigma, "{s:?}");
        }
        // R u = u'.
        let ru = mat_vec(&r, world.displacement[i]);
        for k in 0..3 {
            worst_u = worst_u.max((ru[k] - local.displacement[i][k]).abs() / umax);
        }
        // R σ Rᵀ = σ'.
        let full = |t: [f64; 6]| [[t[0], t[3], t[5]], [t[3], t[1], t[4]], [t[5], t[4], t[2]]];
        let rs = mat_mul(&mat_mul(&r, &full(s)), &transpose(&r));
        let sl = full(local.stress[i]);
        for p in 0..3 {
            for q in 0..3 {
                worst_s = worst_s.max((rs[p][q] - sl[p][q]).abs() / sigma);
            }
        }
    }
    println!("rotated axes: largest difference u {worst_u:.2e}, sigma {worst_s:.2e} (relative)");
    assert!(worst_u < 1e-9 && worst_s < 1e-9);
    // Read along the local axes, the turned cube's stress is the world cube's.
    let res = as_results(&turned, &local);
    let comps = [
        Component::X,
        Component::Y,
        Component::Z,
        Component::Xy,
        Component::Yz,
        Component::Zx,
    ];
    for (k, c) in comps.into_iter().enumerate() {
        let v = comp(&res, &frame, ComponentQuantity::Stress, c);
        for i in 0..v.len() {
            assert!(
                (v[i] - world.stress[i][k]).abs() < 1e-9 * sigma,
                "{c:?} {i}"
            );
        }
    }
    let ux = comp(&res, &frame, ComponentQuantity::Displacement, Component::X);
    for i in 0..ux.len() {
        assert!((ux[i] - world.displacement[i][0]).abs() < 1e-9 * umax);
    }
    // Reactions in the system's axes: the world case's, to round-off; the world case has
    // no `own` reaction (its movements are along the world axes).
    for fx in 0..3 {
        let own = local.support_own[fx].unwrap();
        assert!(world.support_own[fx].is_none());
        for k in 0..3 {
            assert!(
                (own[k] - world.support_reactions[fx][k]).abs() < 1e-9 * f,
                "{fx}: {own:?} vs {:?}",
                world.support_reactions[fx]
            );
        }
    }
    assert!((local.support_own[0].unwrap()[0] + f).abs() < 1e-9 * f);
}

/// A force or set movement along a coordinate system that does not exist is refused in
/// plain words, never solved as something else. A cylindrical fixture on a flat face is
/// refused.
#[test]
fn missing_systems_and_flat_faces_are_refused() {
    let mesh = box_mesh([10.0, 10.0, 10.0], [1, 1, 1], false, 0.0);
    let mut l = force("Pull", PART, &[X1], [1.0, 0.0, 0.0]);
    if let LoadKind::Force {
        direction: ForceDirection::Vector { system, .. },
        ..
    } = &mut l.kind
    {
        *system = Some(CsId(99));
    }
    let fix = [fixture("Wall", PART, &[X0])];
    let e = run(&mesh, &[], &[], &fix, &[l]).unwrap_err();
    assert_eq!(
        e.to_string(),
        "'Pull' uses a coordinate system that no longer exists. Pick another one."
    );
    let set = [support(
        "Set",
        PART,
        &[X0],
        FixtureKind::Displacement {
            x: Some(0.0),
            y: Some(0.0),
            z: Some(0.0),
            system: Some(CsId(99)),
        },
    )];
    let e = run(
        &mesh,
        &[],
        &[],
        &set,
        &[force("Pull", PART, &[X1], [1.0, 0.0, 0.0])],
    )
    .unwrap_err();
    assert!(e.to_string().contains("no longer exists"), "{e}");

    let tube = tube_mesh(10.0, 20.0, 10.0, 90.0, [1, 2, 1], false);
    let faces = tube_faces(10.0, 20.0);
    let flat = [support(
        "Seat",
        PART,
        &[FaceId(5)],
        cylindrical(Movement::Fixed, Movement::Fixed, Movement::Fixed),
    )];
    let e = run(&tube, &faces, &[], &flat, &[pressure("P", FaceId(1), 1.0)]).unwrap_err();
    assert!(
        e.to_string()
            .starts_with("Cylindrical fixture 'Seat': It needs round faces"),
        "{e}"
    );
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
