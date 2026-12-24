//! The Results tab for a study with shells or beams (0.9.6, issue #372): the warnings of the
//! run, the side of the sheets and the graphs along beams.

use egui::{CollapsingHeader, ComboBox, RichText, Ui};
use egui_phosphor::regular as icons;

use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::results::thin_draw::{SideShown, has_sides};
use crate::settings::UiMode;

/// The label of the list of sides.
pub const SIDE_LABEL: &str = "Side of the sheets:";
/// The button that opens the graphs.
pub const GRAPHS_BUTTON: &str = "Graphs along a beam\u{2026}";

/// Whether a note of the run is shown in this mode: Simple mode leaves out the notes about
/// shells and beams that are not among its warnings (docs/UI.md, 0.9.6).
pub fn note_shown(app: &SimpleSimApp, note: &str) -> bool {
    if app.settings.mode == UiMode::Advanced {
        return true;
    }
    let Some(thin) = app.results.results().and_then(|r| r.thin.as_deref()) else {
        return true;
    };
    !thin.notes.iter().any(|n| n == note) || thin.simple_mode_warnings().contains(&note)
}

/// The list of sides (Advanced), the warnings and the button of the graphs. Nothing for
/// solids only.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(results) = app.results.shared_results() else {
        return;
    };
    let Some(thin) = results.thin.as_deref() else {
        return;
    };
    let advanced = app.settings.mode == UiMode::Advanced;
    let plot = app.results.plots().current();
    if advanced && app.results.has_sheets() && has_sides(plot) {
        let mut side = app.results.side();
        ui.horizontal(|ui| {
            ui.label(SIDE_LABEL);
            ComboBox::from_id_salt("results_side")
                .selected_text(side.label())
                .show_ui(ui, |ui| {
                    for s in SideShown::ALL {
                        ui.selectable_value(&mut side, s, s.label());
                    }
                });
        });
        app.results.set_side(side);
    }
    for warning in thin.simple_mode_warnings() {
        ui.label(
            RichText::new(format!("{} {warning}", icons::WARNING))
                .color(attention_color(app.settings.dark)),
        );
    }
    if advanced && !thin.notes.is_empty() {
        CollapsingHeader::new(format!("All warnings and notes ({})", thin.notes.len()))
            .id_salt("results_thin_notes")
            .default_open(false)
            .show(ui, |ui| {
                for note in &thin.notes {
                    ui.label(format!("\u{2022} {note}"));
                }
            });
    }
    if advanced && !thin.frames.is_empty() && ui.button(GRAPHS_BUTTON).clicked() {
        app.beam_graphs.open = true;
    }
}

/// The line that goes with the warnings when the display units changed after the run. Nothing
/// otherwise.
pub fn units_line(app: &SimpleSimApp, ui: &mut Ui) {
    let now = app.doc.project().display_units;
    if let Some(line) = app.results.results().and_then(|r| r.units_note(now)) {
        ui.label(RichText::new(line).weak());
    }
}
