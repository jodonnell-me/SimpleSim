//! The part of the error of a sheet that lies in the thin layer at its edges (0.9.6, issue #369): added to
//! the estimate of [`super::estimate`].
//!
//! # The layer
//! At an edge that can turn freely about the direction square to it, the twisting moment M of the sheet
//! must be zero. (With n the direction out of the sheet in its plane and s that along the edge: M = ∫ σ_ns z dz.)
//! Away from the edge it is not, so it falls to zero in a layer. There only the turn ψ of the normal
//! along s changes, and the equations of the shell model (Reissner–Mindlin) give
//!
//! ```text
//!   G t³/12 ψ'' = κ G t ψ     →     ψ ∝ e^(−λx) ,   λ = √(12 κ)/t = 3.16/t
//! ```
//!
//! So it is only about t/3 wide (E. Reissner 1945; D. N. Arnold, R. S. Falk, "Edge effects in the
//! Reissner–Mindlin plate theory", 1989 — both from memory, to be checked; the formulas here are derived in this
//! text). Elements that are larger than the sheet is thick cannot follow it. Their stresses are smooth,
//! and patch recovery then sees no error: for a square plate of 100 × 100 × 1 mm that is held up at its
//! edges it said 4.6 % when 6.7 % was true.
//!
//! But the elements show what is wrong: a moment M at the edge, where there should be none. The layer
//! that takes it away has per length of the edge the energy
//!
//! ```text
//!   ‖e‖² = M²/k ,   k = λ G t³/12
//! ```
//!
//! (‖·‖² is twice the strain energy, as in the estimate.) A mesh that follows the layer has M ≈ 0, and nothing is added.
//!
//! # Where sheets meet
//! At a fold each sheet can turn freely in this way, as the turn is one about the normal of the other,
//! which a sheet does not resist. In general the moments of all sheets at an edge must add up to
//! zero as vectors. With the turn θ of the edge that is missing, square to it,
//!
//! ```text
//!   (Σ kᵢ nᵢ nᵢᵀ) θ = Σ Mᵢ nᵢ ,   ‖e‖²ᵢ = kᵢ (nᵢ·θ)²
//! ```
//!
//! For one sheet that is the formula above. Between elements of one smooth sheet nothing is looked at.
//! Nor where a fixture, a rigid load or a joint holds the turn.
//!
//! # Elements of about the size of the layer
//! They follow a part of it. With an element of the height h at the edge and x = λ h the energy is taken
//! x/(x + c) times. An element whose turn is a polynomial over h, with the energy it can take, gives c of
//! about 5 with six nodes and 3.3 with three. Patch recovery then sees a part of the same error: with six
//! nodes a quarter of what it sees counts besides the layer, with three nodes all of it. That is measured;
//! docs/BENCHMARKS.md, section 18, has the results.

use super::Thin;
use super::report::Sheets;
use crate::checks::jacobi_eigen;
use crate::coupling::cross;
use crate::element2d::TRI_EDGES;
use crate::shell::estimate::{Compliance, HEIGHTS, Inside, from_samples, node_place};
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::run::Point;
use std::collections::{BTreeMap, BTreeSet};

/// λ t = √(12 κ), with κ = 5/6.
const FALL: f64 = 3.162_277_660_168_379_5;
/// c of the text above, with three and with six nodes.
const FOLLOWS: [f64; 2] = [3.3, 5.0];
/// How much of the error that patch recovery sees counts besides the layer, likewise.
const BOTH: [f64; 2] = [1.0, 0.25];
/// Below this share of the largest eigenvalue two sheets lie so nearly in one plane that they are one.
const FLAT: f64 = 0.03;
/// Two Gauss points on a length of 1.
const GAUSS: [f64; 2] = [0.211_324_865_405_187_1, 0.788_675_134_594_812_9];

/// A piece of an edge at which sheets end or meet.
pub(crate) struct Rim {
    /// The elements there, with the number of the edge in each and whether it runs the other way there.
    sheets: Vec<(usize, usize, bool)>,
    ends: [Point; 2],
    /// The node between them.
    middle: Option<Point>,
}

impl Rim {
    /// The direction of the edge at the share `g` of its length. An edge can be bent; along its chord
    /// a plain bending moment would look like a twist.
    fn along(&self, g: f64) -> Option<Point> {
        let [a, b] = self.ends;
        let Some(m) = self.middle else {
            return unit(sub(b, a));
        };
        // The slope of the quadratic through the three.
        let to = [4.0 * g - 3.0, 4.0 * g - 1.0, 4.0 - 8.0 * g];
        unit(std::array::from_fn(|k| {
            to[0] * a[k] + to[1] * b[k] + to[2] * m[k]
        }))
    }
}

/// What is needed of an element.
pub(super) struct AtRim<'a> {
    pub samples: &'a [Inside; 3],
    pub compliance: &'a Compliance,
    pub thickness: f64,
    pub area: f64,
}

impl Thin<'_> {
    /// The edges to look at. `held`: elements at joints; `stiff`: nodes of the equations that rigid loads
    /// and links hold.
    pub fn rims(
        &self,
        sheets: &Sheets,
        held: &BTreeSet<usize>,
        stiff: &BTreeSet<usize>,
    ) -> Vec<Rim> {
        let mut at: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
        for (e, t) in self.mesh.shells.tris.iter().enumerate() {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let ends = [t[a].min(t[b]), t[a].max(t[b])];
                at.entry(ends).or_default().push((e, k));
            }
        }
        let inside = |there: &[(usize, usize)]| matches!(there, [(e, _), (f, _)] if sheets.region[*e] == sheets.region[*f]);
        let turns = |n: &usize| !self.turns_held[*n] && !stiff.contains(&self.turn(*n));
        (at.into_iter())
            .filter(|(ends, there)| {
                !inside(there)
                    && ends.iter().any(turns)
                    && !there.iter().any(|(e, _)| held.contains(e))
            })
            .map(|(ends, sheets)| Rim {
                middle: (sheets.first())
                    .and_then(|(e, k)| Some(self.mesh.shells.tri_mid.get(*e)?[*k]))
                    .map(|n| self.points[n]),
                sheets: (sheets.into_iter())
                    .map(|(e, k)| {
                        let first = self.mesh.shells.tris[e][TRI_EDGES[k][0]];
                        (e, k, first != ends[0])
                    })
                    .collect(),
                ends: ends.map(|n| self.points[n]),
            })
            .collect()
    }
}

/// Adds the energies of the layers at `rims` to the errors of the elements, which have six nodes or three.
/// Gives the elements in which the layer is the larger part, with x of the text above.
pub(super) fn add<'a>(
    rims: &[Rim],
    six: bool,
    of: impl Fn(usize) -> AtRim<'a>,
    error: &mut [f64],
) -> BTreeMap<usize, f64> {
    let six = usize::from(six);
    let mut layers: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
    for rim in rims {
        let length = norm(sub(rim.ends[1], rim.ends[0]));
        for g in GAUSS {
            let Some(along) = rim.along(g) else { continue };
            // For each sheet its way n, its stiffness k and what counts of its energy.
            let mut sheets = Vec::with_capacity(rim.sheets.len());
            let (mut sum, mut left) = ([[0.0; 3]; 3], [0.0; 3]);
            for (e, edge, back) in &rim.sheets {
                let g = if *back { 1.0 - g } else { g };
                let own = of(*e);
                let t = own.thickness;
                let Some((n, moment)) = twist(&own, *edge, g, along, rim.ends[0]) else {
                    continue;
                };
                // 1/G is the energy of a unit of shear stress.
                let k = FALL * t * t / (12.0 * own.compliance.energy(&[0.0, 0.0, 1.0, 0.0, 0.0]));
                left = add_scaled(left, moment, n);
                for i in 0..3 {
                    (0..3).for_each(|j| sum[i][j] += k * n[i] * n[j]);
                }
                let x = FALL * 2.0 * own.area / length / t;
                sheets.push((*e, n, k, x));
            }
            let (values, vectors) = jacobi_eigen(sum);
            let largest = values.iter().copied().fold(0.0, f64::max);
            let mut turn = [0.0; 3];
            for i in (0..3).filter(|i| values[*i] > FLAT * largest) {
                let v: Point = std::array::from_fn(|c| vectors[c][i]);
                turn = add_scaled(turn, dot(v, left) / values[i], v);
            }
            for (e, n, k, x) in sheets {
                let energy = 0.5 * length * k * dot(n, turn).powi(2);
                let to = layers.entry(e).or_default();
                to.0 += x / (x + FOLLOWS[six]) * energy;
                to.1 = to.1.max(x);
            }
        }
    }
    let mut most = BTreeMap::new();
    for (e, (layer, x)) in layers {
        if layer > error[e] {
            most.insert(e, x);
        }
        error[e] += (layer - (1.0 - BOTH[six]) * error[e]).max(0.0);
    }
    most
}

/// The direction in the sheet square to an edge, and the twisting moment per length with which the element
/// acts on the edge there, at the share `g` of its length. The same edge gives the moments of all
/// elements the same sign, whichever side is their top.
fn twist(own: &AtRim, edge: usize, g: f64, along: Point, end: Point) -> Option<(Point, f64)> {
    let [a, b] = TRI_EDGES[edge].map(node_place);
    let share = from_samples([a[0] + g * (b[0] - a[0]), a[1] + g * (b[1] - a[1])]);
    let far = HEIGHTS[2].0;
    let (mut n, mut stress) = ([0.0; 3], 0.0);
    let middle = (own.samples.iter()).fold([0.0; 3], |m, x| add_scaled(m, 1.0 / 3.0, x.at));
    for (w, x) in share.iter().zip(own.samples) {
        // Along the edge in the sheet, and square to it.
        let square = unit(cross(x.axes[2], along))?;
        let flat = cross(square, x.axes[2]);
        let [p, q] = [square, flat].map(|d| [dot(d, x.axes[0]), dot(d, x.axes[1])]);
        // The bending stress at the top of the sheet.
        let bend = |i: usize| 0.5 * (x.layers[2][i] - x.layers[0][i]) / far;
        let shear =
            bend(0) * p[0] * q[0] + bend(1) * p[1] * q[1] + bend(2) * (p[0] * q[1] + p[1] * q[0]);
        stress += w * shear;
        n = add_scaled(n, *w, square);
    }
    let n = unit(n)?;
    let outward = if dot(sub(end, middle), n) < 0.0 {
        -1.0
    } else {
        1.0
    };
    Some((n, outward * stress * own.thickness.powi(2) / 6.0))
}
