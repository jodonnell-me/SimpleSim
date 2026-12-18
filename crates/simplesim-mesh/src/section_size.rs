//! The automatic element size of a 2D shape (issue #136).
//!
//! The plain automatic size ([`auto_size`] of the shape's diagonal) is too coarse where
//! the stress changes fast: around small holes, notches and fillets, and across narrow
//! parts. The 3D mesher gets these right through its thin-wall rule (a 1 mm plate meshes
//! at 0.4 mm everywhere); a 2D shape has no thickness, so it needs its own rules:
//!
//! * **Curved edges.** Gmsh's curvature setting already puts the chosen number of
//!   elements per full circle *along* a curved edge, but the elements straight next to
//!   it were as large as the plain size, so the stress falling away from the edge of a
//!   small hole was spread over one element. The plan below asks for
//!   [`STRESS_FACTOR`] times finer elements (`TAU * radius / (3 * per_circle)`, the
//!   radius of curvature measured on the edge; 36 per full circle at the default 12) in
//!   small discs along the edge, and lets the size grow by [`GRADING`] of the distance
//!   from there to the plain size: the mesh is fine in every direction close to the edge
//!   and as before far from it. Ellipses and splines get the size of their local
//!   curvature, so only the sharp end of an ellipse is refined. A curvature setting of 0
//!   turns this rule off.
//! * **Narrow parts.** The plain size is capped at the narrowest width / 2.5, so 2 to 3
//!   elements fit across, as the 3D rule does through a wall. A width is the distance
//!   between two boundary edges that do not touch, measured straight across (at right
//!   angles to both edges, within [`ACROSS`]) with the shape's material midway, so the
//!   gap of a slot or the corner of a chamfer is not mistaken for a narrow part.
//! * **Guard.** The estimated element count is held to [`MAX_AUTO_ELEMENTS_2D`]
//!   (about 36 000 Tri6 nodes, the same node count as the 3D guard); when the rules
//!   above would pass it, all their sizes are made coarser together and the mesh carries
//!   [`COARSE_NOTE_2D`].
//!
//! Everything here works on the edges' polylines in section coordinates, so it is pure
//! geometry and needs no Gmsh.

use crate::volume::auto_size;

/// A point in section coordinates (u, v), mm.
pub(crate) type P2 = [f64; 2];

/// Elements the automatic size should put across the narrowest part (as through a 3D
/// wall).
const ELEMENTS_ACROSS: f64 = 2.5;
/// How fast the element size grows away from a curved edge: size = edge size + this
/// times the distance. 0.3 keeps neighbouring elements within about 30 % of each other.
pub(crate) const GRADING: f64 = 0.3;
/// Close to a curved edge the elements are this many times finer than the curvature
/// setting asks for along it: 3 x 12 = 36 per full circle at the default setting, about
/// 6 elements per radius. The curvature setting follows the shape of the edge; the stress
/// around a hole or fillet changes over a distance of about its radius and needs the
/// finer size (with 12 per circle a hole of 4 mm in a plate reads about 10 % low on Tri6;
/// with 36, about 1 %, issue #136).
pub(crate) const STRESS_FACTOR: f64 = 3.0;
/// Most triangles the automatic rules may ask for. A Tri6 mesh has about two nodes per
/// triangle, so this is about 36 000 Tri6 nodes (18 000 Tri3 nodes), the node count the
/// 3D guard allows (owner decision for 3D, issue #59).
pub(crate) const MAX_AUTO_ELEMENTS_2D: f64 = 1.8e4;
/// Area of an equilateral triangle of side 1 (sqrt 3 / 4); used to estimate counts.
const UNIT_TRI_AREA: f64 = 0.433_012_701_892_219_3;
/// Two directions count as "straight across" when the cosine of the angle between the
/// line across and each edge is below this (about 80 degrees or more).
const ACROSS: f64 = 0.17;
/// Widths and radii below this share of the diagonal are numerical noise.
const NOISE: f64 = 1e-6;
/// Samples per edge for the width search (at most).
const WIDTH_SAMPLES: usize = 64;

/// Plain-English note shown when the element-count guard keeps the automatic 2D mesh
/// coarser than the shape's small holes or narrow parts need.
pub const COARSE_NOTE_2D: &str = "The automatic mesh is coarser than this shape's small holes or narrow parts need \u{2014} pick a smaller element size for better accuracy.";

/// One boundary edge of the shape: its polyline in section coordinates and whether it is
/// curved (arcs, ellipses, splines; lines are not).
pub(crate) struct EdgeLine {
    /// The polyline, at least two points, from one end of the edge to the other.
    pub pts: Vec<P2>,
    /// The edge is curved.
    pub curved: bool,
}

/// A small disc on a curved edge where the mesh should have elements of `size`; the size
/// grows by [`GRADING`] of the distance outside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    /// Centre, section coordinates (mm).
    pub at: P2,
    /// Radius of the disc (mm).
    pub radius: f64,
    /// Element size inside the disc (mm).
    pub size: f64,
}

/// The automatic size of a 2D shape.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AutoSize2d {
    /// Largest element size (mm): the plain size, capped by the narrowest width.
    pub size: f64,
    /// Finer spots on curved edges (only those finer than `size`).
    pub spots: Vec<Spot>,
    /// The element-count guard made the sizes coarser than the rules asked for.
    pub coarse: bool,
}

/// The automatic size for a shape of `area` (mm²) whose outline has bounding-box
/// diagonal `diag` (mm), with `per_circle` elements per full circle on curved edges
/// (0 turns the curved-edge rule off). See the module notes.
pub(crate) fn auto_size_2d(
    edges: &[EdgeLine],
    area: f64,
    diag: f64,
    per_circle: u32,
) -> AutoSize2d {
    let base = auto_size(diag);
    if !(base > 0.0 && base.is_finite()) {
        return AutoSize2d {
            size: base,
            spots: Vec::new(),
            coarse: false,
        };
    }
    let wanted = narrowest_width(edges, diag, base * ELEMENTS_ACROSS)
        .map(|w| round2(w / ELEMENTS_ACROSS))
        .filter(|h| *h < base)
        .unwrap_or(base);
    let raw = if per_circle == 0 {
        Vec::new()
    } else {
        curvature_spots(edges, diag, STRESS_FACTOR * f64::from(per_circle))
    };
    let plan_at = |f: f64| -> (f64, Vec<Spot>) {
        let size = (wanted * f).min(base);
        let spots = raw
            .iter()
            .map(|s| Spot {
                size: s.size * f,
                ..*s
            })
            .filter(|s| s.size < size)
            .collect();
        (size, spots)
    };
    let (mut size, mut spots) = plan_at(1.0);
    let mut coarse = false;
    if area > 0.0 && area.is_finite() && estimate(area, size, &spots) > MAX_AUTO_ELEMENTS_2D {
        // Make every size coarser by the same factor until the estimate fits; the
        // estimate falls as the factor grows, so bisect between 1 and a factor that fits.
        let (mut lo, mut hi) = (1.0, 2.0);
        while estimate(area, plan_at(hi).0, &plan_at(hi).1) > MAX_AUTO_ELEMENTS_2D && hi < 1e6 {
            lo = hi;
            hi *= 2.0;
        }
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            let (s, sp) = plan_at(mid);
            if estimate(area, s, &sp) > MAX_AUTO_ELEMENTS_2D {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (size, spots) = plan_at(hi);
        coarse = true;
    }
    AutoSize2d {
        size,
        spots,
        coarse,
    }
}

/// Estimated triangle count: the whole area at `size`, plus the graded band around each
/// spot (one side of the edge, the material side): a band of width `w` along a length
/// `l` whose size grows from `h` to `size` as `h + GRADING * d` holds about
/// `l / (UNIT_TRI_AREA * GRADING) * (1/h - 1/size)` triangles.
fn estimate(area: f64, size: f64, spots: &[Spot]) -> f64 {
    let mut n = area / (UNIT_TRI_AREA * size * size);
    for s in spots {
        // Spots are about one radius apart along the edge.
        n += s.radius / (UNIT_TRI_AREA * GRADING) * (1.0 / s.size - 1.0 / size).max(0.0);
    }
    n
}

/// Spots along the curved edges at the size their local curvature asks for, about two
/// per element along the edge.
fn curvature_spots(edges: &[EdgeLine], diag: f64, per_circle: f64) -> Vec<Spot> {
    let mut spots = Vec::new();
    for e in edges.iter().filter(|e| e.curved && e.pts.len() >= 3) {
        let n = e.pts.len();
        // Radius of curvature at each point: the circle through it and its neighbours
        // (the end points take their neighbour's value).
        let mut rho: Vec<f64> = vec![f64::INFINITY; n];
        for k in 1..n - 1 {
            rho[k] = circumradius(e.pts[k - 1], e.pts[k], e.pts[k + 1]);
        }
        rho[0] = rho[1];
        rho[n - 1] = rho[n - 2];
        let mut last: Option<P2> = None;
        for k in 0..n {
            if !(rho[k] > NOISE * diag && rho[k].is_finite()) {
                continue;
            }
            let size = std::f64::consts::TAU * rho[k] / per_circle;
            let p = e.pts[k];
            if let Some(q) = last
                && dist(p, q) < 0.5 * size
                && k != n - 1
            {
                continue;
            }
            // The disc reaches the previous and next polyline points, so the discs
            // cover the edge between the kept points.
            let gap_prev = last.map_or(0.0, |q| dist(p, q));
            let gap_next = if k + 1 < n {
                dist(p, e.pts[k + 1])
            } else {
                0.0
            };
            spots.push(Spot {
                at: p,
                radius: gap_prev.max(gap_next).max(0.25 * size),
                size,
            });
            last = Some(p);
        }
    }
    spots
}

/// Radius of the circle through three points (infinite when they are in a line).
fn circumradius(a: P2, b: P2, c: P2) -> f64 {
    let (ab, bc, ca) = (dist(a, b), dist(b, c), dist(c, a));
    let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if cross.abs() <= 1e-15 * (ab * bc).max(1e-300) {
        f64::INFINITY
    } else {
        ab * bc * ca / (2.0 * cross.abs())
    }
}

/// The narrowest width of the shape (mm) below `limit`: the shortest distance straight
/// across between two edges that do not touch, with material midway. `None` when there
/// is no such pair closer than `limit` (pairs of edges farther apart are skipped, which
/// keeps shapes with many edges quick).
pub(crate) fn narrowest_width(edges: &[EdgeLine], diag: f64, limit: f64) -> Option<f64> {
    let tol = NOISE * diag;
    let boxes: Vec<[P2; 2]> = edges
        .iter()
        .map(|e| {
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for p in &e.pts {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            [lo, hi]
        })
        .collect();
    let box_gap = |i: usize, j: usize| -> f64 {
        let (a, b) = (boxes[i], boxes[j]);
        let gx = (a[0][0] - b[1][0]).max(b[0][0] - a[1][0]).max(0.0);
        let gy = (a[0][1] - b[1][1]).max(b[0][1] - a[1][1]).max(0.0);
        gx.hypot(gy)
    };
    let ends: Vec<[P2; 2]> = edges
        .iter()
        .filter_map(|e| Some([*e.pts.first()?, *e.pts.last()?]))
        .collect();
    if ends.len() != edges.len() {
        return None;
    }
    let touch = |i: usize, j: usize| -> bool {
        ends[i]
            .iter()
            .any(|a| ends[j].iter().any(|b| dist(*a, *b) <= tol))
    };
    let mut best: Option<f64> = None;
    for i in 0..edges.len() {
        for j in 0..edges.len() {
            if i == j
                || touch(i, j)
                || edges[i].pts.len() < 2
                || edges[j].pts.len() < 2
                || box_gap(i, j) >= best.unwrap_or(limit)
            {
                continue;
            }
            for (p, tp) in samples(&edges[i].pts) {
                let Some((q, tq)) = foot(&edges[j].pts, p) else {
                    continue;
                };
                let d = [q[0] - p[0], q[1] - p[1]];
                let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
                if l <= tol || l >= best.unwrap_or(limit) {
                    continue;
                }
                let across = |t: P2| ((d[0] * t[0] + d[1] * t[1]) / l).abs() < ACROSS;
                let mid = [0.5 * (p[0] + q[0]), 0.5 * (p[1] + q[1])];
                if across(tp) && across(tq) && inside(edges, mid) {
                    best = Some(l);
                }
            }
        }
    }
    best
}

/// Up to [`WIDTH_SAMPLES`] points along a polyline (equal steps of its length), each with
/// the unit tangent there.
fn samples(pts: &[P2]) -> Vec<(P2, P2)> {
    let mut acc = vec![0.0];
    for w in pts.windows(2) {
        acc.push(acc[acc.len() - 1] + dist(w[0], w[1]));
    }
    let total = acc[acc.len() - 1];
    if total <= 0.0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(WIDTH_SAMPLES + 1);
    let mut seg = 0;
    for k in 0..=WIDTH_SAMPLES {
        let s = total * k as f64 / WIDTH_SAMPLES as f64;
        while seg + 2 < acc.len() && acc[seg + 1] < s {
            seg += 1;
        }
        let (a, b) = (pts[seg], pts[seg + 1]);
        let l = acc[seg + 1] - acc[seg];
        if l <= 0.0 {
            continue;
        }
        let f = ((s - acc[seg]) / l).clamp(0.0, 1.0);
        let t = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        out.push(([a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])], t));
    }
    out
}

/// The nearest point to `p` on a polyline and the unit tangent there; `None` when the
/// nearest point is one of the polyline's two ends (then the line to it is not straight
/// across the edge).
fn foot(pts: &[P2], p: P2) -> Option<(P2, P2)> {
    let mut best: Option<(f64, P2, P2, bool)> = None;
    let last = pts.len() - 2;
    for (k, w) in pts.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l2 = ab[0] * ab[0] + ab[1] * ab[1];
        if l2 <= 0.0 {
            continue;
        }
        let f = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0);
        let q = [a[0] + f * ab[0], a[1] + f * ab[1]];
        let d = dist(p, q);
        let at_end = (k == 0 && f <= 0.0) || (k == last && f >= 1.0);
        if best.is_none_or(|(bd, ..)| d < bd) {
            let l = l2.sqrt();
            best = Some((d, q, [ab[0] / l, ab[1] / l], at_end));
        }
    }
    best.and_then(|(_, q, t, at_end)| (!at_end).then_some((q, t)))
}

/// Is `p` inside the shape bounded by the edges' polylines (even-odd rule)?
fn inside(edges: &[EdgeLine], p: P2) -> bool {
    let mut odd = false;
    for e in edges {
        for w in e.pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                if x > p[0] {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

fn dist(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Round to two significant figures (as the 3D automatic size does).
fn round2(v: f64) -> f64 {
    if v <= 0.0 || !v.is_finite() {
        return v;
    }
    let p = 10f64.powf(v.log10().floor() - 1.0);
    (v / p).round() * p
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{PI, TAU};

    fn line(a: P2, b: P2) -> EdgeLine {
        EdgeLine {
            pts: vec![a, b],
            curved: false,
        }
    }

    /// A closed polygon as straight edges.
    fn polygon(pts: &[P2]) -> Vec<EdgeLine> {
        (0..pts.len())
            .map(|i| line(pts[i], pts[(i + 1) % pts.len()]))
            .collect()
    }

    /// Arc of radius `r` about `c` from angle `a0` to `a1`, 72 points per full turn (as
    /// the section outlines are sampled).
    fn arc(c: P2, r: f64, a0: f64, a1: f64) -> EdgeLine {
        let n = ((a1 - a0).abs() / TAU * 72.0).ceil().max(4.0) as usize;
        EdgeLine {
            pts: (0..=n)
                .map(|i| {
                    let a = a0 + (a1 - a0) * i as f64 / n as f64;
                    [c[0] + r * a.cos(), c[1] + r * a.sin()]
                })
                .collect(),
            curved: true,
        }
    }

    fn diag_of(edges: &[EdgeLine]) -> f64 {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in edges.iter().flat_map(|e| e.pts.iter()) {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        dist(lo, hi)
    }

    #[test]
    fn strip_width_caps_the_size() {
        let strip = polygon(&[[0.0, 0.0], [100.0, 0.0], [100.0, 4.0], [0.0, 4.0]]);
        let d = diag_of(&strip);
        let w = narrowest_width(&strip, d, f64::INFINITY).expect("width");
        assert!((w - 4.0).abs() < 1e-9, "width {w}");
        let plan = auto_size_2d(&strip, 400.0, d, 12);
        assert!((plan.size - 1.6).abs() < 1e-12, "size {}", plan.size);
        assert!(plan.spots.is_empty() && !plan.coarse);
        // A square has no narrow part: the plain size.
        let square = polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]);
        let d = diag_of(&square);
        let plan = auto_size_2d(&square, 100.0, d, 12);
        assert_eq!(plan.size, auto_size(d));
    }

    #[test]
    fn slot_gap_and_chamfer_corner_are_not_narrow_parts() {
        // A U shape 40 wide, 30 tall, with a slot 2 wide and 25 deep: the arms are 19
        // wide, the slot's 2 mm gap is empty space.
        let u = polygon(&[
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 30.0],
            [21.0, 30.0],
            [21.0, 5.0],
            [19.0, 5.0],
            [19.0, 30.0],
            [0.0, 30.0],
        ]);
        let w = narrowest_width(&u, diag_of(&u), f64::INFINITY).expect("width");
        assert!((w - 5.0).abs() < 1e-9, "width {w}"); // the bottom under the slot
        // A 20 x 20 square with a 0.5 mm chamfer: the two sides next to the chamfer do
        // not touch, but they are not a narrow part.
        let c = polygon(&[
            [0.0, 0.0],
            [19.5, 0.0],
            [20.0, 0.5],
            [20.0, 20.0],
            [0.0, 20.0],
        ]);
        let w = narrowest_width(&c, diag_of(&c), f64::INFINITY).expect("width");
        assert!((w - 20.0).abs() < 1e-9, "width {w}");
    }

    #[test]
    fn small_hole_gets_fine_spots_that_grow_away() {
        // Quarter plate 40 x 40 with a quarter hole of radius 2 at the corner (the
        // Kirsch benchmark's shape).
        let edges = vec![
            line([2.0, 0.0], [40.0, 0.0]),
            line([40.0, 0.0], [40.0, 40.0]),
            line([40.0, 40.0], [0.0, 40.0]),
            line([0.0, 40.0], [0.0, 2.0]),
            arc([0.0, 0.0], 2.0, PI / 2.0, 0.0),
        ];
        let d = diag_of(&edges);
        let area = 1600.0 - PI;
        let plan = auto_size_2d(&edges, area, d, 12);
        assert_eq!(plan.size, auto_size(d));
        assert!(!plan.coarse);
        let want = TAU * 2.0 / 36.0;
        assert!(!plan.spots.is_empty());
        for s in &plan.spots {
            assert!((s.size - want).abs() < 1e-6 * want, "spot size {}", s.size);
            assert!(((s.at[0].hypot(s.at[1])) - 2.0).abs() < 1e-9);
        }
        // The spots cover the whole arc.
        for k in 0..=90 {
            let a = PI / 2.0 * f64::from(k) / 90.0;
            let p = [2.0 * a.cos(), 2.0 * a.sin()];
            assert!(plan.spots.iter().any(|s| dist(s.at, p) <= s.radius + 1e-12));
        }
        // Curvature setting 0 turns the rule off; a finer setting gives finer spots.
        assert!(auto_size_2d(&edges, area, d, 0).spots.is_empty());
        let fine = auto_size_2d(&edges, area, d, 24);
        assert!(
            fine.spots
                .iter()
                .all(|s| (s.size - want / 2.0).abs() < 1e-6)
        );
        // A large hole needs no spots finer than the plain size.
        let big = vec![
            line([30.0, 0.0], [40.0, 0.0]),
            line([40.0, 0.0], [40.0, 40.0]),
            line([40.0, 40.0], [0.0, 40.0]),
            line([0.0, 40.0], [0.0, 30.0]),
            arc([0.0, 0.0], 30.0, PI / 2.0, 0.0),
        ];
        let plan = auto_size_2d(&big, 1600.0 - 225.0 * PI, diag_of(&big), 12);
        assert!(plan.spots.is_empty());
    }

    #[test]
    fn ellipse_is_refined_at_its_sharp_end_only() {
        // Quarter ellipse, semi-axes 20 and 5: radius of curvature b²/a = 1.25 at (20, 0)
        // and a²/b = 80 at (0, 5).
        let n = 128;
        let pts: Vec<P2> = (0..=n)
            .map(|i| {
                let t = PI / 2.0 * f64::from(i) / f64::from(n);
                [20.0 * t.cos(), 5.0 * t.sin()]
            })
            .collect();
        let edges = vec![
            EdgeLine { pts, curved: true },
            line([0.0, 5.0], [0.0, 0.0]),
            line([0.0, 0.0], [20.0, 0.0]),
        ];
        let plan = auto_size_2d(&edges, 25.0 * PI, diag_of(&edges), 12);
        let near = plan
            .spots
            .iter()
            .filter(|s| dist(s.at, [20.0, 0.0]) < 0.5)
            .map(|s| s.size)
            .fold(f64::INFINITY, f64::min);
        let want = TAU * 1.25 / 36.0;
        assert!(
            (near - want).abs() < 0.05 * want,
            "size at the sharp end {near}"
        );
        assert!(plan.spots.iter().all(|s| s.at[0] > 5.0), "flat end refined");
    }

    #[test]
    fn guard_holds_the_count_and_says_so() {
        // A strip 2000 x 1: the width rule asks for 0.4 mm, about 29 000 triangles.
        let strip = polygon(&[[0.0, 0.0], [2000.0, 0.0], [2000.0, 1.0], [0.0, 1.0]]);
        let d = diag_of(&strip);
        let plan = auto_size_2d(&strip, 2000.0, d, 12);
        assert!(plan.coarse);
        assert!(plan.size > 0.4 && plan.size < auto_size(d));
        let n = estimate(2000.0, plan.size, &plan.spots);
        assert!(n <= MAX_AUTO_ELEMENTS_2D * 1.0001 && n > 0.99 * MAX_AUTO_ELEMENTS_2D);
        // Many small holes: the spots are made coarser together.
        let mut edges = polygon(&[[0.0, 0.0], [1000.0, 0.0], [1000.0, 1000.0], [0.0, 1000.0]]);
        for i in 0..20 {
            for j in 0..20 {
                let c = [25.0 + 50.0 * f64::from(i), 25.0 + 50.0 * f64::from(j)];
                edges.push(arc(c, 0.5, 0.0, TAU));
            }
        }
        let d = diag_of(&edges);
        let free = auto_size_2d(&edges, 1e6, d, 12);
        assert!(free.coarse);
        let n = estimate(1e6, free.size, &free.spots);
        assert!(n <= MAX_AUTO_ELEMENTS_2D * 1.0001, "estimate {n}");
    }

    #[test]
    fn circumradius_of_three_points() {
        let r = circumradius([1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]);
        assert!((r - 1.0).abs() < 1e-12);
        assert!(circumradius([0.0, 0.0], [1.0, 0.0], [2.0, 0.0]).is_infinite());
    }
}
