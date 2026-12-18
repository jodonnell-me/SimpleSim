//! Acceptance tests of the 2D element maths (`element2d`, `loads2d`) on hand-built
//! meshes, with a small dense assembly and banded solve kept here (no Gmsh, no
//! `FeMesh`).

#![allow(clippy::unwrap_used, clippy::needless_range_loop)]

use crate::element2d::*;
use crate::loads2d::*;
use std::collections::BTreeMap;
use std::f64::consts::PI;

const E: f64 = 200_000.0;
const NU: f64 = 0.3;

const KINDS: [Kind2d; 3] = [
    Kind2d::PlaneStress(2.5),
    Kind2d::PlaneStrain,
    Kind2d::Axisymmetric,
];

/// A structured mesh of triangles with its four sides.
struct Mesh {
    nn: usize,
    nodes: Vec<Pt2>,
    tris: Vec<[usize; 3]>,
    mid: Vec<[usize; 3]>,
    /// Corner pairs on the sides s = 0, s = 1, t = 0, t = 1 of the parameter square.
    sides: [Vec<[usize; 2]>; 4],
}

const S0: usize = 0;
const S1: usize = 1;
const T0: usize = 2;
const T1: usize = 3;

/// Deterministic pseudo-random number in [−1, 1).
fn rnd(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
}

/// `cells[0] × cells[1]` cells over the parameter square (s, t) ∈ [0, 1]², each cut into
/// two counter-clockwise triangles, mapped by `map` (every node, mid-edge nodes too, so
/// a curved map gives curved Tri6 edges). `jiggle` moves every node strictly inside the
/// square by up to that fraction of the cell size in parameter space (interior corners
/// move off the grid and interior Tri6 edges curve). Nodes are numbered t fastest.
fn grid(cells: [usize; 2], quadratic: bool, jiggle: f64, map: impl Fn(f64, f64) -> Pt2) -> Mesh {
    let k = if quadratic { 2 } else { 1 };
    let (fs, ft) = (k * cells[0], k * cells[1]);
    let id = |i: usize, j: usize| i * (ft + 1) + j;
    let mut seed = 99u64;
    let mut nodes = Vec::new();
    for i in 0..=fs {
        for j in 0..=ft {
            let mut s = i as f64 / fs as f64;
            let mut t = j as f64 / ft as f64;
            if i > 0 && i < fs && j > 0 && j < ft {
                s += jiggle * rnd(&mut seed) / cells[0] as f64;
                t += jiggle * rnd(&mut seed) / cells[1] as f64;
            }
            nodes.push(map(s, t));
        }
    }
    let mut tris = Vec::new();
    let mut mid = Vec::new();
    for ci in 0..cells[0] {
        for cj in 0..cells[1] {
            let (i, j) = (k * ci, k * cj);
            let p00 = (i, j);
            let p10 = (i + k, j);
            let p11 = (i + k, j + k);
            let p01 = (i, j + k);
            for tri in [[p00, p10, p11], [p00, p11, p01]] {
                tris.push(tri.map(|(a, b)| id(a, b)));
                if quadratic {
                    mid.push(
                        TRI_EDGES
                            .map(|[a, b]| id((tri[a].0 + tri[b].0) / 2, (tri[a].1 + tri[b].1) / 2)),
                    );
                }
            }
        }
    }
    let mut sides: [Vec<[usize; 2]>; 4] = Default::default();
    for cj in 0..cells[1] {
        sides[S0].push([id(0, k * cj), id(0, k * cj + k)]);
        sides[S1].push([id(fs, k * cj), id(fs, k * cj + k)]);
    }
    for ci in 0..cells[0] {
        sides[T0].push([id(k * ci, 0), id(k * ci + k, 0)]);
        sides[T1].push([id(k * ci, ft), id(k * ci + k, ft)]);
    }
    Mesh {
        nn: if quadratic { 6 } else { 3 },
        nodes,
        tris,
        mid,
        sides,
    }
}

/// A rectangle [u0, u1] × [v0, v1].
fn rect(cells: [usize; 2], quadratic: bool, jiggle: f64, u: [f64; 2], v: [f64; 2]) -> Mesh {
    grid(cells, quadratic, jiggle, |s, t| {
        [u[0] + s * (u[1] - u[0]), v[0] + t * (v[1] - v[0])]
    })
}

impl Mesh {
    fn elem(&self, e: usize) -> ([usize; MAX_NN2], [Pt2; MAX_NN2]) {
        let mut ids = [0; MAX_NN2];
        ids[..3].copy_from_slice(&self.tris[e]);
        if self.nn == 6 {
            ids[3..].copy_from_slice(&self.mid[e]);
        }
        let x = std::array::from_fn(|i| self.nodes[ids[i]]);
        (ids, x)
    }

    fn segs(&self, side: usize) -> Vec<Seg> {
        orient_segments(&self.tris, &self.mid, &self.sides[side]).unwrap()
    }

    /// Nodes on a side (corners and mid nodes).
    fn side_nodes(&self, side: usize) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .segs(side)
            .iter()
            .flat_map(|s| [Some(s.a), Some(s.b), s.mid])
            .flatten()
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn boundary_nodes(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..4).flat_map(|s| self.side_nodes(s)).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn ndof(&self) -> usize {
        2 * self.nodes.len()
    }

    /// Dense global stiffness.
    fn stiffness(&self, kind: Kind2d, d: &Mat4) -> Vec<Vec<f64>> {
        let n = self.ndof();
        let mut k = vec![vec![0.0; n]; n];
        let nd = 2 * self.nn;
        for e in 0..self.tris.len() {
            let (ids, x) = self.elem(e);
            let mut ke = [0.0; MAX_ND2 * MAX_ND2];
            stiffness_2d(self.nn, kind, &x, d, &mut ke).unwrap();
            for a in 0..nd {
                for b in 0..nd {
                    k[2 * ids[a / 2] + a % 2][2 * ids[b / 2] + b % 2] += ke[a * nd + b];
                }
            }
        }
        k
    }

    /// Averaged nodal stress.
    fn stress(&self, kind: Kind2d, d: &Mat4, u: &[f64]) -> Vec<[f64; 4]> {
        let mut sum = vec![[0.0; 4]; self.nodes.len()];
        let mut cnt = vec![0.0; self.nodes.len()];
        for e in 0..self.tris.len() {
            let (ids, x) = self.elem(e);
            let ue: [f64; MAX_ND2] = std::array::from_fn(|c| {
                if c < 2 * self.nn {
                    u[2 * ids[c / 2] + c % 2]
                } else {
                    0.0
                }
            });
            let s = nodal_stress_2d(self.nn, kind, &x, d, &ue).unwrap();
            for (i, si) in s.iter().enumerate() {
                for c in 0..4 {
                    sum[ids[i]][c] += si[c];
                }
                cnt[ids[i]] += 1.0;
            }
        }
        sum.iter()
            .zip(&cnt)
            .map(|(s, c)| s.map(|v| v / c))
            .collect()
    }

    fn gravity(&self, kind: Kind2d, rho: f64, a: Pt2) -> (Vec<f64>, f64) {
        let mut f = vec![0.0; self.ndof()];
        let mut vol = 0.0;
        for e in 0..self.tris.len() {
            let (ids, x) = self.elem(e);
            let mut fe = [0.0; MAX_ND2];
            vol += body_load_2d(self.nn, kind, &x, rho, a, &mut fe).unwrap();
            for c in 0..2 * self.nn {
                f[2 * ids[c / 2] + c % 2] += fe[c];
            }
        }
        (f, vol)
    }
}

/// Solves K u = f with `fixed` unknowns prescribed (symmetric elimination, then banded
/// Gaussian elimination without pivoting: K stays symmetric positive definite).
fn solve(mut k: Vec<Vec<f64>>, mut f: Vec<f64>, fixed: &BTreeMap<usize, f64>) -> Vec<f64> {
    let n = f.len();
    for (&j, &g) in fixed {
        for i in 0..n {
            f[i] -= k[i][j] * g;
            k[i][j] = 0.0;
            k[j][i] = 0.0;
        }
        k[j][j] = 1.0;
    }
    for (&j, &g) in fixed {
        f[j] = g;
    }
    let mut bw = 0;
    for i in 0..n {
        for j in i..n {
            if k[i][j] != 0.0 {
                bw = bw.max(j - i);
            }
        }
    }
    for p in 0..n {
        let piv = k[p][p];
        assert!(piv > 0.0, "zero pivot at {p}");
        for i in p + 1..(p + bw + 1).min(n) {
            let m = k[i][p] / piv;
            if m != 0.0 {
                for j in p..(p + bw + 1).min(n) {
                    k[i][j] -= m * k[p][j];
                }
                f[i] -= m * f[p];
            }
        }
    }
    let mut u = vec![0.0; n];
    for p in (0..n).rev() {
        let s: f64 = (p + 1..(p + bw + 1).min(n)).map(|j| k[p][j] * u[j]).sum();
        u[p] = (f[p] - s) / k[p][p];
    }
    u
}

/// Number of pivots below `tol` × the largest diagonal in full-pivoting elimination:
/// the dimension of the null space.
fn null_space_dim(mut k: Vec<Vec<f64>>, tol: f64) -> usize {
    let n = k.len();
    let scale = (0..n).map(|i| k[i][i].abs()).fold(0.0, f64::max);
    let mut rank = 0;
    for p in 0..n {
        let (mut bi, mut bj, mut best) = (p, p, 0.0);
        for i in p..n {
            for j in p..n {
                if k[i][j].abs() > best {
                    (bi, bj, best) = (i, j, k[i][j].abs());
                }
            }
        }
        if best <= tol * scale {
            break;
        }
        rank += 1;
        k.swap(p, bi);
        for row in k.iter_mut() {
            row.swap(p, bj);
        }
        for i in p + 1..n {
            let m = k[i][p] / k[p][p];
            for j in p..n {
                k[i][j] -= m * k[p][j];
            }
        }
    }
    n - rank
}

fn max_abs(v: impl IntoIterator<Item = f64>) -> f64 {
    v.into_iter().fold(0.0, |a, b| a.max(b.abs()))
}

/// Patch test: on a distorted patch (moved interior corner nodes, curved interior Tri6
/// edges, one curved boundary Tri6 edge), boundary nodes take a linear displacement field
/// that is an exact solution with constant stress; the interior nodes are solved for.
/// Every node must match the field and every nodal stress the constant D ε, to 1e-10.
/// Plane: u = a + Ax, any linear field. Axisymmetric: u_r = c r, u_a = d a + e (constant
/// σ_rr = σ_θθ, σ_aa, no shear — the linear fields that satisfy axisymmetric equilibrium
/// without body force).
#[test]
fn patch_tests() {
    for quadratic in [false, true] {
        for kind in KINDS {
            let mut mesh = rect([3, 3], quadratic, 0.1, [1.0, 4.0], [0.5, 3.0]);
            if quadratic {
                let s = mesh.segs(T0)[1];
                mesh.nodes[s.mid.unwrap()][1] += 0.1;
            }
            let field = |p: Pt2| -> Pt2 {
                if kind.is_axisymmetric() {
                    [1e-3 * p[0], -4e-4 * p[1] + 0.01]
                } else {
                    [
                        0.02 + 1e-3 * p[0] + 3e-4 * p[1],
                        -0.01 - 2e-4 * p[0] - 5e-4 * p[1],
                    ]
                }
            };
            let eps = if kind.is_axisymmetric() {
                [1e-3, -4e-4, 1e-3, 0.0]
            } else {
                [1e-3, -5e-4, 0.0, 3e-4 - 2e-4]
            };
            let d = elasticity_2d(kind, E, NU);
            let want = stress_from_strain_2d(&d, &eps);
            let mut fixed = BTreeMap::new();
            for i in mesh.boundary_nodes() {
                let g = field(mesh.nodes[i]);
                fixed.insert(2 * i, g[0]);
                fixed.insert(2 * i + 1, g[1]);
            }
            assert!(fixed.len() < mesh.ndof(), "patch has interior nodes");
            let u = solve(mesh.stiffness(kind, &d), vec![0.0; mesh.ndof()], &fixed);
            for (i, p) in mesh.nodes.iter().enumerate() {
                let g = field(*p);
                for c in 0..2 {
                    let err = (u[2 * i + c] - g[c]).abs();
                    assert!(
                        err < 1e-10 * 0.01,
                        "{kind:?} q{quadratic} node {i}: {err:e}"
                    );
                }
            }
            let scale = max_abs(want);
            for s in mesh.stress(kind, &d, &u) {
                for c in 0..4 {
                    let err = (s[c] - want[c]).abs();
                    assert!(
                        err < 1e-10 * scale,
                        "{kind:?} q{quadratic} stress {c}: {err:e}"
                    );
                }
            }
        }
    }
}

/// Rigid-body motions give zero stress; the stiffness of an unsupported part has 3
/// zero-energy modes in plane studies (2 translations, 1 rotation) and 1 in
/// axisymmetric studies (axial translation only: a radial shift or a rotation stretches
/// the hoops).
#[test]
fn rigid_body_modes() {
    for quadratic in [false, true] {
        for kind in KINDS {
            let mesh = rect([2, 2], quadratic, 0.15, [10.0, 20.0], [0.0, 8.0]);
            let d = elasticity_2d(kind, E, NU);
            let k = mesh.stiffness(kind, &d);
            let want = if kind.is_axisymmetric() { 1 } else { 3 };
            assert_eq!(null_space_dim(k, 1e-10), want, "{kind:?} q{quadratic}");
            let mut u = vec![0.0; mesh.ndof()];
            for (i, p) in mesh.nodes.iter().enumerate() {
                if kind.is_axisymmetric() {
                    u[2 * i + 1] = 0.05;
                } else {
                    let th = 1e-3;
                    u[2 * i] = 0.05 - th * p[1];
                    u[2 * i + 1] = -0.02 + th * p[0];
                }
            }
            let s = max_abs(mesh.stress(kind, &d, &u).into_iter().flatten());
            assert!(s < 1e-9, "{kind:?} q{quadratic}: {s:e}");
        }
    }
}

/// Axisymmetric uniform radial expansion u_r = c r on a section that touches the axis
/// (nodes on r = 0 included), all nodes prescribed. Strains ε_rr = ε_θθ = c.
/// Derived from Hooke's law with λ = Eν/((1+ν)(1−2ν)), G = E/(2(1+ν)):
/// - ends held (u_a = 0, ε_aa = 0): σ_rr = σ_θθ = 2(λ + G)c = E c / ((1+ν)(1−2ν)),
///   σ_aa = 2λc = 2Eνc / ((1+ν)(1−2ν));
/// - free ends (u_a = d a with d = −2νc/(1−ν), so σ_aa = 0): σ_rr = σ_θθ = E c / (1−ν).
#[test]
fn axisymmetric_uniform_expansion() {
    let kind = Kind2d::Axisymmetric;
    let d = elasticity_2d(kind, E, NU);
    let c = 1e-3;
    let held = E * c / ((1.0 + NU) * (1.0 - 2.0 * NU));
    let cases = [
        (0.0, [held, 2.0 * NU * held, held]),
        (
            -2.0 * NU * c / (1.0 - NU),
            [E * c / (1.0 - NU), 0.0, E * c / (1.0 - NU)],
        ),
    ];
    for quadratic in [false, true] {
        let mesh = rect([4, 3], quadratic, 0.0, [0.0, 12.0], [0.0, 9.0]);
        assert!(mesh.nodes.iter().any(|p| p[0] == 0.0));
        for (da, want) in cases {
            let mut fixed = BTreeMap::new();
            for (i, p) in mesh.nodes.iter().enumerate() {
                fixed.insert(2 * i, c * p[0]);
                fixed.insert(2 * i + 1, da * p[1]);
            }
            let u = solve(mesh.stiffness(kind, &d), vec![0.0; mesh.ndof()], &fixed);
            for s in mesh.stress(kind, &d, &u) {
                for (k, w) in [(0, want[0]), (1, want[1]), (2, want[2]), (3, 0.0)] {
                    assert!(
                        (s[k] - w).abs() < 1e-10 * held,
                        "q{quadratic} {k}: {} vs {w}",
                        s[k]
                    );
                }
            }
        }
    }
}

/// Plane stress cantilever, L = 10 mm, depth h = 1 mm, thickness t = 2 mm, Tri6 40 × 4
/// cells, clamped at x = 0 (all nodes fixed), end force P down at x = L as a uniform
/// edge traction. Reference: Timoshenko beam theory,
/// δ = P L³ / (3 E I) + P L / (κ G A), I = t h³ / 12, A = t h, κ = 5/6 (S. P. Timoshenko,
/// J. N. Goodier, *Theory of Elasticity*, 3rd ed., §21, cantilever loaded at the end —
/// to be checked). Tip deflection (mean over the end nodes) within 1 %.
#[test]
fn cantilever_tip_deflection() {
    let (l, h, t, p) = (10.0, 1.0, 2.0, -1.0);
    let kind = Kind2d::PlaneStress(t);
    let d = elasticity_2d(kind, E, NU);
    let mesh = rect([40, 4], true, 0.0, [0.0, l], [0.0, h]);
    let mut f = vec![0.0; mesh.ndof()];
    add_edge_load(
        &mesh.nodes,
        &mesh.segs(S1),
        kind,
        EdgeLoad::Vector([0.0, p]),
        &mut f,
    );
    let mut fixed = BTreeMap::new();
    for i in mesh.side_nodes(S0) {
        fixed.insert(2 * i, 0.0);
        fixed.insert(2 * i + 1, 0.0);
    }
    let u = solve(mesh.stiffness(kind, &d), f, &fixed);
    let end = mesh.side_nodes(S1);
    let tip = end.iter().map(|&i| u[2 * i + 1]).sum::<f64>() / end.len() as f64;
    let i_ = t * h.powi(3) / 12.0;
    let g = E / (2.0 * (1.0 + NU));
    let want = p * l.powi(3) / (3.0 * E * i_) + p * l / (5.0 / 6.0 * g * t * h);
    let err = (tip - want).abs() / want.abs();
    eprintln!("cantilever tip {tip:e} vs {want:e}: {:.3} %", 100.0 * err);
    assert!(err < 0.01, "tip {tip:e} vs {want:e}: {:.3} %", 100.0 * err);
}

/// Lamé thick cylinder, internal pressure p, plane strain (Timoshenko & Goodier, 3rd ed.,
/// §28 — to be checked): with A = p a² / (b² − a²), B = p a² b² / (b² − a²),
/// σ_rr = A − B / r², σ_θθ = A + B / r², and the radial displacement in plane strain
/// u = (1 + ν)/E · ((1 − 2ν) A r + B / r).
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

/// Axisymmetric Lamé cylinder: a strip of the wall r ∈ [50, 100], a ∈ [0, 6], Tri6
/// 16 × 2 cells, rollers (u_a = 0) on both ends (plane strain along the axis), pressure
/// 10 MPa on the bore. Bore u_r within 0.1 %, hoop stress at the bore within 1 %.
#[test]
fn lame_axisymmetric() {
    let kind = Kind2d::Axisymmetric;
    let d = elasticity_2d(kind, E, NU);
    let mesh = rect([16, 2], true, 0.0, [RI, RO], [0.0, 6.0]);
    let mut f = vec![0.0; mesh.ndof()];
    add_edge_load(
        &mesh.nodes,
        &mesh.segs(S0),
        kind,
        EdgeLoad::Pressure(P),
        &mut f,
    );
    let mut fixed = BTreeMap::new();
    for side in [T0, T1] {
        for i in mesh.side_nodes(side) {
            fixed.insert(2 * i + 1, 0.0);
        }
    }
    let u = solve(mesh.stiffness(kind, &d), f, &fixed);
    let s = mesh.stress(kind, &d, &u);
    let (u_want, hoop_want) = lame(P, RI, RO, RI);
    for i in mesh.side_nodes(S0) {
        let eu = (u[2 * i] - u_want).abs() / u_want;
        let eh = (s[i][2] - hoop_want).abs() / hoop_want;
        assert!(
            eu < 1e-3,
            "bore u {} vs {u_want}: {:.4} %",
            u[2 * i],
            100.0 * eu
        );
        assert!(
            eh < 1e-2,
            "hoop {} vs {hoop_want}: {:.3} %",
            s[i][2],
            100.0 * eh
        );
    }
}

/// Plane-strain Lamé quarter ring: r ∈ [50, 100], θ ∈ [0°, 90°], curved Tri6 16 × 24
/// cells, symmetry rollers (u_y = 0 on y = 0, u_x = 0 on x = 0), pressure 10 MPa on the
/// bore. Bore radial displacement within 0.1 %, hoop at the bore within 1 %. Also
/// σ_zz = ν (σ_xx + σ_yy) at every node to 1e-12.
#[test]
fn lame_plane_strain_quarter_ring() {
    let kind = Kind2d::PlaneStrain;
    let d = elasticity_2d(kind, E, NU);
    let mesh = grid([16, 24], true, 0.0, |s, t| {
        let r = RI + s * (RO - RI);
        let th = t * PI / 2.0;
        [r * th.cos(), r * th.sin()]
    });
    let mut f = vec![0.0; mesh.ndof()];
    add_edge_load(
        &mesh.nodes,
        &mesh.segs(S0),
        kind,
        EdgeLoad::Pressure(P),
        &mut f,
    );
    let mut fixed = BTreeMap::new();
    for i in mesh.side_nodes(T0) {
        fixed.insert(2 * i + 1, 0.0);
    }
    for i in mesh.side_nodes(T1) {
        fixed.insert(2 * i, 0.0);
    }
    let u = solve(mesh.stiffness(kind, &d), f, &fixed);
    let s = mesh.stress(kind, &d, &u);
    let (u_want, hoop_want) = lame(P, RI, RO, RI);
    for i in mesh.side_nodes(S0) {
        let p = mesh.nodes[i];
        let r = p[0].hypot(p[1]);
        let (c, sn) = (p[0] / r, p[1] / r);
        let ur = u[2 * i] * c + u[2 * i + 1] * sn;
        let hoop = s[i][0] * sn * sn + s[i][1] * c * c - 2.0 * s[i][3] * sn * c;
        let eu = (ur - u_want).abs() / u_want;
        let eh = (hoop - hoop_want).abs() / hoop_want;
        assert!(eu < 1e-3, "bore u {ur} vs {u_want}: {:.4} %", 100.0 * eu);
        assert!(eh < 1e-2, "hoop {hoop} vs {hoop_want}: {:.3} %", 100.0 * eh);
    }
    let scale = max_abs(s.iter().flat_map(|x| [x[0], x[1]]));
    for x in &s {
        assert!((x[2] - NU * (x[0] + x[1])).abs() < 1e-12 * scale);
    }
}

fn sum_uv(f: &[f64]) -> Pt2 {
    let mut s = [0.0; 2];
    for (k, v) in f.iter().enumerate() {
        s[k % 2] += v;
    }
    s
}

fn close(a: Pt2, b: Pt2, scale: f64) -> bool {
    (a[0] - b[0]).abs() < 1e-10 * scale && (a[1] - b[1]).abs() < 1e-10 * scale
}

/// Edge loads add up to the applied totals (to 1e-10), on straight and curved edges:
/// - pressure p on an open edge from P₁ to P₂: plane total p t (−Δv, Δu) (thickness t or
///   1 mm), since ∫ n ds = (Δv, −Δu) for any curve; axisymmetric axial total
///   p π (r₂² − r₁²), since n_a ds = −dr round 2πr;
/// - force: the given vector, whatever the edge shape;
/// - normal force F on a straight edge: −F n.
#[test]
fn edge_load_totals() {
    for quadratic in [false, true] {
        for kind in KINDS {
            let (r1, r2) = (5.0, 17.0);
            let mut mesh = rect([4, 2], quadratic, 0.1, [r1, r2], [0.0, 6.0]);
            if quadratic {
                for s in mesh.segs(T0) {
                    mesh.nodes[s.mid.unwrap()][1] += 0.4;
                }
            }
            let bottom = mesh.segs(T0);
            let p = 3.0;
            let mut f = vec![0.0; mesh.ndof()];
            add_edge_load(&mesh.nodes, &bottom, kind, EdgeLoad::Pressure(p), &mut f);
            let tot = sum_uv(&f);
            let want_v = match kind {
                Kind2d::PlaneStress(t) => p * t * (r2 - r1),
                Kind2d::PlaneStrain => p * (r2 - r1),
                Kind2d::Axisymmetric => p * PI * (r2 * r2 - r1 * r1),
            };
            assert!(
                (tot[1] - want_v).abs() < 1e-10 * want_v,
                "{kind:?} {tot:?} {want_v}"
            );
            if !kind.is_axisymmetric() {
                assert!(tot[0].abs() < 1e-10 * want_v, "{kind:?} {tot:?}");
            }

            let force = [12.0, -7.0];
            let mut f = vec![0.0; mesh.ndof()];
            let mut segs = bottom.clone();
            segs.extend(mesh.segs(S1));
            add_edge_load(&mesh.nodes, &segs, kind, EdgeLoad::Vector(force), &mut f);
            assert!(close(sum_uv(&f), force, 12.0), "{kind:?}");

            // Normal force on the straight right side (outward normal +u).
            let mut f = vec![0.0; mesh.ndof()];
            add_edge_load(
                &mesh.nodes,
                &mesh.segs(S1),
                kind,
                EdgeLoad::Normal(5.0),
                &mut f,
            );
            assert!(close(sum_uv(&f), [-5.0, 0.0], 5.0), "{kind:?}");
        }
    }
}

/// Gravity on the whole section adds up to ρ a V (to 1e-10), with curved interior Tri6
/// edges: V = t A (plane stress), A per 1 mm (plane strain), π (r₂² − r₁²) h
/// (axisymmetric, by Pappus' theorem; axial acceleration only).
#[test]
fn gravity_totals() {
    let rho = 7.85e-9;
    for quadratic in [false, true] {
        for kind in KINDS {
            let (r1, r2, h) = (3.0, 11.0, 5.0);
            let mesh = rect([4, 3], quadratic, 0.2, [r1, r2], [0.0, h]);
            let a = if kind.is_axisymmetric() {
                [0.0, -9806.65]
            } else {
                [3000.0, -9806.65]
            };
            let (f, vol) = mesh.gravity(kind, rho, a);
            let want_vol = match kind {
                Kind2d::PlaneStress(t) => t * (r2 - r1) * h,
                Kind2d::PlaneStrain => (r2 - r1) * h,
                Kind2d::Axisymmetric => PI * (r2 * r2 - r1 * r1) * h,
            };
            assert!(
                (vol - want_vol).abs() < 1e-10 * want_vol,
                "{kind:?} {vol} {want_vol}"
            );
            let want = [rho * a[0] * want_vol, rho * a[1] * want_vol];
            assert!(close(sum_uv(&f), want, want[1].abs()), "{kind:?}");
        }
    }
}

/// Roller normals: the bore of the quarter ring has the inward radial direction as its
/// outward normal at every node (mid nodes on the arc too).
#[test]
fn curved_edge_normals() {
    let mesh = grid([2, 6], true, 0.0, |s, t| {
        let r = RI + s * (RO - RI);
        let th = t * PI / 2.0;
        [r * th.cos(), r * th.sin()]
    });
    let normals = node_normals(&mesh.nodes, &mesh.segs(S0));
    assert_eq!(normals.len(), 13);
    for (i, n) in normals {
        let p = mesh.nodes[i];
        let r = p[0].hypot(p[1]);
        // A quadratic edge only approximates the arc: its normal is within ~1e-3.
        assert!(
            (n[0] + p[0] / r).abs() < 2e-3 && (n[1] + p[1] / r).abs() < 2e-3,
            "{i} {n:?}"
        );
    }
}
