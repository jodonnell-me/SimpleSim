//! The small note at the bottom of the 3D view after "Ask AI about this" (and for new
//! suggestions): the first line in bold, the rest smaller. One function, called once per
//! frame; it removes the note after a few seconds. It never takes the focus.

use std::time::Duration;

use egui::{Align2, Area, Color32, Context, Frame, Id, Order, RichText, vec2};

use crate::app::SimpleSimApp;

/// How long a note stays (seconds).
pub const SHOW_SECONDS: f32 = 4.0;

/// Draws the note in `app.agent.toast`, if there is one, and drops it when it is old.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    let Some(toast) = &app.agent.toast else {
        return;
    };
    let age = toast.since.elapsed();
    if age >= Duration::from_secs_f32(SHOW_SECONDS) {
        app.agent.toast = None;
        return;
    }
    let text = toast.text.clone();
    let (title, rest) = match text.split_once('\n') {
        Some((a, b)) => (a, Some(b)),
        None => (text.as_str(), None),
    };
    Area::new(Id::unique("agent_toast"))
        .order(Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -64.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(Color32::from_rgb(0x30, 0x32, 0x3c))
                .corner_radius(0)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(title)
                            .strong()
                            .color(Color32::from_rgb(0xf4, 0xf4, 0xf6)),
                    );
                    if let Some(rest) = rest {
                        ui.label(
                            RichText::new(rest)
                                .small()
                                .color(Color32::from_rgb(0xb4, 0xc8, 0xf0)),
                        );
                    }
                });
        });
    ctx.request_repaint_after(Duration::from_millis(250));
}
