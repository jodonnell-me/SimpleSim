//! The quick-access row: home, new, open, save, undo, redo, settings, the file name,
//! the search box, and the Dark and Simple/Advanced switches.

use egui::{Align, Button, Layout, RichText, TextEdit, Ui};
use egui_phosphor::regular as icons;

use crate::app::SimpleSimApp;
use crate::layout::COMING_LATER;
use crate::settings::UiMode;

/// Width kept free on the right for Search, Dark and Simple/Advanced.
const RIGHT_GROUP_WIDTH: f32 = 430.0;

/// Draws the quick-access row on one line: icons on the left, the title in the middle,
/// Search, Dark and Simple/Advanced right-aligned.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if icon(ui, icons::HOUSE, "Home: the Start page", true) {
            app.toggle_start_page();
        }
        if icon(ui, icons::FILE_PLUS, "New project (Ctrl+N)", true) {
            app.request_new();
        }
        if icon(ui, icons::FOLDER_OPEN, "Open project (Ctrl+O)", true) {
            app.request_open();
        }
        if icon(ui, icons::FLOPPY_DISK, "Save (Ctrl+S)", true) {
            app.save();
        }
        export_menu(app, ui);
        let undo_text = match app.doc.undo_description() {
            Some(d) => format!("Undo: {d} (Ctrl+Z)"),
            None => "Undo (Ctrl+Z)".to_owned(),
        };
        if icon(
            ui,
            icons::ARROW_COUNTER_CLOCKWISE,
            &undo_text,
            app.doc.can_undo(),
        ) {
            app.undo();
        }
        let redo_text = match app.doc.redo_description() {
            Some(d) => format!("Redo: {d} (Ctrl+Y)"),
            None => "Redo (Ctrl+Y)".to_owned(),
        };
        if icon(ui, icons::ARROW_CLOCKWISE, &redo_text, app.doc.can_redo()) {
            app.redo();
        }
        greyed(ui, icons::GEAR, "Settings");
        if icon(ui, icons::QUESTION, "Help (F1)", true) {
            app.open_help(crate::help::FIRST_PAGE);
        }

        // Title in the space between the icons and the right-hand group.
        let middle = (ui.available_width() - RIGHT_GROUP_WIDTH).max(0.0);
        ui.allocate_ui_with_layout(
            egui::vec2(middle, ui.available_height().max(24.0)),
            Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.label(RichText::new(app.doc.title()).strong());
            },
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mode = &mut app.settings.mode;
            ui.selectable_value(mode, UiMode::Advanced, "Advanced");
            ui.selectable_value(mode, UiMode::Simple, "Simple");
            ui.separator();
            ui.toggle_value(&mut app.settings.dark, "Dark");
            ui.separator();
            let mut search = String::new();
            ui.add_enabled(
                false,
                TextEdit::singleline(&mut search)
                    .hint_text("Search (S)")
                    .desired_width(160.0),
            )
            .on_disabled_hover_text(COMING_LATER);
        });
    });
}

/// A toolbar icon button with a tooltip. Returns true when clicked.
fn icon(ui: &mut Ui, glyph: &str, tooltip: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(enabled, Button::new(RichText::new(glyph).size(16.0)));
    response.on_hover_text(tooltip).clicked()
}

/// An icon button that is not available yet.
fn greyed(ui: &mut Ui, glyph: &str, name: &str) {
    ui.add_enabled(false, Button::new(RichText::new(glyph).size(16.0)))
        .on_disabled_hover_text(format!("{name}: {COMING_LATER}"));
}

/// The Export button: a menu of VTU, CSV and PNG. Greyed until there are results.
fn export_menu(app: &mut SimpleSimApp, ui: &mut Ui) {
    let can = app.can_export();
    let ctx = ui.ctx().clone();
    let response = ui.add_enabled_ui(can, |ui| {
        ui.menu_button(RichText::new(icons::EXPORT).size(16.0), |ui| {
            for kind in crate::export::ExportKind::ALL {
                if ui.button(kind.label()).clicked() {
                    ui.close();
                    app.export_results(&ctx, kind);
                }
            }
        })
        .response
    });
    let hint = if can {
        "Export results (VTU, CSV, PNG)"
    } else {
        "Export results: run the study first"
    };
    response.inner.on_hover_text(hint);
}
