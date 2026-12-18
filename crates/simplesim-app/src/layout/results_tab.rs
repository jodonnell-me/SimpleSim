//! The Results tab of the right panel: the plot cycle with ◀ ▶, the ticks, the maximum
//! and minimum, the draft-mesh note, the deformed shape, and the colour scale.
//! Plots themselves are drawn by the 3D view and [`crate::results`].

use egui::{Button, Checkbox, RichText, Ui};
use egui_phosphor::regular as icons;

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::results::plots::{self, Plot};
use crate::results::{Freshness, OUT_OF_DATE};
use crate::settings::UiMode;
use crate::view3d::ColorMap;

/// Draws the tab.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let dark = app.settings.dark;
    match app.results.freshness() {
        Freshness::NoResults => {
            ui.label(
                RichText::new("Results and plots appear here after a run. Press Run (F5).").weak(),
            );
            return;
        }
        Freshness::OutOfDate => {
            ui.label(
                RichText::new(OUT_OF_DATE)
                    .color(attention_color(dark))
                    .strong(),
            );
            ui.label(RichText::new("The plots are hidden until the study is run again.").weak());
            if ui.button("Run").clicked() {
                app.pending_action = Some(Action::Run);
            }
            ui.separator();
            colour_choice(app, ui);
            return;
        }
        Freshness::Current => {}
    }

    // Copy what the tab needs, so no borrow of the results is held while drawing.
    let Some(results) = app.results.results() else {
        return;
    };
    let draft = app.settings.mode == UiMode::Simple && !results.mesh.is_quadratic();
    let current = app.results.plots().current();
    let data = plots::plot_data(results, current);
    let available = app.results.available_plots();
    let fos_available = app.results.is_available(Plot::FactorOfSafety);

    ui.horizontal(|ui| {
        let can_step = available.len() > 1;
        if ui
            .add_enabled(can_step, Button::new(icons::CARET_LEFT))
            .on_hover_text("Previous plot (Left arrow)")
            .clicked()
        {
            app.results.step(false, &available);
        }
        ui.label(RichText::new(current.label()).strong());
        if ui
            .add_enabled(can_step, Button::new(icons::CARET_RIGHT))
            .on_hover_text("Next plot (Right arrow)")
            .clicked()
        {
            app.results.step(true, &available);
        }
    });
    if let Some(data) = &data {
        ui.label(plots::summary(current, data));
    }
    ui.separator();

    ui.label("Plots in the cycle");
    let mut on = true;
    ui.add_enabled(false, Checkbox::new(&mut on, "Von Mises stress (always)"));
    for plot in [Plot::Displacement, Plot::FactorOfSafety, Plot::MeshQuality] {
        let mut ticked = app.results.plots().is_ticked(plot);
        let enabled = plot != Plot::FactorOfSafety || fos_available;
        let response = ui.add_enabled(enabled, Checkbox::new(&mut ticked, plot.label()));
        let response = if enabled {
            response
        } else {
            response.on_disabled_hover_text(
                "The factor of safety needs a yield strength for the material",
            )
        };
        if response.changed() {
            app.results.plots_mut().set_ticked(plot, ticked);
        }
    }
    if let Some(count) = app.results.poor_elements() {
        ui.label(plots::quality_line(count));
    }
    ui.separator();

    let mut deformed = app.view.show_deformed;
    if ui.checkbox(&mut deformed, "Deformed shape").changed() {
        app.view.show_deformed = deformed;
    }
    if app.view.show_deformed {
        ui.horizontal(|ui| {
            ui.label(plots::deform_label(app.view.deform_scale));
            if ui
                .button("True scale")
                .on_hover_text("Show the deformed shape at its real size")
                .clicked()
            {
                app.view.deform_scale = 1.0;
            }
        });
    }
    ui.separator();

    if draft {
        ui.label(
            RichText::new("Draft mesh – approximate")
                .color(attention_color(dark))
                .strong(),
        );
        if ui
            .button("Re-run at high quality")
            .on_hover_text("Switch the mesh to Tet10 (high quality) and run again")
            .clicked()
        {
            app.rerun_high_quality();
        }
        ui.separator();
    }

    if app.results.probe().is_some() {
        ui.label(RichText::new("Probe: Esc clears it").weak());
    } else {
        ui.label(RichText::new("Click the model to read a value.").weak());
    }
    colour_choice(app, ui);
}

/// The Viridis / Rainbow choice. Remembered between runs (in the window settings).
fn colour_choice(app: &mut SimpleSimApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label("Colours:");
        ui.selectable_value(&mut app.settings.color_map, ColorMap::Viridis, "Viridis");
        ui.selectable_value(&mut app.settings.color_map, ColorMap::Rainbow, "Rainbow");
    });
}
