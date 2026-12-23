//! How a connector holds a part: the forces it puts on the nodes of some faces.
//!
//! A connector pushes on its faces with a force per area t(x) that is a sum of six simple
//! fields: three that move the area and three that turn it. The fields are scaled so that
//! each gives one unit force or moment about a reference point and nothing else. The nodal
//! forces of field j are F_ij = ∫ N_i t_j dA, the consistent loads of the finite element
//! method, so the resultants are exact on curved elements too: Σ N_i = 1 and Σ N_i x_i = x.
//! The movement that goes with a force is the one that does the same work, v_j = Σ F_ij · u_i:
//! an average over the faces that is exact for every rigid movement. Nothing makes the faces
//! stiffer. It is the "distributing coupling" of `coupling`, with fields instead of points.
//!
//! Fields: over flat faces and threads t = a + α × r. In the hole of a pin the wall can only
//! be pushed square to itself: t = n (n · (a + z b)), with n the direction away from the axis
//! and z the place along it, for the forces across the pin and the turns about them; the pull
//! along the pin and the torque about it are even forces along the wall.

use crate::SolveError;
use crate::coupling::cross;
use crate::loads::{EdgeMap, tri_nodes, tri_rule, tri_shape};
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::run::Point;
use std::collections::BTreeMap;

/// Unit directions of a connector: two across it and the one along it, right-handed.
pub(crate) type Axes = [Point; 3];

/// The axes for a unit direction.
pub(crate) fn axes_along(d: Point) -> Axes {
    let k = (0..3)
        .min_by(|a, b| d[*a].abs().total_cmp(&d[*b].abs()))
        .unwrap_or(0);
    let mut e = [0.0; 3];
    e[k] = 1.0;
    let a = unit(cross(d, e)).unwrap_or(e);
    [a, cross(d, a), d]
}

/// A place of the loaded area.
struct Spot {
    x: Point,
    area: f64,
    nodes: Vec<usize>,
    shape: [f64; 6],
}

/// Which part of the triangles is loaded, and how.
#[derive(Clone, Copy)]
pub(crate) enum Shape {
    /// All of them, by even fields.
    Whole,
    /// Up to this distance from the axis (mm), by even fields.
    Ring(f64),
    /// The wall of a pin's hole.
    Wall,
}

/// The nodal forces of the six unit forces and moments.
pub(crate) struct Patch {
    /// For the forces along the three axes, then the moments about them: node and force.
    pub unit: [Vec<(usize, Point)>; 6],
    /// The nodes with a force, sorted.
    pub nodes: Vec<usize>,
    /// The loaded area (mm²).
    pub area: f64,
}

fn spots(
    nodes: &[Point],
    tri: &[usize; 3],
    edges: Option<&EdgeMap>,
    ring: Option<(Point, Point, f64)>,
    out: &mut Vec<Spot>,
) -> Result<(), SolveError> {
    let ids = tri_nodes(tri, edges)?;
    let nn = ids.len();
    let at = |l: &[f64; 3]| {
        let (n, d) = tri_shape(nn, l);
        let (mut x, mut s, mut t) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        for (i, id) in ids.iter().enumerate() {
            x = add_scaled(x, n[i], nodes[*id]);
            s = add_scaled(s, d[i][0], nodes[*id]);
            t = add_scaled(t, d[i][1], nodes[*id]);
        }
        (n, x, norm(cross(s, t)))
    };
    let from_axis = |x: Point, (o, d, _): (Point, Point, f64)| norm(cross(sub(x, o), d));
    // Pieces of the reference triangle, halved until they are inside or outside the ring.
    let mut pieces = vec![([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 0u32)];
    while let Some((p, depth)) = pieces.pop() {
        if let Some(ring) = ring {
            let r = ring.2;
            let x = p.map(|l| at(&l).1);
            let size = (0..3)
                .map(|i| norm(sub(x[(i + 1) % 3], x[i])))
                .fold(0.0, f64::max);
            let far = x.map(|x| from_axis(x, ring));
            // (A curved triangle bulges less than its size over 8.)
            let all_in = far.iter().all(|f| *f <= r);
            if !all_in {
                let middle: [f64; 3] = std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
                let m = from_axis(at(&middle).1, ring);
                if m > r + size {
                    continue;
                }
                if size > r / 32.0 && depth < 12 {
                    let mid = |a: [f64; 3], b: [f64; 3]| -> [f64; 3] {
                        std::array::from_fn(|k| 0.5 * (a[k] + b[k]))
                    };
                    let m = [mid(p[0], p[1]), mid(p[1], p[2]), mid(p[2], p[0])];
                    for q in [
                        [p[0], m[0], m[2]],
                        [m[0], p[1], m[1]],
                        [m[2], m[1], p[2]],
                        m,
                    ] {
                        pieces.push((q, depth + 1));
                    }
                    continue;
                }
                if m > r {
                    continue;
                }
            }
        }
        let share = 0.25_f64.powi(depth as i32);
        for (l, w) in tri_rule() {
            let l: [f64; 3] =
                std::array::from_fn(|k| l[0] * p[0][k] + l[1] * p[1][k] + l[2] * p[2][k]);
            let (shape, x, jacobian) = at(&l);
            out.push(Spot {
                x,
                area: w * share * jacobian,
                nodes: ids.clone(),
                shape,
            });
        }
    }
    Ok(())
}

/// The share of a flat ring about `middle`, square to `axes[2]`, from radius `inner` to
/// `outer`, that lies on the triangles: counted at points spread evenly over it (within about
/// half a percent). The ring is the exact one, so the facets of a round hole do not count.
pub(crate) fn ring_share(
    nodes: &[Point],
    tris: &[[usize; 3]],
    middle: Point,
    axes: &Axes,
    [inner, outer]: [f64; 2],
) -> f64 {
    const ROUND: usize = 360;
    const ACROSS: usize = 16;
    let flat: Vec<[[f64; 2]; 3]> = (tris.iter())
        .map(|t| {
            t.map(|n| {
                let d = sub(nodes[n], middle);
                [dot(d, axes[0]), dot(d, axes[1])]
            })
        })
        .filter(|t| {
            (0..2).all(|k| t.iter().any(|p| p[k] < outer) && t.iter().any(|p| p[k] > -outer))
        })
        .collect();
    let side = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    let on = |p: [f64; 2]| {
        flat.iter().any(|[a, b, c]| {
            let s = [side(*a, *b, p), side(*b, *c, p), side(*c, *a, p)];
            s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)
        })
    };
    let mut hits = 0;
    for i in 0..ACROSS {
        // Rings of equal area.
        let at = (i as f64 + 0.5) / ACROSS as f64;
        let r = (inner * inner + at * (outer * outer - inner * inner)).sqrt();
        for k in 0..ROUND {
            let (y, x) = ((k as f64 + 0.5) * std::f64::consts::TAU / ROUND as f64).sin_cos();
            hits += usize::from(on([r * x, r * y]));
        }
    }
    hits as f64 / (ROUND * ACROSS) as f64
}

impl Patch {
    /// The patch on `tris` about `point`. `None` when the area cannot carry every force and
    /// moment (no area, or all on a line).
    pub fn new(
        nodes: &[Point],
        tris: &[[usize; 3]],
        edges: Option<&EdgeMap>,
        point: Point,
        axes: &Axes,
        shape: Shape,
    ) -> Result<Option<Self>, SolveError> {
        let ring = match shape {
            Shape::Ring(r) => Some((point, axes[2], r)),
            _ => None,
        };
        let mut list = Vec::new();
        for t in tris {
            spots(nodes, t, edges, ring, &mut list)?;
        }
        let area: f64 = list.iter().map(|s| s.area).sum();
        if area.is_nan() || area <= 0.0 {
            return Ok(None);
        }
        // Lengths are measured in the size of the area.
        let size = (list.iter())
            .map(|s| s.area * dot(sub(s.x, point), sub(s.x, point)))
            .sum::<f64>();
        let size = (size / area).sqrt();
        if size.is_nan() || size <= 0.0 {
            return Ok(None);
        }
        let d = axes[2];
        let fields = |x: Point| -> [Point; 6] {
            let r = sub(x, point).map(|v| v / size);
            let turn = |k: usize| cross(axes[k], r);
            match shape {
                Shape::Wall => {
                    let z = dot(r, d);
                    let n = unit(add_scaled(r, -z, d)).unwrap_or([0.0; 3]);
                    let push = |k: usize, s: f64| n.map(|v| v * s * dot(n, axes[k]));
                    // A turn about axis 0 moves the wall along −axis 1 with z, about axis 1
                    // along +axis 0.
                    [
                        push(0, 1.0),
                        push(1, 1.0),
                        d,
                        push(1, -z),
                        push(0, z),
                        turn(2),
                    ]
                }
                _ => [axes[0], axes[1], axes[2], turn(0), turn(1), turn(2)],
            }
        };
        // R: the six resultants of the six fields (moments over `size`).
        let mut r = [[0.0; 6]; 6];
        for s in &list {
            let arm = sub(s.x, point).map(|v| v / size);
            for (j, t) in fields(s.x).into_iter().enumerate() {
                let m = cross(arm, t);
                for k in 0..3 {
                    r[k][j] += s.area / area * dot(axes[k], t);
                    r[3 + k][j] += s.area / area * dot(axes[k], m);
                }
            }
        }
        let mut matrix: Vec<f64> = r.as_flattened().to_vec();
        let mut c = vec![0.0; 36];
        (0..6).for_each(|i| c[7 * i] = 1.0);
        if crate::connectors::small_solve(&mut matrix, 6, &mut c, 6).is_none()
            || c.iter().any(|v| v.abs() > 1e6)
        {
            return Ok(None);
        }
        let mut sums: BTreeMap<usize, [Point; 6]> = BTreeMap::new();
        for s in &list {
            let f = fields(s.x);
            // Field that gives resultant i: Σ_j c_ji t_j / area (a moment: per `size`).
            let t: [Point; 6] = std::array::from_fn(|i| {
                let unit = if i < 3 { area } else { area * size };
                std::array::from_fn(|k| (0..6).map(|j| c[6 * j + i] * f[j][k]).sum::<f64>() / unit)
            });
            for (n, shape) in s.nodes.iter().zip(&s.shape) {
                let to = sums.entry(*n).or_insert([[0.0; 3]; 6]);
                for i in 0..6 {
                    to[i] = add_scaled(to[i], s.area * shape, t[i]);
                }
            }
        }
        Ok(Some(Self {
            unit: std::array::from_fn(|i| sums.iter().map(|(n, f)| (*n, f[i])).collect()),
            nodes: sums.into_keys().collect(),
            area,
        }))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A tube of facets about z, radius 5, from z = 1 to 9, whole or one side only.
    fn wall(from: usize, to: usize) -> (Vec<Point>, Vec<[usize; 3]>) {
        let mut x = Vec::new();
        for z in 0..5 {
            for k in 0..24 {
                let a = f64::from(k) * std::f64::consts::TAU / 24.0;
                x.push([5.0 * a.cos(), 5.0 * a.sin(), 1.0 + 2.0 * f64::from(z)]);
            }
        }
        let mut t = Vec::new();
        for z in 0..4 {
            for k in from..to {
                let id = |z: usize, k: usize| 24 * z + k % 24;
                t.push([id(z, k), id(z, k + 1), id(z + 1, k)]);
                t.push([id(z, k + 1), id(z + 1, k + 1), id(z + 1, k)]);
            }
        }
        (x, t)
    }

    #[test]
    fn each_field_gives_one_unit_force_or_moment_and_nothing_else() {
        let d = unit([0.0, 0.0, 1.0]).unwrap();
        let axes = axes_along(d);
        for (from, to) in [(0, 24), (3, 13)] {
            let (x, t) = wall(from, to);
            for shape in [Shape::Whole, Shape::Wall] {
                let p = [0.0, 0.0, 4.0];
                let patch = Patch::new(&x, &t, None, p, &axes, shape).unwrap().unwrap();
                for (i, list) in patch.unit.iter().enumerate() {
                    let mut sum = [0.0; 6];
                    for (n, f) in list {
                        let m = cross(sub(x[*n], p), *f);
                        for k in 0..3 {
                            sum[k] += dot(axes[k], *f);
                            sum[3 + k] += dot(axes[k], m);
                        }
                    }
                    for (k, s) in sum.iter().enumerate() {
                        let want = f64::from(u8::from(k == i));
                        assert!((s - want).abs() < 1e-11, "{i} {k} {s}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_ring_has_the_area_of_a_ring() {
        // A flat 20 × 20 square; the ring is the round of radius 6 (no hole here).
        let x = vec![
            [-10.0, -10.0, 0.0],
            [10.0, -10.0, 0.0],
            [10.0, 10.0, 0.0],
            [-10.0, 10.0, 0.0],
        ];
        let t = [[0, 1, 2], [0, 2, 3]];
        let axes = axes_along([0.0, 0.0, 1.0]);
        let p = Patch::new(&x, &t, None, [0.0; 3], &axes, Shape::Ring(6.0));
        let area = p.unwrap().unwrap().area;
        // Pieces up to r/32 wide decide by their middle: well inside 1 %.
        let round = std::f64::consts::PI * 36.0;
        assert!((area / round - 1.0).abs() < 0.01, "{area} {round}");
    }

    #[test]
    fn a_strip_without_width_cannot_hold() {
        let x = vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let axes = axes_along([0.0, 0.0, 1.0]);
        let p = Patch::new(&x, &[[0, 1, 2]], None, [0.0; 3], &axes, Shape::Whole);
        assert!(p.unwrap().is_none());
    }
}
