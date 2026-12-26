//! The error estimate in the Results tab: the "Estimated overall error" line that goes with
//! the plot, the plain-English hint "The mesh may be too coarse near the highlighted faces
//! (estimated error 12 %)." and the "Refine the mesh here" button. The rules and the
//! command are in [`crate::results::refine`]; this module only draws them.
//!
//! The estimate is a guide only: it changes no result, and the tooltips say so.

use egui::{Label, RichText, Ui};

use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::results::Plot;
use crate::results::refine::{self, GUIDE_NOTE};

/// The line under the plot name while the error estimate plot is shown: the overall error,
/// or the plain message when the run has no estimate. Nothing for other plots.
pub fn overall_line(app: &SimpleSimApp, ui: &mut Ui) {
    if app.results.plots().current() != Plot::ErrorEstimate {
        return;
    }
    match app.results.results().map(|r| r.error_estimate.as_ref()) {
        Some(Some(estimate)) => {
            ui.label(estimate.overall_line()).on_hover_text(GUIDE_NOTE);
        }
        Some(None) => {
            ui.label(refine::NO_ESTIMATE);
        }
        None => {}
    }
}

/// The hint and its button, when the rules say so for the current mode. Pointing at the hint
/// or the button draws its faces (edges in 2D) in the 3D view.
pub fn hint(app: &mut SimpleSimApp, ui: &mut Ui) {
    let mode = app.settings.mode;
    let Some(overall) = app
        .results
        .results()
        .and_then(|r| r.error_estimate.as_ref())
        .map(|e| e.overall_percent)
    else {
        return;
    };
    // An adaptive run has its own messages about the error, and refines by itself.
    let adaptive = app.results.results().is_some_and(|r| r.adaptive.is_some());
    if adaptive || !refine::shows_hint(mode, overall) {
        return;
    }
    let Some(hint) = app.results.refine_hint().cloned() else {
        return;
    };
    let Some(study) = app.results.results().map(|r| r.study) else {
        return;
    };
    let dark = app.settings.dark;
    let text = RichText::new(refine::hint_text(&hint)).color(attention_color(dark));
    let label = ui.add(Label::new(text)).on_hover_text(format!(
        "{GUIDE_NOTE} The error is a guess from how much the stress jumps between elements."
    ));
    let button = ui.button("Refine the mesh here").on_hover_text(format!(
        "Adds a finer mesh size near the highlighted faces. Run the study again to see \
             the effect. You can undo it. {GUIDE_NOTE}"
    ));
    let why =
        (app.doc.project().study(study)).and_then(|s| crate::fine::refusal(app.doc.project(), s));
    let closer = ui.add_enabled(why.is_none(), egui::Button::new(crate::fine::LOOK_CLOSER));
    let closer = match &why {
        Some(why) => closer.on_disabled_hover_text(why),
        None => closer.on_hover_text(
            "Makes a fine model round these faces, or round the worst place when they are \
             large: a small area with a much finer mesh.",
        ),
    };
    // The faces are tinted only while the pointer is on the hint or the button.
    if label.hovered() || button.hovered() || closer.hovered() {
        app.results.show_hint_faces(ui.ctx().cumulative_frame_nr());
        ui.ctx().request_repaint();
    }
    if closer.clicked() {
        let faces: Vec<_> = hint.faces.iter().map(|(_, f)| *f).collect();
        let worst = hint.worst.first().map(|w| w.centre);
        crate::fine::look_closer_hint(app, &faces, worst);
    }
    if button.clicked() {
        match refine::apply_refine(&mut app.doc, study, &hint) {
            Ok(note) => app.status_note = note,
            Err(problem) => app.status_note = problem,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::settings::UiMode;
    use simplesim_core::error_estimate::ErrorEstimate;
    use simplesim_core::ids::FaceId;
    use simplesim_core::run::{FeMesh, RunResults};
    use std::sync::Arc;

    /// One tetrahedron with one boundary face, and an estimate whose overall error is
    /// about `percent` %.
    fn results(percent: Option<f64>) -> RunResults {
        let mut mesh = FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [4.0, 0.0, 0.0],
                [0.0, 4.0, 0.0],
                [0.0, 0.0, 4.0],
            ],
            tets: vec![[0, 1, 2, 3]],
            ..Default::default()
        };
        mesh.face_tris.insert(FaceId(1), vec![[0, 1, 2]]);
        let share = percent.map(|p| (p / 100.0) * (p / 100.0));
        RunResults {
            adaptive: None,
            assembly: None,
            thin: None,
            error_estimate: share
                .map(|s| ErrorEstimate::from_energies(vec![s], vec![1.0 - s], vec![1.0])),
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: simplesim_core::Dimension::Solid3d,
            study: simplesim_core::StudyId(1),
            inputs_hash: String::new(),
            mesh: Arc::new(mesh),
            displacement: vec![[0.0; 3]; 4],
            stress: vec![],
            von_mises: vec![1.0; 4],
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    fn texts(app: &mut SimpleSimApp) -> String {
        let ctx = egui::Context::default();
        let mut out = String::new();
        for pass in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                overall_line(app, ui);
                hint(app, ui);
            });
            if pass == 1 {
                for clipped in &output.shapes {
                    if let egui::epaint::Shape::Text(t) = &clipped.shape {
                        out.push_str(t.galley.text());
                        out.push('\n');
                    }
                }
            }
            output.textures_delta.clear();
        }
        out
    }

    fn app(mode: UiMode, percent: Option<f64>) -> SimpleSimApp {
        let mut app = SimpleSimApp::with_settings(Default::default());
        app.settings.mode = mode;
        app.results.set_results(results(percent), &mut app.view);
        app
    }

    #[test]
    fn advanced_mode_shows_the_hint_above_the_target() {
        let mut high = app(UiMode::Advanced, Some(12.0));
        let text = texts(&mut high);
        assert!(
            text.contains(
                "The mesh may be too coarse near the highlighted faces (estimated error 12 %)."
            ),
            "{text}"
        );
        assert!(text.contains("Refine the mesh here"), "{text}");
        let mut mid = app(UiMode::Advanced, Some(7.0));
        assert!(texts(&mut mid).contains("estimated error 7 %"));
        let mut low = app(UiMode::Advanced, Some(3.0));
        assert!(!texts(&mut low).contains("too coarse"));
    }

    #[test]
    fn simple_mode_shows_the_hint_only_over_ten_percent() {
        let mut high = app(UiMode::Simple, Some(12.0));
        assert!(texts(&mut high).contains("too coarse"));
        let mut mid = app(UiMode::Simple, Some(7.0));
        assert!(!texts(&mut mid).contains("too coarse"));
    }

    #[test]
    fn no_hint_for_a_run_without_an_estimate() {
        let mut old = app(UiMode::Advanced, None);
        assert!(!texts(&mut old).contains("too coarse"));
    }

    #[test]
    fn the_plot_shows_the_overall_line_or_asks_for_a_new_run() {
        let mut with = app(UiMode::Advanced, Some(4.0));
        with.results.select(Plot::ErrorEstimate);
        assert!(texts(&mut with).contains("Estimated overall error: 4 %"));
        let mut old = app(UiMode::Advanced, None);
        old.results.select(Plot::ErrorEstimate);
        assert!(texts(&mut old).contains("Run again to see the error estimate."));
    }

    #[test]
    fn hovering_the_hint_marks_its_faces_to_be_drawn() {
        let mut app = app(UiMode::Advanced, Some(12.0));
        texts(&mut app);
        let hint = app.results.cached_refine_hint().unwrap().clone();
        assert_eq!(hint.faces, vec![(None, FaceId(1))]);
        assert!(!app.results.hint_faces_shown(10));
        app.results.show_hint_faces(10);
        assert!(app.results.hint_faces_shown(10) && app.results.hint_faces_shown(11));
        assert!(!app.results.hint_faces_shown(12));
        let shape = crate::results::refine::highlight_shape(app.results.results().unwrap(), &hint);
        assert_eq!(shape.triangles, vec![[0, 1, 2]]);
        assert!(shape.segments.is_empty());
    }
}
