//! The AI assistant in the window: its pending suggestions, log and questions
//! ([`simplesim_core::Assistant`]), the connected AI programs, and the glue that applies
//! or rejects a suggestion through the normal undo history.
//!
//! Apply runs the suggestion's commands as one undo step of the open project (Ctrl+Z undoes
//! it). A suggested run starts only after Apply, through the same code as the Run button.

pub mod ask;
pub mod picture;

use std::time::{Instant, SystemTime};

use simplesim_core::{Applied, Assistant, FineModelId, StudyId, SuggestionId};

use crate::app::SimpleSimApp;

pub mod status;

/// An AI program connected to this window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInfo {
    /// Its name, from its `initialize` ("claude-ai", "claude-code").
    pub name: String,
    /// When it connected.
    pub connected_at: SystemTime,
}

/// A small note that a new suggestion arrived (it never opens anything).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// What it says.
    pub text: String,
    /// When it appeared.
    pub since: Instant,
}

/// The assistant state of the window (not saved in the project file).
#[derive(Debug)]
pub struct AgentState {
    /// Pending suggestions, their log and the questions.
    pub assistant: Assistant,
    /// The suggestion whose ghost preview is shown.
    pub selected: Option<SuggestionId>,
    /// The AI programs connected now.
    pub clients: Vec<ClientInfo>,
    /// The note about a new suggestion, while it shows.
    pub toast: Option<Toast>,
    /// The pipe the AI programs connect through (also tells whether another window
    /// holds the connection, or why it could not start).
    pub connection: server::Connection,
    /// Requests for a picture of the 3D view, answered at the end of the frame's pump.
    pub picture_requests: Vec<server::PictureRequest>,
    /// The window screenshot that is on its way for the waiting requests, if any.
    pub(crate) capture: Option<picture::Capture>,
    /// How long a window screenshot may take.
    pub(crate) picture_timeout: std::time::Duration,
    /// How many unseen suggestions the toast has already told about.
    pub toasted: usize,
    /// Screenshots only: the bridge program's path to show in "How to connect" instead of
    /// the real one.
    pub bridge_override: Option<String>,
    /// Accepted runs of fine models that wait for the current run to end.
    pub(crate) fine_queue: Vec<FineModelId>,
    /// The ghost preview of the selected suggestion.
    pub ghost: crate::view3d::ghost::GhostState,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            assistant: Assistant::default(),
            selected: None,
            clients: Vec::new(),
            toast: None,
            connection: server::Connection::default(),
            picture_requests: Vec::new(),
            capture: None,
            picture_timeout: picture::CAPTURE_TIMEOUT,
            toasted: 0,
            bridge_override: None,
            fine_queue: Vec::new(),
            ghost: Default::default(),
        }
    }
}

impl AgentState {
    /// Nothing pending, nobody connected.
    pub fn new() -> Self {
        Self::default()
    }
}

impl SimpleSimApp {
    /// Apply on a suggestion: its commands become one undo step, or its run starts (or
    /// waits for the current run). Sets the status note and returns what happened.
    pub fn apply_suggestion(&mut self, id: SuggestionId) -> Result<Applied, String> {
        let summary = self
            .agent
            .assistant
            .get(id)
            .map(|s| s.summary.clone())
            .unwrap_or_default();
        let result = self.agent.assistant.apply(id, self.doc.session_mut());
        if self.agent.selected == Some(id) {
            self.agent.selected = None;
        }
        match &result {
            Ok(Applied::Changed { description }) => {
                self.status_note = format!("Applied: {description}");
            }
            Ok(Applied::RunRequested { study }) => self.run_requested(*study, &summary),
            Ok(Applied::FineRunRequested { model }) => self.fine_run_requested(*model, &summary),
            Ok(Applied::DesignRunRequested { design }) => self.start_design_run(*design),
            Err(why) if summary.is_empty() => self.status_note = why.clone(),
            Err(why) => self.status_note = format!("Could not apply: {summary}. {why}"),
        }
        result
    }

    /// Reject on a suggestion: logged, nothing changes. False if it was not pending.
    pub fn reject_suggestion(&mut self, id: SuggestionId) -> bool {
        let summary = self.agent.assistant.get(id).map(|s| s.summary.clone());
        let rejected = self.agent.assistant.reject(id);
        if self.agent.selected == Some(id) {
            self.agent.selected = None;
        }
        if let (true, Some(summary)) = (rejected, summary) {
            self.status_note = format!("Rejected: {summary}");
        }
        rejected
    }

    /// Apply all: every pending suggestion in order, each its own undo step. A run starts
    /// when its turn comes (with the changes before it), or waits for the current run.
    pub fn apply_all_suggestions(&mut self) -> Vec<(SuggestionId, Result<Applied, String>)> {
        let ids: Vec<SuggestionId> = self
            .agent
            .assistant
            .pending()
            .iter()
            .map(|s| s.id)
            .collect();
        let mut notes = Vec::new();
        let results: Vec<_> = ids
            .into_iter()
            .map(|id| {
                let own = self.agent.assistant.get(id).map(|s| s.notes.clone());
                let result = self.apply_suggestion(id);
                if result.is_ok() {
                    notes.extend(own.unwrap_or_default());
                }
                (id, result)
            })
            .collect();
        let failed = results.iter().filter(|(_, r)| r.is_err()).count();
        if results.len() > 1 {
            self.status_note = if failed == 0 {
                format!("Applied {} suggestions", results.len())
            } else {
                format!(
                    "Applied {} of {} suggestions; see the log",
                    results.len() - failed,
                    results.len()
                )
            };
            self.status_note = simplesim_core::command::with_notes(&self.status_note, &notes);
        }
        results
    }

    /// Undo on log entry `index`: the normal undo, allowed only while that change is the
    /// newest undo step. Otherwise nothing changes and the reason is returned.
    pub fn undo_log_entry(&mut self, index: usize) -> Result<String, String> {
        let result = self
            .agent
            .assistant
            .undo_entry(index, self.doc.session_mut());
        match &result {
            Ok(description) => {
                self.setup.close_editor();
                self.status_note = format!("Undid: {description}");
            }
            Err(why) => self.status_note = why.clone(),
        }
        result
    }

    /// Once per frame: the Agent tab being open marks suggestions as seen; new ones
    /// otherwise raise the toast (never a tab change); the selection always points at a
    /// pending suggestion (the first one when none was chosen).
    pub(crate) fn agent_frame(&mut self, ctx: &egui::Context) {
        let selected_ok = self
            .agent
            .selected
            .is_some_and(|id| self.agent.assistant.get(id).is_some());
        if !selected_ok {
            self.agent.selected = self.agent.assistant.pending().first().map(|s| s.id);
        }
        let open = self.right_tab == crate::app::RightTab::Agent;
        if self.agent.note_arrivals(open, Instant::now()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// Another project was opened, started or restored: the suggestions and questions were
    /// about the old one.
    pub(crate) fn agent_new_project(&mut self, reason: &str) {
        self.agent.assistant.clear_for_new_project(reason);
        self.agent.selected = None;
        self.agent.toast = None;
        self.agent.fine_queue.clear();
    }

    /// Starts an accepted run of a fine model like its Run button (making its study the
    /// active one first), or keeps it until the current run has ended.
    fn fine_run_requested(&mut self, model: FineModelId, summary: &str) {
        let Some((study, _)) = self.doc.project().fine_model(model) else {
            return;
        };
        let study = study.id;
        self.doc.set_active_study(study);
        self.agent.fine_queue.push(model);
        if self.run.is_running() || self.design.is_running() || !self.auto.queue.is_empty() {
            self.status_note = format!("Queued: {summary} (starts after the current run)");
        } else {
            self.start_queued_fine();
        }
    }

    /// Starts the next accepted fine model run, when nothing else runs or waits to.
    pub(crate) fn start_queued_fine(&mut self) {
        while !self.run.is_running()
            && self.auto.queue.is_empty()
            && !self.design.is_running()
            && !self.agent.fine_queue.is_empty()
        {
            let model = self.agent.fine_queue.remove(0);
            if let Some((study, _)) = self.doc.project().fine_model(model) {
                let study = study.id;
                self.doc.set_active_study(study);
                crate::fine::run(self, model);
            }
        }
    }

    /// Starts an accepted run of `study` like the Run button (making it the active study
    /// first), or queues it while another run is going.
    fn run_requested(&mut self, study: StudyId, summary: &str) {
        self.doc.set_active_study(study);
        if self.run.is_running() {
            self.auto.queue.push(study);
            self.status_note = format!("Queued: {summary} (starts after the current run)");
        } else {
            self.start_run();
        }
    }
}

pub mod server;

#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod pipe_tests;
#[cfg(test)]
mod tests;
