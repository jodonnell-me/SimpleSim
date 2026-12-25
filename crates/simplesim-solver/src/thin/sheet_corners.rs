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
//!   ½ M²/D (reach − give)
//! ```
//!
//! `reach` is the way from the end of the sheet in the calculation to where the real one comes out of the
//! other, half its thickness if it meets it squarely and goes up to its middle. But the block is not rigid: `give`
//! is how much of the sheet would turn as far as the block does. It goes with the thicknesses, by numbers that
//! were found from solids ([`GIVES`], docs/BENCHMARKS.md, section 19). For sheets in a joint see
//! [`Thin::at_joint`].
//!
//! The sum over all folds against the work of all sheets is how much of the movement at the load is too much,
//! for one load. As it goes by the moment that is really there, sheets that only carry in their plane, as ribs along
//! their length, count nothing however narrow they are, and wide ones little.

use super::joints::in_block;
use super::limits::in_fives;
use super::report::{Sheets, end_forces};
use super::{Groups, SheetTie, Thin};
use crate::coupling::cross;
use crate::element2d::TRI_EDGES;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::PartId;
use simplesim_core::run::Point;
use simplesim_core::thin_results::{SheetCorners, SheetValue, WORTH_TELLING};
use std::collections::BTreeMap;

/// How much a corner gives way, in lengths of the sheet: at a fold of two sheets and where more meet, for one mean
/// thickness of the two; and where a fixture takes the moment instead of another sheet, for one own thickness (a
/// stiff stamp on the edge of a half-plane has 16/(12 π) = 0.42).
pub(super) const GIVES: [f64; 3] = [0.24, 0.175, 0.41];
/// Sheets that meet at less than this sine go on into each other.
const FLAT: f64 = 0.35;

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
    /// Work per length of the sheet and per moment squared, for the length of the edge.
    soft: f64,
}

impl Meets {
    /// The work that a unit of length more of the sheet would do.
    fn work(&self) -> f64 {
        let [a, b] = self.moments;
        (dot(a, a) + dot(a, b) + dot(b, b)) / 3.0 * self.length * self.soft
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
fn across(m: &[f64; 6], [x, y, z]: Point) -> f64 {
    m[0] * x * x + m[1] * y * y + m[2] * z * z + 2.0 * (m[3] * x * y + m[4] * y * z + m[5] * z * x)
}

impl Thin<'_> {
    fn meets(
        &self,
        sheets: &Sheets,
        values: &[SheetValue],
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
        Some(Meets {
            element,
            edge,
            thickness,
            middle,
            normal,
            out,
            length: norm(along),
            moments,
            soft: self.softness(element)?,
        })
    }

    /// The work that is too much where the sheet `own` ends at another one in a joint. Such a sheet can end at the side
    /// of the other one, where the real one does. The corner gives way there as at a fold, so it is even too stiff.
    ///
    /// The other sheet goes on below it, and bends in the calculation where the real one is held by the block. Its
    /// moment m changes there by the moment M that it takes over. With m̄ the mean of both sides the sum of their
    /// squares is 2 m̄² + M²/2; if it goes on to one side only, it is M². So it is at a corner of two edges, also if one
    /// sheet goes on a little beyond the other: nothing is on that strip. Such a corner gives way as a fold of one part.
    fn at_joint(&self, sheets: &Sheets, values: &[SheetValue], tie: &SheetTie, own: &Meets) -> f64 {
        /// An element of the other sheet.
        struct Other {
            far: f64,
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
                let at_nodes = &sheets.value_of[sheets.nodes * e..][..3];
                let moments = at_nodes
                    .iter()
                    .map(|v| across(&values[*v as usize].moment, own.normal));
                Some(Other {
                    far: norm(sub(at, own.middle)),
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
                })
            })
            .collect();
        let Some(near) = others.iter().min_by(|a, b| a.far.total_cmp(&b.far)) else {
            return 0.0;
        };
        let gives = GIVES[usize::from(!tie.corner)];
        let give = gives * 0.5 * (own.thickness + near.thickness);
        let ends = own.work() * (near.reach - give);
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
        // The joint of a thick sheet on a thin one holds that over the whole block already.
        let over = if tie.wide.contains(&own.element) && !tie.corner {
            0.0
        } else {
            let short = here().map(|o| o.short).fold(f64::INFINITY, f64::min);
            let short = if tie.corner && !both { short } else { 0.0 };
            0.5 * own.thickness - short - give
        };
        // At a corner the thinner one is held where it comes out of the block (`joints::in_block`).
        let held = if tie.corner {
            in_block(own.thickness, near.thickness)
        } else {
            0.0
        };
        let (ends, over) = if own.thickness < near.thickness {
            (ends - held * own.work(), over)
        } else {
            (ends, over - held)
        };
        ends + over * own.length * near.soft * squares
    }

    /// Work per length of a sheet and per moment squared (both per length of the fold).
    fn softness(&self, element: usize) -> Option<f64> {
        let part = self.shells.iter().find(|s| s.elements.contains(&element))?;
        let thickness = self.mesh.shells.face_of(element)?.thickness;
        let (e, nu) = (part.material.youngs_modulus, part.material.poisson_ratio);
        Some(6.0 * (1.0 - nu * nu) / (e * thickness.powi(3)))
    }

    /// The notes on sheets that move much more than the real part because of their corners, one for all
    /// parts and frames that joints connect.
    pub(super) fn sheet_corners(
        &self,
        sheets: &Sheets,
        ties: &[&SheetTie],
        u: &[f64],
    ) -> Vec<SheetCorners> {
        let shells = &self.mesh.shells;
        let values = sheets.values();
        let meets = |e: usize, k: usize| self.meets(sheets, &values, (e, k));
        let mut at: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
        for (e, t) in shells.tris.iter().enumerate() {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let key = [t[a].min(t[b]), t[a].max(t[b])];
                at.entry(key).or_default().push((e, k));
            }
        }
        // Per element the work that is too much.
        let mut extra: Vec<(usize, f64)> = Vec::new();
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
                let give =
                    on * gives * 0.5 * (own.thickness + other) + (1.0 - on) * held * own.thickness;
                extra.push((own.element, (reach - give) * own.work()));
            }
        }
        for tie in ties {
            for (e, k) in &tie.ending {
                if let Some(own) = meets(*e, *k) {
                    extra.push((*e, self.at_joint(sheets, &values, tie, &own)));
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
        for (i, s) in self.shells.iter().enumerate() {
            work[group.root(i)] += sheets.work[s.elements.clone()].iter().sum::<f64>();
        }
        for (i, f) in self.frames.iter().enumerate() {
            let own = |r: usize| f.work(&self.rods[r], &end_forces(self, &self.rods[r], u));
            work[group.root(count + i)] += f.rods.clone().map(own).sum::<f64>();
        }
        for (e, w) in extra {
            if let Some(i) = of_element(e) {
                more[group.root(i)] += w;
            }
        }
        let mut out = Vec::new();
        for i in 0..count {
            if group.root(i) != i {
                continue;
            }
            // Of the movement without it.
            let share = more[i] / (work[i] - more[i]).max(f64::MIN_POSITIVE);
            if !(share > WORTH_TELLING && work[i] > 0.0) {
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
            let text = format!(
                "{who}: where the sheets meet, the calculation bends each of them up to the middle of the other \
                 one, but a real corner is stiffer. For these loads the calculated movement is probably about \
                 {:.0} % too large. This is a rough estimate, and not in the results. Calculate the part as a \
                 solid if the movement matters.",
                in_fives(100.0 * share.min(1.0))
            );
            let parts: Vec<PartId> = on.iter().map(|s| s.id).collect();
            out.push(SheetCorners { parts, share, text });
        }
        out
    }
}
