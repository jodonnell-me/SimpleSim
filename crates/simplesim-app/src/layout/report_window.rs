//! The Report window (quick-access row, "Report"): the title page texts, the notes, the
//! plots to include, the company logo and "Save as PDF". The texts and plots are the
//! project's report settings and change through the undoable `SetReportSettings` command;
//! the logo is a personal setting (the same for every project). The PDF is made on a
//! background thread (`report_pictures`), so the window stays alive.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use egui::{Context, RichText, TextEdit, Ui, Window};
use simplesim_core::Command;
use simplesim_core::report::{ReportPlot, ReportSettings};

use crate::app::SimpleSimApp;
use crate::report_pictures::{self, Request, Written};
use crate::settings::UiMode;

/// The title of the window.
pub const TITLE: &str = "Report";

/// A report being made: where it goes and the answer when it is done.
type Pending = (PathBuf, Receiver<Result<Written, String>>);

/// What the window remembers between frames.
#[derive(Default)]
pub struct ReportWindow {
    /// True while the window is open.
    pub open: bool,
    /// The texts and plots being edited (copied from the project while no text box has
    /// the keyboard).
    draft: Option<ReportSettings>,
    editing: bool,
    pending: Option<Pending>,
    /// The last thing to tell the person: saved, or why not.
    pub message: Option<String>,
}

/// The plots the window offers, in this order (the error estimate only in Advanced mode).
pub fn offered(mode: UiMode) -> Vec<ReportPlot> {
    let mut plots = vec![
        ReportPlot::VonMises,
        ReportPlot::Displacement,
        ReportPlot::FactorOfSafety,
        ReportPlot::Tresca,
        ReportPlot::Principal1,
        ReportPlot::Principal2,
        ReportPlot::Principal3,
        ReportPlot::EquivalentStrain,
    ];
    if mode == UiMode::Advanced {
        plots.push(ReportPlot::ErrorEstimate);
    }
    plots
}

/// In Advanced mode, the component plot chosen in the Results tab (or its starting
/// choice), so it can be ticked. Not for axisymmetric studies.
fn component_offer(app: &SimpleSimApp) -> Option<ReportPlot> {
    let study = app.doc.active_study()?;
    (app.settings.mode == UiMode::Advanced
        && crate::results::component::applies_to(study.dimension))
    .then(|| ReportPlot::Component {
        component: app.results.component_draft(app.doc.project()),
    })
}

fn file_stem(app: &SimpleSimApp) -> String {
    app.doc.display_name().trim_end_matches(".ssim").to_owned()
}

impl SimpleSimApp {
    /// Opens or closes the Report window.
    pub fn toggle_report(&mut self) {
        self.report.open = !self.report.open;
        self.report.message = None;
    }

    /// Starts writing the report of the active study to `path` on a background thread.
    pub fn save_report(&mut self, path: PathBuf, ctx: &Context) {
        let Some(study) = self.doc.active_study().map(|s| s.id) else {
            self.report.message = Some("The project has no study to report on.".into());
            return;
        };
        let project = self.doc.project().clone();
        let results_stale =
            self.store.get(study).is_some() && !self.store.is_fresh(&project, study);
        let results = self
            .store
            .is_fresh(&project, study)
            .then(|| {
                self.store
                    .get(study)
                    .map(|r| std::sync::Arc::clone(&r.results))
            })
            .flatten();
        // On a fine area the camera is close to it: the report's plots are of the whole part.
        let camera = (self.results.fine_area().is_none()).then_some(self.view.camera);
        let logo = self.settings.report_logo.clone().map(PathBuf::from);
        let criterion = self.results.criterion();
        let advanced = self.settings.mode == UiMode::Advanced;
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        // A thread that cannot start drops the sender, which the window notices.
        let _ = simplesim_mesh::background::spawn("report", move || {
            let answer = report_pictures::write(&Request {
                project: &project,
                study,
                results,
                camera,
                logo: logo.as_deref(),
                criterion,
                results_stale,
                advanced,
            });
            let _ = tx.send(answer);
            repaint.request_repaint();
        });
        self.report.pending = Some((path, rx));
        self.report.message = Some("Making the report…".into());
    }

    /// Writes the finished report to its file. Call every frame.
    pub fn poll_report(&mut self) {
        let Some((path, rx)) = &self.report.pending else {
            return;
        };
        let Ok(answer) = rx.try_recv() else {
            return;
        };
        let path = path.clone();
        self.report.pending = None;
        self.report.message = Some(match answer {
            Ok(done) => match std::fs::write(&path, &done.pdf) {
                Ok(()) => {
                    let mut text = format!("Saved {}", path.display());
                    for note in &done.notes {
                        text.push(' ');
                        text.push_str(note);
                    }
                    self.status_note = format!("Saved {}", path.display());
                    text
                }
                Err(e) => format!("Could not write '{}': {e}", path.display()),
            },
            Err(why) => why,
        });
    }
}

fn pick_pdf(stem: &str) -> Option<PathBuf> {
    let mut path = rfd::FileDialog::new()
        .add_filter("PDF", &["pdf"])
        .set_file_name(format!("{stem} report.pdf"))
        .save_file()?;
    if path.extension().is_none() {
        path.set_extension("pdf");
    }
    Some(path)
}

fn pick_logo() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Picture", &["png", "jpg", "jpeg"])
        .pick_file()
}

fn text_row(ui: &mut Ui, label: &str, value: &mut String, hint: &str, focused: &mut bool) -> bool {
    let mut done = false;
    ui.horizontal(|ui| {
        ui.add_sized([70.0, 20.0], egui::Label::new(label));
        let r = ui.add(
            TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        *focused |= r.has_focus();
        done = r.lost_focus();
    });
    done
}

/// What the window says under the buttons about the results.
fn results_line(app: &SimpleSimApp) -> (String, bool) {
    match app.doc.active_study() {
        None => ("The project has no study yet.".into(), false),
        Some(study) => {
            let name = study.name.clone();
            if app.store.is_fresh(app.doc.project(), study.id) {
                (format!("The report is about study '{name}'."), true)
            } else if app.store.get(study.id).is_some() {
                (
                    format!(
                        "Study '{name}' has changed since its last run. Run it again to put \
                         current results in the report."
                    ),
                    false,
                )
            } else {
                (
                    format!(
                        "Study '{name}' has no results yet. The report will have the set-up \
                         only; run the study to add the results."
                    ),
                    false,
                )
            }
        }
    }
}

/// Draws the window while `app.report.open` is true.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    app.poll_report();
    if !app.report.open {
        return;
    }
    let mut draft = match app.report.draft.take() {
        Some(d) if app.report.editing => d,
        _ => app.doc.project().report.clone(),
    };
    let mut focused = false;
    let mut commit = false;
    let mut open = true;
    let busy = app.report.pending.is_some();
    let mode = app.settings.mode;
    let (line, _) = results_line(app);
    let mut chosen_logo: Option<Option<String>> = None;
    let mut save = false;
    Window::new(TITLE)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(430.0)
        .show(ctx, |ui| {
            ui.label(RichText::new("Title page").strong());
            commit |= text_row(ui, "Title", &mut draft.title, "Report title", &mut focused);
            commit |= text_row(ui, "Author", &mut draft.author, "Your name", &mut focused);
            commit |= text_row(
                ui,
                "Company",
                &mut draft.company,
                "Your company",
                &mut focused,
            );
            ui.horizontal(|ui| {
                ui.add_sized([70.0, 20.0], egui::Label::new("Logo"));
                match &app.settings.report_logo {
                    Some(path) => {
                        let name = std::path::Path::new(path)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.clone());
                        ui.label(name).on_hover_text(path);
                        if ui.button("Remove").clicked() {
                            chosen_logo = Some(None);
                        }
                    }
                    None => {
                        ui.label(RichText::new("none").weak());
                    }
                }
                if ui.button("Choose…").clicked()
                    && let Some(path) = pick_logo()
                {
                    chosen_logo = Some(Some(path.to_string_lossy().into_owned()));
                }
            });
            ui.label(
                RichText::new("The logo is remembered for every project (PNG or JPEG).")
                    .weak()
                    .size(11.0),
            );
            ui.add_space(6.0);
            ui.label(RichText::new("Results to show as pictures").strong());
            let mut shown = offered(mode);
            let component = component_offer(app);
            if let Some(plot) = component.filter(|p| !draft.plots.contains(p)) {
                shown.push(plot);
            }
            // Plots the project asks for that the window does not offer (set from the AI
            // connection or in Advanced mode) stay listed so they can be unticked.
            for plot in &draft.plots {
                if !shown.contains(plot) {
                    shown.push(*plot);
                }
            }
            ui.horizontal_wrapped(|ui| {
                for plot in shown {
                    let mut on = draft.plots.contains(&plot);
                    let name = simplesim_report::plot_title(app.doc.project(), &plot);
                    if ui.checkbox(&mut on, name).changed() {
                        if on {
                            draft.plots.push(plot);
                        } else {
                            draft.plots.retain(|p| *p != plot);
                        }
                        commit = true;
                    }
                }
            });
            if component.is_some() {
                ui.label(
                    RichText::new(
                        "For another component, choose it under \"Components in a coordinate \
                         system\" in the Results tab.",
                    )
                    .weak()
                    .size(11.0),
                );
            }
            ui.label(
                RichText::new("Each picture is drawn from the view you have in the 3D view now.")
                    .weak()
                    .size(11.0),
            );
            ui.add_space(6.0);
            ui.label(RichText::new("Notes").strong());
            let r = ui.add(
                TextEdit::multiline(&mut draft.notes)
                    .hint_text("Anything you want in the report: assumptions, what you decided.")
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            focused |= r.has_focus();
            commit |= r.lost_focus();
            ui.add_space(6.0);
            ui.label(RichText::new(&line).weak());
            ui.horizontal(|ui| {
                let can = !busy && app.doc.active_study().is_some();
                if ui
                    .add_enabled(can, egui::Button::new("Save as PDF…"))
                    .clicked()
                {
                    save = true;
                }
                if busy {
                    ui.spinner();
                }
            });
            if let Some(message) = &app.report.message {
                ui.label(message.as_str());
            }
        });
    if !open {
        app.report.open = false;
    }
    if let Some(logo) = chosen_logo {
        app.settings.report_logo = logo;
    }
    if commit && draft != app.doc.project().report {
        let settings = draft.clone();
        if let Err(e) = app.doc.apply(Command::SetReportSettings { settings }) {
            app.error = Some(e.to_string());
        }
    }
    app.report.editing = focused;
    app.report.draft = Some(draft);
    if save && let Some(path) = pick_pdf(&file_stem(app)) {
        app.save_report(path, ctx);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::settings::UiSettings;

    #[test]
    fn the_error_estimate_is_offered_in_advanced_mode_only() {
        assert!(!offered(UiMode::Simple).contains(&ReportPlot::ErrorEstimate));
        assert!(offered(UiMode::Advanced).contains(&ReportPlot::ErrorEstimate));
        assert!(offered(UiMode::Simple).contains(&ReportPlot::VonMises));
    }

    #[test]
    fn the_button_opens_and_closes_the_window_and_it_draws() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        assert!(!app.report.open);
        app.toggle_report();
        assert!(app.report.open);
        let ctx = Context::default();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| show(&mut app, ui.ctx()));
            out.textures_delta.clear();
        }
        // Nothing was typed, so the project's report settings are untouched.
        assert_eq!(app.doc.project().report, ReportSettings::default());
        app.toggle_report();
        assert!(!app.report.open);
    }

    #[test]
    fn saving_writes_the_pdf_on_a_thread_and_says_so() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        // Texts typed in the window go through the undoable command.
        app.doc
            .apply(Command::SetReportSettings {
                settings: ReportSettings {
                    title: "Window test".into(),
                    ..ReportSettings::default()
                },
            })
            .unwrap();
        assert!(app.doc.can_undo());
        assert!(
            app.doc.active_study().is_some(),
            "a new project has a study"
        );
        let path =
            std::env::temp_dir().join(format!("simplesim-report-test-{}.pdf", std::process::id()));
        app.save_report(path.clone(), &Context::default());
        assert_eq!(app.report.message.as_deref(), Some("Making the report…"));
        // Generous: a debug build on a slow CI runner can take many seconds (font subsetting).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while std::time::Instant::now() < deadline {
            app.poll_report();
            if app.report.pending.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(app.report.pending.is_none(), "the report never finished");
        let message = app.report.message.clone().unwrap();
        assert!(message.starts_with("Saved "), "{message}");
        assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"));
        let _ = std::fs::remove_file(&path);
    }
}
