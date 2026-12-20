//! Orthotropic materials through `solve` (issue #158): known answers on hand-built
//! meshes (no Gmsh). Hooke's law for an orthotropic solid in its own directions —
//! ε_i = σ_i / E_i along the pull, ε_j = −ν_ij σ_i / E_i across it (R. M. Jones,
//! *Mechanics of Composite Materials*, 2nd ed., ch. 2 — to be checked) — is the exact
//! answer of a uniaxial bar, a linear field the elements reproduce to round-off.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, PlaneFrame, Point, RunControl};
use simplesim_core::*;
use simplesim_solver::{SolveError, SolveInput, SolvedFields, solve, solve_with_extra_constraints};
use std::collections::BTreeMap;

const PART: PartId = PartId(1);

/// Distinct values in every slot, positive definite (made up for the tests; not a real
/// material).
fn values() -> Orthotropic {
    Orthotropic {
        e1: 40_000.0,
        e2: 10_000.0,
        e3: 7_000.0,
        g12: 5_000.0,
        g13: 4_000.0,
        g23: 3_000.0,
        nu12: 0.25,
        nu13: 0.3,
        nu23: 0.35,
    }
}

fn ortho(o: Orthotropic) -> Material {
    Material {
        name: "Ortho".into(),
        youngs_modulus: o.e1,
        poisson_ratio: o.nu12,
        orthotropic: Some(o),
        ..steel()
    }
}

fn vec3(a: [f64; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Material directions 1 and 2 as given, 3 = 1 × 2.
fn orient(d1: [f64; 3], d2: [f64; 3]) -> MaterialOrientation {
    MaterialOrientation {
        source: OrientationSource::PartAxes {
            direction1: PartAxis::X,
            stacked: PartAxis::Z,
        },
        direction1: vec3(d1),
        direction2: vec3(d2),
        direction3: vec3(cross(d1, d2)),
    }
}

fn input<'a>(
    mesh: &'a FeMesh,
    material: &'a Material,
    orientation: Option<&'a MaterialOrientation>,
    fixtures: &'a [Fixture],
    loads: &'a [Load],
    dimension: Dimension,
) -> SolveInput<'a> {
    SolveInput {
        mesh,
        material,
        material_orientation: orientation,
        fixtures,
        loads,
        face_groups: &[],
        dimension,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    }
}

fn max_rel_diff(a: &[Point], b: &[Point]) -> f64 {
    let scale = b
        .iter()
        .flatten()
        .fold(0.0_f64, |m, v| m.max(v.abs()))
        .max(1e-300);
    a.iter()
        .zip(b)
        .flat_map(|(p, q)| (0..3).map(move |k| (p[k] - q[k]).abs()))
        .fold(0.0, f64::max)
        / scale
}

/// Isotropic values entered as orthotropic (E1 = E2 = E3, ν all equal, G = E/(2(1+ν)))
/// give the isotropic results to round-off, in any orientation: a fixed cantilever on a
/// distorted Tet10 and Tet4 mesh.
#[test]
fn isotropic_values_as_orthotropic_match_the_isotropic_code_3d() {
    let (e, nu) = (200_000.0, 0.3);
    let g = e / (2.0 * (1.0 + nu));
    let as_ortho = ortho(Orthotropic {
        e1: e,
        e2: e,
        e3: e,
        g12: g,
        g13: g,
        g23: g,
        nu12: nu,
        nu13: nu,
        nu23: nu,
    });
    let iso = steel();
    let fixtures = [fixture("Wall", PART, &[X0])];
    let loads = [force("Tip", PART, &[X1], [0.0, -30.0, 50.0])];
    let tilted = orient(
        [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0],
        [2.0 / 3.0, 1.0 / 3.0, -2.0 / 3.0],
    );
    for quadratic in [false, true] {
        let mesh = box_mesh([60.0, 10.0, 8.0], [6, 2, 2], quadratic, 0.2);
        let want = solve(
            &input(&mesh, &iso, None, &fixtures, &loads, Dimension::Solid3d),
            &RunControl::new(),
        )
        .unwrap();
        for o in [None, Some(&tilted)] {
            let got = solve(
                &input(&mesh, &as_ortho, o, &fixtures, &loads, Dimension::Solid3d),
                &RunControl::new(),
            )
            .unwrap();
            let d = max_rel_diff(&got.displacement, &want.displacement);
            let s = got
                .von_mises
                .iter()
                .zip(&want.von_mises)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max)
                / want.von_mises.iter().copied().fold(0.0, f64::max);
            println!("iso as ortho q{quadratic}: displacement {d:e}, von Mises {s:e}");
            assert!(d < 1e-9 && s < 1e-9, "q{quadratic}: {d:e} {s:e}");
        }
    }
}

/// Bar 100 × 10 × 10 mm pulled by σ = 100 MPa along X, held only against rigid motion
/// (`bar_constraints`, free to contract). Material direction i along X in turn (the
/// other two along Y and Z): the end stretch is σ L / E_i, the side contractions are
/// −ν_ij σ / E_i × width, and the stress is σ_xx = σ everywhere. Distorted meshes, Tet4
/// and Tet10: patch-test grade (1e-9).
#[test]
fn uniaxial_bar_along_each_material_direction() {
    let o = values();
    let m = ortho(o);
    let (l, w, sigma) = (100.0, 10.0, 100.0);
    let loads = [force("Pull", PART, &[X1], [sigma * w * w, 0.0, 0.0])];
    let e = [o.e1, o.e2, o.e3];
    let nu = |i: usize, j: usize| -> f64 {
        let n = [
            [0.0, o.nu12, o.nu13],
            [o.nu12 * o.e2 / o.e1, 0.0, o.nu23],
            [o.nu13 * o.e3 / o.e1, o.nu23 * o.e3 / o.e2, 0.0],
        ];
        n[i][j]
    };
    let x = [1.0, 0.0, 0.0];
    let y = [0.0, 1.0, 0.0];
    let z = [0.0, 0.0, 1.0];
    let neg = |a: [f64; 3]| a.map(|c| -c);
    // (orientation, material direction along X, along Y, along Z).
    let cases = [
        (orient(x, y), [0, 1, 2]),      // 1 along X, 2 along Y, 3 along Z
        (orient(y, neg(x)), [1, 0, 2]), // 2 along −X, 1 along Y, 3 along Z
        (orient(y, z), [2, 0, 1]),      // 3 = Y × Z = X, 1 along Y, 2 along Z
    ];
    for quadratic in [false, true] {
        let mesh = box_mesh([l, w, w], [8, 2, 2], quadratic, 0.15);
        let extra = bar_constraints(&mesh, w);
        for (or, [ix, iy, iz]) in &cases {
            let r = solve_with_extra_constraints(
                &input(&mesh, &m, Some(or), &[], &loads, Dimension::Solid3d),
                &extra,
                &RunControl::new(),
            )
            .unwrap();
            let want = [
                sigma / e[*ix],
                -nu(*ix, *iy) * sigma / e[*ix],
                -nu(*ix, *iz) * sigma / e[*ix],
            ];
            let mut worst = 0.0_f64;
            for (p, u) in mesh.nodes.iter().zip(&r.displacement) {
                for k in 0..3 {
                    worst = worst.max((u[k] - want[k] * p[k]).abs());
                }
            }
            let scale = want[0] * l;
            println!(
                "orthotropic bar q{quadratic} direction {} along X: ux(L) = {:e}, worst {:e}",
                ix + 1,
                scale,
                worst / scale
            );
            assert!(
                worst < 1e-9 * scale,
                "q{quadratic} {ix}: {:e}",
                worst / scale
            );
            for s in &r.stress {
                assert!((s[0] - sigma).abs() < 1e-7 * sigma, "{s:?}");
                for k in 1..6 {
                    assert!(s[k].abs() < 1e-7 * sigma, "{s:?}");
                }
            }
        }
    }
}

/// Frame invariance: a cantilever whose material direction 1 lies along the bar, fixed
/// at one end and loaded at the other, gives the same answer when the whole problem
/// (mesh, material directions and load) is turned by a rotation R: u_turned = R u to
/// round-off.
#[test]
fn rotated_orientation_equals_the_aligned_result() {
    let m = ortho(values());
    let rot = mat_mul(&rot_z(30.0), &rot_x(-40.0));
    let fixtures = [fixture("Wall", PART, &[X0])];
    let f = [200.0, -40.0, 90.0];
    for quadratic in [false, true] {
        let mesh = box_mesh([60.0, 8.0, 6.0], [6, 2, 2], quadratic, 0.1);
        let aligned = orient([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let a = solve(
            &input(
                &mesh,
                &m,
                Some(&aligned),
                &fixtures,
                &[force("Tip", PART, &[X1], f)],
                Dimension::Solid3d,
            ),
            &RunControl::new(),
        )
        .unwrap();
        let mut turned = mesh.clone();
        rotate_mesh(&mut turned, &rot);
        let or = orient(
            mat_vec(&rot, [1.0, 0.0, 0.0]),
            mat_vec(&rot, [0.0, 1.0, 0.0]),
        );
        let b = solve(
            &input(
                &turned,
                &m,
                Some(&or),
                &fixtures,
                &[force("Tip", PART, &[X1], mat_vec(&rot, f))],
                Dimension::Solid3d,
            ),
            &RunControl::new(),
        )
        .unwrap();
        let want: Vec<Point> = a.displacement.iter().map(|u| mat_vec(&rot, *u)).collect();
        let d = max_rel_diff(&b.displacement, &want);
        println!("rotated orthotropic cantilever q{quadratic}: {d:e}");
        assert!(d < 1e-9, "q{quadratic}: {d:e}");
        // And the material direction matters: with 1 across the bar the tip moves more.
        let across = orient([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]);
        let c = solve(
            &input(
                &mesh,
                &m,
                Some(&across),
                &fixtures,
                &[force("Tip", PART, &[X1], f)],
                Dimension::Solid3d,
            ),
            &RunControl::new(),
        )
        .unwrap();
        let tip = nearest(&mesh, [60.0, 4.0, 3.0]);
        assert!(c.displacement[tip][0].abs() > 2.0 * a.displacement[tip][0].abs());
    }
}

// ---------------------------------------------------------------------------------
// 2D

const S0: EdgeId = EdgeId(1);
const S1: EdgeId = EdgeId(2);

/// A structured Tri3 / Tri6 mesh of [0, a] × [0, b] in section coordinates, placed in
/// the world by `frame`, with `jiggle` moving interior corner nodes (straight edges).
fn rect2d(cells: [usize; 2], quadratic: bool, frame: PlaneFrame, a: f64, b: f64) -> FeMesh {
    let k = if quadratic { 2 } else { 1 };
    let (fs, ft) = (k * cells[0], k * cells[1]);
    let id = |i: usize, j: usize| i * (ft + 1) + j;
    let mut seed = 7u64;
    let mut rnd = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let mut local = vec![[0.0; 2]; (fs + 1) * (ft + 1)];
    for i in 0..=fs {
        for j in 0..=ft {
            let mut s = i as f64 / fs as f64;
            let mut t = j as f64 / ft as f64;
            if i % k == 0 && j % k == 0 && i > 0 && i < fs && j > 0 && j < ft {
                s += 0.15 * rnd() / cells[0] as f64;
                t += 0.15 * rnd() / cells[1] as f64;
            }
            local[id(i, j)] = [a * s, b * t];
        }
    }
    // Mid nodes halfway between their corners (straight edges).
    let mut tris = Vec::new();
    let mut tri_mid = Vec::new();
    for ci in 0..cells[0] {
        for cj in 0..cells[1] {
            let (i, j) = (k * ci, k * cj);
            let corners = [(i, j), (i + k, j), (i + k, j + k), (i, j + k)];
            for t in [[0, 1, 2], [0, 2, 3]] {
                let c = t.map(|x| corners[x]);
                tris.push(c.map(|(p, q)| id(p, q)));
                if quadratic {
                    let mids = [[0, 1], [1, 2], [2, 0]].map(|[p, q]| {
                        let m = id((c[p].0 + c[q].0) / 2, (c[p].1 + c[q].1) / 2);
                        let (x, y) = (local[id(c[p].0, c[p].1)], local[id(c[q].0, c[q].1)]);
                        (m, [(x[0] + y[0]) / 2.0, (x[1] + y[1]) / 2.0])
                    });
                    for (mm, pos) in mids {
                        local[mm] = pos;
                    }
                    tri_mid.push(mids.map(|(mm, _)| mm));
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
    let mesh = FeMesh {
        nodes: local.iter().map(|p| frame.to_world(*p)).collect(),
        tris,
        tri_mid,
        edge_segs,
        plane: Some(frame),
        ..FeMesh::default()
    };
    mesh.validate().unwrap();
    mesh
}

fn pull(f: Point) -> Load {
    Load {
        id: LoadId(1),
        name: "Pull".into(),
        suppressed: false,
        target: Target::Edges {
            section: SectionId(1),
            edges: vec![S1],
        },
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: vec3(f),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    }
}

fn node_at(mesh: &FeMesh, frame: &PlaneFrame, p: [f64; 2]) -> usize {
    let w = frame.to_world(p);
    nearest(mesh, w)
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Plane stress plate a × b × t pulled along u by σ, in a tilted plane, with material
/// directions 1 and 2 in the plane at 30° from u and 3 along the normal. Held by u_u = 0
/// on the edge u = 0 and u_v = 0 at the origin (free to contract and shear), so the stress is uniform
/// σ_uu = σ and the strain is the in-plane compliance times it: along material
/// direction 1, ε = σ cos²30° / E1 − ν21 σ sin²30° / E2, and so on. The check compares
/// every node with the linear field from that strain, Tri3 and Tri6, to 1e-9.
#[test]
fn plane_stress_uniform_pull_with_in_plane_material_axes() {
    let o = values();
    let m = ortho(o);
    let s2 = 0.5f64.sqrt();
    let frame = PlaneFrame {
        origin: [5.0, -2.0, 1.0],
        u: [s2, s2, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    let n = cross(frame.u, frame.v);
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let d1 = [0, 1, 2].map(|k| c * frame.u[k] + s * frame.v[k]);
    let d2 = [0, 1, 2].map(|k| -s * frame.u[k] + c * frame.v[k]);
    let or = orient(d1, d2);
    assert!((dot(cross(d1, d2), n) - 1.0).abs() < 1e-12);
    let (a, b, t, sigma) = (40.0, 10.0, 2.0, 30.0);
    // Strain in material axes for stress σ_uu: σ11 = σ c², σ22 = σ s², τ12 = −σ c s.
    let (s11, s22, t12) = (sigma * c * c, sigma * s * s, -sigma * c * s);
    let e11 = s11 / o.e1 - o.nu12 * s22 / o.e1;
    let e22 = s22 / o.e2 - o.nu12 * s11 / o.e1;
    let g12 = t12 / o.g12;
    // Back to (u, v): ε_uu = e11 c² + e22 s² − g12 c s, ε_vv = e11 s² + e22 c² + g12 c s,
    // γ_uv = 2 (e11 − e22) c s + g12 (c² − s²).
    let euu = e11 * c * c + e22 * s * s - g12 * c * s;
    let evv = e11 * s * s + e22 * c * c + g12 * c * s;
    let guv = 2.0 * (e11 - e22) * c * s + g12 * (c * c - s * s);
    for quadratic in [false, true] {
        let mesh = rect2d([8, 3], quadratic, frame, a, b);
        // u_u = 0 on the whole edge u = 0 (so it carries the uniform pull back, like a
        // roller) and u_v = 0 at the origin: consistent with the exact field below.
        let o0 = node_at(&mesh, &frame, [0.0, 0.0]);
        let mut extra: Vec<(usize, usize)> = (0..mesh.nodes.len())
            .filter(|&i| frame.to_local(mesh.nodes[i])[0].abs() < 1e-9)
            .map(|i| (i, 0))
            .collect();
        extra.push((o0, 1));
        let r = solve_with_extra_constraints(
            &input(
                &mesh,
                &m,
                Some(&or),
                &[],
                &[pull(frame.u.map(|k| k * sigma * b * t))],
                Dimension::PlaneStress { thickness: t },
            ),
            &extra,
            &RunControl::new(),
        )
        .unwrap();
        let mut worst = 0.0_f64;
        for (p, u) in mesh.nodes.iter().zip(&r.displacement) {
            let q = frame.to_local(*p);
            // u_u = ε_uu x (u = 0 on the line x = 0), u_v = ε_vv y + γ_uv x.
            let want = [euu * q[0], evv * q[1] + guv * q[0]];
            let got = [dot(*u, frame.u), dot(*u, frame.v)];
            worst = worst
                .max((got[0] - want[0]).abs())
                .max((got[1] - want[1]).abs());
            assert!(dot(*u, n).abs() < 1e-12);
        }
        let scale = (euu * a).abs();
        println!(
            "orthotropic plane stress q{quadratic}: worst {:e}",
            worst / scale
        );
        assert!(worst < 1e-9 * scale, "q{quadratic}: {:e}", worst / scale);
        for st in &r.stress {
            let sec = frame.stress_to_section(st);
            assert!((sec[0] - sigma).abs() < 1e-7 * sigma, "{sec:?}");
            assert!(
                sec[1].abs() < 1e-7 * sigma && sec[3].abs() < 1e-7 * sigma,
                "{sec:?}"
            );
        }
        // Thickness strain (σ33 = 0): ε33 = −ν13 σ11 / E1 − ν23 σ22 / E2, along n = d3.
        let e33 = -o.nu13 * s11 / o.e1 - o.nu23 * s22 / o.e2;
        for e in &r.strain {
            let t = [
                [e[0], 0.5 * e[3], 0.5 * e[5]],
                [0.5 * e[3], e[1], 0.5 * e[4]],
                [0.5 * e[5], 0.5 * e[4], e[2]],
            ];
            let got: f64 = (0..3)
                .map(|p| (0..3).map(|q| n[p] * t[p][q] * n[q]).sum::<f64>())
                .sum();
            assert!((got - e33).abs() < 1e-9 * e33.abs(), "{got} vs {e33}");
        }
    }
}

/// Isotropic values as orthotropic give the isotropic 2D answers, and plane strain and
/// axisymmetric take the right out-of-plane terms: a plate pulled along u (plane
/// strain: ε_nn = 0, so σ_nn = ν13-type coupling; checked against the isotropic code),
/// for all three 2D kinds. Axisymmetric uses u = r from r = 2 mm.
#[test]
fn isotropic_values_as_orthotropic_match_the_isotropic_code_2d() {
    let (e, nu) = (200_000.0, 0.3);
    let g = e / (2.0 * (1.0 + nu));
    let as_ortho = ortho(Orthotropic {
        e1: e,
        e2: e,
        e3: e,
        g12: g,
        g13: g,
        g23: g,
        nu12: nu,
        nu13: nu,
        nu23: nu,
    });
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    // Direction 2 along the normal u × v = −Y.
    let or = orient([1.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
    let fixtures = [Fixture {
        id: FixtureId(2),
        name: "Wall".into(),
        suppressed: false,
        target: Target::Edges {
            section: SectionId(1),
            edges: vec![S0],
        },
        kind: FixtureKind::Fixed,
    }];
    for quadratic in [false, true] {
        let mesh = rect2d([6, 2], quadratic, frame, 30.0, 6.0);
        let mut axi = mesh.clone();
        for p in axi.nodes.iter_mut() {
            p[0] += 2.0;
        }
        for (dim, mesh) in [
            (Dimension::PlaneStress { thickness: 2.0 }, &mesh),
            (Dimension::PlaneStrain, &mesh),
            (Dimension::Axisymmetric, &axi),
        ] {
            let loads = [pull([300.0, 0.0, -120.0])];
            let run = |mat: &Material| -> SolvedFields {
                solve(
                    &input(mesh, mat, Some(&or), &fixtures, &loads, dim),
                    &RunControl::new(),
                )
                .unwrap()
            };
            let want = run(&steel());
            let got = run(&as_ortho);
            let d = max_rel_diff(&got.displacement, &want.displacement);
            let smax = want
                .stress
                .iter()
                .flatten()
                .fold(0.0_f64, |a, b| a.max(b.abs()));
            let ds = got
                .stress
                .iter()
                .flatten()
                .zip(want.stress.iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max)
                / smax;
            println!("iso as ortho 2D {dim:?} q{quadratic}: {d:e}, stress {ds:e}");
            assert!(d < 1e-9 && ds < 1e-9, "{dim:?} q{quadratic}: {d:e} {ds:e}");
        }
    }
}

/// Axisymmetric solid rod r ∈ [0, R], length L, pulled along the axis by σ, with
/// material direction 1 along the axis, 2 radial, 3 round the hoop, and ν12 = ν13 (so
/// ε_rr = ε_θθ and a uniform stress is exact although E2 ≠ E3): u_a = σ a / E1,
/// u_r = −ν12 σ r / E1. Tri3 and Tri6 to 1e-9.
#[test]
fn axisymmetric_rod_pulled_along_the_axis() {
    let o = Orthotropic {
        nu13: 0.25,
        ..values()
    };
    let m = ortho(o);
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    // 1 along the axis (v = Z), 2 radial (u = X), 3 = Z × X = Y = the hoop direction.
    let or = orient([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let (rad, l, sigma) = (5.0, 50.0, 80.0);
    let total = sigma * std::f64::consts::PI * rad * rad;
    for quadratic in [false, true] {
        let mesh = rect2d([3, 8], quadratic, frame, rad, l);
        // Hold the bottom end along the axis only (a roller on a = 0 lets it contract).
        let bottom: Vec<(usize, usize)> = (0..mesh.nodes.len())
            .filter(|&i| mesh.nodes[i][2].abs() < 1e-9)
            .map(|i| (i, 1))
            .collect();
        // Load on the top edge t = b: the S1 edge of `rect2d` is s = 1 (r = R), so
        // build the top edge here.
        let mut mesh = mesh;
        let top: Vec<[usize; 2]> = {
            let mut v: Vec<usize> = (0..mesh.nodes.len())
                .filter(|&i| (mesh.nodes[i][2] - l).abs() < 1e-9)
                .filter(|&i| mesh.tris.iter().flatten().any(|&c| c == i))
                .collect();
            v.sort_by(|&a, &b| mesh.nodes[b][0].total_cmp(&mesh.nodes[a][0]));
            v.windows(2).map(|w| [w[0], w[1]]).collect()
        };
        mesh.edge_segs.insert(S1, top);
        mesh.validate().unwrap();
        let r = solve_with_extra_constraints(
            &input(
                &mesh,
                &m,
                Some(&or),
                &[],
                &[pull([0.0, 0.0, total])],
                Dimension::Axisymmetric,
            ),
            &bottom,
            &RunControl::new(),
        )
        .unwrap();
        let mut worst = 0.0_f64;
        for (p, u) in mesh.nodes.iter().zip(&r.displacement) {
            let want_a = sigma * p[2] / o.e1;
            let want_r = -o.nu12 * sigma * p[0] / o.e1;
            worst = worst.max((u[2] - want_a).abs()).max((u[0] - want_r).abs());
        }
        let scale = sigma * l / o.e1;
        println!(
            "orthotropic axisymmetric rod q{quadratic}: worst {:e}",
            worst / scale
        );
        assert!(worst < 1e-9 * scale, "q{quadratic}: {:e}", worst / scale);
    }
}

/// 2D with no material direction along the section normal is refused in plain English.
#[test]
fn no_direction_along_the_normal_is_refused_in_2d() {
    let m = ortho(values());
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let mesh = rect2d([2, 1], false, frame, 10.0, 5.0);
    let s = 0.5f64.sqrt();
    let or = orient([s, 0.0, s], [0.0, 1.0, 0.0]);
    let loads = [pull([1.0, 0.0, 0.0])];
    let fixtures = [Fixture {
        id: FixtureId(2),
        name: "Wall".into(),
        suppressed: false,
        target: Target::Edges {
            section: SectionId(1),
            edges: vec![S0],
        },
        kind: FixtureKind::Fixed,
    }];
    let err = solve(
        &input(
            &mesh,
            &m,
            Some(&or),
            &fixtures,
            &loads,
            Dimension::PlaneStrain,
        ),
        &RunControl::new(),
    )
    .unwrap_err();
    assert_eq!(
        err,
        SolveError::NotSupported(
            "Material 'Ortho' is orthotropic. In a 2D study one of its directions must point \
             straight out of the 2D shape (along its normal). Change the material direction."
                .into()
        )
    );
}

/// Pure shear in each material plane, with three different shear moduli (G12 = 5000,
/// G13 = 4000, G23 = 3000 MPa), for the aligned directions and for tilted ones whose
/// rotation matrix is not symmetric: the material stress τ (e_i ⊗ e_j + e_j ⊗ e_i) is
/// applied as uniform tractions σ n on the six faces of a free box (held only against
/// rigid motion), so the exact answer is the uniform strain with γ_ij = τ / G_ij in
/// material axes and nothing else (Hooke's law, the definition of G_ij). With rigid
/// motion removed by u(0) = 0, u_y = u_z = 0 at (L, 0, 0) and u_z = 0 at (0, W, 0), the
/// displacement is u = G x with G = [[ε_xx, γ_xy, γ_xz], [0, ε_yy, γ_yz], [0, 0, ε_zz]]
/// (world strains). Tet4 and Tet10 on distorted meshes, every node to 1e-9.
#[test]
fn pure_shear_in_each_material_plane_gives_tau_over_g() {
    let o = values();
    let m = ortho(o);
    let g = [
        [0.0, o.g12, o.g13],
        [o.g12, 0.0, o.g23],
        [o.g13, o.g23, 0.0],
    ];
    let tau = 20.0;
    let size = [12.0, 9.0, 7.0];
    let aligned = orient([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let tilted = orient(
        [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0],
        [2.0 / 3.0, 1.0 / 3.0, -2.0 / 3.0],
    );
    // The tilted rotation (rows = directions) is not symmetric.
    assert!((tilted.direction1.z - tilted.direction3.x).abs() > 0.5);
    for quadratic in [false, true] {
        let mesh = box_mesh(size, [3, 3, 2], quadratic, 0.15);
        let o0 = nearest(&mesh, [0.0, 0.0, 0.0]);
        let ox = nearest(&mesh, [size[0], 0.0, 0.0]);
        let oy = nearest(&mesh, [0.0, size[1], 0.0]);
        let extra = [(o0, 0), (o0, 1), (o0, 2), (ox, 1), (ox, 2), (oy, 2)];
        for or in [&aligned, &tilted] {
            let d = [
                [or.direction1.x, or.direction1.y, or.direction1.z],
                [or.direction2.x, or.direction2.y, or.direction2.z],
                [or.direction3.x, or.direction3.y, or.direction3.z],
            ];
            for (i, j) in [(0, 1), (1, 2), (0, 2)] {
                // World stress σ = τ (d_i ⊗ d_j + d_j ⊗ d_i) and strain ε = σ / (2 G_ij).
                let sig: [[f64; 3]; 3] = std::array::from_fn(|p| {
                    std::array::from_fn(|q| tau * (d[i][p] * d[j][q] + d[j][p] * d[i][q]))
                });
                let eps: [[f64; 3]; 3] =
                    std::array::from_fn(|p| std::array::from_fn(|q| sig[p][q] / (2.0 * g[i][j])));
                // Tractions on the faces 1 x=0, 2 x=L, 3 y=0, 4 y=W, 5 z=0, 6 z=H.
                let mut loads = Vec::new();
                for (axis, area) in [
                    (0, size[1] * size[2]),
                    (1, size[0] * size[2]),
                    (2, size[0] * size[1]),
                ] {
                    for (sign, face) in [(-1.0, 2 * axis as u32 + 1), (1.0, 2 * axis as u32 + 2)] {
                        let t: [f64; 3] = std::array::from_fn(|p| sign * sig[p][axis] * area);
                        loads.push(force("Shear", PART, &[FaceId(face)], t));
                    }
                }
                let r = solve_with_extra_constraints(
                    &input(&mesh, &m, Some(or), &[], &loads, Dimension::Solid3d),
                    &extra,
                    &RunControl::new(),
                )
                .unwrap();
                let gm = [
                    [eps[0][0], 2.0 * eps[0][1], 2.0 * eps[0][2]],
                    [0.0, eps[1][1], 2.0 * eps[1][2]],
                    [0.0, 0.0, eps[2][2]],
                ];
                let mut worst = 0.0_f64;
                for (p, u) in mesh.nodes.iter().zip(&r.displacement) {
                    let want = mat_vec(&gm, *p);
                    for k in 0..3 {
                        worst = worst.max((u[k] - want[k]).abs());
                    }
                }
                let scale = tau / g[i][j] * size[0];
                println!(
                    "pure shear {}{} q{quadratic} tilted {}: gamma = {:e}, worst {:e}",
                    i + 1,
                    j + 1,
                    std::ptr::eq(or, &tilted),
                    tau / g[i][j],
                    worst / scale
                );
                assert!(
                    worst < 1e-9 * scale,
                    "{i}{j} q{quadratic}: {:e}",
                    worst / scale
                );
                // And the stress is the applied one at every node.
                for s in &r.stress {
                    let want = [
                        sig[0][0], sig[1][1], sig[2][2], sig[0][1], sig[1][2], sig[2][0],
                    ];
                    for k in 0..6 {
                        assert!((s[k] - want[k]).abs() < 1e-7 * tau, "{s:?} vs {want:?}");
                    }
                }
            }
        }
    }
}

/// Plane strain pull along u with material directions 1 and 2 in the plane at 30° from u
/// (a full, non-diagonal in-plane D) and 3 along the normal. Hand result (Hooke's law in
/// material axes with ε_33 = 0): σ11 = σ c², σ22 = σ s², τ12 = −σ c s,
/// σ33 = E3 (ν13 σ11 / E1 + ν23 σ22 / E2), then ε11 = σ11/E1 − ν12 σ22/E1 − ν13 σ33/E1,
/// ε22 = σ22/E2 − ν12 σ11/E1 − ν23 σ33/E2, γ12 = τ12/G12 (ν_ji/E_j = ν_ij/E_i), turned
/// back to (u, v). Checked at every node (Tri3, Tri6) and σ_nn = σ33 at every node.
#[test]
fn plane_strain_pull_with_turned_material_axes() {
    let o = values();
    let m = ortho(o);
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [0.0, 1.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    let n = cross(frame.u, frame.v);
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let d1 = [0, 1, 2].map(|k| c * frame.u[k] + s * frame.v[k]);
    let d2 = [0, 1, 2].map(|k| -s * frame.u[k] + c * frame.v[k]);
    let or = orient(d1, d2);
    assert!((dot(cross(d1, d2), n) - 1.0).abs() < 1e-12);
    let (a, b, sigma) = (30.0, 8.0, 25.0);
    let (s11, s22, t12) = (sigma * c * c, sigma * s * s, -sigma * c * s);
    let s33 = o.e3 * (o.nu13 * s11 / o.e1 + o.nu23 * s22 / o.e2);
    let e11 = s11 / o.e1 - o.nu12 * s22 / o.e1 - o.nu13 * s33 / o.e1;
    let e22 = s22 / o.e2 - o.nu12 * s11 / o.e1 - o.nu23 * s33 / o.e2;
    let g12 = t12 / o.g12;
    let euu = e11 * c * c + e22 * s * s - g12 * c * s;
    let evv = e11 * s * s + e22 * c * c + g12 * c * s;
    let guv = 2.0 * (e11 - e22) * c * s + g12 * (c * c - s * s);
    for quadratic in [false, true] {
        let mesh = rect2d([8, 3], quadratic, frame, a, b);
        let o0 = node_at(&mesh, &frame, [0.0, 0.0]);
        let mut extra: Vec<(usize, usize)> = (0..mesh.nodes.len())
            .filter(|&i| frame.to_local(mesh.nodes[i])[0].abs() < 1e-9)
            .map(|i| (i, 0))
            .collect();
        extra.push((o0, 1));
        let r = solve_with_extra_constraints(
            &input(
                &mesh,
                &m,
                Some(&or),
                &[],
                &[pull(frame.u.map(|k| k * sigma * b))],
                Dimension::PlaneStrain,
            ),
            &extra,
            &RunControl::new(),
        )
        .unwrap();
        let mut worst = 0.0_f64;
        for (p, u) in mesh.nodes.iter().zip(&r.displacement) {
            let q = frame.to_local(*p);
            let want = [euu * q[0], evv * q[1] + guv * q[0]];
            let got = [dot(*u, frame.u), dot(*u, frame.v)];
            worst = worst
                .max((got[0] - want[0]).abs())
                .max((got[1] - want[1]).abs());
        }
        let scale = (euu * a).abs();
        println!(
            "orthotropic plane strain q{quadratic}: worst {:e}, sigma_nn {s33}",
            worst / scale
        );
        assert!(worst < 1e-9 * scale, "q{quadratic}: {:e}", worst / scale);
        for st in &r.stress {
            let sec = frame.stress_to_section(st);
            assert!((sec[0] - sigma).abs() < 1e-7 * sigma, "{sec:?}");
            assert!((sec[2] - s33).abs() < 1e-7 * sigma, "{sec:?} vs {s33}");
            assert!(
                sec[1].abs() < 1e-7 * sigma && sec[3].abs() < 1e-7 * sigma,
                "{sec:?}"
            );
        }
    }
}
