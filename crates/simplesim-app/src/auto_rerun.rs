//! Automatic re-run and "Run all studies that need a re-run".
//!
//! After a change that makes the active study out of date, a study whose last run took
//! [`MAX_AUTO_SECONDS`] or less runs again by itself, [`DEBOUNCE`] after the last change.
//! A study with adaptive meshing never does ([`may_rerun_by_itself`]).
//! The decision logic ([`AutoRerun::update`]) is pure: it is given the time and what the
//! window knows, and says what to do, so it is tested here without a window. The glue to
//! [`SimpleSimApp`] is at the bottom.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use simplesim_core::run::study_inputs_hash;
use simplesim_core::{Project, StudyId};

use crate::app::SimpleSimApp;
use crate::results::ResultsStore;

/// Runs that took longer than this are never started by themselves.
pub const MAX_AUTO_SECONDS: f64 = 10.0;
/// How long to wait after the last change before an automatic run starts.
pub const DEBOUNCE: Duration = Duration::from_secs(1);
/// The label of the switch in the Run ▾ menu.
pub const SWITCH_LABEL: &str = "Re-run automatically (runs of 10 s or less)";
/// Shown over the results while an automatic re-run is waiting or running.
pub const RERUNNING: &str = "Out of date – re-running…";

/// What the last stored run of the active study looks like.
#[derive(Debug, Clone, Copy)]
pub struct StoredInfo<'a> {
    /// The inputs hash the results were made from.
    pub hash: &'a str,
    /// How long that run took.
    pub took: Duration,
}

/// What the window knows this frame.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    /// Time on any steady clock (a fake one in tests).
    pub now: Duration,
    /// The "Re-run automatically" switch.
    pub enabled: bool,
    /// The active study.
    pub active: Option<StudyId>,
    /// The active study's inputs hash now (names are not part of it).
    pub hash: Option<&'a str>,
    /// The active study's stored run, if it has one.
    pub stored: Option<StoredInfo<'a>>,
    /// The study on the worker thread, if a run is going.
    pub running: Option<StudyId>,
}

/// What the window should do after [`AutoRerun::update`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Nothing.
    Nothing,
    /// Start a run of this study (an automatic one).
    Start(StudyId),
    /// Cancel the automatic run that is going; a new one follows a second later.
    Cancel,
}

/// The decision logic of the automatic re-run.
#[derive(Debug, Default)]
pub struct AutoRerun {
    /// The active study and its hash as of the last frame.
    seen: Option<(StudyId, String)>,
    /// When the wait ends.
    due: Option<Duration>,
    /// The study of the automatic run that is going.
    auto_job: Option<StudyId>,
}

impl AutoRerun {
    /// A fresh state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets everything (another project was opened or started).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// True while an automatic re-run is running, or waiting for its second and going to
    /// start (the results then show "Out of date – re-running…").
    pub fn is_rerunning(&self, f: &Frame<'_>) -> bool {
        self.auto_job.is_some_and(|job| Some(job) == f.active)
            || (f.enabled && self.due.is_some() && eligible(f))
    }

    /// The study of the automatic run that is going.
    pub fn auto_job(&self) -> Option<StudyId> {
        self.auto_job
    }

    /// Tells the logic the run ended (finished, cancelled or failed). Returns true when
    /// it was an automatic run.
    pub fn run_ended(&mut self) -> bool {
        self.auto_job.take().is_some()
    }

    /// Forgets a wait that has not ended (Stop was pressed): no run starts by itself
    /// until the next change.
    pub fn cancel_wait(&mut self) {
        self.due = None;
    }

    /// Tells the logic that a run it asked for could not start.
    pub fn start_failed(&mut self) {
        self.auto_job = None;
    }

    /// Once per frame. A change of the active study's inputs (a command, undo or redo; not
    /// a rename) starts the wait; a further change restarts it. When the wait ends, the
    /// run starts if the switch is on, the study has results that are out of date and its
    /// last run took 10 s or less. A study that never ran is never started. A manual run
    /// is never cancelled; the wait just goes on until it is over.
    pub fn update(&mut self, f: &Frame<'_>) -> Decision {
        let mut decision = Decision::Nothing;
        let now_seen = f.active.zip(f.hash).map(|(s, h)| (s, h.to_owned()));
        let changed = match (&self.seen, &now_seen) {
            (Some((a, ha)), Some((b, hb))) => a == b && ha != hb,
            _ => false,
        };
        // Another active study: a new wait is not needed for its older changes.
        if self.seen.as_ref().map(|s| s.0) != now_seen.as_ref().map(|s| s.0) {
            self.due = None;
        }
        self.seen = now_seen;

        if !f.enabled {
            self.due = None;
            return Decision::Nothing;
        }
        if changed {
            self.due = Some(f.now + DEBOUNCE);
            if self.auto_job.is_some() && self.auto_job == f.active && f.running == f.active {
                decision = Decision::Cancel;
            }
        }
        if decision == Decision::Nothing
            && self.due.is_some_and(|due| f.now >= due)
            && f.running.is_none()
        {
            self.due = None;
            if let Some(study) = f.active.filter(|_| eligible(f)) {
                self.auto_job = Some(study);
                return Decision::Start(study);
            }
        }
        decision
    }
}

/// Whether a study may be run again without asking: not one with adaptive meshing, whose
/// passes can take many times as long as the last run (owner decision 2026-12-21).
pub fn may_rerun_by_itself(project: &Project, study: StudyId) -> bool {
    project
        .study(study)
        .and_then(|s| project.mesh_cell(s.mesh_cell))
        .is_some_and(|m| m.settings.adaptive.is_none())
}

/// True when the active study has results that are out of date and its last run was short.
fn eligible(f: &Frame<'_>) -> bool {
    match (f.hash, f.stored) {
        (Some(hash), Some(s)) => hash != s.hash && s.took.as_secs_f64() <= MAX_AUTO_SECONDS,
        _ => false,
    }
}

/// "Re-ran automatically in 3 s".
pub fn finished_text(took: Duration) -> String {
    format!(
        "Re-ran automatically in {} s",
        (took.as_secs_f64().round() as u64).max(1)
    )
}

/// The queue of "Run all studies that need a re-run".
#[derive(Debug, Default)]
pub struct RunQueue {
    waiting: VecDeque<StudyId>,
    total: usize,
    started: usize,
}

impl RunQueue {
    /// An empty queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues every study that has a part and is out of date or never run, in study
    /// order. Returns how many were queued.
    pub fn fill(&mut self, project: &Project, store: &ResultsStore) -> usize {
        self.waiting = project
            .studies
            .iter()
            .filter(|s| {
                (s.part.is_some() || !s.frames().is_empty()) && !store.is_fresh(project, s.id)
            })
            .map(|s| s.id)
            .collect();
        self.total = self.waiting.len();
        self.started = 0;
        self.total
    }

    /// Adds one study at the end of the queue (a run the user accepted while another run
    /// was going). Nothing changes if it is already waiting.
    pub fn push(&mut self, study: StudyId) {
        if self.waiting.contains(&study) {
            return;
        }
        self.waiting.push_back(study);
        self.total += 1;
    }

    /// True if `study` waits in the queue.
    pub fn contains(&self, study: StudyId) -> bool {
        self.waiting.contains(&study)
    }

    /// Takes the next study to run.
    pub fn take_next(&mut self) -> Option<StudyId> {
        let study = self.waiting.pop_front()?;
        self.started += 1;
        Some(study)
    }

    /// Empties the queue (Stop, a failed run, another project).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// True while studies are waiting or one of the queue is running.
    pub fn is_active(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// How many studies wait.
    pub fn len(&self) -> usize {
        self.waiting.len()
    }

    /// True when nothing waits.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// "Study 2 of 3" while the queue is going (also while its last study runs).
    pub fn progress_text(&self) -> Option<String> {
        (self.total > 1 && self.started > 0)
            .then(|| format!("Study {} of {}", self.started, self.total))
    }
}

/// App state of this module.
#[derive(Debug)]
pub struct AutoState {
    /// The decision logic.
    pub logic: AutoRerun,
    /// "Run all studies that need a re-run".
    pub queue: RunQueue,
    /// True while the results of the active study are being re-run automatically.
    pub rerunning: bool,
    epoch: Instant,
}

impl Default for AutoState {
    fn default() -> Self {
        Self {
            logic: AutoRerun::new(),
            queue: RunQueue::new(),
            rerunning: false,
            epoch: Instant::now(),
        }
    }
}

impl AutoState {
    /// A fresh state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets everything (another project was opened or started).
    pub fn reset(&mut self) {
        self.logic.reset();
        self.queue.clear();
        self.rerunning = false;
    }
}

impl SimpleSimApp {
    /// Run ▾ → "Run all studies that need a re-run".
    pub fn run_all_stale(&mut self) {
        if self.run.is_running() {
            self.error = Some(crate::run::ALREADY_RUNNING.into());
            return;
        }
        let queued = self.auto.queue.fill(self.doc.project(), &self.store);
        if queued == 0 {
            self.status_note = "Every study is up to date".into();
            return;
        }
        self.start_next_queued();
    }

    /// Starts the next queued study, if the worker is free.
    pub(crate) fn start_next_queued(&mut self) {
        if self.run.is_running() {
            return;
        }
        // The queue waits for the joints: `auto_frame` comes back to it.
        if !self.auto.queue.is_empty() && crate::joint_search::waiting(self) {
            self.status_note = "Still finding joints. The studies run when that is done.".into();
            return;
        }
        while let Some(study) = self.auto.queue.take_next() {
            match self.run.start(self.doc.project(), study) {
                Ok(()) => {
                    self.status_note = "Running the study".into();
                    return;
                }
                Err(message) => {
                    self.error = Some(message);
                    self.auto.queue.clear();
                }
            }
        }
    }

    /// Once per frame, after a finished run was collected: the queue goes on with its next
    /// study and the automatic re-run decides whether to start or cancel a run.
    pub fn auto_frame(&mut self, ctx: &egui::Context, run_ended: Option<RunEnd>) {
        let was_auto = run_ended.is_some() && self.auto.logic.run_ended();
        match run_ended {
            Some(RunEnd::Finished(took)) => {
                if was_auto {
                    self.status_note = finished_text(took);
                }
                self.start_next_queued();
            }
            Some(RunEnd::Stopped) => {
                self.auto.queue.clear();
                self.agent.fine_queue.clear();
            }
            // Studies left waiting for the joints.
            None if !self.auto.queue.is_empty() => self.start_next_queued(),
            None => {}
        }
        self.start_queued_fine();

        let searching = crate::joint_search::waiting(self);
        let project = self.doc.project();
        let active = self.doc.active_study().map(|s| s.id);
        let hash = active.and_then(|id| study_inputs_hash(project, id));
        let stored = active.and_then(|id| self.store.get(id));
        let frame = Frame {
            now: self.auto.epoch.elapsed(),
            enabled: self.settings.auto_rerun
                && active.is_none_or(|id| may_rerun_by_itself(project, id)),
            active,
            hash: hash.as_deref(),
            stored: stored.map(|s| StoredInfo {
                hash: &s.results.inputs_hash,
                took: s.took,
            }),
            // No run starts by itself while the joints are being found: it waits.
            // A fine model's run also keeps the worker busy.
            running: (self.run.running_study())
                .or_else(|| active.filter(|_| searching || self.run.is_running())),
        };
        let decision = self.auto.logic.update(&frame);
        match decision {
            Decision::Nothing => {}
            Decision::Cancel => self.run.cancel(),
            Decision::Start(study) => match self.run.start(self.doc.project(), study) {
                Ok(()) => self.status_note = "Re-running automatically".into(),
                Err(message) => {
                    self.auto.logic.start_failed();
                    self.error = Some(message);
                }
            },
        }
        self.auto.rerunning = self.auto.logic.is_rerunning(&frame);
        if self.auto.rerunning {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

/// The small arrow next to Run: the Run ▾ menu. The switch is a personal setting
/// (`UiSettings::auto_rerun`), not a project change, so it is not a command.
pub fn run_menu(app: &mut SimpleSimApp, ui: &mut egui::Ui) {
    use crate::ui_help::{self, ids};
    let menu = ui.menu_button(
        egui::RichText::new(egui_phosphor::regular::CARET_DOWN).size(12.0),
        |ui| {
            let r = ui.button("Run active study    F5");
            if ui_help::meta(ui, r, ids::RUN_ACTIVE).clicked() {
                app.pending_action = Some(crate::actions::Action::Run);
                ui.close();
            }
            let r = ui.button(crate::actions::Action::RunAllStale.label());
            let id = ui_help::action_id(crate::actions::Action::RunAllStale);
            if ui_help::meta(ui, r, id).clicked() {
                app.pending_action = Some(crate::actions::Action::RunAllStale);
                ui.close();
            }
            ui.separator();
            let r = ui.checkbox(&mut app.settings.auto_rerun, SWITCH_LABEL);
            ui_help::meta(ui, r, ids::RUN_AUTO);
            ui.separator();
            crate::layout::free_parts::menu(app, ui);
        },
    );
    ui_help::meta(ui, menu.response, ids::RUN_MENU);
}

/// How a run ended, as far as this module cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    /// Results arrived; the run took this long.
    Finished(Duration),
    /// Cancelled or failed.
    Stopped,
}

#[cfg(test)]
#[path = "auto_rerun_tests.rs"]
mod tests;
