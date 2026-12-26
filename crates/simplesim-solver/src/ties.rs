//! Joining the meshes of two parts by calculation (0.9.4, issue #340): every Sliding joint,
//! and every Bonded joint whose faces do not share one mesh.
//!
//! # Method
//! Nitsche's method with the stress of one side. Side s is the "stress side", side m the
//! other. At every point x of the joined area on the faces of s, with n the outward normal
//! of s, σ_s the stress of its element, ⟦u⟧ = u_s − u_m the opening and Π what the joint holds
//! (everything when Bonded, only the direction square to the faces when Sliding):
//!
//! ```text
//!   K_tie:  − ∫ Π σ_s(u) n · ⟦v⟧ − ∫ ⟦u⟧ · Π σ_s(v) n + ∫ ⟦u⟧ · Γ ⟦v⟧
//!   force per area on s:   t = Π σ_s(u) n − Γ ⟦u⟧ ,   on m: −t at the same point
//! ```
//!
//! The first term is the stress that the joint passes on, the second makes K symmetric, the
//! third keeps ⟦u⟧ small. A state with ⟦u⟧ = 0 and equal stress on both sides satisfies the
//! equations exactly for any Γ, so a constant stress passes through two meshes that do not
//! match without any error (patch test), unlike methods that tie nodes to faces. (J. Nitsche
//! 1971; for joining meshes R. Becker, P. Hansbo, R. Stenberg 2003, "A finite element method
//! for domain decomposition with non-matching grids" — both from memory, to be checked. The
//! properties used here are derived below and tested.)
//!
//! # How large Γ must be
//! K stays positive definite when the third term outweighs the first two. With D the
//! elasticity matrix of s, N the 6 × 3 matrix of a normal (σ n = Nᵀ σ) and Q = Nᵀ D N:
//! σ n = Nᵀ D ε, and by the Cauchy–Schwarz inequality in the inner product of D,
//! (σ n)ᵀ Q⁻¹ (σ n) ≤ εᵀ D ε. On a tetrahedron of volume V whose faces of total area A are in
//! the joint, a function of degree p on a face is bounded by its values inside:
//! ∫_A f² ≤ C (A / V) ∫_V f² with C = (p + 1)(p + 3) / 3 (T. Warburton, J. S. Hesthaven 2003,
//! "On the constants in hp-finite element trace inverse inequalities" — from memory, to be
//! checked; the constant is checked by a test here). The stress has degree p = 0 in a Tet4 and
//! 1 in a Tet10. So ∫ (σ n)ᵀ Q⁻¹ (σ n) ≤ C (A/V) ∫ εᵀ D ε, and with Γ = α C (A/V) Q the sum is
//! positive for every α > 1. α = [`SAFETY`].
//!
//! The stress side is the softer one (else the finer one): Γ then follows the softer
//! material, which keeps the equations well conditioned however stiff the other is.
//!
//! # Gaps, forces and moments
//! With r the step from the face of m to the face of s at x (between the CAD faces, so 0 where
//! they touch), u_m at x is that of the point x − r on m, moved along by the turn there:
//! u_m = u(x − r) + ω × r with ω = ½ curl u, as if a stiff piece bridged the gap. An even pull
//! passes a gap exactly, any rigid movement of both parts gives ⟦u⟧ = 0 exactly, and t and −t
//! act at the same point, so force and moment balance to round-off with any gap and any
//! meshes. Facets that do not meet although the faces touch need no r: the shape functions of
//! m hold a little outside its element too.
//!
//! # Which points belong to the joint
//! Each triangle of s is cut into pieces by the triangles of m, seen along the normal of s,
//! and integrated piece by piece (Dunavant's degree-4 rule). A point counts when the CAD
//! faces there are within the gap limit; for faces that are not flat, round or a ball the
//! meshes are measured instead, with room for their facets.
//!
//! # Sliding round faces
//! Π uses the normal of the CAD surface, not of the facet, so a pin turns in its hole without
//! any resistance from the mesh.

use crate::SolveError;
use crate::element::{self, MAX_ND, MAX_NN, Mat6};
use crate::loads::{EdgeMap, tri_nodes, tri_rule, tri_shape};
use crate::solve::TakeMatrix;
use crate::surface::{Surface, add_scaled, dot, norm, sub, unit};
use simplesim_core::run::{FeMesh, Point};
use std::collections::{BTreeSet, HashMap};

/// α of the module notes. It must be above 1; the margin is for curved elements, and for an
/// element with faces in several joints, each of which only counts its own.
pub(crate) const SAFETY: f64 = 4.0;
/// Largest cosine between the normals of two triangles that are joined (120° apart or more):
/// coarse facets of a round face are well inside it, the two sides of a thin wall are not.
const FACING: f64 = -0.5;
/// Largest distance between facets and the exact face, as a share of the triangle's size:
/// for a facet that spans 30° of a circle (12 elements round) the chord is 0.066 of its
/// length from the arc; a curved triangle is much closer.
const FACET: [f64; 2] = [0.1, 0.02];

type Mat3 = [[f64; 3]; 3];

/// One side of a joint.
pub(crate) struct Side<'a> {
    /// Its triangles (corner nodes, outward) with the surface of their CAD face.
    pub triangles: Vec<([usize; 3], Option<Surface>)>,
    /// Elasticity of its part.
    pub d: &'a Mat6,
}

/// What [`Tie::new`] needs of the mesh.
#[derive(Clone, Copy)]
pub(crate) struct TieMesh<'a> {
    pub mesh: &'a FeMesh,
    pub conn: &'a [usize],
    pub nn: usize,
    pub edges: Option<&'a EdgeMap>,
}

impl TieMesh<'_> {
    fn nodes_of(&self, e: usize) -> &[usize] {
        &self.conn[e * self.nn..(e + 1) * self.nn]
    }

    pub fn coords(&self, e: usize) -> [Point; MAX_NN] {
        let mut x = [[0.0; 3]; MAX_NN];
        for (x, n) in x.iter_mut().zip(self.nodes_of(e)) {
            *x = self.mesh.nodes[*n];
        }
        x
    }
}

/// A point of the joined area.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TiePoint {
    /// Element of the stress side and the volume coordinates in it.
    s: (usize, [f64; 4]),
    /// The same for the other side.
    m: (usize, [f64; 4]),
    /// Where (mm).
    pub x: Point,
    /// r of the module notes: from the point of m to `x` (mm).
    arm: Point,
    /// Its share of the area (mm²).
    pub area: f64,
    /// Outward normal of the mesh of the stress side.
    facet: Point,
    /// What the joint holds: `None` everything, else only this unit direction (square to the
    /// faces, out of the stress side).
    pub along: Option<Point>,
    /// Γ.
    gamma: Mat3,
}

/// One joint, tied.
pub(crate) struct Tie {
    /// Whether the stress side is the joint's second one.
    pub swapped: bool,
    pub points: Vec<TiePoint>,
    /// The stress side's elasticity.
    d: Mat6,
    /// Whether some points had no exact normal (a sliding joint on faces of another shape).
    pub inexact_normal: bool,
    /// Area within the limit that could not be joined all the same (mm²).
    pub lost: f64,
    /// The triangles (corners, sorted) with joined places: of the stress side, of the other.
    joined: [BTreeSet<[usize; 3]>; 2],
}

/// A triangle with its element.
struct Tri {
    corners: [usize; 3],
    nodes: Vec<usize>,
    element: usize,
    /// Which corner of the element each corner is.
    local: [usize; 3],
    surface: Option<Surface>,
    /// Normal of the flat triangle through the corners, twice its area long.
    normal: Point,
}

fn cross(a: Point, b: Point) -> Point {
    crate::coupling::cross(a, b)
}

fn sorted(mut t: [usize; 3]) -> [usize; 3] {
    t.sort_unstable();
    t
}

/// The triangles of both sides with their elements.
fn read(tm: &TieMesh, sides: [&Side; 2]) -> Result<[Vec<Tri>; 2], SolveError> {
    let mut wanted: HashMap<[usize; 3], Option<(usize, [usize; 4])>> = HashMap::new();
    for side in sides {
        for (t, _) in &side.triangles {
            wanted.insert(sorted(*t), None);
        }
    }
    for (e, t) in tm.mesh.tets.iter().enumerate() {
        for k in 0..4 {
            let f = sorted([t[(k + 1) % 4], t[(k + 2) % 4], t[(k + 3) % 4]]);
            if let Some(v) = wanted.get_mut(&f) {
                *v = Some((e, *t));
            }
        }
    }
    let mut out = [Vec::new(), Vec::new()];
    for (side, out) in sides.iter().zip(&mut out) {
        for (t, surface) in &side.triangles {
            let (element, tet) = wanted.get(&sorted(*t)).copied().flatten().ok_or_else(|| {
                SolveError::Numerical("a triangle of a joint belongs to no element.".into())
            })?;
            let p = t.map(|n| tm.mesh.nodes[n]);
            out.push(Tri {
                corners: *t,
                nodes: tri_nodes(t, tm.edges)?,
                element,
                local: t.map(|n| tet.iter().position(|m| *m == n).unwrap_or(0)),
                surface: *surface,
                normal: cross(sub(p[1], p[0]), sub(p[2], p[0])),
            });
        }
    }
    Ok(out)
}

/// N of the module notes for normal `n`: σ n = Nᵀ σ with σ = (xx, yy, zz, xy, yz, zx).
fn normal_matrix(n: Point) -> [[f64; 3]; 6] {
    [
        [n[0], 0.0, 0.0],
        [0.0, n[1], 0.0],
        [0.0, 0.0, n[2]],
        [n[1], n[0], 0.0],
        [0.0, n[2], n[1]],
        [n[2], 0.0, n[0]],
    ]
}

/// Q = Nᵀ D N.
fn stiffness_across(d: &Mat6, n: Point) -> Mat3 {
    let nm = normal_matrix(n);
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let mut v = 0.0;
            for a in 0..6 {
                for b in 0..6 {
                    v += nm[a][i] * d[a][b] * nm[b][j];
                }
            }
            v
        })
    })
}

fn times(a: &Mat3, v: Point) -> Point {
    std::array::from_fn(|i| dot(a[i], v))
}

/// Volume coordinates of the point `x` in an element, also outside it: Newton's method on
/// x = Σ N_i x_i (one step is exact for straight sides). `None` when it does not settle.
fn locate(nn: usize, x: &[Point; MAX_NN], at: Point) -> Option<[f64; 4]> {
    let (lo, hi) = simplesim_core::run::bounds_of(&x[..4])?;
    let size = norm(sub(hi, lo));
    // Start on the straight-sided element.
    let mut l = [0.25; 4];
    let mut straight = [[0.0; 3]; MAX_NN];
    straight[..4].copy_from_slice(&x[..4]);
    for round in 0..30 {
        let (nn, x) = if round == 0 { (4, &straight) } else { (nn, x) };
        let n = element::shape_values(nn, &l);
        let here: Point = std::array::from_fn(|k| (0..nn).map(|i| n[i] * x[i][k]).sum());
        let miss = sub(at, here);
        let round_off = 1e-13 * size + 1e-15 * norm(at);
        if round > 0 && (norm(miss) <= round_off || (round == 29 && norm(miss) <= 1e-9 * size)) {
            return Some(l);
        }
        // ∂L_i/∂x: the gradients of the straight element's shape functions are those of L;
        // for a curved one the Jacobian gives them.
        let g = element::volume_gradients(nn, x, &l)?;
        let step: [f64; 4] = std::array::from_fn(|i| dot(g[i], miss));
        for (l, s) in l.iter_mut().zip(step) {
            *l += s;
        }
        if round > 0 && step.iter().all(|s| s.abs() <= 1e-14) {
            return Some(l);
        }
        if l.iter().any(|v| v.abs() > 50.0 || !v.is_finite()) {
            return None;
        }
    }
    None
}

/// The part of the reference triangle (s, t ≥ 0, s + t ≤ 1) inside the triangle `with`
/// (Sutherland–Hodgman).
pub(crate) fn clip(with: [[f64; 2]; 3]) -> Vec<[f64; 2]> {
    let mut poly = with.to_vec();
    let inside: [fn([f64; 2]) -> f64; 3] = [|p| p[0], |p| p[1], |p| 1.0 - p[0] - p[1]];
    for f in inside {
        let mut out = Vec::with_capacity(poly.len() + 1);
        for (i, p) in poly.iter().enumerate() {
            let q = poly[(i + 1) % poly.len()];
            let (a, b) = (f(*p), f(q));
            if a >= 0.0 {
                out.push(*p);
            }
            if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
                let s = a / (a - b);
                out.push([p[0] + s * (q[0] - p[0]), p[1] + s * (q[1] - p[1])]);
            }
        }
        poly = out;
        if poly.len() < 3 {
            return Vec::new();
        }
    }
    poly
}

/// Finds the triangles near a box quickly.
pub(crate) struct Grid {
    cell: f64,
    cells: HashMap<[i64; 3], Vec<usize>>,
}

impl Grid {
    fn key(&self, p: Point) -> [i64; 3] {
        p.map(|v| (v / self.cell).floor() as i64)
    }

    pub fn new(boxes: &[(Point, Point)], reach: f64) -> Self {
        let mean = boxes.iter().map(|(a, b)| norm(sub(*b, *a))).sum::<f64>();
        let mut out = Self {
            cell: (mean / boxes.len().max(1) as f64).max(reach).max(1e-9),
            cells: HashMap::new(),
        };
        for (i, b) in boxes.iter().enumerate() {
            let list: Vec<[i64; 3]> = out.over(*b).collect();
            for k in list {
                out.cells.entry(k).or_default().push(i);
            }
        }
        out
    }

    fn over(&self, (lo, hi): (Point, Point)) -> impl Iterator<Item = [i64; 3]> + use<> {
        let (a, b) = (self.key(lo), self.key(hi));
        (a[0]..=b[0]).flat_map(move |i| {
            (a[1]..=b[1]).flat_map(move |j| (a[2]..=b[2]).map(move |k| [i, j, k]))
        })
    }

    /// The boxes that may touch `b`, in order.
    pub fn near(&self, b: (Point, Point)) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .over(b)
            .filter_map(|k| self.cells.get(&k))
            .flatten()
            .copied()
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

fn box_of(tm: &TieMesh, t: &Tri, grow: f64) -> (Point, Point) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &n in &t.nodes {
        for k in 0..3 {
            lo[k] = lo[k].min(tm.mesh.nodes[n][k] - grow);
            hi[k] = hi[k].max(tm.mesh.nodes[n][k] + grow);
        }
    }
    (lo, hi)
}

impl Tie {
    /// Ties side `a` to side `b`. `matched`: the pairs of triangles that lie on each other
    /// corner by corner, both running round the outward normal of side `a` (then the sides' own lists are not used to find them); else the
    /// sides are searched for places not farther apart than `limit` (mm).
    pub fn new(
        tm: &TieMesh,
        a: &Side,
        b: &Side,
        matched: bool,
        sliding: bool,
        limit: f64,
    ) -> Result<Self, SolveError> {
        let [mut ta, mut tb] = read(tm, [a, b])?;
        let size =
            |t: &[Tri]| t.iter().map(|t| norm(t.normal)).sum::<f64>() / t.len().max(1) as f64;
        let stiff = |d: &Mat6| (0..3).map(|i| d[i][i]).sum::<f64>();
        let ratio = stiff(a.d) / stiff(b.d);
        let swapped = if (1.0 / 1.5..=1.5).contains(&ratio) {
            size(&tb) < (1.0 - 1e-9) * size(&ta)
        } else {
            ratio > 1.0
        };
        if matched && swapped {
            // Pairs of triangles run round the normal of side a; now b is the stress side.
            let turned = |s: &Side<'_>| -> Vec<([usize; 3], Option<Surface>)> {
                let turn = |t: &[usize; 3]| [t[0], t[2], t[1]];
                s.triangles.iter().map(|(t, f)| (turn(t), *f)).collect()
            };
            let (a, b) = (
                Side {
                    triangles: turned(a),
                    d: a.d,
                },
                Side {
                    triangles: turned(b),
                    d: b.d,
                },
            );
            [ta, tb] = read(tm, [&a, &b])?;
        }
        let (s, m, d) = if swapped {
            (&tb, &ta, b.d)
        } else {
            (&ta, &tb, a.d)
        };
        let mut out = Self {
            swapped,
            points: Vec::new(),
            d: *d,
            inexact_normal: false,
            lost: 0.0,
            joined: Default::default(),
        };
        let whole = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        if matched {
            for (s, m) in s.iter().zip(m) {
                out.integrate(tm, s, m, &whole, sliding, None, true)?;
            }
        } else {
            let facet = FACET[usize::from(tm.nn == 10)];
            let largest = |t: &[Tri]| t.iter().map(|t| norm(t.normal)).fold(0.0, f64::max).sqrt();
            let reach = limit + facet * (largest(s) + largest(m));
            let boxes: Vec<(Point, Point)> = m.iter().map(|t| box_of(tm, t, reach)).collect();
            let grid = Grid::new(&boxes, reach);
            for t in s {
                let own = box_of(tm, t, 0.0);
                let p = t.corners.map(|n| tm.mesh.nodes[n]);
                let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
                let nn = dot(t.normal, t.normal);
                for i in grid.near(own) {
                    let (lo, hi) = boxes[i];
                    let apart = (0..3).any(|k| lo[k] > own.1[k] || hi[k] < own.0[k]);
                    let other = &m[i];
                    let c = dot(t.normal, other.normal) / (nn.sqrt() * norm(other.normal));
                    if apart || c.is_nan() || c > FACING {
                        continue;
                    }
                    // The other triangle in (s, t) of this one, along its normal.
                    let mut q = other.corners.map(|n| {
                        let r = sub(tm.mesh.nodes[n], p[0]);
                        [
                            dot(cross(r, e2), t.normal) / nn,
                            dot(cross(e1, r), t.normal) / nn,
                        ]
                    });
                    q.reverse(); // it faces the other way
                    let poly = clip(q);
                    if !poly.is_empty() {
                        out.integrate(tm, t, other, &poly, sliding, Some((limit, facet)), false)?;
                    }
                }
            }
        }
        out.set_gamma(tm, s);
        Ok(out)
    }

    /// Adds the points of the polygon `poly` (in (s, t) of `s`).
    #[allow(clippy::too_many_arguments)]
    fn integrate(
        &mut self,
        tm: &TieMesh,
        s: &Tri,
        m: &Tri,
        poly: &[[f64; 2]],
        sliding: bool,
        within: Option<(f64, f64)>,
        matched: bool,
    ) -> Result<(), SolveError> {
        let nodes = &tm.mesh.nodes;
        let xm = tm.coords(m.element);
        let before = self.points.len();
        for k in 1..poly.len() - 1 {
            let c = [poly[0], poly[k], poly[k + 1]];
            // Twice the area of this piece of the reference triangle.
            let part = (c[1][0] - c[0][0]) * (c[2][1] - c[0][1])
                - (c[1][1] - c[0][1]) * (c[2][0] - c[0][0]);
            if part.is_nan() || part <= 1e-14 {
                continue;
            }
            for (l, w) in tri_rule() {
                let st: [f64; 2] =
                    std::array::from_fn(|i| l[0] * c[0][i] + l[1] * c[1][i] + l[2] * c[2][i]);
                let bary = [1.0 - st[0] - st[1], st[0], st[1]];
                let (n, dn) = tri_shape(s.nodes.len(), &bary);
                let (mut x, mut xs, mut xt) = ([0.0; 3], [0.0; 3], [0.0; 3]);
                for (i, &node) in s.nodes.iter().enumerate() {
                    x = add_scaled(x, n[i], nodes[node]);
                    xs = add_scaled(xs, dn[i][0], nodes[node]);
                    xt = add_scaled(xt, dn[i][1], nodes[node]);
                }
                let across = cross(xs, xt);
                let Some(facet) = unit(across) else {
                    return Err(SolveError::Numerical(
                        "a triangle of a joint has no area.".into(),
                    ));
                };
                let mut ls = [0.0; 4];
                let mut lm = [0.0; 4];
                for i in 0..3 {
                    ls[s.local[i]] = bary[i];
                    lm[m.local[i]] = bary[i];
                }
                let mut arm = [0.0; 3];
                if let Some((limit, room)) = within {
                    match across_gap(tm, s, m, x, limit, room) {
                        Some(r) => arm = r,
                        None => continue,
                    }
                }
                if !matched {
                    match locate(tm.nn, &xm, sub(x, arm)) {
                        Some(l) => lm = l,
                        None => {
                            self.lost += w * part * norm(across);
                            continue;
                        }
                    }
                }
                let along = if sliding {
                    let exact = [&s.surface, &m.surface]
                        .into_iter()
                        .flatten()
                        // A round face says more than a flat one that touches it.
                        .max_by_key(|f| !matches!(f, Surface::Plane { .. }))
                        .and_then(|f| f.normal(x));
                    self.inexact_normal |= exact.is_none();
                    let v = exact.unwrap_or(facet);
                    Some(if dot(v, facet) < 0.0 {
                        v.map(|c| -c)
                    } else {
                        v
                    })
                } else {
                    None
                };
                self.points.push(TiePoint {
                    s: (s.element, ls),
                    m: (m.element, lm),
                    x,
                    arm,
                    area: w * part * norm(across),
                    facet,
                    along,
                    gamma: [[0.0; 3]; 3],
                });
            }
        }
        if self.points.len() > before {
            for (list, t) in self.joined.iter_mut().zip([s, m]) {
                list.insert(sorted(t.corners));
            }
        }
        Ok(())
    }

    /// Whether any place of a triangle of side `side` of the joint (0 or 1) is joined.
    pub fn joins(&self, side: usize, triangle: [usize; 3]) -> bool {
        self.joined[side ^ usize::from(self.swapped)].contains(&sorted(triangle))
    }

    /// Γ = α C (A/V) Q at every point.
    fn set_gamma(&mut self, tm: &TieMesh, s: &[Tri]) {
        let c = if tm.nn == 10 { 8.0 / 3.0 } else { 1.0 };
        let mut area: HashMap<usize, f64> = HashMap::new();
        for t in s {
            *area.entry(t.element).or_default() += 0.5 * norm(t.normal);
        }
        for p in &mut self.points {
            let e = p.s.0;
            let v = simplesim_core::run::tet_volume(&tm.mesh.nodes, &tm.mesh.tets[e]);
            let factor = SAFETY * c * area.get(&e).copied().unwrap_or(0.0) / v;
            p.gamma = stiffness_across(&self.d, p.facet).map(|r| r.map(|x| factor * x));
        }
    }

    /// The joined area (mm²).
    pub fn area(&self) -> f64 {
        self.points.iter().map(|p| p.area).sum()
    }

    /// The middle of the joined area.
    pub fn centre(&self) -> Point {
        let a = self.area().max(f64::MIN_POSITIVE);
        std::array::from_fn(|k| self.points.iter().map(|p| p.area * p.x[k]).sum::<f64>() / a)
    }

    /// The elements of both sides at the joint, each once, sorted.
    pub fn elements(&self) -> Vec<usize> {
        let mut out: Vec<usize> = (self.points.iter()).flat_map(|p| [p.s.0, p.m.0]).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// At a point, for every unit movement of the stress element's nodes and then of the
    /// other's: σ n on the stress side, and the opening ⟦u⟧.
    fn at(&self, tm: &TieMesh, p: &TiePoint) -> Result<PointColumns, SolveError> {
        let gradients = |(e, l): &(usize, [f64; 4])| {
            element::gradients(tm.nn, &tm.coords(*e), l)
                .map(|(_, g)| g)
                .ok_or_else(|| SolveError::Numerical("an element at a joint is inverted.".into()))
        };
        let b = element::b_matrix(tm.nn, &gradients(&p.s)?);
        let nm = normal_matrix(p.facet);
        // Nᵀ D
        let nd: [[f64; 6]; 3] = std::array::from_fn(|i| {
            std::array::from_fn(|c| (0..6).map(|a| nm[a][i] * self.d[a][c]).sum())
        });
        let ns = 3 * tm.nn;
        let mut out = PointColumns {
            pull: [[0.0; 3]; 2 * MAX_ND],
            open: [[0.0; 3]; 2 * MAX_ND],
        };
        let own = element::shape_values(tm.nn, &p.s.1);
        let other = element::shape_values(tm.nn, &p.m.1);
        for c in 0..ns {
            for i in 0..3 {
                out.pull[c][i] = (0..6).map(|a| nd[i][a] * b[a][c]).sum();
            }
            out.open[c][c % 3] = own[c / 3];
            out.open[ns + c][c % 3] = -other[c / 3];
        }
        if p.arm != [0.0; 3] {
            // (ω × r)_i = ½ Σ_j (∂_j u_i − ∂_i u_j) r_j
            let g = gradients(&p.m)?;
            for c in 0..ns {
                let (g, k) = (g[c / 3], c % 3);
                out.open[ns + c][k] -= 0.5 * dot(p.arm, g);
                for i in 0..3 {
                    out.open[ns + c][i] += 0.5 * p.arm[k] * g[i];
                }
            }
        }
        Ok(out)
    }

    /// The stretches of `points` that lie on one pair of elements.
    fn runs(&self) -> impl Iterator<Item = &[TiePoint]> {
        self.points
            .chunk_by(|p, q| (p.s.0, p.m.0) == (q.s.0, q.m.0))
    }

    /// The nodes of every matrix that [`Tie::matrices`] gives.
    pub fn groups(&self, tm: &TieMesh) -> Vec<Vec<usize>> {
        self.runs()
            .map(|r| [tm.nodes_of(r[0].s.0), tm.nodes_of(r[0].m.0)].concat())
            .collect()
    }

    /// Hands `each` the matrices to add to K (see the module notes), one per pair of
    /// elements: the nodes (of the stress element, then of the other) and the matrix, by
    /// rows. One at a time, because together they can need more memory than K.
    pub fn matrices(&self, tm: &TieMesh, each: TakeMatrix) -> Result<(), SolveError> {
        let ns = 3 * tm.nn;
        let nd = 2 * ns;
        let mut k = vec![0.0; nd * nd];
        for run in self.runs() {
            k.fill(0.0);
            for p in run {
                self.add_point(tm, p, &mut k)?;
            }
            let nodes = [tm.nodes_of(run[0].s.0), tm.nodes_of(run[0].m.0)].concat();
            each(&nodes, &k)?;
        }
        Ok(())
    }

    fn add_point(&self, tm: &TieMesh, p: &TiePoint, k: &mut [f64]) -> Result<(), SolveError> {
        let nd = 6 * tm.nn;
        let at = self.at(tm, p)?;
        match p.along {
            Some(n) => {
                let g = p.area * dot(n, times(&p.gamma, n));
                let open = at.open.map(|v| dot(n, v));
                let pull = at.pull.map(|v| p.area * dot(n, v));
                for r in 0..nd {
                    for c in 0..nd {
                        k[r * nd + c] +=
                            g * open[r] * open[c] - pull[r] * open[c] - open[r] * pull[c];
                    }
                }
            }
            None => {
                let held = at.open.map(|v| times(&p.gamma, v));
                for r in 0..nd {
                    for c in 0..nd {
                        k[r * nd + c] += p.area
                            * (dot(at.open[r], held[c])
                                - dot(at.pull[r], at.open[c])
                                - dot(at.open[r], at.pull[c]));
                    }
                }
            }
        }
        Ok(())
    }

    /// The force per area on the stress side at every point (MPa), from the displacements.
    pub fn tractions(&self, tm: &TieMesh, u: &[f64]) -> Result<Vec<Point>, SolveError> {
        self.points
            .iter()
            .map(|p| {
                let at = self.at(tm, p)?;
                let nodes = tm.nodes_of(p.s.0).iter().chain(tm.nodes_of(p.m.0));
                let (mut stress, mut open) = ([0.0; 3], [0.0; 3]);
                for (i, &n) in nodes.enumerate() {
                    for c in 0..3 {
                        stress = add_scaled(stress, u[3 * n + c], at.pull[3 * i + c]);
                        open = add_scaled(open, u[3 * n + c], at.open[3 * i + c]);
                    }
                }
                Ok(match p.along {
                    Some(n) => {
                        let open = n.map(|v| v * dot(n, open));
                        let v = dot(n, stress) - dot(n, times(&p.gamma, open));
                        n.map(|x| x * v)
                    }
                    None => sub(stress, times(&p.gamma, open)),
                })
            })
            .collect()
    }
}

/// See [`Tie::at`].
struct PointColumns {
    pull: [Point; 2 * MAX_ND],
    open: [Point; 2 * MAX_ND],
}

/// The step from the face of `m` to that of `s` at `x`, a point of the mesh of `s`; `None`
/// when it is longer than the limit. Zero where the exact faces are not known.
fn across_gap(tm: &TieMesh, s: &Tri, m: &Tri, x: Point, limit: f64, room: f64) -> Option<Point> {
    if let (Some(a), Some(b)) = (&s.surface, &m.surface) {
        let from = a.nearest(x)?;
        let step = sub(from, b.nearest(from)?);
        return (norm(step) <= limit * (1.0 + 1e-9) + 1e-6).then_some(step);
    }
    // Distance between the triangles along the normal of `s`.
    let p = tm.mesh.nodes[m.corners[0]];
    let along = dot(m.normal, s.normal) / norm(s.normal);
    let off = dot(sub(p, x), m.normal) / along;
    let room = room * (norm(s.normal).sqrt() + norm(m.normal).sqrt());
    (off.abs() <= limit + room).then_some([0.0; 3])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The bound of the module notes for a Tet10, whose stress is linear (p = 1): with
    /// ∫ L_i L_j = A/12 (1 + δ_ij) on the face and V/20 (1 + δ_ij) inside, no linear
    /// function goes above C = 8/3, and L₁ + L₂ + L₃ − 1.5 L₄ (face opposite 4) reaches it.
    #[test]
    fn a_linear_function_on_a_face_is_bounded_by_its_inside() {
        let ratio = |f: [f64; 4]| {
            let sum = |n: usize, whole: f64| {
                let mut s = 0.0;
                for i in 0..n {
                    for j in 0..n {
                        s += f[i] * f[j] * if i == j { 2.0 } else { 1.0 } / whole;
                    }
                }
                s
            };
            sum(3, 12.0) / sum(4, 20.0)
        };
        let c = 8.0 / 3.0;
        assert!((ratio([1.0, 1.0, 1.0, -1.5]) - c).abs() < 1e-14);
        let steps = || (-6..=6).map(|i| f64::from(i) * 0.5);
        for a in steps() {
            for b in steps() {
                for d in steps() {
                    assert!(ratio([1.0, a, b, d]) <= c + 1e-12);
                }
            }
        }
    }

    #[test]
    fn a_point_is_found_in_a_curved_element_and_outside_it() {
        let mut x = [[0.0; 3]; MAX_NN];
        x[1] = [2.0, 0.0, 0.0];
        x[2] = [0.0, 3.0, 0.0];
        x[3] = [0.0, 0.0, 1.0];
        for (k, [a, b]) in simplesim_core::run::TET_EDGES.iter().enumerate() {
            x[4 + k] = std::array::from_fn(|c| 0.5 * (x[*a][c] + x[*b][c]));
        }
        x[5][0] += 0.05;
        x[8][2] -= 0.03;
        for l in [[0.1, 0.2, 0.3, 0.4], [0.5, 0.52, -0.02, 0.0]] {
            let n = element::shape_values(10, &l);
            let at: Point = std::array::from_fn(|c| (0..10).map(|i| n[i] * x[i][c]).sum());
            let got = locate(10, &x, at).unwrap();
            for i in 0..4 {
                assert!((got[i] - l[i]).abs() < 1e-11, "{got:?}");
            }
        }
    }

    #[test]
    fn a_triangle_is_cut_by_another() {
        // The corner square [0.25, 1]² leaves of the reference triangle the piece with
        // s, t ≥ 0.25 and s + t ≤ 1: a triangle of area 0.5 × 0.5 / 2.
        let p = clip([[0.25, 0.25], [2.0, 0.25], [0.25, 2.0]]);
        let area: f64 = (0..p.len())
            .map(|i| {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                0.5 * (a[0] * b[1] - a[1] * b[0])
            })
            .sum();
        assert!((area - 0.125).abs() < 1e-14);
        assert!(clip([[1.1, 0.0], [2.0, 0.0], [1.1, 1.0]]).is_empty());
    }
}
