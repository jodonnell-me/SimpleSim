//! The progress strip at the bottom. While a run goes it shows the stage, a percentage
//! bar, the elapsed time, the mesh counts and Cancel. Otherwise the latest note, or why
//! the last run failed (in red). After a run that matches the project, the right-hand end
//! shows the solve-checks line ("Checks: all OK"); hovering lists every check.

use egui::{Align, Button, Layout, ProgressBar, RichText, Ui};
use simplesim_core::run::SolveChecks;

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::results::Freshness;
use crate::run::{RunStatus, elapsed_text};

/// Draws the strip.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let dark = app.settings.dark;
    if app.design.is_running() {
        show_design_running(app, ui);
        return;
    }
    if app.run.is_running() {
        show_running(app, ui);
        return;
    }
    ui.horizontal(|ui| {
        match app.run.status.clone() {
            RunStatus::Failed(message) => {
                let loose = crate::parts_scene::loose_parts(app);
                let text = RichText::new(message).color(failure_color(dark)).strong();
                if loose.is_empty() {
                    ui.label(text);
                } else {
                    // Loose parts: a click selects the part named (the next one on the
                    // next click).
                    let label = ui
                        .add(egui::Label::new(text).sense(egui::Sense::click()))
                        .on_hover_text("Click to select the part");
                    if label.clicked() {
                        crate::parts_scene::select_next(app, &loose);
                    }
                }
            }
            RunStatus::Cancelled => {
                ui.label("Run cancelled");
            }
            RunStatus::Idle | RunStatus::Running | RunStatus::Done => {
                // Suggestion summaries in the note use "→" ("500 N → 750 N").
                ui.label(crate::layout::agent_tab::glyphs(&app.status_note));
            }
        }
        if app.joints.is_searching() {
            ui.spinner();
            ui.label(crate::joint_search::SEARCHING);
        }
        hidden_parts(app, ui);
        if let Some(text) = app.recovery.status_text(std::time::Instant::now()) {
            ui.weak(text);
        }
        if let Some(text) = used_setting_text(app) {
            ui.label(RichText::new(text).color(attention_color(dark)).strong());
        }
        if app.results.freshness() == Freshness::Current
            && app
                .results
                .results()
                .is_some_and(crate::convergence::unreliable_maximum)
        {
            ui.label(
                RichText::new(crate::convergence::UNRELIABLE)
                    .color(attention_color(dark))
                    .strong(),
            );
        }
        if let Some((checks, notes)) = current_checks(app) {
            let warnings: Vec<String> = checks
                .lines()
                .iter()
                .filter(|line| !line.ok)
                .map(|line| line.text.trim_start_matches('\u{26a0}').trim().to_owned())
                .collect();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let response = show_checks(&checks, &notes, ui, dark);
                response.context_menu(|ui| {
                    if !warnings.is_empty() {
                        app.ask_ai_entry(
                            ui,
                            simplesim_core::AskSubject::Warning {
                                text: warnings.join(" "),
                            },
                        );
                    }
                });
            });
        }
    });
}

/// "1 part is hidden on screen" with a Show all button: hidden parts are still calculated.
fn hidden_parts(app: &mut SimpleSimApp, ui: &mut Ui) {
    let parts = crate::parts_scene::assembly_parts(app.doc.project(), app.doc.active_study());
    let hidden = app.view.parts_view.hidden_count(&parts);
    if hidden == 0 {
        return;
    }
    let text = match hidden {
        1 => "1 part is hidden (it is still calculated)".to_owned(),
        n => format!("{n} parts are hidden (they are still calculated)"),
    };
    ui.label(
        RichText::new(text)
            .color(attention_color(app.settings.dark))
            .strong(),
    );
    if ui.button("Show all").clicked() {
        app.view.parts_view.show_all();
    }
}

/// The checks and mesh notes of the latest run, but only while that run matches the
/// project. Results that are out of date show none (they are hidden in the results tab too).
fn current_checks(app: &SimpleSimApp) -> Option<(SolveChecks, Vec<String>)> {
    if app.results.freshness() != Freshness::Current {
        return None;
    }
    app.results
        .results()
        .map(|r| (r.checks, r.mesh.notes.clone()))
}

/// "Soft springs were used…" after a run of the active study that used one of the opt-in
/// choices for parts without enough fixtures (only while the results match the project).
fn used_setting_text(app: &SimpleSimApp) -> Option<&'static str> {
    if app.results.freshness() != Freshness::Current || app.results.results().is_none() {
        return None;
    }
    let study = app.doc.active_study()?;
    super::free_parts::strip_text(study.solver_settings.free_parts)
}

/// The solve-checks line: one short line, with every check on hover.
fn show_checks(checks: &SolveChecks, notes: &[String], ui: &mut Ui, dark: bool) -> egui::Response {
    let text = RichText::new(crate::glyphs::glyphs(&checks_text(checks)));
    let text = if checks.all_ok() {
        text
    } else {
        text.color(attention_color(dark)).strong()
    };
    let mut hover = checks_hover(checks);
    for note in notes {
        hover.push('\n');
        hover.push_str(note);
    }
    let hover = crate::glyphs::glyphs(&hover);
    ui.add(egui::Label::new(text).sense(egui::Sense::click()))
        .on_hover_text(hover)
}

/// The line shown after a run: "Checks: all OK", or "Checks: ⚠ 1 warning" (or "N warnings").
pub fn checks_text(checks: &SolveChecks) -> String {
    let warnings = checks.lines().iter().filter(|line| !line.ok).count();
    match warnings {
        0 => "Checks: all OK".to_owned(),
        1 => "Checks: \u{26a0} 1 warning".to_owned(),
        n => format!("Checks: \u{26a0} {n} warnings"),
    }
}

/// Hover text of the checks line: every check, one per line, with its tick or warning.
pub fn checks_hover(checks: &SolveChecks) -> String {
    checks
        .lines()
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The strip while a run goes: stage, bar, time, counts and Cancel.
fn show_running(app: &mut SimpleSimApp, ui: &mut Ui) {
    let progress = app.run.progress();
    let elapsed = app.run.elapsed().map(elapsed_text).unwrap_or_default();
    ui.horizontal(|ui| {
        if let Some(text) = app.auto.queue.progress_text() {
            ui.label(RichText::new(format!("{text} \u{b7}")).strong());
        }
        if let Some(step) = progress.step {
            ui.label(RichText::new(format!("{} \u{b7}", step.text())).strong());
        }
        if let Some(pass) = progress.pass_text() {
            ui.label(RichText::new(format!("{pass} \u{b7}")).strong());
        }
        ui.label(RichText::new(progress.stage.label()).strong());
        ui.add(
            ProgressBar::new(progress.fraction as f32)
                .desired_width(180.0)
                .show_percentage(),
        );
        ui.label(elapsed);
        let mut counts = Vec::new();
        if let Some(n) = progress.nodes {
            counts.push(format!("Nodes {n}"));
        }
        if let Some(n) = progress.elements {
            counts.push(format!("Elements {n}"));
        }
        if let Some(n) = progress.equations {
            counts.push(format!("Equations {n}"));
        }
        if !counts.is_empty() {
            ui.label(counts.join(" · "));
        }
        if ui
            .add(Button::new("Cancel"))
            .on_hover_text("Stop the run. Results from before are kept.")
            .clicked()
        {
            app.pending_action = Some(Action::Stop);
        }
    });
}

/// The strip while a design study goes: "Run 3 of 7", the stage of that run and Cancel.
fn show_design_running(app: &mut SimpleSimApp, ui: &mut Ui) {
    let text = app.design.progress_text().unwrap_or_default();
    let progress = app
        .design
        .worker
        .as_ref()
        .map(|w| (w.progress(), w.elapsed_secs()));
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Design study \u{b7} {text}")).strong());
        if let Some((p, secs)) = progress {
            if let Some(pass) = p.pass_text() {
                ui.label(pass);
            }
            ui.label(p.stage.label());
            ui.add(
                ProgressBar::new(p.fraction as f32)
                    .desired_width(180.0)
                    .show_percentage(),
            );
            ui.label(format!("Elapsed {secs} s"));
        }
        if ui
            .add(Button::new("Cancel"))
            .on_hover_text("Stop the design study. Runs that are finished are kept in the table.")
            .clicked()
        {
            app.pending_action = Some(Action::Stop);
        }
    });
}

/// Red for failures, brighter on dark backgrounds.
fn failure_color(dark: bool) -> egui::Color32 {
    if dark {
        egui::Color32::from_rgb(255, 120, 120)
    } else {
        egui::Color32::from_rgb(180, 30, 30)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_all_ok_when_every_check_passes() {
        let checks = SolveChecks {
            residual: 0.0,
            force_balance: 0.0,
            ..Default::default()
        };
        assert_eq!(checks_text(&checks), "Checks: all OK");
    }

    #[test]
    fn the_line_counts_warnings() {
        let one = SolveChecks {
            residual: 0.0,
            force_balance: 0.5,
            ..Default::default()
        };
        assert_eq!(checks_text(&one), "Checks: \u{26a0} 1 warning");
        let two = SolveChecks {
            residual: 1.0,
            force_balance: 0.5,
            ..Default::default()
        };
        assert_eq!(checks_text(&two), "Checks: \u{26a0} 2 warnings");
    }

    /// A moment imbalance above 0.1 % is one warning, and the hover lists the moment line
    /// right after the force line.
    #[test]
    fn a_moment_imbalance_is_a_warning_in_the_line_and_the_hover() {
        let checks = SolveChecks {
            residual: 0.0,
            force_balance: 0.0,
            moment_balance: Some(simplesim_core::run::MomentBalance {
                reference: [0.0; 3],
                applied: [0.0, 0.0, 100.0],
                reaction: [0.0, 0.0, -98.0],
                scale: 100.0,
            }),
            ..Default::default()
        };
        assert_eq!(checks_text(&checks), "Checks: \u{26a0} 1 warning");
        let hover = checks_hover(&checks);
        let lines: Vec<&str> = hover.lines().collect();
        assert!(lines[0].contains("Forces balance"));
        assert!(
            lines[1].starts_with("\u{26a0} Moments do not balance (2.000 % off)"),
            "{hover}"
        );
    }

    #[test]
    fn hover_lists_every_check_line() {
        let checks = SolveChecks {
            residual: 0.0,
            force_balance: 0.0,
            ..Default::default()
        };
        let hover = checks_hover(&checks);
        let lines: Vec<&str> = hover.lines().collect();
        assert_eq!(lines.len(), checks.lines().len());
        assert!(lines[0].contains("Forces balance"));
    }
}
