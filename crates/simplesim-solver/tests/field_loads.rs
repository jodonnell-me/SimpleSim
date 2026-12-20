//! Acceptance tests of the loads of issue #300: pressure and force per area given by an
//! equation of position (3D faces, 2D edges, axisymmetric), and the centrifugal load
//! (3D, plane stress, plane strain, axisymmetric). Hand-built meshes, no Gmsh.
//!
//! Reference values:
//! - Resultants of a linearly varying load on a rectangle or a disc: elementary
//!   integrals, ∫ y dA, ∫ y² dA, ∫ r · 2πr dr (the resultant and moment of a
//!   distributed load: F. P. Beer, E. R. Johnston, *Vector Mechanics for Engineers:
//!   Statics*, "distributed loads" and "forces on submerged surfaces" — sections to be
//!   checked).
//! - Rotating disc of uniform thickness (solid, or with a central hole), plane stress:
//!   σr = (3 + ν)/8 · ρω² (b² + a² − a²b²/r² − r²),
//!   σθ = (3 + ν)/8 · ρω² (b² + a² + a²b²/r²) − (1 + 3ν)/8 · ρω² r²
//!   (S. P. Timoshenko, J. N. Goodier, *Theory of Elasticity*, 3rd ed., §32 "Rotating
//!   disks of uniform thickness" — formulas written from memory, to be checked against
//!   the book; [`disc_formulas_satisfy_elasticity`] checks they satisfy equilibrium,
//!   compatibility and the free edges). u = r (σθ − ν σr) / E (Hooke's law, ε_θ = u/r).
//!   Plane strain (a long cylinder with ε_z = 0, also the axisymmetric and 3D models
//!   with both ends on rollers): the same with E → E/(1 − ν²), ν → ν/(1 − ν).
//!
//! Tolerances: equation-load resultants are integrated exactly by the quadrature, so
//! they are checked to 1e-10 relative (round-off); the rotating disc uses the fine-mesh
//! benchmark bands of `docs/BENCHMARKS.md` (displacement 1 %, stress 3 %).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::*;
use simplesim_core::coords::{CoordinateSystem, CsDefinition, Frame};
use simplesim_core::run::{FeMesh, PlaneFrame, Point, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveError, SolveInput, SolvedFields, solve};
use std::collections::BTreeMap;
use std::f64::consts::PI;

const PART: PartId = PartId(1);
const RHO: f64 = 7.85e-9;
const E: f64 = 200_000.0;
const NU: f64 = 0.3;
const SECTION: SectionId = SectionId(1);
const S0: EdgeId = EdgeId(1);
const S1: EdgeId = EdgeId(2);
const T0: EdgeId = EdgeId(3);
const T1: EdgeId = EdgeId(4);

fn equation(text: &str) -> Magnitude {
    Magnitude::Equation {
        text: text.into(),
        system: None,
    }
}

fn face_load(name: &str, faces: &[FaceId], kind: LoadKind) -> Load {
    Load {
        id: LoadId(2),
        name: name.into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: faces.to_vec(),
        },
        kind,
    }
}

fn spin(rpm: f64, axis: SpinAxis, alpha: f64) -> Load {
    Load {
        id: LoadId(3),
        name: "Spin".into(),
        suppressed: false,
        target: Target::Body,
        kind: LoadKind::Centrifugal {
            rpm,
            axis,
            angular_acceleration: alpha,
        },
    }
}

fn global_z() -> SpinAxis {
    SpinAxis::Global { axis: PartAxis::Z }
}

fn solve3d(
    mesh: &FeMesh,
    fixtures: &[Fixture],
    loads: &[Load],
    faces: &[Face],
    systems: &[CoordinateSystem],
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

fn close(a: f64, b: f64, rel: f64, scale: f64) -> bool {
    (a - b).abs() <= rel * scale
}

/// ∫ y^p z^q over [0, ly] × [0, lz].
fn rect_moment(p: i32, q: i32, ly: f64, lz: f64) -> f64 {
    ly.powi(p + 1) / f64::from(p + 1) * lz.powi(q + 1) / f64::from(q + 1)
}

/// Linearly varying pressure p = 2 + 0.5 y − 0.3 z on the end face x = 20 of a
/// 20 × 10 × 10 box (outward normal +X), held at x = 0: the resultant is
/// F = −∫ p dA X̂ and the moment about the origin M = ∫ (20, y, z) × (−p, 0, 0) dA =
/// (0, −∫ z p dA, ∫ y p dA), elementary integrals (see the module notes). The nodal loads
/// add up to both to 1e-10 for Tet4, Tet10 and a distorted Tet10, and the solve's force
/// and moment balance hold.
#[test]
fn linear_pressure_gives_the_closed_form_force_and_moment() {
    let (ly, lz) = (10.0, 10.0);
    let int = |p, q| rect_moment(p, q, ly, lz);
    let force_x = -(2.0 * int(0, 0) + 0.5 * int(1, 0) - 0.3 * int(0, 1));
    let my = -(2.0 * int(0, 1) + 0.5 * int(1, 1) - 0.3 * int(0, 2));
    let mz = 2.0 * int(1, 0) + 0.5 * int(2, 0) - 0.3 * int(1, 1);
    // Hand values: F = −300 N, M_y = −1250 N·mm, M_z = 1916.67 N·mm.
    assert!((force_x + 300.0).abs() < 1e-9);
    assert!((my + 1250.0).abs() < 1e-9);
    assert!((mz - 5750.0 / 3.0).abs() < 1e-9);
    let mx_lever = 20.0; // the x of the face
    for (quadratic, distort) in [(false, 0.0), (true, 0.0), (true, 0.25)] {
        let mesh = box_mesh([20.0, ly, lz], [4, 2, 2], quadratic, distort);
        let loads = [face_load(
            "Tank",
            &[X1],
            LoadKind::Pressure {
                value: equation("2 + 0.5*y - 0.3*z"),
            },
        )];
        let r = solve3d(&mesh, &[fixture("Wall", PART, &[X0])], &loads, &[], &[]).unwrap();
        let scale = 300.0;
        assert!(close(r.applied_total[0], force_x, 1e-10, scale), "{r:?}");
        assert!(r.applied_total[1].abs() < 1e-10 * scale);
        assert!(r.applied_total[2].abs() < 1e-10 * scale);
        let m = r.applied_moment;
        let mscale = scale * mx_lever;
        assert!(m[0].abs() < 1e-10 * mscale, "{m:?}");
        assert!(close(m[1], my, 1e-10, mscale), "{m:?} vs {my}");
        assert!(close(m[2], mz, 1e-10, mscale), "{m:?} vs {mz}");
        assert!(r.checks.balance_ok(), "{}", r.checks.force_balance);
        moments_balance(&r.checks);
    }
}

/// A force per area along a fixed direction (here 45° in the XY plane) of size
/// q = 1 + 0.1 z on the same face: resultant d ∫ q dA = d (100 + 0.1 · 500), to 1e-10.
#[test]
fn force_per_area_along_a_direction() {
    let mesh = box_mesh([20.0, 10.0, 10.0], [4, 2, 2], true, 0.2);
    let loads = [face_load(
        "Wind",
        &[X1],
        LoadKind::ForcePerArea {
            value: equation("1 + 0.1*z"),
            direction: AreaDirection::Vector {
                direction: Vec3::new(3.0, 3.0, 0.0),
                system: None,
            },
        },
    )];
    let r = solve3d(&mesh, &[fixture("Wall", PART, &[X0])], &loads, &[], &[]).unwrap();
    let total = 100.0 + 0.1 * 500.0;
    let c = std::f64::consts::FRAC_1_SQRT_2 * total;
    assert!(close(r.applied_total[0], c, 1e-10, total), "{r:?}");
    assert!(close(r.applied_total[1], c, 1e-10, total));
    assert!(r.applied_total[2].abs() < 1e-10 * total);
    assert!(r.checks.balance_ok());
    moments_balance(&r.checks);
}

/// A constant equation is the same as the plain number: "3" bit for bit (it is folded
/// to the number), "3 + 0*x" (evaluated at every point, a higher rule) to 1e-12; a force
/// per area of 3 along the normal is the pressure bit for bit, and along −X on the face
/// x = 20 (outward +X) the same to 1e-12.
#[test]
fn constant_equation_is_the_plain_value() {
    let mesh = box_mesh([20.0, 10.0, 10.0], [4, 2, 2], true, 0.25);
    let fixtures = [fixture("Wall", PART, &[X0])];
    let run = |kind: LoadKind| {
        solve3d(&mesh, &fixtures, &[face_load("P", &[X1], kind)], &[], &[]).unwrap()
    };
    let plain = run(LoadKind::Pressure {
        value: Magnitude::Value(3.0),
    });
    let folded = run(LoadKind::Pressure {
        value: equation("3"),
    });
    let evaluated = run(LoadKind::Pressure {
        value: equation("3 + 0*x"),
    });
    let normal = run(LoadKind::ForcePerArea {
        value: Magnitude::Value(3.0),
        direction: AreaDirection::Normal,
    });
    let along = run(LoadKind::ForcePerArea {
        value: equation("3"),
        direction: AreaDirection::Vector {
            direction: Vec3::new(-2.0, 0.0, 0.0),
            system: None,
        },
    });
    assert_eq!(plain.displacement, folded.displacement);
    assert_eq!(plain.displacement, normal.displacement);
    let umax = plain
        .displacement
        .iter()
        .flat_map(|d| d.iter().map(|v| v.abs()))
        .fold(0.0, f64::max);
    assert!(umax > 0.0);
    for other in [&evaluated, &along] {
        for (a, b) in plain.displacement.iter().zip(&other.displacement) {
            for k in 0..3 {
                assert!((a[k] - b[k]).abs() <= 1e-12 * umax, "{a:?} vs {b:?}");
            }
        }
    }
}

/// An equation in a local system: with the system's x along global Y (origin 0), the
/// equation `1 + x` is the global `1 + y`, to 1e-12. A missing system is refused, and
/// so is an equation with no value on the face (1/(x − 20) on the face x = 20).
#[test]
fn equation_in_a_local_system_and_refusals() {
    let mesh = box_mesh([20.0, 10.0, 10.0], [4, 2, 2], true, 0.0);
    let fixtures = [fixture("Wall", PART, &[X0])];
    let frame = Frame::from_directions(
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(-1.0, 0.0, 0.0),
    )
    .unwrap();
    let cs = CoordinateSystem {
        id: CsId(7),
        name: "Tank axes".into(),
        definition: CsDefinition::Typed {
            origin: Vec3::new(0.0, 0.0, 0.0),
            angles_deg: [0.0, 0.0, 90.0],
        },
        frame,
    };
    let local = face_load(
        "P",
        &[X1],
        LoadKind::Pressure {
            value: Magnitude::Equation {
                text: "1 + x".into(),
                system: Some(CsId(7)),
            },
        },
    );
    let global = face_load(
        "P",
        &[X1],
        LoadKind::Pressure {
            value: equation("1 + y"),
        },
    );
    let a = solve3d(
        &mesh,
        &fixtures,
        std::slice::from_ref(&local),
        &[],
        std::slice::from_ref(&cs),
    )
    .unwrap();
    let b = solve3d(&mesh, &fixtures, &[global], &[], &[]).unwrap();
    let umax = b
        .displacement
        .iter()
        .flat_map(|d| d.iter().map(|v| v.abs()))
        .fold(0.0, f64::max);
    for (p, q) in a.displacement.iter().zip(&b.displacement) {
        for k in 0..3 {
            assert!((p[k] - q[k]).abs() <= 1e-12 * umax);
        }
    }
    let e = solve3d(&mesh, &fixtures, &[local], &[], &[]).unwrap_err();
    assert!(e.to_string().contains("coordinate system"), "{e}");
    let bad = face_load(
        "Bad",
        &[X1],
        LoadKind::Pressure {
            value: equation("1/(x - 20)"),
        },
    );
    let e = solve3d(&mesh, &fixtures, &[bad], &[], &[]).unwrap_err();
    assert!(
        e.to_string()
            .starts_with("'Bad': the equation has no value at"),
        "{e}"
    );
}

/// Centrifugal load on the 20 × 10 × 10 box spinning about global Z: the body force
/// ρ (ω² r⊥ − α ẑ × r⊥) adds up to ρ ω² V (x_c, y_c, 0) + ρ α V (y_c, −x_c, 0) with the
/// centroid (10, 5) (∫ x dV = V x_c), and its moment about Z is −ρ α ∫ (x² + y²) dV
/// (the centrifugal part has none), to 1e-10, for Tet4 and Tet10 with distorted
/// corners (straight elements: the rule is exact). The balances hold.
#[test]
fn centrifugal_totals_are_exact() {
    let rpm = 10_000.0;
    let alpha = 2.0e5;
    let w = rpm * 2.0 * PI / 60.0;
    let v = 2000.0;
    let (xc, yc) = (10.0, 5.0);
    let fx = RHO * v * (w * w * xc + alpha * yc);
    let fy = RHO * v * (w * w * yc - alpha * xc);
    let ixx = 20.0_f64.powi(3) / 3.0 * 100.0; // ∫ x² dV
    let iyy = 10.0_f64.powi(3) / 3.0 * 200.0; // ∫ y² dV
    let mz = -RHO * alpha * (ixx + iyy);
    for (quadratic, distort) in [(false, 0.2), (true, 0.2)] {
        let mesh = box_mesh([20.0, 10.0, 10.0], [4, 2, 2], quadratic, distort);
        let r = solve3d(
            &mesh,
            &[fixture("Wall", PART, &[X0])],
            &[spin(rpm, global_z(), alpha)],
            &[],
            &[],
        )
        .unwrap();
        let scale = fx.abs().max(fy.abs());
        assert!(close(r.applied_total[0], fx, 1e-10, scale), "{r:?}");
        assert!(close(r.applied_total[1], fy, 1e-10, scale));
        assert!(r.applied_total[2].abs() < 1e-10 * scale);
        assert!(
            close(r.applied_moment[2], mz, 1e-10, mz.abs()),
            "{:?}",
            r.applied_moment
        );
        assert!(r.checks.balance_ok());
        moments_balance(&r.checks);
    }
}

/// The spin axis from a round face, from a coordinate system's Z axis and as a typed
/// line give the same loads as global Z (the same line), bit for bit; a face that is
/// not round, and a material with no density, are refused.
#[test]
fn spin_axis_sources_agree() {
    let mesh = tube_mesh(20.0, 40.0, 10.0, 90.0, [2, 3, 1], true);
    let faces = tube_faces(20.0, 40.0);
    let fixtures = [support("Foot", PART, &[FaceId(5)], FixtureKind::Fixed)];
    let cs = CoordinateSystem {
        id: CsId(1),
        name: "Axis".into(),
        definition: CsDefinition::Typed {
            origin: Vec3::new(0.0, 0.0, 0.0),
            angles_deg: [0.0, 0.0, 0.0],
        },
        frame: Frame::GLOBAL,
    };
    let run = |axis: SpinAxis| {
        solve3d(
            &mesh,
            &fixtures,
            &[spin(3000.0, axis, 0.0)],
            &faces,
            std::slice::from_ref(&cs),
        )
    };
    let base = run(global_z()).unwrap();
    for axis in [
        SpinAxis::Face {
            part: PART,
            face: FaceId(1),
        },
        SpinAxis::System { system: CsId(1) },
        SpinAxis::Line {
            axis: Axis {
                origin: Vec3::new(0.0, 0.0, 5.0),
                direction: Vec3::new(0.0, 0.0, 2.0),
            },
        },
    ] {
        let r = run(axis).unwrap();
        assert_eq!(r.applied_total, base.applied_total);
        assert_eq!(r.displacement, base.displacement);
    }
    let e = run(SpinAxis::Face {
        part: PART,
        face: FaceId(5),
    })
    .unwrap_err();
    assert!(e.to_string().contains("round face"), "{e}");
    let mut mat = steel();
    mat.density = 0.0;
    let e = solve(
        &SolveInput {
            material_orientation: None,
            mesh: &mesh,
            material: &mat,
            fixtures: &fixtures,
            loads: &[spin(3000.0, global_z(), 0.0)],
            face_groups: &[],
            dimension: Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &faces,
            coordinate_systems: &[],
        },
        &RunControl::new(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("no density"), "{e}");
}

/// Rotating disc stresses and radial movement (plane stress), see the module notes:
/// returns (σr, σθ, u) at radius r for a disc from a (0 for solid) to b.
fn disc(a: f64, b: f64, r: f64, w: f64, e: f64, nu: f64) -> (f64, f64, f64) {
    let q = RHO * w * w;
    let sr = (3.0 + nu) / 8.0 * q * (b * b + a * a - a * a * b * b / (r * r) - r * r);
    let st = (3.0 + nu) / 8.0 * q * (b * b + a * a + a * a * b * b / (r * r))
        - (1.0 + 3.0 * nu) / 8.0 * q * r * r;
    (sr, st, r * (st - nu * sr) / e)
}

/// The plane strain disc (ε_z = 0): E → E/(1 − ν²), ν → ν/(1 − ν).
fn disc_plane_strain(a: f64, b: f64, r: f64, w: f64) -> (f64, f64, f64) {
    disc(a, b, r, w, E / (1.0 - NU * NU), NU / (1.0 - NU))
}

/// The disc formulas used as references satisfy, at several radii: radial equilibrium
/// dσr/dr + (σr − σθ)/r + ρω² r = 0, compatibility du/dr = ε_r = (σr − ν σθ)/E, free
/// edges σr(a) = σr(b) = 0 (and a finite centre for the solid disc), by central
/// differences to 1e-7 of ρω² b.
#[test]
fn disc_formulas_satisfy_elasticity() {
    let w = 1000.0;
    let (b, q) = (100.0, RHO * 1e6);
    for a in [0.0, 20.0] {
        let lo = if a > 0.0 { a } else { 1.0 };
        for i in 1..10 {
            let r = lo + (b - lo) * f64::from(i) / 10.0;
            let h = 1e-4;
            let (sr, st, _) = disc(a, b, r, w, E, NU);
            let (srp, _, up) = disc(a, b, r + h, w, E, NU);
            let (srm, _, um) = disc(a, b, r - h, w, E, NU);
            let eq = (srp - srm) / (2.0 * h) + (sr - st) / r + q * r;
            assert!(eq.abs() < 1e-7 * q * b, "a {a} r {r}: equilibrium {eq}");
            let compat = (up - um) / (2.0 * h) - (sr - NU * st) / E;
            assert!(compat.abs() < 1e-7 * q * b / E, "a {a} r {r}: {compat}");
        }
        assert!(disc(a, b, b, w, E, NU).0.abs() < 1e-12 * q * b * b);
        if a > 0.0 {
            assert!(disc(a, b, a, w, E, NU).0.abs() < 1e-12 * q * b * b);
        }
    }
}

/// 3D rotating cylinder with a bore (r 20 to 100 mm, 10 mm long, quarter model): rollers
/// on the two cuts and both ends (ε_z = 0), 10 000 rpm about Z. Tet10 hoop stress at
/// the bore within 3 % and rim radial movement within 1 % of the plane strain disc
/// (module notes), the fine-mesh bands of `docs/BENCHMARKS.md`.
#[test]
fn spinning_cylinder_3d_matches_the_disc_formula() {
    let (a, b, h) = (20.0, 100.0, 10.0);
    let w = 10_000.0 * 2.0 * PI / 60.0;
    let mesh = tube_mesh(a, b, h, 90.0, [10, 10, 1], true);
    let fixtures: Vec<Fixture> = (3..=6)
        .map(|f| support("Roller", PART, &[FaceId(f)], FixtureKind::Roller))
        .collect();
    let r = solve3d(
        &mesh,
        &fixtures,
        &[spin(10_000.0, global_z(), 0.0)],
        &tube_faces(a, b),
        &[],
    )
    .unwrap();
    let (_, hoop_want, _) = disc_plane_strain(a, b, a, w);
    let (_, _, u_want) = disc_plane_strain(a, b, b, w);
    let bore = nearest(&mesh, [a, 0.0, h / 2.0]);
    let rim = nearest(&mesh, [b, 0.0, h / 2.0]);
    let hoop = r.stress[bore][1]; // at θ = 0 the hoop direction is Y
    let u = r.displacement[rim][0];
    println!(
        "3D spinning cylinder: hoop {hoop} vs {hoop_want} ({:.3} %), u {u} vs {u_want} ({:.3} %)",
        100.0 * (hoop / hoop_want - 1.0),
        100.0 * (u / u_want - 1.0)
    );
    assert!((hoop / hoop_want - 1.0).abs() < 0.03);
    assert!((u / u_want - 1.0).abs() < 0.01);
    assert!(r.checks.balance_ok());
}

// ---------------------------------------------------------------------------------
// 2D

fn mesh2d(
    cells: [usize; 2],
    quadratic: bool,
    frame: PlaneFrame,
    map: impl Fn(f64, f64) -> [f64; 2],
) -> FeMesh {
    let k = if quadratic { 2 } else { 1 };
    let (fs, ft) = (k * cells[0], k * cells[1]);
    let id = |i: usize, j: usize| i * (ft + 1) + j;
    let mut nodes = Vec::new();
    for i in 0..=fs {
        for j in 0..=ft {
            nodes.push(frame.to_world(map(i as f64 / fs as f64, j as f64 / ft as f64)));
        }
    }
    let mut tris = Vec::new();
    let mut tri_mid = Vec::new();
    for ci in 0..cells[0] {
        for cj in 0..cells[1] {
            let (i, j) = (k * ci, k * cj);
            let corners = [(i, j), (i + k, j), (i + k, j + k), (i, j + k)];
            for t in [[0, 1, 2], [0, 2, 3]] {
                let c = t.map(|x| corners[x]);
                tris.push(c.map(|(a, b)| id(a, b)));
                if quadratic {
                    tri_mid.push(
                        [[0, 1], [1, 2], [2, 0]]
                            .map(|[a, b]| id((c[a].0 + c[b].0) / 2, (c[a].1 + c[b].1) / 2)),
                    );
                }
            }
        }
    }
    let mut edge_segs: BTreeMap<EdgeId, Vec<[usize; 2]>> = BTreeMap::new();
    for cj in 0..cells[1] {
        edge_segs
            .entry(S0)
            .or_default()
            .push([id(0, k * cj), id(0, k * cj + k)]);
        edge_segs
            .entry(S1)
            .or_default()
            .push([id(fs, k * cj + k), id(fs, k * cj)]);
    }
    for ci in 0..cells[0] {
        edge_segs
            .entry(T0)
            .or_default()
            .push([id(k * ci, 0), id(k * ci + k, 0)]);
        edge_segs
            .entry(T1)
            .or_default()
            .push([id(k * ci, ft), id(k * ci + k, ft)]);
    }
    let mesh = FeMesh {
        nodes,
        tris,
        tri_mid,
        edge_segs,
        plane: Some(frame),
        ..FeMesh::default()
    };
    mesh.validate().unwrap();
    mesh
}

fn edges(e: &[EdgeId]) -> Target {
    Target::Edges {
        section: SECTION,
        edges: e.to_vec(),
    }
}

fn edge_fixture(name: &str, e: &[EdgeId], kind: FixtureKind) -> Fixture {
    Fixture {
        id: FixtureId(1),
        name: name.into(),
        suppressed: false,
        target: edges(e),
        kind,
    }
}

fn edge_load(e: &[EdgeId], kind: LoadKind) -> Load {
    Load {
        id: LoadId(1),
        name: "Load".into(),
        suppressed: false,
        target: edges(e),
        kind,
    }
}

fn solve2d(
    mesh: &FeMesh,
    dimension: Dimension,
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
            dimension,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        },
        &RunControl::new(),
    )
}

fn plane_xy() -> PlaneFrame {
    PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    }
}

fn axi_frame() -> PlaneFrame {
    PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    }
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Plane stress strip 100 × 10 mm, 2 mm thick, fixed at x = 0, p = 2 + 0.5 y on the
/// end x = 100: F_x = −t ∫ p dy = −2 (20 + 25) = −90 N to 1e-10 (Tri3 and Tri6), with the
/// moment balance. Axisymmetric solid cylinder r ≤ 10, 20 long, on a roller, with
/// p = 1 + 0.1 r on its top: F_z = −∫ p 2πr dr = −2π (50 + 100/3) N to 1e-10. A
/// constant equation is the plain pressure bit for bit.
#[test]
fn equation_loads_on_2d_edges() {
    for quadratic in [false, true] {
        let mesh = mesh2d([10, 2], quadratic, plane_xy(), |s, t| [100.0 * s, 10.0 * t]);
        let fixtures = [edge_fixture("Wall", &[S0], FixtureKind::Fixed)];
        let dim = Dimension::PlaneStress { thickness: 2.0 };
        let r = solve2d(
            &mesh,
            dim,
            &fixtures,
            &[edge_load(
                &[S1],
                LoadKind::Pressure {
                    value: equation("2 + 0.5*y"),
                },
            )],
        )
        .unwrap();
        assert!(close(r.applied_total[0], -90.0, 1e-10, 90.0), "{r:?}");
        assert!(r.applied_total[1].abs() < 1e-10 * 90.0);
        assert!(r.checks.balance_ok());
        moments_balance(&r.checks);
        let plain = solve2d(
            &mesh,
            dim,
            &fixtures,
            &[edge_load(
                &[S1],
                LoadKind::Pressure {
                    value: Magnitude::Value(2.5),
                },
            )],
        )
        .unwrap();
        let folded = solve2d(
            &mesh,
            dim,
            &fixtures,
            &[edge_load(
                &[S1],
                LoadKind::Pressure {
                    value: equation("5/2"),
                },
            )],
        )
        .unwrap();
        assert_eq!(plain.displacement, folded.displacement);

        let mesh = mesh2d([4, 6], quadratic, axi_frame(), |s, t| [10.0 * s, 20.0 * t]);
        let r = solve2d(
            &mesh,
            Dimension::Axisymmetric,
            &[edge_fixture("Floor", &[T0], FixtureKind::Roller)],
            &[edge_load(
                &[T1],
                LoadKind::Pressure {
                    value: equation("1 + 0.1*r"),
                },
            )],
        )
        .unwrap();
        let want = -2.0 * PI * (50.0 + 100.0 / 3.0);
        assert!(close(r.applied_total[2], want, 1e-10, want.abs()), "{r:?}");
        assert!(r.checks.balance_ok());
    }
}

/// Force per area in 2D: along the edge normal it is the pressure; along a fixed
/// in-plane direction (Y) of size q = 1 + 0.01 x on the bottom edge (y = 0) of the strip
/// it adds up to t ∫ q dx = 2 (100 + 50) = 300 N along Y; a direction out of the plane is
/// refused, and in an axisymmetric study a fixed direction must be along the axis.
#[test]
fn force_per_area_in_2d() {
    let mesh = mesh2d([10, 2], true, plane_xy(), |s, t| [100.0 * s, 10.0 * t]);
    let fixtures = [edge_fixture("Wall", &[S0], FixtureKind::Fixed)];
    let dim = Dimension::PlaneStress { thickness: 2.0 };
    let along = |d: Vec3| {
        edge_load(
            &[T0],
            LoadKind::ForcePerArea {
                value: equation("1 + 0.01*x"),
                direction: AreaDirection::Vector {
                    direction: d,
                    system: None,
                },
            },
        )
    };
    let r = solve2d(&mesh, dim, &fixtures, &[along(Vec3::new(0.0, 1.0, 0.0))]).unwrap();
    assert!(close(r.applied_total[1], 300.0, 1e-10, 300.0), "{r:?}");
    assert!(r.applied_total[0].abs() < 1e-10 * 300.0);
    let e = solve2d(&mesh, dim, &fixtures, &[along(Vec3::new(0.0, 1.0, 1.0))]).unwrap_err();
    assert!(e.to_string().contains("plane of the 2D shape"), "{e}");
    let normal = solve2d(
        &mesh,
        dim,
        &fixtures,
        &[edge_load(
            &[T0],
            LoadKind::ForcePerArea {
                value: Magnitude::Value(1.5),
                direction: AreaDirection::Normal,
            },
        )],
    )
    .unwrap();
    let pressure = solve2d(
        &mesh,
        dim,
        &fixtures,
        &[edge_load(
            &[T0],
            LoadKind::Pressure {
                value: Magnitude::Value(1.5),
            },
        )],
    )
    .unwrap();
    assert_eq!(normal.displacement, pressure.displacement);
    let axi = mesh2d([4, 6], true, axi_frame(), |s, t| {
        [10.0 + 10.0 * s, 20.0 * t]
    });
    let e = solve2d(
        &axi,
        Dimension::Axisymmetric,
        &[edge_fixture("Floor", &[T0], FixtureKind::Roller)],
        &[edge_load(
            &[S1],
            LoadKind::ForcePerArea {
                value: Magnitude::Value(1.0),
                direction: AreaDirection::Vector {
                    direction: Vec3::new(1.0, 0.0, 0.0),
                    system: None,
                },
            },
        )],
    )
    .unwrap_err();
    assert!(e.to_string().contains("along the axis"), "{e}");
}

/// Plane stress plate [10, 30] × [0, 20] mm, 2 mm thick, spinning about global Z (square
/// to the plane, through the origin), with angular acceleration: the nodal loads add
/// up to ρ t [ω² (∫x, ∫y) + α (∫y, −∫x)] dA with ∫ x dA = 8000, ∫ y dA = 4000 mm³, to
/// 1e-10 (straight elements, exact rule), and the moment balance holds.
#[test]
fn centrifugal_totals_in_2d() {
    let (rpm, alpha, t) = (6000.0, 1.0e5, 2.0);
    let w = rpm * 2.0 * PI / 60.0;
    let (ix, iy) = (8000.0, 4000.0);
    let fx = RHO * t * (w * w * ix + alpha * iy);
    let fy = RHO * t * (w * w * iy - alpha * ix);
    for quadratic in [false, true] {
        let mesh = mesh2d([4, 4], quadratic, plane_xy(), |s, u| {
            [10.0 + 20.0 * s, 20.0 * u]
        });
        let r = solve2d(
            &mesh,
            Dimension::PlaneStress { thickness: t },
            &[edge_fixture("Wall", &[S0], FixtureKind::Fixed)],
            &[spin(rpm, global_z(), alpha)],
        )
        .unwrap();
        let scale = fx.abs().max(fy.abs());
        assert!(close(r.applied_total[0], fx, 1e-10, scale), "{r:?}");
        assert!(close(r.applied_total[1], fy, 1e-10, scale));
        assert!(r.checks.balance_ok());
        moments_balance(&r.checks);
    }
}

/// 2D refusals: a spin axis in the plane of a plane stress shape; an axisymmetric spin
/// about another axis, or with angular acceleration.
#[test]
fn centrifugal_refusals_in_2d() {
    let mesh = mesh2d([2, 2], true, plane_xy(), |s, u| [10.0 + 20.0 * s, 20.0 * u]);
    let e = solve2d(
        &mesh,
        Dimension::PlaneStrain,
        &[edge_fixture("Wall", &[S0], FixtureKind::Fixed)],
        &[spin(100.0, SpinAxis::Global { axis: PartAxis::X }, 0.0)],
    )
    .unwrap_err();
    assert!(e.to_string().contains("square to the plane"), "{e}");
    let axi = mesh2d([2, 2], true, axi_frame(), |s, u| {
        [10.0 + 20.0 * s, 20.0 * u]
    });
    let fixtures = [edge_fixture("Floor", &[T0], FixtureKind::Roller)];
    let e = solve2d(
        &axi,
        Dimension::Axisymmetric,
        &fixtures,
        &[spin(100.0, SpinAxis::Global { axis: PartAxis::X }, 0.0)],
    )
    .unwrap_err();
    assert!(e.to_string().contains("axis of symmetry"), "{e}");
    let e = solve2d(
        &axi,
        Dimension::Axisymmetric,
        &fixtures,
        &[spin(100.0, global_z(), 5.0)],
    )
    .unwrap_err();
    assert!(e.to_string().contains("angular acceleration to 0"), "{e}");
}

/// Rotating disc with a bore, plane stress and plane strain (quarter annulus r 20 to
/// 100 mm, curved Tri6 16 × 16, rollers on the cuts), and an axisymmetric solid cylinder
/// r ≤ 100 mm, 10 mm long, rollers on both ends (ε_z = 0: the plane strain disc), all at
/// 10 000 rpm about Z: hoop stress at the bore (centre for the solid one) within 3 % and
/// rim radial movement within 1 % (module notes).
#[test]
fn spinning_discs_in_2d_match_the_formulas() {
    let w = 10_000.0 * 2.0 * PI / 60.0;
    let (a, b) = (20.0, 100.0);
    let polar = |s: f64, t: f64| {
        let (r, th) = (a + (b - a) * s, 0.5 * PI * t);
        [r * th.cos(), r * th.sin()]
    };
    for (dim, name) in [
        (Dimension::PlaneStress { thickness: 5.0 }, "plane stress"),
        (Dimension::PlaneStrain, "plane strain"),
    ] {
        let mesh = mesh2d([16, 16], true, plane_xy(), polar);
        let r = solve2d(
            &mesh,
            dim,
            &[edge_fixture("Cuts", &[T0, T1], FixtureKind::Roller)],
            &[spin(10_000.0, global_z(), 0.0)],
        )
        .unwrap();
        let (hoop_want, u_want) = match dim {
            Dimension::PlaneStrain => (
                disc_plane_strain(a, b, a, w).1,
                disc_plane_strain(a, b, b, w).2,
            ),
            _ => (disc(a, b, a, w, E, NU).1, disc(a, b, b, w, E, NU).2),
        };
        let bore = nearest2(&mesh, [a, 0.0, 0.0]);
        let rim = nearest2(&mesh, [b, 0.0, 0.0]);
        let hoop = r.stress[bore][1];
        let u = r.displacement[rim][0];
        println!(
            "{name} disc: hoop {hoop} vs {hoop_want} ({:.3} %), u {u} vs {u_want} ({:.3} %)",
            100.0 * (hoop / hoop_want - 1.0),
            100.0 * (u / u_want - 1.0)
        );
        assert!((hoop / hoop_want - 1.0).abs() < 0.03, "{name}");
        assert!((u / u_want - 1.0).abs() < 0.01, "{name}");
        assert!(r.checks.balance_ok());
        moments_balance(&r.checks);
    }
    let frame = axi_frame();
    let mesh = mesh2d([16, 2], true, frame, |s, t| [b * s, 10.0 * t]);
    let r = solve2d(
        &mesh,
        Dimension::Axisymmetric,
        &[edge_fixture("Ends", &[T0, T1], FixtureKind::Roller)],
        &[spin(10_000.0, global_z(), 0.0)],
    )
    .unwrap();
    // Radial ring loads have no total round the circle.
    assert!(dot(r.applied_total, r.applied_total).sqrt() < 1e-9);
    let centre = nearest2(&mesh, [0.0, 0.0, 5.0]);
    let rim = nearest2(&mesh, [b, 0.0, 5.0]);
    let (_, hoop_want, _) = disc_plane_strain(0.0, b, 1e-9, w);
    let (_, _, u_want) = disc_plane_strain(0.0, b, b, w);
    let hoop = frame.stress_to_section(&r.stress[centre])[2];
    let u = dot(r.displacement[rim], frame.u);
    println!(
        "axisymmetric solid cylinder: centre hoop {hoop} vs {hoop_want} ({:.3} %), u {u} vs \
         {u_want} ({:.3} %)",
        100.0 * (hoop / hoop_want - 1.0),
        100.0 * (u / u_want - 1.0)
    );
    assert!((hoop / hoop_want - 1.0).abs() < 0.03);
    assert!((u / u_want - 1.0).abs() < 0.01);
}

fn nearest2(mesh: &FeMesh, p: Point) -> usize {
    (0..mesh.nodes.len())
        .min_by(|&i, &j| {
            let d = |k: usize| {
                let q: Point = std::array::from_fn(|c| mesh.nodes[k][c] - p[c]);
                dot(q, q)
            };
            d(i).total_cmp(&d(j))
        })
        .unwrap()
}
