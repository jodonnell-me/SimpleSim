//! The progress strip at the bottom: "Ready", or the latest note (for example "Import
//! part is not connected yet"). The solver progress bar arrives with the run feature.

use egui::Ui;

use crate::app::SimpleSimApp;

/// Draws the one-line status.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(&app.status_note);
    });
}
