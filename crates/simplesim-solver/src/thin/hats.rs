//! Where the hats of a joint along beams lie (issue #366; [`super::joints`], "A beam along a sheet").
//!
//! They follow from the geometry alone: which way a beam is drawn, and where it stands in the list, change
//! nothing.
//! * **Lines.** The elements that go on from each other are put in a line, through the points where beams
//!   meet, whichever way each is drawn. A line ends where nothing goes on, where more than two elements
//!   meet, and at a corner of more than [`CORNER`]. The lines that end at one point have one hat there.
//! * **Runs.** Of a line only what is on the sheet counts. It is cut where it is off the sheet for as long as
//!   a hat or longer. A shorter gap has no length, so a hat goes on over it.
//! * **Hats.** Lengths are measured in hats: 1 is [`APART`] distances between the nodes of the sheet, with the
//!   elements at each place. An element of the beam of at least 1 has its hats at its ends. Shorter
//!   ones in a row have ⌊w⌋ equal hats over their whole length w, wherever the nodes of the beam are. If w is
//!   less than 1, they belong to the longer elements beside them, half to each, and only without any do they
//!   have a hat of their own.
//!
//! Seen from the other end of a line all of that is the same.

use crate::surface::{dot, sub, unit};
use simplesim_core::run::Point;
use std::collections::{BTreeMap, BTreeSet};

/// The hats of a joint along a beam are at least this many times as far apart as the nodes of the sheet
/// there. With one hat per node of the beam the forces were smooth above it and jumped below it
/// (docs/BENCHMARKS.md, section 17).
pub(super) const APART: f64 = 1.5;
/// The cosine of 25°. Beams that make a sharper corner have a hat at it. No regular polygon has corners
/// of 25°, so that its lines do not hang on the last digit.
const CORNER: f64 = 0.906_307_787_036_65;
/// Lengths, in hats, that count as nothing.
const NOTHING: f64 = 1e-6;
/// Room for the last digits.
const ROUNDING: f64 = 1e-9;

/// An element of a beam on the joint.
pub(super) struct Element {
    pub nodes: [usize; 2],
    pub length: f64,
    /// The shares of it that are on the sheet, 0 to 1, in order and apart from each other.
    pub on: Vec<(f64, f64)>,
    /// How many hats long they are together.
    pub hats: f64,
}

/// What lies between a hat and the next one.
pub(super) struct Segment {
    /// The names of both: numbers of nodes of the mesh, and numbers from the count of nodes on.
    pub ends: [usize; 2],
    /// Its length in hats, and what is on the sheet of it (mm).
    pub hats: f64,
    pub length: f64,
}

/// A part of an element that lies in one segment.
pub(super) struct Piece {
    pub element: usize,
    pub from: f64,
    pub to: f64,
    pub segment: usize,
    /// Where both ends are in the segment, 0 to 1.
    pub at: [f64; 2],
}

pub(super) struct Layout {
    pub segments: Vec<Segment>,
    pub pieces: Vec<Piece>,
    /// The elements that point against their line.
    pub against: Vec<bool>,
    /// Nodes where several elements meet and a line ends. Their hats lie on several lines.
    pub shared: BTreeSet<usize>,
}

/// A line: elements in a row, and whether each points against it.
type Line = Vec<(usize, bool)>;

/// Puts the elements in lines; and the nodes where more than one element meets and lines end.
fn lines(elements: &[Element], places: &[Point]) -> (Vec<Line>, BTreeSet<usize>) {
    let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, e) in elements.iter().enumerate() {
        e.nodes
            .iter()
            .for_each(|n| at.entry(*n).or_default().push(i));
    }
    // The unit vector of an element away from one of its nodes.
    let away = |i: usize, n: usize| {
        let [a, b] = elements[i].nodes;
        unit(sub(places[if a == n { b } else { a }], places[n])).unwrap_or_default()
    };
    let goes_on = |n: usize, list: &[usize]| match list {
        [i, j] => i != j && dot(away(*i, n), away(*j, n)) < -CORNER,
        _ => false,
    };
    let mut ends: BTreeSet<usize> = (at.iter())
        .filter(|(n, list)| !goes_on(**n, list))
        .map(|(n, _)| *n)
        .collect();
    let mut used = vec![false; elements.len()];
    let mut out = Vec::new();
    let mut from_ends = |ends: &BTreeSet<usize>, starts: &[usize], used: &mut Vec<bool>| {
        for start in starts {
            for &first in &at[start] {
                let (mut n, mut next) = (*start, Some(first));
                let mut line = Line::new();
                while let Some(i) = next.filter(|i| !used[*i]) {
                    used[i] = true;
                    let [a, b] = elements[i].nodes;
                    line.push((i, a != n));
                    n = if a == n { b } else { a };
                    next = (at[&n].iter().copied()).find(|j| *j != i && !ends.contains(&n));
                }
                if !line.is_empty() {
                    out.push(line);
                }
            }
        }
    };
    let starts: Vec<usize> = ends.iter().copied().collect();
    from_ends(&ends, &starts, &mut used);
    // What is left are rings without a corner. Each starts at its last node in some direction, one that no
    // shape is even to.
    let far = |n: usize| dot(places[n], [1.0, 0.618_034, 0.414_214]);
    while let Some(first) = used.iter().position(|u| !u) {
        let (mut i, mut n) = (first, elements[first].nodes[0]);
        let mut best = n;
        loop {
            let [a, b] = elements[i].nodes;
            n = if a == n { b } else { a };
            if far(n) < far(best) {
                best = n;
            }
            match at[&n].iter().copied().find(|j| *j != i) {
                Some(j) if j != first => i = j,
                _ => break,
            }
        }
        ends.insert(best);
        from_ends(&ends, &[best], &mut used);
    }
    ends.retain(|n| at[n].len() > 1);
    (out, ends)
}

/// The places of the hats along a run of elements that are `hats` long, each measured in hats: from the
/// start of the run to its end.
fn places_of_hats(hats: &[f64]) -> Vec<f64> {
    let is_long = |i: usize| hats[i] >= 1.0 - ROUNDING;
    let mut out = vec![0.0];
    let (mut i, mut at) = (0, 0.0);
    while i < hats.len() {
        if is_long(i) {
            at += hats[i];
            out.push(at);
            i += 1;
            continue;
        }
        let long_before = i > 0;
        let mut whole = 0.0;
        while i < hats.len() && !is_long(i) {
            whole += hats[i];
            i += 1;
        }
        let long_after = i < hats.len();
        let to = at + whole;
        let count = (whole + ROUNDING).floor();
        if count >= 1.0 {
            (1..count as usize).for_each(|k| out.push(at + whole * k as f64 / count));
            out.push(to);
        } else {
            // The place at its start is the end of the long one before it.
            if long_before {
                out.pop();
            }
            match (long_before, long_after) {
                (true, true) => out.push(at + 0.5 * whole),
                (false, true) => {}
                _ => out.push(to),
            }
        }
        at = to;
    }
    out
}

/// A part of an element that is on the sheet, along its line: the element, whether it points against the
/// line, the two shares in its own direction, and where both ends of the line's direction are, in hats.
struct On {
    element: usize,
    against: bool,
    from: f64,
    to: f64,
    hats: [f64; 2],
}

/// The runs of a line.
fn runs(line: &Line, elements: &[Element]) -> Vec<Vec<On>> {
    let mut out: Vec<Vec<On>> = Vec::new();
    // Since the last place on the sheet (mm), and hats per mm before it.
    let (mut off, mut before) = (f64::INFINITY, 0.0);
    let mut at = 0.0;
    for &(element, against) in line {
        let e = &elements[element];
        let share: f64 = e.on.iter().map(|(a, b)| b - a).sum();
        if share <= 0.0 {
            off += e.length;
            continue;
        }
        let per_mm = e.hats / (share * e.length);
        let mut last = 0.0;
        for k in 0..e.on.len() {
            let (from, to) = e.on[if against { e.on.len() - 1 - k } else { k }];
            let (start, end) = if against {
                (1.0 - to, 1.0 - from)
            } else {
                (from, to)
            };
            off += (start - last) * e.length;
            if off * 0.5 * (before + per_mm) >= 1.0 || out.is_empty() {
                out.push(Vec::new());
                at = 0.0;
            }
            let next = at + (to - from) * e.length * per_mm;
            if let Some(run) = out.last_mut() {
                run.push(On {
                    element,
                    against,
                    from,
                    to,
                    hats: [at, next],
                });
            }
            (at, last, off, before) = (next, end, 0.0, per_mm);
        }
        off += (1.0 - last) * e.length;
    }
    out.retain(|run| run.last().is_some_and(|on| on.hats[1] > NOTHING));
    out
}

/// Lays out the hats. `places`: those of all nodes of the mesh.
pub(super) fn layout(elements: &[Element], places: &[Point]) -> Layout {
    let (lines, shared) = lines(elements, places);
    let mut out = Layout {
        segments: Vec::new(),
        pieces: Vec::new(),
        against: vec![false; elements.len()],
        shared,
    };
    let mut names = places.len()..;
    for line in &lines {
        line.iter()
            .for_each(|(i, against)| out.against[*i] = *against);
        for run in runs(line, elements) {
            // What is on the sheet of each element.
            let mut hats: Vec<f64> = Vec::new();
            let mut last = None;
            for on in &run {
                let more = on.hats[1] - on.hats[0];
                match hats.last_mut().filter(|_| last == Some(on.element)) {
                    Some(sum) => *sum += more,
                    None => hats.push(more),
                }
                last = Some(on.element);
            }
            let at = places_of_hats(&hats);
            // At a node of the beam the hat has its name, as those of other lines there.
            let node = |on: Option<&On>, end: usize| {
                on.and_then(|on| {
                    let own = if on.against { 1 - end } else { end };
                    let there = if own == 0 {
                        on.from <= 0.0
                    } else {
                        on.to >= 1.0
                    };
                    there.then_some(elements[on.element].nodes[own])
                })
            };
            let count = at.len() - 1;
            let named: Vec<usize> = (0..=count)
                .filter_map(|k| {
                    let own = match k {
                        0 => node(run.first(), 0),
                        k if k == count => node(run.last(), 1),
                        _ => None,
                    };
                    own.or_else(|| names.next())
                })
                .collect();
            let first = out.segments.len();
            for (w, ends) in at.windows(2).zip(named.windows(2)) {
                out.segments.push(Segment {
                    ends: [ends[0], ends[1]],
                    hats: w[1] - w[0],
                    length: 0.0,
                });
            }
            let mut k = 0;
            for on in &run {
                let [start, end] = on.hats;
                while k + 1 < count && at[k + 1] <= start {
                    k += 1;
                }
                loop {
                    let (a, b) = (
                        start.max(at[k]),
                        if k + 1 < count {
                            end.min(at[k + 1])
                        } else {
                            end
                        },
                    );
                    if b - a > 1e-12 {
                        let share = |s: f64| (s - start) / (end - start);
                        let own = |s: f64| match on.against {
                            false => on.from + share(s) * (on.to - on.from),
                            true => on.to - share(s) * (on.to - on.from),
                        };
                        let segment = &mut out.segments[first + k];
                        let within = |s: f64| ((s - at[k]) / segment.hats).clamp(0.0, 1.0);
                        let (mut from, mut to, mut there) =
                            (own(a), own(b), [within(a), within(b)]);
                        if on.against {
                            (from, to) = (to, from);
                            there.reverse();
                        }
                        segment.length += (to - from) * elements[on.element].length;
                        out.pieces.push(Piece {
                            element: on.element,
                            from,
                            to,
                            segment: first + k,
                            at: there,
                        });
                    }
                    if k + 1 >= count || at[k + 1] >= end {
                        break;
                    }
                    k += 1;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn close(got: &[f64], want: &[f64]) {
        let same =
            got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9);
        assert!(same, "{got:?} instead of {want:?}");
    }

    #[test]
    fn short_elements_share_a_hat() {
        // Long ones have their own.
        for hats in [1.0, 1.4, 20.0] {
            let own: Vec<f64> = (0..=5).map(|i| f64::from(i) * hats).collect();
            close(&places_of_hats(&[hats; 5]), &own);
        }
        // Short ones are put together evenly.
        close(&places_of_hats(&[0.5; 8]), &[0.0, 1.0, 2.0, 3.0, 4.0]);
        close(&places_of_hats(&[0.4; 9]), &[0.0, 1.2, 2.4, 3.6]);
        close(&places_of_hats(&[0.1; 6]), &[0.0, 0.6]);
        // Beside long ones, which stay as they are but for a rest.
        close(
            &places_of_hats(&[2.0, 0.6, 0.6, 0.6, 3.0, 0.2]),
            &[0.0, 2.0, 3.8, 7.0],
        );
        close(
            &places_of_hats(&[0.2, 3.0, 0.6, 0.2, 2.0]),
            &[0.0, 3.6, 6.0],
        );
    }

    #[test]
    fn hats_are_the_same_from_the_other_end() {
        // Rows of all kinds, from a fixed sequence of numbers.
        let mut seed = 1_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 8) / f64::from(1 << 24)
        };
        for _ in 0..2000 {
            let count = 1 + (next() * 12.0) as usize;
            let row: Vec<f64> = (0..count).map(|_| 0.02 + 1.6 * next().powi(2)).collect();
            let whole: f64 = row.iter().sum();
            let there = places_of_hats(&row);
            let back: Vec<f64> = row.iter().rev().copied().collect();
            let mut back: Vec<f64> = places_of_hats(&back).iter().map(|x| whole - x).collect();
            back.reverse();
            close(&there, &back);
            // Never nearer to each other than 1, but for one alone.
            assert!(
                there.len() == 2 || there.windows(2).all(|w| w[1] - w[0] > 1.0 - 1e-6),
                "{there:?}"
            );
        }
    }

    /// Elements between places, each `hats` hats long.
    fn row(ends: &[[usize; 2]], places: &[Point], hats: f64) -> Vec<Element> {
        (ends.iter())
            .map(|&nodes| Element {
                nodes,
                length: crate::surface::norm(sub(places[nodes[0]], places[nodes[1]])),
                on: vec![(0.0, 1.0)],
                hats,
            })
            .collect()
    }

    /// The places of all hats, from the pieces.
    fn at(l: &Layout, elements: &[Element], places: &[Point]) -> Vec<Point> {
        let mut out: Vec<Point> = Vec::new();
        for p in &l.pieces {
            let [a, b] = elements[p.element].nodes.map(|n| places[n]);
            for (t, there) in [(p.from, p.at[0]), (p.to, p.at[1])] {
                if there.min(1.0 - there) < 1e-9 {
                    out.push(std::array::from_fn(|k| a[k] + t * (b[k] - a[k])));
                }
            }
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap());
        out.dedup_by(|a, b| crate::surface::norm(sub(*a, *b)) < 1e-6);
        out
    }

    #[test]
    fn neither_direction_nor_order_counts() {
        // A line, with a short gap, a long one and a sheet that ends inside an element.
        let places: Vec<Point> = (0..=20).map(|i| [f64::from(i), 0.0, 0.0]).collect();
        let ends: Vec<[usize; 2]> = (0..20).map(|i| [i, i + 1]).collect();
        let make = |flip: &dyn Fn(usize) -> bool, order: &dyn Fn(usize) -> usize| {
            let mut all = row(&ends, &places, 0.37);
            all[5].on = vec![(0.0, 0.2), (0.7, 1.0)];
            (10..14).for_each(|i| (all[i].on, all[i].hats) = (Vec::new(), 0.0));
            all[19].on = vec![(0.0, 0.4)];
            (5..20).step_by(14).for_each(|i| all[i].hats = 0.15);
            for (i, e) in all.iter_mut().enumerate().filter(|(i, _)| flip(*i)) {
                assert_eq!(e.nodes[0], i);
                e.nodes.reverse();
                e.on = e.on.iter().rev().map(|(a, b)| (1.0 - b, 1.0 - a)).collect();
            }
            all.sort_by_key(|e| order(e.nodes[0].min(e.nodes[1])));
            let l = layout(&all, &places);
            let whole: f64 = l.segments.iter().map(|s| s.length).sum();
            assert!((whole - 14.9).abs() < 1e-9, "{whole}");
            at(&l, &all, &places)
        };
        let first = make(&|_| false, &|i| i);
        // Two runs: 9 × 0.37 + 0.15 and 5 × 0.37 + 0.15 hats, so 3 and 2 of them.
        assert_eq!(first.len(), 4 + 3, "{first:?}");
        for flip in [|_| true, |i| i >= 8, |i| i % 3 == 0] {
            for order in [|i| i, |i| 20 - i, |i| (i * 7) % 20] {
                let again = make(&flip, &order);
                assert_eq!(again.len(), first.len());
                let same = |(a, b): (&Point, &Point)| crate::surface::norm(sub(*a, *b)) < 1e-9;
                assert!(first.iter().zip(&again).all(same), "{first:?} {again:?}");
            }
        }
    }

    #[test]
    fn lines_end_at_corners_and_where_beams_meet() {
        // A square with a line through its middle, and a ring of 24 beside it.
        let mut places: Vec<Point> = vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [2.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let mut ends = vec![[0, 1], [2, 1], [2, 3], [3, 4], [4, 5], [0, 5], [5, 2]];
        for i in 0..24 {
            let (s, c) = (f64::from(i) * std::f64::consts::TAU / 24.0).sin_cos();
            places.push([10.0 + c, s, 0.0]);
            let i = i as usize;
            ends.push([6 + (i + 1) % 24, 6 + i]);
        }
        ends[12].reverse();
        let all = row(&ends, &places, 0.5);
        let (lines, shared) = lines(&all, &places);
        assert_eq!(lines.len(), 7 + 1);
        assert_eq!(lines[7].len(), 24);
        assert_eq!(shared.len(), 6 + 1);
        let l = layout(&all, &places);
        // A ring has as many hats as segments.
        let ring: Vec<&Segment> = l.segments.iter().skip(7).collect();
        let names: BTreeSet<usize> = ring.iter().flat_map(|s| s.ends).collect();
        assert_eq!((ring.len(), names.len()), (12, 12));
        assert!(l.against.iter().skip(7).filter(|a| **a).count() % 22 == 1);
    }
}
