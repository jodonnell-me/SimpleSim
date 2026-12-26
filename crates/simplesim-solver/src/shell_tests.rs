//! Tests of the shell elements: a small assembler and meshes made by formulas, no mesher.
//!
//! Where the expected values come from is said at each test: closed forms derived there,
//! series, or the solutions of [`crate::shell_reference`]. Published values are only used
//! where marked, and those are from memory, **to be checked**, unless they are recorded in
//! the repository. `cargo test -p simplesim-solver shell -- --nocapture` shows the errors.

#![allow(clippy::unwrap_used)]

use crate::checks::jacobi_eigen;
use crate::coupling::cross;
use crate::element2d::{TRI_EDGES, shape_2d, tri_rule_degree4};
use crate::shell::{Elasticity, NodeResult, Place, Shell, ShellError, Side, Tuning, directions};
use crate::shell_reference::{Sheet, gauss, pinched_cylinder, pinched_half_ball, roof};
use crate::surface::{add_scaled, dot, norm, sub, unit};
use faer::Side as Triangle;
use faer::prelude::Solve;
use faer::sparse::{SparseColMat, Triplet};
use simplesim_core::run::Point;
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI};

const UP: Point = [0.0, 0.0, 1.0];

/// Numbers that look random but are the same in every run (a linear congruence).
struct Noise(u64);

impl Noise {
    /// In −1..1.
    fn next(&mut self) -> f64 {
        self.0 = (self.0.wrapping_mul(6_364_136_223_846_793_005))
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    }
}

/// Triangles on the unit square: nx × ny squares cut in two, the inner corners moved by up to
/// `distortion` of a square, mid-edge nodes (`high`) in the middle of the edges.
fn grid(nx: usize, ny: usize, high: bool, distortion: f64) -> (Vec<[f64; 2]>, Vec<Vec<usize>>) {
    let mut noise = Noise(7);
    let mut p = Vec::new();
    for j in 0..=ny {
        for i in 0..=nx {
            let mut at = [i as f64, j as f64];
            if i > 0 && i < nx && j > 0 && j < ny {
                at = at.map(|c| c + distortion * noise.next());
            }
            p.push([at[0] / nx as f64, at[1] / ny as f64]);
        }
    }
    let mut tris = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let a = j * (nx + 1) + i;
            let (b, c, d) = (a + 1, a + nx + 2, a + nx + 1);
            tris.push(vec![a, b, c]);
            tris.push(vec![a, c, d]);
        }
    }
    if high {
        let mut middles = HashMap::new();
        for t in &mut tris {
            for [a, b] in TRI_EDGES {
                let (a, b) = (t[a], t[b]);
                let id = *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    p.push([(p[a][0] + p[b][0]) / 2.0, (p[a][1] + p[b][1]) / 2.0]);
                    p.len() - 1
                });
                t.push(id);
            }
        }
    }
    (p, tris)
}

/// A mesh with everything the elements need.
#[derive(Clone, Default)]
struct Model {
    nodes: Vec<Point>,
    tris: Vec<Vec<usize>>,
    dirs: Vec<Vec<Point>>,
    thick: Vec<f64>,
    /// Which patch an element came with.
    patch: Vec<usize>,
    place: Option<Place>,
    tuning: Option<Tuning>,
    /// Whether `add` puts the nodes on edges at the same distance from both corners, as Gmsh
    /// does, and not just halfway on the unit square.
    halfway: bool,
}

/// A solved model.
struct Solved {
    u: Vec<f64>,
    /// K u − loads: what the supports put on the nodes.
    reactions: Vec<f64>,
}

impl Solved {
    fn at(&self, node: usize) -> [f64; 6] {
        std::array::from_fn(|c| self.u[6 * node + c])
    }
    fn reaction(&self, node: usize) -> [f64; 6] {
        std::array::from_fn(|c| self.reactions[6 * node + c])
    }
}

type Held = HashMap<usize, f64>;

impl Model {
    /// Adds the unit square mapped by `map` to a point and the normal there. Nodes that are at
    /// the same place as others become one. The corner order follows the normal.
    fn add(
        &mut self,
        (nx, ny): (usize, usize),
        high: bool,
        distortion: f64,
        thickness: f64,
        map: impl Fn([f64; 2]) -> (Point, Point),
    ) {
        let (mut p, tris) = grid(nx, ny, high, distortion);
        if self.halfway && high {
            for t in &tris {
                for (e, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                    let (a, b) = (p[t[a]], p[t[b]]);
                    let on = |s: f64| [0, 1].map(|c| a[c] + s * (b[c] - a[c]));
                    let (mut low, mut top) = (0.0, 1.0);
                    for _ in 0..50 {
                        let s = 0.5 * (low + top);
                        let x = map(on(s)).0;
                        if norm(sub(x, map(a).0)) < norm(sub(x, map(b).0)) {
                            low = s;
                        } else {
                            top = s;
                        }
                    }
                    p[t[3 + e]] = on(low);
                }
            }
        }
        let mapped: Vec<_> = p.iter().map(|&p| map(p)).collect();
        let size = (mapped.iter().map(|m| norm(m.0))).fold(0.0, f64::max);
        // The nodes of one patch are all at different places.
        let old = self.nodes.len();
        let ids: Vec<usize> = mapped
            .iter()
            .map(|(x, _)| {
                let same = |y: &Point| norm(sub(*x, *y)) < 1e-9 * size;
                self.nodes[..old].iter().position(same).unwrap_or_else(|| {
                    self.nodes.push(*x);
                    self.nodes.len() - 1
                })
            })
            .collect();
        let patch = self.patch.last().map_or(0, |p| p + 1);
        for t in tris {
            let x = |i: usize| mapped[t[i]].0;
            let normal = cross(sub(x(1), x(0)), sub(x(2), x(0)));
            let order: &[usize] = match (dot(normal, mapped[t[0]].1) > 0.0, high) {
                (true, true) => &[0, 1, 2, 3, 4, 5],
                (true, false) => &[0, 1, 2],
                (false, true) => &[0, 2, 1, 5, 4, 3],
                (false, false) => &[0, 2, 1],
            };
            self.tris.push(order.iter().map(|&i| ids[t[i]]).collect());
            self.dirs
                .push(order.iter().map(|&i| mapped[t[i]].1).collect());
            self.thick.push(thickness);
            self.patch.push(patch);
        }
    }

    fn one(
        cells: (usize, usize),
        high: bool,
        distortion: f64,
        thickness: f64,
        map: impl Fn([f64; 2]) -> (Point, Point),
    ) -> Self {
        let mut m = Self::default();
        m.add(cells, high, distortion, thickness, map);
        m
    }

    fn elements(&self, material: &Elasticity) -> Vec<Shell> {
        (0..self.tris.len())
            .map(|e| {
                let x: Vec<Point> = self.tris[e].iter().map(|&i| self.nodes[i]).collect();
                let place = self.place.unwrap_or(Place::Middle);
                let t = self.thick[e];
                match &self.tuning {
                    Some(d) => Shell::tuned(&x, &self.dirs[e], t, place, material, d),
                    None => Shell::new(&x, &self.dirs[e], t, place, material),
                }
                .unwrap()
            })
            .collect()
    }

    /// Puts every direction off by up to `size`, the same way for all elements at a node. In
    /// the planes of symmetry they stay in the plane.
    fn tilt(&mut self, size: f64) {
        let mut noise = Noise(5);
        let off: Vec<Point> = (self.nodes.iter())
            .map(|x| {
                x.map(|c| {
                    if c.abs() > 1e-9 {
                        size * noise.next()
                    } else {
                        0.0
                    }
                })
            })
            .collect();
        for (nodes, dirs) in self.tris.iter().zip(&mut self.dirs) {
            for (&i, v) in nodes.iter().zip(dirs) {
                *v = add_scaled(*v, 1.0, off[i]);
            }
        }
    }

    fn no_load(&self) -> Vec<f64> {
        vec![0.0; 6 * self.nodes.len()]
    }

    fn put(&self, f: &mut [f64], e: usize, local: &[f64]) {
        for (i, &node) in self.tris[e].iter().enumerate() {
            for c in 0..6 {
                f[6 * node + c] += local[6 * i + c];
            }
        }
    }

    /// The load of every element, summed at the nodes.
    fn load(&self, shells: &[Shell], one: impl Fn(&Shell) -> Vec<f64>) -> Vec<f64> {
        let mut f = self.no_load();
        for (e, s) in shells.iter().enumerate() {
            self.put(&mut f, e, &one(s));
        }
        f
    }

    /// An edge load on the edges of `patch` whose nodes all pass `on`.
    fn edge_load(
        &self,
        shells: &[Shell],
        patch: usize,
        on: impl Fn(Point) -> bool,
        force: Point,
        moment: Point,
    ) -> Vec<f64> {
        let mut f = self.no_load();
        for (e, s) in shells.iter().enumerate() {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let x = |i: usize| self.nodes[self.tris[e][i]];
                if self.patch[e] == patch && on(x(a)) && on(x(b)) {
                    self.put(&mut f, e, &s.edge_load(k, |_| force, |_| moment).unwrap());
                }
            }
        }
        f
    }

    fn movements(&self, u: &[f64], e: usize) -> Vec<f64> {
        (self.tris[e].iter())
            .flat_map(|&i| u[6 * i..6 * i + 6].iter().copied())
            .collect()
    }

    /// Solves K u = f with the given movements, by sparse Cholesky after scaling the unknowns.
    fn solve(&self, shells: &[Shell], f: &[f64], held: &Held) -> Solved {
        let nd = f.len();
        let mut place = vec![usize::MAX; nd];
        let mut n = 0;
        for (i, p) in place.iter_mut().enumerate() {
            if !held.contains_key(&i) {
                *p = n;
                n += 1;
            }
        }
        let matrices: Vec<Vec<f64>> = shells.iter().map(Shell::stiffness).collect();
        let dofs = |e: usize| -> Vec<usize> {
            let nodes = self.tris[e].iter();
            nodes
                .flat_map(|&i| (0..6).map(move |c| 6 * i + c))
                .collect()
        };
        let mut diagonal = vec![0.0; nd];
        for (e, k) in matrices.iter().enumerate() {
            let d = dofs(e);
            for (i, &at) in d.iter().enumerate() {
                diagonal[at] += k[i * d.len() + i];
            }
        }
        let scale: Vec<f64> = diagonal.iter().map(|d| 1.0 / d.sqrt()).collect();
        let mut rhs = faer::Mat::from_fn(n, 1, |_, _| 0.0);
        for i in 0..nd {
            if place[i] != usize::MAX {
                rhs[(place[i], 0)] = f[i] * scale[i];
            }
        }
        let mut entries = Vec::new();
        for (e, k) in matrices.iter().enumerate() {
            let d = dofs(e);
            for (i, &a) in d.iter().enumerate() {
                if place[a] == usize::MAX {
                    continue;
                }
                for (j, &b) in d.iter().enumerate() {
                    let value = k[i * d.len() + j] * scale[a];
                    if place[b] == usize::MAX {
                        rhs[(place[a], 0)] -= value * held[&b];
                    } else if place[b] <= place[a] {
                        entries.push(Triplet::new(place[a], place[b], value * scale[b]));
                    }
                }
            }
        }
        let a = SparseColMat::<usize, f64>::try_new_from_triplets(n, n, &entries).unwrap();
        let x = a.sp_cholesky(Triangle::Lower).unwrap().solve(&rhs);
        let mut u = vec![0.0; nd];
        for i in 0..nd {
            u[i] = match held.get(&i) {
                Some(v) => *v,
                None => x[(place[i], 0)] * scale[i],
            };
        }
        let mut reactions: Vec<f64> = f.iter().map(|v| -v).collect();
        for (e, s) in shells.iter().enumerate() {
            self.put(&mut reactions, e, &s.end_forces(&self.movements(&u, e)));
        }
        Solved { u, reactions }
    }

    fn near(&self, x: Point) -> usize {
        let far = |i: &usize| norm(sub(self.nodes[*i], x));
        (0..self.nodes.len())
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .unwrap()
    }

    /// Holds the unknowns `which` (0..6) of the nodes that pass `on`.
    fn hold(&self, held: &mut Held, on: impl Fn(Point) -> bool, which: &[usize]) {
        for (i, x) in self.nodes.iter().enumerate() {
            if on(*x) {
                held.extend(which.iter().map(|c| (6 * i + c, 0.0)));
            }
        }
    }

    /// A plane of symmetry through the origin, square to `axis`: no movement through it and no
    /// turns about the other two axes.
    fn mirror(&self, held: &mut Held, axis: usize) {
        let size = self.nodes.iter().map(|x| norm(*x)).fold(0.0, f64::max);
        let turns = [3 + (axis + 1) % 3, 3 + (axis + 2) % 3];
        let on = |x: Point| x[axis].abs() < 1e-9 * size;
        self.hold(held, on, &[axis, turns[0], turns[1]]);
    }

    /// The results at a node, one per element of `patch` there.
    fn results_at(
        &self,
        shells: &[Shell],
        u: &[f64],
        node: usize,
        patch: usize,
    ) -> Vec<NodeResult> {
        let mut out = Vec::new();
        for (e, s) in shells.iter().enumerate() {
            if let Some(i) = self.tris[e].iter().position(|&n| n == node)
                && self.patch[e] == patch
            {
                out.push(s.results(&self.movements(u, e)).unwrap()[i]);
            }
        }
        out
    }

    /// The mean over the elements at a node.
    fn mean_at(
        &self,
        (shells, u): (&[Shell], &[f64]),
        node: usize,
        patch: usize,
        value: impl Fn(&NodeResult) -> f64,
    ) -> f64 {
        let all = self.results_at(shells, u, node, patch);
        all.iter().map(value).sum::<f64>() / all.len() as f64
    }
}

fn iso(e: f64, nu: f64) -> Elasticity {
    Elasticity::isotropic(e, nu).unwrap()
}

fn flat(p: [f64; 2], a: f64, b: f64) -> (Point, Point) {
    ([p[0] * a, p[1] * b, 0.0], UP)
}

/// All six unknowns.
const ALL: [usize; 6] = [0, 1, 2, 3, 4, 5];

/// Prints the errors (in %) for growing meshes. The last one must be below the limit of [`LIMITS`].
fn check(name: &str, errors: &[f64]) {
    let same = |key: &str| LIMITS.iter().find(|(k, _)| *k == key);
    // "±0.25 " and the like: how uneven the mesh is.
    let all: Vec<&str> = name.split(' ').filter(|w| !w.starts_with('±')).collect();
    let limit = same(name).or_else(|| same(&all.join(" ")));
    check_band(name, errors, limit.expect(name).1);
}

/// The same with a given limit (%).
fn check_band(name: &str, errors: &[f64], limit: f64) {
    let text: Vec<String> = errors
        .iter()
        .map(|e| format!("{:9.4}", 100.0 * e))
        .collect();
    println!("{name:58} {} %   (limit {limit})", text.join(" "));
    let last = errors.last().unwrap().abs();
    assert!(100.0 * last <= limit, "{name}: {last}");
}

fn name(high: bool) -> &'static str {
    if high { "6 nodes" } else { "3 nodes" }
}

// ------------------------------------------------------------------------ one element

/// General elements: nodes, directions. Curved, with directions that are not quite the
/// element's normals.
fn samples() -> Vec<(Vec<Point>, Vec<Point>)> {
    let bowl = |x: f64, y: f64| -> (Point, Point) {
        let z = 0.03 * x * x - 0.02 * y * y + 0.025 * x * y;
        let n = unit([-0.06 * x - 0.025 * y, 0.04 * y - 0.025 * x, 1.0]).unwrap();
        ([x, y, z], n)
    };
    let plane = |x: f64, y: f64| ([x, y, 0.3 * x - 0.2 * y], unit([-0.3, 0.2, 1.0]).unwrap());
    let six = [
        (0.0, 0.0),
        (9.0, 1.0),
        (2.0, 7.0),
        (4.6, 0.2),
        (5.7, 4.1),
        (0.8, 3.6),
    ];
    let mut out = Vec::new();
    for n in [3, 6] {
        out.push(six[..n].iter().map(|&(x, y)| plane(x, y)).unzip());
        out.push(six[..n].iter().map(|&(x, y)| bowl(x, y)).unzip());
    }
    out
}

fn sized(k: &[f64]) -> f64 {
    k.iter().fold(0.0, |m: f64, v| m.max(v.abs()))
}

#[test]
fn rigid_body_movements_need_no_force() {
    let mut worst: f64 = 0.0;
    for (x, v) in samples() {
        for place in [Place::Middle, Place::Top, Place::Bottom] {
            for t in [3.0, 0.01] {
                let s = Shell::new(&x, &v, t, place, &iso(210_000.0, 0.3)).unwrap();
                let k = s.stiffness();
                let n = 6 * x.len();
                for (shift, turn) in [
                    ([1.0, 0.0, 0.0], [0.0; 3]),
                    ([0.0, 1.0, 0.0], [0.0; 3]),
                    ([0.0, 0.0, 1.0], [0.0; 3]),
                    ([0.0; 3], [1.0, 0.0, 0.0]),
                    ([0.0; 3], [0.0, 1.0, 0.0]),
                    ([0.0; 3], [0.0, 0.0, 1.0]),
                    ([3.0, -2.0, 1.0], [0.4, 0.5, -0.7]),
                ] {
                    let u: Vec<f64> = (x.iter())
                        .flat_map(|&x| {
                            let w = add_scaled(shift, 1.0, cross(turn, x));
                            [w[0], w[1], w[2], turn[0], turn[1], turn[2]]
                        })
                        .collect();
                    let f = s.end_forces(&u);
                    let scale = sized(&k) * sized(&u);
                    for i in 0..n {
                        let same: f64 = (0..n).map(|j| k[i * n + j] * u[j]).sum();
                        worst = worst.max(f[i].abs() / scale).max(same.abs() / scale);
                    }
                }
            }
        }
    }
    println!("force of rigid-body movements: {worst:.1e} of K u");
    assert!(worst < 1e-13);
}

#[test]
fn stiffness_is_symmetric_with_six_free_movements() {
    fn count<const N: usize>(k: &[f64], lengths: f64) -> (usize, f64, f64) {
        // Turns in units of a length, or the numbers cannot be compared.
        let unit = |i: usize| if i % 6 < 3 { 1.0 } else { lengths };
        let a: [[f64; N]; N] =
            std::array::from_fn(|i| std::array::from_fn(|j| k[i * N + j] / (unit(i) * unit(j))));
        let (mut values, _) = jacobi_eigen(a);
        values.sort_by(f64::total_cmp);
        let top = values[N - 1];
        let zero = values.iter().filter(|v| v.abs() < 1e-11 * top).count();
        (zero, values[5] / top, values[6] / top)
    }
    for (x, v) in samples() {
        for place in [Place::Middle, Place::Top] {
            let s = Shell::new(&x, &v, 2.0, place, &iso(210_000.0, 0.3)).unwrap();
            let k = s.stiffness();
            let n = 6 * x.len();
            for i in 0..n {
                for j in 0..n {
                    assert_eq!(k[i * n + j], k[j * n + i]);
                }
            }
            let (zero, sixth, seventh) = if x.len() == 3 {
                count::<18>(&k, 2.0)
            } else {
                count::<36>(&k, 2.0)
            };
            println!(
                "{} nodes: sixth {sixth:.1e}, seventh {seventh:.1e}",
                x.len()
            );
            assert_eq!(zero, 6);
        }
    }
}

/// The same element with its corners numbered from another one, and seen from below.
#[test]
fn the_numbering_of_the_corners_does_not_matter() {
    for (x, v) in samples() {
        let n = x.len();
        let one = Shell::new(&x, &v, 2.0, Place::Top, &iso(210_000.0, 0.3)).unwrap();
        let k = one.stiffness();
        let mut noise = Noise(3);
        let u: Vec<f64> = (0..6 * n).map(|_| noise.next()).collect();
        let results = one.results(&u).unwrap();
        let orders: [([usize; 6], f64); 5] = [
            ([1, 2, 0, 4, 5, 3], 1.0),
            ([2, 0, 1, 5, 3, 4], 1.0),
            ([0, 2, 1, 5, 4, 3], -1.0),
            ([2, 1, 0, 4, 3, 5], -1.0),
            ([1, 0, 2, 3, 5, 4], -1.0),
        ];
        for (order, sign) in orders {
            let order = &order[..n];
            let xs: Vec<Point> = order.iter().map(|&i| x[i]).collect();
            let vs: Vec<Point> = order.iter().map(|&i| v[i].map(|c| sign * c)).collect();
            // Seen from below, the top is the bottom.
            let place = if sign > 0.0 {
                Place::Top
            } else {
                Place::Bottom
            };
            let two = Shell::new(&xs, &vs, 2.0, place, &iso(210_000.0, 0.3)).unwrap();
            let q = two.stiffness();
            let size = sized(&k);
            for i in 0..6 * n {
                for j in 0..6 * n {
                    let (a, b) = (6 * order[i / 6] + i % 6, 6 * order[j / 6] + j % 6);
                    let error = (q[i * 6 * n + j] - k[a * 6 * n + b]).abs() / size;
                    assert!(error < 1e-12, "{error:e}");
                }
            }
            let us: Vec<f64> = (0..6 * n).map(|i| u[6 * order[i / 6] + i % 6]).collect();
            for (i, r) in two.results(&us).unwrap().iter().enumerate() {
                let want = &results[order[i]];
                let (top, bottom) = if sign > 0.0 {
                    (want.top, want.bottom)
                } else {
                    (want.bottom, want.top)
                };
                let size = sized(&top).max(sized(&bottom)).max(sized(&want.middle));
                for c in 0..6 {
                    assert!((r.top[c] - top[c]).abs() < 1e-10 * size);
                    assert!((r.bottom[c] - bottom[c]).abs() < 1e-10 * size);
                    assert!((r.middle[c] - want.middle[c]).abs() < 1e-10 * size);
                    assert!((r.moment[c] - sign * want.moment[c]).abs() < 1e-10 * size);
                }
                for c in 0..3 {
                    assert!((r.shear[c] - sign * want.shear[c]).abs() < 1e-10 * size);
                }
            }
        }
    }
}

/// R x with R a turn by 0.7 rad about a general axis (Rodrigues).
fn turned(x: Point) -> Point {
    let a = unit([1.0, -2.0, 0.5]).unwrap();
    let (s, c) = 0.7_f64.sin_cos();
    let along = dot(a, x) * (1.0 - c);
    let w = cross(a, x);
    std::array::from_fn(|i| c * x[i] + s * w[i] + along * a[i])
}

#[test]
fn turning_the_model_turns_the_answer() {
    for (x, v) in samples() {
        let n = x.len();
        let e = iso(210_000.0, 0.3);
        let one = Shell::new(&x, &v, 2.0, Place::Bottom, &e).unwrap();
        let far = |p: &Point| add_scaled([50.0, -30.0, 20.0], 1.0, turned(*p));
        let xs: Vec<Point> = x.iter().map(far).collect();
        let vs: Vec<Point> = v.iter().map(|v| turned(*v)).collect();
        let two = Shell::new(&xs, &vs, 2.0, Place::Bottom, &e).unwrap();
        let mut noise = Noise(5);
        let u: Vec<f64> = (0..6 * n).map(|_| noise.next()).collect();
        let turn = |f: &[f64]| -> Vec<f64> {
            f.chunks(3)
                .flat_map(|c| turned([c[0], c[1], c[2]]))
                .collect()
        };
        let close = |a: &[f64], b: &[f64], what: &str| {
            for (p, q) in a.iter().zip(b) {
                assert!((p - q).abs() < 1e-11 * sized(a), "{what}: {p} {q}");
            }
        };
        close(
            &turn(&one.end_forces(&u)),
            &two.end_forces(&turn(&u)),
            "forces",
        );
        let p = |s: &Shell| s.pressure(Side::Top, |_| 2.0);
        close(&turn(&p(&one)), &p(&two), "pressure");
        let (a, b) = (one.results(&u).unwrap(), two.results(&turn(&u)).unwrap());
        for (a, b) in a.iter().zip(&b) {
            close(&turned(a.shear), &b.shear, "shear");
            // The stress on a general cut must turn with it.
            let (p, q) = ([0.3, 0.5, -0.8], [1.0, -0.2, 0.4]);
            let on = |s: &[f64; 6], p: Point, q: Point| {
                s[0] * p[0] * q[0]
                    + s[1] * p[1] * q[1]
                    + s[2] * p[2] * q[2]
                    + s[3] * (p[0] * q[1] + p[1] * q[0])
                    + s[4] * (p[1] * q[2] + p[2] * q[1])
                    + s[5] * (p[2] * q[0] + p[0] * q[2])
            };
            for (s, r) in [(a.top, b.top), (a.middle, b.middle), (a.moment, b.moment)] {
                let error = on(&s, p, q) - on(&r, turned(p), turned(q));
                assert!(error.abs() < 1e-11 * sized(&s));
            }
        }
    }
}

#[test]
fn unusable_input_is_refused() {
    let (x, v) = samples().remove(3);
    let e = iso(1000.0, 0.3);
    let make = |x: &[Point], v: &[Point], t: f64| Shell::new(x, v, t, Place::Middle, &e).err();
    assert_eq!(make(&x, &v, 1.0), None);
    assert_eq!(make(&x[..4], &v[..4], 1.0), Some(ShellError::Nodes));
    assert_eq!(make(&x, &v[..3], 1.0), Some(ShellError::Nodes));
    for t in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(make(&x, &v, t), Some(ShellError::Thickness));
    }
    let mut bad = x.clone();
    bad[2][1] = f64::NAN;
    assert_eq!(make(&bad, &v, 1.0), Some(ShellError::Position));
    let line: Vec<Point> = (0..3).map(|i| [i as f64, 0.0, 0.0]).collect();
    assert_eq!(make(&line, &[UP; 3], 1.0), Some(ShellError::Shape));
    let other: Vec<Point> = v.iter().map(|v| v.map(|c| -c)).collect();
    assert_eq!(make(&x, &other, 1.0), Some(ShellError::Direction));
    // Mid-edge node far past the end of its edge.
    let mut bad = x.clone();
    bad[3] = [20.0, 0.0, 0.0];
    assert!(make(&bad, &v, 1.0).is_some());
    // Thicker than the radius of the bend allows: the inside is turned inside out.
    let tube = |t: f64| {
        let m = Model::one((1, 1), true, 0.0, t, |p| {
            round_z(5.0, 1.2 * p[0], 4.0 * p[1])
        });
        let x: Vec<Point> = m.tris[0].iter().map(|&i| m.nodes[i]).collect();
        Shell::new(&x, &m.dirs[0], t, Place::Middle, &e).err()
    };
    assert_eq!(tube(3.0), None);
    assert_eq!(tube(25.0), Some(ShellError::Shape));
    for (e, nu) in [
        (0.0, 0.3),
        (-1.0, 0.3),
        (1.0, 0.51),
        (1.0, -1.0),
        (f64::NAN, 0.0),
    ] {
        assert_eq!(
            Elasticity::isotropic(e, nu).err(),
            Some(ShellError::Material)
        );
    }
}

/// A point on a cylinder about z.
fn round_z(r: f64, angle: f64, z: f64) -> (Point, Point) {
    let (s, c) = angle.sin_cos();
    ([r * c, r * s, z], [c, s, 0.0])
}

// ------------------------------------------------------------------------ patch tests

/// Movements and turns that belong to a constant state on a flat sheet, and the N, M, Q
/// (xx, yy, xy; x, y) it gives.
///
/// Membrane: u, v linear. Bending and twist: w = −(k₁x² + k₂y² + k₁₂xy)/2, without shear, so
/// the normal turns with the surface: θ_x = ∂w/∂y, θ_y = −∂w/∂x; the fibre at z moves by
/// −z ∂w/∂x along x, so ε = z (k₁, k₂, k₁₂). Shear: w linear and no turns, γ = grad w.
fn constant_state(kind: &str, x: Point, e: f64, nu: f64, t: f64) -> ([f64; 6], [f64; 8]) {
    let (c, g) = (e * t / (1.0 - nu * nu), e * t / (2.0 * (1.0 + nu)));
    let law = |a: f64, b: f64, s: f64| [c * (a + nu * b), c * (b + nu * a), g * s];
    let [x, y, _] = x;
    let mut u = [0.0; 6];
    let mut f = [0.0; 8];
    match kind {
        "membrane" => {
            u = [0.3 * x + 0.2 * y, 0.4 * y - 0.1 * x, 0.0, 0.0, 0.0, -0.15];
            f[..3].copy_from_slice(&law(0.3, 0.4, 0.1));
        }
        "bending" => {
            let (k1, k2, k12) = (0.3, -0.2, 0.5);
            u[2] = -(k1 * x * x + k2 * y * y + k12 * x * y) / 2.0;
            u[3] = -(k2 * y + k12 * x / 2.0);
            u[4] = k1 * x + k12 * y / 2.0;
            let m = law(k1, k2, k12).map(|m| m * t * t / 12.0);
            f[3..6].copy_from_slice(&m);
        }
        _ => {
            u[2] = 0.3 * x + 0.2 * y;
            f[6] = 5.0 / 6.0 * g * 0.3;
            f[7] = 5.0 / 6.0 * g * 0.2;
        }
    }
    (u, f)
}

fn state_of(r: &NodeResult) -> [f64; 8] {
    let (n, m, q) = (r.membrane, r.moment, r.shear);
    [n[0], n[1], n[3], m[0], m[1], m[3], q[0], q[1]]
}

/// Movements given on the outline, the inside free: it must follow, and the forces inside be
/// constant, to round-off.
///
/// With straight sides both elements pass for membrane, bending and twist. With curved sides
/// in the plane, the six-node one passes the membrane test too. It cannot pass the bending
/// test then: the parabola w is not among its movements (nor among those of any six-node
/// element with the same shape functions for position and movement). The round plates below have such sides.
#[test]
fn patch_tests_of_membrane_bending_and_twist() {
    let (e, nu) = (1000.0, 0.3);
    for (high, curved) in [(true, 0.0), (true, 0.05), (false, 0.0)] {
        for t in [0.5, 0.1, 0.001] {
            for kind in ["membrane", "bending"] {
                if curved > 0.0 && kind == "bending" {
                    continue;
                }
                let mut m = Model::one((4, 3), high, 0.3, t, |p| flat(p, 1.3, 1.0));
                let rim =
                    |x: Point| x[0] < 1e-9 || x[1] < 1e-9 || x[0] > 1.3 - 1e-9 || x[1] > 1.0 - 1e-9;
                let mut noise = Noise(11);
                let middles: Vec<usize> = (m.tris.iter())
                    .flat_map(|t| t.iter().skip(3).copied())
                    .collect();
                for i in middles {
                    if !rim(m.nodes[i]) {
                        // Every inner one twice, for its two elements.
                        for c in 0..2 {
                            m.nodes[i][c] += curved / 2.0 * noise.next();
                        }
                    }
                }
                let shells = m.elements(&iso(e, nu));
                let mut held = Held::new();
                for (i, x) in m.nodes.iter().enumerate() {
                    if rim(*x) {
                        let u = constant_state(kind, *x, e, nu, t).0;
                        held.extend((0..6).map(|c| (6 * i + c, u[c])));
                    }
                }
                let got = m.solve(&shells, &m.no_load(), &held);
                let mut worst: f64 = 0.0;
                for (i, x) in m.nodes.iter().enumerate() {
                    let want = constant_state(kind, *x, e, nu, t).0;
                    for c in 0..6 {
                        // The turn about the normal hangs on a weak spring: it has less digits.
                        let digits = if c == 5 { 1e-4 } else { 1.0 };
                        worst = worst.max(digits * (got.at(i)[c] - want[c]).abs());
                    }
                }
                let mut stress: f64 = 0.0;
                let want = constant_state(kind, [0.0; 3], e, nu, t).1;
                let size = sized(&want);
                for (e, s) in shells.iter().enumerate() {
                    for r in s.results(&m.movements(&got.u, e)).unwrap() {
                        let got = state_of(&r);
                        // Shear in N/mm against a moment over the size of the patch, 1.
                        let error = |c: usize| (got[c] - want[c]).abs() / size;
                        stress = (0..8).map(error).fold(stress, f64::max);
                    }
                }
                println!(
                    "patch, {}, curved {curved}, t {t}, {kind}: {worst:.1e}, forces {stress:.1e}",
                    name(high)
                );
                assert!(worst < 1e-9 && stress < 1e-6, "{worst:e} {stress:e}");
            }
        }
    }
}

/// A constant shear force has no moments only if moments per area m = Q hold the sheet. With
/// them, w linear and no turns is the exact state. The forces of the elements must then be in
/// balance with that load at every node inside, and the shear be the same everywhere.
///
/// The bubble must take its part of the load, or it would give way. A load of moments per
/// area is not something the elements offer, so this looks at the element with the bubble
/// held.
#[test]
fn patch_test_of_shear() {
    let (e, nu) = (1000.0, 0.3);
    for high in [true, false] {
        for t in [0.5, 0.1, 0.001] {
            let mut m = Model::one((4, 3), high, 0.3, t, |p| flat(p, 1.3, 1.0));
            m.tuning = Some(Tuning {
                bubble: false,
                ..Tuning::STANDARD
            });
            let shells = m.elements(&iso(e, nu));
            let want = constant_state("shear", [0.0; 3], e, nu, t).1;
            let u: Vec<f64> = (m.nodes.iter())
                .flat_map(|x| constant_state("shear", *x, e, nu, t).0)
                .collect();
            let mut sum = m.no_load();
            let mut worst: f64 = 0.0;
            for (e, s) in shells.iter().enumerate() {
                let u = m.movements(&u, e);
                m.put(&mut sum, e, &s.end_forces(&u));
                for r in s.results(&u).unwrap() {
                    for (got, want_one) in state_of(&r).iter().zip(want) {
                        worst = worst.max((got - want_one).abs() / sized(&want));
                    }
                }
            }
            for (i, x) in m.nodes.iter().enumerate() {
                if x[0] > 1e-9 && x[1] > 1e-9 && x[0] < 1.3 - 1e-9 && x[1] < 1.0 - 1e-9 {
                    worst = worst.max(sum[6 * i + 2].abs() / sized(&want));
                }
            }
            println!("patch, {}, t {t}, shear: {worst:.1e}", name(high));
            assert!(worst < 1e-9, "{worst:e}");
        }
    }
}

// ------------------------------------------------------------------------ loads

/// Force and moment about the origin of nodal loads.
fn sum(nodes: &[Point], f: &[f64]) -> [f64; 6] {
    let mut out = [0.0; 6];
    for (x, f) in nodes.iter().zip(f.chunks(6)) {
        let turn = cross(*x, [f[0], f[1], f[2]]);
        for c in 0..3 {
            out[c] += f[c];
            out[3 + c] += f[3 + c] + turn[c];
        }
    }
    out
}

/// Loads on a flat triangle with corners (0,0), (6,0), (0,3), at z = 5 as given, t = 2: force
/// and moment by hand, from ∫ x dA = A x̄ and the moments of the triangle,
/// ∫ x² dA = A a²/6, ∫ xy dA = A ab/12, ∫ y² dA = A b²/6.
#[test]
fn loads_have_the_force_and_moment_of_the_load() {
    let (a, b, t) = (6.0, 3.0, 2.0);
    let area = 9.0;
    for (high, place, mid) in [
        (true, Place::Middle, 5.0),
        (false, Place::Middle, 5.0),
        (true, Place::Top, 4.0),
        (false, Place::Bottom, 6.0),
    ] {
        let corners = [[0.0, 0.0], [a, 0.0], [0.0, b]];
        let mut x: Vec<Point> = corners.iter().map(|c| [c[0], c[1], 5.0]).collect();
        if high {
            for [i, j] in TRI_EDGES {
                x.push(std::array::from_fn(|c| (x[i][c] + x[j][c]) / 2.0));
            }
        }
        let s = Shell::new(&x, &vec![UP; x.len()], t, place, &iso(1000.0, 0.3)).unwrap();
        let close = |f: &[f64], want: [f64; 6], what: &str| {
            let got = sum(&x, f);
            for c in 0..6 {
                assert!(
                    (got[c] - want[c]).abs() < 1e-12 * sized(&want),
                    "{what}, {high}: {got:?}, not {want:?}"
                );
            }
        };
        // Pressure above zero pushes down, against the normal; p = 2 + 0.5 x − y.
        let total = |x0: f64, x1: f64, y1: f64| -> f64 { 2.0 * x0 + 0.5 * x1 - y1 };
        let force = total(area, area * a / 3.0, area * b / 3.0);
        let px = total(area * a / 3.0, area * a * a / 6.0, area * a * b / 12.0);
        let py = total(area * b / 3.0, area * a * b / 12.0, area * b * b / 6.0);
        for side in [Side::Top, Side::Middle, Side::Bottom] {
            let f = s.pressure(side, |x| 2.0 + 0.5 * x[0] - x[1]);
            close(&f, [0.0, 0.0, -force, -py, px, 0.0], "pressure");
        }
        // Force q per area at height z: moment ∫ (x, y, z) × q.
        let q = [3.0, -1.0, 2.0];
        for (side, z) in [(Side::Top, 1.0), (Side::Middle, 0.0), (Side::Bottom, -1.0)] {
            let m = cross([a / 3.0, b / 3.0, mid + z], q).map(|c| c * area);
            let want = [3.0 * area, -area, 2.0 * area, m[0], m[1], m[2]];
            close(&s.surface_force(side, |_| q), want, "force");
        }
        // Force q z per volume about the middle height: ∫ z dz = mid t, ∫ z² = t mid² + t³/12.
        let (one, two) = (mid * t, t * mid * mid + t * t * t / 12.0);
        let arm = cross([a / 3.0 * one, b / 3.0 * one, two], q).map(|c| c * area);
        let f = q.map(|c| c * area * one);
        let want = [f[0], f[1], f[2], arm[0], arm[1], arm[2]];
        close(&s.body_force(|x| q.map(|c| c * x[2])), want, "volume");
        // Edge from (6,0) to (0,3), on the middle surface: force q (1 + y), moment m.
        let m = [5.0, -4.0, 7.0];
        let long = (a * a + b * b).sqrt();
        let f = s
            .edge_load(1, |x| q.map(|c| c * (1.0 + x[1])), |_| m)
            .unwrap();
        // Along the edge x = a(1−p), y = bp: ∫(1+y) = 1 + b/2 and so on.
        let (w, wx, wy) = (1.0 + b / 2.0, a * (0.5 + b / 6.0), b * (0.5 + b / 3.0));
        let arm = cross([wx, wy, mid * w], q);
        let want = [
            q[0] * w * long,
            q[1] * w * long,
            q[2] * w * long,
            (arm[0] + m[0]) * long,
            (arm[1] + m[1]) * long,
            (arm[2] + m[2]) * long,
        ];
        close(&f, want, "edge");
        assert_eq!(s.edge_load(3, |_| q, |_| m).err(), Some(ShellError::Nodes));
    }
}

/// The area of the inside and outside of a tube are 2πrl with their own r. The quadratic
/// element follows the circle with an error of the fourth order.
#[test]
fn pressure_acts_on_the_area_of_its_side() {
    let (r, t, l) = (50.0, 10.0, 30.0);
    let m = Model::one((6, 1), true, 0.0, t, |p| {
        round_z(r, FRAC_PI_2 * p[0], l * p[1])
    });
    let shells = m.elements(&iso(1000.0, 0.3));
    for (side, r) in [
        (Side::Top, r + 5.0),
        (Side::Middle, r),
        (Side::Bottom, r - 5.0),
    ] {
        // Outwards: below zero. On a quarter, ∫ cos φ r dφ l = r l in x and in y.
        let f = sum(&m.nodes, &m.load(&shells, |s| s.pressure(side, |_| -2.0)));
        for c in 0..2 {
            assert!((f[c] / (2.0 * r * l) - 1.0).abs() < 1e-6, "{f:?}");
        }
    }
}

/// A load on the real side: the same to the last bit as on the picked surface where that is the pushed side, for
/// any force per area. Else a pressure has the area of the other side (2πrl with its own r), and a force along d
/// grows by 1 + (that area/the picked one − 1) |n·d| and keeps its direction.
#[test]
fn a_load_on_the_real_side() {
    let (r, t, l) = (50.0, 10.0, 30.0);
    let m = Model::one((6, 1), true, 0.0, t, |p| {
        round_z(r, FRAC_PI_2 * p[0], l * p[1])
    });
    let shells = m.elements(&iso(1000.0, 0.3));
    let rule = tri_rule_degree4();
    let real = |v: f64, w: Result<f64, ShellError>| w.unwrap_or(v);
    let loads: [&dyn Fn(Point, Point) -> Point; 2] =
        [&|x, n| n.map(|c| (1.0 + 0.01 * x[0]) * c), &|_, n| {
            [n[0] + 0.3 * n[1], n[1] - 0.3 * n[0], 0.7]
        }];
    for s in &shells {
        for (sign, side) in [(-1.0, Side::Top), (1.0, Side::Bottom)] {
            for load in loads {
                let load = |x: Point, n: Point| Ok(load(x, n).map(|c| sign * c));
                let (got, areas) = s.pushed_load(side, rule, None, load, real).unwrap();
                assert_eq!(got, s.side_load(side, rule, load).unwrap());
                assert!(areas.iter().all(|[drawn, real]| drawn == real));
            }
        }
    }
    // Outwards 2 MPa, so on the bottom.
    let load = |_: Point, n: Point| Ok(n.map(|c| 2.0 * c));
    let on = |s: &Shell| s.pushed_load(Side::Middle, rule, None, load, real).unwrap();
    let f = sum(&m.nodes, &m.load(&shells, |s| on(s).0));
    for c in 0..2 {
        assert!((f[c] / (2.0 * 45.0 * l) - 1.0).abs() < 1e-6, "{f:?}");
    }
    let areas = shells.iter().map(|s| on(s).1[1]);
    let [drawn, below] = areas.fold([0.0; 2], |a, b| [a[0] + b[0], a[1] + b[1]]);
    assert!((below / drawn - 0.9).abs() < 1e-6);
    // Along X, over the quarter ∫ |n·d| dφ = 1; along Z it is along the sheet.
    let quarter = FRAC_PI_2;
    for (d, want) in [
        ([1.0, 0.0, 0.0], 2.0 * l * r * (quarter - 0.1)),
        ([0.0, 0.0, 1.0], 2.0 * l * r * quarter),
    ] {
        let load = |_: Point, _: Point| Ok(d.map(|c| 2.0 * c));
        let on = |s: &Shell| {
            let own = s.pushed_load(Side::Middle, rule, Some(d), load, real);
            own.unwrap().0
        };
        let f = sum(&m.nodes, &m.load(&shells, on));
        for c in 0..3 {
            assert!(
                (f[c] - want * d[c]).abs() < 1e-6 * want,
                "{f:?}, not {want}"
            );
        }
    }
}

// ------------------------------------------------------------------------ flat plates

/// A quarter of a disc about z: a block near the centre and two round it.
fn disc(n: usize, high: bool, distortion: f64, a: f64, t: f64) -> Model {
    let mut m = Model::default();
    add_disc(&mut m, n, high, distortion, (a, t, 0.0));
    m
}

/// The same at the height z, added to other sheets.
fn add_disc(m: &mut Model, n: usize, high: bool, distortion: f64, (a, t, z): (f64, f64, f64)) {
    let mix = |p: [f64; 2], q: [f64; 2], w: f64| -> [f64; 2] {
        std::array::from_fn(|c| a * ((1.0 - w) * p[c] + w * q[c]))
    };
    let (c, d) = (0.5, 0.4);
    m.add((n, n), high, distortion, t, |[u, v]| {
        let x = a * u * (c + (d - c) * v);
        let y = a * v * (c + (d - c) * u);
        ([x, y, z], UP)
    });
    m.add((n, n), high, distortion, t, |[u, v]| {
        let f = v * PI / 4.0;
        let p = mix([c + (d - c) * v, d * v], [f.cos(), f.sin()], u);
        ([p[0], p[1], z], UP)
    });
    m.add((n, n), high, distortion, t, |[u, v]| {
        let f = v * PI / 4.0;
        let p = mix([d * v, c + (d - c) * v], [f.sin(), f.cos()], u);
        ([p[0], p[1], z], UP)
    });
}

struct Plate {
    /// Errors of the movement and moment in the middle, and of the moment and shear at the rim.
    w: f64,
    middle: f64,
    rim: f64,
    shear: f64,
}

/// Round plate, radius a, uniform pressure p. By hand from the balance of a disc of radius
/// r, Q = −p r/2, and of Mindlin's plate: the turns follow Kirchhoff's theory, whose
/// solutions are w = p(a² − r²)²/64D (clamped) and p(a² − r²)((5+ν)/(1+ν) a² − r²)/64D (free to
/// turn at the rim), and the shear adds p(a² − r²)/(4κGt), from w' = Q/κGt. In the middle
/// |M| = (1+ν)pa²/16 or (3+ν)pa²/16, at a clamped rim pa²/8 with the other sign.
fn round_plate(n: usize, high: bool, distortion: f64, ratio: f64, clamped: bool) -> Plate {
    let (a, e, nu, p) = (100.0, 210_000.0, 0.3, 0.01);
    let t = 2.0 * a / ratio;
    let m = disc(n, high, distortion, a, t);
    let shells = m.elements(&iso(e, nu));
    let mut held = Held::new();
    m.mirror(&mut held, 0);
    m.mirror(&mut held, 1);
    let rim = |x: Point| norm(x) > a * (1.0 - 1e-9);
    m.hold(&mut held, rim, if clamped { &ALL } else { &[2] });
    let f = m.load(&shells, |s| s.pressure(Side::Middle, |_| p));
    let got = m.solve(&shells, &f, &held);
    let d = e * t.powi(3) / (12.0 * (1.0 - nu * nu));
    let kgt = 5.0 / 6.0 * e / (2.0 * (1.0 + nu)) * t;
    let more = if clamped {
        1.0
    } else {
        (5.0 + nu) / (1.0 + nu)
    };
    let w = p * a.powi(4) * more / (64.0 * d) + p * a * a / (4.0 * kgt);
    let centre = m.near([0.0; 3]);
    let m0 = p * a * a * if clamped { 1.0 + nu } else { 3.0 + nu } / 16.0;
    let mean = |at: usize, value: &dyn Fn(&NodeResult) -> f64| {
        let all: Vec<f64> = (0..3)
            .flat_map(|patch| m.results_at(&shells, &got.u, at, patch))
            .map(|r| value(&r))
            .collect();
        all.iter().sum::<f64>() / all.len() as f64
    };
    let end = m.near([a, 0.0, 0.0]);
    Plate {
        w: -got.at(centre)[2] / w - 1.0,
        // The pressure pushes down, so the bottom is pulled: M below zero.
        middle: -mean(centre, &|r| r.moment[0]) / m0 - 1.0,
        rim: if clamped {
            mean(end, &|r| r.moment[0]) / (p * a * a / 8.0) - 1.0
        } else {
            mean(end, &|r| r.moment[0]) / m0
        },
        // The rim holds the disc up, along n, with π a² p on 2πa.
        shear: mean(end, &|r| r.shear[0]) / (p * a / 2.0) - 1.0,
    }
}

#[test]
fn round_plates_thin_and_thick() {
    for high in [true, false] {
        let sizes: &[usize] = if high { &[2, 4, 8] } else { &[4, 8, 16] };
        for clamped in [true, false] {
            for distortion in [0.0, 0.25] {
                for ratio in [3.0, 10.0, 100.0, 1000.0, 10_000.0] {
                    let runs: Vec<Plate> = (sizes.iter())
                        .map(|&n| round_plate(n, high, distortion, ratio, clamped))
                        .collect();
                    let list = |f: fn(&Plate) -> f64| -> Vec<f64> { runs.iter().map(f).collect() };
                    let held = if clamped { "clamped" } else { "supported" };
                    let what = |q: &str| {
                        format!("disc {held} d/t {ratio} ±{distortion} {} {q}", name(high))
                    };
                    check(&what("w"), &list(|r| r.w));
                    check(&what("M middle"), &list(|r| r.middle));
                    check(&what("M rim"), &list(|r| r.rim));
                    // Known to be less good where the sheet is thin; see the module notes.
                    check(&what("Q rim"), &list(|r| r.shear));
                }
            }
        }
    }
}

/// Square plate, side a, uniform pressure, a quarter of it.
///
/// * Edges supported so that they do not turn along themselves ("hard"): each part
///   sin(mπx/a) sin(nπy/a) of the load is an exact solution of Mindlin's plate, with
///   w = q_mn/(D k⁴) (1 + D k²/(κGt)), k² = π²(m² + n²)/a² and q_mn = 16p/(π² m n), m, n odd.
/// * Clamped: the minimum of Kirchhoff's energy ∫ D/2 (∇²w)² − p w over
///   w = (1 − x²)²(1 − y²)² Σ c_ij x²ⁱ y²ʲ on −1..1, summed here by Gauss's rule (∇² alone is enough
///   with clamped edges). The value known for w D/(p a⁴) is 0.00126532 (to be checked). For thin
///   plates only: the shear is not in it.
#[test]
fn square_plates_supported_and_clamped() {
    let (a, e, nu, p): (f64, f64, f64, f64) = (100.0, 210_000.0, 0.3, 0.01);
    let clamped = clamped_square();
    assert!((clamped / 0.001_265_32 - 1.0).abs() < 1e-5, "{clamped}");
    for high in [true, false] {
        let sizes: &[usize] = if high { &[2, 4, 8] } else { &[4, 8, 16] };
        for distortion in [0.0, 0.3] {
            for (ratio, fixed) in [
                (3.0, false),
                (10.0, false),
                (1000.0, false),
                (1000.0, true),
                (10_000.0, true),
            ] {
                let t = a / ratio;
                let d = e * t.powi(3) / (12.0 * (1.0 - nu * nu));
                let kgt = 5.0 / 6.0 * e / (2.0 * (1.0 + nu)) * t;
                let want = if fixed {
                    clamped * p * a.powi(4) / d
                } else {
                    let mut w = 0.0;
                    for i in (1..200).step_by(2) {
                        for j in (1..200).step_by(2) {
                            let (m, n) = (i as f64, j as f64);
                            let k2 = PI * PI * (m * m + n * n) / (a * a);
                            let sign = if (i + j) % 4 == 2 { 1.0 } else { -1.0 };
                            w += sign * 16.0 * p / (PI * PI * m * n * d * k2 * k2)
                                * (1.0 + d * k2 / kgt);
                        }
                    }
                    w
                };
                let run = |n: usize| {
                    let half = a / 2.0;
                    let m = Model::one((n, n), high, distortion, t, |p| flat(p, half, half));
                    let shells = m.elements(&iso(e, nu));
                    let mut held = Held::new();
                    m.mirror(&mut held, 0);
                    m.mirror(&mut held, 1);
                    let edge = |c: usize| move |x: Point| x[c] > half - 1e-9;
                    if fixed {
                        m.hold(&mut held, edge(0), &ALL);
                        m.hold(&mut held, edge(1), &ALL);
                    } else {
                        m.hold(&mut held, edge(0), &[2, 3]);
                        m.hold(&mut held, edge(1), &[2, 4]);
                    }
                    let f = m.load(&shells, |s| s.pressure(Side::Middle, |_| p));
                    let got = m.solve(&shells, &f, &held);
                    -got.at(m.near([0.0; 3]))[2] / want - 1.0
                };
                let errors: Vec<f64> = sizes.iter().map(|&n| run(n)).collect();
                let how = if fixed { "clamped" } else { "supported" };
                check(
                    &format!("square {how} a/t {ratio} ±{distortion} {}", name(high)),
                    &errors,
                );
            }
        }
    }
}

/// w D/(p a⁴) in the middle of a clamped square plate; see the test above.
fn clamped_square() -> f64 {
    const N: usize = 5;
    // One factor f = (1 − x²)² x²ⁱ and its second derivative.
    let one = |i: usize, x: f64| -> (f64, f64) {
        let k = 2 * i as i32;
        let power = |c: f64, n: i32| if n < 0 { 0.0 } else { c * x.powi(n) };
        let mut out = (0.0, 0.0);
        for (c, n) in [(1.0, k), (-2.0, k + 2), (1.0, k + 4)] {
            out.0 += power(c, n);
            out.1 += power(c * f64::from(n * (n - 1)), n - 2);
        }
        out
    };
    let rule = gauss(16);
    let mut k = vec![0.0; N * N * N * N];
    let mut f = vec![0.0; N * N];
    for &(x, wx) in &rule {
        for &(y, wy) in &rule {
            let parts: Vec<(f64, f64)> = (0..N * N)
                .map(|q| {
                    let ((a, a2), (b, b2)) = (one(q / N, x), one(q % N, y));
                    (a * b, a2 * b + a * b2)
                })
                .collect();
            for i in 0..N * N {
                f[i] += wx * wy * parts[i].0;
                for j in 0..N * N {
                    k[i * N * N + j] += wx * wy * parts[i].1 * parts[j].1;
                }
            }
        }
    }
    crate::connectors::small_solve(&mut k, N * N, &mut f, 1).unwrap();
    // The side is 2 here.
    f[0] / 16.0
}

// ------------------------------------------------------------------------ strips and folds

/// A strip of length l, clamped at x = 0, ν = 0: Timoshenko's beam of the width b exactly.
/// Force F at the end: w = F l³/3EI + F l/κGA. Pressure p x/l: Q = p b (l² − x²)/2l,
/// M = −p b (l − x)²(2l + x)/6l, and the end sinks by ∫ M m/EI + Q/κGA dx with m = −(l − x):
/// 11 p b l⁴/120EI + p b l²/3κGA. With a step in thickness in the middle, the force gives
/// F/3E ((l³ − (l/2)³)/I₁ + (l/2)³/I₂) + F l/2κG (1/A₁ + 1/A₂).
#[test]
fn cantilever_strips() {
    let (l, b, e): (f64, f64, f64) = (100.0, 30.0, 210_000.0);
    let kg = 5.0 / 6.0 * e / 2.0;
    for high in [true, false] {
        for distortion in [0.0, 0.3] {
            for ratio in [3.0, 10.0, 1000.0] {
                let t = l / ratio;
                let (i, area) = (b * t.powi(3) / 12.0, b * t);
                let run = |n: usize, case: usize| {
                    let mut m = Model::one((4 * n, n), high, distortion, t, |p| flat(p, l, b));
                    // The second half is half as thick.
                    if case == 2 {
                        for (t2, nodes) in m.thick.iter_mut().zip(&m.tris) {
                            let x = nodes[..3].iter().map(|&i| m.nodes[i][0]);
                            if x.sum::<f64>() / 3.0 > l / 2.0 {
                                *t2 = t / 2.0;
                            }
                        }
                    }
                    let shells = m.elements(&iso(e, 0.0));
                    let mut held = Held::new();
                    m.hold(&mut held, |x| x[0] < 1e-9, &ALL);
                    let end = |x: Point| x[0] > l - 1e-9;
                    let f = if case == 1 {
                        m.load(&shells, |s| s.pressure(Side::Middle, |x| -0.01 * x[0] / l))
                    } else {
                        m.edge_load(&shells, 0, end, [0.0, 0.0, 5.0], [0.0; 3])
                    };
                    let force = 5.0 * b;
                    let want = match case {
                        0 => force * l.powi(3) / (3.0 * e * i) + force * l / (kg * area),
                        1 => {
                            let q = 0.01 * b;
                            11.0 * q * l.powi(4) / (120.0 * e * i) + q * l * l / (3.0 * kg * area)
                        }
                        _ => {
                            let h = (l / 2.0).powi(3);
                            force / (3.0 * e * i) * (l.powi(3) - h + 8.0 * h)
                                + force * l / (2.0 * kg * area) * 3.0
                        }
                    };
                    let got = m.solve(&shells, &f, &held);
                    got.at(m.near([l, b / 2.0, 0.0]))[2] / want - 1.0
                };
                for (case, what) in ["end force", "pressure", "step"].iter().enumerate() {
                    // The step has to be on a line of nodes.
                    if case == 2 && distortion > 0.0 {
                        continue;
                    }
                    let sizes: &[usize] = if high { &[1, 2, 4] } else { &[2, 4, 8] };
                    let errors: Vec<f64> = sizes.iter().map(|&n| run(n, case)).collect();
                    check(
                        &format!("strip {what} l/t {ratio} ±{distortion} {}", name(high)),
                        &errors,
                    );
                }
            }
        }
    }
}

/// A strip bent to a quarter circle (radius R of its middle, ν = 0), clamped at one end, with
/// a moment M per length at the other. It bends without stretching, the case that shows
/// membrane locking. Each section turns by dψ and stretches by a dφ in the middle, so
/// ε = (a + z b)/(1 + z/R), with b = dψ/ds. No force: a I₀ + b I₁ = 0; moment:
/// M = E (a I₁ + b I₂), Iₙ = ∫ zⁿ/(1 + z/R) dz. The end turns by b R π/2.
#[test]
fn curved_strip_in_pure_bending() {
    let (r, e, width) = (100.0, 210_000.0, 40.0);
    for high in [true, false] {
        for distortion in [0.0, 0.3] {
            for ratio in [3.0, 5.0, 10.0, 100.0, 1000.0, 10_000.0] {
                let t = r / ratio;
                let i = |n: i32| -> f64 {
                    let part = |(x, w): (f64, f64)| {
                        let z = x * t / 2.0;
                        w * t / 2.0 * z.powi(n) / (1.0 + z / r)
                    };
                    gauss(20).into_iter().map(part).sum()
                };
                let moment = t.powi(3);
                let b = moment / (e * (i(2) - i(1) * i(1) / i(0)));
                // Stress at the top of the section, from a and b above.
                let a = -b * i(1) / i(0);
                let top = e * (a + b * t / 2.0) / (1.0 + t / 2.0 / r);
                let run = |n: usize| {
                    let m = Model::one((4 * n, n), high, distortion, t, |p| {
                        round_z(r, FRAC_PI_2 * p[0], width * p[1])
                    });
                    let shells = m.elements(&iso(e, 0.0));
                    let mut held = Held::new();
                    m.hold(&mut held, |x| x[1] < 1e-9, &ALL);
                    // About z: the strip bends more, and its outside, the top, is pulled.
                    let end = |x: Point| x[0] < 1e-9;
                    let f = m.edge_load(&shells, 0, end, [0.0; 3], [0.0, 0.0, moment]);
                    let got = m.solve(&shells, &f, &held);
                    let at = m.near([0.0, r, width / 2.0]);
                    let half = FRAC_PI_2 / 2.0;
                    let half = m.near([r * half.cos(), r * half.sin(), width / 2.0]);
                    let s = |r: &NodeResult| r.top[0] + r.top[1] + r.top[2];
                    (
                        got.at(at)[5] / (b * r * FRAC_PI_2) - 1.0,
                        m.mean_at((&shells, &got.u), half, 0, s) / top - 1.0,
                    )
                };
                let sizes: &[usize] = if high { &[1, 2, 4] } else { &[2, 4, 8] };
                let (turn, stress): (Vec<f64>, Vec<f64>) = sizes.iter().map(|&n| run(n)).unzip();
                let what = format!("curved strip R/t {ratio} ±{distortion} {}", name(high));
                check(&format!("{what} turn"), &turn);
                check(&format!("{what} top"), &stress);
            }
        }
    }
}

/// Folded and joined strips of width b with ν = 0, against beams (statics, bending, shear and
/// stretch), clamped at the foot:
///
/// * L: a post of height h along z, then an arm of length a along x, with a force F down on
///   its end. The post carries M = F a and N = −F; the arm the force. The end sinks by
///   F a³/3EI + F a/κGA + F a² h/EI + F h/EA and moves along x by F a h²/2EI.
/// * T: arms to both sides; the force on one of them. The other one moves with the joint as a
///   rigid body: its end rises by a × the turn F a h/EI, less F h/EA.
#[test]
fn folded_and_joined_strips() {
    let (h, a, b, e, force) = (80.0, 50.0, 30.0, 210_000.0, 100.0);
    for high in [true, false] {
        for t in [4.0, 0.4] {
            for tee in [false, true] {
                let run = |n: usize| {
                    let mut m = Model::default();
                    m.add((2 * n, n), high, 0.3, t, |p| {
                        ([0.0, b * p[1], h * p[0]], [1.0, 0.0, 0.0])
                    });
                    m.add((2 * n, n), high, 0.3, t, |p| ([a * p[0], b * p[1], h], UP));
                    if tee {
                        m.add((2 * n, n), high, 0.3, t, |p| ([-a * p[0], b * p[1], h], UP));
                    }
                    let shells = m.elements(&iso(e, 0.0));
                    let mut held = Held::new();
                    m.hold(&mut held, |x| x[2] < 1e-9, &ALL);
                    let end = |x: Point| x[0] > a - 1e-9;
                    let f = m.edge_load(&shells, 1, end, [0.0, 0.0, -force / b], [0.0; 3]);
                    let got = m.solve(&shells, &f, &held);
                    let (i, area) = (b * t.powi(3) / 12.0, b * t);
                    let ka = 5.0 / 6.0 * e / 2.0 * area;
                    let bent = force * a * a * h / (e * i);
                    let shorter = force * h / (e * area);
                    let down = force * a.powi(3) / (3.0 * e * i) + force * a / ka + bent + shorter;
                    let u = got.at(m.near([a, b / 2.0, h]));
                    let mut worst = (u[2] / -down - 1.0).abs();
                    let side = force * a * h * h / (2.0 * e * i);
                    worst = worst.max((u[0] / side - 1.0).abs());
                    if tee {
                        let u = got.at(m.near([-a, b / 2.0, h]));
                        worst = worst.max((u[2] / (bent - shorter) - 1.0).abs());
                    }
                    // Statics, to round-off: force and moment at the foot.
                    let mut foot = [0.0; 6];
                    for (i, x) in m.nodes.iter().enumerate() {
                        let r = got.reaction(i);
                        let turn = cross(*x, [r[0], r[1], r[2]]);
                        for c in 0..3 {
                            foot[c] += r[c];
                            foot[3 + c] += r[3 + c] + turn[c];
                        }
                    }
                    // About the origin, from r × F = (a, b/2, h) × (0, 0, −F).
                    let want = [0.0, 0.0, force, force * b / 2.0, -force * a, 0.0];
                    for c in 0..6 {
                        let error = (foot[c] - want[c]).abs() / (force * a);
                        assert!(error < 1e-6, "{foot:?}, not {want:?}");
                    }
                    // Half-way up the post: M = F a pulls the side −x (the bottom), N = −F.
                    let at = m.near([0.0, b / 2.0, h / 2.0]);
                    let value = |f: fn(&NodeResult) -> f64| m.mean_at((&shells, &got.u), at, 0, f);
                    let moment = value(|r| r.moment[2]) * b / (-force * a) - 1.0;
                    let pull = value(|r| r.membrane[2]) * b / -force - 1.0;
                    (worst, moment.abs().max(pull.abs()))
                };
                let sizes: &[usize] = if high { &[1, 2, 4] } else { &[2, 4, 8] };
                let (moved, forces): (Vec<f64>, Vec<f64>) = sizes.iter().map(|&n| run(n)).unzip();
                let what = if tee { "T joint" } else { "L fold" };
                let what = format!("{what} t {t} {}", name(high));
                check(&format!("{what} movements"), &moved);
                check(&format!("{what} forces"), &forces);
            }
        }
    }
}

// ------------------------------------------------------------------------ curved shells

/// Weights of a uniform load on the nodes along a line that all elements have an edge on.
fn line_weights(count: usize, high: bool) -> Vec<f64> {
    let parts = (count - 1) as f64;
    (0..count)
        .map(|i| {
            let end = i == 0 || i == count - 1;
            match (high, end, i % 2) {
                (false, true, _) => 0.5 / parts,
                (false, false, _) => 1.0 / parts,
                (true, true, _) => 1.0 / (3.0 * parts),
                (true, false, 1) => 4.0 / (3.0 * parts),
                (true, false, _) => 2.0 / (3.0 * parts),
            }
        })
        .collect()
}

/// A force spread evenly over the nodes that pass `on`, which lie in line along `along`.
fn line_force(
    m: &Model,
    high: bool,
    on: impl Fn(Point) -> bool,
    along: Point,
    f: Point,
) -> Vec<f64> {
    let mut nodes: Vec<usize> = (0..m.nodes.len()).filter(|&i| on(m.nodes[i])).collect();
    nodes.sort_by(|&a, &b| dot(m.nodes[a], along).total_cmp(&dot(m.nodes[b], along)));
    let mut out = m.no_load();
    for (i, w) in nodes.iter().zip(line_weights(nodes.len(), high)) {
        for c in 0..3 {
            out[6 * i + c] = w * f[c];
        }
    }
    out
}

/// The roof of A. C. Scordelis and K. S. Lo (as in R. H. MacNeal and R. L. Harder's set, 1985):
/// R = 25, L = 50, t = 0.25, 40° to each side, E = 4.32e8, ν = 0, weight 90 per area. The
/// published value 0.3024 is from memory, to be checked; the test compares with the
/// solution of `shell_reference`, 0.3015.
fn scordelis_lo(n: usize, high: bool, distortion: f64, tuning: Option<Tuning>) -> f64 {
    let (r, half) = (25.0, 40.0_f64.to_radians());
    let mut m = Model::one((n, n), high, distortion, 0.25, |p| {
        let (s, c) = (half * p[1]).sin_cos();
        ([25.0 * p[0], r * s, r * c], [0.0, s, c])
    });
    m.tuning = tuning;
    let shells = m.elements(&iso(4.32e8, 0.0));
    let mut held = Held::new();
    m.mirror(&mut held, 0);
    m.mirror(&mut held, 1);
    m.hold(&mut held, |x| x[0] > 25.0 - 1e-9, &[1, 2]);
    let weight = |s: &Shell| s.surface_force(Side::Middle, |_| [0.0, 0.0, -90.0]);
    let got = m.solve(&shells, &m.load(&shells, weight), &held);
    -got.at(m.near([0.0, r * half.sin(), r * half.cos()]))[2]
}

#[test]
fn scordelis_lo_roof() {
    let sheet = Sheet {
        e: 4.32e8,
        nu: 0.0,
        t: 0.25,
    };
    let want = roof(sheet, 25.0, 50.0, 40.0, 90.0);
    println!("Scordelis-Lo reference {want:.5}");
    assert!((want / 0.3024 - 1.0).abs() < 0.005);
    for (high, distortion) in KINDS {
        let errors = sizes(high).map(|n| scordelis_lo(n, high, distortion, None) / want - 1.0);
        let what = format!("Scordelis-Lo roof ±{distortion} {}", name(high));
        check(&what, &errors);
    }
}

const KINDS: [(bool, f64); 4] = [(true, 0.0), (true, 0.25), (false, 0.0), (false, 0.25)];

/// Elements along a side: twice as many with three nodes, for the same nodes.
fn sizes(high: bool) -> [usize; 3] {
    if high { [4, 8, 16] } else { [8, 16, 32] }
}

/// Cylinder pinched by two forces of 1, its ends held in their planes: R = 300, L = 600, t = 3,
/// E = 3e6, ν = 0.3. The published value 1.8248e-5 (from memory, to be checked) is for a
/// sheet without shear deformation; `shell_reference` gives 1.843e-5 with it, and 1.825e-5
/// with a very large shear stiffness.
#[test]
fn pinched_cylinder_with_diaphragms() {
    let sheet = Sheet {
        e: 3e6,
        nu: 0.3,
        t: 3.0,
    };
    let want = pinched_cylinder(sheet, 300.0, 600.0, 1.0);
    println!("pinched cylinder reference {want:.5e}");
    assert!((want / 1.8248e-5 - 1.0).abs() < 0.015);
    for (high, distortion) in KINDS {
        let run = |n: usize| {
            let m = Model::one((n, n), high, distortion, 3.0, |p| {
                let (s, c) = (FRAC_PI_2 * p[1]).sin_cos();
                ([300.0 * p[0], 300.0 * s, 300.0 * c], [0.0, s, c])
            });
            let shells = m.elements(&iso(3e6, 0.3));
            let mut held = Held::new();
            for axis in 0..3 {
                m.mirror(&mut held, axis);
            }
            m.hold(&mut held, |x| x[0] > 300.0 - 1e-9, &[1, 2]);
            let at = m.near([0.0, 0.0, 300.0]);
            let mut f = m.no_load();
            f[6 * at + 2] = -0.25;
            -m.solve(&shells, &f, &held).at(at)[2] / want - 1.0
        };
        let errors = sizes(high).map(run);
        let what = format!("pinched cylinder ±{distortion} {}", name(high));
        check(&what, &errors);
    }
}

/// Half ball with a hole of 18° at the pole, pulled and pushed by four forces of 2 on its rim:
/// R = 10, E = 6.825e7, ν = 0.3 (MacNeal and Harder: t = 0.04 and 0.094, from memory, to be
/// checked). It bends almost without stretching. The thickness varies here from R/10 to
/// R/10 000: the force goes with t³.
fn half_ball(n: usize, high: bool, distortion: f64, t: f64, tuning: Option<Tuning>) -> f64 {
    let hole = 18.0_f64.to_radians();
    let mut m = Model::one((n, n), high, distortion, t, |p| {
        let (s, c) = (FRAC_PI_2 * p[0]).sin_cos();
        let (sz, cz) = ((FRAC_PI_2 - hole) * p[1]).sin_cos();
        let v = [cz * c, cz * s, sz];
        (v.map(|x| 10.0 * x), v)
    });
    m.tuning = tuning;
    let shells = m.elements(&iso(6.825e7, 0.3));
    let mut held = Held::new();
    m.mirror(&mut held, 0);
    m.mirror(&mut held, 1);
    let (a, b) = (m.near([10.0, 0.0, 0.0]), m.near([0.0, 10.0, 0.0]));
    held.insert(6 * a + 2, 0.0);
    let mut f = m.no_load();
    f[6 * a] = 1.0;
    f[6 * b + 1] = -1.0;
    m.solve(&shells, &f, &held).at(a)[0]
}

#[test]
fn pinched_half_ball_with_a_hole() {
    for t in [1.0, 0.1, 0.04, 0.01, 0.001] {
        let want = pinched_half_ball(
            Sheet {
                e: 6.825e7,
                nu: 0.3,
                t,
            },
            10.0,
            18.0,
            2.0,
        );
        if t == 0.04 {
            println!("half ball reference {want:.5}");
            assert!((want / 0.094 - 1.0).abs() < 0.005);
        }
        for (high, distortion) in KINDS {
            let errors = sizes(high).map(|n| half_ball(n, high, distortion, t, None) / want - 1.0);
            let what = format!("half ball R/t {} ±{distortion} {}", 10.0 / t, name(high));
            check(&what, &errors);
        }
    }
}

/// MacNeal and Harder's twisted beam: 12 long, 1.1 wide, 0.32 thick, twisted by 90°,
/// E = 29e6, ν = 0.22, a force of 1 at the end. Published 0.005424 (along the width at the end)
/// and 0.001754 (through the thickness), from memory, to be checked. Bending of a beam
/// whose axes turn, by hand: δ = F²∫ (L − x)² (sin²φ/EI₁ + cos²φ/EI₂) dx + 1.2 F L/GA with
/// φ = πx/2L, I₁ = t b³/12 and I₂ = b t³/12, or with sin and cos changed.
#[test]
fn twisted_beam() {
    let (l, b, e, nu) = (12.0, 1.1_f64, 29e6, 0.22);
    for t in [0.32_f64, 0.032, 0.012, 0.0032] {
        for (direction, published) in [(2, 0.005424), (1, 0.001754)] {
            let (strong, weak) = (e * t * b.powi(3) / 12.0, e * b * t.powi(3) / 12.0);
            let part = |(x, w): (f64, f64)| {
                let x = l * (x + 1.0) / 2.0;
                let (s, c) = (PI * x / (2.0 * l)).sin_cos();
                let (s, c) = if direction == 2 { (s, c) } else { (c, s) };
                w * l / 2.0 * (l - x).powi(2) * (s * s / strong + c * c / weak)
            };
            let g = e / (2.0 * (1.0 + nu));
            let beam = gauss(20).into_iter().map(part).sum::<f64>() + 1.2 * l / (g * b * t);
            let want = if t == 0.32 { published } else { beam };
            println!(
                "twisted beam t {t}, force along {direction}: beam {beam:.6e}, used {want:.6e}"
            );
            assert!((beam / want - 1.0).abs() < 0.01);
            for (high, distortion) in KINDS {
                let run = |n: usize| {
                    let m = Model::one((6 * n, n), high, distortion, t, |p| {
                        let (x, w) = (l * p[0], b * (p[1] - 0.5));
                        let (s, c) = (FRAC_PI_2 * p[0]).sin_cos();
                        let k = PI / (2.0 * l);
                        let normal = cross([1.0, -s * k * w, c * k * w], [0.0, c, s]);
                        ([x, w * c, w * s], unit(normal).unwrap())
                    });
                    let shells = m.elements(&iso(e, nu));
                    let mut held = Held::new();
                    m.hold(&mut held, |x| x[0] < 1e-9, &ALL);
                    let mut force = [0.0; 3];
                    force[direction] = 1.0;
                    let f = line_force(&m, high, |x| x[0] > l - 1e-9, UP, force);
                    let got = m.solve(&shells, &f, &held);
                    got.at(m.near([l, 0.0, 0.0]))[direction] / want - 1.0
                };
                let errors = if high { [1, 2, 4] } else { [2, 4, 8] }.map(run);
                let what = format!(
                    "twisted beam t {t} along {direction} ±{distortion} {}",
                    name(high)
                );
                check(&what, &errors);
            }
        }
    }
}

/// MacNeal and Harder's curved beam: a quarter circle, radii 4.12 and 4.32, 0.1 thick,
/// E = 1e7, ν = 0.25, a force of 1 at the end in its plane (towards the outside) or across it.
/// Published 0.08734 and 0.5022, from memory, to be checked. In the plane the benchmark
/// suite of SimpleSim uses its own value 0.08856; Castigliano's theorem gives the same:
/// with M = F R sin θ, N = F sin θ, V = F cos θ and Winkler's curved bar
/// U = ∫ (M²/(2AEe) + N²R/(2AE) − MN/(AE)) dθ, e = R − h/ln(rₒ/rᵢ). Across it
/// M = F R sin θ and T = F R (1 − cos θ).
#[test]
fn curved_beam() {
    let (inner, outer, t, e, nu) = (4.12_f64, 4.32_f64, 0.1_f64, 1e7, 0.25);
    let (h, r) = (outer - inner, (inner + outer) / 2.0);
    let g = e / (2.0 * (1.0 + nu));
    let area = h * t;
    let en = r - h / (outer / inner).ln();
    // ∫ sin² = ∫ cos² = π/4.
    let plane = PI / 4.0
        * (r * r / (area * e * en) + r / (area * e) - 2.0 * r / (area * e) + 1.2 * r / (g * area));
    // Saint-Venant's constant of h × t (long side first), the first term of the series.
    let torsion =
        h * t.powi(3) / 3.0 * (1.0 - 192.0 / PI.powi(5) * t / h * (FRAC_PI_2 * h / t).tanh());
    let across = r.powi(3)
        * (PI / 4.0 / (e * h * t.powi(3) / 12.0) + (3.0 * PI / 4.0 - 2.0) / (g * torsion))
        + 1.2 * r * FRAC_PI_2 / (g * area);
    println!("curved beam by hand: {plane:.5} in the plane, {across:.5} across");
    assert!((plane / 0.08856 - 1.0).abs() < 2e-3);
    assert!((across / 0.5022 - 1.0).abs() < 5e-3);
    for (direction, want) in [(0, plane), (2, across)] {
        for (high, distortion) in KINDS {
            let run = |n: usize| {
                let m = Model::one((12 * n, n), high, distortion, t, |p| {
                    let (s, c) = (FRAC_PI_2 * p[0]).sin_cos();
                    let r = inner + h * p[1];
                    ([r * s, r * c, 0.0], UP)
                });
                let shells = m.elements(&iso(e, nu));
                let mut held = Held::new();
                m.hold(&mut held, |x| x[0] < 1e-9, &ALL);
                let mut force = [0.0; 3];
                force[direction] = 1.0;
                let f = line_force(&m, high, |x| x[1] < 1e-9, [1.0, 0.0, 0.0], force);
                let got = m.solve(&shells, &f, &held);
                got.at(m.near([r, 0.0, 0.0]))[direction] / want - 1.0
            };
            let errors = if high { [1, 2, 4] } else { [2, 4, 8] }.map(run);
            let what = format!("curved beam along {direction} ±{distortion} {}", name(high));
            check(&what, &errors);
        }
    }
}

/// A tube with pressure p inside, held along its axis (ε_z = 0). The straight lines through the
/// thickness keep their length, so u = w everywhere and σ_φ = E' w/(R + z), E' = E/(1 − ν²).
/// Balance with p on the inside, at rᵢ: E' w ln(rₒ/rᵢ) = p rᵢ. This is what the elements
/// should give. Lamé's exact solution is
/// σ_φ = p rᵢ²(1 + rₒ²/r²)/(rₒ² − rᵢ²); the line shows how far the model is from it.
#[test]
fn tube_with_pressure_inside() {
    let (r, e, nu, p): (f64, f64, f64, f64) = (100.0, 210_000.0, 0.3, 2.0);
    for ratio in [3.0, 10.0, 100.0, 1000.0] {
        let t = r / ratio;
        let (ri, ro) = (r - t / 2.0, r + t / 2.0);
        let stiff = e / (1.0 - nu * nu);
        let w = p * ri / (stiff * (ro / ri).ln());
        let lame = |x: f64| p * ri * ri * (1.0 + ro * ro / (x * x)) / (ro * ro - ri * ri);
        println!(
            "tube R/t {ratio}: hoop stress of the model against Lamé: inside {:.2} %, middle {:.2} %, \
             outside {:.2} %",
            100.0 * (stiff * w / ri / lame(ri) - 1.0),
            100.0 * (stiff * w / r / lame(r) - 1.0),
            100.0 * (stiff * w / ro / lame(ro) - 1.0)
        );
        for (high, distortion) in KINDS {
            let run = |n: usize| -> f64 {
                let m = Model::one((n, n), high, distortion, t, |p| {
                    round_z(r, FRAC_PI_2 * p[0], 60.0 * p[1])
                });
                let shells = m.elements(&iso(e, nu));
                let mut held = Held::new();
                m.mirror(&mut held, 0);
                m.mirror(&mut held, 1);
                m.hold(&mut held, |x| x[2] < 1e-9 || x[2] > 60.0 - 1e-9, &[2, 3, 4]);
                let f = m.load(&shells, |s| s.pressure(Side::Bottom, |_| -p));
                let got = m.solve(&shells, &f, &held);
                let mut worst = 0.0_f64;
                for (i, x) in m.nodes.iter().enumerate() {
                    let out = unit([x[0], x[1], 0.0]).unwrap();
                    let u = got.at(i);
                    worst = worst.max((dot([u[0], u[1], u[2]], out) / w - 1.0).abs());
                }
                for (e, s) in shells.iter().enumerate() {
                    for res in s.results(&m.movements(&got.u, e)).unwrap() {
                        for (s, x) in [(res.top, ro), (res.bottom, ri)] {
                            // The trace less σ_z = ν σ_φ.
                            let hoop = (s[0] + s[1] + s[2]) / (1.0 + nu);
                            worst = worst.max((hoop / (stiff * w / x) - 1.0).abs());
                        }
                    }
                }
                worst
            };
            let errors = sizes(high).map(|n| run(n / 2));
            let what = format!(
                "tube R/t {ratio} ±{distortion} {}, worst of all",
                name(high)
            );
            check(&what, &errors);
        }
    }
}

// ------------------------------------------------------------------------ NAFEMS

/// NAFEMS LE3, a quarter of a half ball (closed at the pole) with forces of 2 kN on each
/// quarter at its rim: size, material, supports and target as recorded in `nafems_le3.rs` of
/// the benchmark suite and in docs/BENCHMARKS.md. The ball is three patches like the faces of
/// a cube, so nothing special happens at the pole.
fn le3(n: usize, high: bool, distortion: f64, tuning: Option<Tuning>) -> f64 {
    let r = 10_000.0;
    let mut m = Model::default();
    for axis in 0..3 {
        m.add((n, n), high, distortion, 40.0, |p| {
            let mut v = [0.0; 3];
            v[axis] = 1.0;
            for c in 0..2 {
                v[(axis + 1 + c) % 3] = (PI / 4.0 * p[c]).tan();
            }
            let v = unit(v).unwrap();
            (v.map(|c| r * c), v)
        });
    }
    m.tuning = tuning;
    let shells = m.elements(&iso(68_250.0, 0.3));
    let mut held = Held::new();
    m.mirror(&mut held, 0);
    m.mirror(&mut held, 1);
    let half = r * 0.5_f64.sqrt();
    held.insert(6 * m.near([half, half, 0.0]) + 2, 0.0);
    let (a, c) = (m.near([r, 0.0, 0.0]), m.near([0.0, r, 0.0]));
    let mut f = m.no_load();
    f[6 * a] = 2000.0;
    f[6 * c + 1] = -2000.0;
    m.solve(&shells, &f, &held).at(a)[0]
}

/// The automatic mesh size of SimpleSim, the diagonal of the box over 25, is 0.69 m here: 11
/// elements along a side of a patch.
#[test]
fn nafems_le3_half_ball() {
    let sheet = Sheet {
        e: 68_250.0,
        nu: 0.3,
        t: 40.0,
    };
    let series = pinched_half_ball(sheet, 10_000.0, 0.0, 4000.0);
    println!("LE3 without finite elements: {series:.3} mm; target 185 mm");
    assert!((series / 185.0 - 1.0).abs() < 2e-3);
    for (high, distortion) in KINDS {
        let runs = [4, 8, 11, 16].map(|n| if high { n } else { 2 * n });
        let errors = runs.map(|n| le3(n, high, distortion, None) / 185.0 - 1.0);
        let what = format!("LE3 ux at A ±{distortion} {}", name(high));
        if high {
            // The pass bands of docs/BENCHMARKS.md: default 5 %, fine 1 %.
            check_band(&format!("{what}, default"), &errors[..3], 5.0);
            check_band(&format!("{what}, fine"), &errors, 1.0);
        }
        check(&what, &errors);
    }
}

/// NAFEMS LE5, the cantilever with a Z section: size (middle surfaces), material, load,
/// place and target as recorded in `nafems_le5.rs` of the benchmark suite and in
/// docs/BENCHMARKS.md. `n` elements over a flange. Returns σ_xx in the middle surface at A.
fn le5(n: usize, high: bool, distortion: f64, tuning: Option<Tuning>) -> f64 {
    let (l, h, b, t) = (10_000.0, 1000.0, 1000.0, 100.0);
    let mut m = Model::default();
    m.add((10 * n, 2 * n), high, distortion, t, |p| {
        ([l * p[0], 0.0, h * (2.0 * p[1] - 1.0)], [0.0, 1.0, 0.0])
    });
    for side in [1.0, -1.0] {
        m.add((10 * n, n), high, distortion, t, |p| {
            ([l * p[0], side * b * p[1], side * h], UP)
        });
    }
    m.tuning = tuning;
    let shells = m.elements(&iso(210_000.0, 0.3));
    let mut held = Held::new();
    m.hold(&mut held, |x| x[0] < 1e-6, &ALL);
    let end = |x: Point| x[0] > l - 1e-6;
    let q = 600_000.0 / b;
    let mut f = m.edge_load(&shells, 1, end, [0.0, q, 0.0], [0.0; 3]);
    let other = m.edge_load(&shells, 2, end, [0.0, -q, 0.0], [0.0; 3]);
    f.iter_mut().zip(other).for_each(|(a, b)| *a += b);
    let got = m.solve(&shells, &f, &held);
    let a = m.near([2500.0, -b, -h]);
    m.mean_at((&shells, &got.u), a, 2, |r| r.middle[0])
}

/// Vlasov's theory of thin-walled beams (V. Z. Vlasov; to be checked) for LE5, by hand: the
/// flanges bend in their planes, σ = B ω/I_ω. With the pole in the middle of the web, ω is 0
/// along the web and h s along the flanges (h half the web, s from it), less its mean
/// ω₀ = h b²/(2h + 2b). At the tips ω = h b − ω₀, I_ω = t (2 h² b³/3 − (2h + 2b) ω₀²), and with
/// J = (2h + 2b) t³/3, λ² = GJ/EI_ω: B = (T/λ) sinh λ(l − x)/cosh λl.
fn le5_by_hand() -> f64 {
    let (l, h, b, t, e): (f64, f64, f64, f64, f64) = (10_000.0, 1000.0, 1000.0, 100.0, 210_000.0);
    let long = 2.0 * h + 2.0 * b;
    let mean = h * b * b / long;
    let warping = t * (2.0 * h * h * b.powi(3) / 3.0 - long * mean * mean);
    let lambda = (e / 2.6 * long * t.powi(3) / 3.0 / (e * warping)).sqrt();
    let moment = 1.2e9 / lambda * (lambda * (l - 2500.0)).sinh() / (lambda * l).cosh();
    -moment * (h * b - mean) / warping
}

/// The automatic mesh size is about 0.42 m here: 2 to 3 elements over a flange.
///
/// The elements do not converge to the target. With 24 elements over a flange (six nodes,
/// 0.04 m) the answer is -111.1 MPa, 2.9 % above it, and stays there. So the error grows a
/// little towards 2.9 % as the mesh gets finer, by less than a quarter of the 3 % band.
///
/// Where -108 comes from is **to be checked**. What was measured, σ_xx at A in MPa (solids: 20-node
/// bricks with the same middle surfaces, clamp and forces, settled to 0.1; a scratch program):
///
/// | wall | Vlasov, by hand | solid | these elements |
/// |---|---|---|---|
/// | 100 mm | -107.9 | -109.5 | -111.1 |
/// | 50 mm | -288.0 | -289.4 | -290.0 |
/// | 25 mm | -628.4 | -628.9 | -629.1 |
///
/// Elements and solid differ by 1.4 %, 0.2 % and 0.04 %. Most likely that is the block of
/// 100 × 100 mm where two walls meet: there the solid neither bends nor twists as the walls do, while the elements
/// bend up to the middle lines. With the elements within 50 mm of the joints 10 or 100 times as
/// stiff in bending and twist (not in their plane) they give -110.1 and -108.8; with the block of
/// the solid soft in shear along the beam, soft in shear in the section, or without any
/// stiffness but along the beam, the solid gives -112.9, -112.6 and -114.0. The stress through
/// the wall at A is the same in both (±6 MPa about the middle), and spreading the forces over
/// 1000 or 1050 mm of the solid's flange makes no difference.
#[test]
fn nafems_le5_z_section() {
    let by_hand = le5_by_hand();
    println!("LE5 by Vlasov's theory: {by_hand:.2} MPa; target -108 MPa");
    assert!((by_hand / -108.0 - 1.0).abs() < 2e-3);
    for (high, distortion) in KINDS {
        let runs = if high { [2, 3, 6] } else { [4, 6, 12] };
        let errors = runs.map(|n| le5(n, high, distortion, None) / -108.0 - 1.0);
        let what = format!("LE5 sxx at A ±{distortion} {}", name(high));
        if high {
            check_band(&format!("{what}, default"), &errors[..2], 5.0);
            check_band(&format!("{what}, fine"), &errors, 3.0);
        }
        check(&what, &errors);
    }
}

// ------------------------------------------------------------------------ the formulation

/// The weak spring for the turn about the normal: the results stay the same over many powers of
/// ten of its size.
#[test]
fn the_spring_about_the_normal_does_not_matter() {
    type Run = Box<dyn Fn(Tuning) -> f64>;
    let cases: [(&str, bool, Run); 8] = [
        ("LE5", true, Box::new(|t| le5(3, true, 0.25, Some(t)))),
        ("LE5", false, Box::new(|t| le5(6, false, 0.25, Some(t)))),
        ("LE3", true, Box::new(|t| le3(6, true, 0.25, Some(t)))),
        ("LE3", false, Box::new(|t| le3(12, false, 0.25, Some(t)))),
        (
            "half ball",
            true,
            Box::new(|t| half_ball(8, true, 0.25, 0.04, Some(t))),
        ),
        (
            "half ball",
            false,
            Box::new(|t| half_ball(16, false, 0.25, 0.04, Some(t))),
        ),
        (
            "roof",
            true,
            Box::new(|t| scordelis_lo(6, true, 0.25, Some(t))),
        ),
        (
            "roof",
            false,
            Box::new(|t| scordelis_lo(12, false, 0.25, Some(t))),
        ),
    ];
    for (what, high, run) in &cases {
        let with = |drilling: f64| {
            run(Tuning {
                drilling,
                ..Tuning::STANDARD
            })
        };
        let standard = with(Tuning::STANDARD.drilling);
        let change = [1e-8, 1e-6, 1e-4, 1e-2, 1e-1, 1.0].map(|d| with(d) / standard - 1.0);
        let text: Vec<String> = change.iter().map(|c| format!("{c:9.1e}")).collect();
        println!(
            "spring 1e-8, -6, -4, -2, -1, 1: {what:10} {} {}",
            name(*high),
            text.join(" ")
        );
        // Up to ten times and down to a hundred-thousandth of the standard size.
        for c in &change[..4] {
            assert!(c.abs() < 5e-5, "{what}: {c:e}");
        }
    }
}

/// Nodes on the top or bottom instead of the middle: the same sheet, so the same movements of
/// its middle surface, to round-off.
#[test]
fn nodes_off_the_middle_give_the_same_sheet() {
    for high in [true, false] {
        let (r, t) = (50.0, 6.0);
        let run = |place: Place| {
            let off = match place {
                Place::Middle => 0.0,
                Place::Top => t / 2.0,
                Place::Bottom => -t / 2.0,
            };
            let mut m = Model::one((4, 3), high, 0.25, t, |p| {
                round_z(r + off, 1.2 * p[0], 40.0 * p[1])
            });
            m.place = Some(place);
            let shells = m.elements(&iso(210_000.0, 0.3));
            let mut held = Held::new();
            m.hold(&mut held, |x| x[1] < 1e-9, &ALL);
            let mut f = m.load(&shells, |s| s.pressure(Side::Top, |x| 0.1 + 0.01 * x[2]));
            let body = m.load(&shells, |s| s.body_force(|x| [1e-3 * x[1], -2e-3, 0.0]));
            let end = |x: Point| x[1] > (r + off) * 1.2_f64.sin() - 1e-9;
            let edge = m.edge_load(&shells, 0, end, [1.0, 2.0, 3.0], [4.0, -5.0, 6.0]);
            for i in 0..f.len() {
                f[i] += body[i] + edge[i];
            }
            let got = m.solve(&shells, &f, &held);
            // The movement of the middle surface, and the stresses.
            let mut out = Vec::new();
            for (i, x) in m.nodes.iter().enumerate() {
                let v = unit([x[0], x[1], 0.0]).unwrap();
                let u = got.at(i);
                let turn = cross([u[3], u[4], u[5]], v);
                out.push((0..3).map(|c| u[c] - off * turn[c]).collect::<Vec<_>>());
                out.push(u[3..].to_vec());
            }
            for (e, s) in shells.iter().enumerate() {
                for r in s.results(&m.movements(&got.u, e)).unwrap() {
                    out.push([r.top, r.middle, r.bottom].concat());
                }
            }
            out
        };
        let middle = run(Place::Middle);
        for place in [Place::Top, Place::Bottom] {
            for (a, b) in middle.iter().zip(&run(place)) {
                for (p, q) in a.iter().zip(b) {
                    let size = sized(a).max(1e-6);
                    assert!((p - q).abs() < 1e-7 * size, "{place:?}: {a:?} {b:?}");
                }
            }
        }
    }
}

/// Smooth places get one direction, folds and T-joints one per side, whatever the corner orders.
#[test]
fn directions_of_smooth_places_folds_and_joints() {
    for high in [true, false] {
        // Half a tube, then a flat sheet going on smoothly from its end, one going off at 60°
        // from its start, and a T-joint in the middle of the flat sheet.
        let mut m = Model::default();
        m.add((8, 2), high, 0.0, 1.0, |p| {
            round_z(10.0, PI * p[0], 5.0 * p[1])
        });
        m.add((4, 2), high, 0.0, 1.0, |p| {
            ([-10.0, -8.0 * p[0], 5.0 * p[1]], [-1.0, 0.0, 0.0])
        });
        let (s, c) = (PI / 3.0).sin_cos();
        m.add((2, 2), high, 0.0, 1.0, |p| {
            let along = 6.0 * p[0];
            ([10.0 + s * along, -c * along, 5.0 * p[1]], [c, s, 0.0])
        });
        m.add((2, 2), high, 0.0, 1.0, |p| {
            ([-10.0 + 5.0 * p[0], -4.0, 5.0 * p[1]], [0.0, 1.0, 0.0])
        });
        // Every third element seen from the other side.
        let mut sign = vec![1.0; m.tris.len()];
        for e in (0..m.tris.len()).step_by(3) {
            sign[e] = -1.0;
            let t = m.tris[e].clone();
            let order = [0, 2, 1, 5, 4, 3];
            m.tris[e] = order[..t.len()].iter().map(|&i| t[i]).collect();
        }
        let got = directions(&m.nodes, &m.tris, 30.0).unwrap();
        for (e, nodes) in m.tris.iter().enumerate() {
            for (i, &node) in nodes.iter().enumerate() {
                let x = m.nodes[node];
                // On the curved part the true normal; it goes on into the flat part.
                let want = match m.patch[e] {
                    0 => unit([x[0], x[1], 0.0]).unwrap(),
                    1 => [-1.0, 0.0, 0.0],
                    2 => [c, s, 0.0],
                    _ => [0.0, 1.0, 0.0],
                };
                let cosine = sign[e] * dot(got[e][i], want);
                // Flat elements know the curved surface to a part of their 22.5° steps only.
                let on_curve = m.patch[e] == 0 || (m.patch[e] == 1 && x[1].abs() < 1e-9);
                let limit = match (on_curve, high) {
                    (false, _) => 1e-9,
                    (true, true) => 0.3,
                    // At the ends of the tube there are elements on one side only.
                    (true, false) => 11.3,
                };
                let angle = cosine.min(1.0).acos().to_degrees();
                assert!(angle <= limit + 1e-5, "{high} {e} {i}: {angle}");
                // The same for all elements of the smooth piece.
                for (o, others) in m.tris.iter().enumerate() {
                    let smooth = |p: usize| p < 2;
                    if smooth(m.patch[e])
                        && smooth(m.patch[o])
                        && (x[1] + 4.0).abs() > 1e-9
                        && let Some(j) = others.iter().position(|&n| n == node)
                    {
                        let same = sign[e] * sign[o] * dot(got[e][i], got[o][j]);
                        assert!(same > 1.0 - 1e-12);
                    }
                }
            }
        }
    }
    assert_eq!(
        directions(&[[0.0; 3]; 4], &[vec![0, 1]], 30.0).err(),
        Some(ShellError::Nodes)
    );
}

// ------------------------------------------------------------------------ meshes of the mesher

/// A quarter of a tube (radius 100, length 100) or an eighth of a ball (radius 100), meshed by
/// Gmsh 4.13.1 with the options SimpleSim sets for a high-quality mesh (`set_options` in
/// `volume.rs` of simplesim-mesh; the size alone, not the curvature, decides here), with about
/// `n` elements in 90°. The files hold seven digits; the nodes are put back on the surface.
fn meshed(ball: bool, n: usize, high: bool, t: f64) -> Model {
    let text = match (ball, n) {
        (false, 4) => include_str!("shell_meshes/tube_4.txt"),
        (false, _) => include_str!("shell_meshes/tube_8.txt"),
        (true, 4) => include_str!("shell_meshes/ball_4.txt"),
        (true, _) => include_str!("shell_meshes/ball_8.txt"),
    };
    let mut numbers = text.split_whitespace().map(|w| w.parse::<f64>().unwrap());
    let mut next = || numbers.next().unwrap();
    let (nodes, elements) = (next() as usize, next() as usize);
    let mut m = Model::default();
    let mut normals = Vec::new();
    for _ in 0..nodes {
        let x = [next(), next(), next()];
        let n = unit([x[0], x[1], if ball { x[2] } else { 0.0 }]).unwrap();
        normals.push(n);
        m.nodes.push([
            100.0 * n[0],
            100.0 * n[1],
            if ball { 100.0 * n[2] } else { x[2] },
        ]);
    }
    for _ in 0..elements {
        let mut tri: Vec<usize> = (0..6).map(|_| next() as usize).collect();
        let x = |i: usize| m.nodes[tri[i]];
        if dot(cross(sub(x(1), x(0)), sub(x(2), x(0))), normals[tri[0]]) < 0.0 {
            tri = [0, 2, 1, 5, 4, 3].iter().map(|&i| tri[i]).collect();
        }
        // Four flat elements for one with six nodes, so with twice as many in 90°.
        let parts: &[&[usize]] = if high {
            &[&[0, 1, 2, 3, 4, 5]]
        } else {
            &[&[0, 3, 5], &[3, 1, 4], &[5, 4, 2], &[3, 4, 5]]
        };
        for part in parts {
            m.tris.push(part.iter().map(|&i| tri[i]).collect());
            m.dirs.push(part.iter().map(|&i| normals[tri[i]]).collect());
            m.thick.push(t);
            m.patch.push(0);
        }
    }
    m
}

/// What even pressure p = 1 from inside does to these meshes, against the exact answer of the
/// model away from ends (they are free to widen, with symmetry on all sides).
struct Even {
    /// Largest error, and the error that 95 % of the nodes stay below, of the von Mises stress
    /// at the top and bottom, after the mean over the elements at each node: what a user sees.
    worst: f64,
    most: f64,
    /// Largest error of the movement outwards.
    moved: f64,
    /// The largest movement less the exact one, outwards, at φ = 0 (mm).
    bulge: f64,
}

/// Tube: σ_φ = E' w/(R + z), σ_z = ν σ_φ, E' = E/(1 − ν²), and balance E' w ln(rₒ/rᵢ) = p R for a
/// pressure on the middle surface. Ball: σ = E'' w/(R + z) in all directions, E'' = E/(1 − ν); the
/// work ∫ 2σ/(R + z) ((R + z)/R)² dz = p per movement w and area gives w = p R²/(2 E'' t).
fn even_pressure(m: &Model, ball: bool, t: f64) -> Even {
    let (r, e, nu): (f64, f64, f64) = (100.0, 210_000.0, 0.3);
    let shells = m.elements(&iso(e, nu));
    let mut held = Held::new();
    m.mirror(&mut held, 0);
    m.mirror(&mut held, 1);
    let (w, mises) = if ball {
        m.mirror(&mut held, 2);
        (r * r * (1.0 - nu) / (2.0 * e * t), 1.0 / (1.0 - nu))
    } else {
        let end = |x: Point| x[2] < 1e-9 || x[2] > r - 1e-9;
        m.hold(&mut held, end, &[2, 3, 4]);
        let stiff = e / (1.0 - nu * nu);
        let w = r / (stiff * ((r + t / 2.0) / (r - t / 2.0)).ln());
        (w, (1.0 - nu + nu * nu).sqrt() / (1.0 - nu * nu))
    };
    let f = m.load(&shells, |s| s.pressure(Side::Middle, |_| -1.0));
    let got = m.solve(&shells, &f, &held);
    let mut sums = vec![([[0.0; 6]; 2], 0.0); m.nodes.len()];
    for (e, s) in shells.iter().enumerate() {
        let results = s.results(&m.movements(&got.u, e)).unwrap();
        for (&i, res) in m.tris[e].iter().zip(&results) {
            for c in 0..6 {
                sums[i].0[0][c] += res.top[c];
                sums[i].0[1][c] += res.bottom[c];
            }
            sums[i].1 += 1.0;
        }
    }
    let von_mises = |s: [f64; 6]| {
        let d = (s[0] - s[1]).powi(2) + (s[1] - s[2]).powi(2) + (s[2] - s[0]).powi(2);
        (d / 2.0 + 3.0 * (s[3] * s[3] + s[4] * s[4] + s[5] * s[5])).sqrt()
    };
    let mut errors: Vec<f64> = (sums.iter())
        .map(|(sum, count)| {
            let at = |s: [f64; 6], z: f64| {
                von_mises(s.map(|v| v / count)) / (e * mises * w / (r + z)) - 1.0
            };
            at(sum[0], t / 2.0).abs().max(at(sum[1], -t / 2.0).abs())
        })
        .collect();
    errors.sort_by(f64::total_cmp);
    let mut moved: f64 = 0.0;
    let mut bulge = 0.0;
    for (i, x) in m.nodes.iter().enumerate() {
        let out = unit([x[0], x[1], if ball { x[2] } else { 0.0 }]).unwrap();
        let u = got.at(i);
        let more = dot([u[0], u[1], u[2]], out) - w;
        moved = moved.max((more / w).abs());
        if x[1].abs() < 1e-9 && x[2].abs() < 1e-9 {
            bulge = more;
        }
    }
    Even {
        worst: errors[errors.len() - 1],
        most: errors[errors.len() * 95 / 100],
        moved,
        bulge,
    }
}

fn without_lift() -> Option<Tuning> {
    Some(Tuning {
        lift: false,
        ..Tuning::STANDARD
    })
}

const THIN: [f64; 5] = [10.0, 30.0, 100.0, 300.0, 1000.0];

/// Six nodes on Gmsh's meshes. The tube is the hard case: nothing but its bending stiffness
/// keeps it round.
#[test]
fn even_pressure_on_the_meshers_meshes() {
    for ball in [false, true] {
        for n in [4, 8] {
            for ratio in THIN {
                let t = 100.0 / ratio;
                let mut m = meshed(ball, n, true, t);
                let shells = m.elements(&iso(1000.0, 0.3));
                let turn = shells.iter().map(Shell::turn).fold(0.0, f64::max);
                let now = even_pressure(&m, ball, t);
                m.tuning = without_lift();
                let before = even_pressure(&m, ball, t);
                println!(
                    "{} {n} in 90° ({turn:.0}° in one) R/t {ratio}: stress {:.2} % (95 %: {:.2}), \
                     movement {:.2} %; without the lift {:.2} ({:.2}), {:.2}",
                    if ball { "ball" } else { "tube" },
                    100.0 * now.worst,
                    100.0 * now.most,
                    100.0 * now.moved,
                    100.0 * before.worst,
                    100.0 * before.most,
                    100.0 * before.moved,
                );
                let (stress, moved) = match (ball, n) {
                    (false, 4) => (0.0005, 0.03),
                    (false, _) => (0.0002, 0.001),
                    (true, 4) => (0.02, 0.05),
                    (true, _) => (0.005, 0.008),
                };
                assert!(now.worst < stress && now.moved < moved);
                assert!(now.worst < before.worst + 1e-4 && now.moved < before.moved + 1e-4);
            }
        }
    }
}

/// Why the middles are lifted. The surface through the six nodes runs δ inside the true tube
/// (up to about R θ⁴/512 for an element over the angle θ), more in long elements than in short
/// ones. The hoop force N = p R then acts off the true circle and bends the tube with M = N δ.
/// For the part δₖ cos kφ of δ, the ring equation D (w'' + w)/R² = −M (φ-derivatives, bending
/// without stretching) gives
///
/// ```text
///   wₖ = p R³ δₖ / (D (1 − k²)),    D = E t³ / 12 (1 − ν²)
/// ```
///
/// This, from the nodes alone, must be the wrong movement of the elements without the lift.
#[test]
fn the_shape_between_the_nodes_bends_a_tube() {
    let (r, e, nu) = (100.0, 210_000.0, 0.3);
    for (n, ratio, near) in [(8, 100.0, 0.1), (8, 1000.0, 0.1), (4, 100.0, 0.3)] {
        let t = r / ratio;
        let mut m = meshed(false, n, true, t);
        // δₖ, k = 2, 4, … (the symmetry of a quarter), as means over the surface.
        let mut parts = [0.0; 8];
        let mut size = 0.0;
        for nodes in &m.tris {
            for (l, w) in tri_rule_degree4() {
                let (h, dh) = shape_2d(6, l);
                let sum = |f: &dyn Fn(usize) -> f64| -> Point {
                    std::array::from_fn(|c| (0..6).map(|i| f(i) * m.nodes[nodes[i]][c]).sum())
                };
                let x = sum(&|i| h[i]);
                let w = w * norm(cross(sum(&|i| dh[i][0]), sum(&|i| dh[i][1])));
                size += w;
                let (off, angle) = (x[0].hypot(x[1]) - r, x[1].atan2(x[0]));
                for (i, part) in parts.iter_mut().enumerate() {
                    *part += 2.0 * w * off * (2.0 * (i + 1) as f64 * angle).cos();
                }
            }
        }
        let d = e * t.powi(3) / (12.0 * (1.0 - nu * nu));
        let by_hand: f64 = (parts.iter().enumerate())
            .map(|(i, part)| {
                let k = 2.0 * (i + 1) as f64;
                r.powi(3) * part / size / (d * (1.0 - k * k))
            })
            .sum();
        let lifted = even_pressure(&m, false, t).bulge;
        m.tuning = without_lift();
        let plain = even_pressure(&m, false, t).bulge;
        println!(
            "tube {n} in 90°, R/t {ratio}: wrong movement at φ = 0 by hand {by_hand:.3e} mm, \
             elements {plain:.3e}, with the lift {lifted:.3e}"
        );
        assert!((plain / by_hand - 1.0).abs() < near);
        assert!(lifted.abs() < 0.015 * plain.abs());
    }
}

/// The lift with directions that are not quite the normals of the true surface, each off by up
/// to 0.001 or 0.01 on its own, or that are the means of the elements' own normals. It must
/// never do harm against the same element without it, and on thin tubes keep most of its gain.
#[test]
fn directions_that_are_not_quite_the_normals() {
    for ball in [false, true] {
        for n in [4, 8] {
            for ratio in [30.0, 100.0, 1000.0] {
                let t = 100.0 / ratio;
                let mut text = String::new();
                for (what, tilt) in [
                    ("exact", 0.0_f64),
                    ("0.001 off", 1e-3),
                    ("0.01 off", 1e-2),
                    ("means", -1.0),
                ] {
                    let mut m = meshed(ball, n, true, t);
                    if tilt < 0.0 {
                        m.dirs = directions(&m.nodes, &m.tris, 50.0).unwrap();
                    }
                    m.tilt(tilt.max(0.0));
                    let now = even_pressure(&m, ball, t);
                    m.tuning = without_lift();
                    let plain = even_pressure(&m, ball, t);
                    text += &format!(
                        " | {what}: {:.2} {:.2} (without {:.2} {:.2})",
                        100.0 * now.worst,
                        100.0 * now.moved,
                        100.0 * plain.worst,
                        100.0 * plain.moved
                    );
                    assert!(now.worst < 1.05 * plain.worst + 1e-4, "{text}");
                    assert!(now.moved < 1.05 * plain.moved + 1e-4, "{text}");
                    if !ball && ratio >= 100.0 {
                        assert!(now.moved < 0.35 * plain.moved, "{text}");
                    }
                }
                println!(
                    "{} {n} in 90° R/t {ratio}, stress and movement in %{text}",
                    if ball { "ball" } else { "tube" },
                );
            }
        }
    }
}

/// Nodes on edges need not be at the middle of the arc: here they are moved along it by a share
/// of the edge's length. This stretches the element unevenly, which costs some accuracy whatever
/// the lift does; the lift must not add much to it.
#[test]
fn middles_that_are_not_in_the_middle() {
    for ratio in [30.0, 100.0, 1000.0] {
        let t = 100.0 / ratio;
        for share in [0.01, 0.03, 0.1] {
            let mut m = meshed(false, 8, true, t);
            let mut noise = Noise(9);
            let mut moved = HashMap::new();
            for nodes in m.tris.clone() {
                for (e, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                    let i = nodes[3 + e];
                    let along = sub(m.nodes[nodes[b]], m.nodes[nodes[a]]);
                    moved.entry(i).or_insert_with(|| {
                        let x = add_scaled(m.nodes[i], share * noise.next(), along);
                        let r = x[0].hypot(x[1]);
                        [100.0 * x[0] / r, 100.0 * x[1] / r, x[2]]
                    });
                }
            }
            for (i, x) in moved {
                m.nodes[i] = x;
            }
            for (nodes, dirs) in m.tris.iter().zip(&mut m.dirs) {
                for (&i, v) in nodes.iter().zip(dirs) {
                    *v = [m.nodes[i][0] / 100.0, m.nodes[i][1] / 100.0, 0.0];
                }
            }
            let now = even_pressure(&m, false, t);
            m.tuning = without_lift();
            let before = even_pressure(&m, false, t);
            println!(
                "tube 8 in 90° R/t {ratio}, middles off by up to {share}: stress {:.2} %, movement \
                 {:.2} %; without the lift {:.2}, {:.2}",
                100.0 * now.worst,
                100.0 * now.moved,
                100.0 * before.worst,
                100.0 * before.moved
            );
            assert!(now.worst < 1.1 * before.worst);
            assert!(now.moved < 1.1 * before.moved);
        }
    }
}

/// Three nodes: the stress error of thin curved sheets under even pressure goes with the rise of
/// the true surface above the flat elements, in thicknesses, and is within the 3 % of the
/// fine band (95 % of the nodes) if [`Shell::rise`] is at most 0.03. No claim for the
/// movement of tubes: it is far off.
#[test]
fn three_nodes_need_flat_enough_elements() {
    for ball in [false, true] {
        for n in [4, 8] {
            for ratio in [3.0, 10.0, 30.0, 100.0, 300.0] {
                let t = 100.0 / ratio;
                let m = meshed(ball, n, false, t);
                let shells = m.elements(&iso(1000.0, 0.3));
                let rise = shells.iter().map(Shell::rise).fold(0.0, f64::max);
                let got = even_pressure(&m, ball, t);
                println!(
                    "3 nodes, {} {} in 90° R/t {ratio}: rise {rise:.3}, stress {:.2} % (95 %: \
                     {:.2}), movement {:.2} %",
                    if ball { "ball" } else { "tube" },
                    2 * n,
                    100.0 * got.worst,
                    100.0 * got.most,
                    100.0 * got.moved
                );
                if rise < 0.03 {
                    assert!(got.most < 0.03);
                }
            }
        }
    }
}

// ------------------------------------------------------------------------ other shapes

/// Curved sheets whose curvature is not that of a tube or ball. All are closed by symmetry
/// but for the wide and narrow end of the cone, which its pull holds; see [`inside_pressure`].
#[derive(Debug, Clone, Copy)]
enum Curve {
    /// From radius 100 to 50 over a height of 100.
    Cone,
    /// An elliptic tube, half axes 100 and 70: it bends, and not just by mistake.
    Ellipse,
    /// Half of the ball squeezed to 0.5 along its axis, as the end of a tank.
    Head,
    /// A bend of 90°, radius 200, of a tube of radius 50: a saddle on the inside.
    Bend,
}

fn curve(shape: Curve, n: usize, distortion: f64, t: f64) -> (Model, Held) {
    let mut m = Model {
        halfway: true,
        ..Model::default()
    };
    let mut held = Held::new();
    match shape {
        Curve::Cone => m.add((n, n), true, distortion, t, |p| {
            let (s, c) = (FRAC_PI_2 * p[0]).sin_cos();
            let r = 100.0 - 50.0 * p[1];
            let normal = unit([c, s, 0.5]).unwrap();
            ([r * c, r * s, 100.0 * p[1]], normal)
        }),
        Curve::Ellipse => m.add((n, n), true, distortion, t, |p| {
            let (s, c) = (FRAC_PI_2 * p[0]).sin_cos();
            let normal = unit([c / 100.0, s / 70.0, 0.0]).unwrap();
            ([100.0 * c, 70.0 * s, 60.0 * p[1]], normal)
        }),
        Curve::Head => {
            for axis in 0..3 {
                m.add((n, n), true, distortion, t, |p| {
                    let mut v = [0.0; 3];
                    v[axis] = 1.0;
                    for c in 0..2 {
                        v[(axis + 1 + c) % 3] = (PI / 4.0 * p[c]).tan();
                    }
                    let v = unit(v).unwrap();
                    let normal = unit([v[0], v[1], 2.0 * v[2]]).unwrap();
                    ([100.0 * v[0], 100.0 * v[1], 50.0 * v[2]], normal)
                });
            }
        }
        Curve::Bend => m.add((2 * n, 2 * n), true, distortion, t, |p| {
            let (s, c) = (FRAC_PI_2 * p[0]).sin_cos();
            let (sv, cv) = (PI * p[1]).sin_cos();
            let r = 200.0 + 50.0 * cv;
            ([r * c, r * s, 50.0 * sv], [cv * c, cv * s, sv])
        }),
    }
    m.mirror(&mut held, 0);
    m.mirror(&mut held, 1);
    match shape {
        Curve::Cone => m.hold(&mut held, |x| x[2] < 1e-9, &[2]),
        Curve::Ellipse => m.hold(&mut held, |x| x[2] < 1e-9 || x[2] > 60.0 - 1e-9, &[2, 3, 4]),
        Curve::Head | Curve::Bend => m.mirror(&mut held, 2),
    }
    (m, held)
}

/// Pressure 1 from inside. The ends of the cone get the pull along its lines that the pressure
/// makes in a whole cone, N = p r/(2 cos α) with tan α = 0.5, from the balance of the part above.
fn inside_pressure(m: &Model, shells: &[Shell], shape: Curve) -> Vec<f64> {
    let mut f = m.load(shells, |s| s.pressure(Side::Middle, |_| -1.0));
    if !matches!(shape, Curve::Cone) {
        return f;
    }
    let (sin, cos) = 0.5_f64.atan().sin_cos();
    for (e, s) in shells.iter().enumerate() {
        for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
            for (z, up) in [(0.0, -1.0), (100.0, 1.0)] {
                let on = |i: usize| (m.nodes[m.tris[e][i]][2] - z).abs() < 1e-9;
                if on(a) && on(b) {
                    let pull = |x: Point| {
                        let n = up * x[0].hypot(x[1]) / (2.0 * cos);
                        let out = unit([x[0], x[1], 0.0]).unwrap();
                        [-n * sin * out[0], -n * sin * out[1], n * cos]
                    };
                    m.put(&mut f, e, &s.edge_load(k, pull, |_| [0.0; 3]).unwrap());
                }
            }
        }
    }
    f
}

/// Cones, elliptic tubes, squeezed balls and bends (a saddle inside), against the same with
/// 32 elements in 90°: here other errors rule, and the lift must not add to them. Largest
/// error of the movement against the largest movement, at the nodes the meshes share.
#[test]
fn the_lift_on_other_shapes() {
    for shape in [Curve::Cone, Curve::Ellipse, Curve::Head, Curve::Bend] {
        for ratio in [100.0, 1000.0] {
            let t = 100.0 / ratio;
            let solve = |(m, held): &(Model, Held)| {
                let shells = m.elements(&iso(210_000.0, 0.3));
                m.solve(&shells, &inside_pressure(m, &shells, shape), held)
            };
            let round = if matches!(shape, Curve::Bend) { 8 } else { 24 };
            let fine = curve(shape, round, 0.0, t);
            let want = solve(&fine);
            let error = |tilt: f64, lift: bool| {
                let mut coarse = curve(shape, 8, 0.25, t);
                coarse.0.tilt(tilt);
                if !lift {
                    coarse.0.tuning = without_lift();
                }
                let got = solve(&coarse);
                let (mut worst, mut size) = (0.0_f64, 0.0_f64);
                for (i, x) in coarse.0.nodes.iter().enumerate() {
                    let j = fine.0.near(*x);
                    if norm(sub(fine.0.nodes[j], *x)) < 1e-6 {
                        let [a, b] = [got.at(i), want.at(j)].map(|u| [u[0], u[1], u[2]]);
                        worst = worst.max(norm(sub(a, b)));
                        size = size.max(norm(b));
                    }
                }
                worst / size
            };
            let mut text = String::new();
            for tilt in [0.0, 0.001, 0.01] {
                let (now, plain) = (error(tilt, true), error(tilt, false));
                text += &format!(" | {tilt} off: {:.2} ({:.2})", 100.0 * now, 100.0 * plain);
                assert!(now < 1.05 * plain + 1e-3, "{shape:?} {ratio}{text}");
            }
            println!("{shape:?} 100/t {ratio}, movement in % with (without) the lift{text}");
        }
    }
}

/// Loads on curved, uneven, lifted elements have the force and moment of the load on the true
/// tube (by hand: a quarter of radius ρ and length l has the area πρl/2 and its centre at
/// 2ρ/π in x and y), and the reactions balance them to round-off, with the nodes on any side.
#[test]
fn loads_and_reactions_on_curved_elements() {
    let (r, t, l) = (100.0, 8.0, 60.0);
    for place in [Place::Middle, Place::Top, Place::Bottom] {
        let off = match place {
            Place::Middle => 0.0,
            Place::Top => t / 2.0,
            Place::Bottom => -t / 2.0,
        };
        for lift in [true, false] {
            let mut m = Model::one((4, 3), true, 0.25, t, |p| {
                round_z(r + off, FRAC_PI_2 * p[0], l * p[1])
            });
            m.place = Some(place);
            if !lift {
                m.tuning = without_lift();
            }
            let shells = m.elements(&iso(210_000.0, 0.3));
            let q = [3.0, -1.0, 2.0];
            // The force q over an area (or volume, or length) `size` whose centre is at `at`.
            let total = |size: f64, at: Point| {
                let turn = cross(at, q);
                std::array::from_fn(|c| size * if c < 3 { q[c] } else { turn[c - 3] })
            };
            let ring = |rho: f64, z: f64| [2.0 * rho / PI, 2.0 * rho / PI, z];
            let mut cases: Vec<(&str, Vec<f64>, [f64; 6])> = Vec::new();
            for (side, rho) in [
                (Side::Top, r + t / 2.0),
                (Side::Middle, r),
                (Side::Bottom, r - t / 2.0),
            ] {
                // Outwards; ∫ cos φ ρ dφ = ρ. At the height l/2, and through the axis.
                let f = 2.0 * rho * l;
                let want = [f, f, 0.0, -f * l / 2.0, f * l / 2.0, 0.0];
                let push = m.load(&shells, |s| s.pressure(side, |_| -2.0));
                cases.push(("pressure", push, want));
                let push = m.load(&shells, |s| s.surface_force(side, |_| q));
                let area = PI / 2.0 * rho * l;
                cases.push(("area", push, total(area, ring(rho, l / 2.0))));
            }
            let (a, b) = (r - t / 2.0, r + t / 2.0);
            // ∫ ρ² dρ over ∫ ρ dρ is the mean ρ of the volume.
            let mean = 2.0 / 3.0 * (b.powi(3) - a.powi(3)) / (b * b - a * a);
            let volume = PI / 4.0 * (b * b - a * a) * l;
            let push = m.load(&shells, |s| s.body_force(|_| q));
            cases.push(("volume", push, total(volume, ring(mean, l / 2.0))));
            let push = m.edge_load(&shells, 0, |x| x[2] > l - 1e-9, q, [5.0, -4.0, 7.0]);
            let long = PI / 2.0 * r;
            let mut want = total(long, ring(r, l));
            for (w, m) in want[3..].iter_mut().zip([5.0, -4.0, 7.0]) {
                *w += long * m;
            }
            cases.push(("edge", push, want));
            let mut held = Held::new();
            m.hold(&mut held, |x| x[2] < 1e-9, &ALL);
            let (mut shape, mut balance) = (0.0_f64, 0.0_f64);
            for (what, push, want) in &cases {
                let got = sum(&m.nodes, push);
                // Moments against the force times the radius.
                let size = sized(&want[..3]);
                let error = |a: [f64; 6], b: [f64; 6]| {
                    let part = |c: usize| (a[c] - b[c]).abs() / if c < 3 { 1.0 } else { r };
                    (0..6).map(part).fold(0.0, f64::max) / size
                };
                shape = shape.max(error(got, *want));
                let back = sum(&m.nodes, &m.solve(&shells, push, &held).reactions);
                balance = balance.max(error(got, back.map(|v| -v)));
                assert!(balance < 1e-9, "{what}: {got:?} {back:?}");
            }
            println!(
                "loads on a tube, nodes {place:?}, lift {lift}: total off by {shape:.1e}, \
                 reactions by {balance:.1e}"
            );
            assert!(shape < 1e-4);
        }
    }
}

/// Elements that share a node but lift it by different amounts: at the rim of a tank with a
/// flat lid the wall is lifted and the lid is not; at a step in thickness, flush inside, the
/// two middle surfaces have different radii. The lift changes little there, much less than
/// the mesh does.
#[test]
fn elements_that_lift_a_shared_node_differently() {
    let e = iso(210_000.0, 0.3);
    // Movement of the wall half-way up and of the lid's middle, bending moment of the wall at
    // the rim. n elements in 90°.
    let tank = |n: usize, t: f64, lift: bool| {
        let mut m = Model {
            halfway: true,
            ..Model::default()
        };
        m.add((n, n), true, 0.0, t, |p| {
            round_z(100.0, FRAC_PI_2 * p[0], 100.0 * p[1])
        });
        add_disc(&mut m, n / 2, true, 0.0, (100.0, 10.0, 100.0));
        if !lift {
            m.tuning = without_lift();
        }
        let shells = m.elements(&e);
        let mut held = Held::new();
        for axis in 0..3 {
            m.mirror(&mut held, axis);
        }
        let f = m.load(&shells, |s| s.pressure(Side::Middle, |_| -1.0));
        let got = m.solve(&shells, &f, &held);
        let rim = m.near([100.0, 0.0, 100.0]);
        [
            got.at(m.near([100.0, 0.0, 50.0]))[0],
            got.at(m.near([0.0, 0.0, 100.0]))[2],
            m.mean_at((&shells, &got.u), rim, 0, |r| r.moment[2]),
        ]
    };
    // Movement and bending moment at a step from t = 2 to 1.
    let step = |n: usize, _: f64, lift: bool| {
        let mut m = Model {
            place: Some(Place::Bottom),
            ..Model::default()
        };
        for (low, t) in [(0.0, 2.0), (50.0, 1.0)] {
            m.add((n, n), true, 0.0, t, |p| {
                round_z(100.0, FRAC_PI_2 * p[0], low + 50.0 * p[1])
            });
        }
        if !lift {
            m.tuning = without_lift();
        }
        let shells = m.elements(&e);
        let mut held = Held::new();
        m.mirror(&mut held, 0);
        m.mirror(&mut held, 1);
        let ends = |x: Point| x[2] < 1e-9 || x[2] > 100.0 - 1e-9;
        m.hold(&mut held, ends, &[2, 3, 4]);
        let f = m.load(&shells, |s| s.pressure(Side::Bottom, |_| -1.0));
        let got = m.solve(&shells, &f, &held);
        let at = m.near([100.0, 0.0, 50.0]);
        [
            got.at(at)[0],
            got.at(at)[4],
            m.mean_at((&shells, &got.u), at, 0, |r| r.moment[2]),
        ]
    };
    type Run<'a> = &'a dyn Fn(usize, f64, bool) -> [f64; 3];
    let cases: [(&str, f64, Run); 3] = [
        ("lid 10, wall 10", 10.0, &tank),
        ("lid 10, wall 1", 1.0, &tank),
        ("step 2 to 1", 0.0, &step),
    ];
    for (what, t, run) in cases {
        for (n, limit) in [(4, 1e-3), (8, 1.5e-4)] {
            let (now, plain, finer) = (run(n, t, true), run(n, t, false), run(4 * n, t, true));
            let change = |other: [f64; 3]| -> [f64; 3] {
                std::array::from_fn(|i| (other[i] / now[i] - 1.0).abs())
            };
            println!(
                "{what}, {n} in 90°: the lift changes {:.5?}, a mesh four times as fine {:.5?}",
                change(plain),
                change(finer)
            );
            assert!(
                change(plain).into_iter().all(|c| c < limit),
                "{:?}",
                change(plain)
            );
        }
    }
}

/// The limits (in %) of [`check`] for the finest mesh of every case: about 1.6 times the error
/// measured when the element was made, or the limit that was there before if that is smaller; for
/// round-off at least 0.001 %. A name with ± holds for that mesh only, one without it for all. They are there to notice changes; what a user can
/// count on is in the notes of the module `shell`. Three nodes on thin tubes under pressure are
/// far off, and here to show it.
const LIMITS: &[(&str, f64)] = &[
    ("L fold t 0.4 3 nodes forces", 0.011),
    ("L fold t 0.4 3 nodes movements", 0.029),
    ("L fold t 0.4 6 nodes forces", 0.001),
    ("L fold t 0.4 6 nodes movements", 0.001),
    ("L fold t 4 3 nodes forces", 0.0076),
    ("L fold t 4 3 nodes movements", 0.026),
    ("L fold t 4 6 nodes forces", 0.001),
    ("L fold t 4 6 nodes movements", 0.001),
    ("LE3 ux at A 3 nodes", 0.54),
    ("LE3 ux at A 6 nodes", 0.17),
    ("LE5 sxx at A 3 nodes", 3.0),
    ("LE5 sxx at A 6 nodes", 3.0),
    ("Scordelis-Lo roof 3 nodes", 1.5),
    ("Scordelis-Lo roof 6 nodes", 0.07),
    ("T joint t 0.4 3 nodes forces", 0.013),
    ("T joint t 0.4 3 nodes movements", 0.029),
    ("T joint t 0.4 6 nodes forces", 0.001),
    ("T joint t 0.4 6 nodes movements", 0.001),
    ("T joint t 4 3 nodes forces", 0.0092),
    ("T joint t 4 3 nodes movements", 0.027),
    ("T joint t 4 6 nodes forces", 0.001),
    ("T joint t 4 6 nodes movements", 0.001),
    ("curved beam along 0 3 nodes", 25.0),
    ("curved beam along 0 6 nodes", 0.072),
    ("curved beam along 2 3 nodes", 2.4),
    ("curved beam along 2 6 nodes", 0.83),
    ("curved strip R/t 10 3 nodes turn", 0.086),
    ("curved strip R/t 10 6 nodes top", 0.003),
    ("curved strip R/t 10 6 nodes turn", 0.003),
    ("curved strip R/t 10 ±0 3 nodes top", 0.043),
    ("curved strip R/t 10 ±0.3 3 nodes top", 0.023),
    ("curved strip R/t 100 3 nodes top", 0.065),
    ("curved strip R/t 100 6 nodes turn", 0.003),
    ("curved strip R/t 100 ±0 3 nodes turn", 0.076),
    ("curved strip R/t 100 ±0 6 nodes top", 0.0063),
    ("curved strip R/t 100 ±0.3 3 nodes turn", 0.0042),
    ("curved strip R/t 100 ±0.3 6 nodes top", 0.14),
    ("curved strip R/t 1000 6 nodes turn", 0.003),
    ("curved strip R/t 1000 ±0 3 nodes top", 0.043),
    ("curved strip R/t 1000 ±0 3 nodes turn", 0.076),
    ("curved strip R/t 1000 ±0 6 nodes top", 0.042),
    ("curved strip R/t 1000 ±0.3 3 nodes top", 0.2),
    ("curved strip R/t 1000 ±0.3 3 nodes turn", 3.6),
    ("curved strip R/t 1000 ±0.3 6 nodes top", 0.19),
    ("curved strip R/t 10000 6 nodes turn", 0.0074),
    ("curved strip R/t 10000 ±0 3 nodes top", 0.044),
    ("curved strip R/t 10000 ±0 3 nodes turn", 0.076),
    ("curved strip R/t 10000 ±0 6 nodes top", 0.15),
    ("curved strip R/t 10000 ±0.3 3 nodes top", 5.8),
    ("curved strip R/t 10000 ±0.3 3 nodes turn", 20.0),
    ("curved strip R/t 10000 ±0.3 6 nodes top", 0.5),
    ("curved strip R/t 3 3 nodes turn", 0.095),
    ("curved strip R/t 3 6 nodes turn", 0.006),
    ("curved strip R/t 3 ±0 3 nodes top", 0.052),
    ("curved strip R/t 3 ±0 6 nodes top", 0.0088),
    ("curved strip R/t 3 ±0.3 3 nodes top", 0.015),
    ("curved strip R/t 3 ±0.3 6 nodes top", 0.02),
    ("curved strip R/t 5 3 nodes turn", 0.088),
    ("curved strip R/t 5 6 nodes turn", 0.003),
    ("curved strip R/t 5 ±0 3 nodes top", 0.044),
    ("curved strip R/t 5 ±0 6 nodes top", 0.003),
    ("curved strip R/t 5 ±0.3 3 nodes top", 0.0036),
    ("curved strip R/t 5 ±0.3 6 nodes top", 0.011),
    ("disc clamped d/t 10 3 nodes M middle", 0.14),
    ("disc clamped d/t 10 3 nodes M rim", 6.0),
    ("disc clamped d/t 10 3 nodes Q rim", 3.0),
    ("disc clamped d/t 10 3 nodes w", 0.19),
    ("disc clamped d/t 10 6 nodes M middle", 0.62),
    ("disc clamped d/t 10 6 nodes Q rim", 0.032),
    ("disc clamped d/t 10 6 nodes w", 0.003),
    ("disc clamped d/t 10 ±0 6 nodes M rim", 0.003),
    ("disc clamped d/t 10 ±0.25 6 nodes M rim", 0.0077),
    ("disc clamped d/t 100 3 nodes M middle", 0.15),
    ("disc clamped d/t 100 3 nodes M rim", 6.0),
    ("disc clamped d/t 100 3 nodes Q rim", 13.0),
    ("disc clamped d/t 100 3 nodes w", 0.24),
    ("disc clamped d/t 100 6 nodes M middle", 0.69),
    ("disc clamped d/t 100 6 nodes M rim", 0.069),
    ("disc clamped d/t 100 6 nodes Q rim", 1.3),
    ("disc clamped d/t 100 6 nodes w", 0.003),
    ("disc clamped d/t 1000 3 nodes M middle", 0.14),
    ("disc clamped d/t 1000 3 nodes M rim", 6.0),
    ("disc clamped d/t 1000 3 nodes Q rim", 25.0),
    ("disc clamped d/t 1000 3 nodes w", 0.25),
    ("disc clamped d/t 1000 6 nodes M middle", 0.93),
    ("disc clamped d/t 1000 6 nodes M rim", 0.31),
    ("disc clamped d/t 1000 6 nodes Q rim", 3.9),
    ("disc clamped d/t 1000 6 nodes w", 0.003),
    ("disc clamped d/t 10000 3 nodes M middle", 0.14),
    ("disc clamped d/t 10000 3 nodes M rim", 6.0),
    ("disc clamped d/t 10000 3 nodes Q rim", 25.0),
    ("disc clamped d/t 10000 3 nodes w", 0.26),
    ("disc clamped d/t 10000 6 nodes M middle", 0.94),
    ("disc clamped d/t 10000 6 nodes M rim", 0.32),
    ("disc clamped d/t 10000 6 nodes Q rim", 4.0),
    ("disc clamped d/t 10000 6 nodes w", 0.003),
    ("disc clamped d/t 3 3 nodes M middle", 0.14),
    ("disc clamped d/t 3 3 nodes M rim", 6.0),
    ("disc clamped d/t 3 3 nodes Q rim", 2.5),
    ("disc clamped d/t 3 3 nodes w", 0.034),
    ("disc clamped d/t 3 6 nodes M middle", 0.62),
    ("disc clamped d/t 3 6 nodes M rim", 0.0045),
    ("disc clamped d/t 3 6 nodes Q rim", 0.054),
    ("disc clamped d/t 3 6 nodes w", 0.0031),
    ("disc supported d/t 10 3 nodes M middle", 0.098),
    ("disc supported d/t 10 3 nodes M rim", 3.8),
    ("disc supported d/t 10 3 nodes Q rim", 2.1),
    ("disc supported d/t 10 3 nodes w", 0.11),
    ("disc supported d/t 10 6 nodes M middle", 0.25),
    ("disc supported d/t 10 6 nodes M rim", 0.27),
    ("disc supported d/t 10 6 nodes Q rim", 0.072),
    ("disc supported d/t 10 6 nodes w", 0.003),
    ("disc supported d/t 100 3 nodes M middle", 0.099),
    ("disc supported d/t 100 3 nodes M rim", 3.8),
    ("disc supported d/t 100 3 nodes w", 0.12),
    ("disc supported d/t 100 6 nodes M middle", 0.3),
    ("disc supported d/t 100 6 nodes M rim", 0.23),
    ("disc supported d/t 100 6 nodes Q rim", 1.5),
    ("disc supported d/t 100 6 nodes w", 0.003),
    ("disc supported d/t 100 ±0 3 nodes Q rim", 2.0),
    ("disc supported d/t 100 ±0.25 3 nodes Q rim", 0.62),
    ("disc supported d/t 1000 3 nodes M middle", 0.094),
    ("disc supported d/t 1000 3 nodes M rim", 3.8),
    ("disc supported d/t 1000 3 nodes w", 0.12),
    ("disc supported d/t 1000 6 nodes M middle", 0.44),
    ("disc supported d/t 1000 6 nodes Q rim", 2.2),
    ("disc supported d/t 1000 6 nodes w", 0.003),
    ("disc supported d/t 1000 ±0 3 nodes Q rim", 4.4),
    ("disc supported d/t 1000 ±0 6 nodes M rim", 0.074),
    ("disc supported d/t 1000 ±0.25 3 nodes Q rim", 1.9),
    ("disc supported d/t 1000 ±0.25 6 nodes M rim", 0.033),
    ("disc supported d/t 10000 3 nodes M middle", 0.094),
    ("disc supported d/t 10000 3 nodes M rim", 3.8),
    ("disc supported d/t 10000 3 nodes w", 0.12),
    ("disc supported d/t 10000 6 nodes M middle", 0.45),
    ("disc supported d/t 10000 6 nodes M rim", 0.5),
    ("disc supported d/t 10000 6 nodes Q rim", 8.0),
    ("disc supported d/t 10000 6 nodes w", 0.003),
    ("disc supported d/t 10000 ±0 3 nodes Q rim", 4.5),
    ("disc supported d/t 10000 ±0.25 3 nodes Q rim", 1.9),
    ("disc supported d/t 3 3 nodes M middle", 0.098),
    ("disc supported d/t 3 3 nodes M rim", 3.8),
    ("disc supported d/t 3 3 nodes Q rim", 2.4),
    ("disc supported d/t 3 3 nodes w", 0.052),
    ("disc supported d/t 3 6 nodes M middle", 0.25),
    ("disc supported d/t 3 6 nodes M rim", 0.27),
    ("disc supported d/t 3 6 nodes Q rim", 0.048),
    ("disc supported d/t 3 6 nodes w", 0.003),
    ("half ball R/t 10 ±0 3 nodes", 1.0),
    ("half ball R/t 10 ±0 6 nodes", 0.12),
    ("half ball R/t 10 ±0.25 3 nodes", 1.1),
    ("half ball R/t 10 ±0.25 6 nodes", 0.052),
    ("half ball R/t 100 6 nodes", 0.68),
    ("half ball R/t 100 ±0 3 nodes", 1.0),
    ("half ball R/t 100 ±0.25 3 nodes", 1.5),
    ("half ball R/t 1000 6 nodes", 0.97),
    ("half ball R/t 1000 ±0 3 nodes", 0.91),
    ("half ball R/t 1000 ±0.25 3 nodes", 6.3),
    ("half ball R/t 10000 ±0 3 nodes", 0.33),
    ("half ball R/t 10000 ±0 6 nodes", 0.22),
    ("half ball R/t 10000 ±0.25 3 nodes", 15.0),
    ("half ball R/t 10000 ±0.25 6 nodes", 5.0),
    ("half ball R/t 250 6 nodes", 0.71),
    ("half ball R/t 250 ±0 3 nodes", 1.0),
    ("half ball R/t 250 ±0.25 3 nodes", 1.5),
    ("pinched cylinder 3 nodes", 6.0),
    ("pinched cylinder 6 nodes", 3.0),
    ("square clamped a/t 1000 6 nodes", 0.04),
    ("square clamped a/t 1000 ±0 3 nodes", 0.27),
    ("square clamped a/t 1000 ±0.3 3 nodes", 0.49),
    ("square clamped a/t 10000 6 nodes", 0.044),
    ("square clamped a/t 10000 ±0 3 nodes", 0.28),
    ("square clamped a/t 10000 ±0.3 3 nodes", 0.5),
    ("square supported a/t 10 3 nodes", 0.36),
    ("square supported a/t 10 6 nodes", 0.0044),
    ("square supported a/t 1000 3 nodes", 0.44),
    ("square supported a/t 1000 6 nodes", 0.008),
    ("square supported a/t 3 3 nodes", 0.098),
    ("square supported a/t 3 6 nodes", 0.0037),
    ("strip end force l/t 10 3 nodes", 0.036),
    ("strip end force l/t 10 6 nodes", 0.003),
    ("strip end force l/t 1000 3 nodes", 0.04),
    ("strip end force l/t 1000 6 nodes", 0.003),
    ("strip end force l/t 3 3 nodes", 0.033),
    ("strip end force l/t 3 6 nodes", 0.003),
    ("strip pressure l/t 10 3 nodes", 0.015),
    ("strip pressure l/t 10 6 nodes", 0.003),
    ("strip pressure l/t 1000 6 nodes", 0.003),
    ("strip pressure l/t 1000 ±0 3 nodes", 0.011),
    ("strip pressure l/t 1000 ±0.3 3 nodes", 0.022),
    ("strip pressure l/t 3 3 nodes", 0.012),
    ("strip pressure l/t 3 6 nodes", 0.003),
    ("strip step l/t 10 3 nodes", 0.073),
    ("strip step l/t 10 6 nodes", 0.003),
    ("strip step l/t 1000 3 nodes", 0.073),
    ("strip step l/t 1000 6 nodes", 0.003),
    ("strip step l/t 3 3 nodes", 0.069),
    ("strip step l/t 3 6 nodes", 0.003),
    ("tube R/t 10 3 nodes, worst of all", 4.9),
    ("tube R/t 10 6 nodes, worst of all", 0.96),
    ("tube R/t 100 ±0 3 nodes, worst of all", 21.0),
    ("tube R/t 100 ±0 6 nodes, worst of all", 0.29),
    ("tube R/t 100 ±0.25 3 nodes, worst of all", 120.0),
    ("tube R/t 100 ±0.25 6 nodes, worst of all", 0.82),
    ("tube R/t 1000 ±0 3 nodes, worst of all", 160.0),
    ("tube R/t 1000 ±0 6 nodes, worst of all", 0.29),
    ("tube R/t 1000 ±0.25 3 nodes, worst of all", 4400.0),
    ("tube R/t 1000 ±0.25 6 nodes, worst of all", 2.0),
    ("tube R/t 3 3 nodes, worst of all", 1.8),
    ("tube R/t 3 6 nodes, worst of all", 1.0),
    ("twisted beam t 0.0032 along 1 6 nodes", 0.57),
    ("twisted beam t 0.0032 along 1 ±0 3 nodes", 0.99),
    ("twisted beam t 0.0032 along 1 ±0.25 3 nodes", 18.0),
    ("twisted beam t 0.0032 along 2 6 nodes", 2.4),
    ("twisted beam t 0.0032 along 2 ±0 3 nodes", 2.9),
    ("twisted beam t 0.0032 along 2 ±0.25 3 nodes", 22.0),
    ("twisted beam t 0.012 along 1 6 nodes", 0.003),
    ("twisted beam t 0.012 along 1 ±0 3 nodes", 0.17),
    ("twisted beam t 0.012 along 1 ±0.25 3 nodes", 1.9),
    ("twisted beam t 0.012 along 2 6 nodes", 1.2),
    ("twisted beam t 0.012 along 2 ±0 3 nodes", 1.3),
    ("twisted beam t 0.012 along 2 ±0.25 3 nodes", 2.0),
    ("twisted beam t 0.032 along 1 6 nodes", 0.048),
    ("twisted beam t 0.032 along 1 ±0 3 nodes", 0.13),
    ("twisted beam t 0.032 along 1 ±0.25 3 nodes", 0.4),
    ("twisted beam t 0.032 along 2 3 nodes", 1.3),
    ("twisted beam t 0.032 along 2 6 nodes", 0.97),
    ("twisted beam t 0.32 along 1 3 nodes", 3.5),
    ("twisted beam t 0.32 along 1 6 nodes", 0.36),
    ("twisted beam t 0.32 along 2 3 nodes", 0.75),
    ("twisted beam t 0.32 along 2 6 nodes", 0.31),
];
