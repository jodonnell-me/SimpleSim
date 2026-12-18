//! Solve checks: is the part held against rigid-body motion (before solving), and are
//! the answer and the forces right (after solving).

use crate::constraints::NodeFrame;
use crate::hinge::HingeAxis;
use simplesim_core::run::{PlaneFrame, Point, SolveChecks, bounds_of};

/// A rigid motion counts as free when its eigenvalue of the 6 x 6 "restraint" matrix is
/// below this fraction of the largest one, i.e. its singular value is below 1e-6 of the
/// largest. Deliberately tight: a false "free" verdict blocks the run, while a borderline
/// case that slips through is caught by the check after solving.
const RANK_TOLERANCE: f64 = 1e-12;

const SLIDES: [&str; 3] = ["slide in X", "slide in Y", "slide in Z"];
const SPINS: [&str; 3] = ["spin about X", "spin about Y", "spin about Z"];

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Eigen-decomposition of a symmetric N x N matrix by cyclic Jacobi rotations
/// (Golub & Van Loan, *Matrix Computations*, 4th ed., sec. 8.5.2). Returns the
/// eigenvalues and the matrix whose columns are the eigenvectors.
fn jacobi_eigen<const N: usize>(mut a: [[f64; N]; N]) -> ([f64; N], [[f64; N]; N]) {
    let mut v = [[0.0; N]; N];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..60 {
        let off: f64 = (0..N)
            .flat_map(|i| (0..N).map(move |j| (i, j)))
            .filter(|(i, j)| i != j)
            .map(|(i, j)| a[i][j] * a[i][j])
            .sum();
        let diag: f64 = (0..N).map(|i| a[i][i] * a[i][i]).sum();
        if off <= 1e-30 * diag.max(f64::MIN_POSITIVE) {
            break;
        }
        for p in 0..N.saturating_sub(1) {
            for q in p + 1..N {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..N {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..N {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let (vp, vq) = (row[p], row[q]);
                    row[p] = c * vp - s * vq;
                    row[q] = s * vp + c * vq;
                }
            }
        }
    }
    (std::array::from_fn(|i| a[i][i]), v)
}

fn join_phrases(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Finds the rigid-body motions the supports do not stop. The six motions (3 slides,
/// 3 spins about the mesh centroid, spins scaled by the part size) are tested against
/// the constrained directions `n` at each node: a motion u(x) is stopped if some
/// `n . u(x_node)` is not zero. With rows `[n, (x - c) x n / L]` of the restraint matrix
/// A, motion m is `A m`; the motions that no row sees are the null space of
/// `G = A^T A`, found from its eigenvectors with (nearly) zero eigenvalue.
///
/// Elastic supports count too: `springs` gives, per node, the directions its springs
/// hold as a positive semi-definite 3 x 3 matrix S with trace 1 (n ⊗ n on a flat face,
/// see `springs::restraint_blocks`); it adds Aᵀ S A to `G`, with A = [I, −[r]× / L] the
/// map from the six motions to the node's movement. (For S = n ⊗ n this is exactly the
/// row of a roller in direction n.)
///
/// Returns `None` if the part is held, otherwise a plain-English message naming the
/// free motions. When the only free motion is a turn about one of the `hinges` axes,
/// the message says so ("The part can turn about the hinge axis \u{2014} add a fixture
/// or load path to stop it.").
pub(crate) fn free_motion_message(
    nodes: &[Point],
    frames: &[Option<NodeFrame>],
    springs: &[(usize, [[f64; 3]; 3])],
    hinges: &[HingeAxis],
) -> Option<String> {
    let (lo, hi) = bounds_of(nodes)?;
    let size = (0..3).map(|i| hi[i] - lo[i]).fold(0.0_f64, f64::max);
    let size = if size > 0.0 { size } else { 1.0 };
    let c: Point =
        std::array::from_fn(|i| nodes.iter().map(|p| p[i]).sum::<f64>() / nodes.len() as f64);
    let mut g = [[0.0; 6]; 6];
    for (node, frame) in frames.iter().enumerate() {
        let Some(fr) = frame else { continue };
        let r = [
            nodes[node][0] - c[0],
            nodes[node][1] - c[1],
            nodes[node][2] - c[2],
        ];
        for n in &fr.t[fr.n_free..3] {
            let m = cross(r, *n);
            let row = [n[0], n[1], n[2], m[0] / size, m[1] / size, m[2] / size];
            for i in 0..6 {
                for j in 0..6 {
                    g[i][j] += row[i] * row[j];
                }
            }
        }
    }
    for (node, sm) in springs {
        let Some(p) = nodes.get(*node) else { continue };
        let r = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
        // A: 3 x 6. A spin θ moves the node by θ × r = −[r]× θ, and the motion vector
        // holds θ · size.
        let rx = [[0.0, -r[2], r[1]], [r[2], 0.0, -r[0]], [-r[1], r[0], 0.0]];
        let mut a = [[0.0; 6]; 3];
        for i in 0..3 {
            a[i][i] = 1.0;
            for j in 0..3 {
                a[i][3 + j] = -rx[i][j] / size;
            }
        }
        for i in 0..6 {
            for j in 0..6 {
                let mut v = 0.0;
                for p in 0..3 {
                    for q in 0..3 {
                        v += a[p][i] * sm[p][q] * a[q][j];
                    }
                }
                g[i][j] += v;
            }
        }
    }
    let (values, vectors) = jacobi_eigen(g);
    let max = values.iter().copied().fold(0.0_f64, f64::max);
    let free: Vec<usize> = (0..6)
        .filter(|&k| values[k].is_nan() || values[k] <= RANK_TOLERANCE * max)
        .collect();
    if free.is_empty() {
        return None;
    }
    // One free motion that is the turn about a hinge axis: u = d × (x − o), which is the
    // motion vector (t, θ size) with t = d × (c − o) and θ = d.
    if let [k] = free[..] {
        for h in hinges {
            let d = h.direction;
            let t = cross(
                d,
                [c[0] - h.origin[0], c[1] - h.origin[1], c[2] - h.origin[2]],
            );
            let m = [t[0], t[1], t[2], d[0] * size, d[1] * size, d[2] * size];
            let len2: f64 = m.iter().map(|v| v * v).sum();
            let proj: f64 = (0..6).map(|i| m[i] * vectors[i][k]).sum();
            if len2 > 0.0 && proj * proj > 0.99 * len2 {
                return Some(
                    "The part can turn about the hinge axis \u{2014} add a fixture or load \
                     path to stop it."
                        .into(),
                );
            }
        }
    }
    // Projector onto the free motions; name each axis motion it contains.
    let share = |m: usize| -> f64 { free.iter().map(|&k| vectors[m][k] * vectors[m][k]).sum() };
    let mut named: Vec<usize> = (0..6).filter(|&m| share(m) > 0.5).collect();
    if named.is_empty() {
        // A tilted motion: name the axis motion it is mostly made of.
        if let Some(m) = (0..6).max_by(|&a, &b| share(a).total_cmp(&share(b))) {
            named.push(m);
        }
    }
    let phrases: Vec<&str> = named
        .iter()
        .map(|&m| if m < 3 { SLIDES[m] } else { SPINS[m - 3] })
        .collect();
    Some(format!(
        "The part can {} \u{2014} add a fixture or roller.",
        join_phrases(&phrases)
    ))
}

/// The 2D form of [`free_motion_message`]. `local` are the node positions in section
/// coordinates (u, v); the frames' directions are in section axes (u, v, n), and only
/// their in-plane parts count (the out-of-plane direction is fixed at every node by the
/// 2D solve itself). Plane studies have three rigid motions: slides along u and v and a
/// spin in the plane about the centroid (scaled by the part size). Axisymmetric studies
/// have one: a slide along the axis (v); a radial shift or a spin would stretch the
/// hoops, so they are not free. `frame` names the slides by world axis when they line up
/// with one.
///
/// Elastic supports count too, as in [`free_motion_message`]: `springs` gives per node
/// its restraint matrix (trace 1) in section axes (u, v, n); its (u, v) block is used.
pub(crate) fn free_motion_message_2d(
    local: &[[f64; 2]],
    frames: &[Option<NodeFrame>],
    springs: &[(usize, [[f64; 3]; 3])],
    axisymmetric: bool,
    frame: &PlaneFrame,
) -> Option<String> {
    let held_axially = |fr: &NodeFrame| fr.t[fr.n_free..3].iter().any(|n| n[1].abs() > 1e-9);
    let spring_axially = springs.iter().any(|(_, s)| s[1][1] > 1e-9);
    if axisymmetric {
        return if spring_axially || frames.iter().flatten().any(held_axially) {
            None
        } else {
            Some("The part can slide along the axis \u{2014} add a fixture or roller.".into())
        };
    }
    let n = local.len().max(1) as f64;
    let c = [
        local.iter().map(|p| p[0]).sum::<f64>() / n,
        local.iter().map(|p| p[1]).sum::<f64>() / n,
    ];
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in local {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let size = if size > 0.0 { size } else { 1.0 };
    let mut g = [[0.0; 3]; 3];
    for (node, fr) in frames.iter().enumerate() {
        let Some(fr) = fr else { continue };
        let r = [local[node][0] - c[0], local[node][1] - c[1]];
        for d in &fr.t[fr.n_free..3] {
            // Motion (a, b, θ): u = (a − θ r_v, b + θ r_u); seen by d as d·u.
            let row = [d[0], d[1], (r[0] * d[1] - r[1] * d[0]) / size];
            for i in 0..3 {
                for j in 0..3 {
                    g[i][j] += row[i] * row[j];
                }
            }
        }
    }
    for (node, sm) in springs {
        let Some(p) = local.get(*node) else { continue };
        let r = [p[0] - c[0], p[1] - c[1]];
        // A: 2 x 3, u = (a − θ r_v, b + θ r_u), θ times the size in the motion vector.
        let a = [[1.0, 0.0, -r[1] / size], [0.0, 1.0, r[0] / size]];
        for i in 0..3 {
            for j in 0..3 {
                let mut v = 0.0;
                for p in 0..2 {
                    for q in 0..2 {
                        v += a[p][i] * sm[p][q] * a[q][j];
                    }
                }
                g[i][j] += v;
            }
        }
    }
    let (values, vectors) = jacobi_eigen(g);
    let max = values.iter().copied().fold(0.0_f64, f64::max);
    let free: Vec<usize> = (0..3)
        .filter(|&k| values[k].is_nan() || values[k] <= RANK_TOLERANCE * max)
        .collect();
    if free.is_empty() {
        return None;
    }
    let mut phrases: Vec<String> = Vec::new();
    // Free slides: the translation parts of the free motions, named per direction.
    let mut slides: Vec<[f64; 2]> = Vec::new();
    let mut spin = false;
    for &k in &free {
        let (a, b, th) = (vectors[0][k], vectors[1][k], vectors[2][k]);
        if th * th > 0.5 {
            spin = true;
        } else {
            slides.push([a, b]);
        }
    }
    let axis_name = |d: [f64; 2]| -> String {
        let w: [f64; 3] = std::array::from_fn(|i| d[0] * frame.u[i] + d[1] * frame.v[i]);
        let len = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        match (0..3).find(|&i| len > 0.0 && w[i].abs() > 0.999 * len) {
            Some(i) => SLIDES[i].to_string(),
            None => "slide in the plane of the 2D shape".to_string(),
        }
    };
    if slides.len() >= 2 {
        phrases.push(axis_name([1.0, 0.0]));
        phrases.push(axis_name([0.0, 1.0]));
    } else if let Some(d) = slides.first() {
        phrases.push(axis_name(*d));
    }
    if spin {
        phrases.push("spin in the plane of the 2D shape".to_string());
    }
    phrases.dedup();
    let refs: Vec<&str> = phrases.iter().map(String::as_str).collect();
    Some(format!(
        "The part can {} \u{2014} add a fixture or roller.",
        join_phrases(&refs)
    ))
}

/// Relative residual |r| / |b| (Euclidean norms), with r = K x - b given.
pub(crate) fn relative_residual(r_norm: f64, b_norm: f64) -> f64 {
    if b_norm > 0.0 {
        r_norm / b_norm
    } else {
        r_norm
    }
}

/// Force balance |applied + reaction| / scale, where scale is the largest of |applied|,
/// |reaction| and the sum of the nodal force magnitudes (so that a pure torque, whose
/// forces cancel, is judged against the forces it really applies); 0 if all are 0.
pub(crate) fn force_balance(applied: Point, reaction: Point, force_scale: f64) -> f64 {
    let norm = |v: Point| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let sum = [
        applied[0] + reaction[0],
        applied[1] + reaction[1],
        applied[2] + reaction[2],
    ];
    let scale = norm(applied).max(norm(reaction)).max(force_scale);
    if scale > 0.0 { norm(sum) / scale } else { 0.0 }
}

/// Bundles the two numbers.
pub(crate) fn make_checks(residual: f64, force_balance: f64) -> SolveChecks {
    SolveChecks {
        residual,
        force_balance,
        free_parts: None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::constraints::Constraints;

    /// Nodes of a 1000 mm bar along X (cross-section 10 x 10 mm) plus extra nodes;
    /// returns the frames after `setup` has added constraints.
    fn frames_for(
        extra: &[Point],
        setup: impl FnOnce(&mut Constraints, &[Point]),
    ) -> (Vec<Point>, Vec<Option<NodeFrame>>) {
        let mut nodes: Vec<Point> = Vec::new();
        for x in [0.0, 1000.0] {
            for (y, z) in [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (10.0, 10.0)] {
                nodes.push([x, y, z]);
            }
        }
        nodes.extend_from_slice(extra);
        let mut c = Constraints::new(nodes.len());
        setup(&mut c, &nodes);
        (nodes.clone(), c.into_frames())
    }

    fn fix(c: &mut Constraints, node: usize) {
        for k in 0..3 {
            let mut e = [0.0; 3];
            e[k] = 1.0;
            c.add(node, e, 0.0, None).unwrap();
        }
    }

    /// Roller on the x = 0 face (nodes 0..4) held only by a tiny ring of eight fixed
    /// nodes, radius 0.25 mm, around the X axis: nothing is free.
    #[test]
    fn a_tiny_ring_still_holds_the_spin() {
        let ring: Vec<Point> = (0..8)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 8.0;
                [0.0, 5.0 + 0.25 * a.cos(), 5.0 + 0.25 * a.sin()]
            })
            .collect();
        let (nodes, frames) = frames_for(&ring, |c, _| {
            for n in 0..4 {
                c.add(n, [1.0, 0.0, 0.0], 0.0, None).unwrap();
            }
            for n in 8..16 {
                fix(c, n);
            }
        });
        assert_eq!(free_motion_message(&nodes, &frames, &[], &[]), None);
    }

    /// Three fixed nodes 0.1 mm apart on a 1000 mm part hold all six motions.
    #[test]
    fn a_tiny_fixed_patch_holds_everything() {
        let patch = [[0.0, 5.0, 5.0], [0.0, 5.1, 5.0], [0.0, 5.0, 5.1]];
        let (nodes, frames) = frames_for(&patch, |c, _| {
            for n in 8..11 {
                fix(c, n);
            }
        });
        assert_eq!(free_motion_message(&nodes, &frames, &[], &[]), None);
    }

    /// Two fixed nodes on the X axis still let the bar spin about X.
    #[test]
    fn a_genuine_free_spin_is_flagged() {
        let pins = [[0.0, 5.0, 5.0], [1000.0, 5.0, 5.0]];
        let (nodes, frames) = frames_for(&pins, |c, _| {
            fix(c, 8);
            fix(c, 9);
        });
        let text = free_motion_message(&nodes, &frames, &[], &[]).unwrap();
        assert!(
            text.contains("spin about X") && !text.contains("slide"),
            "{text}"
        );
    }
}
