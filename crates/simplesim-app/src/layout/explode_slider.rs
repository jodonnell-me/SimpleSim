//! The exploded view slider (0.9.4), at the bottom of the 3D view while the study has
//! several parts. It moves the parts apart on screen only: the project, the results and
//! the parts' places do not change.

use egui::{Align2, Area, Context, Frame, Id, Rect, Slider, vec2};

use crate::app::SimpleSimApp;

/// Draws the slider over `area`.
pub fn show(app: &mut SimpleSimApp, ctx: &Context, area: Rect) {
    let several = app.view.assembly.as_ref().is_some_and(|s| s.all.len() > 1)
        // Results of several parts move apart with them.
        || (app.view.showing_results()
            && app.results.results().is_some_and(|r| r.mesh.parts.len() > 1));
    if !several || app.view.measure.is_some() || app.setup.choose_bodies.is_some() {
        return;
    }
    Area::new(Id::unique("explode_slider"))
        .order(super::VIEW_OVERLAY_ORDER)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(area.center_bottom() - vec2(0.0, 28.0))
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Exploded view");
                    ui.add(
                        Slider::new(&mut app.view.parts_view.explode, 0.0..=1.0).show_value(false),
                    )
                    .on_hover_text(
                        "Moves the parts away from each other on screen. \
                         Their places and the results do not change.",
                    );
                });
            });
        });
}
