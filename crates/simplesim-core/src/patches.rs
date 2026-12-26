//! Curved triangles and the nearest place on many of them: what the search for joints of sheets
//! (`simplesim_mesh`) and their calculation (`simplesim_solver`) both need (0.9.6, issue #366).
//!
//! A triangle has three corners and a node on each edge, in the order of `ShellMesh` (edges
//! (0,1), (1,2), (2,0)); a flat one has its middles halfway. The place (r, s) in it has the
//! weights (1 − r − s, r, s) of the corners.
//!
//! A quadratic triangle whose nodes lie on a surface of radius R and that spans the angle θ is
//! within about R θ⁴/400 of it: 1e-5 R for 32 elements in a circle.

use crate::run::Point;

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn along(a: Point, s: f64, d: Point) -> Point {
    std::array::from_fn(|k| a[k] + s * d[k])
}

/// The corners of a triangle at the ends of each edge.
const EDGES: [[usize; 2]; 3] = [[0, 1], [1, 2], [2, 0]];
/// (r, s) of the corners.
const CORNERS: [[f64; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];

/// A triangle with a node on each edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Patch {
    /// The corners, then the nodes on the edges (0,1), (1,2), (2,0).
    pub at: [Point; 6],
}

/// The place of a triangle that is nearest to a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Foot {
    /// Which triangle.
    pub patch: usize,
    /// (r, s) in it.
    pub rs: [f64; 2],
    /// Where (mm).
    pub at: Point,
    /// How far the point is from there (mm).
    pub distance: f64,
}

/// The six shape functions at (r, s), and their derivatives by r and s.
pub fn shape6([r, s]: [f64; 2]) -> ([f64; 6], [[f64; 2]; 6]) {
    let l = 1.0 - r - s;
    let value = [
        l * (2.0 * l - 1.0),
        r * (2.0 * r - 1.0),
        s * (2.0 * s - 1.0),
        4.0 * l * r,
        4.0 * r * s,
        4.0 * s * l,
    ];
    let c = 1.0 - 4.0 * l;
    let slope = [
        [c, c],
        [4.0 * r - 1.0, 0.0],
        [0.0, 4.0 * s - 1.0],
        [4.0 * (l - r), -4.0 * r],
        [4.0 * s, 4.0 * r],
        [-4.0 * s, 4.0 * (l - s)],
    ];
    (value, slope)
}

impl Patch {
    /// From three corners, or three corners and the nodes on the edges.
    pub fn new(nodes: &[Point]) -> Option<Self> {
        let mut at = [[0.0; 3]; 6];
        match nodes.len() {
            6 => at.copy_from_slice(nodes),
            3 => {
                at[..3].copy_from_slice(nodes);
                for (k, [a, b]) in EDGES.into_iter().enumerate() {
                    at[3 + k] = std::array::from_fn(|c| 0.5 * (nodes[a][c] + nodes[b][c]));
                }
            }
            _ => return None,
        }
        Some(Self { at })
    }

    /// The point at (r, s) and the derivatives there.
    pub fn point(&self, rs: [f64; 2]) -> (Point, [Point; 2]) {
        let (h, dh) = shape6(rs);
        let mut x = [0.0; 3];
        let mut d = [[0.0; 3]; 2];
        for i in 0..6 {
            for c in 0..3 {
                x[c] += h[i] * self.at[i][c];
                d[0][c] += dh[i][0] * self.at[i][c];
                d[1][c] += dh[i][1] * self.at[i][c];
            }
        }
        (x, d)
    }

    /// Values given at the nodes, at (r, s).
    pub fn between(values: &[Point; 6], rs: [f64; 2]) -> Point {
        let (h, _) = shape6(rs);
        std::array::from_fn(|c| (0..6).map(|i| h[i] * values[i][c]).sum())
    }

    /// The box around it: a quadratic triangle is inside the hull of its corners and of the points
    /// 2m − (a + b)/2 of its edges (its Bézier points).
    fn bounds(&self) -> (Point, Point) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for c in 0..3 {
            let edge = |k: usize| {
                let [a, b] = EDGES[k];
                2.0 * self.at[3 + k][c] - 0.5 * (self.at[a][c] + self.at[b][c])
            };
            for v in (0..3).map(|i| self.at[i][c]).chain((0..3).map(edge)) {
                lo[c] = lo[c].min(v);
                hi[c] = hi[c].max(v);
            }
        }
        (lo, hi)
    }

    /// The nearest place of an edge to `p`.
    fn on_edge(&self, edge: usize, p: Point) -> [f64; 2] {
        let [a, b] = EDGES[edge].map(|c| CORNERS[c]);
        let place = |t: f64| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        let way = [b[0] - a[0], b[1] - a[1]];
        let far = |t: f64| {
            let d = sub(p, self.point(place(t)).0);
            dot(d, d)
        };
        // Newton's method on half the squared distance, from the best of a few places.
        let mut best = (0.0, far(0.0));
        for i in 1..=4 {
            let t = f64::from(i) / 4.0;
            let d = far(t);
            if d < best.1 {
                best = (t, d);
            }
        }
        let mut t = best.0;
        for _ in 0..20 {
            let (x, d) = self.point(place(t));
            let slope: Point = std::array::from_fn(|c| way[0] * d[0][c] + way[1] * d[1][c]);
            let l = dot(slope, slope);
            if l.is_nan() || l <= 0.0 {
                break;
            }
            let next = (t + dot(sub(p, x), slope) / l).clamp(0.0, 1.0);
            let done = (next - t).abs() < 1e-14;
            t = next;
            if done {
                break;
            }
        }
        place(if far(t) <= best.1 { t } else { best.0 })
    }

    /// The place nearest to `p`: (r, s), the point and the distance.
    pub fn nearest(&self, p: Point) -> ([f64; 2], Point, f64) {
        let mut best = ([0.0; 2], [0.0; 3], f64::INFINITY);
        let mut offer = |rs: [f64; 2]| {
            let x = self.point(rs).0;
            let d = sub(p, x);
            let d = dot(d, d).sqrt();
            if d < best.2 {
                best = (rs, x, d);
            }
        };
        // Inside: Gauss and Newton, from the middle.
        let mut rs = [1.0 / 3.0; 2];
        for _ in 0..30 {
            let (x, [a, b]) = self.point(rs);
            let miss = sub(p, x);
            let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
            let det = aa * bb - ab * ab;
            if det.is_nan() || det <= 1e-14 * aa * bb {
                break;
            }
            let (u, v) = (dot(miss, a), dot(miss, b));
            let step = [(bb * u - ab * v) / det, (aa * v - ab * u) / det];
            rs = [rs[0] + step[0], rs[1] + step[1]];
            if !rs.iter().all(|v| v.abs() < 20.0) {
                break;
            }
            if step[0].abs() + step[1].abs() < 1e-14 {
                break;
            }
        }
        if rs[0] >= 0.0 && rs[1] >= 0.0 && rs[0] + rs[1] <= 1.0 {
            offer(rs);
        }
        (0..3).for_each(|k| offer(self.on_edge(k, p)));
        best
    }

    /// Where a line from `from` along `way` goes through it: (r, s) and the distance in lengths of
    /// `way`. Of several places the one that Newton's method finds from its middle.
    pub fn crossing(&self, from: Point, way: Point) -> Option<([f64; 2], f64)> {
        let mut rs = [1.0 / 3.0; 2];
        let mut t = 0.0;
        for _ in 0..30 {
            let (x, [a, b]) = self.point(rs);
            // x + a dr + b ds = from + (t + dt) way
            let miss = sub(along(from, t, way), x);
            let cross = |a: Point, b: Point| -> Point {
                [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ]
            };
            let n = cross(a, b);
            let det = dot(n, way);
            let size = dot(n, n).sqrt() * dot(way, way).sqrt();
            if det.is_nan() || det.abs() <= 1e-9 * size {
                return None;
            }
            let dt = -dot(n, miss) / det;
            let rest = along(miss, dt, way);
            let nn = dot(n, n);
            let step = [dot(cross(rest, b), n) / nn, dot(cross(a, rest), n) / nn];
            rs = [rs[0] + step[0], rs[1] + step[1]];
            t += dt;
            if !rs.iter().all(|v| v.abs() < 20.0) {
                return None;
            }
            if step[0].abs() + step[1].abs() < 1e-13 {
                let out = 1e-9;
                return (rs[0] >= -out && rs[1] >= -out && rs[0] + rs[1] <= 1.0 + out)
                    .then_some((rs, t));
            }
        }
        None
    }
}

/// A box in the tree: its own box, and either two boxes below it or some triangles.
#[derive(Debug, Clone)]
struct Branch {
    lo: Point,
    hi: Point,
    below: Result<[usize; 2], std::ops::Range<usize>>,
}

/// Many triangles, ready to be asked for the nearest one.
#[derive(Debug, Clone, Default)]
pub struct Patches {
    /// The triangles, as given.
    pub list: Vec<Patch>,
    order: Vec<usize>,
    tree: Vec<Branch>,
}

/// Triangles in the last boxes of the tree.
const LEAF: usize = 4;

impl Patches {
    /// Sorts the triangles into boxes.
    pub fn new(list: Vec<Patch>) -> Self {
        let boxes: Vec<(Point, Point)> = list.iter().map(Patch::bounds).collect();
        let mut out = Self {
            order: (0..list.len()).collect(),
            list,
            tree: Vec::new(),
        };
        if !out.list.is_empty() {
            let all = 0..out.list.len();
            out.branch(&boxes, all);
        }
        out
    }

    fn branch(&mut self, boxes: &[(Point, Point)], range: std::ops::Range<usize>) -> usize {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for i in &self.order[range.clone()] {
            for c in 0..3 {
                lo[c] = lo[c].min(boxes[*i].0[c]);
                hi[c] = hi[c].max(boxes[*i].1[c]);
            }
        }
        let own = self.tree.len();
        self.tree.push(Branch {
            lo,
            hi,
            below: Err(range.clone()),
        });
        if range.len() > LEAF {
            let widest = (0..3).fold(0, |m, c| if hi[c] - lo[c] > hi[m] - lo[m] { c } else { m });
            let middle = |i: &usize| boxes[*i].0[widest] + boxes[*i].1[widest];
            self.order[range.clone()].sort_by(|a, b| middle(a).total_cmp(&middle(b)));
            let half = range.start + range.len() / 2;
            let a = self.branch(boxes, range.start..half);
            let b = self.branch(boxes, half..range.end);
            self.tree[own].below = Ok([a, b]);
        }
        own
    }

    /// The box around all of them.
    pub fn bounds(&self) -> Option<(Point, Point)> {
        self.tree.first().map(|b| (b.lo, b.hi))
    }

    /// The place nearest to `p`, if it is within `reach` (mm).
    pub fn nearest(&self, p: Point, reach: f64) -> Option<Foot> {
        self.nearest_of(p, reach, |_| true)
    }

    /// The same among the triangles that `wanted` accepts.
    pub fn nearest_of(&self, p: Point, reach: f64, wanted: impl Fn(usize) -> bool) -> Option<Foot> {
        let away = |b: &Branch| {
            let d: Point = std::array::from_fn(|c| (b.lo[c] - p[c]).max(p[c] - b.hi[c]).max(0.0));
            dot(d, d).sqrt()
        };
        let mut best: Option<Foot> = None;
        let mut open = vec![(self.tree.first().map(away)?, 0usize)];
        while let Some((least, i)) = open.pop() {
            let limit = best.map_or(reach, |b| b.distance);
            if least > limit {
                continue;
            }
            match &self.tree[i].below {
                Ok(two) => {
                    let mut two = two.map(|k| (away(&self.tree[k]), k));
                    // The nearer one is looked at first.
                    two.sort_by(|a, b| b.0.total_cmp(&a.0));
                    open.extend(two);
                }
                Err(range) => {
                    for &patch in &self.order[range.clone()] {
                        if !wanted(patch) {
                            continue;
                        }
                        let (rs, at, distance) = self.list[patch].nearest(p);
                        let limit = best.map_or(reach, |b| b.distance);
                        if distance < limit || best.is_none() && distance <= reach {
                            best = Some(Foot {
                                patch,
                                rs,
                                at,
                                distance,
                            });
                        }
                    }
                }
            }
        }
        best
    }

    /// The first place where the line from `from` along the unit vector `way` goes through a
    /// triangle, not farther than `reach`: the distance and the triangle.
    pub fn first_crossing(&self, from: Point, way: Point, reach: f64) -> Option<(f64, usize)> {
        let mut best: Option<(f64, usize)> = None;
        let mut open = if self.tree.is_empty() {
            vec![]
        } else {
            vec![0]
        };
        while let Some(i) = open.pop() {
            let b = &self.tree[i];
            // The stretch of the line inside the box, with a little room.
            let room = 1e-9 * (1.0 + reach);
            let (mut t0, mut t1) = (0.0_f64, best.map_or(reach, |x| x.0));
            for c in 0..3 {
                if way[c].abs() < 1e-14 {
                    if from[c] < b.lo[c] - room || from[c] > b.hi[c] + room {
                        t1 = -1.0;
                    }
                    continue;
                }
                let (p, q) = (
                    (b.lo[c] - room - from[c]) / way[c],
                    (b.hi[c] + room - from[c]) / way[c],
                );
                t0 = t0.max(p.min(q));
                t1 = t1.min(p.max(q));
            }
            if t0 > t1 {
                continue;
            }
            match &b.below {
                Ok(two) => open.extend(two),
                Err(range) => {
                    for &patch in &self.order[range.clone()] {
                        if let Some((_, t)) = self.list[patch].crossing(from, way)
                            && t >= 0.0
                            && t <= best.map_or(reach, |x| x.0)
                        {
                            best = Some((t, patch));
                        }
                    }
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A quarter of a tube with radius 10 along z in `n` strips of `m` squares.
    fn tube(n: usize, m: usize) -> Patches {
        let at = |i: f64, j: f64| {
            let a = std::f64::consts::FRAC_PI_2 * i / n as f64;
            [10.0 * a.cos(), 10.0 * a.sin(), 30.0 * j / m as f64]
        };
        let mut list = Vec::new();
        for i in 0..n {
            for j in 0..m {
                let (i, j) = (i as f64, j as f64);
                for t in [[[0, 0], [1, 0], [0, 1]], [[1, 1], [0, 1], [1, 0]]] {
                    let c = t.map(|[a, b]| [i + f64::from(a), j + f64::from(b)]);
                    let mid =
                        |a: [f64; 2], b: [f64; 2]| at(0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]));
                    list.push(Patch {
                        at: [
                            at(c[0][0], c[0][1]),
                            at(c[1][0], c[1][1]),
                            at(c[2][0], c[2][1]),
                            mid(c[0], c[1]),
                            mid(c[1], c[2]),
                            mid(c[2], c[0]),
                        ],
                    });
                }
            }
        }
        Patches::new(list)
    }

    /// Against the exact distance from a tube; also outside its ends and beside its straight border.
    #[test]
    fn the_nearest_place_on_a_tube() {
        let all = tube(8, 5);
        let mut worst = 0.0_f64;
        for k in 0..400 {
            let v = |m: usize| (k * m % 101) as f64 / 100.0;
            let (r, a, z) = (7.0 + 6.0 * v(17), 1.8 * v(31) - 0.1, 40.0 * v(47) - 5.0);
            let p = [r * a.cos(), r * a.sin(), z];
            let b = a.clamp(0.0, std::f64::consts::FRAC_PI_2);
            let foot = [10.0 * b.cos(), 10.0 * b.sin(), z.clamp(0.0, 30.0)];
            let d = sub(p, foot);
            let want = dot(d, d).sqrt();
            let got = all.nearest(p, 100.0).unwrap();
            worst = worst.max((got.distance - want).abs());
            let one_by_one = (all.list.iter())
                .map(|x| x.nearest(p).2)
                .fold(f64::INFINITY, f64::min);
            assert_eq!(got.distance, one_by_one);
            assert!(all.nearest(p, 0.99 * want - 1e-3).is_none());
        }
        // R θ⁴/400 with θ = 11.25°.
        println!("worst distance: {worst:.2e}");
        assert!(worst < 10.0 * (90.0_f64 / 8.0).to_radians().powi(4) / 300.0);
    }

    #[test]
    fn a_line_goes_through_the_first_triangle() {
        let all = tube(8, 5);
        let way = [0.6, 0.8, 0.0];
        let (t, patch) = all.first_crossing([0.0, 0.0, 7.0], way, 50.0).unwrap();
        assert!((t - 10.0).abs() < 1e-4, "{t}");
        assert!(all.list[patch].nearest([6.0, 8.0, 7.0]).2 < 1e-4);
        assert!(all.first_crossing([0.0, 0.0, 7.0], way, 9.9).is_none());
        assert!(all.first_crossing([0.0, 0.0, 31.0], way, 50.0).is_none());
        assert!(
            all.first_crossing([0.0, 0.0, 7.0], [-0.6, -0.8, 0.0], 50.0)
                .is_none()
        );
    }

    #[test]
    fn derivatives_of_the_shape_functions() {
        let h = 1e-6;
        for rs in [[0.2, 0.3], [0.7, 0.1], [0.0, 1.0]] {
            let (value, slope) = shape6(rs);
            assert!((value.iter().sum::<f64>() - 1.0).abs() < 1e-14);
            for k in 0..2 {
                let mut p = rs;
                p[k] += h;
                let mut q = rs;
                q[k] -= h;
                let (p, q) = (shape6(p).0, shape6(q).0);
                for i in 0..6 {
                    assert!(((p[i] - q[i]) / (2.0 * h) - slope[i][k]).abs() < 1e-8);
                }
            }
        }
    }
}
