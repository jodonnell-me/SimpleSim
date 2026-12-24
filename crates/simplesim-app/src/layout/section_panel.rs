//! The small Section panel over the 3D view: which axis to cut across, where, and which
//! side to keep. The cut is a view setting, not part of the project, so nothing here is a
//! command and nothing is saved.

use egui::{Align2, Area, Context, Frame, Id, Rect, Slider};

use crate::app::SimpleSimApp;
use crate::view3d::{Axis, ViewState};

/// Said when the study has shells or beams: they get no cut face.
pub const NOT_FILLED: &str = "Sheets and beams get no cut face, so a solid bar looks hollow.";

/// True when the active study has parts calculated as shells, or beams.
fn has_thin(app: &SimpleSimApp) -> bool {
    let project = app.doc.project();
    app.doc.active_study().is_some_and(|study| {
        !study.frames().is_empty()
            || (study.parts().iter())
                .filter_map(|id| project.part(*id))
                .any(|p| p.shell.is_some())
    })
}

/// Draws the panel in the top right corner of `area` while the section view is on.
pub fn show(app: &mut SimpleSimApp, ctx: &Context, area: Rect) {
    if !app.view.section_on {
        return;
    }
    let thin = has_thin(app);
    Area::new(Id::unique("section_panel"))
        .order(super::VIEW_OVERLAY_ORDER)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(super::top_right::section_anchor(area))
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                contents(&mut app.view, thin, ui);
            });
        });
}

/// The inside of the panel (also drawn by the screenshot hook).
pub fn contents(view: &mut ViewState, thin: bool, ui: &mut egui::Ui) {
    ui.set_width(super::top_right::SECTION_CONTENT);
    ui.strong("Section view");
    ui.label("Cuts the part with a flat plane so you can see inside.");
    if thin {
        ui.label(NOT_FILLED);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Cut across");
        for axis in Axis::ALL {
            let on = view.section.axis == axis;
            if ui.selectable_label(on, axis.name()).clicked() && !on {
                view.set_section_axis(axis);
            }
        }
    });
    let axis = view.section.axis;
    if let Some((lo, hi)) = view.section_range(axis) {
        let mut offset = view.section.offset.clamp(lo, hi);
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
            view.section.offset = offset;
        }
    }
    ui.horizontal(|ui| {
        if ui
            .button("Flip")
            .on_hover_text("Keep the other side of the part")
            .clicked()
        {
            view.section.flip = !view.section.flip;
        }
        if ui.button("Turn off").clicked() {
            view.set_section_on(false);
        }
    });
}
