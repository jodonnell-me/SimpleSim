//! The small Iso / clip panel over the 3D view: show only where the plotted value is at or
//! above (≥) or at or below (≤) a level, or draw the iso-surface at the level. A view
//! setting for this session: nothing here is a command and nothing is saved.
//!
//! The colour bar, the probe and the range of the slider are those of the whole result.
//! The clip keeps an element when any of its nodes meets the test, so a kept element may
//! also hold values on the other side of the level; the text says so.

use egui::{Align2, Area, Context, DragValue, Frame, Id, Order, Rect, Slider, vec2};

use crate::app::SimpleSimApp;
use crate::results::plots::value_text;
use crate::view3d::iso::{IsoMode, IsoState};

/// The choices, in the order the panel lists them.
const CHOICES: [(IsoMode, &str, &str); 3] = [
    (
        IsoMode::AtOrAbove,
        "At or above the level (≥)",
        "Shows the elements that have a node at or above the level",
    ),
    (
        IsoMode::AtOrBelow,
        "At or below the level (≤)",
        "Shows the elements that have a node at or below the level",
    ),
    (
        IsoMode::Surface,
        "Iso surface at the level",
        "Draws the surface where the value equals the level (3D studies)",
    ),
];

/// Opens the panel with a first choice, or closes it and shows everything again.
pub fn toggle(app: &mut SimpleSimApp) {
    if app.view.iso_open {
        close(app);
        return;
    }
    app.view.iso_open = true;
    let range = app.view.results().map(|r| r.range);
    let level = range.map_or(0.0, |r| 0.5 * (r[0] + r[1]));
    app.view.set_iso(IsoState {
        mode: IsoMode::AtOrAbove,
        level,
    });
}

/// Closes the panel and shows everything again.
pub fn close(app: &mut SimpleSimApp) {
    app.view.iso_open = false;
    app.view.set_iso(IsoState::default());
}

/// Draws the panel in the top right corner of `area` while it is open.
pub fn show(app: &mut SimpleSimApp, ctx: &Context, area: Rect) {
    if !app.view.iso_open {
        return;
    }
    let below_section = if app.view.section_on { 190.0 } else { 0.0 };
    let plot = app.results.plots().current();
    let two_d = app.results.dimension().is_some_and(|d| d.is_2d());
    Area::new(Id::unique("iso_panel"))
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(area.right_top() + vec2(-12.0, 12.0 + below_section))
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(270.0);
                ui.strong("Iso / clip");
                let Some(range) = app.view.results().map(|r| r.range) else {
                    ui.label("Available once there are results.");
                    if ui.button("Turn off").clicked() {
                        close(app);
                    }
                    return;
                };
                let mut state = app.view.iso();
                for (mode, label, hint) in CHOICES {
                    let usable = !(mode == IsoMode::Surface && two_d);
                    ui.add_enabled_ui(usable, |ui| {
                        let r = ui
                            .radio_value(&mut state.mode, mode, label)
                            .on_hover_text(hint);
                        if !usable {
                            r.on_disabled_hover_text("3D studies only. Use ≥ or ≤ here.");
                        }
                    });
                }
                let (lo, hi) = (range[0].min(range[1]), range[0].max(range[1]));
                state.level = state.level.clamp(lo, hi);
                ui.label(format!("Level ({})", value_text(plot, state.level)));
                ui.add(
                    Slider::new(&mut state.level, lo..=hi)
                        .trailing_fill(true)
                        .show_value(false),
                )
                .on_hover_text("Drag over the colour-bar range");
                ui.horizontal(|ui| {
                    ui.label("Type a level");
                    ui.add(DragValue::new(&mut state.level).speed((hi - lo).abs() * 0.005));
                });
                match app.view.iso_problem.clone() {
                    Some(problem) => {
                        ui.label(egui::RichText::new(problem).color(ui.visuals().warn_fg_color));
                    }
                    None => {
                        let text = match (state.mode, app.view.iso_overlay.as_ref()) {
                            (IsoMode::Surface, _) => "The iso surface is drawn on the original \
                                shape (not the deformed one). The part is shown as an outline."
                                .to_owned(),
                            (_, Some(o)) => format!(
                                "{} of {} elements shown. An element is shown when any of its \
                                 nodes meets the test, so it can also hold values on the other \
                                 side of the level. The rest of the part is the light ghost.",
                                o.kept, o.total
                            ),
                            _ => String::new(),
                        };
                        ui.label(egui::RichText::new(text).weak());
                    }
                }
                ui.label(
                    egui::RichText::new("The colour bar and the probe still use the whole result.")
                        .weak(),
                );
                if state != app.view.iso() {
                    app.view.set_iso(state);
                }
                if ui.button("Turn off").clicked() {
                    close(app);
                }
            });
        });
}
