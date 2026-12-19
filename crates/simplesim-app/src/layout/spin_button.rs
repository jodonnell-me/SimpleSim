//! Heads-up buttons for 2D results: **Spin into 3D** (axisymmetric: Off / Full 360° /
//! ¾ cut-away) and **Show thickness** (plane stress). View only; the numbers always come
//! from the 2D result (see `results::spin`).

use egui::{Button, RichText, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::Dimension;

use crate::app::SimpleSimApp;
use crate::results::Spin;
use crate::ui_help::{self, ids};

/// Draws the button that suits the shown results: Spin into 3D for axisymmetric results,
/// Show thickness for plane stress, nothing otherwise (3D, plane strain, no results).
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let showing = app.view.showing_results();
    match app.results.dimension() {
        Some(Dimension::Axisymmetric) => spin_menu(app, ui, showing),
        Some(Dimension::PlaneStress { .. }) => thickness_button(app, ui, showing),
        _ => {}
    }
}

/// The Spin into 3D menu.
fn spin_menu(app: &mut SimpleSimApp, ui: &mut Ui, enabled: bool) {
    let current = app.results.spin();
    ui.add_enabled_ui(enabled, |ui| {
        let menu = ui.menu_button(RichText::new(icons::ARROWS_CLOCKWISE).size(14.0), |ui| {
            ui.label("Spin into 3D");
            for spin in Spin::ALL {
                if ui.selectable_label(current == spin, spin.label()).clicked() {
                    app.results.set_spin(spin);
                    ui.close();
                }
            }
            ui.label(RichText::new("View only: the numbers come from the 2D result.").weak());
        });
        let text = format!("Spin into 3D: {} (click to change).", current.label());
        ui_help::meta_text(ui, menu.response, ids::HU_SPIN, Some(&text))
            .on_disabled_hover_text("Spin into 3D: available once there are results");
    });
}

/// The Show thickness toggle.
fn thickness_button(app: &mut SimpleSimApp, ui: &mut Ui, enabled: bool) {
    let on = app.results.show_thickness();
    let response = ui.add_enabled(
        enabled,
        Button::new(RichText::new(icons::STACK).size(14.0)).selected(on),
    );
    let text = if on {
        "Show thickness: draw the plate flat again."
    } else {
        "Show thickness: draw the plate as a slab of its thickness (view only)."
    };
    let clicked = ui_help::meta_text(ui, response, ids::HU_THICKNESS, Some(text))
        .on_disabled_hover_text("Show thickness: available once there are results")
        .clicked();
    if clicked {
        app.results.set_show_thickness(!on);
    }
}
