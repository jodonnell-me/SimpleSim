//! Moments of the support reactions, fixture by fixture.
//!
//! The reaction force of a support at a node is, for every direction it constrains, the
//! part of K u − f along that direction (see `solve::reactions`), and for an elastic
//! support the force of its springs, −K_s u. Its moment about the origin is the sum of
//! x × f over the nodes (the moment of a system of point forces, e.g. Beer & Johnston,
//! *Vector Mechanics for Engineers: Statics*, ch. 3 — section to be checked).

use crate::constraints::NodeFrame;
use crate::solve::dot3;
use crate::springs::Spring;
use simplesim_core::run::Point;

pub(crate) fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The moment of each fixture's reaction about the origin of `positions` (N·mm), in the
/// solve's axes. `internal` must already hold the spring forces (K u with K including
/// the springs, as `solve::reactions_with_springs` leaves it); `u` and `f` are 3 per
/// node.
pub(crate) fn fixture_moments(
    frames: &[Option<NodeFrame>],
    springs: &[Spring],
    u: &[f64],
    internal: &[f64],
    f: &[f64],
    positions: &[Point],
    n_fixtures: usize,
) -> Vec<Point> {
    let mut moments = vec![[0.0; 3]; n_fixtures];
    let mut add = |owner: usize, x: Point, force: Point| {
        if let Some(m) = moments.get_mut(owner) {
            let c = cross(x, force);
            for k in 0..3 {
                m[k] += c[k];
            }
        }
    };
    for (node, fr) in frames.iter().enumerate() {
        let Some(fr) = fr else { continue };
        let r = [
            internal[3 * node] - f[3 * node],
            internal[3 * node + 1] - f[3 * node + 1],
            internal[3 * node + 2] - f[3 * node + 2],
        ];
        for kk in fr.n_free..3 {
            let Some(o) = fr.owner[kk] else { continue };
            let c = dot3(fr.t[kk], r);
            add(o, positions[node], fr.t[kk].map(|t| c * t));
        }
    }
    for s in springs {
        let nd = 3 * s.nodes.len();
        for (i, &node) in s.nodes.iter().enumerate() {
            let mut v = [0.0; 3];
            for (p, vp) in v.iter_mut().enumerate() {
                for b in 0..nd {
                    *vp -= s.k[(3 * i + p) * nd + b] * u[3 * s.nodes[b / 3] + b % 3];
                }
            }
            add(s.owner, positions[node], v);
        }
    }
    moments
}
