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
//! others only what is even along a smooth sheet or grows evenly with the place counts ([`along_the_edge`]): what the resultants over the edge ask for. By that the
//! work gets smaller and never larger.
//!
//! With draft elements the bending of the one that lies across the place where the sheet is held is far too small, which can
//! be more than this. So there the note only comes if the sheet is held at its edge, up to half a thickness deep, and does not
//! advise to draw it deeper.

use super::linked::Linked;
use super::sheet_corners::too_large;
use crate::surface::{dot, sub};
use simplesim_core::run::Point;
use simplesim_core::thin_results::{ShellResult, SunkSheet, ThinResults, WORTH_TELLING};
use simplesim_core::{Project, StudyItem};
use std::collections::BTreeMap;

/// Fewer hats than this on a smooth sheet cannot tell an even moment from one that jumps.
const LEAST: usize = 4;
/// The cosine of 20°: sheets that lean more have a sentence of their own, as they move more than the real one at the surface too
/// (docs/BENCHMARKS.md, section 19).
pub(super) const LEANS: f64 = 0.94;

/// What one hat of a joint knows of the strip of a sheet, see the text of this file: its place and length, a, and per length M at the
/// place where the sheet is held, Q, N and S.
pub(super) struct Strip {
    pub at: Point,
    pub long: f64,
    pub short: f64,
    pub moment: f64,
    pub shear: f64,
    pub pull: f64,
    pub slide: f64,
}

/// All strips of one smooth sheet, whichever faces and joints it has.
#[derive(Default)]
pub(crate) struct SunkEdge {
    pub(super) strips: Vec<Strip>,
    pub(super) soft: SheetSoftness,
    /// Whether it leans against the solid by more than [`LEANS`].
    pub(super) leans: bool,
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

/// The work that is too much on one sheet; nothing with fewer than [`LEAST`] hats, which cannot tell a moment from a jump.
pub(super) fn work(strips: &[Strip], soft: &SheetSoftness) -> f64 {
    if strips.len() < LEAST {
        return 0.0;
    }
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
            let work = work(&edge.strips, &edge.soft);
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

    fn strips(moments: &[f64]) -> Vec<Strip> {
        (moments.iter().enumerate())
            .map(|(i, m)| Strip {
                at: [i as f64, 0.0, 0.0],
                long: 1.0,
                short: 2.0,
                moment: *m,
                shear: 0.0,
                pull: 0.0,
                slide: 0.0,
            })
            .collect()
    }

    /// Even and evenly growing moments count in full, and what jumps from hat to hat hardly does.
    #[test]
    fn only_what_is_even_along_the_edge_counts() {
        let soft = SheetSoftness {
            moment: 1.0,
            ..SheetSoftness::default()
        };
        let work = |m: &[f64]| super::work(&strips(m), &soft);
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9 * b, "{a}, {b}");
        near(work(&[3.0; 5]), 5.0 * 2.0 * 9.0);
        near(work(&[1.0, 2.0, 3.0, 4.0]), 2.0 * 30.0);
        let jumps = [100.0, -100.0, 100.0, -100.0, 100.0, -100.0];
        assert!(work(&jumps) < 0.1 * 6.0 * 2.0 * 1e4);
        assert_eq!(work(&[1.0, 2.0, 3.0]), 0.0);
    }
}
