//! Strain measures derived from the strain tensor: principal strains and the equivalent
//! (von Mises) strain.
//!
//! A strain is given as (εxx, εyy, εzz, γxy, γyz, γzx), dimensionless, the layout of
//! [`crate::run::RunResults::strain`]. The shears are **engineering** shear strains
//! γ = 2 ε_tensor (γxy = ∂ux/∂y + ∂uy/∂x), as finite element codes report them; the
//! tensor shear strains are γ / 2.

use crate::stress::principal_stresses;

/// The principal strains (eigenvalues of the strain tensor, tensor shears γ / 2), sorted
/// E1 ≥ E2 ≥ E3. Uses the same Jacobi eigenvalue routine as the principal stresses
/// ([`principal_stresses`]). Non-finite input gives NaN.
pub fn principal_strains(e: &[f64; 6]) -> [f64; 3] {
    let [xx, yy, zz, gxy, gyz, gzx] = *e;
    principal_stresses(&[xx, yy, zz, 0.5 * gxy, 0.5 * gyz, 0.5 * gzx])
}

/// Equivalent (von Mises) strain
///
/// ε_eq = √(2/3 · e′ᵢⱼ e′ᵢⱼ),
///
/// with e′ the deviatoric part of the strain tensor (e′ᵢⱼ = εᵢⱼ − δᵢⱼ εₖₖ / 3, tensor
/// shears). This is the strain measure work-conjugate to the von Mises stress in
/// plasticity theory (R. Hill, *The Mathematical Theory of Plasticity*, 1950, ch. II;
/// also W. F. Chen & D. J. Han, *Plasticity for Structural Engineers*, 1988, ch. 5 —
/// section numbers to be checked). In engineering shears it reads
///
/// ε_eq = (√2 / 3) · √((εxx − εyy)² + (εyy − εzz)² + (εzz − εxx)² + 3/2 (γxy² + γyz² + γzx²)),
///
/// which equals the definition above (expanding e′ᵢⱼ e′ᵢⱼ; checked in the unit tests).
/// For an elastic bar in uniaxial stress σ (ε = σ/E along it, −ν σ/E across) it gives
/// 2 (1 + ν) / 3 · σ / E, **not** σ / E: some programs scale their "equivalent elastic
/// strain" by 1 / (1 + ν) instead, so compare like with like.
pub fn equivalent_strain(e: &[f64; 6]) -> f64 {
    let [xx, yy, zz, gxy, gyz, gzx] = *e;
    (2.0_f64.sqrt() / 3.0)
        * ((xx - yy).powi(2)
            + (yy - zz).powi(2)
            + (zz - xx).powi(2)
            + 1.5 * (gxy * gxy + gyz * gyz + gzx * gzx))
            .sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ε_eq from the tensor form √(2/3 e′:e′), written out directly.
    fn from_deviator(e: &[f64; 6]) -> f64 {
        let t = [
            [e[0], e[3] / 2.0, e[5] / 2.0],
            [e[3] / 2.0, e[1], e[4] / 2.0],
            [e[5] / 2.0, e[4] / 2.0, e[2]],
        ];
        let m = (t[0][0] + t[1][1] + t[2][2]) / 3.0;
        let mut s = 0.0;
        for (i, row) in t.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                let d = v - if i == j { m } else { 0.0 };
                s += d * d;
            }
        }
        (2.0 / 3.0 * s).sqrt()
    }

    #[test]
    fn engineering_form_equals_the_deviator_form() {
        for e in [
            [1e-3, -2e-4, 3e-4, 5e-4, -1e-4, 2e-4],
            [0.0, 0.0, 0.0, 1e-3, 0.0, 0.0],
            [2.0, 2.0, 2.0, 0.0, 0.0, 0.0],
        ] {
            assert!((equivalent_strain(&e) - from_deviator(&e)).abs() < 1e-15 * (1.0 + e[0]));
        }
    }

    /// Hand-worked: uniaxial stress σ = 100 MPa, E = 200 000 MPa, ν = 0.3:
    /// ε = (5e-4, −1.5e-4, −1.5e-4); differences 6.5e-4, 0, 6.5e-4; sum of squares
    /// 8.45e-7, root 9.1924e-4, times √2/3 = 4.3333e-4 = 2 (1.3) / 3 · 5e-4.
    /// Pure shear γ = 1e-3: √2/3 · √(1.5e-6) = 5.7735e-4 = γ / √3.
    #[test]
    fn hand_worked_cases() {
        let e = [5e-4, -1.5e-4, -1.5e-4, 0.0, 0.0, 0.0];
        assert!((equivalent_strain(&e) - 4.333_333_333e-4).abs() < 1e-13);
        let g = [0.0, 0.0, 0.0, 1e-3, 0.0, 0.0];
        assert!((equivalent_strain(&g) - 1e-3 / 3.0_f64.sqrt()).abs() < 1e-15);
        // Principal strains of pure shear γ: ±γ/2 and 0.
        let p = principal_strains(&g);
        assert!((p[0] - 5e-4).abs() < 1e-18 && p[1].abs() < 1e-18 && (p[2] + 5e-4).abs() < 1e-18);
        let p = principal_strains(&e);
        assert!((p[0] - 5e-4).abs() < 1e-18 && (p[1] + 1.5e-4).abs() < 1e-18);
        assert!((p[2] + 1.5e-4).abs() < 1e-18);
    }
}
