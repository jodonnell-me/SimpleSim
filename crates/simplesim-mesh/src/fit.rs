//! Small geometry helpers: fitting cylinders and spheres to sampled surface points, and
//! building the stable face fingerprint. Pure maths, no Gmsh, so it is unit-tested here.
//!
//! Gmsh 4.13 does not report a cylinder's axis or radius, so we recover them from points
//! and normals sampled on the surface (`gmsh/model/getValue`, `getNormal`):
//! * every normal of a cylinder is perpendicular to its axis, so the axis is the cross
//!   product of two normals that are not parallel;
//! * a point on the surface is `p = c + t·n` where `c` is the centre (on the axis for a
//!   cylinder), `n` the unit normal and `t = ±radius`. Stacking this for all samples gives
//!   a linear least-squares problem for `c` and `t` (normal equations, Gaussian
//!   elimination). For a sphere the same equation is solved in 3D; for a cylinder it is
//!   solved in the plane perpendicular to the axis.

use simplesim_core::FaceKind;

/// A 3-vector.
pub type V = [f64; 3];

pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: V) -> f64 {
    dot(a, a).sqrt()
}
pub fn scale(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
/// Unit vector, or `None` for a (near) zero vector.
pub fn unit(a: V) -> Option<V> {
    let n = norm(a);
    (n > 1e-300 && n.is_finite()).then(|| scale(a, 1.0 / n))
}

/// Least-squares solution of `rows · x = rhs` through the normal equations (Gaussian
/// elimination with partial pivoting). `None` if the system is singular.
pub fn solve_lsq(rows: &[Vec<f64>], rhs: &[f64]) -> Option<Vec<f64>> {
    let n = rows.first()?.len();
    let mut a = vec![vec![0.0; n + 1]; n];
    for (r, b) in rows.iter().zip(rhs) {
        for i in 0..n {
            for j in 0..n {
                a[i][j] += r[i] * r[j];
            }
            a[i][n] += r[i] * b;
        }
    }
    let scale_ref = (0..n).map(|i| a[i][i]).fold(0.0, f64::max);
    for col in 0..n {
        let piv = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() <= 1e-12 * scale_ref {
            return None;
        }
        a.swap(col, piv);
        for r in col + 1..n {
            let f = a[r][col] / a[col][col];
            for c in col..=n {
                a[r][c] -= f * a[col][c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|j| a[i][j] * x[j]).sum();
        x[i] = (a[i][n] - s) / a[i][i];
    }
    Some(x)
}

/// A fitted cylinder: a point on the axis, the unit axis direction (first non-zero
/// component positive) and the radius.
pub struct CylinderFit {
    pub origin: V,
    pub direction: V,
    pub radius: f64,
}

/// Fit a cylinder to points on its surface and the unit surface normals there.
/// `None` if the samples do not describe a cylinder.
pub fn fit_cylinder(points: &[V], normals: &[V]) -> Option<CylinderFit> {
    // Axis: the cross product of the two least-parallel normals.
    let mut best: Option<V> = None;
    let mut best_len = 0.0;
    for (i, a) in normals.iter().enumerate() {
        for b in &normals[i + 1..] {
            let c = cross(*a, *b);
            let l = norm(c);
            if l > best_len {
                best_len = l;
                best = Some(c);
            }
        }
    }
    let mut axis = unit(best?)?;
    if best_len < 0.1 {
        return None;
    }
    // Every normal must be perpendicular to the axis.
    if normals.iter().any(|n| dot(*n, axis).abs() > 1e-3) {
        return None;
    }
    // Canonical sign so fingerprints are stable.
    if axis
        .iter()
        .find(|c| c.abs() > 1e-9)
        .is_some_and(|c| *c < 0.0)
    {
        axis = scale(axis, -1.0);
    }
    // Basis (u, v) of the plane perpendicular to the axis.
    let helper = if axis[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = unit(cross(axis, helper))?;
    let v = cross(axis, u);
    let mut rows = Vec::new();
    let mut rhs = Vec::new();
    for (p, n) in points.iter().zip(normals) {
        rows.push(vec![1.0, 0.0, dot(*n, u)]);
        rhs.push(dot(*p, u));
        rows.push(vec![0.0, 1.0, dot(*n, v)]);
        rhs.push(dot(*p, v));
    }
    let x = solve_lsq(&rows, &rhs)?;
    let radius = x[2].abs();
    // Residual check: the fitted circle must reproduce the samples.
    let tol = 1e-6 * radius.max(1e-12) + 1e-9;
    for (p, n) in points.iter().zip(normals) {
        let du = dot(*p, u) - (x[0] + x[2] * dot(*n, u));
        let dv = dot(*p, v) - (x[1] + x[2] * dot(*n, v));
        if du.hypot(dv) > tol.max(1e-5 * radius) {
            return None;
        }
    }
    // A point on the axis: the fitted centre, at the height of the first sample.
    let along = dot(*points.first()?, axis);
    let origin = add(add(scale(u, x[0]), scale(v, x[1])), scale(axis, along));
    (radius > 0.0 && radius.is_finite()).then_some(CylinderFit {
        origin,
        direction: axis,
        radius,
    })
}

/// Fit a sphere (centre, radius) to points and unit normals on its surface.
pub fn fit_sphere(points: &[V], normals: &[V]) -> Option<(V, f64)> {
    let mut rows = Vec::new();
    let mut rhs = Vec::new();
    for (p, n) in points.iter().zip(normals) {
        for k in 0..3 {
            let mut r = vec![0.0; 4];
            r[k] = 1.0;
            r[3] = n[k];
            rows.push(r);
            rhs.push(p[k]);
        }
    }
    let x = solve_lsq(&rows, &rhs)?;
    let radius = x[3].abs();
    let c = [x[0], x[1], x[2]];
    let tol = 1e-5 * radius.max(1e-12);
    for p in points {
        if (norm(sub(*p, c)) - radius).abs() > tol {
            return None;
        }
    }
    (radius > 0.0 && radius.is_finite()).then_some((c, radius))
}

/// Round `v` to a multiple of `q` and avoid negative zero, so tiny numerical noise does
/// not change the text.
fn snap(v: f64, q: f64) -> f64 {
    ((v / q).round() * q) + 0.0
}

fn num(v: f64) -> String {
    format!("{v:.6e}")
}

fn triple(v: V, q: f64) -> String {
    format!(
        "{},{},{}",
        num(snap(v[0], q)),
        num(snap(v[1], q)),
        num(snap(v[2], q))
    )
}

/// What a face's fingerprint is built from.
pub struct FingerprintInput {
    pub kind: FaceKind,
    pub area: f64,
    pub centroid: V,
    pub normal: Option<V>,
    pub axis_direction: Option<V>,
    pub radius: Option<f64>,
    /// Length scale of the part (bounding-box diagonal); coordinates are rounded to
    /// `1e-6` of it, areas and radii to 1e-6 relative.
    pub scale: f64,
}

/// Text that identifies "the same face" after the file is re-imported: the kind, then
/// area, centroid and normal / axis / radius, all rounded to 1e-6 relative.
pub fn fingerprint(f: &FingerprintInput) -> String {
    let kind = match f.kind {
        FaceKind::Plane => "plane",
        FaceKind::Cylinder => "cylinder",
        FaceKind::Cone => "cone",
        FaceKind::Sphere => "sphere",
        FaceKind::Other => "other",
    };
    let q = 1e-6 * f.scale.max(1e-12);
    let mut s = format!("{kind}|a={}|c={}", num(f.area), triple(f.centroid, q));
    if let Some(n) = f.normal {
        s.push_str(&format!("|n={}", triple(n, 1e-6)));
    }
    if let Some(a) = f.axis_direction {
        s.push_str(&format!("|ax={}", triple(a, 1e-6)));
    }
    if let Some(r) = f.radius {
        s.push_str(&format!("|r={}", num(r)));
    }
    s
}

/// What a section edge's fingerprint is built from.
pub struct EdgeFingerprintInput {
    pub kind: simplesim_core::EdgeKind,
    pub length: f64,
    pub midpoint: V,
    /// The two end points, in either order (equal for a closed curve).
    pub ends: [V; 2],
    /// Length scale of the part (bounding-box diagonal); coordinates are rounded to
    /// `1e-6` of it, the length to 1e-6 relative.
    pub scale: f64,
}

/// Text that identifies "the same edge" of a 2D section when the section is made again:
/// the kind, then length, midpoint and the two ends (sorted, so the edge's direction does
/// not matter), all rounded to 1e-6 relative like [`fingerprint`].
pub fn edge_fingerprint(e: &EdgeFingerprintInput) -> String {
    let kind = match e.kind {
        simplesim_core::EdgeKind::Line => "line",
        simplesim_core::EdgeKind::Arc => "arc",
        simplesim_core::EdgeKind::Other => "other",
    };
    let q = 1e-6 * e.scale.max(1e-12);
    let mut ends = [triple(e.ends[0], q), triple(e.ends[1], q)];
    ends.sort();
    format!(
        "{kind}|l={}|m={}|e={};{}",
        num(e.length),
        triple(e.midpoint, q),
        ends[0],
        ends[1]
    )
}

/// `v` rounded to a multiple of `q` per component (used to sort section edges in an
/// order that tiny numerical noise does not change).
pub fn snapped(v: V, q: f64) -> V {
    [snap(v[0], q), snap(v[1], q), snap(v[2], q)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cylinder(axis: V, centre: V, r: f64) -> (Vec<V>, Vec<V>) {
        let axis = unit(axis).unwrap_or([0.0, 0.0, 1.0]);
        let helper = if axis[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = unit(cross(axis, helper)).unwrap_or([1.0, 0.0, 0.0]);
        let v = cross(axis, u);
        let (mut p, mut n) = (vec![], vec![]);
        for i in 0..8 {
            let th = 0.3 + i as f64 * 0.7;
            let nn = add(scale(u, th.cos()), scale(v, th.sin()));
            for h in [0.0, 7.0, 13.0] {
                p.push(add(add(centre, scale(nn, r)), scale(axis, h)));
                n.push(nn);
            }
        }
        (p, n)
    }

    #[test]
    fn cylinder_fit_recovers_axis_and_radius() {
        // Reference: construction — samples generated from a known cylinder.
        let (p, n) = sample_cylinder([0.0, 0.0, 1.0], [3.0, -2.0, 0.0], 10.0);
        let f = fit_cylinder(&p, &n).expect("fit");
        assert!((f.radius - 10.0).abs() < 1e-9);
        assert!((f.direction[2] - 1.0).abs() < 1e-9);
        assert!((f.origin[0] - 3.0).abs() < 1e-9 && (f.origin[1] + 2.0).abs() < 1e-9);
    }

    #[test]
    fn cylinder_fit_handles_inward_normals_and_tilted_axis() {
        let (p, n) = sample_cylinder([1.0, 1.0, 0.0], [0.0, 0.0, 5.0], 4.0);
        let n: Vec<V> = n.iter().map(|v| scale(*v, -1.0)).collect();
        let f = fit_cylinder(&p, &n).expect("fit");
        assert!((f.radius - 4.0).abs() < 1e-9);
        let d = unit([1.0, 1.0, 0.0]).unwrap_or_default();
        assert!(dot(f.direction, d).abs() > 1.0 - 1e-9);
    }

    #[test]
    fn flat_samples_are_not_a_cylinder() {
        let p = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let n = vec![[0.0, 0.0, 1.0]; 3];
        assert!(fit_cylinder(&p, &n).is_none());
    }

    #[test]
    fn sphere_fit_recovers_centre_and_radius() {
        let c = [1.0, 2.0, 3.0];
        let (mut p, mut n) = (vec![], vec![]);
        for i in 0..5 {
            for j in 0..5 {
                let (th, ph) = (0.4 + i as f64 * 0.3, 0.2 + j as f64 * 0.5);
                let nn = [th.sin() * ph.cos(), th.sin() * ph.sin(), th.cos()];
                p.push(add(c, scale(nn, 7.5)));
                n.push(nn);
            }
        }
        let (cc, r) = fit_sphere(&p, &n).expect("fit");
        assert!((r - 7.5).abs() < 1e-9);
        assert!(norm(sub(cc, c)) < 1e-9);
    }

    #[test]
    fn fingerprint_ignores_noise_and_negative_zero() {
        let mk = |x: f64, a: f64| FingerprintInput {
            kind: FaceKind::Plane,
            area: a,
            centroid: [x, -0.0, 5.0],
            normal: Some([0.0, -0.0, 1.0]),
            axis_direction: None,
            radius: None,
            scale: 100.0,
        };
        assert_eq!(
            fingerprint(&mk(1e-12, 2000.0 * (1.0 + 1e-12))),
            fingerprint(&mk(-1e-12, 2000.0))
        );
        assert_ne!(fingerprint(&mk(0.0, 2000.0)), fingerprint(&mk(0.0, 1000.0)));
    }

    #[test]
    fn edge_fingerprint_ignores_direction_and_noise() {
        let mk = |a: V, b: V| EdgeFingerprintInput {
            kind: simplesim_core::EdgeKind::Line,
            length: 100.0,
            midpoint: [50.0, 0.0, -0.0],
            ends: [a, b],
            scale: 100.0,
        };
        let one = edge_fingerprint(&mk([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]));
        let two = edge_fingerprint(&mk([100.0, 1e-13, 0.0], [-1e-13, 0.0, 0.0]));
        assert_eq!(one, two);
        assert!(one.starts_with("line|l="));
        let other = edge_fingerprint(&mk([0.0, 0.0, 0.0], [100.0, 1.0, 0.0]));
        assert_ne!(one, other);
    }

    #[test]
    fn lsq_solves_a_small_system() {
        let rows = vec![vec![1.0, 0.0], vec![0.0, 1.0], vec![1.0, 1.0]];
        let x = solve_lsq(&rows, &[1.0, 2.0, 3.0]).expect("solve");
        assert!((x[0] - 1.0).abs() < 1e-12 && (x[1] - 2.0).abs() < 1e-12);
    }
}
