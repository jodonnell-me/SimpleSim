//! The progress strip at the bottom. While a run goes it shows the stage, a percentage
//! bar, the elapsed time, the mesh counts and Cancel. Otherwise the latest note, or why
//! the last run failed (in red).

use egui::{Button, ProgressBar, RichText, Ui};

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::run::{RunStatus, elapsed_text};

/// Draws the strip.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let dark = app.settings.dark;
    if app.run.is_running() {
        show_running(app, ui);
        return;
    }
    match app.run.status.clone() {
        RunStatus::Failed(message) => {
            ui.label(RichText::new(message).color(failure_color(dark)).strong());
        }
        RunStatus::Cancelled => {
            ui.label("Run cancelled");
        }
        RunStatus::Idle | RunStatus::Running | RunStatus::Done => {
            ui.label(&app.status_note);
        }
    }
}

/// The strip while a run goes: stage, bar, time, counts and Cancel.
fn show_running(app: &mut SimpleSimApp, ui: &mut Ui) {
    let progress = app.run.progress();
    let elapsed = app.run.elapsed().map(elapsed_text).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(RichText::new(progress.stage.label()).strong());
        ui.add(
            ProgressBar::new(progress.fraction as f32)
                .desired_width(180.0)
                .show_percentage(),
        );
        ui.label(elapsed);
        let mut counts = Vec::new();
        if let Some(n) = progress.nodes {
            counts.push(format!("Nodes {n}"));
        }
        if let Some(n) = progress.elements {
            counts.push(format!("Elements {n}"));
        }
        if let Some(n) = progress.equations {
            counts.push(format!("Equations {n}"));
        }
        if !counts.is_empty() {
            ui.label(counts.join(" · "));
        }
        if ui
            .add(Button::new("Cancel"))
            .on_hover_text("Stop the run. Results from before are kept.")
            .clicked()
        {
            app.pending_action = Some(Action::Stop);
        }
    });
}

/// Red for failures, brighter on dark backgrounds.
fn failure_color(dark: bool) -> egui::Color32 {
    if dark {
        egui::Color32::from_rgb(255, 120, 120)
    } else {
        egui::Color32::from_rgb(180, 30, 30)
    }
}
