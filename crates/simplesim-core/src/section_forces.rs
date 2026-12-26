//! Section forces: the force and moment carried across a cut through the part
//! (issue #156). A view of a run; nothing here changes the project.
//!
//! # Method
//! At each station the mesh is cut by the plane through the station with unit normal
//! **n** along A→B. On the cut, the traction is **t** = σ·**n** (Cauchy's formula; e.g.
//! Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., §1–§5 — section to be checked).
//! The stress resultants are its integrals over the cut area S (e.g. Gere & Goodno,
//! *Mechanics of Materials*, the internal forces of a member found from the stresses on
//! a cut — chapter to be checked):
//!
//! - **F** = ∫ **t** dS, split into the axial force N = **F**·**n** (positive = tension)
//!   and the shear forces V₁ = **F**·**e₁**, V₂ = **F**·**e₂**;
//! - **M** = ∫ (**x** − **c**) × **t** dS about the cut's centroid **c**, split into the
//!   torque T = **M**·**n** and the bending moments M₁ = **M**·**e₁**, M₂ = **M**·**e₂**.
//!
//! These are the force and moment that the part beyond the cut (the B side) puts on the
//! part before it (the A side). For a cantilever fixed at A with a tip force **P** at B,
//! **F** = **P** and **M** = (B side lever) — e.g. V = P and |M| = P·(L − x).
//!
//! The axes: 3D: **e₂** is world Z made square to **n** (world X when **n** is along
//! Z), **e₁** = **e₂** × **n**, so (**e₁**, **e₂**, **n**) is right-handed. 2D: **e₂** is
//! the section plane's normal and **e₁** = **e₂** × **n** lies in the plane.
//!
//! **Accuracy.** The forces come from the averaged nodal stress, which is not in exact
//! equilibrium, so a resultant that statics says is zero shows a small value. This is
//! stress-recovery error and falls as the mesh gets finer: on a 200 × 20 × 20 mm Tet10
//! cantilever with a 1000 N tip load, the axial force on a pure-bending cut at x = 103 mm
//! is 79, 39 and 19 N with 20, 40 and 60 elements along the beam (shear and moment stay
//! within 1.2 % and 0.01 %; see `simplesim-solver/tests/section_forces.rs`).
//!
//! The stress used is the nodal (averaged) stress of the run, read inside each element
//! with its shape functions (Tet10 / Tri6: quadratic; Tet4 / Tri3: linear). Each element
//! is cut by its straight corner shape (curved Tet10 / Tri6 sides are cut as straight).
//! A Tet10's stress on a cut is quadratic, the lever arm linear, so the moment integrand
//! is cubic: the 7-point degree-5 triangle rule (Radon 1948; Stroud, *Approximate
//! Calculation of Multiple Integrals*, 1971, formula T2:5-1 — to be checked; tested here
//! to integrate every monomial up to degree 5 exactly) and the 3-point Gauss–Legendre
//! rule on 2D cut lines (degree 5) integrate them exactly.
//!
//! 2D: plane stress integrates over the cut line × the plate thickness; plane strain per
//! 1 mm of thickness (forces in N per mm of depth, moments in N·mm per mm). In 2D only
//! the axial force, the in-plane shear V₁ and the in-plane bending moment M₂ exist; the
//! others are `None`. Axisymmetric studies are refused (decision for #156: the resultants
//! of a ring cut need the 2π r weighting and only the axial force is non-zero; not done
//! yet, so it is refused rather than shown wrong).
//!
//! A node exactly on the cut plane counts as on the B side, so a cut along element faces
//! takes each face once. If that cuts nothing (a cut exactly on the part's end face on
//! the A side), the node counts as on the A side instead, so the cut is that end face.

use crate::model::Dimension;
use crate::results_sampling::{
    Location, add, cross, dot, is_positive, lerp, norm, scale, sub, unit,
};
use crate::run::{FeMesh, Point, RunResults};

/// The largest number of stations of one request.
pub const MAX_STATIONS: usize = 10_000;

/// The force and moment carried across one cut (N, N·mm; 2D plane strain: per mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionForces {
    /// Cut area (mm²); 2D: cut length × thickness (plane strain: × 1 mm).
    pub area: f64,
    /// Centroid of the cut (mm); the moments are taken about it.
    pub centroid: Point,
    /// Unit normal of the cut, along A→B.
    pub normal: Point,
    /// First cross direction **e₁** (unit).
    pub axis_1: Point,
    /// Second cross direction **e₂** (unit); 2D: the section plane's normal.
    pub axis_2: Point,
    /// Axial force N (N), positive in tension.
    pub axial: f64,
    /// Shear force along **e₁** (N); 2D: the in-plane shear.
    pub shear_1: f64,
    /// Shear force along **e₂** (N); `None` in 2D.
    pub shear_2: Option<f64>,
    /// Torque about **n** (N·mm); `None` in 2D.
    pub torque: Option<f64>,
    /// Bending moment about **e₁** (N·mm); `None` in 2D.
    pub bending_1: Option<f64>,
    /// Bending moment about **e₂** (N·mm); 2D: the in-plane bending moment.
    pub bending_2: f64,
}

/// One station between A and B.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionStation {
    /// Distance from A (mm).
    pub distance: f64,
    /// The station's point on the line A→B (mm).
    pub point: Point,
    /// The section forces there; `None` when the plane does not cut the part.
    pub forces: Option<SectionForces>,
}

/// 7-point degree-5 triangle rule: barycentric points and weights (sum 1). Radon (1948);
/// Stroud (1971) T2:5-1 — to be checked; exactness is tested below.
fn triangle_rule() -> [([f64; 3], f64); 7] {
    let r = 15.0_f64.sqrt();
    let a = (6.0 - r) / 21.0;
    let b = (6.0 + r) / 21.0;
    let wa = (155.0 - r) / 1200.0;
    let wb = (155.0 + r) / 1200.0;
    [
        ([1.0 / 3.0; 3], 9.0 / 40.0),
        ([a, a, 1.0 - 2.0 * a], wa),
        ([a, 1.0 - 2.0 * a, a], wa),
        ([1.0 - 2.0 * a, a, a], wa),
        ([b, b, 1.0 - 2.0 * b], wb),
        ([b, 1.0 - 2.0 * b, b], wb),
        ([1.0 - 2.0 * b, b, b], wb),
    ]
}

/// 3-point Gauss–Legendre rule on [0, 1] (degree 5): points and weights (sum 1).
fn line_rule() -> [(f64, f64); 3] {
    let h = 0.5 * 0.6_f64.sqrt();
    [
        (0.5 - h, 5.0 / 18.0),
        (0.5, 8.0 / 18.0),
        (0.5 + h, 5.0 / 18.0),
    ]
}

/// σ·n for stress (xx, yy, zz, xy, yz, zx).
fn traction(s: &[f64; 6], n: Point) -> Point {
    let [xx, yy, zz, xy, yz, zx] = *s;
    [
        xx * n[0] + xy * n[1] + zx * n[2],
        xy * n[0] + yy * n[1] + yz * n[2],
        zx * n[0] + yz * n[1] + zz * n[2],
    ]
}

/// Running integrals over a cut, relative to the reference point `origin`.
#[derive(Default)]
struct Sums {
    area: f64,
    first: Point,
    force: Point,
    moment: Point,
}

impl Sums {
    fn add(&mut self, w: f64, r: Point, t: Point) {
        self.area += w;
        self.first = add(self.first, scale(r, w));
        self.force = add(self.force, scale(t, w));
        self.moment = add(self.moment, scale(cross(r, t), w));
    }
}

/// Cross directions (e₁, e₂) for a 3D cut normal `n` (see the module notes).
fn axes_3d(n: Point) -> (Point, Point) {
    let pick = if n[2].abs() < 0.9999 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let e2 = unit(sub(pick, scale(n, dot(pick, n)))).unwrap_or([0.0, 0.0, 1.0]);
    (cross(e2, n), e2)
}

/// Thickness weighting of a 2D study: plate thickness (plane stress) or 1 mm (plane
/// strain). Refuses axisymmetric and a 3D dimension on a 2D mesh.
fn thickness_2d(dimension: &Dimension) -> Result<f64, String> {
    match dimension {
        Dimension::PlaneStress { thickness } => Ok(*thickness),
        Dimension::PlaneStrain => Ok(1.0),
        Dimension::Axisymmetric => Err(
            "Section forces are not available for axisymmetric studies yet. Use a 3D study \
             of the part to see them."
                .into(),
        ),
        Dimension::Solid3d => Err("The 2D mesh does not match a 3D study.".into()),
    }
}

/// The force and moment across the cut of `mesh` by the plane through `point` with
/// normal `normal` (any length), from the nodal `stress` (MPa). `Ok(None)` when the plane
/// does not cut the part; `Err` with a plain-English reason when the cut cannot be made.
pub fn cut_forces(
    mesh: &FeMesh,
    stress: &[[f64; 6]],
    dimension: &Dimension,
    point: Point,
    normal: Point,
) -> Result<Option<SectionForces>, String> {
    if stress.len() != mesh.nodes.len() {
        return Err("The results do not match the mesh (stress count).".into());
    }
    if !point.iter().chain(&normal).all(|v| v.is_finite()) {
        return Err("The cut point or direction is not a finite number.".into());
    }
    if mesh.has_shells_or_beams() {
        // They would be missing from the sum.
        return Err(
            "Section forces do not work in a study with shells or beams yet. For a beam look at \
             the forces along it."
                .into(),
        );
    }
    match mesh.plane {
        Some(_) => match cut_2d(mesh, stress, dimension, point, normal, true)? {
            Some(f) => Ok(Some(f)),
            None => cut_2d(mesh, stress, dimension, point, normal, false),
        },
        None => {
            if dimension.is_2d() {
                return Err("The 3D mesh does not match a 2D study.".into());
            }
            let n = unit(normal).ok_or("The cut direction has no length.")?;
            Ok(cut_3d(mesh, stress, point, n, true)
                .or_else(|| cut_3d(mesh, stress, point, n, false)))
        }
    }
}

/// `zero_on_b`: a node on the plane counts as on the B side (else on the A side).
fn cut_3d(
    mesh: &FeMesh,
    stress: &[[f64; 6]],
    point: Point,
    n: Point,
    zero_on_b: bool,
) -> Option<SectionForces> {
    let d: Vec<f64> = mesh.nodes.iter().map(|&x| dot(sub(x, point), n)).collect();
    let rule = triangle_rule();
    let mut sums = Sums::default();
    let unit_bary =
        |i: usize| -> [f64; 4] { std::array::from_fn(|k| if k == i { 1.0 } else { 0.0 }) };
    for (e, t) in mesh.tets.iter().enumerate() {
        let dist = t.map(|i| d[i]);
        let side = dist.map(|v| if zero_on_b { v >= 0.0 } else { v > 0.0 });
        let plus = side.iter().filter(|&&s| s).count();
        if plus == 0 || plus == 4 {
            continue;
        }
        let x = t.map(|i| mesh.nodes[i]);
        // Where edge (i, j) crosses the plane: barycentric coordinates and position.
        let crossing = |i: usize, j: usize| -> ([f64; 4], Point) {
            let s = dist[i] / (dist[i] - dist[j]);
            let (bi, bj) = (unit_bary(i), unit_bary(j));
            (
                std::array::from_fn(|k| bi[k] * (1.0 - s) + bj[k] * s),
                lerp(x[i], x[j], s),
            )
        };
        let pos: Vec<usize> = (0..4).filter(|&k| side[k]).collect();
        let neg: Vec<usize> = (0..4).filter(|&k| !side[k]).collect();
        let polygon: Vec<([f64; 4], Point)> = match (pos.as_slice(), neg.as_slice()) {
            ([a], [o1, o2, o3]) | ([o1, o2, o3], [a]) => {
                vec![crossing(*a, *o1), crossing(*a, *o2), crossing(*a, *o3)]
            }
            ([a, b], [c, dd]) => vec![
                crossing(*a, *c),
                crossing(*a, *dd),
                crossing(*b, *dd),
                crossing(*b, *c),
            ],
            _ => continue,
        };
        let mid = mesh.mid.get(e).map_or(&[][..], |m| &m[..]);
        for k in 1..polygon.len() - 1 {
            let tri = [polygon[0], polygon[k], polygon[k + 1]];
            let area = 0.5 * norm(cross(sub(tri[1].1, tri[0].1), sub(tri[2].1, tri[0].1)));
            if !is_positive(area) {
                continue;
            }
            for (z, w) in rule {
                let bary: [f64; 4] =
                    std::array::from_fn(|c| (0..3).map(|v| z[v] * tri[v].0[c]).sum());
                let xq: Point = std::array::from_fn(|c| (0..3).map(|v| z[v] * tri[v].1[c]).sum());
                let s = Location::new(e, true, t, mid, &bary).value_of(stress);
                sums.add(w * area, sub(xq, point), traction(&s, n));
            }
        }
    }
    let (e1, e2) = axes_3d(n);
    finish(sums, point, n, e1, e2, false)
}

fn cut_2d(
    mesh: &FeMesh,
    stress: &[[f64; 6]],
    dimension: &Dimension,
    point: Point,
    normal: Point,
    zero_on_b: bool,
) -> Result<Option<SectionForces>, String> {
    let thickness = thickness_2d(dimension)?;
    let frame = mesh.plane.ok_or("The mesh has no section plane.")?;
    let w = unit(frame.normal()).ok_or("The section plane has no normal.")?;
    // The cut direction taken into the plane.
    let nl = [dot(normal, frame.u), dot(normal, frame.v)];
    let len = (nl[0] * nl[0] + nl[1] * nl[1]).sqrt();
    if !is_positive(len - 1e-9 * norm(normal)) {
        return Err(
            "The cut direction is square to the 2D section plane. Give a direction in the plane."
                .into(),
        );
    }
    let nl = [nl[0] / len, nl[1] / len];
    let n = add(scale(frame.u, nl[0]), scale(frame.v, nl[1]));
    let pl = frame.to_local(point);
    let point = frame.to_world(pl);
    let d: Vec<f64> = mesh
        .nodes
        .iter()
        .map(|&x| {
            let q = frame.to_local(x);
            (q[0] - pl[0]) * nl[0] + (q[1] - pl[1]) * nl[1]
        })
        .collect();
    let rule = line_rule();
    let mut sums = Sums::default();
    let unit_bary =
        |i: usize| -> [f64; 3] { std::array::from_fn(|k| if k == i { 1.0 } else { 0.0 }) };
    for (e, t) in mesh.tris.iter().enumerate() {
        let dist = t.map(|i| d[i]);
        let side = dist.map(|v| if zero_on_b { v >= 0.0 } else { v > 0.0 });
        let plus = side.iter().filter(|&&s| s).count();
        if plus == 0 || plus == 3 {
            continue;
        }
        let x = t.map(|i| mesh.nodes[i]);
        let crossing = |i: usize, j: usize| -> ([f64; 3], Point) {
            let s = dist[i] / (dist[i] - dist[j]);
            let (bi, bj) = (unit_bary(i), unit_bary(j));
            (
                std::array::from_fn(|k| bi[k] * (1.0 - s) + bj[k] * s),
                lerp(x[i], x[j], s),
            )
        };
        let lone = (0..3)
            .find(|&k| side.iter().filter(|&&s| s == side[k]).count() == 1)
            .unwrap_or(0);
        let others: Vec<usize> = (0..3).filter(|&k| k != lone).collect();
        let (p, q) = (crossing(lone, others[0]), crossing(lone, others[1]));
        let length = norm(sub(q.1, p.1));
        if !is_positive(length) {
            continue;
        }
        let mid = mesh.tri_mid.get(e).map_or(&[][..], |m| &m[..]);
        for (s, wq) in rule {
            let bary: [f64; 3] = std::array::from_fn(|c| p.0[c] * (1.0 - s) + q.0[c] * s);
            let xq = lerp(p.1, q.1, s);
            let st = Location::new(e, true, t, mid, &bary).value_of(stress);
            sums.add(wq * length * thickness, sub(xq, point), traction(&st, n));
        }
    }
    let e2 = w;
    let e1 = cross(e2, n);
    Ok(finish(sums, point, n, e1, e2, true))
}

fn finish(
    sums: Sums,
    point: Point,
    n: Point,
    e1: Point,
    e2: Point,
    flat: bool,
) -> Option<SectionForces> {
    if !is_positive(sums.area) {
        return None;
    }
    let rc = scale(sums.first, 1.0 / sums.area);
    // Moment about the centroid: ∫ (r − rc) × t = ∫ r × t − rc × F.
    let m = sub(sums.moment, cross(rc, sums.force));
    let f = sums.force;
    Some(SectionForces {
        area: sums.area,
        centroid: add(point, rc),
        normal: n,
        axis_1: e1,
        axis_2: e2,
        axial: dot(f, n),
        shear_1: dot(f, e1),
        shear_2: (!flat).then(|| dot(f, e2)),
        torque: (!flat).then(|| dot(m, n)),
        bending_1: (!flat).then(|| dot(m, e1)),
        bending_2: dot(m, e2),
    })
}

/// Section forces at `stations` evenly spaced cuts from `a` to `b` (mm), both ends
/// included (one station: the middle), each cut square to A→B. 2D: A and B are taken
/// into the section plane.
pub fn section_forces_of(
    mesh: &FeMesh,
    stress: &[[f64; 6]],
    dimension: &Dimension,
    a: Point,
    b: Point,
    stations: usize,
) -> Result<Vec<SectionStation>, String> {
    if stations == 0 || stations > MAX_STATIONS {
        return Err(format!("Ask for 1 to {MAX_STATIONS} stations."));
    }
    if mesh.is_2d() {
        thickness_2d(dimension)?;
    }
    let (a, b) = match mesh.plane {
        Some(frame) => (
            frame.to_world(frame.to_local(a)),
            frame.to_world(frame.to_local(b)),
        ),
        None => (a, b),
    };
    let ab = sub(b, a);
    let length = norm(ab);
    if !is_positive(length) {
        return Err(
            "Start and end are the same point (in the 2D plane: one is straight above the other). \
             Pick two different points."
                .into(),
        );
    }
    let mut out = Vec::with_capacity(stations);
    for k in 0..stations {
        let s = if stations == 1 {
            0.5
        } else {
            k as f64 / (stations - 1) as f64
        };
        let point = lerp(a, b, s);
        out.push(SectionStation {
            distance: s * length,
            point,
            forces: cut_forces(mesh, stress, dimension, point, ab)?,
        });
    }
    Ok(out)
}

/// [`section_forces_of`] for a run's results.
pub fn section_forces(
    results: &RunResults,
    a: Point,
    b: Point,
    stations: usize,
) -> Result<Vec<SectionStation>, String> {
    section_forces_of(
        &results.mesh,
        &results.stress,
        &results.dimension,
        a,
        b,
        stations,
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::results_sampling::test_meshes::*;
    use crate::run::PlaneFrame;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1.0)
    }

    /// The 7-point rule integrates x^i y^j (i + j ≤ 5) over the unit triangle exactly:
    /// ∫ x^i y^j = i! j! / (i + j + 2)! (e.g. Zienkiewicz & Taylor, the area-coordinate
    /// integration formula — section to be checked).
    #[test]
    fn triangle_rule_is_degree_5() {
        let fact = |n: u32| (1..=n).product::<u32>().max(1) as f64;
        for i in 0..=5u32 {
            for j in 0..=(5 - i) {
                let exact = fact(i) * fact(j) / fact(i + j + 2);
                // Unit triangle (0,0),(1,0),(0,1) has area 1/2; rule weights sum to 1.
                let got: f64 = triangle_rule()
                    .iter()
                    .map(|(z, w)| 0.5 * w * z[1].powi(i as i32) * z[2].powi(j as i32))
                    .sum();
                assert!((got - exact).abs() < 1e-15, "x^{i} y^{j}: {got} vs {exact}");
            }
        }
        let line: f64 = line_rule().iter().map(|(t, w)| w * t.powi(5)).sum();
        assert!((line - 1.0 / 6.0).abs() < 1e-15);
    }

    /// Uniform stress: N = σxx A, V = τ A exactly, no moments; cuts on a node layer and
    /// between layers give the same area (each face counted once).
    #[test]
    fn uniform_stress_gives_exact_resultants() {
        for quadratic in [false, true] {
            let mesh = box_mesh([10.0, 4.0, 3.0], [5, 2, 3], quadratic, 0.2);
            let s = [100.0, 7.0, -3.0, 20.0, 5.0, -30.0];
            let stress = vec![s; mesh.nodes.len()];
            // x = 2 is a node layer (cells of 2 mm); x = 5 is between layers only with
            // distortion inside; both must work.
            for x in [2.0, 5.0, 7.3] {
                let f = cut_forces(
                    &mesh,
                    &stress,
                    &Dimension::Solid3d,
                    [x, 1.0, 1.0],
                    [1.0, 0.0, 0.0],
                )
                .unwrap()
                .unwrap();
                let a = 12.0;
                assert!(close(f.area, a, 1e-12), "area {}", f.area);
                assert!(close(f.axial, 100.0 * a, 1e-12));
                // e2 = Z, e1 = Z × X = Y.
                assert!(close(f.shear_1, 20.0 * a, 1e-12), "V1 {}", f.shear_1);
                assert!(close(f.shear_2.unwrap(), -30.0 * a, 1e-12));
                assert!(f.torque.unwrap().abs() < 1e-9);
                assert!(f.bending_1.unwrap().abs() < 1e-9);
                assert!(f.bending_2.abs() < 1e-9);
                assert!(norm(sub(f.centroid, [x, 2.0, 1.5])) < 1e-9);
            }
        }
    }

    /// Bending σxx = k (z − 1.5): M about e1 = Y is k I = k b h³ / 12 (flexure: Gere &
    /// Goodno, eq. 5-13). Torsion τxy = −k (z − 1.5), τzx = k (y − 2): T = k J with
    /// J = b h (b² + h²) / 12 (polar moment of a rectangle). Quadratic σxx = k (z − 1.5)²
    /// on Tet10 (reproduced exactly): N = k I.
    #[test]
    fn linear_and_quadratic_fields_give_exact_moments() {
        let (b, h, k) = (4.0, 3.0, 10.0);
        let i = b * h * h * h / 12.0;
        let j = b * h * (b * b + h * h) / 12.0;
        for quadratic in [false, true] {
            let mesh = box_mesh([10.0, b, h], [5, 3, 3], quadratic, 0.2);
            let stress: Vec<[f64; 6]> = mesh
                .nodes
                .iter()
                .map(|p| {
                    let (y, z) = (p[1] - 2.0, p[2] - 1.5);
                    [k * z, 0.0, 0.0, -k * z, 0.0, k * y]
                })
                .collect();
            let f = cut_forces(
                &mesh,
                &stress,
                &Dimension::Solid3d,
                [4.1, 0.0, 0.0],
                [2.0, 0.0, 0.0],
            )
            .unwrap()
            .unwrap();
            assert!(
                close(f.bending_1.unwrap(), k * i, 1e-12),
                "M1 {}",
                f.bending_1.unwrap()
            );
            assert!(
                close(f.torque.unwrap(), k * j, 1e-12),
                "T {}",
                f.torque.unwrap()
            );
            assert!(f.axial.abs() < 1e-9);
        }
        let mesh = box_mesh([10.0, b, h], [5, 3, 3], true, 0.2);
        let stress: Vec<[f64; 6]> = mesh
            .nodes
            .iter()
            .map(|p| [k * (p[2] - 1.5).powi(2), 0.0, 0.0, 0.0, 0.0, 0.0])
            .collect();
        let f = cut_forces(
            &mesh,
            &stress,
            &Dimension::Solid3d,
            [6.7, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        )
        .unwrap()
        .unwrap();
        assert!(close(f.axial, k * i, 1e-12), "N {}", f.axial);
    }

    #[test]
    fn oblique_cut_and_missed_part() {
        let mesh = box_mesh([10.0, 4.0, 3.0], [5, 2, 2], false, 0.0);
        let stress = vec![[50.0, 0.0, 0.0, 0.0, 0.0, 0.0]; mesh.nodes.len()];
        // A plane that misses the part.
        let none = cut_forces(
            &mesh,
            &stress,
            &Dimension::Solid3d,
            [20.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        )
        .unwrap();
        assert!(none.is_none());
        // A cut tilted 30° about Z: area = 12 / cos 30°, F = σ·n A has F·n = 50 cos² 30° A.
        let c = 30f64.to_radians().cos();
        let n = [c, 30f64.to_radians().sin(), 0.0];
        let f = cut_forces(&mesh, &stress, &Dimension::Solid3d, [5.0, 2.0, 1.5], n)
            .unwrap()
            .unwrap();
        assert!(close(f.area, 12.0 / c, 1e-12));
        assert!(close(f.axial, 50.0 * c * c * 12.0 / c, 1e-12));
    }

    #[test]
    fn stations_run_from_a_to_b() {
        let mesh = box_mesh([10.0, 4.0, 3.0], [5, 2, 2], false, 0.0);
        let stress = vec![[50.0, 0.0, 0.0, 0.0, 0.0, 0.0]; mesh.nodes.len()];
        let s = section_forces_of(
            &mesh,
            &stress,
            &Dimension::Solid3d,
            [-2.0, 2.0, 1.5],
            [12.0, 2.0, 1.5],
            8,
        )
        .unwrap();
        assert_eq!(s.len(), 8);
        for st in &s {
            let x = st.point[0];
            assert!((st.distance - (x + 2.0)).abs() < 1e-12);
            // The cuts at x = 0 and x = 10 are the end faces; outside 0..10 nothing is
            // cut.
            let inside = (0.0..=10.0).contains(&x);
            if let Some(f) = st.forces {
                assert!(close(f.area, 12.0, 1e-12), "area {} at x = {x}", f.area);
                assert!(close(f.axial, 600.0, 1e-12));
            }
            assert_eq!(st.forces.is_some(), inside, "x = {x}");
        }
        assert!(
            section_forces_of(&mesh, &stress, &Dimension::Solid3d, [1.0; 3], [1.0; 3], 3).is_err()
        );
        assert!(
            section_forces_of(&mesh, &stress, &Dimension::Solid3d, [0.0; 3], [1.0; 3], 0).is_err()
        );
    }

    /// 2D plane stress in a tilted plane: uniform σuu gives N = σ h t; bending
    /// σuu = k (t − h/2) gives M about the plane normal = −k t h³ / 12 (r × u = −t' w).
    #[test]
    fn plane_stress_and_plane_strain_resultants() {
        let frame = tilted_frame();
        let (l, h, th, k) = (10.0, 4.0, 2.5, 6.0);
        for quadratic in [false, true] {
            let mesh = rect_mesh(frame, [l, h], [5, 4], quadratic, 0.2);
            let stress: Vec<[f64; 6]> = mesh
                .nodes
                .iter()
                .map(|&p| {
                    let st = frame.to_local(p);
                    frame.stress_to_world([80.0 + k * (st[1] - h / 2.0), 0.0, 0.0, 15.0])
                })
                .collect();
            let p = frame.to_world([3.3, 1.0]);
            let f = cut_forces(
                &mesh,
                &stress,
                &Dimension::PlaneStress { thickness: th },
                p,
                frame.u,
            )
            .unwrap()
            .unwrap();
            assert!(close(f.area, h * th, 1e-12));
            assert!(close(f.axial, 80.0 * h * th, 1e-12), "N {}", f.axial);
            // e1 = w × u = v: shear τuv h t.
            assert!(close(f.shear_1, 15.0 * h * th, 1e-12), "V {}", f.shear_1);
            assert!(
                close(f.bending_2, -k * th * h * h * h / 12.0, 1e-12),
                "M {}",
                f.bending_2
            );
            assert!(f.shear_2.is_none() && f.torque.is_none() && f.bending_1.is_none());
            let g = cut_forces(&mesh, &stress, &Dimension::PlaneStrain, p, frame.u)
                .unwrap()
                .unwrap();
            assert!(close(g.axial, 80.0 * h, 1e-12));
        }
    }

    #[test]
    fn axisymmetric_is_refused_in_plain_english() {
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let mesh = rect_mesh(frame, [5.0, 10.0], [2, 2], false, 0.0);
        let stress = vec![[0.0; 6]; mesh.nodes.len()];
        let e = section_forces_of(
            &mesh,
            &stress,
            &Dimension::Axisymmetric,
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 9.0],
            3,
        )
        .unwrap_err();
        assert!(e.contains("axisymmetric"), "{e}");
    }
}
