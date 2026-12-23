//! A fine model in the 3D view (0.9.5): the switch "Fine area" / "Full part", the grey part
//! round the fine area, the warning colour on the cut faces of a failed check, and what the
//! camera does when what is shown changes.
//!
//! "Fine area" shows the fine model's results with the whole part round them in see-through
//! grey. "Full part" shows the run of the full study that drove the fine model; for a study
//! set to draft that is the kept high-quality run, never the study's own results.

use std::collections::BTreeSet;
use std::sync::Arc;

use egui::{Color32, RichText, Ui, vec2};
use simplesim_core::{FaceId, FineModelId};
use simplesim_solver::FullRunKind;

use super::StoredFine;
use crate::app::SimpleSimApp;
use crate::results::Freshness;
use crate::view3d::context::MARK;
use crate::view3d::iso::IsoMode;

/// The switch's two choices.
pub const FINE_AREA: &str = "Fine area";
/// See [`FINE_AREA`].
pub const FULL_PART: &str = "Full part";
/// Beside the colour of a failed cut face.
pub const MARK_LABEL: &str = "Cut check failed here";
/// Over the full run of a study set to draft: it is not what the study's results are.
pub const HIGH_QUALITY_RUN: &str = "Full run at high quality, made for this fine model. \
     These are not the results of the study, which is set to draft.";

/// What is on screen, as far as the camera cares: the fine model, "Full part", and whether
/// its results may be shown.
pub(crate) type ViewKey = Option<(FineModelId, bool, bool)>;

/// The colour of a failed cut face, for text and swatches.
pub fn mark_color() -> Color32 {
    let [r, g, b] = MARK.map(|c| (c * 255.0).round() as u8);
    Color32::from_rgb(r, g, b)
}

/// The fine model on screen and its results, when they are current.
fn current(app: &SimpleSimApp) -> Option<(FineModelId, &StoredFine)> {
    let id = app.results.fine_model()?;
    app.fine.current(app.doc.project(), id).map(|r| (id, r))
}

/// The cut faces of the shown fine area that are above the limit, to be painted.
fn failing_faces(app: &SimpleSimApp) -> BTreeSet<FaceId> {
    let Some((id, stored)) = current(app) else {
        return BTreeSet::new();
    };
    // An iso or clip view draws a mesh of its own, whose face numbers mean other things.
    if app.results.fine_area().is_none() || app.view.iso().mode != IsoMode::Off {
        return BTreeSet::new();
    }
    let Some((_, model)) = app.doc.project().fine_model(id) else {
        return BTreeSet::new();
    };
    let failing = stored.outcome.cut_check.failing(model);
    failing.map(|f| f.face).collect()
}

/// Once per frame, after the results panel has set up the view: the grey part, the painted
/// faces, and the camera.
pub(crate) fn after_sync(app: &mut SimpleSimApp) {
    super::side::drop_if_stale(app);
    let fresh = app.results.freshness() == Freshness::Current;
    let shows = app.view.showing_results();
    let grey = current(app)
        .filter(|_| shows && app.results.fine_area().is_some())
        .and_then(|(_, stored)| stored.full.clone());
    let same = match (&grey, &app.view.context) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    };
    if !same {
        app.view.context = grey;
    }
    let marked = if shows {
        failing_faces(app)
    } else {
        BTreeSet::new()
    };
    app.view.marked_faces = marked;

    if app.fine.fit_part && !shows {
        app.fine.fit_part = false;
        app.view.glide_to_fit();
    }

    // From the part to the small area and back, and when results go out of date and the
    // plain part takes their place: bring what is shown into view.
    let key = app
        .results
        .fine_model()
        .map(|id| (id, app.results.fine_area().is_none(), fresh));
    if key != app.fine.view_key {
        app.fine.view_key = key;
        if !crate::editors::is_open(app) {
            app.view.glide_to_fit();
        }
    }
}

/// The switch "Fine area" / "Full part". Returns true when it was clicked.
pub fn switch(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(id) = app.results.fine_model() else {
        return;
    };
    let has_full = app.fine.results(id).is_some_and(|r| r.full.is_some());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let full = app.fine.full_part;
        let button = |ui: &mut Ui, on: bool, text: &str, hover: &str, enabled: bool| {
            let button = egui::Button::new(text).selected(on);
            ui.add_enabled(enabled, button)
                .on_hover_text(hover)
                .clicked()
        };
        if button(
            ui,
            !full,
            FINE_AREA,
            "The fine model's results, with the rest of the part in grey.",
            true,
        ) {
            app.fine.full_part = false;
        }
        if button(
            ui,
            full,
            FULL_PART,
            "The results of the run of the full study that moved the cut faces.",
            has_full,
        ) {
            app.fine.full_part = true;
        }
    });
}

/// The line that says whose results "Full part" shows.
pub fn full_part_note(app: &SimpleSimApp) -> Option<&'static str> {
    let id = app.results.fine_model()?;
    if app.results.fine_area().is_some() {
        return None;
    }
    Some(match app.fine.results(id)?.full_run {
        FullRunKind::HighQuality => HIGH_QUALITY_RUN,
        FullRunKind::Own => "The run of the full study that moved the cut faces.",
    })
}

/// The lines under the part information at the top left of the 3D view: what is shown, the
/// switch, and what the warning colour means.
pub(crate) fn info(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some((_, f)) = (app.results.fine_model()).and_then(|id| app.doc.project().fine_model(id))
    else {
        return;
    };
    // While an editor is open the view shows the plain part.
    if crate::editors::is_open(app) {
        return;
    }
    let name = f.name.clone();
    // Out of date: the view shows the plain part, so nothing to say "Showing" or to switch.
    if app.results.freshness() != Freshness::Current {
        ui.label(RichText::new(format!("{name}: out of date")).strong());
        return;
    }
    let what = if app.results.fine_area().is_some() {
        format!("Showing: {name}")
    } else {
        let draft = current(app).is_some_and(|(_, r)| r.full_run == FullRunKind::HighQuality);
        if draft {
            "Showing: full run at high quality".into()
        } else {
            "Showing: full run of the study".into()
        }
    };
    ui.label(RichText::new(what).strong());
    switch(app, ui);
    if !app.view.marked_faces.is_empty() {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 0.0, mark_color());
            ui.label(RichText::new(MARK_LABEL).strong());
        });
    }
}
