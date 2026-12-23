//! "Side by side": the compare view with two panes, the full run and the fine model's area,
//! the same place with one colour scale and one camera (`compare::CompareState::enter_fine`).

use std::sync::Arc;

use simplesim_core::FineModelId;
use simplesim_solver::FullRunKind;

use crate::app::SimpleSimApp;
use crate::compare::{DesignRun, FinePair, synthetic_study};

/// The title of the full run's pane.
pub const FULL_PANE: &str = "Full run, in the area";
/// The same for a study set to draft, whose own results these are not.
pub const HIGH_QUALITY_PANE: &str = "Full run at high quality, in the area";
/// The title of the fine model's pane.
pub const FINE_PANE: &str = "Fine model";
/// The status line when the view closes because its results no longer hold.
pub const CLOSED_STALE: &str = "Side by side was closed: the fine model is out of date or gone.";

/// Opens the two panes for a fine model with current results.
pub fn open(app: &mut SimpleSimApp, id: FineModelId) {
    let project = app.doc.project();
    let (Some((_, model)), Some(stored)) = (project.fine_model(id), app.fine.current(project, id))
    else {
        return;
    };
    let Some(full) = stored.full.clone() else {
        return;
    };
    let (lo, hi) = model.area.bounds();
    let full_name = match stored.full_run {
        FullRunKind::Own => FULL_PANE,
        FullRunKind::HighQuality => HIGH_QUALITY_PANE,
    };
    let runs = vec![
        DesignRun {
            id: synthetic_study(0),
            label: full_name.into(),
            results: full,
        },
        DesignRun {
            id: synthetic_study(1),
            label: FINE_PANE.into(),
            results: Arc::clone(&stored.results),
        },
    ];
    let pair = FinePair {
        model: id,
        name: model.name.clone(),
        inputs_hash: stored.results.inputs_hash.clone(),
        area: (lo, hi),
    };
    let plot = app.results.plots().current();
    app.compare.enter_fine(pair, runs, plot, app.view.camera);
    app.status_note = "The full run and the fine area side by side. Esc leaves.".into();
}

/// Leaves side by side when its results are no longer those of the fine model as it is now,
/// or its study is not the active one any more.
pub(crate) fn drop_if_stale(app: &mut SimpleSimApp) {
    let Some(pair) = app.compare.fine_pair() else {
        return;
    };
    let project = app.doc.project();
    let current = (app.fine.current(project, pair.model))
        .is_some_and(|r| r.results.inputs_hash == pair.inputs_hash);
    let study = project.fine_model(pair.model).map(|(s, _)| s.id);
    if current && study == app.doc.active_study().map(|s| s.id) {
        return;
    }
    app.compare.leave();
    app.status_note = CLOSED_STALE.into();
}
