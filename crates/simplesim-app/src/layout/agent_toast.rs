//! The small dark note that tells the user about new AI suggestions while the Agent tab
//! is closed. It never opens anything and never takes the keyboard focus; clicking it
//! opens the Agent tab.

use egui::{Align2, Color32, Context, Frame, Margin, RichText, Sense, Ui};

use crate::agent::Toast;
use crate::app::{RightTab, SimpleSimApp};

/// Width of the box (points).
pub const WIDTH: f32 = 230.0;

/// The box itself: a headline and "Open the Agent tab". True if it was clicked.
pub fn contents(ui: &mut Ui, toast: &Toast) -> bool {
    let response = Frame::NONE
        .fill(Color32::from_rgb(48, 49, 62))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(WIDTH - 20.0);
            // A second line in the text replaces "Open the Agent tab" ("Ask AI about this").
            let (head, note) = toast
                .text
                .split_once('\n')
                .unwrap_or((toast.text.as_str(), "Open the Agent tab"));
            ui.label(
                RichText::new(head)
                    .strong()
                    .color(Color32::from_rgb(245, 245, 250)),
            );
            ui.label(RichText::new(note).color(Color32::from_rgb(170, 190, 255)));
        })
        .response
        .interact(Sense::click());
    response.clicked()
}

/// Shows the toast at the bottom right of `anchor` (the right panel's rectangle), if one is
/// up. A click opens the Agent tab.
pub fn show(app: &mut SimpleSimApp, ctx: &Context, anchor: egui::Rect) {
    let Some(toast) = app.agent.toast.clone() else {
        return;
    };
    let clicked = egui::Area::new(egui::Id::unique("agent_toast"))
        .order(egui::Order::Foreground)
        .interactable(true)
        .fixed_pos(anchor.right_bottom() - egui::vec2(12.0, 12.0))
        .pivot(Align2::RIGHT_BOTTOM)
        .show(ctx, |ui| contents(ui, &toast))
        .inner;
    if clicked {
        app.right_tab = RightTab::Agent;
        app.agent.toast = None;
    }
    // The toast goes away by itself.
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
}
