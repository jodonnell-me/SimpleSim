//! The AI assistant in the window: its pending suggestions, log and questions
//! ([`simplesim_core::Assistant`]), the connected AI programs, and the glue that applies
//! or rejects a suggestion through the normal undo history.
//!
//! Apply runs the suggestion's commands as one undo step of the open project (Ctrl+Z undoes
//! it). A suggested run starts only after Apply, through the same code as the Run button.

use std::time::{Instant, SystemTime};

use simplesim_core::{Applied, Assistant, StudyId, SuggestionId};

use crate::app::SimpleSimApp;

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
#[derive(Debug, Default)]
pub struct AgentState {
    /// Pending suggestions, their log and the questions.
    pub assistant: Assistant,
    /// The suggestion whose ghost preview is shown.
    pub selected: Option<SuggestionId>,
    /// The AI programs connected now.
    pub clients: Vec<ClientInfo>,
    /// The note about a new suggestion, while it shows.
    pub toast: Option<Toast>,
    /// The pipe the AI programs connect through.
    pub connection: server::Connection,
    /// Requests for a picture of the 3D view, answered at the end of the frame's pump.
    pub picture_requests: Vec<server::PictureRequest>,
    /// Tests: the picture `view_picture` answers with.
    #[cfg(test)]
    pub(crate) test_picture: Option<Vec<u8>>,
}

/// What the Agent tab says about the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentStatus {
    /// Listening, nobody connected.
    NoAi,
    /// This many programs are connected.
    Connected(usize),
    /// Another SimpleSim window owns the connection.
    OtherWindow,
    /// The connection is not running (with the reason, if it failed).
    Unavailable(Option<String>),
}

impl AgentStatus {
    /// Plain-English status line: "No AI connected", "Claude connected",
    /// "Claude connected (2)", "Another SimpleSim window is connected to the AI".
    pub fn text(&self) -> String {
        match self {
            Self::NoAi | Self::Unavailable(None) => "No AI connected".into(),
            Self::Connected(1) => "Claude connected".into(),
            Self::Connected(n) => format!("Claude connected ({n})"),
            Self::OtherWindow => simplesim_mcp::pipe::OWNED_ELSEWHERE
                .trim_end_matches('.')
                .to_string(),
            Self::Unavailable(Some(reason)) => reason.clone(),
        }
    }
}

impl AgentState {
    /// Nothing pending, nobody connected.
    pub fn new() -> Self {
        Self::default()
    }

    /// The connection status for the Agent tab.
    pub fn status(&self) -> AgentStatus {
        match &self.connection {
            server::Connection::Listening(_) if self.clients.is_empty() => AgentStatus::NoAi,
            server::Connection::Listening(_) => AgentStatus::Connected(self.clients.len()),
            server::Connection::OtherWindow => AgentStatus::OtherWindow,
            server::Connection::Off => AgentStatus::Unavailable(None),
            server::Connection::Failed(reason) => AgentStatus::Unavailable(Some(reason.clone())),
        }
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
        let results: Vec<_> = ids
            .into_iter()
            .map(|id| (id, self.apply_suggestion(id)))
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

    /// Another project was opened, started or restored: the suggestions and questions were
    /// about the old one.
    pub(crate) fn agent_new_project(&mut self, reason: &str) {
        self.agent.assistant.clear_for_new_project(reason);
        self.agent.selected = None;
        self.agent.toast = None;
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
mod pipe_tests;
#[cfg(test)]
mod tests;
