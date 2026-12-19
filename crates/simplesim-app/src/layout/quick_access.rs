//! The quick-access row: home, new, open, save, undo, redo, settings, the file name,
//! the search box, and the Dark and Simple/Advanced switches.

use egui::{Align, Button, Layout, RichText, TextEdit, Ui};
use egui_phosphor::regular as icons;

use crate::app::SimpleSimApp;
use crate::layout::COMING_LATER;
use crate::settings::UiMode;
use crate::ui_help::{self, ids};

/// Width kept free on the right for Search, Dark and Simple/Advanced.
const RIGHT_GROUP_WIDTH: f32 = 430.0;

/// Draws the quick-access row on one line: icons on the left, the title in the middle,
/// Search, Dark and Simple/Advanced right-aligned.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        greyed(ui, icons::HOUSE, "Home", ids::QA_HOME);
        if icon(ui, icons::FILE_PLUS, ids::QA_NEW, None, true) {
            app.request_new();
        }
        if icon(ui, icons::FOLDER_OPEN, ids::QA_OPEN, None, true) {
            app.request_open();
        }
        if icon(ui, icons::FLOPPY_DISK, ids::QA_SAVE, None, true) {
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
            ids::QA_UNDO,
            Some(&undo_text),
            app.doc.can_undo(),
        ) {
            app.undo();
        }
        let redo_text = match app.doc.redo_description() {
            Some(d) => format!("Redo: {d} (Ctrl+Y)"),
            None => "Redo (Ctrl+Y)".to_owned(),
        };
        if icon(
            ui,
            icons::ARROW_CLOCKWISE,
            ids::QA_REDO,
            Some(&redo_text),
            app.doc.can_redo(),
        ) {
            app.redo();
        }
        if icon(ui, icons::GEAR, ids::QA_SETTINGS, None, true) {
            app.settings_open = !app.settings_open;
        }
        if icon(ui, icons::QUESTION, ids::QA_HELP, None, true) {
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
            let r = ui.selectable_value(mode, UiMode::Advanced, "Advanced");
            ui_help::meta(ui, r, ids::QA_ADVANCED);
            let r = ui.selectable_value(mode, UiMode::Simple, "Simple");
            ui_help::meta(ui, r, ids::QA_SIMPLE);
            ui.separator();
            let r = ui.toggle_value(&mut app.settings.dark, "Dark");
            ui_help::meta(ui, r, ids::QA_DARK);
            ui.separator();
            let mut search = String::new();
            let r = ui.add_enabled(
                false,
                TextEdit::singleline(&mut search)
                    .hint_text("Search (S)")
                    .desired_width(160.0),
            );
            ui_help::meta(ui, r, ids::QA_SEARCH).on_disabled_hover_text(COMING_LATER);
        });
    });
}

/// A toolbar icon button with a tooltip (`text` replaces the table's when the tooltip
/// depends on the state). Returns true when clicked.
fn icon(ui: &mut Ui, glyph: &str, id: ui_help::UiId, text: Option<&str>, enabled: bool) -> bool {
    let response = ui.add_enabled(enabled, Button::new(RichText::new(glyph).size(16.0)));
    ui_help::meta_text(ui, response, id, text).clicked()
}

/// An icon button that is not available yet.
fn greyed(ui: &mut Ui, glyph: &str, name: &str, id: ui_help::UiId) {
    let response = ui.add_enabled(false, Button::new(RichText::new(glyph).size(16.0)));
    ui_help::meta(ui, response, id).on_disabled_hover_text(format!("{name}: {COMING_LATER}"));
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
    let hint = "Export results as VTU, CSV or PNG files.";
    let response = ui_help::meta_text(ui, response.inner, ids::QA_EXPORT, Some(hint));
    if !can {
        response.on_disabled_hover_text("Export results: run the study first");
    }
}
