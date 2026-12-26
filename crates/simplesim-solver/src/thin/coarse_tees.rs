//! How much too stiff the calculation is because of large elements where a sheet stands on another one (0.9.6, issue
//! #367). Only a note comes from it; no result depends on it.
//!
//! # What is wrong in the calculation
//! A web on a plate that is held at its end, and the web not: all that the web carries goes into the plate at one
//! point, as at the tip of a slit. The stress there has no limit in a sheet, and large elements miss much of it.
//!
//! # How much
//! For given loads the movement is too small by just the energy of the error: with the exact movement u and the
//! calculated one u_h, f·u − f·u_h = 2 ½ a(u − u_h, u − u_h), as the error does no work on the calculated shape
//! (G. Strang, G. Fix, *An Analysis of the Finite Element Method*, 1973, chapter 1; from memory, to be checked). The estimate of
//! the error has that energy for every element, so its share is how much too small the movement at the load is.
//!
//! The estimate is made for smooth stress. In the elements that touch such a point it finds only a part of the error. How
//! much was measured on plates of one sheet that are clamped along a part of one side, which have no T
//! ([`MISSED`]; docs/BENCHMARKS.md, section 19).
//!
//! That holds for loads. If a fixture gives the movement, it is the forces that change; see [`super::linked`].
//!
//! # Two parts in a joint
//! With elements that are far too large the joint also gives way between its conditions, and that can be as much. So there the
//! note does not say in which direction.
//!
//! # What it is not
//! It says what smaller elements would change, not how far the result is from the real part. Shells with small elements move
//! more than a solid at such a place, as the real corner is a block.

use super::joints::SheetTie;
use super::limits::in_fives;
use super::linked::Linked;
use super::sheet_corners::too_large_alone;
use crate::element2d::TRI_EDGES;
use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::run::FeMesh;
use simplesim_core::thin_results::{CoarseTee, ThinResults, WORTH_TELLING};
use simplesim_core::{PartId, Project, StudyItem};
use std::collections::{BTreeMap, BTreeSet};

/// The energy of the error in elements that touch the end of a clamped edge over the estimated one, with six and with
/// three nodes: 1.25 to 1.55 in the plane of the sheet and 1.3 to 2.2 across it; 2.1 to 3.5 and 1.1 to 2.2.
const MISSED: [f64; 2] = [1.4, 2.3];

/// Adds the notes to `out`.
pub(crate) fn add_coarse_tees(
    project: &Project,
    mesh: &FeMesh,
    ties: &[&SheetTie],
    (linked, energies): (&Linked, &[f64]),
    estimate: &ErrorEstimate,
    out: &mut ThinResults,
) {
    let tris = &mesh.shells.tris;
    // Those of solids are first.
    let first = estimate.element_energy.len().saturating_sub(tris.len());
    let Some(error) = estimate.element_error_energy.get(first..) else {
        return;
    };
    // The nodes on the lines where a sheet stands on another one.
    let mut there: BTreeMap<[usize; 2], u32> = BTreeMap::new();
    for t in tris {
        for [a, b] in TRI_EDGES {
            *there.entry([t[a].min(t[b]), t[a].max(t[b])]).or_default() += 1;
        }
    }
    let mut on: BTreeSet<usize> = (there.iter())
        .filter(|(_, n)| **n > 2)
        .flat_map(|(k, _)| *k)
        .collect();
    // A joint has no common nodes: the elements of the other sheet that it holds.
    let mut beside: BTreeSet<usize> = BTreeSet::new();
    let mut at_ends = beside.clone();
    for tie in ties {
        if tie.corner || tie.ending.is_empty() || !tie.solids.is_empty() {
            continue;
        }
        beside.extend(&tie.shells);
        let ends = tie.ending.iter().flat_map(|(e, k)| {
            let corners = TRI_EDGES[*k];
            tris.get(*e).map(|t| corners.map(|c| t[c]))
        });
        on.extend(ends.flatten());
        at_ends.extend(tie.ending.iter().map(|(e, _)| *e));
    }
    if on.is_empty() && beside.is_empty() {
        return;
    }
    let mut at_line = vec![0.0; out.shells.len()];
    let (mut rest, mut at_joint) = (at_line.clone(), at_line.clone());
    let missed = MISSED[usize::from(estimate.draft_shells)];
    for (i, s) in out.shells.iter().enumerate() {
        let root = linked.first(out, i);
        for e in s.elements.clone() {
            let (Some(t), Some(off)) = (tris.get(e), error.get(e)) else {
                continue;
            };
            if beside.contains(&e) || t.iter().any(|n| on.contains(n)) {
                at_line[root] += missed * off;
                if beside.contains(&e) || at_ends.contains(&e) {
                    at_joint[root] += missed * off;
                }
            } else {
                rest[root] += off;
            }
        }
    }
    for i in 0..out.shells.len() {
        if at_line[i] < rest[i] {
            continue;
        }
        let work = energies[i];
        let share = (at_line[i] + rest[i]) / work.max(f64::MIN_POSITIVE);
        if !(share > WORTH_TELLING && work > 0.0) {
            continue;
        }
        let (parts, who) = linked.who(project, out, i);
        let by = in_fives(100.0 * share);
        let moved = linked.moved(StudyItem::Part(out.shells[i].part));
        let both_ways = at_joint[i] > 0.5 * at_line[i];
        let how = if moved {
            "so the forces that the movement given by a fixture needs are less exact. With smaller elements there they \
             change, and the stress there is higher. SimpleSim has no number for this."
                .to_owned()
        } else if both_ways {
            format!(
                "so the movement is less exact, too small or too large: with smaller elements there it can change by \
                 about {by:.0} %, and the stress there is higher. This is a rough estimate, and not in the results."
            )
        } else {
            format!(
                "so the calculation is too stiff. For these loads, smaller elements there would give about {by:.0} % more \
                 movement, and a higher stress. This is a rough estimate, and not in the results."
            )
        };
        let (then, matters) = if moved {
            ("shells can be softer there than the real part", "that")
        } else {
            (
                "shells can move more there than the real part does",
                "the movement",
            )
        };
        let text = format!(
            "{who}: where one sheet stands on another one, the elements are too large for the high stress at the end of \
             that line, {how} With small elements {then}: calculate \
             the parts as one solid if {matters} matters."
        );
        out.notes.push(text.clone());
        out.coarse_tees.push(CoarseTee {
            parts,
            share,
            both_ways,
            text,
        });
    }
}

/// Large elements at a T make the calculation too stiff, while [`super::sheet_corners`], [`super::sunk`] and the corners of solid beams tell of a movement that is too
/// large. Where both are said of things that are connected, the second one has to be true beside the first: its number is what that alone does.
/// To be called after all these notes are there.
pub(crate) fn tell_together(linked: &Linked, out: &mut ThinResults) {
    let ThinResults {
        coarse_tees,
        sheet_corners,
        sunk_sheets,
        soft_corners,
        notes,
        ..
    } = out;
    let parts = |p: &[PartId]| p.iter().map(|p| StudyItem::Part(*p)).collect();
    let corners = (sheet_corners.iter_mut()).map(|c| (parts(&c.parts), &mut c.text));
    let sunk = (sunk_sheets.iter_mut()).map(|c| (parts(&c.parts), &mut c.text));
    let frames = soft_corners.iter_mut();
    let frames = frames.map(|c| (vec![StudyItem::Frame(c.frame)], &mut c.text));
    for (items, text) in corners.chain(sunk).chain(frames) {
        let items: Vec<StudyItem> = items;
        let same = |t: &&CoarseTee| {
            let on = |p: &PartId| items.iter().any(|i| linked.joined(StudyItem::Part(*p), *i));
            t.parts.iter().any(on)
        };
        let Some(tee) = coarse_tees.iter().find(same) else {
            continue;
        };
        let new = too_large_alone(text, tee.both_ways);
        for n in notes.iter_mut().filter(|n| *n == text) {
            n.clone_from(&new);
        }
        *text = new;
    }
}
