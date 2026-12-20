//! The Results tab of the right panel: the plot cycle with ◀ ▶, the ticks, the maximum
//! and minimum, the draft-mesh note, the deformed shape, and the colour scale.
//! Plots themselves are drawn by the 3D view and [`crate::results`].

use egui::{Button, Checkbox, ComboBox, RichText, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::stress::FosCriterion;

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::results::Freshness;
use crate::results::plots::{self, Plot};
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
                RichText::new(crate::results::out_of_date_text(app))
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
    let dimension = results.dimension;
    let current = app.results.plots().current();
    let criterion = app.results.criterion();
    let data = plots::plot_data(results, current, criterion);
    let mode = app.settings.mode;
    let available = crate::simple_mode::visible_plots(mode, &app.results.available_plots());
    let fos_problem = app.results.unavailable_reason(Plot::FactorOfSafety);

    ui.horizontal(|ui| {
        let can_step = available.len() > 1;
        let previous = ui.add_enabled(can_step, Button::new(icons::CARET_LEFT));
        if crate::ui_help::meta(ui, previous, crate::ui_help::more::ids::RESULTS_PREVIOUS).clicked()
        {
            app.results.step(false, &available);
        }
        let name = ui.add(
            egui::Label::new(RichText::new(current.label()).strong()).sense(egui::Sense::click()),
        );
        let name = crate::ui_help::meta(ui, name, crate::ui_help::ids::RESULTS_PLOT_NAME);
        name.context_menu(|ui| {
            if let Some(subject) = app.results_subject() {
                app.ask_ai_entry(ui, subject);
            }
        });
        let next = ui.add_enabled(can_step, Button::new(icons::CARET_RIGHT));
        if crate::ui_help::meta(ui, next, crate::ui_help::more::ids::RESULTS_NEXT).clicked() {
            app.results.step(true, &available);
        }
    });
    if let Some(data) = &data {
        ui.label(plots::summary(current, data));
    }
    if let Some(note) = crate::results::plane2d::results_note(dimension) {
        ui.label(RichText::new(note).weak());
    }
    if current == Plot::FactorOfSafety {
        ui.label(RichText::new(format!("Criterion: {}", criterion.label())).weak());
    }
    ui.separator();

    ui.label("Plots in the cycle");
    let mut on = true;
    ui.add_enabled(false, Checkbox::new(&mut on, "Von Mises stress (always)"));
    // Only the plots of this kind of study (the 2D stress plots only for 2D results).
    let is_2d = dimension.is_2d();
    for plot in tick_list(dimension, mode) {
        let mut ticked = app.results.plots().is_ticked(plot);
        let problem = app.results.unavailable_reason(plot);
        let enabled = problem.is_none();
        let response = ui.add_enabled(enabled, Checkbox::new(&mut ticked, plot.label()));
        let response = match &problem {
            Some(reason) => response.on_disabled_hover_text(reason.as_str()),
            None => response,
        };
        if response.changed() {
            app.results.plots_mut().set_ticked(plot, ticked);
        }
    }
    if shows_strain_group(mode) {
        strain_ticks(app, ui, dimension);
    }
    if let Some(count) = app.results.poor_elements() {
        ui.label(plots::quality_line(count));
    }
    criterion_choice(app, ui, criterion, fos_problem.as_deref());
    ui.separator();

    let mut deformed = app.view.show_deformed;
    if ui.checkbox(&mut deformed, "Deformed shape").changed() {
        app.view.show_deformed = deformed;
    }
    if app.view.show_deformed {
        ui.horizontal(|ui| {
            ui.label(plots::deform_label(app.view.deform_scale));
            let true_scale = ui.button("True scale");
            if crate::ui_help::meta(
                ui,
                true_scale,
                crate::ui_help::more::ids::RESULTS_TRUE_SCALE,
            )
            .clicked()
            {
                app.view.deform_scale = 1.0;
            }
        });
    }
    ui.separator();

    if draft {
        let draft_note = ui.add(
            egui::Label::new(
                RichText::new("Draft mesh – approximate")
                    .color(attention_color(dark))
                    .strong(),
            )
            .sense(egui::Sense::click()),
        );
        draft_note.context_menu(|ui| {
            app.ask_ai_entry(
                ui,
                simplesim_core::AskSubject::Warning {
                    text: "Draft mesh \u{2013} approximate. The results come from a coarse draft \
                           mesh and are only a first estimate."
                        .into(),
                },
            );
        });
        let rerun = ui.button("Re-run at high quality");
        // The table holds the 3D text; a 2D study has Tri6 triangles.
        let rerun = crate::ui_help::meta_text(
            ui,
            rerun,
            crate::ui_help::more::ids::RESULTS_RERUN_HQ,
            is_2d.then_some("Switch the mesh to Tri6 (high quality) and run again."),
        );
        if rerun.clicked() {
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
    ui.separator();
    crate::layout::results_extra::show(app, ui);
}

/// The plots with a tick box in the cycle list (strain plots have their own group): the
/// plots of this kind of study, without von Mises (always on) and, in Simple mode, without
/// the advanced plots.
pub fn tick_list(dimension: simplesim_core::Dimension, mode: UiMode) -> Vec<Plot> {
    Plot::ALL
        .into_iter()
        .filter(|p| {
            *p != Plot::VonMises
                && p.applies_to(dimension)
                && !p.is_strain()
                && (mode == UiMode::Advanced || !p.is_advanced())
        })
        .collect()
}

/// Whether the strain plots' group is drawn: strain plots are advanced plots.
pub fn shows_strain_group(mode: UiMode) -> bool {
    mode == UiMode::Advanced
}

/// The factor-of-safety criterion (a display choice, not saved in the project). When the
/// material lacks a strength the criterion needs, says so under the choice.
fn criterion_choice(
    app: &mut SimpleSimApp,
    ui: &mut Ui,
    criterion: FosCriterion,
    problem: Option<&str>,
) {
    let mut chosen = criterion;
    ui.horizontal(|ui| {
        ui.label("Safety criterion:");
        let combo = ComboBox::from_id_salt("fos_criterion")
            .selected_text(chosen.label())
            .show_ui(ui, |ui| {
                for c in FosCriterion::ALL {
                    // The hint of each criterion comes from the criterion itself.
                    ui.selectable_value(&mut chosen, c, c.label())
                        .on_hover_text(c.hint());
                }
            })
            .response;
        crate::ui_help::meta(ui, combo, crate::ui_help::more::ids::RESULTS_CRITERION);
    });
    if chosen != criterion {
        app.results.set_criterion(chosen);
    }
    if let Some(reason) = problem {
        ui.label(
            RichText::new(reason)
                .color(attention_color(app.settings.dark))
                .small(),
        );
    }
}

/// The Viridis / Rainbow choice. Remembered between runs (in the window settings).
fn colour_choice(app: &mut SimpleSimApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label("Colours:");
        ui.selectable_value(&mut app.settings.color_map, ColorMap::Viridis, "Viridis");
        ui.selectable_value(&mut app.settings.color_map, ColorMap::Rainbow, "Rainbow");
    });
}

/// The strain plots' ticks, in a folding group of their own so the list of plots stays
/// short. Strain has no unit.
fn strain_ticks(app: &mut SimpleSimApp, ui: &mut Ui, dimension: simplesim_core::Dimension) {
    let plots = crate::results::strain::plots_for(dimension);
    egui::CollapsingHeader::new("Strain plots (no unit)")
        .id_salt("strain_ticks")
        .default_open(false)
        .show(ui, |ui| {
            for plot in plots {
                let mut ticked = app.results.plots().is_ticked(plot);
                let problem = app.results.unavailable_reason(plot);
                let response =
                    ui.add_enabled(problem.is_none(), Checkbox::new(&mut ticked, plot.label()));
                let response = match &problem {
                    Some(reason) => response.on_disabled_hover_text(reason.as_str()),
                    None => response,
                };
                if response.changed() {
                    app.results.plots_mut().set_ticked(plot, ticked);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use simplesim_core::Dimension;

    #[test]
    fn simple_mode_ticks_leave_out_the_advanced_plots() {
        for dimension in [
            Dimension::Solid3d,
            Dimension::PlaneStress { thickness: 1.0 },
            Dimension::Axisymmetric,
        ] {
            let simple = tick_list(dimension, UiMode::Simple);
            assert!(simple.iter().all(|p| !p.is_advanced()), "{simple:?}");
            assert!(simple.contains(&Plot::Displacement));
            assert!(simple.contains(&Plot::FactorOfSafety));
        }
        let advanced = tick_list(Dimension::Solid3d, UiMode::Advanced);
        for p in [
            Plot::PrincipalP1,
            Plot::PrincipalP2,
            Plot::PrincipalP3,
            Plot::Tresca,
            Plot::MeshQuality,
        ] {
            assert!(advanced.contains(&p), "{p:?}");
            assert!(!tick_list(Dimension::Solid3d, UiMode::Simple).contains(&p));
        }
        assert!(shows_strain_group(UiMode::Advanced));
        assert!(!shows_strain_group(UiMode::Simple));
    }

    /// The Results tab list is exactly the plots `Plot::applies_to` allows for the kind of
    /// study (strain plots and von Mises have their own place), for every kind and mode.
    #[test]
    fn the_tick_list_is_the_plots_that_fit_the_study() {
        for dimension in [
            Dimension::Solid3d,
            Dimension::PlaneStress { thickness: 1.0 },
            Dimension::PlaneStrain,
            Dimension::Axisymmetric,
        ] {
            for mode in [UiMode::Simple, UiMode::Advanced] {
                let list = tick_list(dimension, mode);
                for plot in Plot::ALL {
                    let expected = plot != Plot::VonMises
                        && plot.applies_to(dimension)
                        && !plot.is_strain()
                        && (mode == UiMode::Advanced || !plot.is_advanced());
                    assert_eq!(list.contains(&plot), expected, "{plot:?} {dimension:?}");
                }
            }
        }
        assert!(!tick_list(Dimension::Solid3d, UiMode::Advanced).contains(&Plot::HoopStress));
        assert!(!tick_list(Dimension::PlaneStrain, UiMode::Advanced).contains(&Plot::StressX));
    }
}
