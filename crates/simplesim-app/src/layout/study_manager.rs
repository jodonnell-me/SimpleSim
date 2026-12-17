//! The study manager along the bottom: one column per study, with its cells and their
//! ✓ or ⚠ marks. Click a column to make it the active study.

use egui::{Color32, Frame, Id, Sense, Stroke, Ui};

use crate::app::SimpleSimApp;
use crate::layout::health_mark;
use crate::status::{derived_status, study_cells, ui_status_text};

/// Draws one column per study in a row that scrolls sideways.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let dark = app.settings.dark;
    let active = app.doc.active_study().map(|s| s.id);
    let columns: Vec<_> = app
        .doc
        .project()
        .studies
        .iter()
        .map(|s| {
            (
                s.id,
                s.name.clone(),
                ui_status_text(derived_status(app.doc.project(), s, &app.run, &app.results)),
                study_cells(app.doc.project(), s, &app.run, &app.results),
            )
        })
        .collect();

    if columns.is_empty() {
        ui.label("No studies yet.");
        return;
    }

    let mut clicked = None;
    egui::ScrollArea::horizontal()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for (id, name, status, cells) in &columns {
                    let is_active = active == Some(*id);
                    let (fill, border) = if is_active {
                        (
                            if dark {
                                Color32::from_rgb(28, 58, 36)
                            } else {
                                Color32::from_rgb(214, 238, 214)
                            },
                            Stroke::new(2.0, Color32::from_rgb(46, 139, 87)),
                        )
                    } else {
                        (Color32::TRANSPARENT, Stroke::new(1.0, Color32::GRAY))
                    };
                    let frame = Frame::NONE
                        .fill(fill)
                        .stroke(border)
                        .corner_radius(4)
                        .inner_margin(6);
                    let response = frame.show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(150.0);
                            ui.strong(name);
                            ui.small(*status);
                            ui.add_space(2.0);
                            for (cell, health) in cells {
                                ui.horizontal(|ui| {
                                    let (mark, colour) = health_mark(*health, dark);
                                    ui.colored_label(colour, mark);
                                    ui.label(*cell);
                                });
                            }
                        });
                    });
                    let click = ui.interact(
                        response.response.rect,
                        Id::unique(("study column", id.0)),
                        Sense::click(),
                    );
                    if click.clicked() {
                        clicked = Some(*id);
                    }
                    ui.add_space(6.0);
                }
            });
        });
    if let Some(id) = clicked {
        app.doc.set_active_study(id);
    }
}
