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
//! That holds for loads. If a fixture gives the movement, it is the forces that change; see [`super::given`].
//!
//! # Two parts in a joint
//! With elements that are far too large the joint also gives way between its conditions, and that can be as much. So there the
//! note does not say in which direction.
//!
//! # What it is not
//! It says what smaller elements would change, not how far the result is from the real part. Shells with small elements move
//! more than a solid at such a place, as the real corner is a block.

use super::Groups;
use super::given::Given;
use super::joints::SheetTie;
use super::limits::in_fives;
use crate::element2d::TRI_EDGES;
use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::run::FeMesh;
use simplesim_core::thin_results::{CoarseTee, ThinResults, WORTH_TELLING};
use simplesim_core::{Project, Study, StudyItem};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The energy of the error in elements that touch the end of a clamped edge over the estimated one, with six and with
/// three nodes: 1.25 to 1.55 in the plane of the sheet and 1.3 to 2.2 across it; 2.1 to 3.5 and 1.1 to 2.2.
const MISSED: [f64; 2] = [1.4, 2.3];

/// Adds the notes to `out`. `frames`: the beam elements of every frame and the work that they do.
pub(crate) fn add_coarse_tees(
    project: &Project,
    study: &Study,
    mesh: &FeMesh,
    ties: &[&SheetTie],
    frames: &[(Range<usize>, f64)],
    estimate: &ErrorEstimate,
    out: &mut ThinResults,
) {
    let tris = &mesh.shells.tris;
    // Those of solids are first.
    let first = estimate.element_energy.len().saturating_sub(tris.len());
    let (solid, energy) = estimate.element_energy.split_at(first);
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
    // What joints connect counts together: shells, then frames, then all solids.
    let count = out.shells.len();
    let study_frames: Vec<_> = out.frames.iter().map(|f| f.frame).collect();
    let solids = count + frames.len();
    let mut group = Groups::new(solids + 1);
    for tie in ties {
        let shells = (0..count).filter(|i| {
            let own = &out.shells[*i].elements;
            tie.shells.range(own.clone()).next().is_some()
                || tie.edges.iter().any(|(e, _)| own.contains(e))
        });
        let beams = (0..frames.len())
            .filter(|i| tie.rods.range(frames[*i].0.clone()).next().is_some())
            .map(|i| count + i);
        let solid = (!tie.solids.is_empty()).then_some(solids);
        let all: Vec<usize> = shells.chain(beams).chain(solid).collect();
        all.windows(2).for_each(|w| group.join(w[0], w[1]));
    }
    let mut work = vec![0.0; solids + 1];
    let (mut at_line, mut rest) = (work.clone(), work.clone());
    let mut at_joint = work.clone();
    let missed = MISSED[usize::from(estimate.draft_shells)];
    for (i, s) in out.shells.iter().enumerate() {
        let root = group.root(i);
        for e in s.elements.clone() {
            let (Some(t), Some(own), Some(off)) = (tris.get(e), energy.get(e), error.get(e)) else {
                continue;
            };
            work[root] += own;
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
    for (i, (_, w)) in frames.iter().enumerate() {
        // The energies of the estimate are σ·ε, twice the work.
        work[group.root(count + i)] += 2.0 * w;
    }
    work[group.root(solids)] += solid.iter().sum::<f64>();
    let given = Given::of(project, study);
    for i in 0..count {
        if group.root(i) != i || at_line[i] < rest[i] {
            continue;
        }
        let share = (at_line[i] + rest[i]) / work[i].max(f64::MIN_POSITIVE);
        if !(share > WORTH_TELLING && work[i] > 0.0) {
            continue;
        }
        let parts: Vec<_> = (0..count)
            .filter(|k| group.root(*k) == i)
            .map(|k| out.shells[k].part)
            .collect();
        let names: Vec<String> = (parts.iter())
            .map(|p| format!("'{}'", project.part_name(*p)))
            .collect();
        let who = match names.as_slice() {
            [one] => format!("Part {one}"),
            all => format!("Parts {}", simplesim_core::command::join_and(all)),
        };
        let by = in_fives(100.0 * share);
        let joined = (0..count + study_frames.len()).filter(|k| group.root(*k) == i);
        let moved = given.moves(joined.map(|k| match out.shells.get(k) {
            Some(s) => StudyItem::Part(s.part),
            None => StudyItem::Frame(study_frames[k - count]),
        }));
        let how = if moved {
            "so the forces that the movement given by a fixture needs are less exact. With smaller elements there they \
             change, and the stress there is higher. SimpleSim has no number for this."
                .to_owned()
        } else if at_joint[i] > 0.5 * at_line[i] {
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
        out.coarse_tees.push(CoarseTee { parts, share, text });
    }
}
