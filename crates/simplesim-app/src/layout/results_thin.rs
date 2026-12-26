//! The Results tab for a study with shells or beams (0.9.6, issue #372): the warnings of the
//! run, the side of the sheets and the graphs along beams.

use egui::{CollapsingHeader, ComboBox, RichText, ScrollArea, Ui};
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

/// Height of the box of the warnings (points): the first one can be read, and the plot list
/// stays in reach however many there are.
const WARNINGS_HEIGHT: f32 = 120.0;

/// The header of the warnings.
pub fn warnings_title(count: usize) -> String {
    match count {
        1 => "1 warning".to_string(),
        n => format!("{n} warnings"),
    }
}

/// The list of sides (Advanced only), under the plot's name. Nothing for solids only.
pub fn side_list(app: &mut SimpleSimApp, ui: &mut Ui) {
    let plot = app.results.plots().current();
    if app.settings.mode != UiMode::Advanced || !app.results.has_sheets() || !has_sides(plot) {
        return;
    }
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

/// The warnings, all notes (Advanced) and the button of the graphs, under the highest and
/// lowest value. Nothing for solids only.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(results) = app.results.shared_results() else {
        return;
    };
    let Some(thin) = results.thin.as_deref() else {
        return;
    };
    let advanced = app.settings.mode == UiMode::Advanced;
    let warnings = thin.simple_mode_warnings();
    if !warnings.is_empty() {
        let color = attention_color(app.settings.dark);
        let title = warnings_title(warnings.len());
        CollapsingHeader::new(
            RichText::new(format!("{} {title}", icons::WARNING))
                .color(color)
                .strong(),
        )
        .id_salt("results_thin_warnings")
        .default_open(true)
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("results_thin_warnings_scroll")
                .max_height(WARNINGS_HEIGHT)
                .show(ui, |ui| {
                    for warning in warnings {
                        ui.label(RichText::new(warning).color(color));
                    }
                });
        });
    }
    // Under the box, not in it: always in sight when it applies.
    units_line(app, ui);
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
