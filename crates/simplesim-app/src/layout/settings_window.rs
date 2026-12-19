//! The Settings window (quick-access gear): choices that are kept for the person, not for
//! the project. For now: "Show tooltips".

use egui::{Context, Window};

use crate::app::SimpleSimApp;

/// Text of the tooltips switch.
pub const SHOW_TOOLTIPS: &str = "Show tooltips";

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
        });
    if !open {
        app.settings_open = false;
    }
}
