//! The Settings window (quick-access gear): choices that are kept for the person, not for
//! the project. Two tabs: "General" ("Show tooltips", "Smooth view changes") and "Keys and mouse"
//! (`layout::keys_tab`).

use egui::{Context, Id, Window};

use crate::app::SimpleSimApp;

/// Text of the tooltips switch.
pub const SHOW_TOOLTIPS: &str = "Show tooltips";
/// Text of the smooth view changes switch.
pub const SMOOTH_VIEW_CHANGES: &str = "Smooth view changes";
/// Name of the first tab.
pub const GENERAL_TAB: &str = "General";
/// Name of the keys tab.
pub const KEYS_TAB: &str = "Keys and mouse";

/// The tabs of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    General,
    Keys,
}

/// Makes the window show the "Keys and mouse" tab (for the screenshot hook).
pub(crate) fn select_keys_tab(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("simplesim_settings_tab"), Tab::Keys));
}

/// True while the "Keys and mouse" tab is on screen (a key button may wait for a key only
/// then).
pub(crate) fn keys_tab_visible(app: &SimpleSimApp, ctx: &Context) -> bool {
    let tab = ctx
        .data(|d| d.get_temp::<Tab>(Id::unique("simplesim_settings_tab")))
        .unwrap_or_default();
    app.settings_open && tab == Tab::Keys
}

/// Draws the window while `app.settings_open` is true.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.settings_open {
        return;
    }
    let tab_id = Id::unique("simplesim_settings_tab");
    let mut tab = ctx.data(|d| d.get_temp::<Tab>(tab_id)).unwrap_or_default();
    let height = (ctx.content_rect().height() - 60.0).clamp(240.0, 640.0);
    let mut open = true;
    Window::new("Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(640.0, height))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut tab, Tab::General, GENERAL_TAB);
                ui.selectable_value(&mut tab, Tab::Keys, KEYS_TAB);
            });
            ui.separator();
            match tab {
                Tab::General => general(app, ui),
                Tab::Keys => crate::layout::keys_tab::show(ui, &mut app.settings.bindings),
            }
        });
    ctx.data_mut(|d| d.insert_temp(tab_id, tab));
    if !open {
        app.settings_open = false;
    }
}

fn general(app: &mut SimpleSimApp, ui: &mut egui::Ui) {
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
}
