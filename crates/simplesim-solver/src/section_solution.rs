//! The exact two-dimensional problems of Saint-Venant's torsion and shear on a section made of
//! rectangles, solved with finite elements of high order.
//!
//! # The problems
//! The section lies in the y-z plane with (0, 0) at the centre of its area. The stress across
//! it is τ = (τ_xy, τ_xz); no load on the sides of the beam means τ·n = 0 on the outline.
//! Derived here from the equations of elasticity, not taken from a book (the same problems are
//! in W. D. Pilkey, *Analysis and Design of Elastic Beams*, Wiley 2002, chapters 5 and 6 —
//! to be checked):
//!
//! * **Torque.** A turn θ' x about the beam with the warping u_x = θ' ω gives
//!   τ = G θ' t with t = ∇ω + (−z, y). Balance: div t = 0. The torsion constant is
//!   J = ∫ |t|² dA, and τ = T t / J.
//! * **Shear.** The bending stress grows along the beam by s = k_y y + k_z z per mm, with
//!   k_y, k_z such that ∫ s y dA = V_y and ∫ s z dA = V_z. Balance: div τ = −s. With
//!   the bending strains −ν σ/E across the beam, the strains fit together (Beltrami–Michell:
//!   ∇²τ_xy = −k_y/(1+ν), ∇²τ_xz = −k_z/(1+ν)) if ∂τ_xz/∂y − ∂τ_xy/∂z = ν̄ (k_z y − k_y z),
//!   ν̄ = ν/(1+ν), apart from a constant, which is a twist. So
//!   τ = ∇ψ + ν̄ (k_y z²/2, k_z y²/2), where the second part has that curl and no divergence.
//!
//! Each unknown function solves ∫ ∇f·∇v dA = r(v) for all v, which has τ·n = 0 built in:
//!
//! ```text
//!   ω:         r = ∫ z ∂v/∂y − y ∂v/∂z dA
//!   ψ for k_y: r = ∫ y v dA        and its part for ν̄:  r = −∫ (z²/2) ∂v/∂y dA
//!   ψ for k_z: r = ∫ z v dA        and its part for ν̄:  r = −∫ (y²/2) ∂v/∂z dA
//! ```
//!
//! # The elements
//! The lines through all corners cut the section into rectangles, and more lines cut these
//! into elements, with polynomials of degree [`DEGREE`] in each direction. At an inside corner
//! the exact t and τ grow without end, like r^(−1/3) with the distance r (a corner of 270°);
//! elements that shrink towards the corner by [`SHRINK`] each keep the high order (hp
//! refinement). Away from corners and ends the elements grow, because there the solution is
//! smooth. The tests show how the values settle with more layers and a higher degree.

use faer::prelude::Solve;
use faer::sparse::{SparseColMat, Triplet};
use faer::{Mat, Side};

/// Degree of the polynomials.
const DEGREE: usize = 5;
/// Number of ever smaller elements at the lines through inside corners.
const LAYERS: usize = 3;
/// Number of times the equations are solved, each time for what the last one missed.
const ROUNDS: usize = 3;
/// Size of an element against the next one away from the corner.
const SHRINK: f64 = 0.15;
/// The same beyond one wall thickness.
const GROW: f64 = 3.0;

/// A section made of rectangles: every `filled` cell between neighbouring lines.
#[derive(Debug, Clone)]
pub(crate) struct Cells {
    /// The lines across y and across z, in order.
    pub lines: [Vec<f64>; 2],
    /// Per cell, by y and then z.
    filled: Vec<bool>,
}

/// An inside corner (270° of material).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InsideCorner {
    /// (y, z).
    pub at: [f64; 2],
    /// The way to the empty quarter: ±1 along y and along z.
    pub empty: [f64; 2],
    /// The shortest of the four cell sides that meet here.
    pub shortest: f64,
    /// The shorter of the two sides on the empty quarter: a step, a leg or a gap.
    pub step: f64,
    /// The shorter of the two others: usually the thinner wall.
    pub wall: f64,
}

impl Cells {
    /// From closed loops of (y, z) points whose sides are all along y or z; a loop within
    /// another is a hole.
    pub fn new(loops: &[&[[f64; 2]]]) -> Self {
        let lines = [0, 1].map(|k| {
            let mut all: Vec<f64> = loops.iter().flat_map(|l| l.iter().map(|p| p[k])).collect();
            all.sort_by(f64::total_cmp);
            all.dedup();
            all
        });
        let middle = |l: &[f64], i: usize| (l[i] + l[i + 1]) / 2.0;
        let mut filled = Vec::new();
        for i in 0..lines[0].len() - 1 {
            for j in 0..lines[1].len() - 1 {
                let (y, z) = (middle(&lines[0], i), middle(&lines[1], j));
                // Sides crossed on the way from the middle of the cell towards +z.
                let crossed = loops.iter().flat_map(|l| {
                    (0..l.len()).filter(|a| {
                        let (p, q) = (l[*a], l[(*a + 1) % l.len()]);
                        (p[0] > y) != (q[0] > y) && p[1] > z
                    })
                });
                filled.push(crossed.count() % 2 == 1);
            }
        }
        Self { lines, filled }
    }

    /// Whether the cell (by its place along y and z, which may be outside) is material.
    pub fn is_filled(&self, i: isize, j: isize) -> bool {
        let n = self.lines.each_ref().map(|l| l.len() as isize - 1);
        (0..n[0]).contains(&i) && (0..n[1]).contains(&j) && self.filled[(i * n[1] + j) as usize]
    }

    /// All inside corners.
    pub fn inside_corners(&self) -> Vec<InsideCorner> {
        let mut out = Vec::new();
        for i in 1..self.lines[0].len() - 1 {
            for j in 1..self.lines[1].len() - 1 {
                let quarters = [(0, 0), (0, 1), (1, 0), (1, 1)];
                let empty: Vec<_> = (quarters.into_iter())
                    .filter(|(a, b)| !self.is_filled((i + a) as isize - 1, (j + b) as isize - 1))
                    .collect();
                if let [(a, b)] = empty[..] {
                    let side = |k: usize, i: usize| self.lines[k][i] - self.lines[k][i - 1];
                    let step = side(0, i + a).min(side(1, j + b));
                    let wall = side(0, i + 1 - a).min(side(1, j + 1 - b));
                    out.push(InsideCorner {
                        at: [self.lines[0][i], self.lines[1][j]],
                        empty: [2.0 * a as f64 - 1.0, 2.0 * b as f64 - 1.0],
                        shortest: step.min(wall),
                        step,
                        wall,
                    });
                }
            }
        }
        out
    }

    /// The shortest side of all cells.
    pub fn shortest(&self) -> f64 {
        (self.lines.iter())
            .flat_map(|l| l.windows(2).map(|w| w[1] - w[0]))
            .fold(f64::INFINITY, f64::min)
    }
}

/// Points and weights of Gauss's rule with `n` points on (−1, 1): the zeros of the Legendre
/// polynomial P_n, by Newton's method, with w = 2/((1 − x²) P_n'²).
fn gauss(n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| {
            let mut x = -(std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            for _ in 0..20 {
                let (p, d) = legendre(n, x);
                x -= p / d;
            }
            let d = legendre(n, x).1;
            (x, 2.0 / ((1.0 - x * x) * d * d))
        })
        .collect()
}

/// P_n and its derivative, by (k+1) P_{k+1} = (2k+1) x P_k − k P_{k−1}; |x| < 1.
fn legendre(n: usize, x: f64) -> (f64, f64) {
    let (mut before, mut p) = (1.0, x);
    for k in 1..n {
        let k = k as f64;
        (before, p) = (p, ((2.0 * k + 1.0) * x * p - k * before) / (k + 1.0));
    }
    (p, n as f64 * (before - x * p) / (1.0 - x * x))
}

/// The nodes of an element on [−1, 1]: both ends and the zeros of P_p' (Gauss–Lobatto).
fn nodes(degree: usize) -> Vec<f64> {
    let p = degree as f64;
    let mut out = vec![-1.0];
    for i in 1..degree {
        let mut x = -(std::f64::consts::PI * i as f64 / p).cos();
        for _ in 0..20 {
            // Legendre's equation gives P'' from P and P'.
            let (v, d) = legendre(degree, x);
            x -= d / ((2.0 * x * d - p * (p + 1.0) * v) / (1.0 - x * x));
        }
        out.push(x);
    }
    out.push(1.0);
    out
}

/// The shape functions (1 at one node, 0 at the others) and their slopes at `x`.
fn shapes(nodes: &[f64], x: f64) -> Vec<(f64, f64)> {
    let n = nodes.len();
    (0..n)
        .map(|i| {
            let factor = |j: usize| (x - nodes[j]) / (nodes[i] - nodes[j]);
            let others = || (0..n).filter(move |j| *j != i);
            let slope = others().map(|k| {
                let rest = others().filter(|j| *j != k).map(factor);
                rest.product::<f64>() / (nodes[i] - nodes[k])
            });
            (others().map(factor).product(), slope.sum())
        })
        .collect()
}

/// The five functions of the module notes, in this order.
const FUNCTIONS: usize = 5;

/// The solution on a section.
#[derive(Debug)]
pub(crate) struct Solution {
    /// The lines between the elements across y and z.
    cuts: [Vec<f64>; 2],
    /// Per element, by y and then z.
    filled: Vec<bool>,
    nodes: Vec<f64>,
    /// Number of the unknown per node of the grid, by y and then z.
    number: Vec<usize>,
    /// Each function at the unknowns.
    values: Mat<f64>,
}

/// The functions' values and slopes along y and z at one point.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Local {
    /// (y, z).
    at: [f64; 2],
    /// The warping ω; its mean over the section is not zero.
    pub warping: f64,
    slopes: [[f64; 2]; FUNCTIONS],
}

impl Local {
    /// t of the module notes.
    pub fn torsion(&self) -> [f64; 2] {
        let [y, z] = self.at;
        [self.slopes[0][0] - z, self.slopes[0][1] + y]
    }

    /// τ for k_y = 1 and for k_z = 1, with ν̄.
    pub fn shear(&self, nu_bar: f64) -> [[f64; 2]; 2] {
        let ([y, z], s) = (self.at, &self.slopes);
        [
            [
                s[1][0] + nu_bar * (s[2][0] + z * z / 2.0),
                s[1][1] + nu_bar * s[2][1],
            ],
            [
                s[3][0] + nu_bar * s[4][0],
                s[3][1] + nu_bar * (s[4][1] + y * y / 2.0),
            ],
        ]
    }
}

impl Solution {
    /// Solves the five problems. `None` if the equations cannot be solved, which only sizes
    /// that are extremely far apart can cause. Sizes should be about 1.
    pub fn new(cells: &Cells) -> Option<Self> {
        // A plain rectangle has few elements, so a higher degree costs nothing.
        let more = if cells.inside_corners().is_empty() {
            2
        } else {
            0
        };
        Self::with(cells, DEGREE + more, LAYERS)
    }

    pub(crate) fn with(cells: &Cells, degree: usize, layers: usize) -> Option<Self> {
        let corners = cells.inside_corners();
        let shortest = cells.shortest();
        // At outside corners the solution is smooth enough, except that a plain rectangle would
        // be a single element.
        let plain = if corners.is_empty() { 2 } else { 0 };
        let mut parents = [Vec::new(), Vec::new()];
        let cuts = [0, 1].map(|k| {
            let lines = &cells.lines[k];
            let mut all = vec![lines[0]];
            for (i, side) in lines.windows(2).enumerate() {
                let half = (side[1] - side[0]) / 2.0;
                let steps = |line: f64| {
                    let sharp = corners.iter().any(|c| c.at[k] == line);
                    let layers = if sharp { layers } else { plain };
                    let small = (1..=layers).rev().map(|n| SHRINK.powi(n as i32));
                    let large = (0..60).map(|n| GROW.powi(n));
                    let steps = small.chain(large).map(|s| s * shortest);
                    // The last one leaves at least a third of it for the element in between.
                    steps.take_while(|s| *s < 0.7 * half).collect::<Vec<_>>()
                };
                all.extend(steps(side[0]).iter().map(|s| side[0] + s));
                if corners.is_empty() {
                    all.push(side[0] + half);
                }
                all.extend(steps(side[1]).iter().rev().map(|s| side[1] - s));
                all.push(side[1]);
                parents[k].resize(all.len() - 1, i as isize);
            }
            all
        });
        let count = parents.each_ref().map(Vec::len);
        let filled: Vec<bool> = (parents[0].iter())
            .flat_map(|i| parents[1].iter().map(|j| cells.is_filled(*i, *j)))
            .collect();

        let n = degree + 1;
        let across = count[1] * degree + 1;
        let mut number = vec![usize::MAX; (count[0] * degree + 1) * across];
        let mut unknowns = 0;
        for (e, _) in filled.iter().enumerate().filter(|(_, f)| **f) {
            let (ey, ez) = (e / count[1], e % count[1]);
            for a in 0..n * n {
                let at = &mut number[(ey * degree + a / n) * across + ez * degree + a % n];
                if *at == usize::MAX {
                    *at = unknowns;
                    unknowns += 1;
                }
            }
        }
        let mut out = Self {
            cuts,
            filled,
            nodes: nodes(degree),
            number,
            values: Mat::zeros(0, 0),
        };

        let rule = gauss(n + 1);
        let table: Vec<_> = rule.iter().map(|(x, _)| shapes(&out.nodes, *x)).collect();
        // ∫ N_a N_b and ∫ N_a' N_b' on [−1, 1]; the rule is exact for them.
        let product = |f: fn(&(f64, f64)) -> f64| -> Vec<f64> {
            (0..n * n)
                .map(|ab| {
                    let terms = rule.iter().zip(&table);
                    terms
                        .map(|((_, w), s)| w * f(&s[ab / n]) * f(&s[ab % n]))
                        .sum()
                })
                .collect()
        };
        let (mass, stiff) = (product(|s| s.0), product(|s| s.1));
        let mut entries = Vec::new();
        for (ey, ez) in out.elements() {
            let [(_, hy), (_, hz)] = out.sides(ey, ez);
            let number = out.numbers(ey, ez);
            let ratio = hy / hz;
            for (a, &row) in number.iter().enumerate() {
                for (b, &column) in number.iter().enumerate() {
                    // The first unknown is held at zero: only slopes count.
                    if column > row || (column == 0 && row != 0) {
                        continue;
                    }
                    let (y, z) = (a / n * n + b / n, a % n * n + b % n);
                    let k = stiff[y] * mass[z] / ratio + mass[y] * stiff[z] * ratio;
                    entries.push(Triplet::new(row, column, k));
                }
            }
        }
        let k = SparseColMat::<usize, f64>::try_new_from_triplets(unknowns, unknowns, &entries);
        let factor = k.ok()?.sp_cholesky(Side::Lower).ok()?;
        out.values = Mat::zeros(unknowns, FUNCTIONS);
        for _ in 0..ROUNDS {
            let mut miss = out.miss();
            (0..FUNCTIONS).for_each(|f| miss[(0, f)] = 0.0);
            out.values += factor.solve(&miss);
        }
        Some(out)
    }

    /// r(v) − ∫ ∇f·∇v dA for every shape function v and each of the five functions f.
    ///
    /// Worked out from the slopes at the points of Gauss's rule, not with the matrix: long
    /// thin elements have terms in it that are 10¹⁰ times as large as others, and their
    /// round-off would hide the small stress of a thin wall. Here the parts of the flux that
    /// cancel do so at each point.
    fn miss(&self) -> Mat<f64> {
        let mut out = Mat::zeros(self.values.nrows(), FUNCTIONS);
        let rule = gauss(self.nodes.len() + 1);
        let table: Vec<_> = rule.iter().map(|(x, _)| shapes(&self.nodes, *x)).collect();
        let n = self.nodes.len();
        for (ey, ez) in self.elements() {
            let sides = self.sides(ey, ez);
            let nodal = self.nodal(ey, ez);
            let mut force = vec![[0.0; FUNCTIONS]; n * n];
            for ((gy, wy), sy) in rule.iter().zip(&table) {
                for ((gz, wz), sz) in rule.iter().zip(&table) {
                    let here = self.local(sides, &nodal, [*gy, *gz], [sy, sz]);
                    let ([y, z], s) = (here.at, here.slopes);
                    // What stands beside ∇v and beside v in r(v) − ∫ ∇f·∇v dA.
                    let flux = [
                        [z - s[0][0], -y - s[0][1]],
                        [-s[1][0], -s[1][1]],
                        [-z * z / 2.0 - s[2][0], -s[2][1]],
                        [-s[3][0], -s[3][1]],
                        [-s[4][0], -y * y / 2.0 - s[4][1]],
                    ];
                    let source = [0.0, y, 0.0, z, 0.0];
                    let (hy, hz) = (sides[0].1, sides[1].1);
                    let w = wy * wz * hy * hz / 4.0;
                    for (a, force) in force.iter_mut().enumerate() {
                        let ((vy, dy), (vz, dz)) = (sy[a / n], sz[a % n]);
                        let v = w * vy * vz;
                        let slope = [w * dy * vz * 2.0 / hy, w * vy * dz * 2.0 / hz];
                        for f in 0..FUNCTIONS {
                            force[f] +=
                                slope[0] * flux[f][0] + slope[1] * flux[f][1] + v * source[f];
                        }
                    }
                }
            }
            for (number, force) in self.numbers(ey, ez).into_iter().zip(force) {
                (0..FUNCTIONS).for_each(|f| out[(number, f)] += force[f]);
            }
        }
        out
    }

    fn elements(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let across = self.cuts[1].len() - 1;
        let filled = self.filled.iter().enumerate().filter(|(_, f)| **f);
        filled.map(move |(e, _)| (e / across, e % across))
    }

    /// Start and length of an element along y and z.
    fn sides(&self, ey: usize, ez: usize) -> [(f64, f64); 2] {
        let side = |c: &[f64], e: usize| (c[e], c[e + 1] - c[e]);
        [side(&self.cuts[0], ey), side(&self.cuts[1], ez)]
    }

    /// The unknowns of an element's nodes.
    fn numbers(&self, ey: usize, ez: usize) -> Vec<usize> {
        let n = self.nodes.len();
        let p = n - 1;
        let across = (self.cuts[1].len() - 1) * p + 1;
        (0..n * n)
            .map(|a| self.number[(ey * p + a / n) * across + ez * p + a % n])
            .collect()
    }

    /// The functions at an element's nodes.
    fn nodal(&self, ey: usize, ez: usize) -> Vec<[f64; FUNCTIONS]> {
        let numbers = self.numbers(ey, ez).into_iter();
        numbers
            .map(|i| std::array::from_fn(|f| self.values[(i, f)]))
            .collect()
    }

    /// At a point of an element, given on [−1, 1]² by the shape functions there.
    fn local(
        &self,
        sides: [(f64, f64); 2],
        nodal: &[[f64; FUNCTIONS]],
        x: [f64; 2],
        s: [&[(f64, f64)]; 2],
    ) -> Local {
        let [(y0, hy), (z0, hz)] = sides;
        let n = self.nodes.len();
        let mut out = Local {
            at: [y0 + hy * (1.0 + x[0]) / 2.0, z0 + hz * (1.0 + x[1]) / 2.0],
            warping: 0.0,
            slopes: [[0.0; 2]; FUNCTIONS],
        };
        for (a, values) in nodal.iter().enumerate() {
            let ((vy, dy), (vz, dz)) = (s[0][a / n], s[1][a % n]);
            out.warping += vy * vz * values[0];
            for ((slope, v), first) in out.slopes.iter_mut().zip(values).zip(nodal[0]) {
                // The slopes of a constant add up to zero; without it less is lost.
                let v = v - first;
                slope[0] += dy * vz * 2.0 / hy * v;
                slope[1] += vy * dz * 2.0 / hz * v;
            }
        }
        out
    }

    /// Calls `f` with (y, z), a weight and the solution there, at points that add up to an
    /// integral over the section.
    pub fn integrate(&self, mut f: impl FnMut([f64; 2], f64, &Local)) {
        let rule = gauss(self.nodes.len() + 1);
        let table: Vec<_> = rule.iter().map(|(x, _)| shapes(&self.nodes, *x)).collect();
        for (ey, ez) in self.elements() {
            let sides = self.sides(ey, ez);
            let nodal = self.nodal(ey, ez);
            for ((gy, wy), sy) in rule.iter().zip(&table) {
                for ((gz, wz), sz) in rule.iter().zip(&table) {
                    let local = self.local(sides, &nodal, [*gy, *gz], [sy, sz]);
                    f(local.at, wy * wz * sides[0].1 * sides[1].1 / 4.0, &local);
                }
            }
        }
    }

    /// The solution at a point; `None` outside the section.
    pub fn at(&self, point: [f64; 2]) -> Option<Local> {
        // Every element that touches the point along one axis: one, or two at a cut.
        let touching = |k: usize| {
            let c = &self.cuts[k];
            let slack = 1e-12 * (c[c.len() - 1] - c[0]);
            (0..c.len() - 1)
                .filter(move |e| c[*e] - slack <= point[k] && point[k] <= c[e + 1] + slack)
        };
        let across = self.cuts[1].len() - 1;
        let (ey, ez) = touching(0)
            .flat_map(|ey| touching(1).map(move |ez| (ey, ez)))
            .find(|(ey, ez)| self.filled[ey * across + ez])?;
        let sides = self.sides(ey, ez);
        let x = [0, 1].map(|k| {
            let (start, size) = sides[k];
            (2.0 * (point[k] - start) / size - 1.0).clamp(-1.0, 1.0)
        });
        let s = x.map(|x| shapes(&self.nodes, x));
        Some(self.local(sides, &self.nodal(ey, ez), x, [&s[0], &s[1]]))
    }
}
