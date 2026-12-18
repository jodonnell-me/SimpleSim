//! Stress measures derived from the stress tensor: principal stresses, Tresca (maximum
//! shear) stress and the factor of safety by four failure criteria.
//!
//! Everything works on one stress tensor in world components (xx, yy, zz, xy, yz, zx),
//! MPa, the layout of [`crate::run::RunResults::stress`]. 2D results carry the same
//! world tensor (with the out-of-plane component along the section normal), so the
//! functions here serve 3D and 2D studies alike.
//!
//! # Sources
//! Formulas follow Budynas & Nisbett, *Shigley's Mechanical Engineering Design*, 10th ed.,
//! chapter 5 (failure from static loading). Section and equation numbers below were
//! written from memory and are **to be checked** against the book.

use crate::model::Material;
use crate::run::von_mises;

/// Largest number of Jacobi sweeps. A symmetric 3 × 3 matrix needs four or five; the
/// limit only stops a loop on non-finite input.
const MAX_SWEEPS: usize = 50;

/// The principal stresses (MPa) of a stress tensor given as (σxx, σyy, σzz, τxy, τyz,
/// τzx), sorted P1 ≥ P2 ≥ P3.
///
/// Computed by the cyclic Jacobi eigenvalue method (Golub & Van Loan, *Matrix
/// Computations*, 4th ed., §8.5 "Jacobi methods"; rotation formulas as in Press et al.,
/// *Numerical Recipes*, 3rd ed., §11.1 — section numbers to be checked). Jacobi is
/// accurate to rounding error also when two or three principal stresses are equal,
/// where the closed-form (cubic) solution loses accuracy. Non-finite input gives NaN.
pub fn principal_stresses(s: &[f64; 6]) -> [f64; 3] {
    if s.iter().any(|v| !v.is_finite()) {
        return [f64::NAN; 3];
    }
    let [xx, yy, zz, xy, yz, zx] = *s;
    let mut a = [[xx, xy, zx], [xy, yy, yz], [zx, yz, zz]];
    for sweep in 0..MAX_SWEEPS {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off == 0.0 || !off.is_finite() {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let apq = a[p][q];
            if apq == 0.0 {
                continue;
            }
            // After a few sweeps, an off-diagonal term too small to change either
            // diagonal term is set to zero (Numerical Recipes' test).
            let g = 100.0 * apq.abs();
            if sweep > 3 && a[p][p].abs() + g == a[p][p].abs() && a[q][q].abs() + g == a[q][q].abs()
            {
                a[p][q] = 0.0;
                a[q][p] = 0.0;
                continue;
            }
            // Rotation angle φ with t = tan φ zeroing a[p][q]; the smaller root is used.
            let theta = (a[q][q] - a[p][p]) / (2.0 * apq);
            let t = if theta.abs() > 1e150 {
                0.5 / theta
            } else {
                let sign = if theta < 0.0 { -1.0 } else { 1.0 };
                sign / (theta.abs() + (theta * theta + 1.0).sqrt())
            };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let sn = t * c;
            // A ← Jᵀ A J, columns then rows.
            for row in &mut a {
                let (kp, kq) = (row[p], row[q]);
                row[p] = c * kp - sn * kq;
                row[q] = sn * kp + c * kq;
            }
            for k in 0..3 {
                let (pk, qk) = (a[p][k], a[q][k]);
                a[p][k] = c * pk - sn * qk;
                a[q][k] = sn * pk + c * qk;
            }
            a[p][q] = 0.0;
            a[q][p] = 0.0;
        }
    }
    let mut d = [a[0][0], a[1][1], a[2][2]];
    d.sort_by(|x, y| y.total_cmp(x));
    d
}

/// Tresca stress P1 − P3 (MPa): the diameter of the largest Mohr circle, twice the
/// maximum shear stress (Shigley's 10th ed., §5-4 — to be checked).
pub fn tresca(s: &[f64; 6]) -> f64 {
    let p = principal_stresses(s);
    p[0] - p[2]
}

/// Maximum shear stress (P1 − P3) / 2 (MPa).
pub fn max_shear(s: &[f64; 6]) -> f64 {
    0.5 * tresca(s)
}

/// The strengths a factor of safety can use (MPa, all positive when given).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Strengths {
    /// Yield strength S_y (ductile criteria).
    pub yield_strength: Option<f64>,
    /// Ultimate tensile strength S_ut (brittle criteria).
    pub tensile_strength: Option<f64>,
    /// Ultimate compressive strength S_uc, as a positive number (brittle criteria).
    pub compressive_strength: Option<f64>,
}

impl Strengths {
    /// The strengths of a material: its yield, ultimate (tensile) and compressive
    /// strength.
    pub fn of(material: &Material) -> Self {
        Self {
            yield_strength: material.yield_strength,
            tensile_strength: material.ultimate_strength,
            compressive_strength: material.compressive_strength,
        }
    }
}

/// How the factor of safety is worked out from the stress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FosCriterion {
    /// Maximum von Mises stress (distortion energy), for ductile materials:
    /// n = S_y / σ_vm (Shigley's 10th ed., §5-5 — to be checked). The default.
    #[default]
    VonMises,
    /// Maximum shear stress (Tresca), for ductile materials: n = S_y / (P1 − P3)
    /// (Shigley's 10th ed., §5-4 — to be checked). A little more cautious than von Mises.
    Tresca,
    /// Mohr-Coulomb for brittle materials (the brittle Coulomb-Mohr form):
    /// 1/n = max(P1, 0) / S_ut − min(P3, 0) / S_uc (Shigley's 10th ed., §5-9 — to be
    /// checked). With P1 ≥ 0 ≥ P3 this is P1/S_ut − P3/S_uc; when all principal stresses
    /// are tensile it is P1/S_ut, when all are compressive −P3/S_uc.
    MohrCoulomb,
    /// Maximum normal stress for brittle materials:
    /// 1/n = max(max(P1, 0) / S_ut, −min(P3, 0) / S_uc) (Shigley's 10th ed., §5-8 —
    /// to be checked).
    MaxNormal,
}

/// A factor of safety that cannot be worked out because the material lacks a strength.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", .criterion.missing_message(.missing))]
pub struct MissingStrength {
    /// The criterion asked for.
    pub criterion: FosCriterion,
    /// Plain-English names of the strengths that are missing (or not above zero).
    pub missing: Vec<&'static str>,
}

impl FosCriterion {
    /// Every criterion, in the order shown in menus.
    pub const ALL: [FosCriterion; 4] = [
        FosCriterion::VonMises,
        FosCriterion::Tresca,
        FosCriterion::MohrCoulomb,
        FosCriterion::MaxNormal,
    ];

    /// Plain-English name, for menus and labels.
    pub fn label(self) -> &'static str {
        match self {
            FosCriterion::VonMises => "Max von Mises stress",
            FosCriterion::Tresca => "Max shear stress (Tresca)",
            FosCriterion::MohrCoulomb => "Mohr-Coulomb (brittle)",
            FosCriterion::MaxNormal => "Max normal stress (brittle)",
        }
    }

    /// Short name for column titles and the colour bar: "von Mises", "Tresca",
    /// "Mohr-Coulomb", "max normal".
    pub fn short_name(self) -> &'static str {
        match self {
            FosCriterion::VonMises => "von Mises",
            FosCriterion::Tresca => "Tresca",
            FosCriterion::MohrCoulomb => "Mohr-Coulomb",
            FosCriterion::MaxNormal => "max normal",
        }
    }

    /// Short name for the command line: `von-mises`, `tresca`, `mohr-coulomb`,
    /// `max-normal`.
    pub fn cli_name(self) -> &'static str {
        match self {
            FosCriterion::VonMises => "von-mises",
            FosCriterion::Tresca => "tresca",
            FosCriterion::MohrCoulomb => "mohr-coulomb",
            FosCriterion::MaxNormal => "max-normal",
        }
    }

    /// The criterion with this command-line name (see [`FosCriterion::cli_name`]),
    /// ignoring case.
    pub fn from_cli_name(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|c| c.cli_name() == name)
    }

    /// One line on when to use the criterion, for hover text.
    pub fn hint(self) -> &'static str {
        match self {
            FosCriterion::VonMises => {
                "For ductile materials such as steel and aluminium: yield strength / von Mises stress."
            }
            FosCriterion::Tresca => {
                "For ductile materials, a little more cautious than von Mises: yield strength / (P1 − P3)."
            }
            FosCriterion::MohrCoulomb => {
                "For brittle materials such as cast iron: uses the tensile and the compressive strength."
            }
            FosCriterion::MaxNormal => {
                "For brittle materials: the largest tension against the tensile strength and the largest compression against the compressive strength."
            }
        }
    }

    /// The strengths this criterion needs, as (plain-English name, value).
    fn needs(self, s: &Strengths) -> Vec<(&'static str, Option<f64>)> {
        match self {
            FosCriterion::VonMises | FosCriterion::Tresca => {
                vec![("yield strength", s.yield_strength)]
            }
            FosCriterion::MohrCoulomb | FosCriterion::MaxNormal => vec![
                ("ultimate (tensile) strength", s.tensile_strength),
                ("compressive strength", s.compressive_strength),
            ],
        }
    }

    /// Checks the material has every strength this criterion needs (each above zero).
    pub fn check(self, s: &Strengths) -> Result<(), MissingStrength> {
        let missing: Vec<&'static str> = self
            .needs(s)
            .into_iter()
            .filter(|(_, v)| !v.is_some_and(|v| v.is_finite() && v > 0.0))
            .map(|(name, _)| name)
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(MissingStrength {
                criterion: self,
                missing,
            })
        }
    }

    fn missing_message(self, missing: &[&'static str]) -> String {
        let with_article = |name: &str| {
            let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            format!("{article} {name}")
        };
        let list = missing
            .iter()
            .map(|n| with_article(n))
            .collect::<Vec<_>>()
            .join(" and ");
        format!(
            "The factor of safety by \"{}\" needs {list} for the material. Add it in the Materials tab, or choose another criterion.",
            self.label()
        )
    }

    /// Factor of safety for a stress state given by its principal stresses
    /// (P1 ≥ P2 ≥ P3) and von Mises stress, MPa. Where the stress does not count
    /// towards failure (zero stress, or no tension and no compression for the brittle
    /// criteria) the value is `f64::INFINITY`. NaN stress gives NaN.
    pub fn factor_of_safety_from(
        self,
        principal: [f64; 3],
        von_mises: f64,
        s: &Strengths,
    ) -> Result<f64, MissingStrength> {
        self.check(s)?;
        let [p1, _, p3] = principal;
        let sy = s.yield_strength.unwrap_or(f64::NAN);
        let sut = s.tensile_strength.unwrap_or(f64::NAN);
        let suc = s.compressive_strength.unwrap_or(f64::NAN);
        // "Failure index" 1/n: the share of the strength used up.
        let used = match self {
            FosCriterion::VonMises => von_mises / sy,
            FosCriterion::Tresca => (p1 - p3) / sy,
            FosCriterion::MohrCoulomb => p1.max(0.0) / sut - p3.min(0.0) / suc,
            FosCriterion::MaxNormal => (p1.max(0.0) / sut).max(-p3.min(0.0) / suc),
        };
        // f64::max ignores NaN, so NaN stress is passed on explicitly.
        if principal.iter().any(|v| v.is_nan()) || von_mises.is_nan() || used.is_nan() {
            return Ok(f64::NAN);
        }
        Ok(if used > 0.0 {
            1.0 / used
        } else {
            f64::INFINITY
        })
    }

    /// Factor of safety for one stress tensor (σxx, σyy, σzz, τxy, τyz, τzx), MPa. See
    /// [`FosCriterion::factor_of_safety_from`].
    pub fn factor_of_safety(
        self,
        stress: &[f64; 6],
        s: &Strengths,
    ) -> Result<f64, MissingStrength> {
        self.factor_of_safety_from(principal_stresses(stress), von_mises(stress), s)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Principal stresses must match to this absolute error (MPa); the tensors below are
    /// of order 1–300 MPa.
    const TOL: f64 = 1e-12;

    fn assert_principal(s: [f64; 6], expected: [f64; 3]) {
        let p = principal_stresses(&s);
        for i in 0..3 {
            assert!(
                (p[i] - expected[i]).abs() <= TOL,
                "{s:?}: P{} = {} not {}",
                i + 1,
                p[i],
                expected[i]
            );
        }
    }

    /// Invariants I1, I2, I3 of a tensor (Shigley's 10th ed., §3-7 — to be checked).
    fn invariants(s: &[f64; 6]) -> [f64; 3] {
        let [xx, yy, zz, xy, yz, zx] = *s;
        [
            xx + yy + zz,
            xx * yy + yy * zz + zz * xx - xy * xy - yz * yz - zx * zx,
            xx * yy * zz + 2.0 * xy * yz * zx - xx * yz * yz - yy * zx * zx - zz * xy * xy,
        ]
    }

    fn invariants_of_principal(p: [f64; 3]) -> [f64; 3] {
        [
            p[0] + p[1] + p[2],
            p[0] * p[1] + p[1] * p[2] + p[2] * p[0],
            p[0] * p[1] * p[2],
        ]
    }

    /// R D Rᵀ for a rotation R (row-major) and diagonal D, as a 6-component tensor.
    fn rotated(r: [[f64; 3]; 3], d: [f64; 3]) -> [f64; 6] {
        let m = |i: usize, j: usize| (0..3).map(|k| r[i][k] * d[k] * r[j][k]).sum::<f64>();
        [m(0, 0), m(1, 1), m(2, 2), m(0, 1), m(1, 2), m(2, 0)]
    }

    /// Rotation about a unit axis by an angle (Rodrigues' formula).
    fn rotation(axis: [f64; 3], angle: f64) -> [[f64; 3]; 3] {
        let n = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        let [x, y, z] = [axis[0] / n, axis[1] / n, axis[2] / n];
        let (s, c) = angle.sin_cos();
        let t = 1.0 - c;
        [
            [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
            [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
            [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
        ]
    }

    #[test]
    fn uniaxial() {
        assert_principal([100.0, 0.0, 0.0, 0.0, 0.0, 0.0], [100.0, 0.0, 0.0]);
        assert_principal([0.0, -80.0, 0.0, 0.0, 0.0, 0.0], [0.0, 0.0, -80.0]);
        assert_principal([0.0, 0.0, 42.0, 0.0, 0.0, 0.0], [42.0, 0.0, 0.0]);
    }

    #[test]
    fn pure_shear_gives_plus_and_minus_tau() {
        let t = 37.5;
        assert_principal([0.0, 0.0, 0.0, t, 0.0, 0.0], [t, 0.0, -t]);
        assert_principal([0.0, 0.0, 0.0, 0.0, t, 0.0], [t, 0.0, -t]);
        assert_principal([0.0, 0.0, 0.0, 0.0, 0.0, -t], [t, 0.0, -t]);
        assert!((tresca(&[0.0, 0.0, 0.0, t, 0.0, 0.0]) - 2.0 * t).abs() <= TOL);
        assert!((max_shear(&[0.0, 0.0, 0.0, t, 0.0, 0.0]) - t).abs() <= TOL);
    }

    #[test]
    fn hydrostatic() {
        assert_principal([-55.0, -55.0, -55.0, 0.0, 0.0, 0.0], [-55.0, -55.0, -55.0]);
        assert_eq!(tresca(&[7.0, 7.0, 7.0, 0.0, 0.0, 0.0]), 0.0);
    }

    #[test]
    fn rotated_diagonal_tensors() {
        let cases = [
            ([1.0, 2.0, 3.0], 0.7, [250.0, -40.0, 120.0]),
            ([0.0, 0.0, 1.0], 0.3, [10.0, 10.0, -5.0]),
            ([-2.0, 1.0, 0.5], 2.1, [300.0, 299.999_999, 1.0]),
            ([1.0, 1.0, 1.0], 1.0, [-3.0, 0.0, 8.0]),
        ];
        for (axis, angle, d) in cases {
            let s = rotated(rotation(axis, angle), d);
            let mut sorted = d;
            sorted.sort_by(|a, b| b.total_cmp(a));
            assert_principal(s, sorted);
        }
    }

    #[test]
    fn plane_stress_mohr_circle() {
        // σx = 80, σy = −40, τxy = 25: centre 20, radius √(60² + 25²) = 65.
        assert_principal([80.0, -40.0, 0.0, 25.0, 0.0, 0.0], [85.0, 0.0, -45.0]);
    }

    #[test]
    fn invariants_are_preserved() {
        let tensors = [
            [12.0, -7.5, 30.0, 4.0, -9.0, 2.5],
            [100.0, 100.0, 100.0, 1e-9, 0.0, 0.0],
            [-3.0, 8.0, 1.0, 6.0, 6.0, 6.0],
            [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        ];
        for s in tensors {
            let p = principal_stresses(&s);
            assert!(p[0] >= p[1] && p[1] >= p[2], "{p:?} not sorted");
            let a = invariants(&s);
            let b = invariants_of_principal(p);
            let scale = s.iter().fold(1.0_f64, |m, v| m.max(v.abs()));
            for k in 0..3 {
                let tol = 1e-13 * scale.powi(k as i32 + 1);
                assert!(
                    (a[k] - b[k]).abs() <= tol,
                    "{s:?}: I{} {} vs {}",
                    k + 1,
                    a[k],
                    b[k]
                );
            }
        }
    }

    #[test]
    fn non_finite_input_gives_nan() {
        assert!(
            principal_stresses(&[f64::NAN, 0.0, 0.0, 0.0, 0.0, 0.0])
                .iter()
                .all(|v| v.is_nan())
        );
        assert!(
            principal_stresses(&[0.0, 0.0, 0.0, f64::INFINITY, 0.0, 0.0])
                .iter()
                .all(|v| v.is_nan())
        );
    }

    fn all_strengths() -> Strengths {
        Strengths {
            yield_strength: Some(250.0),
            tensile_strength: Some(200.0),
            compressive_strength: Some(800.0),
        }
    }

    fn fos(c: FosCriterion, s: [f64; 6]) -> f64 {
        c.factor_of_safety(&s, &all_strengths()).unwrap()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12 * b.abs().max(1.0)
    }

    #[test]
    fn von_mises_and_tresca_by_hand() {
        // Uniaxial 100 MPa: both 250 / 100.
        let uni = [100.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert!(close(fos(FosCriterion::VonMises, uni), 2.5));
        assert!(close(fos(FosCriterion::Tresca, uni), 2.5));
        // Pure shear 50 MPa: von Mises √3·50, Tresca 100.
        let shear = [0.0, 0.0, 0.0, 50.0, 0.0, 0.0];
        assert!(close(
            fos(FosCriterion::VonMises, shear),
            250.0 / (3f64.sqrt() * 50.0)
        ));
        assert!(close(fos(FosCriterion::Tresca, shear), 2.5));
        // σx = 80, σy = −40, τxy = 25 → P1 = 85, P3 = −45, Tresca 130.
        let mixed = [80.0, -40.0, 0.0, 25.0, 0.0, 0.0];
        assert!(close(fos(FosCriterion::Tresca, mixed), 250.0 / 130.0));
        // Zero stress: infinite.
        assert_eq!(fos(FosCriterion::Tresca, [0.0; 6]), f64::INFINITY);
    }

    #[test]
    fn mohr_coulomb_by_hand_in_every_quadrant() {
        let c = FosCriterion::MohrCoulomb;
        // Tension only (P1 = 100, P3 = 0): 200 / 100.
        assert!(close(fos(c, [100.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 2.0));
        // Triaxial tension 100, 50, 20: only P1 counts, 200 / 100.
        assert!(close(fos(c, [100.0, 50.0, 20.0, 0.0, 0.0, 0.0]), 2.0));
        // Compression only (P3 = −400): 800 / 400.
        assert!(close(fos(c, [0.0, -400.0, 0.0, 0.0, 0.0, 0.0]), 2.0));
        // All compressive −100, −200, −400: only P3 counts.
        assert!(close(fos(c, [-100.0, -200.0, -400.0, 0.0, 0.0, 0.0]), 2.0));
        // Mixed: P1 = 85, P3 = −45 → 1/n = 85/200 + 45/800 = 0.48125.
        assert!(close(
            fos(c, [80.0, -40.0, 0.0, 25.0, 0.0, 0.0]),
            1.0 / 0.48125
        ));
        // Pure shear 50: 1/n = 50/200 + 50/800 = 0.3125 → 3.2.
        assert!(close(fos(c, [0.0, 0.0, 0.0, 50.0, 0.0, 0.0]), 3.2));
        // Hydrostatic tension 60 (P1 = P3 = 60): 200 / 60.
        assert!(close(
            fos(c, [60.0, 60.0, 60.0, 0.0, 0.0, 0.0]),
            200.0 / 60.0
        ));
    }

    #[test]
    fn max_normal_by_hand() {
        let c = FosCriterion::MaxNormal;
        // Tension wins: P1 = 100 → 200/100 = 2 against P3 = −100 → 800/100 = 8.
        assert!(close(fos(c, [100.0, -100.0, 0.0, 0.0, 0.0, 0.0]), 2.0));
        // Compression wins: P1 = 10 → 20 against P3 = −500 → 1.6.
        assert!(close(fos(c, [10.0, -500.0, 0.0, 0.0, 0.0, 0.0]), 1.6));
        // Mixed with shear: P1 = 85 → 200/85; P3 = −45 → 800/45.
        assert!(close(
            fos(c, [80.0, -40.0, 0.0, 25.0, 0.0, 0.0]),
            200.0 / 85.0
        ));
        assert_eq!(fos(c, [0.0; 6]), f64::INFINITY);
    }

    #[test]
    fn missing_strengths_are_named_in_plain_english() {
        let none = Strengths::default();
        let err = FosCriterion::VonMises
            .factor_of_safety(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &none)
            .unwrap_err();
        assert_eq!(err.missing, vec!["yield strength"]);
        assert_eq!(
            err.to_string(),
            "The factor of safety by \"Max von Mises stress\" needs a yield strength for the material. Add it in the Materials tab, or choose another criterion."
        );
        let no_compressive = Strengths {
            compressive_strength: None,
            ..all_strengths()
        };
        let err = FosCriterion::MohrCoulomb
            .check(&no_compressive)
            .unwrap_err();
        assert_eq!(err.missing, vec!["compressive strength"]);
        assert!(err.to_string().contains("needs a compressive strength"));
        let err = FosCriterion::MaxNormal.check(&none).unwrap_err();
        assert!(
            err.to_string()
                .contains("needs an ultimate (tensile) strength and a compressive strength")
        );
        // Zero or negative counts as missing.
        let zero = Strengths {
            yield_strength: Some(0.0),
            ..all_strengths()
        };
        assert!(FosCriterion::Tresca.check(&zero).is_err());
        assert!(FosCriterion::MohrCoulomb.check(&zero).is_ok());
    }

    #[test]
    fn cli_names_round_trip() {
        for c in FosCriterion::ALL {
            assert_eq!(FosCriterion::from_cli_name(c.cli_name()), Some(c));
        }
        assert_eq!(
            FosCriterion::from_cli_name(" Tresca "),
            Some(FosCriterion::Tresca)
        );
        assert_eq!(FosCriterion::from_cli_name("rankine"), None);
        assert_eq!(FosCriterion::default(), FosCriterion::VonMises);
    }

    #[test]
    fn nan_stress_gives_nan() {
        let v = FosCriterion::MaxNormal
            .factor_of_safety_from([f64::NAN; 3], f64::NAN, &all_strengths())
            .unwrap();
        assert!(v.is_nan());
    }
}
