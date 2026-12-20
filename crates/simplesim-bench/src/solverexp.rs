//! EXPERIMENT ONLY (branch `exp/solver-speed`): runs a speed model with the stage clock on
//! and writes its nodes, displacements and von Mises stresses to a file, so that solver
//! variants (chosen by the `SIMPLESIM_EXP_*` switches of `simplesim-solver`) can be
//! compared node by node (`solver-exp-diff`).

use simplesim_core::timing;
use std::io::{Read, Write};

/// One run's fields, as written by [`run`].
#[derive(Debug, Clone, PartialEq)]
pub struct Fields {
    /// Node positions (mm).
    pub positions: Vec<[f64; 3]>,
    /// Displacements (mm).
    pub displacement: Vec<[f64; 3]>,
    /// Von Mises stress (MPa).
    pub von_mises: Vec<f64>,
}

fn put(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Runs `model` at size `index`, prints the stage table, the residual and peak memory, and
/// writes the fields to `path`.
pub fn run(model: &str, index: usize, path: &str) -> Result<String, String> {
    timing::start();
    let t0 = std::time::Instant::now();
    let result = crate::speed::measure_with_results(model, index);
    let total = t0.elapsed().as_secs_f64();
    let stages = timing::finish();
    let (record, results) = result?;
    let mut text = String::new();
    text += &format!(
        "EXP-RESULT model={model} index={index} equations={} mesh_s={:.3} solve_s={:.3} total_s={total:.3} peak_mb={:?} residual={:.3e} peak_vm={:.6}\n",
        record.equations,
        record.mesh_seconds,
        record.solve_seconds,
        record.peak_memory_mb,
        results.checks.residual,
        results.von_mises.iter().copied().fold(0.0_f64, f64::max),
    );
    for (name, s) in stages {
        text += &format!("| {name} | {s:.3} |\n");
    }
    let mut out = Vec::new();
    put(&mut out, results.mesh.nodes.len() as f64);
    for p in &results.mesh.nodes {
        for &c in p {
            put(&mut out, c);
        }
    }
    for d in &results.displacement {
        for &c in d {
            put(&mut out, c);
        }
    }
    for &v in &results.von_mises {
        put(&mut out, v);
    }
    std::fs::File::create(path)
        .and_then(|mut f| f.write_all(&out))
        .map_err(|e| e.to_string())?;
    Ok(text)
}

/// Reads a file written by [`run`].
pub fn read(path: &str) -> Result<Fields, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|mut f| f.read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    let vals: Vec<f64> = bytes
        .chunks_exact(8)
        .map(|c| {
            let mut a = [0u8; 8];
            a.copy_from_slice(c);
            f64::from_le_bytes(a)
        })
        .collect();
    let n = *vals.first().ok_or("empty file")? as usize;
    if vals.len() != 1 + 7 * n {
        return Err("wrong file length".into());
    }
    let tri = |o: usize| {
        (0..n)
            .map(|i| [vals[o + 3 * i], vals[o + 3 * i + 1], vals[o + 3 * i + 2]])
            .collect()
    };
    Ok(Fields {
        positions: tri(1),
        displacement: tri(1 + 3 * n),
        von_mises: vals[1 + 6 * n..].to_vec(),
    })
}

/// Compares variant `b` with baseline `a`: largest |u − u_A| / max |u_A| over nodes, the
/// von Mises at A's peak node (the reference point) and its relative change, and the
/// largest |vm − vm_A| / max vm_A.
pub fn diff(a: &Fields, b: &Fields) -> Result<String, String> {
    if a.positions != b.positions {
        return Err("the meshes differ".into());
    }
    let len = |v: &[f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let u_max = a.displacement.iter().map(len).fold(0.0_f64, f64::max);
    let du = a
        .displacement
        .iter()
        .zip(&b.displacement)
        .map(|(x, y)| len(&[x[0] - y[0], x[1] - y[1], x[2] - y[2]]))
        .fold(0.0_f64, f64::max);
    let (i_ref, vm_ref) = a
        .von_mises
        .iter()
        .copied()
        .enumerate()
        .fold((0, f64::MIN), |m, (i, v)| if v > m.1 { (i, v) } else { m });
    let dvm = a
        .von_mises
        .iter()
        .zip(&b.von_mises)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0_f64, f64::max);
    Ok(format!(
        "max|u-uA|/max|uA| = {:.3e}  (max|uA| = {u_max:.6e} mm)\nreference point node {i_ref} at {:?}: vm_A = {vm_ref:.9} MPa, vm = {:.9} MPa, relative change {:.3e}\nmax|vm-vmA|/max vmA = {:.3e}\n",
        du / u_max,
        a.positions[i_ref],
        b.von_mises[i_ref],
        (b.von_mises[i_ref] - vm_ref).abs() / vm_ref,
        dvm / vm_ref
    ))
}
