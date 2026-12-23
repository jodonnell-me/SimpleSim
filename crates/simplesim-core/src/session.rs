//! A [`Session`] owns the project and runs [`Command`]s with unlimited undo and redo.
//!
//! Undo strategy: **snapshots**. Before a command is applied the session keeps the old
//! `Project`; undo simply swaps it back. This is simple and always exactly right. It
//! stays cheap because the heavy parts (`Part::faces`, `StepFile::bytes`) are
//! `Arc`-shared, so a snapshot copies only small setup data.
//!
//! Redo re-applies the stored command to the restored state, so new ids come out the
//! same as the first time (they are allocated from `Project::next_id`).
//!
//! Several commands that make up one user action (e.g. "import a part" = add the part,
//! then point the study at it) can be applied as a **group** with [`Session::apply_group`]:
//! they succeed or fail together and undo/redo as one step.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::command::{Command, CommandError, Outcome, apply_command};
use crate::model::Project;

/// Serial numbers for undo steps, unique within the process (across sessions), so a step
/// recorded elsewhere (e.g. the assistant's log) can never be mistaken for a later one.
static NEXT_STEP: AtomicU64 = AtomicU64::new(1);

fn new_step() -> u64 {
    NEXT_STEP.fetch_add(1, Ordering::Relaxed)
}

struct Entry {
    /// The project as it was before the command(s).
    before: Project,
    /// The command, or the commands of a group, in order.
    commands: Vec<Command>,
    description: String,
    /// True for a group: its label is kept on redo (a single command's label is
    /// rebuilt from the project, so it shows current names).
    grouped: bool,
    /// Serial number of this step (kept through undo and redo).
    step: u64,
}

/// An undone step waiting to be redone.
struct Redo {
    commands: Vec<Command>,
    description: String,
    grouped: bool,
    step: u64,
}

/// Applies the commands of a group; see [`Session::apply_group`].
pub struct Group {
    work: Project,
    commands: Vec<Command>,
}

impl Group {
    /// The project as it stands inside the group (earlier commands applied).
    pub fn project(&self) -> &Project {
        &self.work
    }

    /// Applies one command of the group. If it fails, return the error from the
    /// group's closure and nothing in the group is kept.
    pub fn apply(&mut self, cmd: Command) -> Result<Outcome, CommandError> {
        let mut next = self.work.clone();
        let outcome = apply_command(&mut next, &cmd)?;
        check(&next)?;
        self.work = next;
        self.commands.push(cmd);
        Ok(outcome)
    }
}

/// Refuses a project that fails validation.
fn check(project: &Project) -> Result<(), CommandError> {
    let problems = project.validate();
    if problems.is_empty() {
        return Ok(());
    }
    let msg: Vec<&str> = problems.iter().map(|p| p.message.as_str()).collect();
    Err(CommandError::Invalid(msg.join(" ")))
}

/// A project plus its undo and redo history.
pub struct Session {
    project: Project,
    undo: Vec<Entry>,
    /// Commands (or groups) that were undone, most recently undone last.
    redo: Vec<Redo>,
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
            commands: vec![cmd],
            description: outcome.description.clone(),
            grouped: false,
            step: new_step(),
        });
        self.redo.clear();
        Ok(outcome)
    }

    /// Applies several commands as one undoable step labelled `description`.
    ///
    /// `f` applies the commands through [`Group::apply`] and may read the project in
    /// between (for ids created by earlier commands). Each command must leave the project
    /// valid, as with [`Session::apply`]. If `f` returns an error, or a
    /// command is refused, the project is unchanged and nothing is added to the history.
    /// A group with no commands changes nothing and adds no undo step.
    pub fn apply_group<T>(
        &mut self,
        description: impl Into<String>,
        f: impl FnOnce(&mut Group) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        let mut group = Group {
            work: self.project.clone(),
            commands: Vec::new(),
        };
        let value = f(&mut group)?;
        if group.commands.is_empty() {
            return Ok(value);
        }
        let before = std::mem::replace(&mut self.project, group.work);
        if self.saved_depth.is_some_and(|d| d > self.undo.len()) {
            self.saved_depth = None;
        }
        self.undo.push(Entry {
            before,
            commands: group.commands,
            description: description.into(),
            grouped: true,
            step: new_step(),
        });
        self.redo.clear();
        Ok(value)
    }

    /// Adds `commands` to the newest undo step, so that they undo and redo with it. For
    /// data worked out later from what that step changed (the automatic joints, found in
    /// the background). `step` must still be the newest step ([`Session::last_step`]);
    /// `None` means there is none, and then nothing is recorded in the history. The redo
    /// history is kept. Returns `false`, changing nothing, when `step` is no longer the
    /// newest one.
    pub fn append_to_step(
        &mut self,
        step: Option<u64>,
        commands: Vec<Command>,
    ) -> Result<bool, CommandError> {
        if self.last_step() != step {
            return Ok(false);
        }
        if commands.is_empty() {
            return Ok(true);
        }
        let mut group = Group {
            work: self.project.clone(),
            commands: Vec::new(),
        };
        for command in commands {
            group.apply(command)?;
        }
        self.project = group.work;
        if let Some(entry) = self.undo.last_mut() {
            entry.commands.extend(group.commands);
            // The step keeps its own name when it is redone.
            entry.grouped = true;
        }
        // The project is not the saved one any more.
        if self.saved_depth == Some(self.undo.len()) {
            self.saved_depth = None;
        }
        Ok(true)
    }

    fn try_apply(&self, cmd: &Command) -> Result<(Project, Outcome), CommandError> {
        let mut work = self.project.clone();
        let outcome = apply_command(&mut work, cmd)?;
        check(&work)?;
        Ok((work, outcome))
    }

    /// Undoes the last command; returns what was undone.
    pub fn undo(&mut self) -> Option<String> {
        let entry = self.undo.pop()?;
        self.project = entry.before;
        self.redo.push(Redo {
            commands: entry.commands,
            description: entry.description.clone(),
            grouped: entry.grouped,
            step: entry.step,
        });
        Some(entry.description)
    }

    /// Redoes the last undone command (or group); returns what was redone.
    pub fn redo(&mut self) -> Option<String> {
        let step = self.redo.last()?;
        let mut work = self.project.clone();
        let mut description = step.description.clone();
        for cmd in &step.commands {
            let outcome = apply_command(&mut work, cmd).ok()?;
            check(&work).ok()?;
            if !step.grouped {
                description = outcome.description;
            }
        }
        let step = self.redo.pop()?;
        let before = std::mem::replace(&mut self.project, work);
        self.undo.push(Entry {
            before,
            commands: step.commands,
            description: description.clone(),
            grouped: step.grouped,
            step: step.step,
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
        self.redo.last().map(|r| r.description.as_str())
    }

    /// How many steps undo can reverse (the length of the undo history).
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Serial number of the newest undo step, if any. Every applied command or group gets
    /// a new number, unique within the program; undo followed by redo keeps the number.
    /// Use it to check that a step you made is still the one undo would reverse.
    pub fn last_step(&self) -> Option<u64> {
        self.undo.last().map(|e| e.step)
    }

    /// True if the project differs from the last saved or opened state (by undo position).
    pub fn is_modified(&self) -> bool {
        self.saved_depth != Some(self.undo.len())
    }

    /// Records the current state as saved.
    pub fn mark_saved(&mut self) {
        self.saved_depth = Some(self.undo.len());
    }

    /// The applied commands, oldest first (for logs); a group lists each of its commands.
    pub fn history(&self) -> impl Iterator<Item = &Command> {
        self.undo.iter().flat_map(|e| e.commands.iter())
    }
}
