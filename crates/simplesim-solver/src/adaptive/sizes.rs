//! The element sizes of the next pass, from the error estimate of this one.
//!
//! **Size law.** O. C. Zienkiewicz, J. Z. Zhu ("A simple error estimator and adaptive
//! procedure for practical engineering analysis", Int. J. Numer. Meth. Eng. 24 (1987)
//! 337–357) ask for a mesh in which every element has the same error and the total is the
//! error wanted, and predict the error of an element of size h as ‖e‖_K ∝ h^p, with p the
//! polynomial order (1 for Tet4 / Tri3, 2 for Tet10 / Tri6). They give each element the
//! share ē = η̄ √((‖u‖² + ‖e‖²) / N) with N the number of elements of the *present* mesh.
//! Here the same principle is applied to the elements of the *new* mesh, because their
//! number is what the new sizes decide: cutting element K by the ratio r = h_new / h gives
//! r^-d elements (d = 3, or 2 in 2D), which together have the error energy
//! ‖e‖²_K r^(2p), so each has ‖e‖²_K r^(2p + d). Setting that to one constant c for all,
//!
//! ```text
//! r_K = (c / ‖e‖²_K)^(1 / (2p + d)),   Σ_K ‖e‖²_K r_K^(2p) = (η̄)² (‖u‖² + ‖e‖²)
//! ```
//!
//! fixes c by the target. It is also the mesh with the fewest elements for that total
//! error (set the derivative of Σ r^-d + λ Σ ‖e‖²_K r^(2p) to zero); this form is known
//! from the optimal-mesh literature (e.g. P. Ladevèze, J. P. Pelle, P. Rougeot, 1991;
//! E. Oñate, G. Bugeda, 1993; L. Y. Li, P. Bettess, 1995 — all from memory, to be checked).
//!
//! **Solids and shells together.** A shell element has d = 2 and p of its own (0.9.6). Then the
//! constant is not the same for all: the fewest nodes for the total error need
//!
//! ```text
//!   r_K = (c f_K / ‖e‖²_K)^(1 / (2p + d)),   f_K = n_K d / p
//! ```
//!
//! with n_K the nodes per element (the same derivative, of Σ n_K r^-d). f only matters against that
//! of the other kind, so it is 1 for the solids, and for shells alone.
//!
//! **Near a singularity** the error falls with the smaller exponent of the exact solution
//! instead of p. ZZ 1987 use that exponent for the elements that touch the singular point.
//! SimpleSim does not chase those elements: once found they are left out and keep their
//! size (owner decision 2026-12-21); outside them the stress field is smooth again, so p
//! holds. Before they are found, [`FINEST`] limits how far one pass can go.
//!
//! **Limits per pass** (SimpleSim's choices): sizes change by a factor from [`FINEST`] to
//! [`COARSEST`], and grow away from a small element by at most [`GROWTH`] of the distance,
//! the usual mesh gradation.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::run::{FeMesh, Point, tet_volume, tri_area};

use crate::coupling::cross;
use crate::surface::{norm, sub};

/// The smallest size ratio of one pass.
pub(crate) const FINEST: f64 = 0.3;
/// The same for elements in the thin layer at the edge of a sheet, where the error does not fall until they
/// are small.
const FINEST_IN_LAYER: f64 = 0.1;
/// See [`in_layer`].
const LAYER: f64 = 10.0;
/// The largest size ratio of one pass, and of the overall size over all passes.
pub(crate) const COARSEST: f64 = 1.5;
/// Growth of the size per mm of distance.
const GROWTH: f64 = 0.3;
/// The error the sizes aim at, as a share of the target, so that a prediction that is a
/// little too good does not cost another pass.
const AIM: f64 = 0.85;
/// The part of the node limit the prediction may use.
const NODE_MARGIN: f64 = 0.9;
/// The most a mesh may grow in one pass (nodes), so that a pass made before a sharp corner
/// is known does not spend the whole budget there.
const MOST_GROWTH: f64 = 12.0;

/// The share of the error of shells that at most is to be left when the sizes are chosen again; see [`plan`].
const GAIN: f64 = 0.85;

/// The size of an element as a mesh setting (mm) is the edge of the regular element with
/// its volume (area) over this. Measured with Gmsh 4.13.1 on even meshes: the equivalent
/// edge is 1.16 to 1.23 times the setting for tetrahedra, 0.95 to 1.00 times for triangles
/// (settings from 1/10 to 1/80 of the shape).
const GMSH_TET: f64 = 1.2;
const GMSH_TRI: f64 = 0.98;

/// The size of every element (mm, as a mesh setting; see [`GMSH_TET`]), in the order of the error
/// estimate: shells after solids, and no beams.
pub(crate) fn element_sizes(mesh: &FeMesh) -> Vec<f64> {
    match &mesh.plane {
        Some(frame) => mesh
            .tris
            .iter()
            .map(|t| {
                // Equilateral: area = √3/4 a².
                (tri_area(frame, &mesh.nodes, t).abs() * 4.0 / 3f64.sqrt()).sqrt() / GMSH_TRI
            })
            .collect(),
        None => (mesh.tets.iter())
            .map(|t| {
                // Regular tetrahedron: volume = a³ / (6√2).
                (tet_volume(&mesh.nodes, t).abs() * 6.0 * 2f64.sqrt()).cbrt() / GMSH_TET
            })
            .chain(mesh.shells.tris.iter().map(|t| {
                let [a, b, c] = t.map(|n| mesh.nodes[n]);
                let area = 0.5 * norm(cross(sub(b, a), sub(c, a)));
                (area * 4.0 / 3f64.sqrt()).sqrt() / GMSH_TRI
            }))
            .collect(),
    }
}

/// The corner nodes of element `e`.
pub(crate) fn corners(mesh: &FeMesh, e: usize) -> &[usize] {
    if mesh.is_2d() {
        mesh.tris.get(e).map_or(&[], |t| t.as_slice())
    } else {
        match (mesh.tets.get(e), e.checked_sub(mesh.tets.len())) {
            (Some(t), _) => t.as_slice(),
            (None, Some(shell)) => mesh.shells.tris.get(shell).map_or(&[], |t| t.as_slice()),
            (None, None) => &[],
        }
    }
}

/// What the sizes of one kind of element go by.
#[derive(Debug, Clone, Copy)]
struct Kind {
    /// The polynomial order.
    p: f64,
    /// The dimensions.
    d: f64,
    /// f of the module notes.
    factor: f64,
    /// Elements and nodes of this kind.
    elements: f64,
    nodes: f64,
}

/// The kinds of the elements before and from the first shell element, whose number is the second
/// value.
fn kinds(mesh: &FeMesh) -> ([Kind; 2], usize) {
    let count = mesh.shells.tris.len();
    let on_shells: usize = mesh.shells.parts.iter().map(|p| p.nodes.len()).sum();
    let on_beams: usize = mesh.beams.frames.iter().map(|f| f.nodes.len()).sum();
    let order = |six: bool| if six { 2.0 } else { 1.0 };
    let first = Kind {
        p: order(mesh.is_quadratic()),
        d: if mesh.is_2d() { 2.0 } else { 3.0 },
        factor: 1.0,
        elements: if mesh.is_2d() {
            mesh.tris.len()
        } else {
            mesh.tets.len()
        } as f64,
        nodes: (mesh.nodes.len() - on_shells - on_beams) as f64,
    };
    let mut shell = Kind {
        p: order(!mesh.shells.tri_mid.is_empty()),
        d: 2.0,
        factor: 1.0,
        elements: count as f64,
        nodes: on_shells as f64,
    };
    if first.elements > 0.0 && count > 0 {
        let cost = |k: &Kind| k.nodes / k.elements * k.d / k.p;
        shell.factor = cost(&shell) / cost(&first);
    }
    let from = if mesh.is_2d() {
        usize::MAX
    } else {
        mesh.tets.len()
    };
    ([first, shell], from)
}

/// What is left of the error energy in the thin layer at the edge of a sheet with elements of the size x
/// (over the length in which the layer falls), against very large ones. On the plate held up at its edges
/// (docs/BENCHMARKS.md, section 18) the error energy at x = 68, 33, 16, 8 and 4 is as 1, 0.63, 0.43, 0.22 and
/// 0.06; this gives 1, 0.77, 0.50, 0.27 and 0.11.
fn in_layer(x: f64) -> f64 {
    (x / (x + LAYER)).powi(2)
}

/// What the sizes must respect.
pub(crate) struct Limits<'a> {
    /// The target error (%).
    pub target_percent: f64,
    /// The node limit.
    pub max_nodes: f64,
    /// The smallest element size typed by the user (mm).
    pub min_size: Option<f64>,
    /// Elements that keep their size and do not count (sharp corners).
    pub left_out: &'a [bool],
    /// Elements that do not count either, but become finer with those around them; see
    /// `super::shrinks`.
    pub follows: &'a [bool],
}

/// The next mesh.
pub(crate) struct Plan {
    /// Size at every node (mm).
    pub node_size: Vec<f64>,
    /// Expected error over the present one (energy norm, the counted elements).
    pub error_ratio: f64,
    /// The node limit, not the target, decided the sizes.
    pub limited_by_nodes: bool,
    /// Some sizes were raised to the user's smallest element size.
    pub held_by_min_size: bool,
}

/// Works out the next sizes. `None` when nothing has an error (nothing to do).
pub(crate) fn plan(mesh: &FeMesh, est: &ErrorEstimate, limits: &Limits) -> Option<Plan> {
    let h = element_sizes(mesh);
    let (kinds, shells_from) = kinds(mesh);
    let kind = |e: usize| &kinds[usize::from(e >= shells_from)];
    let e2 = &est.element_error_energy;
    let is = |list: &[bool], e: usize| list.get(e).copied().unwrap_or(false);
    let counted = |e: usize| !is(limits.left_out, e) && !is(limits.follows, e);
    let n = h.len();
    if n == 0 || e2.len() != n {
        return None;
    }
    let (mut error, mut total, mut worst) = (0.0, 0.0, 0.0_f64);
    for e in (0..n).filter(|&e| counted(e)) {
        error += e2[e];
        total += e2[e] + est.element_energy[e];
        worst = worst.max(e2[e]);
    }
    if !(error > 0.0 && error.is_finite() && worst > 0.0) {
        return None;
    }
    let power = |k: &Kind| 1.0 / (2.0 * k.p + k.d);
    let layer = |e: usize| est.in_edge_layer.get(&e).copied();
    // The part of the error energy that is left at the size ratio r.
    let left = |e: usize, r: f64| match layer(e) {
        Some(x) => in_layer(r * x) / in_layer(x),
        None => r.powf(2.0 * kind(e).p),
    };
    let ratio = |c: f64, e: usize| -> f64 {
        if !counted(e) {
            1.0
        } else if e2[e] > 0.0 {
            let k = kind(e);
            let r = (c * k.factor / e2[e]).powf(power(k));
            match layer(e) {
                // The size that leaves as much of the error as this ratio does elsewhere.
                Some(x) if r < 1.0 => {
                    let root = (r.powf(2.0 * k.p) * in_layer(x)).sqrt();
                    (LAYER * root / (1.0 - root) / x).clamp(FINEST_IN_LAYER, COARSEST)
                }
                _ => r.clamp(FINEST, COARSEST),
            }
        } else {
            COARSEST
        }
    };
    let expected = |c: f64| -> f64 {
        (0..n)
            .filter(|&e| counted(e))
            .map(|e| e2[e] * left(e, ratio(c, e)))
            .sum()
    };
    let wanted = (AIM * limits.target_percent / 100.0).powi(2) * total;
    // `expected` rises with c: between "everything as fine as allowed" and "as coarse".
    let (mut low, mut high) = (f64::INFINITY, 0.0_f64);
    for (i, k) in kinds.iter().enumerate().filter(|(_, k)| k.elements > 0.0) {
        let own = if i == 0 {
            0..shells_from.min(n)
        } else {
            shells_from..n
        };
        let positive = e2[own.clone()].iter().copied().filter(|v| *v > 0.0);
        let least = positive.fold(f64::INFINITY, f64::min);
        let worst = own.filter(|&e| counted(e)).fold(0.0, |w, e| e2[e].max(w));
        low = low.min(least * FINEST.powf(1.0 / power(k)) / k.factor);
        high = high.max(worst * COARSEST.powf(1.0 / power(k)) / k.factor);
    }
    let low = low.max(f64::MIN_POSITIVE);
    let c_target = bisect(low, high, 60, |c| expected(c) <= wanted);

    let edges = node_links(mesh);
    let sizes_at = |c: f64| -> (Vec<f64>, bool) {
        let ratios: Vec<f64> = (0..n).map(|e| ratio(c, e)).collect();
        let mut size = node_sizes(mesh, &h, &ratios, limits);
        let mut held = false;
        if let Some(m) = limits.min_size {
            for s in size.iter_mut().map(|(s, _)| s) {
                if *s < m * 0.999 {
                    *s = m;
                    held = true;
                }
            }
        }
        (grade(mesh, &edges, size), held)
    };
    let present = mesh.nodes.len() as f64;
    let nodes_at = |size: &[f64]| -> f64 {
        let mut count = [0.0; 2];
        for (e, he) in h.iter().enumerate() {
            let c = corners(mesh, e);
            let d = kind(e).d;
            count[usize::from(e >= shells_from)] +=
                c.iter().map(|&v| (he / size[v]).powf(d)).sum::<f64>() / c.len() as f64;
        }
        // The nodes of beams stay.
        let fixed = present - kinds[0].nodes - kinds[1].nodes;
        (kinds.iter().zip(count))
            .filter(|(k, _)| k.elements > 0.0)
            .fold(fixed, |sum, (k, count)| sum + k.nodes * count / k.elements)
    };
    let cap = NODE_MARGIN * limits.max_nodes;
    let most = cap.min(MOST_GROWTH * present);
    let error_after = |size: &[f64]| -> f64 {
        let mut after = 0.0;
        for e in (0..n).filter(|&e| counted(e)) {
            let c = corners(mesh, e);
            let new = c.iter().map(|&v| size[v]).sum::<f64>() / c.len() as f64;
            after += e2[e] * left(e, new / h[e]);
        }
        after
    };
    let (mut size, mut held) = sizes_at(c_target);
    // A node takes the mean of its elements, so where fine and coarse ones are side by side some of the
    // error stays. For shells just above the target it then looked as if no finer mesh would help.
    let stuck = |after: f64| after > (super::NO_BETTER * super::NO_BETTER) * error;
    let c_target = if kinds[1].elements > 0.0 && !held && stuck(error_after(&size)) {
        let enough = wanted.max(GAIN * GAIN * error);
        let c = bisect(low, c_target, 20, |c| error_after(&sizes_at(c).0) <= enough);
        (size, held) = sizes_at(c);
        c
    } else {
        c_target
    };
    let mut limited_by_nodes = false;
    if nodes_at(&size) > most {
        limited_by_nodes = most >= cap;
        let c = bisect(c_target, high, 20, |c| nodes_at(&sizes_at(c).0) > most);
        (size, held) = sizes_at(c);
    }
    let after = error_after(&size);
    Some(Plan {
        node_size: size,
        error_ratio: (after / error).sqrt(),
        limited_by_nodes,
        held_by_min_size: held,
    })
}

/// The c between `low` and `high` where `below` turns false, by halving on a log scale.
fn bisect(mut low: f64, mut high: f64, steps: usize, below: impl Fn(f64) -> bool) -> f64 {
    for _ in 0..steps {
        let mid = (low.ln() * 0.5 + high.ln() * 0.5).exp();
        if below(mid) { low = mid } else { high = mid }
    }
    high
}

/// The size at each node (geometric mean over its elements) and whether it is fixed (a
/// node of a left-out element takes the mean of those elements only and keeps it). Elements that
/// follow say something only where there are no others.
fn node_sizes(mesh: &FeMesh, h: &[f64], ratio: &[f64], limits: &Limits) -> Vec<(f64, bool)> {
    let mut sum = vec![(0.0_f64, 0u32); mesh.nodes.len()];
    let mut kept = vec![(0.0_f64, 0u32); mesh.nodes.len()];
    let mut inside = vec![
        (0.0_f64, 0u32);
        if limits.follows.contains(&true) {
            sum.len()
        } else {
            0
        }
    ];
    for (e, (&he, &r)) in h.iter().zip(ratio).enumerate() {
        let out = limits.left_out.get(e).copied().unwrap_or(false);
        let follows = limits.follows.get(e).copied().unwrap_or(false);
        for &v in corners(mesh, e) {
            let to = if out {
                &mut kept[v]
            } else if follows {
                &mut inside[v]
            } else {
                &mut sum[v]
            };
            to.0 += (he * r).max(f64::MIN_POSITIVE).ln();
            to.1 += 1;
        }
    }
    for (s, i) in sum.iter_mut().zip(&inside).filter(|(s, _)| s.1 == 0) {
        *s = *i;
    }
    sum.iter()
        .zip(&kept)
        .map(|(s, k)| {
            if k.1 > 0 {
                ((k.0 / f64::from(k.1)).exp(), true)
            } else if s.1 > 0 {
                ((s.0 / f64::from(s.1)).exp(), false)
            } else {
                // A mid-edge node: not used by the size field.
                (1.0, true)
            }
        })
        .collect()
}

/// The corner-to-corner links of the mesh with their lengths, as compressed rows.
struct Links {
    start: Vec<usize>,
    to: Vec<(usize, f64)>,
}

fn node_links(mesh: &FeMesh) -> Links {
    let elements = mesh.element_count();
    let mut pairs: Vec<(usize, usize)> = Vec::with_capacity(12 * elements);
    for e in 0..elements {
        let c = corners(mesh, e);
        for (i, &a) in c.iter().enumerate() {
            for &b in &c[i + 1..] {
                pairs.push((a, b));
                pairs.push((b, a));
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let mut start = vec![0usize; mesh.nodes.len() + 1];
    for (a, _) in &pairs {
        start[a + 1] += 1;
    }
    for i in 0..mesh.nodes.len() {
        start[i + 1] += start[i];
    }
    let to = pairs
        .iter()
        .map(|&(a, b)| (b, distance(mesh.nodes[a], mesh.nodes[b])))
        .collect();
    Links { start, to }
}

pub(crate) fn distance(a: Point, b: Point) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// A node waiting in the queue of [`grade`], smallest size first.
struct Waiting(f64, usize);

impl PartialEq for Waiting {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Waiting {}
impl PartialOrd for Waiting {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Waiting {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .total_cmp(&self.0)
            .then_with(|| other.1.cmp(&self.1))
    }
}

/// Lowers sizes so that none is larger than a neighbour's plus [`GROWTH`] times the
/// distance (shortest paths from the smallest sizes outward). Fixed nodes stay.
fn grade(mesh: &FeMesh, links: &Links, start: Vec<(f64, bool)>) -> Vec<f64> {
    let mut size: Vec<f64> = start.iter().map(|s| s.0).collect();
    let mut queue: BinaryHeap<Waiting> = (0..mesh.nodes.len())
        .filter(|&i| links.start[i + 1] > links.start[i])
        .map(|i| Waiting(size[i], i))
        .collect();
    while let Some(Waiting(s, i)) = queue.pop() {
        if s > size[i] {
            continue;
        }
        for &(j, length) in &links.to[links.start[i]..links.start[i + 1]] {
            let most = s + GROWTH * length;
            if most < size[j] && !start[j].1 {
                size[j] = most;
                queue.push(Waiting(most, j));
            }
        }
    }
    size
}
