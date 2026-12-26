//! How much too little stress draft elements show at the folds of a sheet (0.9.6, issue #369). Only a note comes from it; no result
//! depends on it.
//!
//! An element with three nodes has only one value of the bending moment, that of its middle. The value at a node is the mean of the
//! elements round it. Inside a sheet these are on all sides. At a fold they are on one side only, so what is shown there is the
//! moment some way away from it. The moment changes along the sheet by the shear force Q that the results have too (balance
//! of a strip, dM/ds = Q), so at the fold it is
//!
//! ```text
//!   M(fold) = M(shown) + d Q·o         d: from the mean of the middles of the elements to the node, o: that way
//! ```
//!
//! about the axis square to o. Where two sheets meet both have the same moment, so the smaller of the two counts. The change of the twisting moment along the fold is left out.
//!
//! The estimate of the error (`super::estimate`) is a mean over the whole part, and of the energy. It does not say how much the
//! highest stress is wrong: at 12 to 13 % the stress of a box was 25 % too low, and that of a bracket 13 %.

use super::limits::in_fives;
use super::report::Sheets;
use super::sheet_corners::across;
use crate::coupling::cross;
use crate::element2d::TRI_EDGES;
use crate::surface::{dot, norm, sub};
use simplesim_core::run::{FeMesh, Point, von_mises};
use simplesim_core::thin_results::{DraftFold, SheetValue, ShellResult, WORTH_TELLING};
use simplesim_core::units::{DisplayUnits, Quantity};
use std::collections::{BTreeMap, BTreeSet};

/// The higher von Mises stress of both sides if the moment is `change` more, about the axis that `out` is square to.
fn with_moment(v: &SheetValue, change: f64, out: Point) -> f64 {
    let bend = 6.0 * change / (v.thickness * v.thickness);
    let [x, y, z] = out;
    let more = [x * x, y * y, z * z, x * y, y * z, z * x];
    let side =
        |s: &[f64; 6], sign: f64| von_mises(&std::array::from_fn(|k| s[k] + sign * bend * more[k]));
    side(&v.top, 1.0).max(side(&v.bottom, -1.0))
}

/// The note of every part with draft elements that needs one. `name`: of a part among `shells`.
pub(super) fn draft_folds(
    mesh: &FeMesh,
    sheets: &Sheets,
    shells: &[ShellResult],
    name: impl Fn(usize) -> String,
    units: DisplayUnits,
) -> Vec<DraftFold> {
    let tris = &mesh.shells.tris;
    if sheets.nodes != 3 {
        return Vec::new();
    }
    let all = sheets.middles(mesh);
    let mut first = 0;
    let mut out = Vec::new();
    for (i, s) in shells.iter().enumerate() {
        // The nodes where smooth sheets of this part meet.
        let mut at: BTreeMap<[usize; 2], BTreeSet<usize>> = BTreeMap::new();
        for e in s.elements.clone() {
            for [a, b] in TRI_EDGES.map(|k| k.map(|c| tris[e][c])) {
                let there = at.entry([a.min(b), a.max(b)]).or_default();
                there.insert(sheets.region[e]);
            }
        }
        let folds: BTreeSet<usize> = (at.iter())
            .filter(|(_, r)| r.len() > 1)
            .flat_map(|(n, _)| *n)
            .collect();
        let shown = s.values.iter().map(|v| v.highest().1).fold(0.0, f64::max);
        let middles = &all[first..first + s.values.len()];
        first += s.values.len();
        // For every value at a fold the way out of its sheet, the moment that is shown and the one at the fold.
        let mut at_fold: BTreeMap<usize, Vec<(&SheetValue, Point, f64, f64)>> = BTreeMap::new();
        for (v, middle) in s.values.iter().zip(middles) {
            let way = sub(mesh.nodes[v.node], *middle);
            // In the sheet.
            let way = cross(cross(v.normal, way), v.normal);
            let far = norm(way);
            if far > 0.0 && folds.contains(&v.node) {
                let out = way.map(|c| c / far);
                let shown = across(&v.moment, out);
                let real = shown + far * dot(v.shear, out);
                at_fold
                    .entry(v.node)
                    .or_default()
                    .push((v, out, shown, real));
            }
        }
        let mut real = 0.0_f64;
        for there in at_fold.values() {
            // Two sheets pass the same moment on to each other. In a thin round wall Q falls off quickly too, and the formula
            // gives too much: the other sheet is the better one.
            let least = match there.as_slice() {
                [a, b] => a.3.abs().min(b.3.abs()),
                _ => f64::INFINITY,
            };
            for (v, out, shown, at) in there {
                let at = at.clamp(-least, least);
                real = real.max(with_moment(v, at - shown, *out));
            }
        }
        let share = real / shown.max(f64::MIN_POSITIVE) - 1.0;
        if !(share > WORTH_TELLING && shown > 0.0) {
            continue;
        }
        let text = format!(
            "Part '{}': with draft elements the stress at the folds is too low, as the bending grows steeply towards them. The \
             highest stress is probably about {:.0} % higher than shown, {} or more. This is an estimate, and not in the results. Use \
             high-quality elements if the stress matters.",
            name(i),
            in_fives(100.0 * share),
            units.value_text(Quantity::Stress, real)
        );
        out.push(DraftFold {
            part: s.part,
            share,
            stress: real,
            text,
        });
    }
    out
}
