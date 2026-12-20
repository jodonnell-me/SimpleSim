//! Acceptance tests of 2D studies through `solve` and `run_study_2d` (issue #106):
//! plane stress, plane strain and axisymmetric on hand-built Tri3 / Tri6 meshes (no
//! Gmsh). The element-level tests (patch tests, rigid-body modes, load totals) are in
//! `src/tests2d.rs`. Reference values cite their sources; tolerances are those of the
//! issue.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::{moments_balance, steel};
use simplesim_core::run::{FeMesh, PlaneFrame, Point, RunControl};
use simplesim_core::*;
use simplesim_solver::{
    RunError, SolveError, SolveInput, SolvedFields, run_study, run_study_2d, solve,
};
use std::collections::BTreeMap;
use std::f64::consts::PI;

const E: f64 = 200_000.0;
const NU: f64 = 0.3;
const SECTION: SectionId = SectionId(1);

/// Edge ids of the parameter square's sides s = 0, s = 1, t = 0, t = 1.
const S0: EdgeId = EdgeId(1);
const S1: EdgeId = EdgeId(2);
const T0: EdgeId = EdgeId(3);
const T1: EdgeId = EdgeId(4);

fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

/// The moment balance check: made and passed in plane studies, not made in axisymmetric
/// ones (ring loads have no moment about the axis; see `MomentBalance`).
fn moments_2d(checks: &simplesim_core::run::SolveChecks, dim: Dimension) {
    if dim == Dimension::Axisymmetric {
        assert_eq!(checks.moment_balance, None, "axisymmetric: not checked");
    } else {
        moments_balance(checks);
    }
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A structured Tri3 / Tri6 mesh of the parameter square mapped by `map` into section
/// coordinates (u, v), placed in the world by `frame`. Triangles are counter-clockwise
/// in (u, v) when `map` keeps orientation; mid-edge nodes are mapped too (curved edges).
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

fn fixture(name: &str, e: &[EdgeId], kind: FixtureKind) -> Fixture {
    Fixture {
        id: FixtureId(1),
        name: name.into(),
        suppressed: false,
        target: edges(e),
        kind,
    }
}

fn load(name: &str, target: Target, kind: LoadKind) -> Load {
    Load {
        id: LoadId(1),
        name: name.into(),
        suppressed: false,
        target,
        kind,
    }
}

fn pressure(e: &[EdgeId], p: f64) -> Load {
    load(
        "Pressure",
        edges(e),
        LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(p),
        },
    )
}

fn run(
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

fn nodes_on(mesh: &FeMesh, e: EdgeId) -> Vec<usize> {
    let mut v: Vec<usize> = mesh.edge_segs[&e].iter().flatten().copied().collect();
    if mesh.is_quadratic() {
        // Mid nodes of the edge's segments.
        for &[a, b] in &mesh.edge_segs[&e] {
            for (t, m) in mesh.tris.iter().zip(&mesh.tri_mid) {
                for (k, [i, j]) in [[0, 1], [1, 2], [2, 0]].iter().enumerate() {
                    if (t[*i] == a && t[*j] == b) || (t[*i] == b && t[*j] == a) {
                        v.push(m[k]);
                    }
                }
            }
        }
    }
    v.sort_unstable();
    v.dedup();
    v
}

fn unit(a: Point) -> Point {
    let l = dot(a, a).sqrt();
    a.map(|x| x / l)
}

/// Plane stress cantilever in a tilted plane (u = (1, 1, 0)/√2, v = Z): L = 10, h = 1,
/// t = 2 mm, Tri6 40 × 4 cells, end s = 0 fixed, force P = 1 N along −v on the end
/// s = 1 (total on the plate thickness). Reference: Timoshenko beam theory
/// δ = P L³/(3 E I) + P L/(κ G A), I = t h³/12, A = t h, κ = 5/6 (Timoshenko & Goodier,
/// *Theory of Elasticity*, 3rd ed., §21 — to be checked). Tip deflection within 1 %.
/// Also: no movement out of the plane, σ_nn = 0, reaction = −load, force balance.
#[test]
fn cantilever_in_a_tilted_plane() {
    let (l, h, t, p) = (10.0, 1.0, 2.0, 1.0);
    let frame = PlaneFrame {
        origin: [10.0, 20.0, 30.0],
        u: unit([1.0, 1.0, 0.0]),
        v: [0.0, 0.0, 1.0],
    };
    let mesh = mesh2d([40, 4], true, frame, |s, tt| [s * l, tt * h]);
    let force = frame.v.map(|x| -p * x);
    let loads = [load(
        "Tip",
        edges(&[S1]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v3(force[0], force[1], force[2]),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    )];
    let fixtures = [fixture("Wall", &[S0], FixtureKind::Fixed)];
    let r = run(
        &mesh,
        Dimension::PlaneStress { thickness: t },
        &fixtures,
        &loads,
    )
    .unwrap();
    let end = nodes_on(&mesh, S1);
    let tip = end
        .iter()
        .map(|&i| dot(r.displacement[i], frame.v))
        .sum::<f64>()
        / end.len() as f64;
    let g = E / (2.0 * (1.0 + NU));
    let i_ = t * h.powi(3) / 12.0;
    let want = -(p * l.powi(3) / (3.0 * E * i_) + p * l / (5.0 / 6.0 * g * t * h));
    let err = (tip - want).abs() / want.abs();
    println!(
        "2D cantilever tip {tip:e} vs {want:e}: {:.3} %",
        100.0 * err
    );
    assert!(err < 0.01);
    let n = frame.normal();
    let smax = r.von_mises.iter().copied().fold(0.0, f64::max);
    for (d, s) in r.displacement.iter().zip(&r.stress) {
        assert!(dot(*d, n).abs() < 1e-12 * want.abs());
        assert!(frame.stress_to_section(s)[2].abs() < 1e-9 * smax);
    }
    for k in 0..3 {
        assert!((r.applied_total[k] - force[k]).abs() < 1e-12);
        assert!((r.reaction_total[k] + force[k]).abs() < 1e-8);
        assert!((r.support_reactions[0][k] + force[k]).abs() < 1e-8);
    }
    assert!(r.checks.force_balance < 1e-9, "{:?}", r.checks);
    assert!(r.checks.residual < 1e-9, "{:?}", r.checks);
    // Moment balance (issue #245): about the centre of the strip, c = (L/2, h/2) in the
    // plane, the tip load −P v acts at (L, v) with arm (L/2, v − h/2), so its moment
    // about the normal is (L/2)(−P) = −P L / 2 (statics); the wall's is +P L / 2. Both
    // along the normal, to 1e-6 relative.
    let m = moments_balance(&r.checks);
    let c = frame.to_world([l / 2.0, h / 2.0]);
    for k in 0..3 {
        assert!((m.reference[k] - c[k]).abs() < 1e-12 * l, "{m:?}");
        assert!(
            (m.applied[k] + p * l / 2.0 * n[k]).abs() < 1e-6 * p * l,
            "{m:?}"
        );
        assert!(
            (m.reaction[k] - p * l / 2.0 * n[k]).abs() < 1e-6 * p * l,
            "{m:?}"
        );
    }
}

/// Lamé thick cylinder (Timoshenko & Goodier, 3rd ed., §28 — to be checked): with
/// A = p a²/(b² − a²), B = p a² b²/(b² − a²), σ_θθ = A + B/r² and, in plane strain,
/// u_r = (1 + ν)/E · ((1 − 2ν) A r + B/r).
fn lame(p: f64, a: f64, b: f64, r: f64) -> (f64, f64) {
    let aa = p * a * a / (b * b - a * a);
    let bb = p * a * a * b * b / (b * b - a * a);
    (
        (1.0 + NU) / E * ((1.0 - 2.0 * NU) * aa * r + bb / r),
        aa + bb / (r * r),
    )
}

const RI: f64 = 50.0;
const RO: f64 = 100.0;
const P: f64 = 10.0;

/// Axisymmetric frame: axis along world Z through the origin, radial direction X.
fn axi_frame() -> PlaneFrame {
    PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    }
}

/// Axisymmetric Lamé cylinder through `solve`: wall strip r ∈ [50, 100], a ∈ [0, 6],
/// Tri6 16 × 2, rollers on both ends (plane strain along the axis), 10 MPa on the bore.
/// Bore u_r within 0.1 %, hoop stress at the bore within 1 % (from the world tensor via
/// `stress_to_section`). Axial totals are zero and balance.
#[test]
fn lame_axisymmetric_solve() {
    let frame = axi_frame();
    let mesh = mesh2d([16, 2], true, frame, |s, t| [RI + s * (RO - RI), 6.0 * t]);
    let fixtures = [fixture("Ends", &[T0, T1], FixtureKind::Roller)];
    let r = run(
        &mesh,
        Dimension::Axisymmetric,
        &fixtures,
        &[pressure(&[S0], P)],
    )
    .unwrap();
    let (u_want, hoop_want) = lame(P, RI, RO, RI);
    for i in nodes_on(&mesh, S0) {
        let ur = dot(r.displacement[i], frame.u);
        let hoop = frame.stress_to_section(&r.stress[i])[2];
        let (eu, eh) = (
            (ur - u_want).abs() / u_want,
            (hoop - hoop_want).abs() / hoop_want,
        );
        assert!(eu < 1e-3, "bore u_r {ur} vs {u_want}");
        assert!(eh < 1e-2, "hoop {hoop} vs {hoop_want}");
    }
    // Radial forces cancel round the circle: the totals are axial, and zero here.
    assert!(dot(r.applied_total, r.applied_total).sqrt() < 1e-9);
    assert!(dot(r.reaction_total, r.reaction_total).sqrt() < 1e-6);
    assert!(r.checks.residual < 1e-9);
}

/// A solid cylinder (r ∈ [0, 10], a ∈ [0, 20]) standing on a roller, pressure p on the
/// top: the exact solution σ_aa = −p, σ_rr = σ_θθ = 0, u_r = ν p r / E is in the element
/// space, so it is reproduced to rounding (1e-9 of p), axis nodes included (their u_r = 0
/// is set automatically). The roller carries the whole axial load p π R² and the
/// automatic axis support carries none.
#[test]
fn solid_cylinder_on_the_axis() {
    let (rad, h, p) = (10.0, 20.0, 5.0);
    let frame = axi_frame();
    for quadratic in [false, true] {
        let mesh = mesh2d([4, 6], quadratic, frame, |s, t| [rad * s, h * t]);
        let fixtures = [fixture("Floor", &[T0], FixtureKind::Roller)];
        let r = run(
            &mesh,
            Dimension::Axisymmetric,
            &fixtures,
            &[pressure(&[T1], p)],
        )
        .unwrap();
        for (i, x) in mesh.nodes.iter().enumerate() {
            let s = frame.stress_to_section(&r.stress[i]);
            for (k, want) in [(0, 0.0), (1, -p), (2, 0.0), (3, 0.0)] {
                assert!(
                    (s[k] - want).abs() < 1e-9 * p,
                    "q{quadratic} node {i} {k}: {s:?}"
                );
            }
            let ur = dot(r.displacement[i], frame.u);
            assert!((ur - NU * p * x[0] / E).abs() < 1e-10 * NU * p * rad / E);
        }
        let total = p * PI * rad * rad;
        assert!((r.applied_total[2] + total).abs() < 1e-10 * total);
        assert!((r.support_reactions[0][2] - total).abs() < 1e-8 * total);
        assert!((r.reaction_total[2] - total).abs() < 1e-8 * total);
        assert!(r.checks.force_balance < 1e-9);
        assert_eq!(r.checks.moment_balance, None, "axisymmetric: not checked");
    }
}

/// Plane-strain Lamé quarter ring through `solve` (curved Tri6 16 × 24, symmetry rollers
/// on the straight edges, 10 MPa on the bore): bore u_r within 0.1 %, hoop within 1 %;
/// σzz = ν (σxx + σyy) at every node to 1e-12 (world tensor, plane = XY).
#[test]
fn lame_plane_strain_quarter_ring_solve() {
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let mesh = mesh2d([16, 24], true, frame, |s, t| {
        let (rr, th) = (RI + s * (RO - RI), t * PI / 2.0);
        [rr * th.cos(), rr * th.sin()]
    });
    let fixtures = [fixture("Symmetry", &[T0, T1], FixtureKind::Roller)];
    let r = run(
        &mesh,
        Dimension::PlaneStrain,
        &fixtures,
        &[pressure(&[S0], P)],
    )
    .unwrap();
    let (u_want, hoop_want) = lame(P, RI, RO, RI);
    for i in nodes_on(&mesh, S0) {
        let x = mesh.nodes[i];
        let rr = x[0].hypot(x[1]);
        let (c, s) = (x[0] / rr, x[1] / rr);
        let d = r.displacement[i];
        let ur = d[0] * c + d[1] * s;
        let st = r.stress[i];
        let hoop = st[0] * s * s + st[1] * c * c - 2.0 * st[3] * s * c;
        assert!(
            (ur - u_want).abs() / u_want < 1e-3,
            "bore u {ur} vs {u_want}"
        );
        assert!(
            (hoop - hoop_want).abs() / hoop_want < 1e-2,
            "hoop {hoop} vs {hoop_want}"
        );
    }
    let scale = r
        .stress
        .iter()
        .flat_map(|s| [s[0].abs(), s[1].abs()])
        .fold(0.0, f64::max);
    for s in &r.stress {
        assert!((s[2] - NU * (s[0] + s[1])).abs() < 1e-12 * scale);
        assert!(s[4].abs() < 1e-12 * scale && s[5].abs() < 1e-12 * scale);
    }
    // Force balance; the pressure on the quarter bore totals p·R_i in X and in Y.
    assert!(r.checks.force_balance < 1e-9, "{:?}", r.checks);
    moments_balance(&r.checks);
    assert!((r.applied_total[0] - P * RI).abs() < 1e-9 * P * RI);
}

/// Gravity totals through `solve`: ρ a V with V = t A (plane stress), A per 1 mm (plane
/// strain), π (r₂² − r₁²) h (axisymmetric, Pappus), to 1e-10; a pressure on the axial
/// end of an axisymmetric strip totals p π (r₂² − r₁²).
#[test]
fn load_totals_through_solve() {
    let (r1, r2, h) = (4.0, 9.0, 3.0);
    let frame = axi_frame();
    let rho = steel().density;
    let g = 9806.65;
    for quadratic in [false, true] {
        let mesh = mesh2d([5, 3], quadratic, frame, |s, t| [r1 + s * (r2 - r1), h * t]);
        let gravity = load(
            "Weight",
            Target::Body,
            LoadKind::Gravity {
                acceleration: v3(0.0, 0.0, -g),
            },
        );
        let fixtures = [fixture("Floor", &[T0], FixtureKind::Fixed)];
        for (dim, vol) in [
            (
                Dimension::PlaneStress { thickness: 1.5 },
                1.5 * (r2 - r1) * h,
            ),
            (Dimension::PlaneStrain, (r2 - r1) * h),
            (Dimension::Axisymmetric, PI * (r2 * r2 - r1 * r1) * h),
        ] {
            let r = run(&mesh, dim, &fixtures, std::slice::from_ref(&gravity)).unwrap();
            let want = -rho * g * vol;
            assert!(
                (r.applied_total[2] - want).abs() < 1e-10 * want.abs(),
                "{dim:?}"
            );
            assert!(r.applied_total[0].abs() < 1e-10 * want.abs());
            assert!(r.checks.force_balance < 1e-9);
            moments_2d(&r.checks, dim);
        }
        let r = run(
            &mesh,
            Dimension::Axisymmetric,
            &fixtures,
            &[pressure(&[T1], 2.0)],
        )
        .unwrap();
        let want = -2.0 * PI * (r2 * r2 - r1 * r1);
        assert!((r.applied_total[2] - want).abs() < 1e-10 * want.abs());
    }
}

/// Free parts are found before solving, with 2D rigid motions: plane studies have two
/// slides and a spin, axisymmetric studies only the slide along the axis.
#[test]
fn free_motion_in_2d() {
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let mesh = mesh2d([4, 2], false, frame, |s, t| [10.0 + 20.0 * s, 8.0 * t]);
    let push = [pressure(&[T1], 1.0)];
    // A roller on the bottom edge holds Y and the spin; X is free.
    let roller = [fixture("Floor", &[T0], FixtureKind::Roller)];
    let err = run(&mesh, Dimension::PlaneStrain, &roller, &push).unwrap_err();
    assert_eq!(
        err.to_string(),
        "The part can slide in X \u{2014} add a fixture or roller."
    );
    // Axisymmetric (axis = Y here): the same roller holds the axial slide, so it solves.
    assert!(run(&mesh, Dimension::Axisymmetric, &roller, &push).is_ok());
    // A roller on the bore holds only radial movement: free to slide along the axis.
    let bore = [fixture("Bore", &[S0], FixtureKind::Roller)];
    let err = run(&mesh, Dimension::Axisymmetric, &bore, &push).unwrap_err();
    assert_eq!(
        err.to_string(),
        "The part can slide along the axis \u{2014} add a fixture or roller."
    );
    // Plane: rollers on two parallel edges leave the slide along them free.
    let walls = [fixture("Walls", &[S0, S1], FixtureKind::Roller)];
    let err = run(
        &mesh,
        Dimension::PlaneStress { thickness: 1.0 },
        &walls,
        &push,
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "The part can slide in Y \u{2014} add a fixture or roller."
    );
}

/// What a 2D study refuses, in plain English.
#[test]
fn refusals_in_2d() {
    let frame = axi_frame();
    let mesh = mesh2d([2, 2], false, frame, |s, t| [5.0 + s, t]);
    let fixed = [fixture("Floor", &[T0], FixtureKind::Fixed)];
    let off_plane = load(
        "Push",
        edges(&[T1]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v3(0.0, 5.0, 1.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    );
    let err = run(&mesh, Dimension::PlaneStrain, &fixed, &[off_plane]).unwrap_err();
    assert!(
        err.to_string()
            .contains("must lie in the plane of the 2D shape"),
        "{err}"
    );
    let sideways = load(
        "Weight",
        Target::Body,
        LoadKind::Gravity {
            acceleration: v3(-9806.65, 0.0, 0.0),
        },
    );
    let err = run(&mesh, Dimension::Axisymmetric, &fixed, &[sideways]).unwrap_err();
    assert!(
        err.to_string().contains("gravity must act along the axis"),
        "{err}"
    );
    let err = run(&mesh, Dimension::Solid3d, &fixed, &[pressure(&[T1], 1.0)]).unwrap_err();
    assert!(err.to_string().contains("given a 2D mesh"), "{err}");
    let faces = Fixture {
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(1)],
        },
        ..fixed[0].clone()
    };
    let err = run(
        &mesh,
        Dimension::PlaneStrain,
        &[faces],
        &[pressure(&[T1], 1.0)],
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("pick edges of the 2D shape"),
        "{err}"
    );
    // A shape on the far side of the axis.
    let across = mesh2d([2, 2], false, frame, |s, t| [-0.5 + s, t]);
    let err = run(
        &across,
        Dimension::Axisymmetric,
        &fixed,
        &[pressure(&[T1], 1.0)],
    )
    .unwrap_err();
    assert!(err.to_string().contains("across the axis"), "{err}");
}

/// The whole pipeline: a project with an axisymmetric study (NewStudy2d), edge targets
/// and a material, run by `run_study_2d` with a mesher callback that leaves `plane`
/// unset. Results equal a direct `solve` on the same mesh to 1e-12, carry the dimension,
/// and give section components and hoop stress. `run_study` refuses the 2D study.
#[test]
fn run_study_2d_pipeline() {
    let mut s = Session::new(Project::new("Ring"));
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Ring".into(),
            step: StepFile::new("ring.step", b"STEP".to_vec()),
            faces: Vec::new(),
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    let out = s
        .apply(Command::NewStudy2d {
            name: "Ring 2D".into(),
            dimension: Dimension::Axisymmetric,
            part,
            section_name: "Ring section".into(),
            source: SectionSource::Plane {
                origin: v3(0.0, 0.0, 0.0),
                normal: v3(0.0, -1.0, 0.0),
            },
            axes: InPlaneAxes {
                u: v3(1.0, 0.0, 0.0),
                v: v3(0.0, 0.0, 1.0),
            },
            axis: Some(Axis {
                origin: v3(0.0, 0.0, 0.0),
                direction: v3(0.0, 0.0, 1.0),
            }),
            edges: Vec::new(),
        })
        .unwrap();
    let section = SectionId(out.created[0]);
    let study = StudyId(out.created[1]);
    let mat = MaterialId(
        s.apply(Command::AddMaterial { material: steel() })
            .unwrap()
            .created[0],
    );
    s.apply(Command::SetStudyMaterial {
        study,
        material: Some(mat),
    })
    .unwrap();
    let on = |e: &[EdgeId]| Target::Edges {
        section,
        edges: e.to_vec(),
    };
    s.apply(Command::AddFixture {
        study,
        name: "Ends".into(),
        target: on(&[T0, T1]),
        kind: FixtureKind::Roller,
    })
    .unwrap();
    s.apply(Command::AddLoad {
        study,
        name: "Bore pressure".into(),
        target: on(&[S0]),
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(P),
        },
    })
    .unwrap();
    let mut mesh = mesh2d([8, 2], true, axi_frame(), |a, t| {
        [RI + a * (RO - RI), 6.0 * t]
    });
    mesh.plane = None;
    let p = s.project();
    assert!(matches!(
        run_study(p, study, |_, _, _| Ok(mesh.clone()), &RunControl::new()),
        Err(RunError::WrongMesher(_))
    ));
    let r = run_study_2d(
        p,
        study,
        |pt, sec, _settings, _c| {
            assert_eq!(pt.id, part);
            assert_eq!(sec.id, section);
            Ok(mesh.clone())
        },
        &RunControl::new(),
    )
    .unwrap();
    assert_eq!(r.dimension, Dimension::Axisymmetric);
    assert_eq!(r.mesh.plane, Some(axi_frame()));
    let st = p.study(study).unwrap();
    let direct = solve(
        &SolveInput {
            material_orientation: None,
            mesh: &r.mesh,
            material: &steel(),
            fixtures: &p.fixture_cell(st.fixture_cell).unwrap().fixtures,
            loads: &p.load_cell(st.load_cell).unwrap().loads,
            face_groups: &p.face_groups,
            dimension: st.dimension,
            edge_groups: &p.edge_groups,
            part_faces: &[],
            coordinate_systems: &[],
        },
        &RunControl::new(),
    )
    .unwrap();
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1e-300);
    for (a, b) in r.displacement.iter().zip(&direct.displacement) {
        assert!((0..3).all(|k| close(a[k], b[k])));
    }
    let hoop = r.hoop_stress().unwrap();
    let comps = r.section_components().unwrap();
    let (_, hoop_want) = lame(P, RI, RO, RI);
    let bore = nodes_on(&r.mesh, S0);
    for i in bore {
        assert_eq!(hoop[i], comps[i][2]);
        assert!(
            (hoop[i] - hoop_want).abs() / hoop_want < 0.05,
            "{}",
            hoop[i]
        );
    }
}

/// Rollers on two edges that meet at a corner hold that corner along both normals:
/// a block on rollers (left and bottom) pushed by a pressure p on its right edge is in
/// uniaxial stress σxx = −p (plane strain adds σzz = −ν p), reproduced to 1e-10. In the
/// axisymmetric case the left edge is the axis and the block a solid cylinder, where a
/// uniform σ_rr is not in equilibrium, so it is pushed on the top edge: σ_aa = −p (world
/// stress order xx, yy, zz = rr, aa, θθ here).
#[test]
fn rollers_meeting_at_a_corner() {
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let p = 7.0;
    for quadratic in [false, true] {
        let mesh = mesh2d([3, 2], quadratic, frame, |s, t| [6.0 * s, 4.0 * t]);
        let rollers = [fixture("Rollers", &[S0, T0], FixtureKind::Roller)];
        for (dim, edge, want) in [
            (
                Dimension::PlaneStress { thickness: 2.0 },
                S1,
                [-p, 0.0, 0.0],
            ),
            (Dimension::PlaneStrain, S1, [-p, 0.0, -NU * p]),
            (Dimension::Axisymmetric, T1, [0.0, -p, 0.0]),
        ] {
            let r = run(&mesh, dim, &rollers, &[pressure(&[edge], p)]).unwrap();
            for s in &r.stress {
                for (k, w) in [(0, want[0]), (1, want[1]), (2, want[2]), (3, 0.0)] {
                    assert!((s[k] - w).abs() < 1e-10 * p, "{dim:?} q{quadratic}: {s:?}");
                }
            }
            assert!(r.checks.force_balance < 1e-9);
            moments_2d(&r.checks, dim);
        }
    }
}

/// Closed-end thick cylinder, axisymmetric: wall strip r ∈ [a, b] = [50, 100],
/// z ∈ [0, 6], Tri6 16 × 2, bore pressure p = 10 MPa, roller on the bottom edge, and on
/// the top edge the pull of the end cap spread over the wall (a pressure of −A, i.e.
/// tension A).
///
/// Reference, derived here: the end cap carries p π a², spread over the wall area
/// π (b² − a²), so σ_zz = A = p a²/(b² − a²), uniform. The radial and hoop stresses are
/// Lamé's, σ_rr = A − B/r², σ_θθ = A + B/r² with B = p a² b²/(b² − a²) (they satisfy
/// dσ_rr/dr + (σ_rr − σ_θθ)/r = 0, σ_rr(a) = −p, σ_rr(b) = 0). Hooke's law then gives a
/// uniform ε_zz = (σ_zz − ν(σ_rr + σ_θθ))/E = (1 − 2ν) A / E (compatible with plane
/// sections), and u_r = r ε_θθ = (r/E)(σ_θθ − ν(σ_rr + σ_zz)) = ((1 − 2ν) A r + (1 + ν) B/r)/E.
/// Checks: σ_zz = A at every node within 1 %, bore u_r within 0.1 %, bore hoop within 1 %,
/// top-edge axial movement ε_zz h within 0.1 %.
#[test]
fn lame_closed_ends_axisymmetric() {
    let (a, b, h) = (RI, RO, 6.0);
    let aa = P * a * a / (b * b - a * a);
    let bb = P * a * a * b * b / (b * b - a * a);
    let frame = axi_frame();
    let mesh = mesh2d([16, 2], true, frame, |s, t| [a + s * (b - a), h * t]);
    let fixtures = [fixture("Floor", &[T0], FixtureKind::Roller)];
    let loads = [pressure(&[S0], P), pressure(&[T1], -aa)];
    let r = run(&mesh, Dimension::Axisymmetric, &fixtures, &loads).unwrap();
    for s in &r.stress {
        let szz = frame.stress_to_section(s)[1];
        assert!((szz - aa).abs() / aa < 1e-2, "σ_zz {szz} vs {aa}");
    }
    let u_want = ((1.0 - 2.0 * NU) * aa * a + (1.0 + NU) * bb / a) / E;
    let hoop_want = aa + bb / (a * a);
    for i in nodes_on(&mesh, S0) {
        let ur = dot(r.displacement[i], frame.u);
        let hoop = frame.stress_to_section(&r.stress[i])[2];
        assert!(
            (ur - u_want).abs() / u_want < 1e-3,
            "bore u_r {ur} vs {u_want}"
        );
        assert!(
            (hoop - hoop_want).abs() / hoop_want < 1e-2,
            "hoop {hoop} vs {hoop_want}"
        );
    }
    let w_want = (1.0 - 2.0 * NU) * aa / E * h;
    for i in nodes_on(&mesh, T1) {
        let w = dot(r.displacement[i], frame.v);
        assert!((w - w_want).abs() / w_want < 1e-3, "top w {w} vs {w_want}");
    }
    // The end-cap pull p π a² is the axial total, carried by the floor.
    let total = P * PI * a * a;
    assert!((r.applied_total[2] - total).abs() < 1e-9 * total);
    assert!(r.checks.force_balance < 1e-9);
    assert_eq!(r.checks.moment_balance, None, "axisymmetric: not checked");
}

/// A pulling force of `f` N along +u on edge S1.
fn pull_u(f: f64, frame: &PlaneFrame) -> Load {
    let w = frame.u.map(|c| c * f);
    load(
        "Pull",
        edges(&[S1]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v3(w[0], w[1], w[2]),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    )
}

/// Elastic support in plane stress and plane strain (issue #152): a bar L = 100 mm,
/// h = 10 mm in the XY plane, held only by an elastic support k = 400 N/mm³ on its end
/// x = 0 and a roller on y = 0, pulled by F = 1000 N on x = L.
///
/// Statics: the springs carry the pull F over the end's area A (plane stress A = t h
/// with t = 2 mm; plane strain A = h per 1 mm of depth), so the end moves F / (k A); the
/// bar stretches by F L / (E' A) with E' = E (plane stress) or E / (1 − ν²) (plane strain,
/// ε_x = (1 − ν²) σ_x / E from Hooke's law with ε_z = 0; Gere & Goodno, *Mechanics of
/// Materials*, ch. 7, Hooke's law in three dimensions — to be checked). The fields are
/// linear, so Tri3 and Tri6 are exact: gated at the issue's 1 % and at 1e-6.
#[test]
fn elastic_support_plane_stress_and_plane_strain() {
    let (l, h, t, f, k) = (100.0, 10.0, 2.0, 1000.0, 400.0);
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let springs = fixture(
        "Springs",
        &[S0],
        FixtureKind::Elastic {
            stiffness_per_area: k,
        },
    );
    let floor = fixture("Floor", &[T0], FixtureKind::Roller);
    for quadratic in [false, true] {
        let mesh = mesh2d([10, 2], quadratic, frame, |s, tt| [l * s, h * tt]);
        for (dim, area, e_eff) in [
            (Dimension::PlaneStress { thickness: t }, t * h, E),
            (Dimension::PlaneStrain, h, E / (1.0 - NU * NU)),
        ] {
            let want = f / (k * area) + f * l / (e_eff * area);
            let r = run(
                &mesh,
                dim,
                &[springs.clone(), floor.clone()],
                &[pull_u(f, &frame)],
            )
            .unwrap();
            let mut worst = 0.0_f64;
            for i in nodes_on(&mesh, S1) {
                worst = worst.max((r.displacement[i][0] - want).abs() / want);
            }
            println!(
                "elastic 2D {dim:?} {}: tip ux expected {want} mm, worst error {:.2e} %",
                mesh.element_name(),
                100.0 * worst
            );
            // Exact up to round-off, so far inside the issue's 1 %.
            assert!(worst < 1e-6, "{dim:?}: {worst:e}");
            assert!((r.support_reactions[0][0] + f).abs() < 1e-6 * f);
            assert!(r.checks.force_balance < 1e-9, "{:?}", r.checks);
            moments_2d(&r.checks, dim);
        }
    }
}

/// Elastic support, axisymmetric: a solid round bar R = 5 mm, L = 100 mm along the axis,
/// standing on an elastic support k = 400 N/mm³ over its bottom end, pulled by
/// F = 10 000 N (total round the circle) along the axis at the top. The end area is
/// A = π R², so (statics and Hooke's law as above) the top moves F / (k A) + F L / (E A)
/// along the axis; the exact field (u_a linear in a, u_r = −ν σ r / E) is in the element
/// space, so Tri3 and Tri6 are exact. The radial movement is free at the springs (they
/// act along the normal only), so the bar narrows freely. Gated at 1 % and at 1e-6.
#[test]
fn elastic_support_axisymmetric() {
    let (rad, l, f, k) = (5.0, 100.0, 10_000.0, 400.0);
    let frame = axi_frame();
    let area = PI * rad * rad;
    let want = f / (k * area) + f * l / (E * area);
    let springs = fixture(
        "Springs",
        &[T0],
        FixtureKind::Elastic {
            stiffness_per_area: k,
        },
    );
    let top = load(
        "Pull",
        edges(&[T1]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v3(0.0, 0.0, f),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    );
    for quadratic in [false, true] {
        let mesh = mesh2d([2, 10], quadratic, frame, |s, t| [rad * s, l * t]);
        let r = run(
            &mesh,
            Dimension::Axisymmetric,
            std::slice::from_ref(&springs),
            std::slice::from_ref(&top),
        )
        .unwrap();
        let mut worst = 0.0_f64;
        for i in nodes_on(&mesh, T1) {
            worst = worst.max((r.displacement[i][2] - want).abs() / want);
            let rr = dot(mesh.nodes[i], frame.u);
            let ur = dot(r.displacement[i], frame.u);
            assert!((ur + NU * f / area * rr / E).abs() < 1e-9 * NU * f / area * rad / E);
        }
        println!(
            "elastic axisymmetric {}: top ua expected {want} mm, worst error {:.2e} %",
            mesh.element_name(),
            100.0 * worst
        );
        // Exact up to round-off, so far inside the issue's 1 %.
        assert!(worst < 1e-6, "{worst:e}");
        assert!((r.support_reactions[0][2] + f).abs() < 1e-6 * f);
        assert!((r.reaction_total[2] + f).abs() < 1e-6 * f);
        assert!(r.checks.force_balance < 1e-9, "{:?}", r.checks);
        assert_eq!(r.checks.moment_balance, None, "axisymmetric: not checked");
    }
}

/// Prescribed displacement in 2D (issue #152): the bar of
/// `elastic_support_plane_stress_and_plane_strain` on rollers at x = 0 and y = 0, its end
/// x = L moved by δ = 0.05 mm. Plane stress: σ_x = E δ / L = 100 MPa exactly (Hooke's
/// law, Gere & Goodno eq. 2-3), so the moved end needs the force σ_x t h = 2000 N.
/// Axisymmetric: a solid bar R = 5 mm, L = 100 mm on a roller at its foot, top moved
/// by δ along the axis: σ_a = E δ / L = 100 MPa and the force is σ_a π R² = 7853.98 N.
/// Linear fields, so exact for Tri3 and Tri6 (1e-8).
#[test]
fn prescribed_displacement_in_2d() {
    let (l, h, t, delta) = (100.0, 10.0, 2.0, 0.05);
    let sigma = E * delta / l;
    let plane = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let moved = |x: Option<f64>, z: Option<f64>| {
        fixture(
            "Moved end",
            &[S1],
            FixtureKind::Displacement {
                x,
                y: None,
                z,
                system: None,
            },
        )
    };
    for quadratic in [false, true] {
        let mesh = mesh2d([10, 2], quadratic, plane, |s, tt| [l * s, h * tt]);
        let fixtures = [
            fixture("Walls", &[S0, T0], FixtureKind::Roller),
            moved(Some(delta), None),
        ];
        let r = run(
            &mesh,
            Dimension::PlaneStress { thickness: t },
            &fixtures,
            &[],
        )
        .unwrap();
        for s in &r.stress {
            assert!((s[0] - sigma).abs() < 1e-8 * sigma, "{s:?}");
            assert!(s[1].abs() < 1e-8 * sigma && s[3].abs() < 1e-8 * sigma);
        }
        let force = sigma * t * h;
        assert!((r.support_reactions[1][0] - force).abs() < 1e-8 * force);
        assert!((r.support_reactions[0][0] + force).abs() < 1e-8 * force);

        let (rad, frame) = (5.0, axi_frame());
        let mesh = mesh2d([2, 10], quadratic, frame, |s, tt| [rad * s, l * tt]);
        let top = fixture(
            "Moved top",
            &[T1],
            FixtureKind::Displacement {
                x: None,
                y: None,
                z: Some(delta),
                system: None,
            },
        );
        let fixtures = [fixture("Floor", &[T0], FixtureKind::Roller), top];
        let r = run(&mesh, Dimension::Axisymmetric, &fixtures, &[]).unwrap();
        for s in &r.stress {
            let sec = frame.stress_to_section(s);
            assert!((sec[1] - sigma).abs() < 1e-8 * sigma, "{sec:?}");
            assert!(sec[0].abs() < 1e-8 * sigma && sec[2].abs() < 1e-8 * sigma);
        }
        let force = sigma * PI * rad * rad;
        assert!((r.support_reactions[1][2] - force).abs() < 1e-8 * force);
    }
}

/// 2D: a hinge is refused ("3D studies only"); an elastic support on one straight edge
/// holds the movement across it and the spin, not the slide along it.
#[test]
fn hinge_refused_and_elastic_free_motion_in_2d() {
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let mesh = mesh2d([4, 2], false, frame, |s, t| [20.0 * s, 8.0 * t]);
    let push = [pressure(&[S1], 1.0)];
    let pin = [fixture("Pin", &[S0], FixtureKind::Hinge)];
    let err = run(&mesh, Dimension::PlaneStrain, &pin, &push).unwrap_err();
    assert!(err.to_string().contains("3D studies only"), "{err}");
    let springs = [fixture(
        "Springs",
        &[S0],
        FixtureKind::Elastic {
            stiffness_per_area: 5.0,
        },
    )];
    let err = run(&mesh, Dimension::PlaneStrain, &springs, &push).unwrap_err();
    assert_eq!(
        err.to_string(),
        "The part can slide in Y \u{2014} add a fixture or roller."
    );
    // Axisymmetric (axis = Y): springs on the bottom edge hold the axial slide.
    let floor = [fixture(
        "Springs",
        &[T0],
        FixtureKind::Elastic {
            stiffness_per_area: 5.0,
        },
    )];
    assert!(
        run(
            &mesh,
            Dimension::Axisymmetric,
            &floor,
            &[pressure(&[T1], 1.0)]
        )
        .is_ok()
    );
    // Springs on the bore alone (radial only) leave the axial slide free.
    let err = run(&mesh, Dimension::Axisymmetric, &springs, &push).unwrap_err();
    assert!(err.to_string().contains("slide along the axis"), "{err}");
}

fn cross3(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Strain in 2D (issue #155): a bar on rollers at u = 0 and v = 0 pulled along u
/// (σ = 100 MPa), Tri3 and Tri6. Hooke's law (Gere & Goodno, *Mechanics of Materials*,
/// ch. 7, Hooke's law in three dimensions — to be checked):
/// - plane stress: εxx = σ/E, εyy = εzz = −ν σ/E (εzz from σzz = 0);
/// - plane strain (εzz = 0, σzz = ν σ): εxx = (1 − ν²) σ/E, εyy = −ν (1 + ν) σ/E;
/// - axisymmetric rod pulled along its axis: ε_axial = σ/E, ε_r = ε_θ = −ν σ/E (the hoop
///   strain u_r / r lands on the world Y axis, the section normal).
///
/// No shear. Linear fields: exact to round-off (1e-9 of σ/E).
#[test]
fn uniaxial_strain_in_2d() {
    let (l, h, t, sigma) = (100.0, 10.0, 2.0, 100.0);
    let e = sigma / E;
    let plane = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let walls = [fixture("Walls", &[S0, T0], FixtureKind::Roller)];
    let check = |r: &SolvedFields, want: [f64; 6], what: &str| {
        let mut worst = 0.0_f64;
        for s in &r.strain {
            for k in 0..6 {
                worst = worst.max((s[k] - want[k]).abs() / e);
            }
        }
        println!("{what}: worst strain error {worst:e}");
        assert!(worst < 1e-9, "{what}: {worst:e}");
    };
    for quadratic in [false, true] {
        let mesh = mesh2d([10, 2], quadratic, plane, |s, tt| [l * s, h * tt]);
        let r = run(
            &mesh,
            Dimension::PlaneStress { thickness: t },
            &walls,
            &[pull_u(sigma * t * h, &plane)],
        )
        .unwrap();
        check(&r, [e, -NU * e, -NU * e, 0.0, 0.0, 0.0], "plane stress");
        let r = run(
            &mesh,
            Dimension::PlaneStrain,
            &walls,
            &[pull_u(sigma * h, &plane)],
        )
        .unwrap();
        check(
            &r,
            [
                (1.0 - NU * NU) * e,
                -NU * (1.0 + NU) * e,
                0.0,
                0.0,
                0.0,
                0.0,
            ],
            "plane strain",
        );
        let (rad, frame) = (5.0, axi_frame());
        let mesh = mesh2d([2, 10], quadratic, frame, |s, tt| [rad * s, l * tt]);
        let top = load(
            "Pull",
            edges(&[T1]),
            LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: v3(0.0, 0.0, sigma * PI * rad * rad),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        );
        let floor = [fixture("Floor", &[T0], FixtureKind::Roller)];
        let r = run(&mesh, Dimension::Axisymmetric, &floor, &[top]).unwrap();
        check(&r, [-NU * e, -NU * e, e, 0.0, 0.0, 0.0], "axisymmetric");
    }
}

/// Reaction moments in 2D, about the world origin (issue #155). Plane stress strip
/// L = 100, h = 10, t = 2 in a frame at o = (1, 2, 3) (u = X, v = Y), fixed at its end
/// s = 0, pulled down by P = 100 N (total) on s = 1: the fixture's force is +P along Y
/// and, by statics, its moment cancels the load's, −x_c × F with x_c = o + L u + h/2 v
/// the centre of the loaded edge. Axisymmetric rod (frame origin (1, 2, 3), axis along
/// Z) on a roller at its foot, pulled by F along the axis: the reaction −F Z acts on
/// the axis, so its moment is o × (−F Z). Both to 1e-9 (moment balance is exact).
#[test]
fn reaction_moments_in_2d() {
    let (l, h, t, p) = (100.0, 10.0, 2.0, 100.0);
    let o = [1.0, 2.0, 3.0];
    let plane = PlaneFrame {
        origin: o,
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let mesh = mesh2d([20, 2], true, plane, |s, tt| [l * s, h * tt]);
    let wall = [fixture("Wall", &[S0], FixtureKind::Fixed)];
    let down = load(
        "Down",
        edges(&[S1]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v3(0.0, -p, 0.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    );
    let r = run(
        &mesh,
        Dimension::PlaneStress { thickness: t },
        &wall,
        &[down],
    )
    .unwrap();
    let xc = [o[0] + l, o[1] + h / 2.0, o[2]];
    let want = cross3(xc, [0.0, p, 0.0]);
    println!(
        "2D wall moment {:?} (expected {want:?})",
        r.support_moments[0]
    );
    for k in 0..3 {
        assert!((r.support_reactions[0][k] - [0.0, p, 0.0][k]).abs() < 1e-9 * p);
        assert!((r.support_moments[0][k] - want[k]).abs() < 1e-9 * p * l);
    }

    let frame = PlaneFrame {
        origin: o,
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    let (rad, f) = (5.0, 1000.0);
    let mesh = mesh2d([2, 10], true, frame, |s, tt| [rad * s, l * tt]);
    let top = load(
        "Pull",
        edges(&[T1]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v3(0.0, 0.0, f),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    );
    let floor = [fixture("Floor", &[T0], FixtureKind::Roller)];
    let r = run(&mesh, Dimension::Axisymmetric, &floor, &[top]).unwrap();
    let want = cross3(o, [0.0, 0.0, -f]);
    for k in 0..3 {
        assert!(
            (r.support_moments[0][k] - want[k]).abs() < 1e-9 * f * 4.0,
            "{:?}",
            r.support_moments
        );
    }
}

/// Set movements and a force along a local coordinate system in a 2D study (issue #301).
/// Plane stress square 10 × 10 mm, 2 mm thick, in a tilted plane; a coordinate system
/// with x along the plane's u and y along its v (z the normal). Edge s = 0 set to 0 along
/// local x, edge t = 0 set to 0 along local y, 1000 N along local x on s = 1. Uniaxial
/// stress σ_uu = F/(t h) = 50 MPa, a linear field the elements reproduce exactly
/// (displacement u_u = σ s/E, u_v = −ν σ t/E): stress, displacement and the reaction in
/// the system's axes to 1e-9.
#[test]
fn local_system_in_a_tilted_plane() {
    let (l, th, f) = (10.0, 2.0, 1000.0);
    let frame = PlaneFrame {
        origin: [5.0, -3.0, 2.0],
        u: unit([1.0, 2.0, 2.0]),
        v: unit([2.0, -2.0, 1.0]),
    };
    let n = frame.normal();
    let cs = CoordinateSystem {
        id: CsId(3),
        name: "Plane axes".into(),
        definition: CsDefinition::Typed {
            origin: v3(0.0, 0.0, 0.0),
            angles_deg: [0.0; 3],
        },
        frame: simplesim_core::coords::Frame {
            origin: v3(0.0, 0.0, 0.0),
            x: v3(frame.u[0], frame.u[1], frame.u[2]),
            y: v3(frame.v[0], frame.v[1], frame.v[2]),
            z: v3(n[0], n[1], n[2]),
        },
    };
    let system = Some(cs.id);
    let mesh = mesh2d([4, 4], true, frame, |s, t| [s * l, t * l]);
    let fixtures = [
        fixture(
            "Left",
            &[S0],
            FixtureKind::Displacement {
                x: Some(0.0),
                y: None,
                z: None,
                system,
            },
        ),
        fixture(
            "Bottom",
            &[T0],
            FixtureKind::Displacement {
                x: None,
                y: Some(0.0),
                z: None,
                system,
            },
        ),
    ];
    let loads = [load(
        "Pull",
        edges(&[S1]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v3(f, 0.0, 0.0),
                system,
            },
            distribution: ForceDistribution::Total,
        },
    )];
    let r = solve(
        &SolveInput {
            material_orientation: None,
            mesh: &mesh,
            material: &steel(),
            fixtures: &fixtures,
            loads: &loads,
            face_groups: &[],
            dimension: Dimension::PlaneStress { thickness: th },
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: std::slice::from_ref(&cs),
        },
        &RunControl::new(),
    )
    .unwrap();
    let sigma = f / (th * l);
    for (i, p) in mesh.nodes.iter().enumerate() {
        let s = frame.stress_to_section(&r.stress[i]);
        assert!((s[0] - sigma).abs() < 1e-9 * sigma, "{s:?}");
        for k in 1..4 {
            assert!(s[k].abs() < 1e-9 * sigma, "{s:?}");
        }
        let [su, sv] = frame.to_local(*p);
        let want: Point =
            std::array::from_fn(|k| sigma / E * (su * frame.u[k] - NU * sv * frame.v[k]));
        for k in 0..3 {
            assert!((r.displacement[i][k] - want[k]).abs() < 1e-9 * sigma / E * l);
        }
    }
    let own = r.support_own[0].unwrap();
    assert!(
        (own[0] + f).abs() < 1e-9 * f && own[1].abs() < 1e-9 * f,
        "{own:?}"
    );
    assert!(own[2].abs() < 1e-9 * f, "{own:?}");
}
