//! The connection status shown at the top of the Agent tab, and the "new suggestion"
//! bookkeeping for the toast.

use std::time::{Duration, Instant};

use super::{AgentState, Toast};

/// How long the toast stays on screen.
pub const TOAST_SECONDS: u64 = 6;

/// Who is connected to the AI side of this window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentStatus {
    /// One or more AI programs are connected (their names).
    Connected(Vec<String>),
    /// Nobody is connected.
    NotConnected,
    /// Another SimpleSim window holds the connection.
    OtherWindow,
    /// The connection could not start (the plain-English reason).
    Unavailable(String),
}

impl AgentStatus {
    /// The line at the top of the tab: "Claude connected", "Claude connected (2)",
    /// "No AI connected" or the other-window message.
    pub fn text(&self) -> String {
        match self {
            Self::Connected(names) if names.len() > 1 => {
                format!("Claude connected ({})", names.len())
            }
            Self::Connected(_) => "Claude connected".into(),
            Self::NotConnected => "No AI connected".into(),
            Self::OtherWindow => "Another SimpleSim window is connected to the AI".into(),
            Self::Unavailable(reason) => reason.clone(),
        }
    }

    /// True for the green dot.
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected(_))
    }
}

/// The toast text for `n` new suggestions: "Claude suggests 3 changes".
pub fn toast_text(n: usize) -> String {
    if n == 1 {
        "Claude suggests 1 change".into()
    } else {
        format!("Claude suggests {n} changes")
    }
}

/// True once a toast shown at `since` has been up long enough.
pub fn toast_expired(since: Instant, now: Instant) -> bool {
    now.saturating_duration_since(since) >= Duration::from_secs(TOAST_SECONDS)
}

impl AgentState {
    /// Who is connected now: the connected `clients`, else what the pipe says (another
    /// window holds it, or it could not start).
    pub fn status(&self) -> AgentStatus {
        if !self.clients.is_empty() {
            return AgentStatus::Connected(self.clients.iter().map(|c| c.name.clone()).collect());
        }
        match &self.connection {
            super::server::Connection::OtherWindow => AgentStatus::OtherWindow,
            super::server::Connection::Failed(reason) => AgentStatus::Unavailable(reason.clone()),
            super::server::Connection::Off | super::server::Connection::Listening(_) => {
                AgentStatus::NotConnected
            }
        }
    }

    /// Called once per frame. With the Agent tab open, everything is seen and no suggestion
    /// toast shows (the Ask AI "Copied" note still does). Otherwise a rise in the number of unseen suggestions sets a toast (it never
    /// changes the tab), and an old toast is removed. Returns true while a toast shows.
    pub fn note_arrivals(&mut self, tab_open: bool, now: Instant) -> bool {
        let unseen = if tab_open {
            // Everything is seen; a suggestion toast goes, but the "Copied" note of Ask AI
            // stays (it tells the user to paste the question into Claude).
            self.assistant.mark_seen();
            self.toasted = 0;
            if self
                .toast
                .as_ref()
                .is_some_and(|t| !t.text.starts_with(super::ask::TOAST_TITLE))
            {
                self.toast = None;
            }
            0
        } else {
            self.assistant.unseen_count()
        };
        if unseen > self.toasted {
            self.toast = Some(Toast {
                text: toast_text(unseen),
                since: now,
            });
        }
        self.toasted = unseen;
        if self
            .toast
            .as_ref()
            .is_some_and(|t| toast_expired(t.since, now))
        {
            self.toast = None;
        }
        self.toast.is_some()
    }
}
