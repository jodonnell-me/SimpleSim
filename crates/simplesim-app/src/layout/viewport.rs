//! The centre: the 3D viewport placeholder, with Part info top left and the heads-up
//! buttons along the top. The 3D drawing arrives in a later issue.

use egui::{Button, Color32, Pos2, RichText, Ui, vec2};
use egui_phosphor::regular as icons;

use crate::app::SimpleSimApp;
use crate::layout::{COMING_LATER, work_tree};
use crate::settings::TreeStyle;
use crate::status::part_info;

/// Heads-up buttons, in display order. All are greyed in this milestone step.
const HEADS_UP: [(&str, &str); 9] = [
    (icons::RULER, "Scale"),
    (icons::SQUARE_HALF, "Section"),
    (icons::PALETTE, "Style"),
    (icons::EYE_SLASH, "Symbols"),
    (icons::CUBE_TRANSPARENT, "Deformed"),
    (icons::ARROWS_OUT_SIMPLE, "Fit"),
    (icons::CROSSHAIR, "Max/min"),
    (icons::CUBE, "Iso"),
    (icons::CUBE_FOCUS, "View cube"),
];

/// Draws the viewport placeholder and, in overlay mode, the work tree over it.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let area = ui.max_rect();
    let background = if app.settings.dark {
        Color32::from_rgb(28, 30, 34)
    } else {
        Color32::from_rgb(236, 238, 241)
    };
    ui.painter().rect_filled(area, 0.0, background);

    let header = ui
        .vertical(|ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    for line in part_info(app.doc.project(), app.doc.active_study()) {
                        ui.label(line);
                    }
                });
                ui.add_space(12.0);
                for (glyph, name) in HEADS_UP {
                    ui.add_enabled(false, Button::new(RichText::new(glyph).size(14.0)))
                        .on_disabled_hover_text(format!("{name}: {COMING_LATER}"));
                }
            });
        })
        .response
        .rect;

    ui.centered_and_justified(|ui| {
        ui.label(
            RichText::new("3D view (arrives in a later version)")
                .size(16.0)
                .weak(),
        );
    });

    if app.settings.tree_style == TreeStyle::Overlay {
        let anchor: Pos2 = area.left_top() + vec2(8.0, header.height() + 8.0);
        work_tree::overlay(app, &ctx, anchor);
    }
}
