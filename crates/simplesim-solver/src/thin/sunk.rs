//! How much too far a sheet moves that goes only a little way into a solid (0.9.6, issue #366). Only a note comes from it; no
//! result depends on it.
//!
//! A sheet whose edge is inside a solid comes out of it at the surface, and only from there on it can bend. In the calculation
//! it is held at its own edge if that is up to half a thickness deep, and at the surface from 1.5 thicknesses on; see "Edge on a
//! solid" in [`super::joints`]. In between it is held somewhere below the surface. So a strip of the length a bends that does not in
//! the real part. The force F and the couple C per length that the joint puts on the sheet act at the surface, by the arm r from the
//! place where the sheet is held. With o along the sheet out of the solid and n square to it, the strip has at the way s
//!
//! ```text
//!   M(s) = −(n × o)·(C + (r − s o) × F) ,   Q = (n × o)·(o × F) ,   N = F·o ,   S = F·(n × o)
//! ```
//!
//! (balance of the piece below). The arm r is square to the surface, so it is not along a sheet that leans. For the same reason the
//! couple of a traction ζ τ, ζ from the middle of the sheet, is τ t³/12 cos² α with α the angle that it leans by. The work that is too
//! much is per length
//!
//! ```text
//!   ∫ M²/(2D) ds + a (N²/(2 E t) + S²/(2 G t) + Q²/(2 · 5/6 G t))        s: 0 to a
//! ```
//!
//! and its share in the work of all that is joined is how much the movement at the loads is too large.
//!
//! *Large elements.* The four numbers can then jump along the edge, most of all near another sheet that crosses this one, and their
//! squares would add up to far more than is real. So hats that are on several sheets, where they cross or fold, are left out, and of the
//! others only what is even along a piece of the edge or grows evenly with the place counts ([`along_the_edge`]): what the resultants over the edge ask for. By that the
//! work gets smaller and never larger. A piece is what one solid holds and is flat, or turns alike all along, whichever faces and joints it
//! has: the moment round a U cannot be followed by one straight line, and what two solids take has a jump between them.
//!
//! *Held across.* If another edge of the sheet is held inside the solid as well, the strip does not bend. Then nothing is said.
//!
//! With draft elements the bending of the one that lies across the place where the sheet is held is far too small, which can
//! be more than this. So there the note only comes if the sheet is held at its edge, up to half a thickness deep, and does not
//! advise to draw it deeper.

use super::Groups;
use super::linked::Linked;
use super::sheet_corners::too_large;
use crate::surface::{dot, norm, sub};
use simplesim_core::run::{FeMesh, Point};
use simplesim_core::thin_results::{ShellResult, SunkSheet, ThinResults, WORTH_TELLING};
use simplesim_core::{Project, StudyItem};
use std::collections::{BTreeMap, BTreeSet};

/// Fewer hats than this on a piece cannot tell an even moment from one that jumps.
const LEAST: usize = 4;
/// Neighbours whose turns per length differ by less than this share are of one piece.
const ALIKE: f64 = 0.2;
/// A hat counts if this share of it comes out of the solid; the others are half beside it, as where it ends or another one begins.
const WHOLE: f64 = 0.9;
/// The cosine of 20°: sheets that lean more have a sentence of their own, as they move more than the real one at the surface too
/// (docs/BENCHMARKS.md, section 19).
pub(super) const LEANS: f64 = 0.94;

/// What one hat of a joint knows of the strip of a sheet, see the text of this file: its place and length, a, and per length M at the
/// place where the sheet is held, Q, N and S.
#[derive(Clone)]
pub(super) struct Strip {
    pub at: Point,
    /// o. Shorter than 1 where only a part of the hat comes out of this solid.
    pub up: Point,
    pub long: f64,
    pub short: f64,
    pub moment: f64,
    pub shear: f64,
    pub pull: f64,
    pub slide: f64,
    /// Which solid holds it.
    pub solid: Option<usize>,
    /// The elements of the sheet, with how much each turns along the edge per length.
    pub on: BTreeMap<usize, f64>,
}

/// All strips of one smooth sheet, whichever faces and joints it has.
#[derive(Default)]
pub(crate) struct SunkEdge {
    pub(super) strips: Vec<Strip>,
    pub(super) soft: SheetSoftness,
    /// Whether it leans against the solid by more than [`LEANS`].
    pub(super) leans: bool,
}

impl SunkEdge {
    /// Whether another edge of the sheet is held inside the solid too, across this one. Then the strip cannot bend, and the
    /// moments at the two edges have nothing to do with it.
    fn held_across(&self) -> bool {
        let whole = |s: &&Strip| norm(s.up) > WHOLE;
        let all = || self.strips.iter().filter(whole);
        all().filter(|s| s.short > 0.0).any(|s| {
            let across = |o: &Strip| dot(o.up, s.up) < 0.5 && dot(sub(o.at, s.at), s.up) < s.short;
            all().any(across)
        })
    }

    /// The pieces of the edge: what one solid holds and is flat, or turns alike all along. Neighbouring faces and joints do not
    /// matter. Where two pieces meet, half of a hat is of each.
    fn pieces(&self, tris: &[[usize; 3]]) -> Vec<Vec<Strip>> {
        let strips: Vec<&Strip> = self.strips.iter().filter(|s| norm(s.up) > WHOLE).collect();
        let parts: Vec<(usize, usize, f64)> = (strips.iter().enumerate())
            .flat_map(|(i, s)| s.on.iter().map(move |(e, bend)| (i, *e, *bend)))
            .collect();
        let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (k, (_, e, _)) in parts.iter().enumerate() {
            for n in tris.get(*e).into_iter().flatten() {
                at.entry(*n).or_default().push(k);
            }
        }
        let mut group = Groups::new(parts.len());
        for there in at.values() {
            for (k, a) in there.iter().enumerate() {
                for b in &there[..k] {
                    let ((i, _, x), (j, _, y)) = (parts[*a], parts[*b]);
                    let alike = (x - y).abs() <= ALIKE * x.abs().max(y.abs()) + 1e-9;
                    let (p, q) = (strips[i], strips[j]);
                    if alike && p.solid == q.solid && dot(p.up, q.up) > 0.8 {
                        group.join(*a, *b);
                    }
                }
            }
        }
        let mut out: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        let mut of = vec![BTreeSet::new(); strips.len()];
        for (k, (i, ..)) in parts.iter().enumerate() {
            let root = group.root(k);
            out.entry(root).or_default().insert(*i);
            of[*i].insert(root);
        }
        let piece = |hats: BTreeSet<usize>| {
            let share = |i: usize| Strip {
                long: strips[i].long / of[i].len() as f64,
                ..strips[i].clone()
            };
            hats.into_iter().map(share).collect()
        };
        out.into_values().map(piece).collect()
    }

    /// The work that is too much. A piece with fewer hats than [`LEAST`] cannot tell a moment from a jump. If there are others that
    /// can, only what is even in it counts, and no more per length than in those.
    fn work(&self, tris: &[[usize; 3]]) -> f64 {
        if self.held_across() {
            return 0.0;
        }
        let (enough, few): (Vec<_>, Vec<_>) = (self.pieces(tris).into_iter())
            .filter(|p| !p.is_empty())
            .partition(|p| p.len() >= LEAST);
        let long = |p: &[Strip]| p.iter().map(|s| s.long).sum::<f64>();
        let sure: Vec<f64> = enough.iter().map(|p| work(p, &self.soft)).collect();
        let most = (enough.iter().zip(&sure))
            .map(|(p, w)| w / long(p))
            .fold(0.0, f64::max);
        let rest = few.iter().map(|p| work(p, &self.soft).min(most * long(p)));
        sure.iter().sum::<f64>() + rest.sum::<f64>()
    }
}

/// The work of a sheet per area for a moment, a pull, a force in its plane and one across it of 1 per length.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SheetSoftness {
    pub moment: f64,
    pub pull: f64,
    pub slide: f64,
    pub shear: f64,
}

/// The part of `values` that is even or grows evenly with the place, by least squares with the lengths as weights. That is the
/// distribution of a beam's section, and on a round edge a sine. Only with two hats for each number.
fn along_the_edge(strips: &[Strip], values: impl Fn(&Strip) -> f64) -> Vec<f64> {
    let long: f64 = strips.iter().map(|s| s.long).sum();
    let mean =
        |of: &dyn Fn(&Strip) -> f64| strips.iter().map(|s| s.long * of(s)).sum::<f64>() / long;
    let even = mean(&values);
    let mut out = vec![even; strips.len()];
    let middle: Point = [0, 1, 2].map(|k| mean(&|s| s.at[k]));
    let size = mean(&|s| dot(sub(s.at, middle), sub(s.at, middle)));
    // The three places, made square to each other one after the other.
    let mut shapes: Vec<Vec<f64>> = Vec::new();
    for k in 0..3 {
        let mut own: Vec<f64> = strips.iter().map(|s| s.at[k] - middle[k]).collect();
        let product = |a: &[f64], b: &[f64]| {
            let all = strips.iter().zip(a.iter().zip(b));
            all.map(|(s, (a, b))| s.long * a * b).sum::<f64>() / long
        };
        for done in &shapes {
            let share = product(&own, done);
            own.iter_mut().zip(done).for_each(|(o, d)| *o -= share * d);
        }
        let square = product(&own, &own);
        if square > 1e-4 * size && strips.len() >= LEAST.max(2 * (shapes.len() + 2)) {
            let by = square.sqrt();
            own.iter_mut().for_each(|o| *o /= by);
            shapes.push(own);
        }
    }
    for shape in &shapes {
        let all = strips.iter().zip(shape);
        let share = all.map(|(s, h)| s.long * values(s) * h).sum::<f64>() / long;
        out.iter_mut().zip(shape).for_each(|(o, h)| *o += share * h);
    }
    out
}

/// The work that is too much on one piece.
fn work(strips: &[Strip], soft: &SheetSoftness) -> f64 {
    let [moment, shear, pull, slide] = [
        along_the_edge(strips, |s| s.moment),
        along_the_edge(strips, |s| s.shear),
        along_the_edge(strips, |s| s.pull),
        along_the_edge(strips, |s| s.slide),
    ];
    let of = |(i, s): (usize, &Strip)| {
        let at = |way: f64| (moment[i] + way * shear[i]).powi(2);
        // Simpson's rule, exact for a square of a straight line.
        let bends = (at(0.0) + 4.0 * at(0.5 * s.short) + at(s.short)) / 6.0;
        let rest = soft.pull * pull[i].powi(2)
            + soft.slide * slide[i].powi(2)
            + soft.shear * shear[i].powi(2);
        s.long * s.short * (soft.moment * bends + rest)
    };
    strips.iter().enumerate().map(of).sum()
}

/// Adds the notes to `out`. `edges`: by the first element of every smooth sheet, see [`super::SheetTie::add_strips`].
pub(crate) fn add_sunk_sheets(
    project: &Project,
    mesh: &FeMesh,
    edges: &BTreeMap<usize, SunkEdge>,
    (linked, energies): (&Linked, &[f64]),
    draft: bool,
    out: &mut ThinResults,
) {
    let mut more = vec![0.0; out.shells.len()];
    let mut leaning = vec![false; out.shells.len()];
    for (first, edge) in edges {
        let own = |s: &ShellResult| s.elements.contains(first);
        if let Some(i) = out.shells.iter().position(own) {
            let first = linked.first(out, i);
            let work = edge.work(&mesh.shells.tris);
            more[first] += work;
            leaning[first] |= edge.leans && work > 0.0;
        }
    }
    for i in 0..out.shells.len() {
        let (more, work) = (more[i], 0.5 * energies[i]);
        // Of the movement without it.
        let share = (more / (work - more).max(f64::MIN_POSITIVE)).min(1.0);
        if !(share > WORTH_TELLING && work > 0.0) {
            continue;
        }
        let (parts, who) = linked.who(project, out, i);
        let how = if linked.moved(StudyItem::Part(out.shells[i].part)) {
            "A fixture gives a movement here, so SimpleSim has no number for this. The forces that the fixture needs are \
             usually too small, and what the loads move is too large. This is not in the results."
                .to_owned()
        } else {
            format!(
                "{} This is a rough estimate, and not in the results.",
                too_large(share)
            )
        };
        let text = format!(
            "{who}: a sheet goes only a little way into a solid. The calculation lets it bend from below the surface on, but \
             the real one is held where it comes out. {how} Draw the sheet only to the surface of the solid{}.{}",
            if draft {
                ""
            } else {
                ", or at least 1.5 times its thickness into it"
            },
            if leaning[i] {
                " The sheet leans, and there shells move more than the real part anyway, so the difference can be larger: calculate \
                 it as a solid if the movement matters."
            } else {
                ""
            }
        );
        out.notes.push(text.clone());
        out.sunk_sheets.push(SunkSheet { parts, share, text });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hats in a row, `first` the first element: one on every element and half of the next.
    fn strips(first: usize, moments: &[f64]) -> Vec<Strip> {
        (moments.iter().enumerate())
            .map(|(i, m)| Strip {
                at: [(first + i) as f64, 0.0, 0.0],
                up: [0.0, 0.0, 1.0],
                long: 1.0,
                short: 2.0,
                moment: *m,
                shear: 0.0,
                pull: 0.0,
                slide: 0.0,
                solid: Some(0),
                on: BTreeMap::from([(first + i, 0.0)]),
            })
            .collect()
    }

    /// Element e has the corners e and e + 1.
    fn work(strips: Vec<Strip>) -> f64 {
        let tris: Vec<[usize; 3]> = (0..40).map(|e| [e, e + 1, e + 100]).collect();
        let soft = SheetSoftness {
            moment: 1.0,
            ..SheetSoftness::default()
        };
        let edge = SunkEdge {
            strips,
            soft,
            leans: false,
        };
        edge.work(&tris)
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9 * b, "{a}, {b}");
    }

    /// Even and evenly growing moments count in full, and what jumps from hat to hat hardly does.
    #[test]
    fn only_what_is_even_along_the_edge_counts() {
        let one = |m: &[f64]| work(strips(0, m));
        near(one(&[3.0; 5]), 5.0 * 2.0 * 9.0);
        near(one(&[1.0, 2.0, 3.0, 4.0]), 2.0 * 30.0);
        let jumps = [100.0, -100.0, 100.0, -100.0, 100.0, -100.0];
        assert!(one(&jumps) < 0.1 * 6.0 * 2.0 * 1e4);
        assert_eq!(one(&[1.0, 2.0, 3.0]), 0.0);
    }

    /// Several faces and joints are one piece; another solid, or another curvature, is another one.
    #[test]
    fn the_pieces_of_an_edge() {
        let mut all = strips(0, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        let whole = work(all.clone());
        near(whole, 2.0 * 91.0);
        // Too few in each of two: nothing is sure.
        all[3..].iter_mut().for_each(|s| s.solid = Some(1));
        assert_eq!(work(all.clone()), 0.0);
        all[3..].iter_mut().for_each(|s| {
            s.solid = Some(0);
            s.on.values_mut().for_each(|b| *b = 0.1);
        });
        assert_eq!(work(all), 0.0);
        // Beside a piece with enough of them the even part counts, but not with more per length.
        let beside = |m: &[f64]| work([strips(0, &[3.0; 5]), strips(10, m)].concat());
        near(beside(&[1.0, 2.0, 3.0]), 90.0 + 3.0 * 2.0 * 4.0);
        near(beside(&[50.0, 60.0]), 90.0 + 2.0 * 2.0 * 9.0);
    }

    /// Nothing if an edge across this one is held below the surface; on the surface that does not matter.
    #[test]
    fn an_edge_that_is_held_across() {
        let across = |below: f64| {
            let mut other = strips(20, &[1.0]);
            other[0].at = [0.0, 0.0, 2.0 - below];
            (other[0].up, other[0].short) = ([1.0, 0.0, 0.0], 0.0);
            work([strips(0, &[3.0; 5]), other].concat())
        };
        assert_eq!(across(1.0), 0.0);
        assert!(across(0.0) >= 90.0);
    }
}
