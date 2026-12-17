//! The work tree: Part, Material, Fixtures, External loads, Mesh, Results, Face groups and
//! Diagrams. Shown as a translucent overlay on the viewport (default) or as a solid
//! side panel.

use egui::{Area, Color32, Context, Frame, Id, Order, Pos2, ScrollArea, Ui};

use crate::app::SimpleSimApp;
use crate::settings::TreeStyle;
use crate::status::{TreeRow, tree_rows};

/// Width of the overlay (points).
const OVERLAY_WIDTH: f32 = 230.0;

/// Draws the work tree as an overlay whose top-left corner is at `anchor`.
pub fn overlay(app: &mut SimpleSimApp, ctx: &Context, anchor: Pos2) {
    let fill = translucent(ctx.global_style().visuals.panel_fill);
    // `Id::unique` hashes its text, so this id is the same every frame.
    Area::new(Id::unique("work_tree_overlay"))
        .fixed_pos(anchor)
        .order(Order::Middle)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(fill)
                .corner_radius(6)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_width(OVERLAY_WIDTH);
                    contents(app, ui);
                });
        });
}

/// Draws the work tree as a solid, collapsible side panel (the left panel).
pub fn panel(app: &mut SimpleSimApp, ui: &mut Ui) {
    contents(app, ui);
}

/// The tree itself: style switch, then one entry per row.
fn contents(app: &mut SimpleSimApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.strong("Work tree");
        let style = &mut app.settings.tree_style;
        ui.selectable_value(style, TreeStyle::Overlay, "Overlay")
            .on_hover_text("Show the tree over the 3D view");
        ui.selectable_value(style, TreeStyle::Panel, "Panel")
            .on_hover_text("Show the tree as a solid panel");
    });
    ui.separator();
    let dark = app.settings.dark;
    let rows = tree_rows(
        app.doc.project(),
        app.doc.active_study(),
        &app.run,
        &app.results,
    );
    ScrollArea::vertical()
        .id_salt("work_tree_rows")
        .max_height(f32::INFINITY)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for row in &rows {
                draw_row(ui, row, dark);
            }
        });
}

fn draw_row(ui: &mut Ui, row: &TreeRow, dark: bool) {
    let (mark, colour) = crate::layout::health_mark(row.health, dark);
    if row.children.is_empty() {
        let response = ui
            .horizontal(|ui| {
                ui.colored_label(colour, mark);
                ui.label(row.title);
            })
            .response;
        response.on_hover_text(&row.summary);
        return;
    }
    ui.horizontal(|ui| {
        ui.colored_label(colour, mark);
        let header = egui::CollapsingHeader::new(row.title)
            .id_salt(row.title)
            .default_open(true)
            .show(ui, |ui| {
                for child in &row.children {
                    ui.label(&child.name).on_hover_text(&child.summary);
                }
            });
        header.header_response.on_hover_text(&row.summary);
    });
}

/// The panel colour with some transparency, so the viewport shows through.
fn translucent(c: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 215)
}
