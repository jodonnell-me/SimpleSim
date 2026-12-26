//! The Results tab of the right panel: the plot cycle with ◀ ▶, the ticks, the maximum
//! and minimum, the draft-mesh note, the deformed shape, and the colour scale.
//! Plots themselves are drawn by the 3D view and [`crate::results`].

use egui::{Button, Checkbox, CollapsingHeader, ComboBox, RichText, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::stress::FosCriterion;

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::results::Freshness;
use crate::results::groups::PlotGroup;
use crate::results::plots::{self, Plot};
use crate::settings::UiMode;
use crate::view3d::ColorMap;

/// Draws the tab.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let dark = app.settings.dark;
    let fine = crate::fine::panel::show(app, ui);
    match app.results.freshness() {
        // The fine model's part above has said so, with its own Run button.
        Freshness::OutOfDate if fine => {
            colour_choice(app, ui);
            return;
        }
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
            if app.settings.auto_rerun
                && app.doc.active_study().is_some_and(|s| {
                    !crate::auto_rerun::may_rerun_by_itself(app.doc.project(), s.id)
                })
            {
                ui.label(RichText::new(crate::convergence::NO_AUTO_RERUN).weak());
            }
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
    // Re-running the study at high quality does nothing for a fine model's own mesh.
    // A mesh of beams alone has no draft quality: a beam element is exact.
    let beams_only = crate::results::beams_only(&results.mesh);
    let draft =
        !fine && app.settings.mode == UiMode::Simple && !results.mesh.is_quadratic() && !beams_only;
    let dimension = results.dimension;
    let is_2d = dimension.is_2d();
    let current = app.results.plots().current();
    let criterion = app.results.criterion();
    let data = app.results.current_plot_data();
    let mode = app.settings.mode;
    let available = crate::simple_mode::visible_plots(mode, &app.results.available_plots());
    let fos_problem = app.results.unavailable_reason(Plot::FactorOfSafety);

    ui.horizontal(|ui| {
        // The arrows come first so they never move when the plot name changes length.
        let can_step = available.len() > 1;
        let previous = ui.add_enabled(can_step, Button::new(icons::CARET_LEFT));
        if crate::ui_help::meta(ui, previous, crate::ui_help::more::ids::RESULTS_PREVIOUS).clicked()
        {
            app.results.step(false, &available);
        }
        let next = ui.add_enabled(can_step, Button::new(icons::CARET_RIGHT));
        if crate::ui_help::meta(ui, next, crate::ui_help::more::ids::RESULTS_NEXT).clicked() {
            app.results.step(true, &available);
        }
        let name = ui.add(
            egui::Label::new(RichText::new(app.results.plot_name()).strong())
                .sense(egui::Sense::click()),
        );
        let name = crate::ui_help::meta(ui, name, crate::ui_help::ids::RESULTS_PLOT_NAME);
        name.context_menu(|ui| {
            if let Some(subject) = app.results_subject() {
                app.ask_ai_entry(ui, subject);
            }
        });
    });
    crate::layout::results_thin::side_list(app, ui);
    crate::layout::results_assembly::part_choice(app, ui);
    if let Some(data) = &data {
        ui.label(match app.results.component() {
            Some(c) if current == Plot::Component => crate::results::component::summary(c, data),
            _ => plots::summary(current, data),
        });
    }
    crate::layout::results_thin::show(app, ui);
    crate::convergence::messages(app, ui);
    crate::layout::error_estimate::overall_line(app, ui);
    if let Some(note) = crate::results::plane2d::results_note(dimension) {
        ui.label(RichText::new(note).weak());
    }
    if current == Plot::FactorOfSafety {
        ui.label(RichText::new(format!("Criterion: {}", criterion.label())).weak());
    }
    // The hint changes the study's mesh: not for a fine model's results.
    if !fine {
        crate::layout::error_estimate::hint(app, ui);
    }
    ui.separator();
    crate::layout::results_assembly::groups(app, ui);
    crate::convergence::group(app, ui);

    ui.label("Plots in the cycle");
    top_four(app, ui, criterion, fos_problem.as_deref());
    for group in PlotGroup::ALL {
        if !group.shown_in(mode) {
            continue;
        }
        let plots = group.plots(dimension);
        if plots.is_empty() {
            continue;
        }
        plot_group(app, ui, group, &plots);
    }
    if mode == UiMode::Simple {
        ui.label(RichText::new(crate::simple_mode::MORE_HINT).weak());
    } else {
        crate::layout::results_component::show(app, ui);
    }
    ui.separator();

    CollapsingHeader::new("Deformed shape")
        .id_salt("results_deformed")
        .default_open(false)
        .show(ui, |ui| {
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
        });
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
    CollapsingHeader::new("Colour scale")
        .id_salt("results_colour_scale")
        .default_open(false)
        .show(ui, |ui| colour_choice(app, ui));
    ui.separator();
    crate::layout::results_extra::show(app, ui);
}

/// The plots in the folding groups for this kind of study and mode (the top four and the
/// strain group are not part of it): Stress and Displacement; Simple mode has only
/// Displacement.
pub fn tick_list(dimension: simplesim_core::Dimension, mode: UiMode) -> Vec<Plot> {
    [PlotGroup::Stress, PlotGroup::Displacement]
        .into_iter()
        .filter(|g| g.shown_in(mode))
        .flat_map(|g| g.plots(dimension))
        .collect()
}

/// Whether the strain plots' group is drawn: strain plots are advanced plots.
pub fn shows_strain_group(mode: UiMode) -> bool {
    PlotGroup::Strain.shown_in(mode)
}

/// One tick box. A plot the results cannot show is greyed out with the reason on hover.
fn plot_tick(app: &mut SimpleSimApp, ui: &mut Ui, plot: Plot) {
    let mut ticked = app.results.plots().is_ticked(plot);
    let problem = app.results.unavailable_reason(plot);
    let response = ui.add_enabled(problem.is_none(), Checkbox::new(&mut ticked, plot.label()));
    let response = match &problem {
        Some(reason) => response.on_disabled_hover_text(reason.as_str()),
        None => response,
    };
    if response.changed() {
        app.results.plots_mut().set_ticked(plot, ticked);
    }
}

/// The four fixed plots, always first: von Mises (locked on), displacement, factor of
/// safety with its criterion, mesh quality with its count of poor elements.
fn top_four(
    app: &mut SimpleSimApp,
    ui: &mut Ui,
    criterion: FosCriterion,
    fos_problem: Option<&str>,
) {
    let mut on = true;
    ui.add_enabled(false, Checkbox::new(&mut on, "Von Mises stress (always)"));
    plot_tick(app, ui, Plot::Displacement);
    plot_tick(app, ui, Plot::FactorOfSafety);
    criterion_choice(app, ui, criterion, fos_problem);
    plot_tick(app, ui, Plot::MeshQuality);
    if let Some(count) = app.results.poor_elements() {
        ui.label(plots::quality_line(count));
    }
    if app.settings.mode == UiMode::Advanced {
        for plot in crate::results::groups::EXTRA {
            plot_tick(app, ui, plot);
            // A run from before the estimate existed: say what to do, in plain words.
            if let Some(reason) = app.results.unavailable_reason(plot)
                && reason == crate::results::refine::NO_ESTIMATE
            {
                ui.label(RichText::new(reason).weak());
            }
        }
    }
}

/// A folding group of tick boxes, folded at the start.
fn plot_group(app: &mut SimpleSimApp, ui: &mut Ui, group: PlotGroup, plots: &[Plot]) {
    CollapsingHeader::new(group.title())
        .id_salt(("plot_group", group.title()))
        .default_open(false)
        .show(ui, |ui| {
            for plot in plots {
                plot_tick(app, ui, *plot);
            }
        });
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

#[cfg(test)]
mod tests {
    use super::*;
    use simplesim_core::Dimension;

    #[test]
    fn simple_mode_lists_only_the_displacement_group() {
        for dimension in [
            Dimension::Solid3d,
            Dimension::PlaneStress { thickness: 1.0 },
            Dimension::Axisymmetric,
        ] {
            let simple = tick_list(dimension, UiMode::Simple);
            assert!(simple.iter().all(|p| !p.is_advanced()), "{simple:?}");
            assert!(
                simple
                    .iter()
                    .all(|p| PlotGroup::Displacement.plots(dimension).contains(p))
            );
        }
        let simple = tick_list(Dimension::Solid3d, UiMode::Simple);
        assert_eq!(simple.len(), 3);
        let advanced = tick_list(Dimension::Solid3d, UiMode::Advanced);
        for p in [
            Plot::PrincipalP1,
            Plot::PrincipalP2,
            Plot::PrincipalP3,
            Plot::Tresca,
            Plot::DisplacementX,
        ] {
            assert!(advanced.contains(&p), "{p:?}");
        }
        // The top four are never in the groups.
        for p in crate::results::groups::TOP_FOUR {
            assert!(!advanced.contains(&p) && !simple.contains(&p), "{p:?}");
        }
        assert!(shows_strain_group(UiMode::Advanced));
        assert!(!shows_strain_group(UiMode::Simple));
    }
}
