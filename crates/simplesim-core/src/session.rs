//! A [`Session`] owns the project and runs [`Command`]s with unlimited undo and redo.
//!
//! Undo strategy: **snapshots**. Before a command is applied the session keeps the old
//! `Project`; undo simply swaps it back. This is simple and always exactly right. It
//! stays cheap because the heavy parts (`Part::faces`, `StepFile::bytes`) are
//! `Arc`-shared, so a snapshot copies only small setup data.
//!
//! Redo re-applies the stored command to the restored state, so new ids come out the
//! same as the first time (they are allocated from `Project::next_id`).

use crate::command::{Command, CommandError, Outcome, apply_command};
use crate::model::Project;

struct Entry {
    /// The project as it was before the command.
    before: Project,
    command: Command,
    description: String,
}

/// A project plus its undo and redo history.
pub struct Session {
    project: Project,
    undo: Vec<Entry>,
    /// Commands that were undone, most recently undone last.
    redo: Vec<(Command, String)>,
    /// Undo depth at the last save/open; `None` if that state is no longer reachable.
    saved_depth: Option<usize>,
}

impl Session {
    /// Starts a session on `project`, which counts as the saved state.
    pub fn new(project: Project) -> Self {
        Self {
            project,
            undo: Vec::new(),
            redo: Vec::new(),
            saved_depth: Some(0),
        }
    }

    /// The current project.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Applies a command. Atomic: on error the project is unchanged and nothing is
    /// added to the undo history. A command that would leave the project invalid is
    /// refused. On success the redo history is cleared.
    pub fn apply(&mut self, cmd: Command) -> Result<Outcome, CommandError> {
        let (next, outcome) = self.try_apply(&cmd)?;
        let before = std::mem::replace(&mut self.project, next);
        if self.saved_depth.is_some_and(|d| d > self.undo.len()) {
            self.saved_depth = None;
        }
        self.undo.push(Entry {
            before,
            command: cmd,
            description: outcome.description.clone(),
        });
        self.redo.clear();
        Ok(outcome)
    }

    fn try_apply(&self, cmd: &Command) -> Result<(Project, Outcome), CommandError> {
        let mut work = self.project.clone();
        let outcome = apply_command(&mut work, cmd)?;
        let problems = work.validate();
        if !problems.is_empty() {
            let msg: Vec<&str> = problems.iter().map(|p| p.message.as_str()).collect();
            return Err(CommandError::Invalid(msg.join(" ")));
        }
        Ok((work, outcome))
    }

    /// Undoes the last command; returns what was undone.
    pub fn undo(&mut self) -> Option<String> {
        let entry = self.undo.pop()?;
        self.project = entry.before;
        self.redo.push((entry.command, entry.description.clone()));
        Some(entry.description)
    }

    /// Redoes the last undone command; returns what was redone.
    pub fn redo(&mut self) -> Option<String> {
        let (cmd, _) = self.redo.last()?;
        let (next, outcome) = self.try_apply(cmd).ok()?;
        let (command, _) = self.redo.pop()?;
        let before = std::mem::replace(&mut self.project, next);
        let description = outcome.description;
        self.undo.push(Entry {
            before,
            command,
            description: description.clone(),
        });
        Some(description)
    }

    /// True if there is something to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// True if there is something to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Label of the command that undo would reverse.
    pub fn undo_description(&self) -> Option<&str> {
        self.undo.last().map(|e| e.description.as_str())
    }

    /// Label of the command that redo would re-apply.
    pub fn redo_description(&self) -> Option<&str> {
        self.redo.last().map(|(_, d)| d.as_str())
    }

    /// True if the project differs from the last saved or opened state (by undo position).
    pub fn is_modified(&self) -> bool {
        self.saved_depth != Some(self.undo.len())
    }

    /// Records the current state as saved.
    pub fn mark_saved(&mut self) {
        self.saved_depth = Some(self.undo.len());
    }

    /// The applied commands, oldest first (for logs).
    pub fn history(&self) -> impl Iterator<Item = &Command> {
        self.undo.iter().map(|e| &e.command)
    }
}
