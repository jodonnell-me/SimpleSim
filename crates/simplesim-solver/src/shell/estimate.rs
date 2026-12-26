//! What the error estimate needs from a shell element: its own stresses at points inside it, at
//! three heights, and the energy of a stress. See `crate::thin::estimate` for what is made of
//! it.

use super::{Elasticity, FAR, SHEAR_FACTOR, Shell, ShellError, shape};
use crate::element2d::tri_rule_degree4;
use crate::orthotropic::invert;
use crate::surface::{dot, unit};
use simplesim_core::run::Point;

/// The heights ζ of the three points through the thickness, with their weights (Gauss, exact to
/// degree 5): the bottom, the middle and the top of the sheet.
pub(crate) const HEIGHTS: [(f64, f64); 3] = [(-FAR, 5.0 / 9.0), (0.0, 8.0 / 9.0), (FAR, 5.0 / 9.0)];

/// σ₁₁, σ₂₂, σ₁₂, τ₂₃, τ₁₃ at one height. The transverse shear stresses are those of the model,
/// κ G γ, which are the same all through the thickness: Q/t.
pub(crate) type Layer = [f64; 5];

/// The stress of an element on one line through the thickness.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Inside {
    /// The point in the middle of the sheet.
    pub at: Point,
    /// Axes 1 and 2 in the sheet and the normal 3.
    pub axes: [Point; 3],
    /// The stresses in these axes at the three [`HEIGHTS`].
    pub layers: [Layer; 3],
    /// Volume (mm³) that each of them stands for, per weight of the point in the element.
    pub volumes: [f64; 3],
}

/// The places (r, s) at which the stresses are taken for the recovery: the interior Gauss points
/// of the six-node element, as for flat elements in 2D.
pub(crate) const SAMPLES: [[f64; 2]; 3] = [
    [1.0 / 6.0, 1.0 / 6.0],
    [2.0 / 3.0, 1.0 / 6.0],
    [1.0 / 6.0, 2.0 / 3.0],
];

/// The share of the values at [`SAMPLES`] in the straight line through them at (r, s).
pub(crate) fn from_samples([r, s]: [f64; 2]) -> [f64; 3] {
    // The values are L₀, L₁, L₂ of the small triangle of the three points.
    let (b, c) = (2.0 * r - 1.0 / 3.0, 2.0 * s - 1.0 / 3.0);
    [1.0 - b - c, b, c]
}

/// The energy per volume of a stress, σᵀ D⁻¹ σ, for the stresses of [`Layer`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Compliance {
    in_plane: [[f64; 3]; 3],
    across: [[f64; 2]; 2],
}

impl Compliance {
    pub fn of(e: &Elasticity) -> Option<Self> {
        Some(Self {
            in_plane: invert(&e.in_plane)?,
            // τ = κ G γ, and the energy is τ γ.
            across: invert(&e.across.map(|row| row.map(|g| SHEAR_FACTOR * g)))?,
        })
    }

    /// Twice the strain energy per volume (MPa).
    pub fn energy(&self, s: &Layer) -> f64 {
        let mut out = 0.0;
        for i in 0..3 {
            out += s[i] * (0..3).map(|j| self.in_plane[i][j] * s[j]).sum::<f64>();
        }
        for i in 0..2 {
            out += s[3 + i] * (0..2).map(|j| self.across[i][j] * s[3 + j]).sum::<f64>();
        }
        out
    }
}

impl Shell {
    /// The stresses of the element at the points `at` (r, s), from the movements of its nodes.
    pub fn inside(&self, movements: &[f64], at: &[[f64; 2]]) -> Result<Vec<Inside>, ShellError> {
        let mut u = self.to_middle(movements);
        let nodal = self.unknowns();
        for b in 0..2 {
            u[nodal + b] = (0..nodal).map(|j| self.follow[b][j] * u[j]).sum();
        }
        let mut out = Vec::with_capacity(at.len());
        for p in at {
            let here = shape(self.n, *p);
            let base = self.base(&here, 0.0);
            let normal = self.normal(*p).ok_or(ShellError::Shape)?;
            let first = unit(base[0]).ok_or(ShellError::Shape)?;
            out.push(Inside {
                at: self.position(&here, 0.0),
                axes: [first, crate::coupling::cross(normal, first), normal],
                layers: [[0.0; 5]; 3],
                volumes: [0.0; 3],
            });
        }
        let (c, g) = (self.elasticity.in_plane, self.elasticity.across);
        for (h, (zeta, wz)) in HEIGHTS.into_iter().enumerate() {
            let tied = self.tie(zeta)?;
            for (p, to) in at.iter().zip(&mut out) {
                let (b, base) = self.strains(*p, zeta, &tied)?;
                let (b, axes, volume) = self.cartesian(&b, &base)?;
                let e = b.map(|row| (0..nodal + 2).map(|j| row[j] * u[j]).sum::<f64>());
                let s: [f64; 3] = std::array::from_fn(|a| (0..3).map(|q| c[a][q] * e[q]).sum());
                let t: [f64; 2] = std::array::from_fn(|a| {
                    SHEAR_FACTOR * (0..2).map(|q| g[a][q] * e[3 + q]).sum::<f64>()
                });
                // On a curved sheet axis 1 of another height is turned a little in the sheet.
                let (cos, sin) = (dot(axes[0], to.axes[0]), dot(axes[0], to.axes[1]));
                to.layers[h] = turned(&[s[0], s[1], s[2], t[0], t[1]], cos, sin);
                to.volumes[h] = wz * volume;
            }
        }
        Ok(out)
    }

    /// The points and weights over the area for the energies: exact to degree 4.
    pub fn estimate_rule() -> impl Iterator<Item = ([f64; 2], f64)> {
        (tri_rule_degree4().iter()).map(|(l, w)| ([l[1], l[2]], *w))
    }

    /// The compliance of the element's material.
    pub fn compliance(&self) -> Option<Compliance> {
        Compliance::of(&self.elasticity)
    }
}

/// Stresses in axes 1, 2 as seen from axes 1', 2', where 1 = cos 1' + sin 2'.
pub(crate) fn turned(s: &Layer, cos: f64, sin: f64) -> Layer {
    let [a, b, ab, t23, t13] = *s;
    let (cc, ss, cs) = (cos * cos, sin * sin, cos * sin);
    [
        a * cc + b * ss - 2.0 * ab * cs,
        a * ss + b * cc + 2.0 * ab * cs,
        (a - b) * cs + ab * (cc - ss),
        t13 * sin + t23 * cos,
        t13 * cos - t23 * sin,
    ]
}

/// The places (r, s) of the nodes.
pub(crate) fn node_place(i: usize) -> [f64; 2] {
    super::NODES[i % 6]
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_line_through_the_samples_and_turned_stresses() {
        for at in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.3, 0.45]] {
            let line = |p: [f64; 2]| 2.0 + 3.0 * p[0] - 5.0 * p[1];
            let share = from_samples(at);
            let got: f64 = (0..3).map(|i| share[i] * line(SAMPLES[i])).sum();
            assert!((got - line(at)).abs() < 1e-14);
        }
        // Pure pull along 1, seen from axes turned by −30° (1 lies 30° past 1').
        let (sin, cos) = 30.0_f64.to_radians().sin_cos();
        let s = turned(&[8.0, 0.0, 0.0, 0.0, 2.0], cos, sin);
        let root = 3.0_f64.sqrt();
        for (a, b) in s.iter().zip([6.0, 2.0, 2.0 * root, 1.0, root]) {
            assert!((a - b).abs() < 1e-14, "{s:?}");
        }
        // There and back.
        let any = [1.0, -2.0, 0.7, 3.0, -4.0];
        let back = turned(&turned(&any, cos, sin), cos, -sin);
        assert!(any.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-14));
    }

    /// The energy of the stresses is that of the forces at the nodes: both are uᵀ K u, less the
    /// weak spring about the normal, which a movement without such turns does not stretch.
    #[test]
    fn the_energy_of_the_stresses_is_that_of_the_forces() {
        let e = Elasticity::isotropic(210_000.0, 0.3).unwrap();
        // A piece of a tube, R = 50.
        let on = |a: f64, z: f64| [50.0 * a.cos(), 50.0 * a.sin(), z];
        let way = |a: f64| [a.cos(), a.sin(), 0.0];
        let corner = [(0.0, 0.0), (0.2, 1.0), (0.05, 9.0)];
        let mut at = corner.to_vec();
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (p, q): ((f64, f64), (f64, f64)) = (corner[a], corner[b]);
            at.push((0.5 * (p.0 + q.0), 0.5 * (p.1 + q.1)));
        }
        for n in [3, 6] {
            let x: Vec<Point> = at[..n].iter().map(|p| on(p.0, p.1)).collect();
            let v: Vec<Point> = at[..n].iter().map(|p| way(p.0)).collect();
            let shell = Shell::held_by(&x, &x, &v, 2.0, &e).unwrap();
            let u: Vec<f64> = (0..n)
                .flat_map(|i| {
                    let k = i as f64;
                    let own = [0.001 * k, 0.002 * (k * 1.7).sin(), 0.0015 * (k * 0.9).cos()];
                    let turn = [1e-4 * k, -2e-4 * (k * 2.1).cos(), 1e-4 * (k * k).sin()];
                    [own, turn].concat()
                })
                .collect();
            let f = shell.end_forces(&u);
            let work: f64 = u.iter().zip(&f).map(|(a, b)| a * b).sum();
            let c = shell.compliance().unwrap();
            let (at, w): (Vec<_>, Vec<_>) = Shell::estimate_rule().unzip();
            let energy: f64 = (shell.inside(&u, &at).unwrap().iter().zip(w))
                .map(|(p, w)| {
                    (p.layers.iter().zip(p.volumes))
                        .map(|(s, v)| w * v * c.energy(s))
                        .sum::<f64>()
                })
                .sum();
            assert!((energy / work - 1.0).abs() < 1e-4, "{n}: {energy} {work}");
            assert!(energy <= work, "{n}: {energy} {work}");
        }
    }
}
