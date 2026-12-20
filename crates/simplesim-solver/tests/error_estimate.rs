//! Checks of the Zienkiewicz–Zhu error estimate (issue #302): O. C. Zienkiewicz,
//! J. Z. Zhu, "A simple error estimator and adaptive procedure for practical engineering
//! analysis", Int. J. Numer. Meth. Eng. 24 (1987) 337–357.
//!
//! - Patch tests: a uniform stress state is reproduced exactly by every element, so the
//!   recovered stress equals the element stress and the estimate is 0 (< 1e-8 as a
//!   fraction) for Tet4, Tet10, Tri3, Tri6 (plane stress) and axisymmetric.
//! - Lamé thick cylinder under internal pressure (an exact solution: Timoshenko &
//!   Goodier, *Theory of Elasticity*, 3rd ed., §28 — section to be checked), as a 2D plane
//!   strain quarter ring, a 2D axisymmetric wall strip and a 3D quarter tube with rollers
//!   on its ends (ε_z = 0, σ_z = ν(σ_r + σ_θ)): over three meshes the estimate falls,
//!   and the effectivity index θ = ‖e*‖ / ‖e‖ (estimated over true energy-norm error,
//!   the true error integrated against the exact stress) stays within the band of
//!   docs/BENCHMARKS.md (section 10).
//! - The estimate changes no result: the solved fields are the same with it worked out.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, PlaneFrame, Point, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveInput, SolvedFields, energy_error_against, error_estimate, solve};
use std::collections::BTreeMap;
use std::f64::consts::PI;

const PART: PartId = PartId(1);
const SECTION: SectionId = SectionId(1);
const NU: f64 = 0.3;

/// The effectivity band (docs/BENCHMARKS.md, section 10): within a factor 1.25 of 1
/// either way. Zienkiewicz & Zhu, IJNME 33 (1992) 1365–1382 (Part 2) show that θ tends
/// to 1 as the mesh is refined when the recovered stress converges faster than the
/// element stress; the width of the band is SimpleSim's choice for meshes that resolve
/// the stress field (the paper's own tables are to be checked).
const THETA_LOW: f64 = 0.8;
const THETA_HIGH: f64 = 1.25;

/// Edge ids of the parameter square's sides s = 0, s = 1, t = 0, t = 1.
const S0: EdgeId = EdgeId(1);
const S1: EdgeId = EdgeId(2);
const T0: EdgeId = EdgeId(3);
const T1: EdgeId = EdgeId(4);

fn input<'a>(
    mesh: &'a FeMesh,
    material: &'a Material,
    fixtures: &'a [Fixture],
    loads: &'a [Load],
    dimension: Dimension,
) -> SolveInput<'a> {
    SolveInput {
        material_orientation: None,
        mesh,
        material,
        fixtures,
        loads,
        face_groups: &[],
        dimension,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    }
}

/// A structured Tri3 / Tri6 mesh of the parameter square mapped by `map` into section
/// coordinates, placed by `frame` (mid-edge nodes mapped too: curved edges). As in
/// `tests/solver2d.rs`.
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

fn edge_target(e: &[EdgeId]) -> Target {
    Target::Edges {
        section: SECTION,
        edges: e.to_vec(),
    }
}

fn edge_fixture(e: &[EdgeId], kind: FixtureKind) -> Fixture {
    Fixture {
        id: FixtureId(1),
        name: "Supports".into(),
        suppressed: false,
        target: edge_target(e),
        kind,
    }
}

fn pressure(target: Target, p: f64) -> Load {
    Load {
        id: LoadId(2),
        name: "Pressure".into(),
        suppressed: false,
        target,
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(p),
        },
    }
}

fn plane_xy() -> PlaneFrame {
    PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    }
}

/// Axisymmetric frame: axis along world Z, radial direction X.
fn axi_frame() -> PlaneFrame {
    PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    }
}

/// The overall estimate as a fraction, and the estimated energy-norm error ‖e*‖.
fn estimate(inp: &SolveInput, r: &SolvedFields) -> (f64, f64) {
    let est = error_estimate(inp, r).unwrap();
    assert_eq!(est.element_percent.len(), inp.mesh.element_count());
    let e: f64 = est.element_error_energy.iter().sum();
    (est.overall_percent / 100.0, e.sqrt())
}

// ---------------------------------------------------------------------------------------
// Patch tests

/// A distorted box pulled along X on rollers: σxx = F / A everywhere, exactly. The
/// recovered and element stresses agree, so the estimate is 0 (< 1e-8).
#[test]
fn patch_test_3d_gives_zero() {
    let (lx, ly, lz, f) = (20.0, 10.0, 8.0, 8000.0);
    for quadratic in [false, true] {
        let mesh = box_mesh([lx, ly, lz], [4, 3, 3], quadratic, 0.25);
        let m = steel();
        let fixtures = [support("Rollers", PART, &[X0, Y0, Z0], FixtureKind::Roller)];
        let loads = [force("Pull", PART, &[X1], [f, 0.0, 0.0])];
        let inp = input(&mesh, &m, &fixtures, &loads, Dimension::Solid3d);
        let r = solve(&inp, &RunControl::new()).unwrap();
        let sigma = f / (ly * lz);
        for s in &r.stress {
            assert!((s[0] - sigma).abs() < 1e-9 * sigma, "the patch is uniform");
        }
        let (eta, _) = estimate(&inp, &r);
        println!("patch {}: eta = {eta:.3e}", mesh.element_name());
        assert!(eta < 1e-8, "{} patch estimate {eta}", mesh.element_name());
    }
}

/// 2D patches: a plane stress rectangle pulled on rollers (Tri3, Tri6), and
/// an axisymmetric solid cylinder under end pressure (σ_aa = −p, exact in the element
/// space, see `tests/solver2d.rs`). Estimate 0 (< 1e-8).
#[test]
fn patch_test_2d_gives_zero() {
    let m = steel();
    for quadratic in [false, true] {
        let mesh = mesh2d([5, 3], quadratic, plane_xy(), |s, t| [20.0 * s, 10.0 * t]);
        let fixtures = [edge_fixture(&[S0, T0], FixtureKind::Roller)];
        let loads = [pressure(edge_target(&[S1]), -50.0)];
        let dim = Dimension::PlaneStress { thickness: 2.0 };
        let inp = input(&mesh, &m, &fixtures, &loads, dim);
        let r = solve(&inp, &RunControl::new()).unwrap();
        let (eta, _) = estimate(&inp, &r);
        println!(
            "patch {} plane stress: eta = {eta:.3e}",
            mesh.element_name()
        );
        assert!(eta < 1e-8, "{} plane stress {eta}", mesh.element_name());

        let mesh = mesh2d([4, 6], quadratic, axi_frame(), |s, t| [10.0 * s, 20.0 * t]);
        let fixtures = [edge_fixture(&[T0], FixtureKind::Roller)];
        let loads = [pressure(edge_target(&[T1]), 5.0)];
        let inp = input(&mesh, &m, &fixtures, &loads, Dimension::Axisymmetric);
        let r = solve(&inp, &RunControl::new()).unwrap();
        let (eta, _) = estimate(&inp, &r);
        println!(
            "patch {} axisymmetric: eta = {eta:.3e}",
            mesh.element_name()
        );
        assert!(eta < 1e-8, "{} axisymmetric {eta}", mesh.element_name());
    }
}

// ---------------------------------------------------------------------------------------
// Lamé cylinder

const RI: f64 = 50.0;
const RO: f64 = 100.0;
const P: f64 = 10.0;

/// Lamé stresses (σ_r, σ_θ, σ_z) at radius r for internal pressure P (ε_z = 0):
/// σ_r = A − B/r², σ_θ = A + B/r², A = P a²/(b² − a²), B = A b², σ_z = ν (σ_r + σ_θ).
fn lame(r: f64) -> (f64, f64, f64) {
    let a = P * RI * RI / (RO * RO - RI * RI);
    let b = a * RO * RO;
    let (sr, st) = (a - b / (r * r), a + b / (r * r));
    (sr, st, NU * (sr + st))
}

/// The exact stress in world axes at a point of a cylinder round the Z axis.
fn lame_world(p: Point) -> [f64; 6] {
    let r = p[0].hypot(p[1]);
    let (c, s) = (p[0] / r, p[1] / r);
    let (sr, st, sz) = lame(r);
    [
        sr * c * c + st * s * s,
        sr * s * s + st * c * c,
        sz,
        (sr - st) * c * s,
        0.0,
        0.0,
    ]
}

/// Axisymmetric exact stress at a world point (radius along X, axis along Z, hoop along
/// Y in the frame above).
fn lame_axi_world(p: Point) -> [f64; 6] {
    let (sr, st, sz) = lame(p[0]);
    [sr, st, sz, 0.0, 0.0, 0.0]
}

/// One refinement level: (elements, estimate η, effectivity θ).
type Level = (usize, f64, f64);

fn check_levels(name: &str, levels: &[Level]) {
    for (i, (n, eta, theta)) in levels.iter().enumerate() {
        println!(
            "{name} level {i}: {n} elements, estimate {:.3} %, effectivity {theta:.3}",
            100.0 * eta
        );
    }
    for w in levels.windows(2) {
        assert!(
            w[1].1 < w[0].1,
            "{name}: the estimate must fall: {levels:?}"
        );
    }
    for (_, _, theta) in levels {
        assert!(
            (THETA_LOW..=THETA_HIGH).contains(theta),
            "{name}: effectivity {theta} outside [{THETA_LOW}, {THETA_HIGH}]"
        );
    }
}

fn level(inp: &SolveInput, exact: &dyn Fn(Point) -> [f64; 6]) -> Level {
    let r = solve(inp, &RunControl::new()).unwrap();
    let (eta, est) = estimate(inp, &r);
    let truth = energy_error_against(inp, &r, exact).unwrap().sqrt();
    (inp.mesh.element_count(), eta, est / truth)
}

/// Plane strain quarter ring r ∈ [50, 100], symmetry rollers, 10 MPa on the bore;
/// Tri3 and Tri6 at three mesh sizes (cells doubled each time).
#[test]
fn lame_plane_strain_estimate_converges() {
    let m = steel();
    for (quadratic, first) in [(false, [4, 6]), (true, [8, 12])] {
        let mut levels = Vec::new();
        for k in [1, 2, 4] {
            let mesh = mesh2d(
                [first[0] * k, first[1] * k],
                quadratic,
                plane_xy(),
                |s, t| {
                    let (rr, th) = (RI + s * (RO - RI), t * PI / 2.0);
                    [rr * th.cos(), rr * th.sin()]
                },
            );
            let fixtures = [edge_fixture(&[T0, T1], FixtureKind::Roller)];
            let loads = [pressure(edge_target(&[S0]), P)];
            let inp = input(&mesh, &m, &fixtures, &loads, Dimension::PlaneStrain);
            levels.push(level(&inp, &lame_world));
        }
        check_levels(
            &format!(
                "Lame plane strain {}",
                if quadratic { "Tri6" } else { "Tri3" }
            ),
            &levels,
        );
    }
}

/// Axisymmetric wall strip r ∈ [50, 100], length 6 mm, rollers on both ends, 10 MPa on
/// the bore; Tri3 and Tri6 at three mesh sizes.
#[test]
fn lame_axisymmetric_estimate_converges() {
    let m = steel();
    for (quadratic, first) in [(false, [4, 1]), (true, [8, 2])] {
        let mut levels = Vec::new();
        for k in [1, 2, 4] {
            let mesh = mesh2d(
                [first[0] * k, first[1] * k],
                quadratic,
                axi_frame(),
                |s, t| [RI + s * (RO - RI), 6.0 * t],
            );
            let fixtures = [edge_fixture(&[T0, T1], FixtureKind::Roller)];
            let loads = [pressure(edge_target(&[S0]), P)];
            let inp = input(&mesh, &m, &fixtures, &loads, Dimension::Axisymmetric);
            levels.push(level(&inp, &lame_axi_world));
        }
        check_levels(
            &format!(
                "Lame axisymmetric {}",
                if quadratic { "Tri6" } else { "Tri3" }
            ),
            &levels,
        );
    }
}

/// 3D quarter tube r ∈ [50, 100], 10 mm long, rollers on the cuts and both ends, 10 MPa
/// on the bore; Tet4 and Tet10 (curved: mid nodes on the circles) at three mesh sizes.
#[test]
fn lame_3d_estimate_converges() {
    let m = steel();
    // Tet4: cells doubled each time from 2 × 4 × 1; Tet10: 2, 3 and 4 times 2 × 4 × 1
    // (the doubled fine Tet10 mesh would make a slow test).
    for (quadratic, steps) in [(false, [1, 2, 4]), (true, [2, 3, 4])] {
        let first = [2, 4, 1];
        let mut levels = Vec::new();
        for k in steps {
            let mesh = tube_mesh(
                RI,
                RO,
                10.0,
                90.0,
                [first[0] * k, first[1] * k, first[2] * k],
                quadratic,
            );
            let fixtures = [support(
                "Symmetry",
                PART,
                &[FaceId(3), FaceId(4), FaceId(5), FaceId(6)],
                FixtureKind::Roller,
            )];
            let loads = [Load {
                id: LoadId(2),
                name: "Bore".into(),
                suppressed: false,
                target: Target::Faces {
                    part: PART,
                    faces: vec![FaceId(1)],
                },
                kind: LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(P),
                },
            }];
            let inp = input(&mesh, &m, &fixtures, &loads, Dimension::Solid3d);
            levels.push(level(&inp, &lame_world));
        }
        check_levels(
            &format!("Lame 3D {}", if quadratic { "Tet10" } else { "Tet4" }),
            &levels,
        );
    }
}

/// Working out the estimate leaves every solved value as it was (it only reads them).
#[test]
fn the_estimate_changes_no_result() {
    let m = steel();
    let mesh = tube_mesh(RI, RO, 10.0, 90.0, [2, 4, 1], true);
    let fixtures = [support(
        "Symmetry",
        PART,
        &[FaceId(3), FaceId(4), FaceId(5), FaceId(6)],
        FixtureKind::Roller,
    )];
    let loads = [Load {
        id: LoadId(2),
        name: "Bore".into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: vec![FaceId(1)],
        },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(P),
        },
    }];
    let inp = input(&mesh, &m, &fixtures, &loads, Dimension::Solid3d);
    let r = solve(&inp, &RunControl::new()).unwrap();
    let before = r.clone();
    let est = error_estimate(&inp, &r).unwrap();
    assert_eq!(r, before);
    assert!(est.overall_percent > 0.0 && est.overall_percent < 100.0);
    // The hint names the bore or the outside (the stress varies most near the bore).
    let hint = est.refine_hint(
        &mesh,
        3,
        simplesim_core::error_estimate::DEFAULT_TARGET_PERCENT,
    );
    assert_eq!(hint.worst.len(), 3);
    assert!(hint.worst[0].percent >= hint.worst[1].percent);
    assert!(!hint.faces.is_empty());
    println!("hint: {hint:?}");
    volume_weighted_rms_is_overall(&est);
    // The volumes are those of the part: the quarter tube π/4 (b² − a²) h (curved Tet10
    // faces follow the circles closely, not exactly: within 0.1 %).
    let v: f64 = est.element_volume.iter().sum();
    let want = PI / 4.0 * (RO * RO - RI * RI) * 10.0;
    assert!((v - want).abs() < 1e-3 * want, "volume {v} vs {want}");
}

/// The plotted element percentages' volume-weighted root mean square is the overall
/// figure: √(Σ V_K P_K² / Σ V_K) = η.
fn volume_weighted_rms_is_overall(est: &simplesim_core::error_estimate::ErrorEstimate) {
    let v: f64 = est.element_volume.iter().sum();
    let rms = (est
        .element_percent
        .iter()
        .zip(&est.element_volume)
        .map(|(p, vk)| vk * p * p)
        .sum::<f64>()
        / v)
        .sqrt();
    assert!(
        (rms - est.overall_percent).abs() < 1e-10 * est.overall_percent,
        "{rms} vs {}",
        est.overall_percent
    );
}

/// 2D volumes use the energy integrals' measure: an axisymmetric wall strip's volumes add
/// up to π (b² − a²) L (the degree-4 rule integrates 2πr exactly on straight triangles),
/// and the volume-weighted RMS of the element percentages is the overall figure.
#[test]
fn axisymmetric_volumes_and_rms() {
    let m = steel();
    for quadratic in [false, true] {
        let mesh = mesh2d([8, 2], quadratic, axi_frame(), |s, t| {
            [RI + s * (RO - RI), 6.0 * t]
        });
        let fixtures = [edge_fixture(&[T0, T1], FixtureKind::Roller)];
        let loads = [pressure(edge_target(&[S0]), P)];
        let inp = input(&mesh, &m, &fixtures, &loads, Dimension::Axisymmetric);
        let r = solve(&inp, &RunControl::new()).unwrap();
        let est = error_estimate(&inp, &r).unwrap();
        let v: f64 = est.element_volume.iter().sum();
        let want = PI * (RO * RO - RI * RI) * 6.0;
        assert!((v - want).abs() < 1e-12 * want, "volume {v} vs {want}");
        volume_weighted_rms_is_overall(&est);
    }
}
