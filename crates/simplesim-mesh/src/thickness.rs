//! Estimate of the thinnest wall of a part, so the automatic mesh can put several
//! elements through it (issue #59).
//!
//! The estimate looks at pairs of CAD faces that face away from each other with material
//! between them:
//! * two parallel planes: their distance (plates, bars, ribs, flanges);
//! * two coaxial cylinders, the larger one convex and the smaller one a bore: the
//!   difference of the radii (tube and pipe walls).
//!
//! Every pair is confirmed by sample points: the point straight across must lie on the
//! other face, and the point midway must be inside the solid (so gaps, slots and steps
//! are not mistaken for walls). Candidates are tried thinnest first and the first
//! confirmed one is the answer.
//!
//! Known limits (the mesh then keeps today's size, which curvature refinement still
//! tightens): planes that are not parallel to within about 0.8 degrees (drafted or
//! tapered walls) are not paired; spheres, cones and free-form walls are not measured;
//! parts with more than [`MAX_FACES`] faces are skipped; the faces' extents come from a
//! 5 x 5 sample grid, so very small features of a face can be missed.

use crate::MeshError;
use crate::fit::{CylinderFit, add, cross, dot, fit_cylinder, norm, scale, sub, unit};
use crate::import::sample_uv;
use crate::session::Session;

type V = [f64; 3];

/// Walls thinner than this share of the part's diagonal are treated as numerical noise.
const MIN_WALL_SHARE: f64 = 1e-4;
/// More faces than this: skip the pair search (it grows with the square of the count).
pub(crate) const MAX_FACES: usize = 400;
/// Planes count as parallel when the cosine of the angle between normals passes this.
const PARALLEL: f64 = 0.9999;

struct PlaneFace {
    /// Outward unit normal.
    n: V,
    /// A point on the face.
    p: V,
    /// Sample points on the face.
    samples: Vec<V>,
    lo: V,
    hi: V,
}

struct CylFace {
    fit: CylinderFit,
    /// The outward normal points away from the axis (a boss, not a bore).
    convex: bool,
    /// A sample point.
    p: V,
    /// Axial range (along `fit.direction`) of the face, from its samples.
    axial: (f64, f64),
}

enum Pair {
    Planes(usize, usize),
    Cylinders(usize, usize),
}

/// Distance from `q` along `-a_n` to the plane through `b_p` with normal `b_n`, or
/// `None` when the ray is parallel to the plane or the plane is behind `q`.
/// (Ray-plane intersection, so a slightly tilted pair is measured per sample.)
fn distance_to_plane(q: V, a_n: V, b_p: V, b_n: V) -> Option<f64> {
    let denom = dot(a_n, b_n);
    if denom.abs() < 1e-9 {
        return None;
    }
    let s = dot(sub(q, b_p), b_n) / denom;
    (s > 0.0 && s.is_finite()).then_some(s)
}

/// The thinnest wall (mm) of solid `volume`, or `None` when no wall can be measured
/// (no parallel or coaxial face pairs, or too many faces). `diag` is the diagonal of the
/// part's bounding box (mm).
pub(crate) fn min_wall_thickness(
    s: &mut Session,
    volume: i32,
    diag: f64,
) -> Result<Option<f64>, MeshError> {
    let surfaces: Vec<i32> = s.entities(2)?.into_iter().map(|(_, t)| t).collect();
    if surfaces.len() > MAX_FACES {
        return Ok(None);
    }
    let eps = 1e-4 * diag;
    let mut planes: Vec<PlaneFace> = Vec::new();
    let mut cyls: Vec<CylFace> = Vec::new();
    for tag in surfaces {
        let kind = s.entity_type(2, tag)?;
        if kind != "Plane" && kind != "Cylinder" {
            continue;
        }
        let (lo, hi) = s.parametrization_bounds(tag)?;
        let uv = sample_uv(lo, hi);
        let pts = s.surface_points(tag, &uv)?;
        let nrm = s.normals(tag, &uv)?;
        if pts.is_empty() || pts.len() != nrm.len() {
            continue;
        }
        let mid = pts.len() / 2;
        if kind == "Plane" {
            let Some(n) = unit(nrm[mid]) else { continue };
            let Some(n) = outward(s, volume, pts[mid], n, eps)? else {
                continue;
            };
            let (blo, bhi) = s.bounding_box(2, tag)?;
            planes.push(PlaneFace {
                n,
                p: pts[mid],
                samples: pts,
                lo: blo,
                hi: bhi,
            });
        } else if let Some(fit) = fit_cylinder(&pts, &nrm) {
            let rel = sub(pts[mid], fit.origin);
            let radial = sub(rel, scale(fit.direction, dot(rel, fit.direction)));
            let Some(u) = unit(radial) else { continue };
            let Some(n) = outward(s, volume, pts[mid], u, eps)? else {
                continue;
            };
            // The samples span the middle 80 % of the face; widen to the full extent.
            let along: Vec<f64> = pts.iter().map(|p| dot(*p, fit.direction)).collect();
            let (a0, a1) = along
                .iter()
                .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            let pad = 0.125 * (a1 - a0);
            cyls.push(CylFace {
                convex: dot(n, u) > 0.0,
                p: pts[mid],
                axial: (a0 - pad, a1 + pad),
                fit,
            });
        }
    }

    // Candidate pairs with a first estimate of the wall, thinnest first.
    let floor = MIN_WALL_SHARE * diag;
    let mut candidates: Vec<(f64, Pair)> = Vec::new();
    for (i, a) in planes.iter().enumerate() {
        for (j, b) in planes.iter().enumerate().skip(i + 1) {
            if dot(a.n, b.n) > -PARALLEL {
                continue;
            }
            // `b` must lie behind `a` (inside the material), or the other way round.
            let (first, second) = if dot(sub(b.p, a.p), a.n) < 0.0 {
                (i, j)
            } else if dot(sub(a.p, b.p), b.n) < 0.0 {
                (j, i)
            } else {
                continue;
            };
            let d = distance_to_plane(
                planes[first].p,
                planes[first].n,
                planes[second].p,
                planes[second].n,
            );
            if let Some(d) = d.filter(|d| *d > floor) {
                candidates.push((d, Pair::Planes(first, second)));
            }
        }
    }
    for (i, outer) in cyls.iter().enumerate().filter(|(_, c)| c.convex) {
        for (j, bore) in cyls.iter().enumerate().filter(|(_, c)| !c.convex) {
            let w = outer.fit.radius - bore.fit.radius;
            if w > floor {
                candidates.push((w, Pair::Cylinders(i, j)));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));

    for (_, pair) in candidates {
        let found = match pair {
            Pair::Planes(a, b) => confirm_planes(s, volume, &planes[a], &planes[b], diag)?,
            Pair::Cylinders(o, b) => confirm_cylinders(s, volume, &cyls[o], &cyls[b], diag)?,
        };
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The wall between plane `a` and the plane `b` behind it: the smallest distance over the
/// sample points of `a` whose straight-across point lies on face `b` and whose midpoint
/// is inside the solid. `None` when no sample confirms it.
fn confirm_planes(
    s: &mut Session,
    volume: i32,
    a: &PlaneFace,
    b: &PlaneFace,
    diag: f64,
) -> Result<Option<f64>, MeshError> {
    let tol = 1e-6 * diag + 1e-9;
    let eps = 1e-4 * diag;
    let floor = MIN_WALL_SHARE * diag;
    let mut best: Option<f64> = None;
    for q in a.samples.iter().chain([&a.p]) {
        let Some(d) = distance_to_plane(*q, a.n, b.p, b.n).filter(|d| *d > floor) else {
            continue;
        };
        if best.is_some_and(|m| d >= m) {
            continue;
        }
        let onto_b = sub(*q, scale(a.n, d));
        if (0..3).any(|k| onto_b[k] < b.lo[k] - tol || onto_b[k] > b.hi[k] + tol) {
            continue;
        }
        // The point must lie on the face itself: material on its inner side only.
        let outer_side = s.is_inside(volume, add(onto_b, scale(b.n, eps)))?;
        let inner_side = s.is_inside(volume, sub(onto_b, scale(b.n, eps)))?;
        if outer_side || !inner_side {
            continue;
        }
        if s.is_inside(volume, sub(*q, scale(a.n, d / 2.0)))? {
            best = Some(d);
        }
    }
    Ok(best)
}

/// The wall between a convex cylinder and a coaxial bore: the radius difference, when the
/// two faces overlap along the axis and the material is there at two axial positions
/// inside the overlap, at the angle of each face's sample.
fn confirm_cylinders(
    s: &mut Session,
    volume: i32,
    outer: &CylFace,
    bore: &CylFace,
    diag: f64,
) -> Result<Option<f64>, MeshError> {
    let da = outer.fit.direction;
    if norm(cross(da, bore.fit.direction)) > 1e-6 {
        return Ok(None);
    }
    // Same axis line.
    let rel = sub(bore.fit.origin, outer.fit.origin);
    let off = sub(rel, scale(da, dot(rel, da)));
    if norm(off) > 1e-4 * outer.fit.radius + 1e-9 {
        return Ok(None);
    }
    // Axial overlap. Positions are dot(point, axis); the two axes agree up to sign, so
    // the bore's range is flipped when they are opposite.
    let sign = dot(da, bore.fit.direction).signum();
    let (b0, b1) = if sign > 0.0 {
        bore.axial
    } else {
        (-bore.axial.1, -bore.axial.0)
    };
    let lo = outer.axial.0.max(b0);
    let hi = outer.axial.1.min(b1);
    if hi - lo <= 1e-6 * diag {
        return Ok(None);
    }
    let r_mid = 0.5 * (outer.fit.radius + bore.fit.radius);
    let origin_axial = dot(outer.fit.origin, da);
    for face in [outer, bore] {
        let rel = sub(face.p, outer.fit.origin);
        let radial = sub(rel, scale(da, dot(rel, da)));
        let Some(u) = unit(radial) else {
            return Ok(None);
        };
        for t in [0.25, 0.75] {
            let z = lo + t * (hi - lo);
            let probe = add(
                add(outer.fit.origin, scale(da, z - origin_axial)),
                scale(u, r_mid),
            );
            if !s.is_inside(volume, probe)? {
                return Ok(None);
            }
        }
    }
    Ok(Some(outer.fit.radius - bore.fit.radius))
}

/// `n` or its opposite, whichever points out of the solid at `p` (a point on a face), or
/// `None` when the test cannot tell.
fn outward(s: &mut Session, volume: i32, p: V, n: V, eps: f64) -> Result<Option<V>, MeshError> {
    let ahead = s.is_inside(volume, add(p, scale(n, eps)))?;
    let behind = s.is_inside(volume, sub(p, scale(n, eps)))?;
    Ok(match (ahead, behind) {
        (false, true) => Some(n),
        (true, false) => Some(scale(n, -1.0)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::distance_to_plane;

    #[test]
    fn a_tilted_plane_is_measured_per_sample() {
        // Plane z = 10 + 0.01 x seen from the underside of the plane z = 20 above it,
        // measured along -z from different x: the distance changes with x.
        let n_b = {
            let l = (1.0f64 + 0.01 * 0.01).sqrt();
            [0.01 / l, 0.0, -1.0 / l]
        };
        let b_p = [0.0, 0.0, 20.0];
        // A (outward normal +z) above B (outward normal pointing down).
        let d0 = distance_to_plane([0.0, 0.0, 30.0], [0.0, 0.0, 1.0], b_p, n_b);
        let d1 = distance_to_plane([100.0, 0.0, 30.0], [0.0, 0.0, 1.0], b_p, n_b);
        assert!((d0.expect("hit") - 10.0).abs() < 1e-9);
        // The plane through (0, 0, 20) with slope 0.01 is at z = 20 + 0.01 x: 21 at x 100.
        assert!((d1.expect("hit") - 9.0).abs() < 1e-9);
    }
}
