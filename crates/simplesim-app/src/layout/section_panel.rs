//! The small Section panel over the 3D view: which axis to cut across, where, and which
//! side to keep. The cut is a view setting, not part of the project, so nothing here is a
//! command and nothing is saved.

use egui::{Align2, Area, Context, Frame, Id, Order, Rect, Slider};

use crate::app::SimpleSimApp;
use crate::view3d::Axis;

/// Draws the panel in the top right corner of `area` while the section view is on.
pub fn show(app: &mut SimpleSimApp, ctx: &Context, area: Rect) {
    if !app.view.section_on {
        return;
    }
    Area::new(Id::unique("section_panel"))
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(super::top_right::section_anchor(area))
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(super::top_right::SECTION_CONTENT);
                ui.strong("Section view");
                ui.label("Cuts the part with a flat plane so you can see inside.");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Cut across");
                    for axis in Axis::ALL {
                        let on = app.view.section.axis == axis;
                        if ui.selectable_label(on, axis.name()).clicked() && !on {
                            app.view.set_section_axis(axis);
                        }
                    }
                });
                let axis = app.view.section.axis;
                if let Some((lo, hi)) = app.view.section_range(axis) {
                    let mut offset = app.view.section.offset.clamp(lo, hi);
                    ui.label(format!("Position along {} (mm)", axis.name()));
                    let changed = ui
                        .add(
                            Slider::new(&mut offset, lo..=hi)
                                .suffix(" mm")
                                .trailing_fill(true),
                        )
                        .on_hover_text("Drag, or click the number and type a position")
                        .changed();
                    if changed {
                        app.view.section.offset = offset;
                    }
                }
                ui.horizontal(|ui| {
                    if ui
                        .button("Flip")
                        .on_hover_text("Keep the other side of the part")
                        .clicked()
                    {
                        app.view.section.flip = !app.view.section.flip;
                    }
                    if ui.button("Turn off").clicked() {
                        app.view.set_section_on(false);
                    }
                });
            });
        });
}
