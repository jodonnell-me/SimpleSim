//! EXPERIMENT ONLY (branch `exp/solver-speed`, not for `main`): switches that change how
//! the linear system is ordered and factorised, to measure other ways of solving. Every
//! switch is read from an environment variable; with none set, the solve is exactly
//! today's (nested dissection, f64 Cholesky).
//!
//! - `SIMPLESIM_EXP_ORDER`: `nd` (default, our nested dissection), `amd-node` (faer's AMD on
//!   the node graph, then node after node), `faer-amd` (faer's own AMD on the whole
//!   equation matrix inside its symbolic Cholesky), `file:PATH` (node order read from a
//!   file, one global node number per line; used for a METIS order made outside the
//!   repository).
//! - `SIMPLESIM_EXP_PRECISION`: `f64` (default), `f32-refine` (factor in f32, iterative
//!   refinement in f64), `f32-pcg` (factor in f32, conjugate gradients in f64 with the f32
//!   factor as preconditioner), `pcg-jacobi` (approximate method: CG with a 3 x 3 block
//!   Jacobi preconditioner, no factorisation).
//! - `SIMPLESIM_EXP_TARGET`: relative residual the iterative variants stop at (default
//!   1e-10).
//! - `SIMPLESIM_EXP_DUMP_GRAPH=PATH`: writes the node graph of the nodes with free
//!   equations (text: `n m`, then one line of neighbours per node, 1-based, METIS graph
//!   format) and `PATH.map` (the global node number of each line).
//!
//! What happened is written to the error output as lines starting with `EXP `.

use crate::ordering::NodeGraph;
use faer::dyn_stack::{MemBuffer, MemStack};
use faer::sparse::SymbolicSparseColMatRef;
use faer::sparse::linalg::amd;
use std::io::Write;

/// Which equation order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Order {
    /// Our nested dissection (today).
    NestedDissection,
    /// faer's AMD on the node graph.
    AmdNode,
    /// faer's AMD on the whole equation matrix (inside the symbolic factorisation).
    FaerAmd,
    /// Node order from a file.
    File(String),
}

/// Which factorisation precision / method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Precision {
    /// f64 Cholesky (today).
    F64,
    /// f32 Cholesky, iterative refinement in f64.
    F32Refine,
    /// f32 Cholesky as the preconditioner of conjugate gradients in f64.
    F32Pcg,
    /// Conjugate gradients with a block-Jacobi preconditioner (approximate method).
    PcgJacobi,
}

pub(crate) fn order() -> Order {
    match std::env::var("SIMPLESIM_EXP_ORDER").ok().as_deref() {
        Some("amd-node") => Order::AmdNode,
        Some("faer-amd") => Order::FaerAmd,
        Some(s) if s.starts_with("file:") => Order::File(s.trim_start_matches("file:").to_string()),
        _ => Order::NestedDissection,
    }
}

pub(crate) fn precision() -> Precision {
    match std::env::var("SIMPLESIM_EXP_PRECISION").ok().as_deref() {
        Some("f32-refine") => Precision::F32Refine,
        Some("f32-pcg") => Precision::F32Pcg,
        Some("pcg-jacobi") => Precision::PcgJacobi,
        _ => Precision::F64,
    }
}

pub(crate) fn target() -> f64 {
    std::env::var("SIMPLESIM_EXP_TARGET")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1e-10)
}

/// The active nodes in local numbering: `(global of each local, local of each global)`.
fn local_numbering(active: &[bool]) -> (Vec<usize>, Vec<usize>) {
    let mut to_global = Vec::new();
    let mut to_local = vec![usize::MAX; active.len()];
    for (v, &a) in active.iter().enumerate() {
        if a {
            to_local[v] = to_global.len();
            to_global.push(v);
        }
    }
    (to_global, to_local)
}

/// The graph of the active nodes, local numbering, compressed columns (sorted).
fn local_graph(graph: &NodeGraph, active: &[bool]) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let (to_global, to_local) = local_numbering(active);
    let mut col_ptr = Vec::with_capacity(to_global.len() + 1);
    let mut row_idx = Vec::new();
    col_ptr.push(0);
    for &v in &to_global {
        for &w in &graph.adj[graph.xadj[v]..graph.xadj[v + 1]] {
            if active[w] {
                row_idx.push(to_local[w]);
            }
        }
        col_ptr.push(row_idx.len());
    }
    (to_global, col_ptr, row_idx)
}

/// faer's AMD on the whole node graph of the active nodes. `None` if faer refuses.
pub(crate) fn amd_node(graph: &NodeGraph, active: &[bool]) -> Option<Vec<usize>> {
    let (to_global, col_ptr, row_idx) = local_graph(graph, active);
    let m = to_global.len();
    let mut perm = vec![0usize; m];
    let mut perm_inv = vec![0usize; m];
    let pattern = SymbolicSparseColMatRef::new_checked(m, m, &col_ptr, None, &row_idx);
    let mut mem = MemBuffer::try_new(amd::order_scratch::<usize>(m, row_idx.len())).ok()?;
    amd::order(
        &mut perm,
        &mut perm_inv,
        pattern,
        amd::Control::default(),
        MemStack::new(&mut mem),
    )
    .ok()?;
    Some(perm.iter().map(|&i| to_global[i]).collect())
}

/// Reads a node order (one global node number per line), keeping the active nodes.
pub(crate) fn read_order(path: &str, active: &[bool]) -> Option<Vec<usize>> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut order = Vec::new();
    for line in text.lines() {
        let v: usize = line.trim().parse().ok()?;
        if *active.get(v)? {
            order.push(v);
        }
    }
    Some(order)
}

/// Writes the graph of the active nodes in METIS format, and `PATH.map`.
pub(crate) fn dump_graph(graph: &NodeGraph, active: &[bool]) {
    let Ok(path) = std::env::var("SIMPLESIM_EXP_DUMP_GRAPH") else {
        return;
    };
    let (to_global, col_ptr, row_idx) = local_graph(graph, active);
    let write = || -> std::io::Result<()> {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        writeln!(f, "{} {}", to_global.len(), row_idx.len() / 2)?;
        for c in 0..to_global.len() {
            let mut first = true;
            for &r in &row_idx[col_ptr[c]..col_ptr[c + 1]] {
                if !first {
                    write!(f, " ")?;
                }
                write!(f, "{}", r + 1)?;
                first = false;
            }
            writeln!(f)?;
        }
        let mut m = std::io::BufWriter::new(std::fs::File::create(format!("{path}.map"))?);
        for v in &to_global {
            writeln!(m, "{v}")?;
        }
        Ok(())
    };
    match write() {
        Ok(()) => eprintln!("EXP graph written to {path}"),
        Err(e) => eprintln!("EXP graph not written: {e}"),
    }
}

/// Euclidean norm.
pub(crate) fn norm(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// Dot product.
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Iterative refinement: `x += M⁻¹ (b − K x)` until the relative residual is at most
/// `target` or stops falling. `apply` solves with the approximate factor in place.
/// Returns `x` and the residual after each round.
pub(crate) fn refine(
    mul: &dyn Fn(&[f64]) -> Vec<f64>,
    apply: &mut dyn FnMut(&mut [f64]),
    b: &[f64],
    target: f64,
    max_rounds: usize,
) -> (Vec<f64>, Vec<f64>) {
    let b_norm = norm(b).max(f64::MIN_POSITIVE);
    let mut x = vec![0.0; b.len()];
    let mut r = b.to_vec();
    let mut history = Vec::new();
    for _ in 0..max_rounds {
        let mut d = r.clone();
        apply(&mut d);
        for (xi, di) in x.iter_mut().zip(&d) {
            *xi += di;
        }
        let kx = mul(&x);
        for i in 0..r.len() {
            r[i] = b[i] - kx[i];
        }
        let rel = norm(&r) / b_norm;
        let stalled = history.last().is_some_and(|&p: &f64| rel > 0.5 * p);
        history.push(rel);
        if rel <= target || !rel.is_finite() || stalled {
            break;
        }
    }
    (x, history)
}

/// Preconditioned conjugate gradients (Hestenes & Stiefel 1952; Saad 2003, "Iterative
/// Methods for Sparse Linear Systems", 2nd ed., algorithm 9.1) from x = 0 until the
/// relative residual |b − K x| / |b| is at most `target`. Returns `x` and the residual
/// history (true residual recomputed at the end).
pub(crate) fn pcg(
    mul: &dyn Fn(&[f64]) -> Vec<f64>,
    apply: &mut dyn FnMut(&mut [f64]),
    b: &[f64],
    target: f64,
    max_iter: usize,
) -> (Vec<f64>, Vec<f64>, usize) {
    let n = b.len();
    let b_norm = norm(b).max(f64::MIN_POSITIVE);
    let mut x = vec![0.0; n];
    let mut r = b.to_vec();
    let mut z = r.clone();
    apply(&mut z);
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let mut history = Vec::new();
    let mut iters = 0;
    for _ in 0..max_iter {
        iters += 1;
        let q = mul(&p);
        let alpha = rz / dot(&p, &q);
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * q[i];
        }
        let rel = norm(&r) / b_norm;
        history.push(rel);
        if rel <= target || !rel.is_finite() {
            break;
        }
        z.copy_from_slice(&r);
        apply(&mut z);
        let rz_new = dot(&r, &z);
        let beta = rz_new / rz;
        rz = rz_new;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
    }
    let kx = mul(&x);
    let true_rel = norm(&b.iter().zip(&kx).map(|(a, c)| a - c).collect::<Vec<_>>()) / b_norm;
    history.push(true_rel);
    (x, history, iters)
}

/// Floating-point operations of the numeric factorisation, Σ c_j² over the columns j of L
/// with c_j their non-zeros (Davis 2006, "Direct Methods for Sparse Linear Systems", §4.2
/// flop count of Cholesky; to be checked). Supernodal symbolic only; 0 otherwise.
pub(crate) fn flops(symbolic: &faer::sparse::linalg::cholesky::SymbolicCholesky<usize>) -> f64 {
    use faer::sparse::linalg::cholesky::SymbolicCholeskyRaw;
    let SymbolicCholeskyRaw::Supernodal(s) = symbolic.raw() else {
        return 0.0;
    };
    let begin = s.supernode_begin();
    let end = s.supernode_end();
    let rows = s.col_ptr_for_row_idx();
    let mut total = 0.0;
    for i in 0..s.n_supernodes() {
        let w = end[i] - begin[i];
        let r = rows[i + 1] - rows[i];
        for k in 0..w {
            let c = (w - k + r) as f64;
            total += c * c;
        }
    }
    total
}

/// [`pcg`] restarted on the true residual `b − K x` (at most `restarts` times) until that
/// residual is at most `target`: the residual CG updates step by step drifts from the true
/// one, so a single run can stop early. Returns `x`, every residual and the iterations.
pub(crate) fn pcg_restarted(
    mul: &dyn Fn(&[f64]) -> Vec<f64>,
    apply: &mut dyn FnMut(&mut [f64]),
    b: &[f64],
    target: f64,
    max_iter: usize,
    restarts: usize,
) -> (Vec<f64>, Vec<f64>, usize) {
    let b_norm = norm(b).max(f64::MIN_POSITIVE);
    let mut x = vec![0.0; b.len()];
    let mut history = Vec::new();
    let mut iters = 0;
    let mut previous = f64::INFINITY;
    for _ in 0..=restarts {
        let kx = mul(&x);
        let r: Vec<f64> = b.iter().zip(&kx).map(|(a, c)| a - c).collect();
        let rel = norm(&r) / b_norm;
        // Stop at the target, or when a restart no longer halves the true residual (the
        // round-off floor of K x in f64 has been reached).
        if rel <= target || !rel.is_finite() || rel > 0.5 * previous {
            break;
        }
        previous = rel;
        // Relative to |b|: the inner target scaled to the size of this residual.
        let inner = (target * b_norm / norm(&r)).min(0.5);
        let (dx, h, it) = pcg(mul, apply, &r, inner, max_iter);
        iters += it;
        let scale = norm(&r) / b_norm;
        history.extend(h.iter().map(|v| v * scale));
        history.push(f64::NAN);
        for (xi, d) in x.iter_mut().zip(&dx) {
            *xi += d;
        }
    }
    let kx = mul(&x);
    let true_rel = norm(&b.iter().zip(&kx).map(|(a, c)| a - c).collect::<Vec<_>>()) / b_norm;
    history.push(true_rel);
    (x, history, iters)
}

/// Supernode relaxation from `SIMPLESIM_EXP_RELAX` ("n:z,n:z,...", `max` for the last
/// size), leaked so it can be borrowed for the whole run; `None` keeps faer's default
/// ((4, 1.0), (16, 0.8), (48, 0.1), (max, 0.05)).
pub(crate) fn relax() -> Option<&'static [(usize, f64)]> {
    let text = std::env::var("SIMPLESIM_EXP_RELAX").ok()?;
    let mut out = Vec::new();
    for item in text.split(',') {
        let (n, z) = item.split_once(':')?;
        let n = if n == "max" {
            usize::MAX
        } else {
            n.parse().ok()?
        };
        out.push((n, z.parse().ok()?));
    }
    Some(Box::leak(out.into_boxed_slice()))
}

/// faer's symbolic parameters with [`relax`] applied.
pub(crate) fn symbolic_params() -> faer::sparse::linalg::cholesky::CholeskySymbolicParams<'static> {
    let mut p = faer::sparse::linalg::cholesky::CholeskySymbolicParams::default();
    if let Some(r) = relax() {
        p.supernodal_params.relax = Some(r);
    }
    p
}
