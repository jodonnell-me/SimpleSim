//! Background runs: a study is solved on a worker thread so the window stays responsive.
//! The progress strip reads [`RunWorker::progress`]; Stop calls [`RunWorker::cancel`].
//!
//! [`SimpleSimApp`] glue lives here too ([`SimpleSimApp::start_run`],
//! [`SimpleSimApp::run_frame`], keyboard shortcuts) so `app.rs` only has small hooks.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::{Context, Key, Modifiers};
use simplesim_core::run::{Progress, RunControl, RunResults, RunStep};
use simplesim_core::{Command, FineModelId, MeshSettings, Project, StudyId, fine_model};
use simplesim_solver::{FineRequest, FineStudyRun, RunError, run_fine_study};

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::results::Plot;

/// Shown when a second run is asked for while one is still going.
pub const ALREADY_RUNNING: &str =
    "A run is already in progress. Wait for it to finish, or press Stop.";

/// What the progress strip shows about the latest run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RunStatus {
    /// No run yet in this project.
    #[default]
    Idle,
    /// A run is going.
    Running,
    /// The last run finished and its results are shown.
    Done,
    /// The last run was cancelled; the old results were kept.
    Cancelled,
    /// The last run failed; the text is plain English.
    Failed(String),
}

/// How a run ended, in plain terms for the window.
#[derive(Debug)]
pub enum Outcome {
    /// Results are ready (boxed: results are much larger than the other variants).
    /// `took` is the wall time from Run pressed to results ready.
    Finished {
        /// The results.
        results: Box<RunResults>,
        /// Mesh and solve time.
        took: Duration,
    },
    /// The user pressed Stop.
    Cancelled,
    /// The run failed; the text is plain English.
    Failed(String),
    /// A run of a fine model ended. Its full study may have run first (also when the fine
    /// model then failed or was cancelled).
    Fine {
        /// The fine model.
        model: FineModelId,
        /// What came out.
        run: Box<FineStudyRun>,
    },
}

/// What the worker sends back.
enum Done {
    Study(Box<Result<RunResults, RunError>>),
    Fine(Box<FineStudyRun>),
}

/// A run of a fine model.
#[derive(Debug, Clone, Copy)]
struct FineJob {
    model: FineModelId,
    /// A full run made first is the study's own (the study is not set to draft).
    full_is_own: bool,
}

/// A run on its worker thread.
struct Job {
    study: StudyId,
    fine: Option<FineJob>,
    control: RunControl,
    rx: Receiver<Done>,
    started: Instant,
}

/// The background run and what the window shows about it.
#[derive(Default)]
pub struct RunWorker {
    job: Option<Job>,
    /// What the progress strip shows.
    pub status: RunStatus,
    /// The study whose last run failed, until a later run of it finishes.
    failed_study: Option<StudyId>,
    /// The project's last undo description and saved state, as last seen.
    seen_project: Option<(Option<String>, bool)>,
    /// Tests: the mesher of fine model runs, so that they can cancel at a known place.
    #[cfg(test)]
    pub(crate) test_mesher: Option<Arc<TestMesher>>,
}

/// The mesher a test can put in the place of Gmsh.
#[cfg(test)]
pub(crate) type TestMesher = dyn simplesim_core::adaptive::StudyMesher + Send + Sync;

impl RunWorker {
    /// Nothing running, nothing to report.
    pub fn new() -> Self {
        Self::default()
    }

    /// True while a run is on its worker thread.
    pub fn is_running(&self) -> bool {
        self.job.is_some()
    }

    /// Starts `study` of a copy of `project` on a worker thread. Refused (with the
    /// message) while another run is going.
    pub fn start(&mut self, project: &Project, study: StudyId) -> Result<(), String> {
        if self.is_running() {
            return Err(ALREADY_RUNNING.into());
        }
        let project = project.clone();
        self.spawn(study, None, move |control| {
            Done::Study(Box::new(solve_study(&project, study, control)))
        });
        Ok(())
    }

    /// Starts the fine model `model` of a copy of `project` on a worker thread, its full
    /// study first when none of the runs in `full` is current. Refused (with the message)
    /// while another run is going.
    pub fn start_fine(
        &mut self,
        project: &Project,
        model: FineModelId,
        full: Vec<Arc<RunResults>>,
    ) -> Result<(), String> {
        if self.is_running() {
            return Err(ALREADY_RUNNING.into());
        }
        let Some((study, _)) = project.fine_model(model) else {
            return Err("This fine model is no longer in the project.".into());
        };
        let study = study.id;
        let job = FineJob {
            model,
            full_is_own: !fine_model::full_study_is_draft(project, study),
        };
        let project = project.clone();
        #[cfg(test)]
        let other = self.test_mesher.clone();
        self.spawn(study, Some(job), move |control| {
            let full: Vec<&RunResults> = full.iter().map(|r| &**r).collect();
            let request = FineRequest { model, full: &full };
            #[cfg(test)]
            if let Some(mesher) = other {
                return Done::Fine(Box::new(run_fine_study(
                    &project, &request, &*mesher, control,
                )));
            }
            let mesher = simplesim_mesh::GmshMesher;
            Done::Fine(Box::new(run_fine_study(
                &project, &request, &mesher, control,
            )))
        });
        Ok(())
    }

    fn spawn(
        &mut self,
        study: StudyId,
        fine: Option<FineJob>,
        work: impl FnOnce(&RunControl) -> Done + Send + 'static,
    ) {
        let control = RunControl::new();
        let worker_control = control.clone();
        let (tx, rx) = mpsc::channel();
        // A thread that cannot start drops the sender, which the window notices.
        let _ = simplesim_mesh::background::spawn("run", move || {
            // The window may have closed the run already: nobody is listening then.
            let _ = tx.send(work(&worker_control));
        });
        self.job = Some(Job {
            study,
            fine,
            control,
            rx,
            started: Instant::now(),
        });
        self.status = RunStatus::Running;
    }

    /// Asks the running study to stop as soon as it can. Nothing happens when idle.
    pub fn cancel(&self) {
        if let Some(job) = &self.job {
            job.control.cancel();
        }
    }

    /// The study that is being run, if any. A fine model's run counts only while its full
    /// study runs first with the study's own settings: otherwise the study's results are
    /// not being made.
    pub fn running_study(&self) -> Option<StudyId> {
        let job = self.job.as_ref()?;
        match job.fine {
            None => Some(job.study),
            Some(f) => (f.full_is_own
                && job.control.progress().step == Some(RunStep::FullStudyFirst))
            .then_some(job.study),
        }
    }

    /// The fine model being run, if the run is one of a fine model.
    pub fn running_fine(&self) -> Option<FineModelId> {
        self.job.as_ref()?.fine.map(|f| f.model)
    }

    /// The study whose last run failed, if that failure has not been followed by a
    /// finished run of the same study.
    pub fn failed_study(&self) -> Option<StudyId> {
        self.failed_study
    }

    /// Turns a Cancelled or Failed strip message back to Idle, so the latest note shows
    /// again.
    pub fn clear_outcome(&mut self) {
        if matches!(self.status, RunStatus::Cancelled | RunStatus::Failed(_)) {
            self.status = RunStatus::Idle;
        }
    }

    /// Called once per frame with the project's latest undo description and saved state.
    /// When either changes (a command was applied, undone or saved), an old Cancelled or
    /// Failed message is cleared.
    pub fn note_project(&mut self, undo: Option<&str>, modified: bool) {
        let now = (undo.map(str::to_owned), modified);
        if self.seen_project.as_ref().is_some_and(|prev| *prev != now) {
            self.clear_outcome();
        }
        self.seen_project = Some(now);
    }

    /// Latest progress of the running job (the default while idle).
    pub fn progress(&self) -> Progress {
        self.job
            .as_ref()
            .map(|j| j.control.progress())
            .unwrap_or_default()
    }

    /// Time since the running job started.
    pub fn elapsed(&self) -> Option<Duration> {
        self.job.as_ref().map(|j| j.started.elapsed())
    }

    /// Takes the finished run's outcome if it has arrived, and updates [`RunWorker::status`].
    pub fn poll(&mut self) -> Option<Outcome> {
        let study = self.job.as_ref()?.study;
        let started = self.job.as_ref()?.started;
        let fine = self.job.as_ref()?.fine;
        let received = self.job.as_ref()?.rx.try_recv();
        let lost = || "The run stopped unexpectedly. Try Run again.".to_string();
        let outcome = match received {
            Ok(Done::Study(result)) => match *result {
                Ok(results) => Outcome::Finished {
                    results: Box::new(results),
                    took: started.elapsed(),
                },
                Err(RunError::Cancelled) => Outcome::Cancelled,
                Err(e) => Outcome::Failed(e.to_string()),
            },
            Ok(Done::Fine(run)) => match fine {
                Some(f) => Outcome::Fine {
                    model: f.model,
                    run,
                },
                None => Outcome::Failed(lost()),
            },
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Outcome::Failed(lost()),
        };
        self.job = None;
        self.status = match &outcome {
            Outcome::Finished { .. } => RunStatus::Done,
            Outcome::Cancelled => RunStatus::Cancelled,
            Outcome::Failed(message) => RunStatus::Failed(message.clone()),
            Outcome::Fine { run, .. } => match &run.result {
                Ok(_) => RunStatus::Done,
                Err(RunError::Cancelled) => RunStatus::Cancelled,
                Err(e) => RunStatus::Failed(e.to_string()),
            },
        };
        match &outcome {
            Outcome::Finished { .. } if self.failed_study == Some(study) => {
                self.failed_study = None
            }
            Outcome::Failed(_) if fine.is_none() => self.failed_study = Some(study),
            // A full run made for a fine model finished: the study's failure is over.
            Outcome::Fine { run, .. }
                if self.failed_study == Some(study)
                    && run.new_full.is_some()
                    && fine.is_some_and(|f| f.full_is_own) =>
            {
                self.failed_study = None
            }
            _ => {}
        }
        Some(outcome)
    }

    /// Forgets the run when another project is opened or started: cancels it and clears
    /// the status.
    pub fn reset(&mut self) {
        self.cancel();
        self.job = None;
        self.status = RunStatus::Idle;
        self.failed_study = None;
    }
}

/// Solves `study` of `project` on this thread: 3D studies with the part mesher, 2D studies
/// (plane stress, plane strain, axisymmetric) with the section mesher, with adaptive meshing
/// when the study asks for it. Used by the
/// background run and by `simplesim --screenshot --run`.
pub fn solve_study(
    project: &Project,
    study: StudyId,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    simplesim_solver::adaptive::run(project, study, &simplesim_mesh::GmshMesher, control)
}

/// Seconds as plain English for the progress strip: "Elapsed 12 s".
pub fn elapsed_text(elapsed: Duration) -> String {
    format!("Elapsed {} s", elapsed.as_secs())
}

impl SimpleSimApp {
    /// Runs the active study (Run button, F5, and the re-run button).
    pub fn start_run(&mut self) {
        let Some(study) = self.doc.active_study().map(|s| s.id) else {
            self.error = Some("There is no study to run.".into());
            return;
        };
        if self.design.is_running() {
            self.error = Some(crate::design::BUSY.into());
            return;
        }
        if crate::shell_measure::is_busy(self) {
            self.status_note =
                "Still measuring the thickness of a shell. Run again when that is done.".into();
            return;
        }
        if crate::joint_search::waiting(self) {
            self.status_note = "Still finding joints. Run again when that is done.".into();
            return;
        }
        match self.run.start(self.doc.project(), study) {
            Ok(()) => self.status_note = "Running the study".into(),
            Err(message) => self.error = Some(message),
        }
    }

    /// Another project was opened or started: cancels any run and forgets the results.
    pub fn forget_run(&mut self) {
        self.run.reset();
        self.results.reset();
        self.store.clear();
        self.fine.reset();
        self.auto.reset();
        self.design.reset();
        self.compare.leave();
    }

    /// Stop: cancels the run. The old results stay.
    pub fn stop_run(&mut self) {
        self.auto.queue.clear();
        self.agent.fine_queue.clear();
        self.auto.logic.cancel_wait();
        if self.design.is_running() {
            self.stop_design_run();
        } else if self.run.is_running() {
            self.run.cancel();
            self.status_note = "Stopping the run".into();
        } else {
            self.status_note = "Nothing is running".into();
        }
    }

    /// The "Re-run at high quality" button: switches the active study's mesh to Tet10
    /// (through a command, so it can be undone) and runs it.
    pub fn rerun_high_quality(&mut self) {
        let Some(study) = self.doc.active_study().map(|s| s.id) else {
            return;
        };
        let current = self
            .doc
            .project()
            .study(study)
            .and_then(|s| self.doc.project().mesh_cell(s.mesh_cell))
            .map(|c| c.settings.clone())
            .unwrap_or_default();
        let settings = MeshSettings {
            element: simplesim_core::ElementOrder::Quadratic,
            ..current
        };
        match self.doc.apply(Command::SetMeshSettings { study, settings }) {
            Ok(_) => self.start_run(),
            Err(e) => self.error = Some(format!("Could not change the mesh. {e}")),
        }
    }

    /// Handles the run and results toolbar actions.
    pub fn run_action(&mut self, action: Action) {
        match action {
            Action::Run => self.start_run(),
            Action::Stop => self.stop_run(),
            Action::RunAllStale => self.run_all_stale(),
            Action::PlotVonMises => self.select_plot(Plot::VonMises),
            Action::PlotDisplacement => self.select_plot(Plot::Displacement),
            Action::PlotFactorOfSafety => self.select_plot(Plot::FactorOfSafety),
            Action::PlotMeshQuality => self.select_plot(Plot::MeshQuality),
            Action::PlotPrincipalP1 => self.select_plot(Plot::PrincipalP1),
            Action::PlotPrincipalP2 => self.select_plot(Plot::PrincipalP2),
            Action::PlotPrincipalP3 => self.select_plot(Plot::PrincipalP3),
            Action::PlotTresca => self.select_plot(Plot::Tresca),
            Action::Plot2d(plot) => self.select_plot(plot),
            _ => {}
        }
    }

    /// Plot ▾ menu: show `plot` (and tick it in the cycle).
    fn select_plot(&mut self, plot: Plot) {
        if plot == Plot::Component {
            // From the Plot menu: what the Results tab has chosen (or starts from).
            let project = self.doc.project();
            let rc = self.results.component_draft(project);
            if let Err(why) = self.results.show_component(project, rc) {
                self.status_note = why;
            }
            return;
        }
        if let Some(reason) = self.results.unavailable_reason(plot) {
            self.status_note = reason;
            return;
        }
        self.results.select(plot);
    }

    /// Esc clears the probe. (F5 and the arrow keys are in the binding table,
    /// `crate::keys`.) Called after the dialog check.
    pub fn run_shortcuts(&mut self, ctx: &Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.results.clear_probe();
        }
    }

    /// Once per frame: collects a finished run, keeps the progress strip ticking, passes
    /// probe clicks to the results and updates the 3D view to match the results.
    pub fn run_frame(&mut self, ctx: &Context) {
        self.run
            .note_project(self.doc.undo_description(), self.doc.is_modified());
        let mut ended = None;
        // Read before the run is collected: a run the user started shows its results.
        let manual = self.auto.logic.auto_job().is_none();
        if let Some(outcome) = self.run.poll() {
            ended = Some(match &outcome {
                Outcome::Finished { took, .. } => crate::auto_rerun::RunEnd::Finished(*took),
                Outcome::Fine { run, .. } if run.result.is_ok() => {
                    crate::auto_rerun::RunEnd::Finished(Duration::ZERO)
                }
                _ => crate::auto_rerun::RunEnd::Stopped,
            });
            match outcome {
                Outcome::Finished { results, took } => {
                    let study = results.study;
                    self.store.insert(study, Arc::new(*results), took);
                    if manual && self.doc.active_study().is_some_and(|s| s.id == study) {
                        self.fine.viewing = None;
                    }
                    self.status_note = "Run finished".into();
                    self.recovery.request_write();
                }
                // The old results stay on screen.
                Outcome::Cancelled => self.status_note = "Run cancelled".into(),
                Outcome::Failed(message) => {
                    self.status_note = "The run failed".into();
                    self.error = Some(message);
                }
                Outcome::Fine { model, run } => crate::fine::finished(self, model, *run),
            }
        }
        self.auto_frame(ctx, ended);
        if self.run.is_running() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        // Each study keeps its latest results; the panel follows the active study.
        self.store.prune(self.doc.project());
        let active = self.doc.active_study().map(|s| s.id);
        let stored = active.and_then(|id| self.store.get(id));
        // A design run the user clicked is shown while its base study is the active one.
        let design_view = self.design.viewed().filter(|_| {
            self.design
                .viewing
                .and_then(|(d, _)| self.doc.project().design_study(d))
                .is_some_and(|d| Some(d.study) == active)
        });
        match design_view {
            Some(results) => {
                self.fine.viewing = None;
                self.results.show_design_run(results, &mut self.view);
            }
            None => {
                self.results.end_design_run();
                match crate::fine::shown(&mut self.fine, self.doc.project(), active) {
                    Some(s) => self.results.show_fine(
                        s.model,
                        s.results,
                        s.full,
                        s.scale_from.as_deref(),
                        &mut self.view,
                    ),
                    None => self.results.show_stored(stored, &mut self.view),
                }
            }
        }

        // Probe clicks come from the 3D view; keep every other event for the editors.
        for event in self.view.take_events() {
            match event {
                crate::view3d::ViewEvent::NodeProbe { node, point, value } => {
                    // A diagram asking for a point takes the click. The exploded view and
                    // the deformed shape move what is drawn: the point is the node's own.
                    let at = (self.results.results())
                        .and_then(|r| r.mesh.nodes.get(node))
                        .copied()
                        .unwrap_or(point);
                    // While the graphs along beams are open, a click on a beam chooses it.
                    if self.beam_graphs.open
                        && let Some(crate::results::thin_draw::DrawnOn::Beam(frame, beam, _)) =
                            (self.results.thin_drawn()).and_then(|d| d.on.get(node).copied())
                    {
                        self.beam_graphs.beam = Some((frame, beam));
                    }
                    if !crate::diagram::take_pick(self, at) {
                        self.results.set_probe(node, point, value);
                    }
                }
                other => self.view.push_event(other),
            }
        }

        let color_map = self.settings.color_map;
        let hidden = crate::editors::is_open(self)
            || self.measure.open
            || self.setup.choose_bodies.is_some();
        let advanced = self.settings.mode == crate::settings::UiMode::Advanced;
        self.results.set_advanced(advanced);
        self.results
            .sync(self.doc.project(), &mut self.view, color_map, hidden);
        crate::fine::view::after_sync(self);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_new_worker_is_idle() {
        let mut w = RunWorker::new();
        assert!(!w.is_running());
        assert_eq!(w.status, RunStatus::Idle);
        assert!(w.poll().is_none());
    }

    #[test]
    fn a_project_change_clears_an_old_failure_message() {
        let mut w = RunWorker::new();
        w.note_project(None, false);
        w.status = RunStatus::Failed("The part could not be meshed.".into());
        w.note_project(None, false);
        assert!(matches!(w.status, RunStatus::Failed(_)));
        w.note_project(Some("Add fixture 'Wall'"), true);
        assert_eq!(w.status, RunStatus::Idle);
    }

    #[test]
    fn elapsed_is_plain_english() {
        assert_eq!(elapsed_text(Duration::from_secs(12)), "Elapsed 12 s");
    }
}
