//! Reference values for the shell tests that do not come from finite elements.
//!
//! [`Strip`] solves a shell of revolution, or a cylinder, one harmonic at a time: along one
//! coordinate the movements are cos(kφ) or sin(kφ), along the other (s) they are Legendre
//! polynomials over the whole length, and the energy is a minimum (Ritz's method). The model
//! is the same as that of the elements: straight lines through the thickness, no stress
//! across it, κ = 5/6, 1 + z/R kept. Nothing else is shared with them: other unknowns, other
//! strains, no mesh, nothing against locking (the polynomials are of high enough degree).
//!
//! # Strains
//! Coordinates s along a meridian (radius of curvature R₁) and φ round the axis, with the
//! distance r(s) from the axis and n_r the part of the outward normal away from the axis; z is
//! the height above the middle surface. Movements U₁ = u + z β₁ along s, U₂ = v + z β₂ along φ
//! and w outwards. The strains in these orthogonal coordinates, whose lengths are
//! a = 1 + z/R₁ and ρ = r + z n_r, are (derived with the turning of the unit vectors:
//! ∂t₁/∂s = −n/R₁, ∂t₂/∂φ = −r' t₁ − n_r n, ∂n/∂φ = n_r t₂, ∂t₁/∂φ = r' t₂)
//!
//! ```text
//!   ε₁ = (U₁' + w/R₁)/a        ε₂ = (∂U₂/∂φ + r' U₁ + n_r w)/ρ
//!   γ₁₂ = U₂'/a + (∂U₁/∂φ − r' U₂)/ρ
//!   γ₁₃ = β₁ + (w' − U₁/R₁)/a  γ₂₃ = β₂ + (∂w/∂φ − n_r U₂)/ρ
//! ```
//!
//! A cylinder is also this with s round it (R₁ = R), φ the length along it, r = 1, r' = 0 and
//! n_r = 0.

use crate::connectors::small_solve;
use std::f64::consts::{FRAC_PI_2, PI};

/// The line of a shell that all its cross-sections have in common.
#[derive(Clone, Copy)]
enum Line {
    /// Along the meridian of a ball of this radius; s from the pole.
    Ball(f64),
    /// Round a cylinder of this radius.
    Cylinder(f64),
}

impl Line {
    /// r, r', 1/R₁, n_r.
    fn at(self, s: f64) -> [f64; 4] {
        match self {
            Self::Ball(r) => {
                let (sin, cos) = (s / r).sin_cos();
                [r * sin, cos, 1.0 / r, sin]
            }
            Self::Cylinder(r) => [1.0, 0.0, 1.0 / r, 0.0],
        }
    }
}

/// Points and weights of Gauss's rule with `n` points on −1..1 (Newton's method on the
/// Legendre polynomial; weights 2/((1 − x²) P'²)).
pub(crate) fn gauss(n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| {
            let mut x = (PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            let mut slope = 1.0;
            for _ in 0..50 {
                let (p, d) = legendre(n + 1, x)[n];
                slope = d;
                x -= p / d;
                if (p / d).abs() < 1e-15 {
                    break;
                }
            }
            (x, 2.0 / ((1.0 - x * x) * slope * slope))
        })
        .collect()
}

/// The first `n` Legendre polynomials and their derivatives, by the three-term recurrence.
fn legendre(n: usize, x: f64) -> Vec<(f64, f64)> {
    let mut out = vec![(1.0, 0.0), (x, 1.0)];
    for i in 1..n.saturating_sub(1) {
        let k = i as f64;
        let ((p0, d0), (p1, _)) = (out[i - 1], out[i]);
        out.push((
            ((2.0 * k + 1.0) * x * p1 - k * p0) / (k + 1.0),
            d0 + (2.0 * k + 1.0) * p1,
        ));
    }
    out
}

/// The sheet: E, ν, t.
#[derive(Clone, Copy)]
pub(crate) struct Sheet {
    pub e: f64,
    pub nu: f64,
    pub t: f64,
}

struct Strip {
    line: Line,
    from: f64,
    to: f64,
    /// Number of polynomials per field.
    n: usize,
    /// Per field (u, v, w, β₁, β₂): zero at the start and at the end of the line?
    zero: [(bool, bool); 5],
}

impl Strip {
    /// Values and derivatives of the functions of one field.
    fn functions(&self, field: usize, s: f64) -> Vec<(f64, f64)> {
        let half = (self.to - self.from) / 2.0;
        let x = (s - self.from) / half - 1.0;
        let (mut m, mut dm) = (1.0, 0.0);
        if self.zero[field].0 {
            (m, dm) = (m * (1.0 + x), dm * (1.0 + x) + m);
        }
        if self.zero[field].1 {
            (m, dm) = (m * (1.0 - x), dm * (1.0 - x) - m);
        }
        let scaled = |(p, d): (f64, f64)| (p * m, (d * m + p * dm) / half);
        legendre(self.n, x).into_iter().map(scaled).collect()
    }

    /// The movement `out` (u, v, w parts) at the place `at` in harmonic k, for the load that is
    /// `load(s)` (u, v, w parts) per length of the line and for `point` × `out` at `at`. The
    /// energy counts `energy` times (the integral of cos² over φ).
    fn movement(
        &self,
        sheet: Sheet,
        k: f64,
        energy: f64,
        load: impl Fn(f64) -> [f64; 3],
        (at, out, point): (f64, [f64; 3], f64),
    ) -> f64 {
        let n = self.n;
        let nd = 5 * n;
        let half = (self.to - self.from) / 2.0;
        let c = sheet.e / (1.0 - sheet.nu * sheet.nu);
        let g = sheet.e / (2.0 * (1.0 + sheet.nu));
        let mut a = vec![0.0; nd * nd];
        let mut f = vec![0.0; nd];
        for (x, w) in gauss(n + 6) {
            let s = self.from + (x + 1.0) * half;
            let [r, dr, c1, nr] = self.line.at(s);
            let fields: Vec<_> = (0..5).map(|i| self.functions(i, s)).collect();
            let load = load(s);
            for i in 0..3 {
                for j in 0..n {
                    f[i * n + j] += w * half * load[i] * fields[i][j].0;
                }
            }
            for (zeta, wz) in gauss(4) {
                let z = zeta * sheet.t / 2.0;
                let (a1, rho) = (1.0 + z * c1, r + z * nr);
                let mut b = vec![[0.0; 5]; nd];
                for j in 0..n {
                    for (field, lever) in [(0, 1.0), (3, z)] {
                        let (p, d) = fields[field][j];
                        b[field * n + j] = [
                            lever * d / a1,
                            lever * dr * p / rho,
                            -lever * k * p / rho,
                            -lever * p * c1 / a1,
                            0.0,
                        ];
                    }
                    for (field, lever) in [(1, 1.0), (4, z)] {
                        let (p, d) = fields[field][j];
                        b[field * n + j] = [
                            0.0,
                            lever * k * p / rho,
                            lever * (d / a1 - dr * p / rho),
                            0.0,
                            -lever * nr * p / rho,
                        ];
                    }
                    b[3 * n + j][3] += fields[3][j].0;
                    b[4 * n + j][4] += fields[4][j].0;
                    let (p, d) = fields[2][j];
                    b[2 * n + j] = [p * c1 / a1, nr * p / rho, 0.0, d / a1, -k * p / rho];
                }
                let w = energy * w * half * wz * sheet.t / 2.0 * a1 * rho;
                for i in 0..nd {
                    let e = b[i];
                    let shear = w * g * 5.0 / 6.0;
                    let s = [
                        w * c * (e[0] + sheet.nu * e[1]),
                        w * c * (e[1] + sheet.nu * e[0]),
                        w * g * e[2],
                        shear * e[3],
                        shear * e[4],
                    ];
                    for j in 0..=i {
                        a[i * nd + j] += (0..5).map(|q| s[q] * b[j][q]).sum::<f64>();
                    }
                }
            }
        }
        for i in 0..nd {
            for j in 0..i {
                a[j * nd + i] = a[i * nd + j];
            }
        }
        let mut look = vec![0.0; nd];
        for i in 0..3 {
            for (j, (p, _)) in self.functions(i, at).into_iter().enumerate() {
                look[i * n + j] = out[i] * p;
                f[i * n + j] += point * look[i * n + j];
            }
        }
        small_solve(&mut a, nd, &mut f, 1).expect("the strip is held");
        look.iter().zip(&f).map(|(a, b)| a * b).sum()
    }
}

/// Movement along the load of a half ball (radius `r`, open at the pole by `hole` degrees or
/// closed) with four forces `p` on its rim, 90° apart, outwards and inwards in turn.
///
/// The four forces are the line load (4p/π) Σ cos kφ over k = 2, 6, 10, …
pub(crate) fn pinched_half_ball(sheet: Sheet, r: f64, hole: f64, p: f64) -> f64 {
    let closed = hole == 0.0;
    let strip = Strip {
        line: Line::Ball(r),
        from: hole.to_radians() * r,
        to: FRAC_PI_2 * r,
        n: 22,
        zero: [(closed, false); 5],
    };
    let rim = (strip.to, [0.0, 0.0, 1.0], 4.0 * p);
    let one = |k: usize| strip.movement(sheet, k as f64, PI, |_| [0.0; 3], rim);
    (2..=62).step_by(4).map(one).sum()
}

/// Movement under the load of a cylinder (radius `r`, length `l`) with ends held in their
/// planes but not along the axis, and two opposite forces `p` inwards at half its length.
///
/// The force is the line load (2p/l) Σ cos(mπx/l) over m = 1, 3, 5, … from the middle. A
/// quarter of the ring takes half of it.
pub(crate) fn pinched_cylinder(sheet: Sheet, r: f64, l: f64, p: f64) -> f64 {
    let strip = Strip {
        line: Line::Cylinder(r),
        from: 0.0,
        to: FRAC_PI_2 * r,
        n: 24,
        zero: [
            (true, true),
            (false, false),
            (false, false),
            (true, true),
            (false, false),
        ],
    };
    let middle = (0.0, [0.0, 0.0, 1.0], p / 2.0);
    let one = |m: usize| {
        let k = m as f64 * PI / l;
        strip.movement(sheet, k, l / 2.0, |_| [0.0; 3], middle)
    };
    (1..=81).step_by(2).map(one).sum()
}

/// Downward movement at the middle of the free edge of a cylindrical roof under its weight
/// `q` per area: radius `r`, length `l`, half opening angle `half` (degrees), ends held in
/// their planes.
///
/// The weight is q Σ ±4/(mπ) cos(mπx/l) from the middle.
pub(crate) fn roof(sheet: Sheet, r: f64, l: f64, half: f64, q: f64) -> f64 {
    let strip = Strip {
        line: Line::Cylinder(r),
        from: 0.0,
        to: half.to_radians() * r,
        n: 18,
        zero: [
            (true, false),
            (false, false),
            (false, false),
            (true, false),
            (false, false),
        ],
    };
    let down = |s: f64| [(s / r).sin(), 0.0, -(s / r).cos()];
    let one = |i: usize| {
        let m = (2 * i + 1) as f64;
        let sign = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
        let part = sign * 4.0 * q / (m * PI) * l / 2.0;
        let load = |s: f64| down(s).map(|c| part * c);
        let edge = (strip.to, down(strip.to), 0.0);
        strip.movement(sheet, m * PI / l, l / 2.0, load, edge)
    };
    (0..8).map(one).sum()
}
