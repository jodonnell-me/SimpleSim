//! The Settings window (quick-access gear): choices that are kept for the person, not for
//! the project: "Show tooltips" and "Smooth view changes".

use egui::{Context, Window};

use crate::app::SimpleSimApp;

/// Text of the tooltips switch.
pub const SHOW_TOOLTIPS: &str = "Show tooltips";

/// Text of the smooth view changes switch.
pub const SMOOTH_VIEW_CHANGES: &str = "Smooth view changes";

/// Draws the window while `app.settings_open` is true.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.settings_open {
        return;
    }
    let mut open = true;
    Window::new("Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.checkbox(&mut app.settings.show_tooltips, SHOW_TOOLTIPS);
            ui.label(
                egui::RichText::new(
                    "A tooltip is the short text that appears when the pointer rests on a \
                     button. F1 over a button still opens its help page.",
                )
                .weak()
                .size(11.0),
            );
            ui.add_space(6.0);
            ui.checkbox(&mut app.settings.smooth_view_changes, SMOOTH_VIEW_CHANGES);
            ui.label(
                egui::RichText::new(
                    "The view turns and zooms to a new view in about a third of a second \
                     (view cube, Ctrl+1 to Ctrl+7, F). Off: it jumps there at once.",
                )
                .weak()
                .size(11.0),
            );
        });
    if !open {
        app.settings_open = false;
    }
}
