//! "Make the area larger" for a fine model whose cut check fails: the editor opens with a
//! larger box, and OK keeps it (one undo step). The user runs it.
//!
//! The rule: every side of the box that has a failing cut face moves outward by half the
//! box's length along that axis ([`STEP_SHARE`]). A side does not go past the part: one
//! that would come within [`CLEARANCE_SHARE`] of the part's size of its outside, or beyond
//! it, stops that far outside (as a suggested box does: it then cuts nothing there, rather
//! than leaving a thin slice). No side moves inward.

use std::collections::BTreeSet;

use simplesim_core::fine_model::CLEARANCE_SHARE;
use simplesim_core::fine_results::BoxSide;
use simplesim_core::run::Point;
use simplesim_core::{FineBox, FineModelId};

use crate::app::SimpleSimApp;
use crate::editors::Editor;

/// How far a failing side moves, as a share of the box's length along its axis.
pub const STEP_SHARE: f64 = 0.5;

/// The box with `sides` moved outward, by the rule of the module. `part` is the lowest and
/// highest corner of the part.
pub fn larger_box(area: &FineBox, sides: &BTreeSet<BoxSide>, part: (Point, Point)) -> FineBox {
    let size = area.size.to_array();
    let diagonal = (0..3)
        .map(|k| (part.1[k] - part.0[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    let clear = CLEARANCE_SHARE * diagonal;
    let (mut lo, mut hi) = area.bounds();
    for side in sides {
        let k = side.axis();
        let step = STEP_SHARE * size[k];
        if side.is_high() {
            let mut to = hi[k] + step;
            if to > part.1[k] - clear {
                to = part.1[k] + clear;
            }
            hi[k] = hi[k].max(to);
        } else {
            let mut to = lo[k] - step;
            if to < part.0[k] + clear {
                to = part.0[k] - clear;
            }
            lo[k] = lo[k].min(to);
        }
    }
    FineBox::from_bounds(lo, hi)
}

/// Opens the editor of the fine model with the larger box.
pub fn open(app: &mut SimpleSimApp, id: FineModelId) {
    let project = app.doc.project();
    let (Some((_, model)), Some(stored)) = (project.fine_model(id), app.fine.current(project, id))
    else {
        return;
    };
    let sides: BTreeSet<BoxSide> = (stored.outcome.cut_check.failing(model))
        .map(|f| f.side)
        .collect();
    let old = model.area;
    if sides.is_empty() {
        return;
    }
    super::edit(app, id);
    let Some(Editor::FineModel(editor)) = app.setup.editor.as_mut() else {
        return;
    };
    let Some(bounds) = editor.part_bounds else {
        app.status_note = "The part is still being read. Try again in a moment.".into();
        app.setup.close_editor();
        return;
    };
    let larger = larger_box(&old, &sides, bounds);
    editor.set_area(larger);
    // The whole part, so that the box is seen.
    app.fine.fit_part = true;
    let names: Vec<&str> = sides.iter().map(|s| s.words()).collect();
    app.status_note = if larger == old {
        "The box cannot be made larger on the failing sides. Give the full study a finer mesh."
            .into()
    } else {
        format!(
            "The box is larger on the {}. Check it, click OK, then Run.",
            names.join(" and the ")
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_side_moves_out_by_half_the_length_but_not_past_the_part() {
        let part = ([0.0; 3], [100.0, 50.0, 10.0]);
        let area = FineBox::from_bounds([40.0, 20.0, -2.0], [60.0, 40.0, 6.0]);
        let larger =
            |sides: &[BoxSide]| larger_box(&area, &sides.iter().copied().collect(), part).bounds();
        // Half of the 20 mm along X; the other sides stay.
        assert_eq!(
            larger(&[BoxSide::XHigh]),
            ([40.0, 20.0, -2.0], [70.0, 40.0, 6.0])
        );
        assert_eq!(larger(&[BoxSide::XLow]).0, [30.0, 20.0, -2.0]);
        // Past the part: just outside it (2 % of its diagonal), on either end.
        let clear = 0.02 * (100.0_f64.powi(2) + 50.0_f64.powi(2) + 10.0_f64.powi(2)).sqrt();
        assert!((larger(&[BoxSide::YHigh]).1[1] - 50.0 - clear).abs() < 1e-9);
        assert!((larger(&[BoxSide::ZHigh]).1[2] - 10.0 - clear).abs() < 1e-9);
        // A side already further out than that does not move in.
        let far = FineBox::from_bounds([40.0, 20.0, -9.0], [60.0, 40.0, 6.0]);
        let low = larger_box(&far, &[BoxSide::ZLow].into_iter().collect(), part);
        assert!((low.bounds().0[2] + 9.0).abs() < 1e-9);
    }
}
