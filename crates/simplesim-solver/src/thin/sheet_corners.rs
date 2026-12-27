//! How much too soft the corners of folded and joined sheets are (0.9.6, issue #367). Only a note comes from it; no
//! result depends on it.
//!
//! # What is wrong in the calculation
//! Each sheet is calculated up to the place where its middle meets that of the other sheet. The real material
//! there is a block as thick as both, which hardly bends. So every sheet bends over up to half the
//! thickness of the other one too much. With M the moment per length that a sheet of thickness t hands over at the
//! fold and D = E t³/(12 (1 − ν²)), the work that is too much is per length of the fold
//!
//! ```text
//!   ½/D ( ∫ M(s)² ds − give M(reach)² )        s: from the end of the sheet, 0 to reach
//! ```
//!
//! `reach` is the way from the end of the sheet in the calculation to where the real one comes out of the
//! other, half its thickness if it meets it squarely and goes up to its middle. But the block is not rigid: `give`
//! is how much of the sheet would turn as far as the block does. It goes with the thicknesses, by numbers that
//! were found from solids ([`GIVES`], docs/BENCHMARKS.md, section 19). For sheets in a joint see
//! [`Thin::at_joint`].
//!
//! The moment changes along the way by the shear force Q across the sheet, M(s) = M(0) − s Q, and what turns the block is
//! the moment at its side. In a lid of 10 under pressure on a wall of 20 it is only 0.6 of that at the middle of the
//! wall. With an even moment, as before, the figure was 39 % there and the solid has 28 %.
//!
//! # Round walls
//! That takes the moments as they were calculated, which is right only if the block is small against the way over which the
//! bending changes. In a wall that is round along the fold the bending is over within a few times 1/β, with
//!
//! ```text
//!   β⁴ = 3 (1 − ν²) κ²/t²        κ: how much the sheet turns along the fold per length (1/R for a tube)
//! ```
//!
//! which for a tube of R = 100 and 4 mm is 16 mm, not much against the 6 mm to the side of a lid of 12. If the block holds the
//! wall there, the wall gets much stiffer against a turn and takes over more of the moment, and the formula above gives too
//! little (it is a lower limit: the stress that is left is in balance but not the real one, theorem of least complementary
//! work). A square pot has nothing of this kind, its walls bend over their whole width.
//!
//! The answer is known in closed form. A long tube with the movement w and the turn θ at its edge has the work per length
//! (S. P. Timoshenko, S. Woinowsky-Krieger, *Theory of Plates and Shells*, 2nd ed., §114–115 — to be checked; it follows from
//! w = e^(−βs) (w₀ cos βs + (w₀ + θ/β) sin βs))
//!
//! ```text
//!   W(w, θ) = D (2 β³ w² + 2 β² w θ + β θ²) ,   M = ∂W/∂θ = 2 β D (θ + β w) ,   Q = ∂W/∂w = 2 β² D (2 β w + θ)
//! ```
//!
//! M and Q of the calculation give w and θ. Held at the side of the block, a from the fold (`reach` less `give`), the
//! wall has the movement w + a θ there and the same turn. At the same w and θ the work is then more by ΔW = W(w + a θ, θ) − W(w, θ), and the
//! moment by ΔM = ∂ΔW/∂θ. That turns the fold back, against the stiffness K of the wall, 2 β D (1 + 2 β a + 2 β² a²), and
//! that of the other sheet, K'. What is too much is
//!
//! ```text
//!   ΔW − ½ ΔM²/(K + K')
//! ```
//!
//! For K' that of a round plate with an even moment at its edge is taken, D (1 + ν)/R, with R twice its area over the length of
//! its edge. It matters little. If the other sheet holds the fold in the direction of the radius (w = 0), as a lid does, all this is
//! the formula above for a small β a. Without that (Q = 0) the first term is less, 2 β a² M²/D, as the wall turns less if it can also
//! move. A round wall in a joint has the same.
//!
//! The sum over all folds against the work of all sheets is how much of the movement at the load is too much,
//! for one load. As it goes by the moment that is really there, sheets that only carry in their plane, as ribs along
//! their length, count nothing however narrow they are, and wide ones little.

use super::joints::{THICKER, in_block};
use super::limits::in_fives;
use super::linked::Linked;
use super::report::{Sheets, end_forces};
use super::sunk::SheetSoftness;
use super::{Groups, SheetTie, Thin};
use crate::coupling::cross;
use crate::element2d::TRI_EDGES;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::run::Point;
use simplesim_core::thin_results::{SheetCorners, SheetValue, WORTH_TELLING};
use simplesim_core::{PartId, StudyItem};
use std::collections::BTreeMap;
use std::ops::Range;

/// How much a corner gives way, in lengths of the sheet: at a fold of two sheets and where more meet, for one mean
/// thickness of the two; and where a fixture takes the moment instead of another sheet, for one own thickness (a
/// stiff stamp on the edge of a half-plane has 16/(12 π) = 0.42).
pub(super) const GIVES: [f64; 3] = [0.24, 0.175, 0.41];
/// Sheets that meet at less than this sine go on into each other.
const FLAT: f64 = 0.35;
/// A sheet is taken as round along a fold from this thickness over its radius on.
const FLAT_WALL: f64 = 1e-6;
/// The bending at one edge of a round wall is over before the other one if it is this many times as wide as 1/β: what is
/// left of the energy there is e^(−2 · 1.5) = 5 %.
const WIDE_WALL: f64 = 1.5;

/// How the sentence on a movement that is too large begins, and what it is if another error is told beside it.
pub(super) const TOO_LARGE: &str = "For these loads the calculated movement is probably about";
const TOO_LARGE_ALONE: &str = "For these loads that alone makes the calculated movement about";

/// The sentence on a movement that is too large by this share.
pub(super) fn too_large(share: f64) -> String {
    format!("{TOO_LARGE} {:.0} % too large.", in_fives(100.0 * share))
}

/// A text with that sentence if there is a note on large elements at a T too ([`super::coarse_tees`]), which make the movement too small,
/// or if `both_ways` either too small or too large.
pub(super) fn too_large_alone(text: &str, both_ways: bool) -> String {
    let Some((before, after)) = text.split_once(TOO_LARGE) else {
        return text.to_owned();
    };
    let beside = if both_ways {
        "The large elements where one sheet stands on another one can add to that or act against it."
    } else {
        "The large elements where one sheet stands on another one make it too small, so the two errors act against each other."
    };
    let after = after.replacen("too large.", &format!("too large. {beside}"), 1);
    format!("{before}{TOO_LARGE_ALONE}{after}")
}

/// How much more than a solid sheets move, over what the estimate says, if most of it comes from round walls: 1.2 is the middle
/// one of 20 shapes (0.8 to 1.7, docs/BENCHMARKS.md, section 19). So it is told from a smaller number on.
const ROUND_LOW: f64 = 1.2;

/// The work that is too much at the end of a sheet.
struct Extra {
    element: usize,
    work: f64,
    /// Whether it is that of a round wall, see [`Meets::falls_off`].
    round: bool,
    /// Whether it is a corner of two sheets of one part with different thicknesses.
    unequal: bool,
}

/// The end of a sheet at a fold: an element with its edge there.
struct Meets {
    element: usize,
    edge: usize,
    thickness: f64,
    /// Halfway along the edge, in the middle of the sheet.
    middle: Point,
    normal: Point,
    /// In the plane of the sheet and away from it, square to the fold.
    out: Point,
    length: f64,
    /// The moment per length that the rest puts on the sheet, at both ends of the edge.
    moments: [Point; 2],
    /// How much they fall per length on the way into the sheet: its shear force per length, about the same axis.
    falls: [Point; 2],
    /// Work per length of the sheet and per moment squared, for the length of the edge.
    soft: f64,
    /// The way over which its bending falls off, 1/β, if it is curved along the fold and wide enough for that.
    falls_off: Option<f64>,
}

impl Meets {
    /// The work that is too much, for this way to the side of the block and what gives way: the block of the two
    /// sheets, and what a fixture holds. For the first the moment at the side of the block counts. For the
    /// fixture it is the product of that and the one at the end of the way, which is what fits the solids (the number for
    /// it was found with nearly even moments).
    fn too_much(&self, reach: f64, [block, fixture]: [f64; 2]) -> f64 {
        // ∫ M(s) M(z) along the edge, for two places on the way.
        let product = |s: f64, z: f64| {
            let at = |s: f64| [0, 1].map(|i| add_scaled(self.moments[i], -s, self.falls[i]));
            let ([a, b], [c, d]) = (at(s), at(z));
            (2.0 * dot(a, c) + dot(a, d) + dot(b, c) + 2.0 * dot(b, d)) / 6.0
        };
        let squares = |s: f64| product(s, s);
        // Simpson's rule, exact as M² is of degree 2.
        let way = reach / 6.0 * (squares(0.0) + 4.0 * squares(0.5 * reach) + squares(reach));
        let gives = block * squares(reach) + fixture * product(0.0, reach);
        (way - gives) * self.length * self.soft
    }

    /// The same for a sheet that is curved along the fold, where `rest` is how stiff the other sheets are against a turn of the
    /// fold (moment per length); see "Round walls" in the text of this file.
    fn too_much_beside(&self, reach: f64, gives: [f64; 2], rest: f64) -> f64 {
        let held = reach - gives[0] - gives[1];
        let Some(way) = self.falls_off.filter(|_| held > 0.0) else {
            return self.too_much(reach, gives);
        };
        let Some(about) = unit(cross(self.normal, self.out)) else {
            return 0.0;
        };
        let stiff = 0.5 / self.soft / way; // β D
        let c = held / way;
        // Twice the work, over β D, for β w and the turn θ.
        let work = |x: f64, turn: f64| 4.0 * x * x + 4.0 * x * turn + 2.0 * turn * turn;
        let one = |i: usize| {
            let moment = dot(self.moments[i], about) / stiff;
            let shear = dot(self.falls[i], about) * way / stiff;
            let (x, turn) = (0.5 * (shear - moment), moment - 0.5 * shear);
            let there = x + c * turn;
            let held_still = 0.5 * stiff * (work(there, turn) - work(x, turn));
            let more_moment = stiff * (2.0 * (there - x) + c * (4.0 * there + 2.0 * turn));
            let stiffness = 2.0 * stiff * (1.0 + 2.0 * c + 2.0 * c * c);
            held_still - 0.5 * more_moment * more_moment / (stiffness + rest)
        };
        0.5 * (one(0) + one(1)) * self.length
    }

    fn moment(&self) -> Point {
        add_scaled(self.moments[0], 1.0, self.moments[1]).map(|v| 0.5 * v)
    }

    /// From the end of this sheet to where the real one comes out of another one with this middle, normal and
    /// thickness; `None` if they do not meet at an angle.
    fn reach(&self, middle: Point, normal: Point, thickness: f64) -> Option<f64> {
        let sine = dot(self.out, normal);
        // The first is negative where this sheet goes on beyond the middle of the other one.
        let gap = dot(sub(middle, self.middle), normal) / sine;
        (sine.abs() > FLAT).then(|| 0.5 * thickness / sine.abs() - gap)
    }
}

/// The bending moment that pulls along `d`: d·M·d.
pub(super) fn across(m: &[f64; 6], [x, y, z]: Point) -> f64 {
    m[0] * x * x + m[1] * y * y + m[2] * z * z + 2.0 * (m[3] * x * y + m[4] * y * z + m[5] * z * x)
}

impl Thin<'_> {
    fn meets(
        &self,
        sheets: &Sheets,
        values: &[SheetValue],
        widths: &[f64],
        middle_at: Option<&[Point]>,
        (element, edge): (usize, usize),
    ) -> Option<Meets> {
        let thickness = self.mesh.shells.face_of(element)?.thickness;
        let (middles, normals) = self.middle_of(element)?;
        let [a, b] = TRI_EDGES[edge];
        let normal = unit(add_scaled(normals[a], 1.0, normals[b]))?;
        let middle = add_scaled(middles[a], 1.0, middles[b]).map(|v| 0.5 * v);
        let along = sub(middles[b], middles[a]);
        let out = unit(cross(along, normal))?;
        let inwards = dot(out, sub(middles[3 - a - b], middle)) > 0.0;
        let out = if inwards { out.map(|v| -v) } else { out };
        let about = cross(normal, out);
        let own = &sheets.value_of[sheets.nodes * element..];
        let moments = [a, b].map(|i| {
            let moment = across(&values[own[i] as usize].moment, out);
            about.map(|v| v * moment)
        });
        let falls = [a, b].map(|i| {
            let fall = dot(values[own[i] as usize].shear, out);
            about.map(|v| v * fall)
        });
        // How much the sheet turns along the fold, per length.
        let bend = dot(sub(normals[a], normals[b]), along).abs() / dot(along, along);
        let nu = (self.shells.iter())
            .find(|s| s.elements.contains(&element))?
            .material
            .poisson_ratio;
        let beta = (3.0 * (1.0 - nu * nu)).powf(0.25) * (bend / thickness).sqrt();
        // With three nodes the moment that is shown is that some way away from the fold (see `super::draft_folds`).
        let moments: [Point; 2] = std::array::from_fn(|k| {
            let i = [a, b][k];
            let far = middle_at.map_or(0.0, |m| {
                dot(sub(middles[i], m[own[i] as usize]), out).max(0.0)
            });
            add_scaled(moments[k], far, falls[k])
        });
        Some(Meets {
            element,
            edge,
            thickness,
            middle,
            normal,
            out,
            length: norm(along),
            moments,
            falls,
            soft: self.softness(element)?,
            falls_off: (bend * thickness > FLAT_WALL
                && beta * widths[sheets.region[element]] > WIDE_WALL)
                .then_some(1.0 / beta),
        })
    }

    /// The work that is too much where the sheet `own` ends at another one in a joint. Such a sheet can end at the side
    /// of the other one, where the real one does. The corner gives way there as at a fold, so it is even too stiff.
    ///
    /// The other sheet goes on below it, and bends in the calculation where the real one is held by the block. Its
    /// moment m changes there by the moment M that it takes over. With m̄ the mean of both sides the sum of their
    /// squares is 2 m̄² + M²/2; if it goes on to one side only, it is M². So it is at a corner of two edges, also if one
    /// sheet goes on a little beyond the other: nothing is on that strip. Such a corner gives way as a fold of one part.
    fn at_joint(
        &self,
        sheets: &Sheets,
        values: &[SheetValue],
        widths: &[f64],
        tie: &SheetTie,
        own: &Meets,
    ) -> f64 {
        /// An element of the other sheet.
        struct Other {
            far: f64,
            /// How stiff its sheet is against a turn of the fold.
            rest: f64,
            reach: f64,
            thickness: f64,
            soft: f64,
            /// Whether it is on the one and the other side of this sheet.
            beside: [bool; 2],
            /// Where its middle is.
            side: usize,
            /// How far it ends beside the middle of this sheet, if it does not go on beyond it.
            short: f64,
            moment: f64,
            /// How much that falls per length on the way away from this sheet.
            fall: f64,
        }
        let shells = &self.mesh.shells;
        let others: Vec<Other> = (tie.shells.iter())
            .filter_map(|e| {
                let (m, n) = self.middle_of(*e)?;
                let mean = |v: &[Point]| -> Point {
                    [0, 1, 2].map(|c| (v[0][c] + v[1][c] + v[2][c]) / 3.0)
                };
                let (at, n) = (mean(&m), unit(mean(&n))?);
                let thickness = shells.face_of(*e)?.thickness;
                let away = |p: Point| dot(sub(p, own.middle), own.normal);
                let on = |sign: f64| (m[..3].iter()).any(|c| sign * away(*c) > 0.01 * thickness);
                let at_nodes = || {
                    let own = &sheets.value_of[sheets.nodes * e..][..3];
                    own.iter().map(|v| &values[*v as usize])
                };
                let moments = at_nodes().map(|v| across(&v.moment, own.normal));
                let shears = at_nodes().map(|v| dot(v.shear, own.normal));
                Some(Other {
                    far: norm(sub(at, own.middle)),
                    rest: self.turn_stiffness(*e, widths[sheets.region[*e]])?,
                    reach: own.reach(at, n, thickness)?,
                    thickness,
                    soft: self.softness(*e)?,
                    beside: [on(1.0), on(-1.0)],
                    side: usize::from(away(at) < 0.0),
                    short: m[..3]
                        .iter()
                        .map(|c| away(*c).abs())
                        .fold(f64::INFINITY, f64::min),
                    moment: moments.sum::<f64>() / 3.0,
                    fall: -away(at).signum() * shears.sum::<f64>() / 3.0,
                })
            })
            .collect();
        let Some(near) = others.iter().min_by(|a, b| a.far.total_cmp(&b.far)) else {
            return 0.0;
        };
        let gives = GIVES[usize::from(!tie.corner)];
        let give = gives * 0.5 * (own.thickness + near.thickness);
        // Those about as near as the nearest one.
        let here = || others.iter().filter(|o| o.far < 2.0 * near.far);
        let means: Vec<f64> = (0..2)
            .filter_map(|side| {
                let on = || here().filter(|o| o.side == side).map(|o| o.moment);
                let count = on().count();
                (count > 0).then(|| on().sum::<f64>() / count as f64)
            })
            .collect();
        let mean = means.iter().sum::<f64>() / means.len().max(1) as f64;
        let moment = own.moment();
        let taken = dot(moment, moment);
        let both = (0..2).all(|k| here().any(|o| o.beside[k]));
        let squares = if both && !tie.corner {
            2.0 * mean * mean + 0.5 * taken
        } else {
            taken
        };
        let ends = own.too_much_beside(near.reach, [give, 0.0], near.rest);
        if !tie.corner {
            // The joint of a thick sheet on a thin one holds that over the whole block already.
            let over = if tie.wide.contains(&own.element) {
                0.0
            } else {
                0.5 * own.thickness - give
            };
            return ends + over * own.length * near.soft * squares;
        }
        // At a corner the thinner one is held where it comes out of the block (`joints::in_block`). What is left:
        let thick = own.thickness.max(near.thickness);
        let left = 1.0 - in_block(own.thickness, near.thickness) / (0.5 * thick - give);
        let short = here().map(|o| o.short).fold(f64::INFINITY, f64::min);
        let reach = 0.5 * own.thickness - if both { 0.0 } else { short };
        let count = here().count().max(1) as f64;
        let fall = here().map(|o| o.fall * o.moment.signum()).sum::<f64>() / count;
        let from = taken.sqrt();
        let square = |s: f64| (from - s * fall).powi(2);
        let way = reach / 6.0 * (square(0.0) + 4.0 * square(0.5 * reach) + square(reach));
        let over = (way - give * square(reach)) * own.length * near.soft;
        if own.thickness < near.thickness {
            ends * left + over
        } else {
            ends + over * left
        }
    }

    /// Work per length of a sheet and per moment squared (both per length of the fold).
    fn softness(&self, element: usize) -> Option<f64> {
        let part = self.shells.iter().find(|s| s.elements.contains(&element))?;
        let thickness = self.mesh.shells.face_of(element)?.thickness;
        let (e, nu) = (part.material.youngs_modulus, part.material.poisson_ratio);
        Some(6.0 * (1.0 - nu * nu) / (e * thickness.powi(3)))
    }

    /// The moment per length of its edge that turns a round plate by 1, with this area over the length of its edge (half its
    /// radius).
    fn turn_stiffness(&self, element: usize, width: f64) -> Option<f64> {
        let part = self.shells.iter().find(|s| s.elements.contains(&element))?;
        let bending = 0.5 / self.softness(element)?;
        Some(0.5 * bending * (1.0 + part.material.poisson_ratio) / width)
    }

    /// The width of every smooth sheet, by its number: its area over the length of its folds and joints. That of a sheet
    /// with a fold at both ends is half of it.
    fn widths(
        &self,
        sheets: &Sheets,
        ties: &[&SheetTie],
        folds: &BTreeMap<[usize; 2], Vec<(usize, usize)>>,
    ) -> Vec<f64> {
        let shells = &self.mesh.shells;
        let nodes = &self.mesh.nodes;
        let count = sheets.region.iter().max().map_or(0, |r| r + 1);
        let (mut area, mut length) = (vec![0.0; count], vec![0.0; count]);
        for (t, r) in shells.tris.iter().zip(&sheets.region) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|n| nodes[n]);
            area[*r] += 0.5 * norm(cross(sub(b, a), sub(c, a)));
        }
        for ([a, b], there) in folds {
            let mut on: Vec<usize> = there.iter().map(|(e, _)| sheets.region[*e]).collect();
            on.sort_unstable();
            on.dedup();
            if on.len() > 1 {
                let long = norm(sub(nodes[*a], nodes[*b]));
                on.iter().for_each(|r| length[*r] += long);
            }
        }
        for tie in ties {
            let mut other: Vec<usize> = tie.shells.iter().map(|e| sheets.region[*e]).collect();
            other.sort_unstable();
            other.dedup();
            for (e, k) in &tie.ending {
                let [a, b] = TRI_EDGES[*k].map(|i| nodes[shells.tris[*e][i]]);
                let long = norm(sub(a, b));
                length[sheets.region[*e]] += long;
                other.iter().for_each(|r| length[*r] += long);
            }
        }
        (area.iter().zip(&length))
            .map(|(a, l)| if *l > 0.0 { a / l } else { f64::INFINITY })
            .collect()
    }

    /// The beam elements of every frame, and the work that they do.
    pub fn frame_work(&self, u: &[f64]) -> Vec<(Range<usize>, f64)> {
        (self.frames.iter())
            .map(|f| {
                let own = |r: usize| f.work(&self.rods[r], &end_forces(self, &self.rods[r], u));
                (f.rods.clone(), f.rods.clone().map(own).sum())
            })
            .collect()
    }

    /// All of [`super::sunk`].
    pub(super) fn softness_of(&self, element: usize) -> Option<SheetSoftness> {
        let part = self.shells.iter().find(|s| s.elements.contains(&element))?;
        let thickness = self.mesh.shells.face_of(element)?.thickness;
        let (e, nu) = (part.material.youngs_modulus, part.material.poisson_ratio);
        let slide = (1.0 + nu) / (e * thickness);
        Some(SheetSoftness {
            moment: self.softness(element)?,
            pull: 0.5 / (e * thickness),
            slide,
            shear: 1.2 * slide,
        })
    }

    /// The notes on sheets that move much more than the real part because of their corners, one for all
    /// parts and frames that joints connect.
    pub(super) fn sheet_corners(
        &self,
        sheets: &Sheets,
        ties: &[&SheetTie],
        u: &[f64],
        linked: &Linked,
    ) -> Vec<SheetCorners> {
        let shells = &self.mesh.shells;
        let values = sheets.values();
        let mut at: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
        for (e, t) in shells.tris.iter().enumerate() {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let key = [t[a].min(t[b]), t[a].max(t[b])];
                at.entry(key).or_default().push((e, k));
            }
        }
        let widths = self.widths(sheets, ties, &at);
        let middles = (sheets.nodes == 3).then(|| sheets.middles(self.mesh));
        let meets =
            |e: usize, k: usize| self.meets(sheets, &values, &widths, middles.as_deref(), (e, k));
        // Per element the work that is too much.
        let mut extra: Vec<Extra> = Vec::new();
        for there in at.values().filter(|l| l.len() > 1) {
            if let [(e, _), (f, _)] = there.as_slice()
                && sheets.region[*e] == sheets.region[*f]
            {
                continue; // inside a smooth sheet
            }
            let all: Vec<Meets> = there.iter().filter_map(|(e, k)| meets(*e, *k)).collect();
            for own in &all {
                let others = || {
                    all.iter()
                        .filter(|o| (o.element, o.edge) != (own.element, own.edge))
                };
                // The one that it goes farthest into, with its thickness.
                let deepest = others()
                    .filter_map(|o| {
                        let reach = own.reach(o.middle, o.normal, o.thickness)?;
                        Some((reach, o.thickness))
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                let Some((reach, other)) = deepest else {
                    continue;
                };
                // How much of its moment goes into the other sheets, and not into a fixture.
                let rest = others().fold([0.0; 3], |sum, o| add_scaled(sum, 1.0, o.moment()));
                let moment = own.moment();
                let whole = dot(moment, moment).max(f64::MIN_POSITIVE);
                let on = (-dot(rest, moment) / whole).clamp(0.0, 1.0);
                let [fold, many, held] = GIVES;
                let gives = if all.len() > 2 { many } else { fold };
                let give = [
                    on * gives * 0.5 * (own.thickness + other),
                    (1.0 - on) * held * own.thickness,
                ];
                let stiff = |o: &Meets| match o.falls_off {
                    Some(way) => 1.0 / (o.soft * way),
                    None => {
                        let width = widths[sheets.region[o.element]];
                        self.turn_stiffness(o.element, width).unwrap_or_default()
                    }
                };
                let rest = others().map(stiff).sum();
                extra.push(Extra {
                    element: own.element,
                    work: own.too_much_beside(reach, give, rest),
                    round: own.falls_off.is_some(),
                    // As two parts in a joint the thin one is held at the block.
                    unequal: all.len() == 2
                        && own.thickness.max(other) > THICKER * own.thickness.min(other),
                });
            }
        }
        for tie in ties {
            for (e, k) in &tie.ending {
                if let Some(own) = meets(*e, *k) {
                    extra.push(Extra {
                        element: *e,
                        work: self.at_joint(sheets, &values, &widths, tie, &own),
                        round: own.falls_off.is_some(),
                        unequal: false,
                    });
                }
            }
        }

        // What joints connect counts together: shells, then frames.
        let count = self.shells.len();
        let of_element = |e: usize| self.shells.iter().position(|s| s.elements.contains(&e));
        let of_rod = |r: usize| self.frames.iter().position(|f| f.rods.contains(&r));
        let mut group = Groups::new(count + self.frames.len());
        for t in ties {
            let shells = t.shells.iter().filter_map(|e| of_element(*e));
            let frames = t.rods.iter().filter_map(|r| of_rod(*r));
            let on: Vec<usize> = shells.chain(frames.map(|f| count + f)).collect();
            on.windows(2).for_each(|w| group.join(w[0], w[1]));
        }
        let mut work = vec![0.0; count + self.frames.len()];
        let mut more = work.clone();
        let (mut round, mut unequal) = (work.clone(), work.clone());
        for (i, s) in self.shells.iter().enumerate() {
            work[group.root(i)] += sheets.work[s.elements.clone()].iter().sum::<f64>();
        }
        for (i, (_, w)) in self.frame_work(u).into_iter().enumerate() {
            work[group.root(count + i)] += w;
        }
        for e in extra {
            if let Some(i) = of_element(e.element) {
                let i = group.root(i);
                more[i] += e.work;
                round[i] += if e.round { e.work } else { 0.0 };
                unequal[i] += if e.unequal { e.work } else { 0.0 };
            }
        }
        let mut out = Vec::new();
        for i in 0..count {
            if group.root(i) != i {
                continue;
            }
            // Of the movement without it.
            let share = more[i] / (work[i] - more[i]).max(f64::MIN_POSITIVE);
            let least = if round[i] > 0.5 * more[i] {
                WORTH_TELLING / ROUND_LOW
            } else {
                WORTH_TELLING
            };
            if !(share > least && work[i] > 0.0) {
                continue;
            }
            let on: Vec<&super::ShellPart> = (0..count)
                .filter(|k| group.root(*k) == i)
                .map(|k| &self.shells[k])
                .collect();
            let names: Vec<String> = on.iter().map(|s| format!("'{}'", s.name)).collect();
            let who = match names.as_slice() {
                [one] => format!("Part {one}"),
                all => format!("Parts {}", simplesim_core::command::join_and(all)),
            };
            let share = share.min(1.0);
            let (what, matters) = if linked.moved(StudyItem::Part(self.shells[i].id)) {
                (
                    "A fixture gives a movement here, so SimpleSim has no number for this. The forces that the fixture \
                     needs are usually too small, and what the loads move is too large. This is not in the results."
                        .to_owned(),
                    "that",
                )
            } else {
                (
                    format!(
                        "{} This is a rough estimate, and not in the results.",
                        too_large(share)
                    ),
                    "the movement",
                )
            };
            let text = format!(
                "{who}: where the sheets meet, the calculation bends each of them up to the middle of the other \
                 one, but a real corner is stiffer. {what} Calculate the part as a \
                 solid if {matters} matters{}.",
                if on.len() == 1 && unequal[i] > 0.5 * more[i] {
                    ", or make its thick and its thin sheets two parts with a joint, which is nearer to the real corner"
                } else {
                    ""
                }
            );
            let parts: Vec<PartId> = on.iter().map(|s| s.id).collect();
            out.push(SheetCorners { parts, share, text });
        }
        out
    }
}
