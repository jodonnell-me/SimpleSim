//! Bearing loads (3D only, issue #153): a pin or shaft pushing on round (cylinder) faces.
//!
//! Owner decision 2026-12-18: the classic cosine distribution. The force F must lie
//! across the axis. On the half of the round faces that the force pushes on, the face is
//! pressed with p(θ) = p₀ cos θ, θ measured round the axis from the force direction;
//! the other half carries nothing. For a hole the loaded half is the side the force
//! points to (the pin pushes the wall away); for a shaft it is the side the force comes
//! from. In both cases the pressure pushes into the material: the traction is
//! t = −p n_r with n_r the outward normal's direction round the axis (the radial unit
//! vector, signed like the outward normal). The cosine bearing pressure is the usual
//! model of a pin in a lug (for example W. D. Pilkey, *Peterson's Stress Concentration
//! Factors*, pin-loaded lugs; the "sinusoidal bearing load" of commercial codes) —
//! source and section to be checked.
//!
//! p₀ is set so that the resultant on the meshed faces is F exactly: the nodal forces
//! g_i of the shape p = cos θ (consistent loads, ∫ N_i t dA with the 6-point triangle
//! rule of `loads`) give a resultant R, p₀ = |F| / (R · F̂), and what is left of
//! F − p₀ R (from an unsymmetric mesh, small) is shared out in proportion to |g_i|, so
//! the far half stays unloaded and the sum is F to round-off.

use crate::SolveError;
use crate::loads::{EdgeMap, tri_nodes, tri_rule, tri_shape};
use simplesim_core::run::Point;
use simplesim_core::{Face, FaceId, FaceKind};

/// The axial part of a bearing force may be at most this fraction of the force (the
/// rest is round-off and is removed); more is refused.
pub(crate) const AXIAL_TOLERANCE: f64 = 1e-6;

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}

/// The axis (point, unit direction) of the bearing's round faces, from the CAD faces.
/// Refuses a face that is not a cylinder and faces on different axes.
pub(crate) fn bearing_axis(
    name: &str,
    faces: &[FaceId],
    part_faces: &[Face],
    size: f64,
) -> Result<(Point, Point), SolveError> {
    let not_round = || {
        SolveError::NotSupported(format!(
            "A bearing load needs round faces (cylinders). '{name}' has a face that is not round."
        ))
    };
    let mut found: Option<(Point, Point)> = None;
    for id in faces {
        let face = part_faces
            .iter()
            .find(|f| f.id == *id)
            .ok_or_else(not_round)?;
        if face.kind != FaceKind::Cylinder {
            return Err(not_round());
        }
        let axis = face.axis.as_ref().ok_or_else(not_round)?;
        let d = [axis.direction.x, axis.direction.y, axis.direction.z];
        let len = norm(d);
        if !(len > 0.0 && len.is_finite()) {
            return Err(not_round());
        }
        let this = (
            [axis.origin.x, axis.origin.y, axis.origin.z],
            d.map(|v| v / len),
        );
        match found {
            None => found = Some(this),
            Some((o, a)) => {
                let c = dot(a, this.1);
                let off = [this.0[0] - o[0], this.0[1] - o[1], this.0[2] - o[2]];
                let along = dot(off, a);
                let perp = norm(std::array::from_fn(|k| off[k] - along * a[k]));
                if 1.0 - c.abs() > 1e-12 || perp > 1e-6 * size.max(1.0) {
                    return Err(SolveError::NotSupported(format!(
                        "The round faces of bearing load '{name}' are not on one axis. Use \
                         one bearing load for each hole or shaft."
                    )));
                }
            }
        }
    }
    found.ok_or_else(not_round)
}

/// The force across the axis: refuses a zero force and an axial part above
/// [`AXIAL_TOLERANCE`], and removes the round-off rest.
pub(crate) fn across(name: &str, force: Point, axis: Point) -> Result<Point, SolveError> {
    let mag = norm(force);
    if !(mag > 0.0 && mag.is_finite()) {
        return Err(SolveError::NotSupported(format!(
            "'{name}': the bearing force is zero."
        )));
    }
    let a = dot(force, axis);
    if a.abs() > AXIAL_TOLERANCE * mag {
        return Err(SolveError::NotSupported(format!(
            "'{name}': a bearing force must be across the hole, not along it."
        )));
    }
    Ok(std::array::from_fn(|k| force[k] - a * axis[k]))
}

/// Adds the nodal forces of the bearing load `force` (across `axis` through `origin`) on
/// the triangles `tris` to `f` (3 per node). Returns the nodal forces it added.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_bearing(
    name: &str,
    nodes: &[Point],
    tris: &[[usize; 3]],
    edges: Option<&EdgeMap>,
    origin: Point,
    axis: Point,
    force: Point,
    f: &mut [f64],
) -> Result<Vec<f64>, SolveError> {
    let mag = norm(force);
    let dir = force.map(|v| v / mag);
    let nn = if edges.is_some() { 6 } else { 3 };
    let rule = tri_rule();
    let mut g = vec![0.0; f.len()];
    for tri in tris {
        let tn = tri_nodes(tri, edges)?;
        for (l, w) in &rule {
            let (n, d) = tri_shape(nn, l);
            let mut xs = [0.0; 3];
            let mut xt = [0.0; 3];
            let mut xq = [0.0; 3];
            for i in 0..nn {
                for k in 0..3 {
                    xq[k] += n[i] * nodes[tn[i]][k];
                    xs[k] += d[i][0] * nodes[tn[i]][k];
                    xt[k] += d[i][1] * nodes[tn[i]][k];
                }
            }
            // Area vector: outward normal times the area element.
            let c = [
                xs[1] * xt[2] - xs[2] * xt[1],
                xs[2] * xt[0] - xs[0] * xt[2],
                xs[0] * xt[1] - xs[1] * xt[0],
            ];
            let cl = norm(c);
            let off = [xq[0] - origin[0], xq[1] - origin[1], xq[2] - origin[2]];
            let along = dot(off, axis);
            let r: Point = std::array::from_fn(|k| off[k] - along * axis[k]);
            let rl = norm(r);
            if rl <= 0.0 || cl <= 0.0 {
                continue;
            }
            let er = r.map(|v| v / rl);
            // Outward normal round the axis: +e_r on a shaft, −e_r in a hole.
            let nr = if dot(c, er) >= 0.0 {
                er
            } else {
                er.map(|v| -v)
            };
            let cos = -dot(nr, dir);
            if cos <= 0.0 {
                continue;
            }
            // Traction −p n_r with p = cos θ; force = w N_i t |c|.
            for i in 0..nn {
                for k in 0..3 {
                    g[3 * tn[i] + k] += w * n[i] * (-cos * nr[k]) * cl;
                }
            }
        }
    }
    let mut res = [0.0; 3];
    for c in g.chunks(3) {
        for k in 0..3 {
            res[k] += c[k];
        }
    }
    let along = dot(res, dir);
    if !(along > 0.0 && along.is_finite()) {
        return Err(SolveError::NotSupported(format!(
            "'{name}': the bearing load has no round face facing its force. Pick the round \
             faces of the hole or shaft."
        )));
    }
    let p0 = mag / along;
    for v in g.iter_mut() {
        *v *= p0;
    }
    // Share out the rest F − p₀ R in proportion to the nodal force sizes.
    let rest: Point = std::array::from_fn(|k| force[k] - p0 * res[k]);
    let sizes: Vec<f64> = g.chunks(3).map(|c| norm([c[0], c[1], c[2]])).collect();
    let total: f64 = sizes.iter().sum();
    if total > 0.0 {
        for (i, s) in sizes.iter().enumerate() {
            for k in 0..3 {
                g[3 * i + k] += rest[k] * s / total;
            }
        }
    }
    for (fi, gi) in f.iter_mut().zip(&g) {
        *fi += gi;
    }
    Ok(g)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A ring of `n` × 1 quads (two triangles each) on the cylinder r = `r`, z ∈ [0, h],
    /// with outward normals +e_r (`shaft`) or −e_r (a hole in the part).
    fn ring(n: usize, r: f64, h: f64, shaft: bool) -> (Vec<Point>, Vec<[usize; 3]>) {
        let mut nodes = Vec::new();
        for k in 0..n {
            let t = k as f64 * std::f64::consts::TAU / n as f64;
            nodes.push([r * t.cos(), r * t.sin(), 0.0]);
            nodes.push([r * t.cos(), r * t.sin(), h]);
        }
        let mut tris = Vec::new();
        for k in 0..n {
            let (a0, a1) = (2 * k, 2 * k + 1);
            let (b0, b1) = (2 * ((k + 1) % n), 2 * ((k + 1) % n) + 1);
            if shaft {
                tris.push([a0, b0, b1]);
                tris.push([a0, b1, a1]);
            } else {
                tris.push([a0, b1, b0]);
                tris.push([a0, a1, b1]);
            }
        }
        (nodes, tris)
    }

    #[test]
    fn resultant_is_the_force_far_half_is_empty_and_symmetric() {
        let n = 24;
        for shaft in [false, true] {
            let (nodes, tris) = ring(n, 5.0, 2.0, shaft);
            // Along +X, and along a direction between two node columns.
            for ang in [0.0f64, 7.5] {
                let (s, c) = ang.to_radians().sin_cos();
                let fv = [1000.0 * c, 1000.0 * s, 0.0];
                let mut f = vec![0.0; 3 * nodes.len()];
                let g = add_bearing(
                    "Pin",
                    &nodes,
                    &tris,
                    None,
                    [0.0; 3],
                    [0.0, 0.0, 1.0],
                    fv,
                    &mut f,
                )
                .unwrap();
                let mut sum = [0.0; 3];
                let mut mz = 0.0;
                for (i, p) in nodes.iter().enumerate() {
                    for k in 0..3 {
                        sum[k] += g[3 * i + k];
                    }
                    mz += p[0] * g[3 * i + 1] - p[1] * g[3 * i];
                }
                for k in 0..3 {
                    assert!((sum[k] - fv[k]).abs() < 1e-9 * 1000.0, "{sum:?}");
                }
                // No twist about the axis: the cosine shape is symmetric about the
                // force line.
                assert!(mz.abs() < 1e-9 * 1000.0 * 5.0, "{mz}");
                // The loaded half: in a hole the side the force points to, on a shaft
                // the side it comes from. Nodes more than one column into the other
                // half carry nothing; every force pushes into the material.
                let step = std::f64::consts::TAU / n as f64;
                for (i, p) in nodes.iter().enumerate() {
                    let cos = (p[0] * c + p[1] * s) / 5.0;
                    let toward = if shaft { -cos } else { cos };
                    let gi = [g[3 * i], g[3 * i + 1], g[3 * i + 2]];
                    if toward < -step.sin() {
                        assert!(norm(gi) < 1e-12, "node {i} {gi:?}");
                    }
                    // Pushes into the material: along +e_r in a hole, −e_r on a shaft.
                    let er = [p[0] / 5.0, p[1] / 5.0, 0.0];
                    let push = if shaft { -dot(gi, er) } else { dot(gi, er) };
                    assert!(push >= -1e-9, "node {i}: {gi:?}");
                }
            }
        }
    }

    /// The profile is p₀ cos θ, not a uniform half pressure (ratio 1) nor cos² θ (ratios
    /// 0.25 and 0.030): on a fine, even ring (180 columns, 2° apart) every node has the
    /// same area share, and the consistent nodal force of a column at θ is p₀ times the
    /// mean of cos over its symmetric hat, cos θ · ∫ w(φ) cos φ — the same
    /// factor for every node away from the edge of the loaded half. So the radial nodal
    /// forces at 60° and 80° over the one at 0° are cos 60° = 0.5 and cos 80° = 0.17365
    /// up to the triangle rule's error on cos within a 2° element (degree-4 rule:
    /// far below 1e-6); checked to 1e-6, much tighter than the gap to the other shapes.
    #[test]
    fn the_pressure_follows_cos_theta() {
        let n = 180;
        for shaft in [false, true] {
            let (nodes, tris) = ring(n, 5.0, 1.0, shaft);
            // Force along +X for a hole (loaded side x > 0), −X for a shaft (also x > 0).
            let fv = if shaft {
                [-100.0, 0.0, 0.0]
            } else {
                [100.0, 0.0, 0.0]
            };
            let mut f = vec![0.0; 3 * nodes.len()];
            let g = add_bearing(
                "Pin",
                &nodes,
                &tris,
                None,
                [0.0; 3],
                [0.0, 0.0, 1.0],
                fv,
                &mut f,
            )
            .unwrap();
            // Radial size of the nodal forces of column k (θ = 2k°), its bottom and top
            // node together: their two shape functions add up to a hat in θ that is
            // symmetric about the column (one node alone is not, as each quad is cut by
            // one diagonal).
            let radial = |k: usize| {
                (2 * k..2 * k + 2)
                    .map(|i| {
                        let p = nodes[i];
                        (g[3 * i] * p[0] + g[3 * i + 1] * p[1]).abs() / 5.0
                    })
                    .sum::<f64>()
            };
            let at0 = radial(0);
            for (deg, want) in [(60usize, 0.5f64), (80, 80f64.to_radians().cos())] {
                let ratio = radial(deg / 2) / at0;
                assert!(
                    (ratio - want).abs() < 1e-6,
                    "shaft {shaft}: {deg}°: {ratio} vs {want}"
                );
                // The other half (θ = 180° + deg) carries nothing.
                assert!(radial((180 + deg) / 2) < 1e-12 * at0);
            }
        }
    }

    #[test]
    fn the_force_must_be_across_the_axis() {
        assert!(across("Pin", [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]).is_ok());
        let e = across("Pin", [1.0, 0.0, 0.01], [0.0, 0.0, 1.0]).unwrap_err();
        assert_eq!(
            e,
            SolveError::NotSupported(
                "'Pin': a bearing force must be across the hole, not along it.".into()
            )
        );
        // Round-off along the axis is removed.
        let f = across("Pin", [1.0, 0.0, 1e-9], [0.0, 0.0, 1.0]).unwrap();
        assert_eq!(f[2], 0.0);
        assert!(across("Pin", [0.0; 3], [0.0, 0.0, 1.0]).is_err());
    }
}
