//! Estimate of the thinnest wall of a part, so the automatic mesh can put several
//! elements through it (issue #59).
//!
//! The estimate looks at pairs of CAD faces that face away from each other with material
//! between them:
//! * two parallel planes: their distance (plates, bars, ribs, flanges);
//! * two coaxial cylinders, the larger one convex and the smaller one a bore: the
//!   difference of the radii (tube and pipe walls).
//!
//! A pair counts only when the midpoint between the two faces is inside the solid, so
//! gaps, slots and steps are not mistaken for walls. Only the minimum is used. Curved
//! walls of other kinds (spheres, cones, free-form) are not measured: for those the mesh
//! keeps today's size, which curvature refinement still tightens.

use crate::MeshError;
use crate::fit::{CylinderFit, add, cross, dot, fit_cylinder, norm, scale, sub, unit};
use crate::import::sample_uv;
use crate::session::Session;

type V = [f64; 3];

/// Walls thinner than this share of the part's diagonal are treated as numerical noise.
const MIN_WALL_SHARE: f64 = 1e-4;
/// More faces than this: skip the pair search (it grows with the square of the count).
const MAX_FACES: usize = 400;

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
            // Radial direction at the sample, away from the axis.
            let rel = sub(pts[mid], fit.origin);
            let radial = sub(rel, scale(fit.direction, dot(rel, fit.direction)));
            let Some(u) = unit(radial) else { continue };
            let Some(n) = outward(s, volume, pts[mid], u, eps)? else {
                continue;
            };
            cyls.push(CylFace {
                convex: dot(n, u) > 0.0,
                p: pts[mid],
                fit,
            });
        }
    }

    let mut best = f64::INFINITY;
    let floor = MIN_WALL_SHARE * diag;
    for (i, a) in planes.iter().enumerate() {
        for b in &planes[i + 1..] {
            if dot(a.n, b.n) > -0.9999 {
                continue;
            }
            // `b` must lie behind `a` (inside the material) by d.
            let d = -dot(sub(b.p, a.p), a.n);
            if d <= floor || d >= best {
                continue;
            }
            let tol = 1e-6 * diag + 1e-9;
            let mut found = false;
            for q in a.samples.iter().chain([&a.p]) {
                let onto_b = sub(*q, scale(a.n, d));
                if (0..3).any(|k| onto_b[k] < b.lo[k] - tol || onto_b[k] > b.hi[k] + tol) {
                    continue;
                }
                if s.is_inside(volume, sub(*q, scale(a.n, d / 2.0)))? {
                    found = true;
                    break;
                }
            }
            if found {
                best = d;
            }
        }
    }
    for outer in cyls.iter().filter(|c| c.convex) {
        for bore in cyls.iter().filter(|c| !c.convex) {
            let w = outer.fit.radius - bore.fit.radius;
            if w <= floor || w >= best {
                continue;
            }
            let (da, db) = (outer.fit.direction, bore.fit.direction);
            if norm(cross(da, db)) > 1e-6 {
                continue;
            }
            // Same axis line: the bore's axis point is on the outer axis.
            let rel = sub(bore.fit.origin, outer.fit.origin);
            let off = sub(rel, scale(da, dot(rel, da)));
            if norm(off) > 1e-4 * outer.fit.radius + 1e-9 {
                continue;
            }
            // Midway between the two surfaces, along the outer face's sample direction.
            let rel = sub(outer.p, outer.fit.origin);
            let radial = sub(rel, scale(da, dot(rel, da)));
            let Some(u) = unit(radial) else { continue };
            let axial = scale(da, dot(rel, da));
            let r_mid = 0.5 * (outer.fit.radius + bore.fit.radius);
            let probe = add(add(outer.fit.origin, axial), scale(u, r_mid));
            if s.is_inside(volume, probe)? {
                best = w;
            }
        }
    }
    Ok(best.is_finite().then_some(best))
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
