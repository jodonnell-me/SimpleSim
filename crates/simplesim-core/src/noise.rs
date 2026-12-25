//! What is left of the arithmetic reads 0: one rule for the screens and the report
//! (`docs/UI.md`, 0.9.6, "Numbers that are only rounding"). The limit is always a share of
//! the largest value of the same kind in the same result, never a fixed size, so a small
//! result stays visible. Only what is shown changes, never a result. A factor of safety is
//! never rounded.

use crate::run::RunResults;

/// A value this far below the largest one of its kind is what is left of the arithmetic.
pub const NOISE: f64 = 1e-9;

/// The same for a stress of a beam, against the highest stress of the beams. It is coarser:
/// a beam's stress is its forces times what the calculation of the cross-section gives at a
/// point, and where the exact stress is nothing (the corner of a rectangle under shear, the
/// end of a beam without moment) a few millionths of a millionth more than rounding are left.
/// Showing 0 changes a value by at most a millionth of the highest, far below the last digit
/// shown of the highest and below what beam theory itself is exact to. Sheets and solids keep
/// the finer limit.
pub const BEAM_NOISE: f64 = 1e-6;

/// The size of the largest finite value (0 without one).
pub fn largest<'a>(values: impl IntoIterator<Item = &'a f64>) -> f64 {
    (values.into_iter().filter(|v| v.is_finite())).fold(0.0_f64, |m, v| m.max(v.abs()))
}

/// Shows rounding noise as 0: "2.29e-17 MPa" beside 45 MPa is nothing.
pub fn drop_noise(values: &mut [f64]) {
    let limit = NOISE * largest(values.iter());
    for v in values.iter_mut() {
        if v.abs() <= limit {
            *v = 0.0;
        }
    }
}

/// The same for the stresses of beams (at the places `beams` of `values`), with
/// [`BEAM_NOISE`] against the largest of those.
pub fn drop_beam_noise(values: &mut [f64], beams: &[usize]) {
    let limit = BEAM_NOISE * largest(beams.iter().filter_map(|i| values.get(*i)));
    for i in beams {
        if let Some(v) = values.get_mut(*i)
            && v.abs() <= limit
        {
            *v = 0.0;
        }
    }
}

/// The nodes of the mesh that are those of beams only (not also of a solid or a sheet).
pub fn beam_nodes(results: &RunResults) -> Vec<usize> {
    let Some(thin) = results.thin.as_deref() else {
        return Vec::new();
    };
    let mut nodes: std::collections::BTreeSet<usize> = (thin.frames.iter())
        .flat_map(|f| f.beams.iter())
        .flat_map(|b| b.stations.iter().filter_map(|s| s.node))
        .collect();
    let mesh = &results.mesh;
    let others = (mesh.tets.iter().flatten())
        .chain(mesh.mid.iter().flatten())
        .chain(mesh.shells.tris.iter().flatten())
        .chain(mesh.shells.tri_mid.iter().flatten());
    for n in others {
        nodes.remove(n);
    }
    nodes.into_iter().collect()
}
