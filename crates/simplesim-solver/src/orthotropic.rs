//! Elasticity matrices of orthotropic materials (issue #158), in the solver's own orders:
//! 3D Voigt xx, yy, zz, xy, yz, zx with engineering shear strain (see `element`), and
//! the 2D order [uu, vv, nn, uv] (see `element2d`).
//!
//! # Method
//! 1. **Material axes.** The stiffness in the material's own directions 1, 2, 3 is the
//!    inverse of the compliance `simplesim_core::orthotropic::compliance` (R. M. Jones,
//!    *Mechanics of Composite Materials*, 2nd ed., ch. 2 — section and equation number
//!    to be checked). Only the 3 × 3 normal block needs inverting; the shear terms are
//!    G12 (12 ↔ xy), G23 (23 ↔ yz) and G13 (31 ↔ zx).
//! 2. **To world axes.** With engineering shear strain, the Voigt stiffness entries equal
//!    the tensor entries, D_IJ = C_ijkl for I = (ij), J = (kl) (the two shear halves
//!    ε_kl and ε_lk add up to γ). The fourth-order tensor is rotated with
//!    C'_ijkl = a_ip a_jq a_kr a_ls C_pqrs, a_ip = e'_i · e_p (the direction cosines),
//!    which is what the 6 × 6 Bond transformation matrix does in one step (W. L. Bond,
//!    "The mathematics of the physical properties of crystals", Bell System Technical
//!    Journal 22 (1943) 1–72; T. C. T. Ting, *Anisotropic Elasticity*, Oxford, 1996,
//!    ch. 2 — both to be checked). Material direction i in world axes is row i of the
//!    cosine matrix taking world to material axes, so world = Rᵀ material.
//! 3. **2D.** The world stiffness is rotated the same way into the section's axes
//!    (u, v, n = u × v). A 2D model keeps only in-plane strains (plus the hoop strain in
//!    axisymmetric studies), so the in-plane stresses must not depend on the out-of-plane
//!    shears γ_vn, γ_nu, and the other way round. That holds when one material direction
//!    lies along n (the section normal; for axisymmetric studies n is the hoop
//!    direction): otherwise the run is refused in plain English.
//!    * Plane strain and axisymmetric: the [uu, vv, nn, uv] rows and columns of the
//!      rotated 3D stiffness (as for the isotropic D).
//!    * Plane stress (σ_nn = σ_vn = σ_nu = 0): the reduced stiffness Q, the inverse of the
//!      [uu, vv, uv] block of the compliance (Jones, ch. 2, "reduced stiffnesses" — to be
//!      checked), with a zero nn row and column, as for the isotropic plane stress D.
//!
//! Isotropic materials keep the existing matrices (`element::elasticity`,
//! `element2d::elasticity_2d`) unchanged.

use crate::element::{self, Mat6};
use crate::element2d::{Kind2d, Mat4, elasticity_2d};
use crate::solve::SolveError;
use simplesim_core::run::{PlaneFrame, Point};
use simplesim_core::{Material, MaterialOrientation, Orthotropic, Vec3};

/// How far |cos| of the angle between a material direction and the section normal may
/// be from 1 and still count as "along the normal" (about 0.08°).
pub(crate) const ALONG_NORMAL_TOLERANCE: f64 = 1e-6;

/// The note added to the results of an orthotropic run (shown with the solve checks).
pub const ORTHOTROPIC_CRITERIA_NOTE: &str = "This material is orthotropic (stiffer in one \
    direction). Von Mises stress, principal stresses and the factors of safety treat it as \
    if it were the same in every direction, so they are only a rough guide for it.";

/// Voigt index (solver order xx, yy, zz, xy, yz, zx) of the tensor pair (i, j).
fn voigt(i: usize, j: usize) -> usize {
    match (i.min(j), i.max(j)) {
        (0, 0) => 0,
        (1, 1) => 1,
        (2, 2) => 2,
        (0, 1) => 3,
        (1, 2) => 4,
        _ => 5,
    }
}

/// The pairs (i, j) of the Voigt indices 0..6.
const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (2, 0)];

/// Inverse of a small square matrix by Gauss–Jordan elimination with partial pivoting.
/// `None` when a pivot is not above 1e-14 × the largest entry (singular).
pub(crate) fn invert<const N: usize>(a: &[[f64; N]; N]) -> Option<[[f64; N]; N]> {
    let mut m = *a;
    let mut inv = [[0.0; N]; N];
    for (i, row) in inv.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    let scale = a
        .iter()
        .flatten()
        .fold(0.0_f64, |s, v| s.max(v.abs()))
        .max(f64::MIN_POSITIVE);
    for c in 0..N {
        let p = (c..N).max_by(|&x, &y| m[x][c].abs().total_cmp(&m[y][c].abs()))?;
        if m[p][c].abs().is_nan() || m[p][c].abs() <= 1e-14 * scale {
            return None;
        }
        m.swap(c, p);
        inv.swap(c, p);
        let piv = m[c][c];
        for k in 0..N {
            m[c][k] /= piv;
            inv[c][k] /= piv;
        }
        for r in 0..N {
            if r != c {
                let f = m[r][c];
                if f != 0.0 {
                    for k in 0..N {
                        m[r][k] -= f * m[c][k];
                        inv[r][k] -= f * inv[c][k];
                    }
                }
            }
        }
    }
    Some(inv)
}

/// The stiffness of `o` in its own directions 1, 2, 3, in the solver's Voigt order
/// (rows and columns 11, 22, 33, 12, 23, 31). `None` if the normal block is singular.
pub(crate) fn material_stiffness(o: &Orthotropic) -> Option<Mat6> {
    let s = simplesim_core::orthotropic::compliance(o);
    let normal = [
        [s[0][0], s[0][1], s[0][2]],
        [s[1][0], s[1][1], s[1][2]],
        [s[2][0], s[2][1], s[2][2]],
    ];
    let c = invert(&normal)?;
    let mut d = [[0.0; 6]; 6];
    for i in 0..3 {
        d[i][..3].copy_from_slice(&c[i]);
    }
    d[3][3] = o.g12;
    d[4][4] = o.g23;
    d[5][5] = o.g13;
    Some(d)
}

/// Rotates a Voigt stiffness `d` given in axes whose unit vectors, written in the target
/// axes, are `axes[0..3]` (so a vector with components x' in those axes has components
/// x_i = Σ_a axes[a][i] x'_a in the target axes) into the target axes:
/// C_ijkl = Σ a_ai a_bj a_ck a_dl C'_abcd with a_ai = axes[a][i].
pub(crate) fn rotate(d: &Mat6, axes: &[[f64; 3]; 3]) -> Mat6 {
    let c = |p: usize, q: usize, r: usize, s: usize| d[voigt(p, q)][voigt(r, s)];
    let mut out = [[0.0; 6]; 6];
    for (big_i, &(i, j)) in PAIRS.iter().enumerate() {
        for (big_j, &(k, l)) in PAIRS.iter().enumerate() {
            let mut sum = 0.0;
            for a in 0..3 {
                let fa = axes[a][i];
                if fa == 0.0 {
                    continue;
                }
                for b in 0..3 {
                    let fb = fa * axes[b][j];
                    if fb == 0.0 {
                        continue;
                    }
                    for cc in 0..3 {
                        let fc = fb * axes[cc][k];
                        if fc == 0.0 {
                            continue;
                        }
                        for dd in 0..3 {
                            sum += fc * axes[dd][l] * c(a, b, cc, dd);
                        }
                    }
                }
            }
            out[big_i][big_j] = sum;
        }
    }
    out
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// The material directions as rows (unit vectors in world axes); the default
/// orientation (1 along X, 3 along Z) when none is given.
fn directions(orientation: Option<&MaterialOrientation>) -> [[f64; 3]; 3] {
    let o = orientation.cloned().unwrap_or_default();
    [arr(o.direction1), arr(o.direction2), arr(o.direction3)]
}

/// The orthotropic world stiffness, after checking the values (plain-English refusal).
fn world_stiffness(
    m: &Material,
    o: &Orthotropic,
    orientation: Option<&MaterialOrientation>,
) -> Result<Mat6, SolveError> {
    if let Some(problem) = simplesim_core::orthotropic::orthotropic_problems(&m.name, o)
        .into_iter()
        .next()
    {
        return Err(SolveError::NotSupported(problem));
    }
    let local = material_stiffness(o).ok_or_else(|| {
        SolveError::NotSupported(format!(
            "Material '{}': its orthotropic values cannot be used (the stiffness cannot be \
             worked out). Check the values.",
            m.name
        ))
    })?;
    Ok(rotate(&local, &directions(orientation)))
}

/// The isotropic check the solver always made.
fn isotropic_check(m: &Material) -> Result<(), SolveError> {
    if !(m.youngs_modulus > 0.0 && m.poisson_ratio > -1.0 && m.poisson_ratio < 0.5) {
        return Err(SolveError::Numerical(
            "The material needs a positive Young's modulus and a Poisson's ratio below 0.5.".into(),
        ));
    }
    Ok(())
}

/// The 3D elasticity matrix D (world axes) of `m`: the isotropic D, or the orthotropic
/// stiffness turned to world axes with `orientation` (default: 1 along X, 3 along Z).
pub(crate) fn elasticity_3d(
    m: &Material,
    orientation: Option<&MaterialOrientation>,
) -> Result<Mat6, SolveError> {
    match &m.orthotropic {
        None => {
            isotropic_check(m)?;
            Ok(element::elasticity(m.youngs_modulus, m.poisson_ratio))
        }
        Some(o) => world_stiffness(m, o, orientation),
    }
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The 2D elasticity matrix ([uu, vv, nn, uv]) of `m` for `kind` in the section `frame`:
/// the isotropic one, or the orthotropic one (see the module documentation). Refused in
/// plain English when no material direction lies along the section normal (axisymmetric:
/// the hoop direction).
pub(crate) fn elasticity_for_2d(
    m: &Material,
    orientation: Option<&MaterialOrientation>,
    kind: Kind2d,
    frame: &PlaneFrame,
) -> Result<Mat4, SolveError> {
    let Some(o) = &m.orthotropic else {
        isotropic_check(m)?;
        return Ok(elasticity_2d(kind, m.youngs_modulus, m.poisson_ratio));
    };
    let world = world_stiffness(m, o, orientation)?;
    let n = cross(frame.u, frame.v);
    let len = dot(n, n).sqrt();
    let n = n.map(|c| c / len);
    let dirs = directions(orientation);
    if !dirs
        .iter()
        .any(|d| (dot(*d, n).abs() - 1.0).abs() <= ALONG_NORMAL_TOLERANCE)
    {
        return Err(SolveError::NotSupported(if kind.is_axisymmetric() {
            format!(
                "Material '{}' is orthotropic. In an axisymmetric study one of its \
                 directions must go round the axis (the hoop direction, straight out of the \
                 2D shape). Change the material direction.",
                m.name
            )
        } else {
            format!(
                "Material '{}' is orthotropic. In a 2D study one of its directions must \
                 point straight out of the 2D shape (along its normal). Change the material \
                 direction.",
                m.name
            )
        }));
    }
    // World to section axes (u, v, n): the section axes written in world axes are the
    // rows of the inverse rotation, so rotate with the transposed set.
    let rows = [frame.u, frame.v, n];
    let to_section: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|a| rows[a][i]));
    let ds = rotate(&world, &to_section);
    // Section order of `ds`: uu, vv, nn, uv, vn, nu. 2D order: uu, vv, nn, uv.
    let pick = [0, 1, 2, 3];
    let mut d = [[0.0; 4]; 4];
    match kind {
        Kind2d::PlaneStrain | Kind2d::Axisymmetric => {
            for (r, &i) in pick.iter().enumerate() {
                for (c, &j) in pick.iter().enumerate() {
                    d[r][c] = ds[i][j];
                }
            }
        }
        Kind2d::PlaneStress(_) => {
            let s = invert(&ds).ok_or_else(|| {
                SolveError::NotSupported(format!(
                    "Material '{}': its orthotropic values cannot be used (the stiffness \
                     cannot be worked out). Check the values.",
                    m.name
                ))
            })?;
            let plane = [0, 1, 3];
            let block: [[f64; 3]; 3] =
                std::array::from_fn(|r| std::array::from_fn(|c| s[plane[r]][plane[c]]));
            let q = invert(&block).ok_or_else(|| {
                SolveError::NotSupported(format!(
                    "Material '{}': its orthotropic values cannot be used in plane stress. \
                     Check the values.",
                    m.name
                ))
            })?;
            let at = [0, 1, 3];
            for r in 0..3 {
                for c in 0..3 {
                    d[at[r]][at[c]] = q[r][c];
                }
            }
        }
    }
    Ok(d)
}

/// For an orthotropic material in plane stress: the coefficients c with
/// ε_nn = c₀ ε_uu + c₁ ε_vv + c₂ γ_uv, the out-of-plane strain of the section (from the
/// section compliance S: ε_nn = S_n,in σ_in and σ_in = Q ε_in, so c = S_n,in Q; Jones,
/// ch. 2 — to be checked). `None` for an isotropic material or another 2D kind (the
/// isotropic plane stress value −ν/(1−ν) (ε_uu + ε_vv) is used then).
pub(crate) fn plane_stress_nn_strain(
    m: &Material,
    orientation: Option<&MaterialOrientation>,
    kind: Kind2d,
    frame: &PlaneFrame,
) -> Result<Option<[f64; 3]>, SolveError> {
    let (Some(o), Kind2d::PlaneStress(_)) = (&m.orthotropic, kind) else {
        return Ok(None);
    };
    let q = elasticity_for_2d(m, orientation, kind, frame)?;
    let world = world_stiffness(m, o, orientation)?;
    let n = cross(frame.u, frame.v);
    let len = dot(n, n).sqrt();
    let n = n.map(|c| c / len);
    let rows = [frame.u, frame.v, n];
    let to_section: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|a| rows[a][i]));
    let s = invert(&rotate(&world, &to_section)).ok_or_else(|| {
        SolveError::NotSupported(format!(
            "Material '{}': its orthotropic values cannot be used (the stiffness cannot be \
             worked out). Check the values.",
            m.name
        ))
    })?;
    // In-plane indices: 0 uu, 1 vv, 3 uv (both in the section order and in the 2D order).
    let plane = [0, 1, 3];
    Ok(Some(std::array::from_fn(|j| {
        plane.iter().map(|&k| s[2][k] * q[k][plane[j]]).sum()
    })))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::needless_range_loop)]
    use super::*;
    use simplesim_core::{MaterialId, MaterialSource, OrientationSource, PartAxis};

    fn iso(e: f64, nu: f64) -> Orthotropic {
        let g = e / (2.0 * (1.0 + nu));
        Orthotropic {
            e1: e,
            e2: e,
            e3: e,
            g12: g,
            g13: g,
            g23: g,
            nu12: nu,
            nu13: nu,
            nu23: nu,
        }
    }

    /// Distinct values in every slot (valid: positive definite), so a swapped index
    /// shows.
    fn ortho() -> Orthotropic {
        Orthotropic {
            e1: 40_000.0,
            e2: 10_000.0,
            e3: 7_000.0,
            g12: 5_000.0,
            g13: 4_000.0,
            g23: 3_000.0,
            nu12: 0.25,
            nu13: 0.3,
            nu23: 0.35,
        }
    }

    fn material(o: Option<Orthotropic>) -> Material {
        Material {
            id: MaterialId(1),
            name: "Test".into(),
            youngs_modulus: o.map_or(200_000.0, |o| o.e1),
            poisson_ratio: o.map_or(0.3, |o| o.nu12),
            density: 1e-9,
            yield_strength: None,
            ultimate_strength: None,
            compressive_strength: None,
            notes: String::new(),
            source: MaterialSource::User,
            orthotropic: o,
        }
    }

    fn orientation(d1: [f64; 3], d2: [f64; 3]) -> MaterialOrientation {
        let v = |a: [f64; 3]| Vec3::new(a[0], a[1], a[2]);
        let d3 = cross(d1, d2);
        MaterialOrientation {
            source: OrientationSource::PartAxes {
                direction1: PartAxis::X,
                stacked: PartAxis::Z,
            },
            direction1: v(d1),
            direction2: v(d2),
            direction3: v(d3),
        }
    }

    fn mat_vec6(d: &Mat6, x: &[f64; 6]) -> [f64; 6] {
        std::array::from_fn(|i| (0..6).map(|k| d[i][k] * x[k]).sum())
    }

    fn max_diff6(a: &Mat6, b: &Mat6) -> f64 {
        let mut m = 0.0_f64;
        for i in 0..6 {
            for j in 0..6 {
                m = m.max((a[i][j] - b[i][j]).abs());
            }
        }
        m
    }

    /// A tilted, right-handed orientation (direction 1 along (1, 2, 2)/3).
    fn tilted() -> MaterialOrientation {
        let d1 = [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0];
        let d2 = [2.0 / 3.0, 1.0 / 3.0, -2.0 / 3.0];
        orientation(d1, d2)
    }

    #[test]
    fn isotropic_values_give_the_isotropic_matrix_in_any_orientation() {
        let (e, nu) = (200_000.0, 0.3);
        let want = element::elasticity(e, nu);
        let m = material(Some(iso(e, nu)));
        for o in [None, Some(tilted())] {
            let d = elasticity_3d(&m, o.as_ref()).unwrap();
            assert!(max_diff6(&d, &want) < 1e-9 * e, "{d:?}");
        }
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [0.6, 0.8, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        // Material direction 2 along the section normal u × v = (0.8, −0.6, 0).
        let along = orientation([0.6, 0.8, 0.0], [0.8, -0.6, 0.0]);
        for kind in [
            Kind2d::PlaneStress(1.0),
            Kind2d::PlaneStrain,
            Kind2d::Axisymmetric,
        ] {
            let d = elasticity_for_2d(&m, Some(&along), kind, &frame).unwrap();
            let want = elasticity_2d(kind, e, nu);
            for r in 0..4 {
                for c in 0..4 {
                    assert!((d[r][c] - want[r][c]).abs() < 1e-9 * e, "{kind:?} {r} {c}");
                }
            }
        }
    }

    /// Uniaxial stress σ along material direction i (world axes, tilted orientation):
    /// the strain ε = D⁻¹ σ must be σ/E_i along i, −ν_ij σ/E_i along j and no shear in
    /// material axes (Hooke's law for an orthotropic solid, the definition of the
    /// engineering constants; Jones, ch. 2 — to be checked).
    #[test]
    fn uniaxial_stress_along_each_direction_gives_the_engineering_strains() {
        let o = ortho();
        let m = material(Some(o));
        let or = tilted();
        let d = elasticity_3d(&m, Some(&or)).unwrap();
        let s = invert(&d).unwrap();
        let dirs = directions(Some(&or));
        let e = [o.e1, o.e2, o.e3];
        // ν_ij for i, j = 1..3 (ν_ji = ν_ij E_j / E_i).
        let mut nu = [[0.0; 3]; 3];
        nu[0][1] = o.nu12;
        nu[0][2] = o.nu13;
        nu[1][2] = o.nu23;
        nu[1][0] = o.nu12 * o.e2 / o.e1;
        nu[2][0] = o.nu13 * o.e3 / o.e1;
        nu[2][1] = o.nu23 * o.e3 / o.e2;
        let sigma = 100.0;
        for i in 0..3 {
            let a = dirs[i];
            // σ_world = σ a ⊗ a in Voigt order.
            let st: [f64; 6] = PAIRS.map(|(p, q)| sigma * a[p] * a[q]);
            let eps = mat_vec6(&s, &st);
            // Strain tensor (engineering shear halved), then bᵀ ε c.
            let mut t = [[0.0; 3]; 3];
            for (k, &(p, q)) in PAIRS.iter().enumerate() {
                let v = if p == q { eps[k] } else { 0.5 * eps[k] };
                t[p][q] = v;
                t[q][p] = v;
            }
            let strain_along = |b: [f64; 3], c: [f64; 3]| -> f64 {
                (0..3)
                    .map(|p| (0..3).map(|q| b[p] * t[p][q] * c[q]).sum::<f64>())
                    .sum()
            };
            for j in 0..3 {
                let got = strain_along(dirs[j], dirs[j]);
                let want = if i == j {
                    sigma / e[i]
                } else {
                    -nu[i][j] * sigma / e[i]
                };
                assert!((got - want).abs() < 1e-12, "i {i} j {j}: {got} vs {want}");
                for k in j + 1..3 {
                    let shear = strain_along(dirs[j], dirs[k]);
                    assert!(shear.abs() < 1e-12, "shear {j}{k}: {shear}");
                }
            }
        }
    }

    #[test]
    fn rotation_is_a_change_of_axes() {
        // Turning to a tilted orientation and back gives the material stiffness again,
        // and the stiffness stays symmetric.
        let d = material_stiffness(&ortho()).unwrap();
        let dirs = directions(Some(&tilted()));
        let world = rotate(&d, &dirs);
        let back_axes: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|a| dirs[a][i]));
        let back = rotate(&world, &back_axes);
        assert!(max_diff6(&back, &d) < 1e-9 * 40_000.0);
        for i in 0..6 {
            for j in 0..6 {
                assert!((world[i][j] - world[j][i]).abs() < 1e-9 * 40_000.0);
            }
        }
        // 90° about Z (direction 1 along Y): E1 now acts along Y.
        let quarter = orientation([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]);
        let q = elasticity_3d(&material(Some(ortho())), Some(&quarter)).unwrap();
        assert!((q[1][1] - d[0][0]).abs() < 1e-9 * d[0][0]);
        assert!((q[0][0] - d[1][1]).abs() < 1e-9 * d[0][0]);
        assert!((q[3][3] - d[3][3]).abs() < 1e-9);
        assert!((q[4][4] - d[5][5]).abs() < 1e-9);
    }

    #[test]
    fn plane_stress_gives_the_in_plane_engineering_strains() {
        // Section in the XY plane, material directions 1, 2 in-plane at 30° from u and 3
        // along the normal: under σ_uu alone, ε_uu = S'_11 σ with the in-plane compliance
        // turned by 30° (Jones, ch. 2, transformed compliance — to be checked); here
        // checked instead against the uniaxial strains along the material directions.
        let o = ortho();
        let m = material(Some(o));
        let (s30, c30) = 30f64.to_radians().sin_cos();
        let or = orientation([c30, s30, 0.0], [-s30, c30, 0.0]);
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let d = elasticity_for_2d(&m, Some(&or), Kind2d::PlaneStress(1.0), &frame).unwrap();
        // Stress along direction 1 written in (u, v): σ a⊗a with a = (c, s).
        let sig = 50.0;
        let st = [sig * c30 * c30, sig * s30 * s30, sig * c30 * s30];
        let block: [[f64; 3]; 3] = [
            [d[0][0], d[0][1], d[0][3]],
            [d[1][0], d[1][1], d[1][3]],
            [d[3][0], d[3][1], d[3][3]],
        ];
        let s = invert(&block).unwrap();
        let eps: [f64; 3] = std::array::from_fn(|i| (0..3).map(|k| s[i][k] * st[k]).sum());
        // Normal strain along (c, s) and along (−s, c).
        let along = eps[0] * c30 * c30 + eps[1] * s30 * s30 + eps[2] * c30 * s30;
        let across = eps[0] * s30 * s30 + eps[1] * c30 * c30 - eps[2] * c30 * s30;
        assert!((along - sig / o.e1).abs() < 1e-12, "{along}");
        assert!((across + o.nu12 * sig / o.e1).abs() < 1e-12, "{across}");
        assert_eq!(d[2], [0.0; 4]);
    }

    #[test]
    fn no_direction_along_the_normal_is_refused() {
        let m = material(Some(ortho()));
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        for kind in [Kind2d::PlaneStress(1.0), Kind2d::Axisymmetric] {
            let e = elasticity_for_2d(&m, Some(&tilted()), kind, &frame).unwrap_err();
            let SolveError::NotSupported(msg) = e else {
                panic!("{e:?}")
            };
            assert!(msg.starts_with("Material 'Test' is orthotropic."), "{msg}");
            if kind.is_axisymmetric() {
                assert!(msg.contains("hoop direction"), "{msg}");
            } else {
                assert!(msg.contains("along its normal"), "{msg}");
            }
        }
        // The default orientation has direction 3 along Z = the normal: accepted.
        assert!(elasticity_for_2d(&m, None, Kind2d::PlaneStrain, &frame).is_ok());
    }
}
