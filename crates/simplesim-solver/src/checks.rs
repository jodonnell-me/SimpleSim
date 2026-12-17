//! Solve checks: is the part held against rigid-body motion (before solving), and are
//! the answer and the forces right (after solving).

use crate::constraints::NodeFrame;
use simplesim_core::run::{Point, SolveChecks, bounds_of};

/// A rigid motion counts as free when its eigenvalue of the 6 x 6 "restraint" matrix is
/// below this fraction of the largest one (a scaled numerical-rank tolerance).
const RANK_TOLERANCE: f64 = 1e-9;

const SLIDES: [&str; 3] = ["slide in X", "slide in Y", "slide in Z"];
const SPINS: [&str; 3] = ["spin about X", "spin about Y", "spin about Z"];

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Eigen-decomposition of a symmetric 6 x 6 matrix by cyclic Jacobi rotations
/// (Golub & Van Loan, *Matrix Computations*, 4th ed., sec. 8.5.2). Returns the
/// eigenvalues and the matrix whose columns are the eigenvectors.
fn jacobi_eigen(mut a: [[f64; 6]; 6]) -> ([f64; 6], [[f64; 6]; 6]) {
    let mut v = [[0.0; 6]; 6];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..60 {
        let off: f64 = (0..6)
            .flat_map(|i| (0..6).map(move |j| (i, j)))
            .filter(|(i, j)| i != j)
            .map(|(i, j)| a[i][j] * a[i][j])
            .sum();
        let diag: f64 = (0..6).map(|i| a[i][i] * a[i][i]).sum();
        if off <= 1e-30 * diag.max(f64::MIN_POSITIVE) {
            break;
        }
        for p in 0..5 {
            for q in p + 1..6 {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..6 {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..6 {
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
/// Returns `None` if the part is held, otherwise a plain-English message naming the
/// free motions.
pub(crate) fn free_motion_message(nodes: &[Point], frames: &[Option<NodeFrame>]) -> Option<String> {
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
    let (values, vectors) = jacobi_eigen(g);
    let max = values.iter().copied().fold(0.0_f64, f64::max);
    let free: Vec<usize> = (0..6)
        .filter(|&k| values[k].is_nan() || values[k] <= RANK_TOLERANCE * max)
        .collect();
    if free.is_empty() {
        return None;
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
    }
}
