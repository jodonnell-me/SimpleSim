//! Parts without enough fixtures (issue #157): soft springs and inertia relief. The
//! study's "Parts without enough fixtures" setting ([`FreeParts`]) is off ("Stop") by
//! default (owner decision); when it is on, every run says so in its checks
//! ([`FreePartsUsed`]).
//!
//! # Soft springs
//! A weak spring to the ground at every node, in every direction the part could move as
//! a rigid body (3D: x, y, z; 2D plane stress / strain: u, v; axisymmetric: along the
//! axis only). This is the "soft springs" or "weak springs" option of commercial static
//! solvers for parts that are not fully held (for example the "Use soft springs to
//! stabilize the model" option of SOLIDWORKS Simulation — to be checked). The springs
//! together are [`SOFT_SPRING_FACTOR`] (1e-9) times a stiffness scale of the part
//! (E × part size in 3D, E × axial length in axisymmetric, E × thickness in plane
//! stress, E × 1 mm in plane strain), shared equally between the nodes. With loads that balance, the springs
//! take only the force of the part's elastic movement times that factor; the run reports
//! their share of the load ([`FreePartsUsed::SoftSprings`]) and warns above
//! [`SOFT_SPRING_SHARE_LIMIT`] (0.1 %). A small unbalance under that limit can still let
//! the part drift on the weak springs, so the run also fits the best rigid-body motion to
//! the displacements (least squares) and says how far the part moved as a whole; the
//! check warns when that is more than the part's own bending and stretching (the drift
//! stays in the results, it is not removed). Loads that do not balance at all cannot be
//! held by such weak springs: the part would move away, and the run says so.
//!
//! # Inertia relief
//! The applied loads are balanced by the part's own inertia (d'Alembert's principle:
//! the part accelerates as a rigid body and −m·a acts on it like a load; e.g.
//! MSC Nastran, *Linear Static Analysis User's Guide*, inertia relief — to be checked).
//! With mass m, centre of mass c and inertia tensor J_c about c (from the element
//! volumes and the density, by the same quadrature as the loads), the rigid acceleration
//! a (at c) and angular acceleration α solve
//!
//!   m a = F,  J_c α = M_c,
//!
//! where F and M_c are the resultant force and moment about c of the applied nodal loads.
//! The inertia body force b(x) = −ρ (a + α × (x − c)) is added as consistent nodal loads
//! (∫ N_i b dV), so the total load is self-balanced: Σ f = 0 and Σ (x − c) × f = 0 up to
//! round-off (the same quadrature gives m, c, J_c and the loads, and Σ N_i = 1,
//! Σ N_i x_i = x, so the identities hold exactly in the discrete sums). The part is then
//! held against rigid motion by a minimal set of supports that are not redundant (3-2-1:
//! three directions at one node, the two across the line to a second node, and the one
//! across the plane of a third), whose reactions must come out ≈ 0; the run reports their
//! share of the load ([`FreePartsUsed::InertiaRelief`]) and warns above
//! [`INERTIA_SUPPORT_LIMIT`]. 2D plane studies: two translations and the turn about the
//! section normal; axisymmetric: the axial translation only (a radial load is a
//! self-balanced ring load and is left to the hoops).
//!
//! Inertia relief needs the material's density, and is refused for a part that also has
//! fixtures (the fixtures would hold part of the loads that the inertia already
//! balances) and, until remote masses are solved (#153), for a remote load with a mass.

use crate::SolveError;
use crate::element::{self, MAX_NN};
use crate::element2d::{Kind2d, MAX_NN2, Pt2, shape_2d};
use crate::loads::tri_rule;
use crate::solve::{SolveInput, SolvedFields};
use crate::springs::Spring;
use simplesim_core::run::{Point, RunControl};
use simplesim_core::{LoadKind, SolverSettings};

pub use simplesim_core::run::{FreePartsUsed, INERTIA_SUPPORT_LIMIT, SOFT_SPRING_SHARE_LIMIT};

/// All soft springs together are this fraction of the part's stiffness scale (see the
/// module notes): 1e-9. Small enough that a bar pulled at both ends puts far less than
/// 0.1 % of the load in the springs (tested); large enough that the equations stay well
/// inside double precision (the rigid-body stiffness is about 1e-9 of the elements').
pub const SOFT_SPRING_FACTOR: f64 = 1e-9;

/// Solves `input` with the study's solver settings: with "Parts without enough fixtures"
/// on [`FreeParts::Stop`] exactly as [`crate::solve`]; with soft springs or inertia relief
/// as the module notes say, the free-motion check skipped and the method reported in
/// `checks.free_parts`.
pub fn solve_with_settings(
    input: &SolveInput,
    settings: &SolverSettings,
    control: &RunControl,
) -> Result<SolvedFields, SolveError> {
    crate::solve::solve_inner(input, &[], settings.free_parts, control)
}

/// The plain-English refusal for inertia relief on this input, if any: no density, a
/// fixture (or test constraint) present, or a remote load with a mass.
pub(crate) fn inertia_relief_refusal(input: &SolveInput, has_supports: bool) -> Option<SolveError> {
    let m = input.material;
    if !(m.density > 0.0 && m.density.is_finite()) {
        return Some(SolveError::NotSupported(format!(
            "Inertia relief balances the loads with the part's own mass, and material '{}' \
             has no density. Enter a density for the material.",
            m.name
        )));
    }
    if has_supports {
        return Some(SolveError::NotSupported(
            "Inertia relief balances the loads with the part's own inertia, so it is for a \
             part with no fixtures. Suppress the fixtures, or set \"Parts without enough \
             fixtures\" to Soft springs or Stop."
                .into(),
        ));
    }
    input
        .loads
        .iter()
        .filter(|l| !l.suppressed)
        .find(|l| matches!(l.kind, LoadKind::Remote { mass: Some(mass), .. } if mass != 0.0))
        .map(|l| {
            SolveError::NotSupported(format!(
                "'{}': a remote load with a mass cannot be used with inertia relief in this \
                 version. Remove the mass, or set \"Parts without enough fixtures\" to Soft \
                 springs.",
                l.name
            ))
        })
}

/// The message when soft springs could not hold the part (it would move away because the
/// loads do not balance).
pub(crate) fn soft_springs_cannot_hold() -> SolveError {
    SolveError::FreeMotion(
        "Soft springs cannot hold this part: the loads do not balance, so it would move away. \
         Add fixtures that hold the part, or use inertia relief."
            .into(),
    )
}

/// One soft spring per node: stiffness `k` (N/mm) along each of `dirs` (unit, in the
/// solve's axes; 2D: section axes u, v, n), owned by support slot `owner`.
pub(crate) fn soft_springs(n_nodes: usize, dirs: &[[f64; 3]], k: f64, owner: usize) -> Vec<Spring> {
    let mut km = vec![0.0; 9];
    for d in dirs {
        for p in 0..3 {
            for q in 0..3 {
                km[3 * p + q] += k * d[p] * d[q];
            }
        }
    }
    (0..n_nodes)
        .map(|node| Spring {
            nodes: vec![node],
            k: km.clone(),
            owner,
        })
        .collect()
}

/// The stiffness of each node's soft spring (N/mm): [`SOFT_SPRING_FACTOR`] × `scale`
/// (the part's stiffness scale, N/mm) shared by `n_nodes`.
pub(crate) fn soft_spring_stiffness(scale: f64, n_nodes: usize) -> f64 {
    SOFT_SPRING_FACTOR * scale / n_nodes.max(1) as f64
}

/// Share of the load taken by the soft springs: Σ |spring force at node| / Σ |applied
/// nodal force| (`fs` and `f` 3 entries per node). 0 when nothing is applied.
pub(crate) fn spring_share(fs: &[f64], f: &[f64]) -> f64 {
    let mag = |v: &[f64]| -> f64 {
        v.chunks(3)
            .map(|c| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt())
            .sum()
    };
    let load = mag(f);
    if load > 0.0 { mag(fs) / load } else { 0.0 }
}

/// How far the part moved as a whole, and how much it moved on top of that (mm): the
/// largest node movement of the best-fit rigid-body motion t + ω × (x − c) of the
/// displacements `u` (3 per node; least squares over the nodes, c their mean: then
/// t = mean(u) and (Σ |r|² I − r rᵀ) ω = Σ r × u), and the largest node movement of
/// u minus that motion.
pub(crate) fn rigid_split_3d(nodes: &[Point], u: &[f64]) -> (f64, f64) {
    let n = nodes.len().max(1) as f64;
    let mut c = [0.0; 3];
    let mut t = [0.0; 3];
    for (i, x) in nodes.iter().enumerate() {
        for k in 0..3 {
            c[k] += x[k] / n;
            t[k] += u[3 * i + k] / n;
        }
    }
    let mut a = [[0.0; 3]; 3];
    let mut b = [0.0; 3];
    for (i, x) in nodes.iter().enumerate() {
        let r = sub(*x, c);
        let rr = dot(r, r);
        for p in 0..3 {
            for q in 0..3 {
                a[p][q] += if p == q { rr } else { 0.0 } - r[p] * r[q];
            }
        }
        let m = cross(r, [u[3 * i], u[3 * i + 1], u[3 * i + 2]]);
        for k in 0..3 {
            b[k] += m[k];
        }
    }
    let w = solve3(a, b).unwrap_or([0.0; 3]);
    let (mut rigid, mut elastic) = (0.0_f64, 0.0_f64);
    for (i, x) in nodes.iter().enumerate() {
        let spin = cross(w, sub(*x, c));
        let g: Point = std::array::from_fn(|k| t[k] + spin[k]);
        let e: Point = std::array::from_fn(|k| u[3 * i + k] - g[k]);
        rigid = rigid.max(norm(g));
        elastic = elastic.max(norm(e));
    }
    (rigid, elastic)
}

/// [`rigid_split_3d`] for a 2D solve (`u` 3 per node in section axes, the third zero):
/// plane studies fit two translations and the turn about the normal; axisymmetric the
/// axial translation only.
pub(crate) fn rigid_split_2d(local: &[Pt2], u: &[f64], axi: bool) -> (f64, f64) {
    let n = local.len().max(1) as f64;
    let mut c = [0.0; 2];
    let mut t = [0.0; 2];
    for (i, x) in local.iter().enumerate() {
        for k in 0..2 {
            c[k] += x[k] / n;
            t[k] += u[3 * i + k] / n;
        }
    }
    let mut w = 0.0;
    if axi {
        t[0] = 0.0;
    } else {
        let (mut num, mut den) = (0.0, 0.0);
        for (i, x) in local.iter().enumerate() {
            let r = [x[0] - c[0], x[1] - c[1]];
            num += r[0] * u[3 * i + 1] - r[1] * u[3 * i];
            den += r[0] * r[0] + r[1] * r[1];
        }
        if den > 0.0 {
            w = num / den;
        }
    }
    let (mut rigid, mut elastic) = (0.0_f64, 0.0_f64);
    for (i, x) in local.iter().enumerate() {
        let r = [x[0] - c[0], x[1] - c[1]];
        let g = [t[0] - w * r[1], t[1] + w * r[0]];
        let e = [u[3 * i] - g[0], u[3 * i + 1] - g[1]];
        rigid = rigid.max(g[0].hypot(g[1]));
        elastic = elastic.max(e[0].hypot(e[1]));
    }
    (rigid, elastic)
}

// ---------------------------------------------------------------------------------------
// Small vector helpers.

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: Point) -> Option<Point> {
    let l = norm(a);
    (l.is_finite() && l > 0.0).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// x = A⁻¹ b for a symmetric 3 × 3 matrix (Cramer's rule); `None` if A is singular.
fn solve3(a: [[f64; 3]; 3], b: Point) -> Option<Point> {
    let det = dot(a[0], cross(a[1], a[2]));
    if !(det.is_finite() && det.abs() > 0.0) {
        return None;
    }
    let col = |k: usize| -> [[f64; 3]; 3] {
        let mut m = a;
        for r in 0..3 {
            m[r][k] = b[r];
        }
        m
    };
    let d = |m: [[f64; 3]; 3]| dot(m[0], cross(m[1], m[2]));
    Some([d(col(0)) / det, d(col(1)) / det, d(col(2)) / det])
}

// ---------------------------------------------------------------------------------------
// Inertia relief, 3D

/// Collapsed 3-point Gauss rule on the reference tetrahedron: (volume coordinates,
/// weight); the weights sum to 1/6. x = u, y = v (1 − u), z = w (1 − u)(1 − v) with
/// dx dy dz = (1 − u)² (1 − v) du dv dw (Duffy's transformation; e.g. A. H. Stroud,
/// *Approximate Calculation of Multiple Integrals*, 1971 — to be checked). Gauss–Legendre
/// with 3 points is exact to degree 5 in each of u, v, w, so the rule is exact for
/// polynomials of degree 3 in x, y, z: N_i (degree 2) times a linear body force on a
/// straight Tet10.
fn tet_rule() -> Vec<([f64; 4], f64)> {
    let h = 0.6_f64.sqrt();
    let gp = [(-h, 5.0 / 9.0), (0.0, 8.0 / 9.0), (h, 5.0 / 9.0)];
    let mut rule = Vec::with_capacity(27);
    for (gu, wu) in gp {
        let u = 0.5 * (gu + 1.0);
        for (gv, wv) in gp {
            let v = 0.5 * (gv + 1.0);
            for (gw, ww) in gp {
                let w = 0.5 * (gw + 1.0);
                let (x, y, z) = (u, v * (1.0 - u), w * (1.0 - u) * (1.0 - v));
                rule.push((
                    [1.0 - x - y - z, x, y, z],
                    0.125 * wu * wv * ww * (1.0 - u) * (1.0 - u) * (1.0 - v),
                ));
            }
        }
    }
    rule
}

/// A quadrature point of one element: node indices, shape values, position, weight
/// (mass per unit density there, mm³).
struct QuadPoint<'a> {
    nodes: &'a [usize],
    n: [f64; MAX_NN],
    x: Point,
    dv: f64,
}

fn for_each_point_3d(
    nodes: &[Point],
    conn: &[usize],
    nn: usize,
    mut visit: impl FnMut(&QuadPoint),
) -> Result<(), SolveError> {
    let rule = tet_rule();
    for el in conn.chunks_exact(nn) {
        let mut x = [[0.0; 3]; MAX_NN];
        for (i, &n) in el.iter().enumerate() {
            x[i] = nodes[n];
        }
        for (l, w) in &rule {
            let (det, _) = element::gradients(nn, &x, l).ok_or_else(|| {
                SolveError::Numerical("An element is inverted, so its mass cannot be found.".into())
            })?;
            let n = element::shape_values(nn, l);
            let mut p = [0.0; 3];
            for i in 0..nn {
                for k in 0..3 {
                    p[k] += n[i] * x[i][k];
                }
            }
            visit(&QuadPoint {
                nodes: el,
                n,
                x: p,
                dv: w * det,
            });
        }
    }
    Ok(())
}

/// What inertia relief adds to a 3D solve.
pub(crate) struct Relief {
    /// The inertia loads, 3 entries per node (N).
    pub loads: Vec<f64>,
    /// The six supports (node, unit direction) of the 3-2-1 hold.
    pub holds: Vec<(usize, Point)>,
    /// Acceleration at the centre of mass (mm/s², solve axes).
    pub acceleration: Point,
    /// Angular acceleration (rad/s², solve axes).
    pub angular: Point,
}

/// The mass (t) and the centre of mass (mm) that inertia relief uses, by its own quadrature.
/// `bodies` as in [`inertia_relief_3d`].
pub(crate) fn mass_and_centre_3d(
    nodes: &[Point],
    bodies: &[(&[usize], f64)],
    nn: usize,
) -> Result<(f64, Point), SolveError> {
    let mut mass = 0.0;
    let mut first = [0.0; 3];
    for &(conn, rho) in bodies {
        for_each_point_3d(nodes, conn, nn, |q| {
            mass += rho * q.dv;
            for k in 0..3 {
                first[k] += rho * q.dv * q.x[k];
            }
        })?;
    }
    if !(mass > 0.0 && mass.is_finite()) {
        return Err(SolveError::Numerical("the part has no mass.".into()));
    }
    Ok((mass, first.map(|v| v / mass)))
}

/// Inertia relief for a 3D mesh: the inertia loads that balance the applied nodal loads
/// `f` (3 per node), and the 3-2-1 hold. `bodies`: the connectivity of each part and its
/// density (t/mm³).
pub(crate) fn inertia_relief_3d(
    nodes: &[Point],
    bodies: &[(&[usize], f64)],
    nn: usize,
    f: &[f64],
) -> Result<Relief, SolveError> {
    let (mass, c) = mass_and_centre_3d(nodes, bodies, nn)?;
    // Inertia tensor about c: J = ∫ ρ (|r|² I − r ⊗ r) dV.
    let mut j = [[0.0; 3]; 3];
    for &(conn, rho) in bodies {
        for_each_point_3d(nodes, conn, nn, |q| {
            let r = sub(q.x, c);
            let rr = dot(r, r);
            for a in 0..3 {
                for b in 0..3 {
                    let delta = if a == b { rr } else { 0.0 };
                    j[a][b] += rho * q.dv * (delta - r[a] * r[b]);
                }
            }
        })?;
    }
    let mut force = [0.0; 3];
    let mut moment = [0.0; 3];
    for (i, x) in nodes.iter().enumerate() {
        let fi = [f[3 * i], f[3 * i + 1], f[3 * i + 2]];
        let m = cross(sub(*x, c), fi);
        for k in 0..3 {
            force[k] += fi[k];
            moment[k] += m[k];
        }
    }
    let acceleration = force.map(|v| v / mass);
    let angular = solve3(j, moment).ok_or_else(|| {
        SolveError::Numerical("the part's inertia could not be found (it has no volume).".into())
    })?;
    let mut loads = vec![0.0; f.len()];
    for &(conn, rho) in bodies {
        for_each_point_3d(nodes, conn, nn, |q| {
            let r = sub(q.x, c);
            let spin = cross(angular, r);
            let b: Point = std::array::from_fn(|k| -rho * (acceleration[k] + spin[k]));
            for (i, &node) in q.nodes.iter().enumerate() {
                for k in 0..3 {
                    loads[3 * node + k] += q.n[i] * b[k] * q.dv;
                }
            }
        })?;
    }
    let holds = hold_points_3d(nodes, bodies.iter().flat_map(|b| b.0).copied(), c)?;
    Ok(Relief {
        loads,
        holds,
        acceleration,
        angular,
    })
}

/// The node of `candidates` that maximises `score` (ties: the lowest node number).
fn best_node(candidates: &[usize], score: impl Fn(usize) -> f64) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for &n in candidates {
        let s = score(n);
        if best.is_none_or(|(bn, bs)| s > bs || (s == bs && n < bn)) {
            best = Some((n, s));
        }
    }
    best
}

/// The 3-2-1 hold of a 3D part (see the module notes): node P1 (furthest from the centre
/// of mass) in x, y, z; node P2 (furthest from P1) across the line P1P2; node P3
/// (furthest from that line) across the plane P1P2P3.
pub(crate) fn hold_points_3d(
    nodes: &[Point],
    conn: impl Iterator<Item = usize>,
    c: Point,
) -> Result<Vec<(usize, Point)>, SolveError> {
    let mut used: Vec<usize> = conn.collect();
    used.sort_unstable();
    used.dedup();
    let flat = || SolveError::Numerical("the part is flat or a line, so it cannot be held.".into());
    let (p1, _) = best_node(&used, |n| norm(sub(nodes[n], c))).ok_or_else(flat)?;
    let (p2, _) = best_node(&used, |n| norm(sub(nodes[n], nodes[p1]))).ok_or_else(flat)?;
    let d12 = unit(sub(nodes[p2], nodes[p1])).ok_or_else(flat)?;
    let (p3, off) =
        best_node(&used, |n| norm(cross(d12, sub(nodes[n], nodes[p1])))).ok_or_else(flat)?;
    let size = norm(sub(nodes[p2], nodes[p1]));
    if off.is_nan() || off <= 1e-6 * size {
        return Err(flat());
    }
    let normal = unit(cross(d12, sub(nodes[p3], nodes[p1]))).ok_or_else(flat)?;
    let across = cross(normal, d12);
    Ok(vec![
        (p1, [1.0, 0.0, 0.0]),
        (p1, [0.0, 1.0, 0.0]),
        (p1, [0.0, 0.0, 1.0]),
        (p2, normal),
        (p2, across),
        (p3, normal),
    ])
}

// ---------------------------------------------------------------------------------------
// Inertia relief, 2D

fn for_each_point_2d(
    local: &[Pt2],
    conn: &[usize],
    nn: usize,
    kind: Kind2d,
    mut visit: impl FnMut(&[usize], &[f64; MAX_NN2], Pt2, f64),
) -> Result<(), SolveError> {
    for el in conn.chunks_exact(nn) {
        let mut x = [[0.0; 2]; MAX_NN2];
        for (i, &n) in el.iter().enumerate() {
            x[i] = local[n];
        }
        for (l, w) in tri_rule() {
            let (n, dn) = shape_2d(nn, &l);
            let mut p = [0.0; 2];
            let mut jac = [[0.0; 2]; 2];
            for i in 0..nn {
                for a in 0..2 {
                    p[a] += n[i] * x[i][a];
                    for b in 0..2 {
                        jac[a][b] += x[i][a] * dn[i][b];
                    }
                }
            }
            let det = jac[0][0] * jac[1][1] - jac[0][1] * jac[1][0];
            if det.is_nan() || det <= 0.0 {
                return Err(SolveError::Numerical(
                    "An element is inverted, so its mass cannot be found.".into(),
                ));
            }
            visit(el, &n, p, w * det * kind.weight(p[0]));
        }
    }
    Ok(())
}

/// What inertia relief adds to a 2D solve, in section axes (u, v, n).
pub(crate) struct Relief2d {
    /// The inertia loads, 2 entries per node (u, v) (N; per mm in plane strain).
    pub loads: Vec<f64>,
    /// The supports (node, unit direction in (u, v, n)).
    pub holds: Vec<(usize, Point)>,
    /// Acceleration at the centre of mass (mm/s², (u, v)).
    pub acceleration: [f64; 2],
    /// Angular acceleration about the section normal (rad/s²; 0 for axisymmetric).
    pub angular: f64,
}

/// Inertia relief for a 2D mesh (`local` node coordinates, `f2` the applied loads, 2 per
/// node). Plane studies: two translations and the turn; axisymmetric: axial only.
pub(crate) fn inertia_relief_2d(
    local: &[Pt2],
    conn: &[usize],
    nn: usize,
    kind: Kind2d,
    rho: f64,
    f2: &[f64],
) -> Result<Relief2d, SolveError> {
    let mut mass = 0.0;
    let mut first = [0.0; 2];
    for_each_point_2d(local, conn, nn, kind, |_, _, p, dv| {
        mass += rho * dv;
        first[0] += rho * dv * p[0];
        first[1] += rho * dv * p[1];
    })?;
    if !(mass > 0.0 && mass.is_finite()) {
        return Err(SolveError::Numerical("the part has no mass.".into()));
    }
    let c = [first[0] / mass, first[1] / mass];
    let mut force = [0.0; 2];
    let mut moment = 0.0;
    for (i, x) in local.iter().enumerate() {
        let (fu, fv) = (f2[2 * i], f2[2 * i + 1]);
        force[0] += fu;
        force[1] += fv;
        moment += (x[0] - c[0]) * fv - (x[1] - c[1]) * fu;
    }
    let axi = kind.is_axisymmetric();
    let (acceleration, angular) = if axi {
        // Radial loads are self-balanced ring loads: only the axial motion is rigid.
        ([0.0, force[1] / mass], 0.0)
    } else {
        let mut polar = 0.0;
        for_each_point_2d(local, conn, nn, kind, |_, _, p, dv| {
            let r = [p[0] - c[0], p[1] - c[1]];
            polar += rho * dv * (r[0] * r[0] + r[1] * r[1]);
        })?;
        if polar.is_nan() || polar <= 0.0 {
            return Err(SolveError::Numerical(
                "the part's inertia could not be found (it has no area).".into(),
            ));
        }
        ([force[0] / mass, force[1] / mass], moment / polar)
    };
    let mut loads = vec![0.0; f2.len()];
    for_each_point_2d(local, conn, nn, kind, |el, n, p, dv| {
        let r = [p[0] - c[0], p[1] - c[1]];
        // α n × r = α (−r_v, r_u).
        let b = [
            -rho * (acceleration[0] - angular * r[1]),
            -rho * (acceleration[1] + angular * r[0]),
        ];
        for (i, &node) in el.iter().enumerate() {
            loads[2 * node] += n[i] * b[0] * dv;
            loads[2 * node + 1] += n[i] * b[1] * dv;
        }
    })?;
    let mut used: Vec<usize> = conn.to_vec();
    used.sort_unstable();
    used.dedup();
    let flat = || SolveError::Numerical("the 2D shape is a line, so it cannot be held.".into());
    let dist = |a: Pt2, b: Pt2| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    let (p1, _) = best_node(&used, |n| dist(local[n], c)).ok_or_else(flat)?;
    let holds = if axi {
        vec![(p1, [0.0, 1.0, 0.0])]
    } else {
        let (p2, d) = best_node(&used, |n| dist(local[n], local[p1])).ok_or_else(flat)?;
        if d.is_nan() || d <= 0.0 {
            return Err(flat());
        }
        let e = [
            (local[p2][0] - local[p1][0]) / d,
            (local[p2][1] - local[p1][1]) / d,
        ];
        vec![
            (p1, [1.0, 0.0, 0.0]),
            (p1, [0.0, 1.0, 0.0]),
            (p2, [-e[1], e[0], 0.0]),
        ]
    };
    Ok(Relief2d {
        loads,
        holds,
        acceleration,
        angular,
    })
}

/// Share of the load the hold points take: Σ |reaction along each held direction| /
/// Σ |applied nodal force| (user loads only, 3 entries per node). `internal` is K u and
/// `total` the loads solved with (applied + inertia), 3 entries per node, in the axes of
/// the hold directions.
pub(crate) fn hold_share(
    holds: &[(usize, Point)],
    internal: &[f64],
    total: &[f64],
    applied: &[f64],
) -> f64 {
    let reaction: f64 = holds
        .iter()
        .map(|(n, d)| {
            let r = [
                internal[3 * n] - total[3 * n],
                internal[3 * n + 1] - total[3 * n + 1],
                internal[3 * n + 2] - total[3 * n + 2],
            ];
            dot(*d, r).abs()
        })
        .sum();
    let load: f64 = applied
        .chunks(3)
        .map(|c| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt())
        .sum();
    if load > 0.0 { reaction / load } else { 0.0 }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn tet_rule_weights_and_degree() {
        let rule = tet_rule();
        let total: f64 = rule.iter().map(|(_, w)| w).sum();
        assert!((total - 1.0 / 6.0).abs() < 1e-15);
        // ∫ x³ over the unit tetrahedron = 3! / 6! = 1/120 (Dirichlet / area-coordinate
        // formula ∫ L1^a L2^b L3^c L4^d = a! b! c! d! 3! / (a+b+c+d+3)! times the volume
        // 1/6; e.g. Zienkiewicz & Taylor — to be checked); ∫ x y z = 1/720.
        let x3: f64 = rule.iter().map(|(l, w)| w * l[1].powi(3)).sum();
        assert!((x3 - 1.0 / 120.0).abs() < 1e-15, "{x3}");
        let xyz: f64 = rule.iter().map(|(l, w)| w * l[1] * l[2] * l[3]).sum();
        assert!((xyz - 1.0 / 720.0).abs() < 1e-15, "{xyz}");
    }

    /// A rigid motion (translation + small turn) plus a known stretch splits into the two.
    #[test]
    fn rigid_split_separates_drift_from_deformation() {
        let nodes: Vec<Point> = (0..27)
            .map(|i| {
                [
                    (i % 3) as f64 * 10.0,
                    ((i / 3) % 3) as f64 * 5.0,
                    (i / 9) as f64 * 5.0,
                ]
            })
            .collect();
        let (t, w) = ([3.0, -1.0, 2.0], [0.0, 0.01, 0.0]);
        let c = [10.0, 5.0, 5.0];
        let mut u = Vec::new();
        for x in &nodes {
            let spin = cross(w, sub(*x, c));
            // Stretch along x about the centre: 0.001 (x − 10), no net motion.
            u.extend([
                t[0] + spin[0] + 0.001 * (x[0] - 10.0),
                t[1] + spin[1],
                t[2] + spin[2],
            ]);
        }
        let (rigid, elastic) = rigid_split_3d(&nodes, &u);
        assert!((elastic - 0.01).abs() < 1e-12, "{elastic}");
        let want = nodes
            .iter()
            .map(|x| norm(std::array::from_fn(|k| t[k] + cross(w, sub(*x, c))[k])))
            .fold(0.0, f64::max);
        assert!((rigid - want).abs() < 1e-12, "{rigid} vs {want}");
        let local: Vec<Pt2> = nodes.iter().map(|p| [p[0], p[1]]).collect();
        let u2: Vec<f64> = local
            .iter()
            .flat_map(|p| [2.0 - 0.01 * (p[1] - 5.0), 1.0 + 0.01 * (p[0] - 10.0), 0.0])
            .collect();
        let (r2, e2) = rigid_split_2d(&local, &u2, false);
        assert!(e2 < 1e-12 && r2 > 2.0);
        let (ra, ea) = rigid_split_2d(&local, &u2, true);
        assert!((ra - 1.0).abs() < 0.11 && ea > 1.0);
    }

    #[test]
    fn solve3_and_soft_springs() {
        let a = [[4.0, 1.0, 0.0], [1.0, 3.0, 1.0], [0.0, 1.0, 2.0]];
        let x = solve3(a, [1.0, 2.0, 3.0]).unwrap();
        for r in 0..3 {
            let v: f64 = (0..3).map(|k| a[r][k] * x[k]).sum();
            assert!((v - [1.0, 2.0, 3.0][r]).abs() < 1e-14);
        }
        let s = soft_springs(2, &[[0.0, 1.0, 0.0]], 5.0, 7);
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].nodes, vec![1]);
        assert_eq!(s[0].k, vec![0.0, 0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(s[0].owner, 7);
        assert!((spring_share(&[3.0, 4.0, 0.0], &[0.0, 0.0, 500.0]) - 0.01).abs() < 1e-15);
    }
}
