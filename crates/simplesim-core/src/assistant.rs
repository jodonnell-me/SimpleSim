//! The AI assistant's pending suggestions, their log and the "Questions for the AI" list.
//!
//! A connected AI may read the project freely, but every change it wants is a pending
//! [`Suggestion`]: nothing changes until the user clicks Apply. Apply runs the suggestion's
//! commands as ONE normal undo step through [`Session::apply_group`] (the same commands the
//! buttons use); a suggested run changes nothing here and tells the caller to start it.
//!
//! An [`Assistant`] belongs to one open window. It is not saved in the project file.
//!
//! Units: suggestions hold [`Command`]s exactly as given, already in internal units
//! (mm, N, MPa). Converting from the AI's units happens at the MCP edge, never here.

use std::fmt;
use std::str::FromStr;
use std::time::{Duration, SystemTime};

use crate::command::{Command, CommandError};
use crate::ids::StudyId;
use crate::model::Project;
use crate::session::Session;

/// Longest summary or reason kept, in characters; longer text is cut with "…".
pub const MAX_TEXT_CHARS: usize = 300;

/// Id of a suggestion, shown as "s1", "s2", …
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SuggestionId(pub u64);

impl fmt::Display for SuggestionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "s{}", self.0)
    }
}

impl FromStr for SuggestionId {
    type Err = String;

    /// Reads "s3" or "3".
    fn from_str(s: &str) -> Result<Self, String> {
        parse_id(s, 's')
            .map(SuggestionId)
            .ok_or_else(|| format!("'{s}' is not a suggestion id (like s1)."))
    }
}

/// Id of a question in the "Questions for the AI" list, shown as "q1", "q2", …
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QuestionId(pub u32);

impl fmt::Display for QuestionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "q{}", self.0)
    }
}

impl FromStr for QuestionId {
    type Err = String;

    /// Reads "q2" or "2".
    fn from_str(s: &str) -> Result<Self, String> {
        parse_id(s, 'q')
            .and_then(|n| u32::try_from(n).ok())
            .map(QuestionId)
            .ok_or_else(|| format!("'{s}' is not a question id (like q1)."))
    }
}

fn parse_id(s: &str, prefix: char) -> Option<u64> {
    let t = s.trim();
    let digits = t
        .strip_prefix(prefix)
        .or_else(|| t.strip_prefix(prefix.to_ascii_uppercase()))
        .unwrap_or(t);
    digits.parse().ok()
}

fn missing_fine(model: crate::ids::FineModelId) -> String {
    CommandError::NotFound {
        kind: "fine model",
        id: model.0,
    }
    .to_string()
}

/// What a suggestion would do.
#[derive(Debug, Clone, PartialEq)]
pub enum SuggestedChange {
    /// Apply these commands, in order, as one undo step.
    Commands(Vec<Command>),
    /// Run a study (starts only after Apply; changes no setting).
    Run {
        /// The study to run.
        study: StudyId,
    },
    /// Run a fine model (starts only after Apply; changes no setting).
    RunFine {
        /// The fine model to run.
        model: crate::ids::FineModelId,
    },
    /// Run a design study: its base study once per value (starts only after Apply; the
    /// set-up is not changed, the table is filled in by the runs).
    RunDesign {
        /// The design study to run.
        design: crate::ids::DesignStudyId,
    },
}

/// A change the AI asks for, waiting for Apply or Reject.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    /// Its id ("s1").
    pub id: SuggestionId,
    /// One-line plain-English summary ("Add fixture 'Base'"); also the undo label.
    pub summary: String,
    /// Why the AI suggests it (one line).
    pub reason: String,
    /// What it does.
    pub change: SuggestedChange,
    /// What else it changes that the user made ([`crate::Outcome::notes`] of its commands
    /// when it was suggested), to show before Apply.
    pub notes: Vec<String>,
    /// Name of the AI program that suggested it (from its `initialize`).
    pub client: String,
    /// When it was suggested.
    pub created: SystemTime,
    /// Ids the commands created when they were tried on the project at proposal time,
    /// per command. Used to notice that later commands may refer to ids that would now
    /// come out differently.
    trial_created: Vec<Vec<u64>>,
    /// The splits as they were at proposal time, for a suggestion that changes them: its
    /// pieces were worked out from those, so it is refused if they changed since.
    splits_before: Option<String>,
}

impl Suggestion {
    /// True for a suggested run.
    pub fn is_run(&self) -> bool {
        matches!(
            self.change,
            SuggestedChange::Run { .. }
                | SuggestedChange::RunFine { .. }
                | SuggestedChange::RunDesign { .. }
        )
    }
}

/// What [`Assistant::apply`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// The project changed by one undo step labelled `description`.
    Changed {
        /// The undo label (the suggestion's summary).
        description: String,
    },
    /// The user accepted a run: the caller starts it. Nothing changed.
    RunRequested {
        /// The study to run.
        study: StudyId,
    },
    /// The user accepted a fine model's run: the caller starts it. Nothing changed.
    FineRunRequested {
        /// The fine model to run.
        model: crate::ids::FineModelId,
    },
    /// The user accepted a design study run: the caller starts it. Nothing changed.
    DesignRunRequested {
        /// The design study to run.
        design: crate::ids::DesignStudyId,
    },
}

/// What happened to a suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogKind {
    /// Applied as one undo step.
    Applied {
        /// Length of the undo history right after Apply.
        undo_len: usize,
        /// Serial number of that undo step ([`Session::last_step`]).
        step: u64,
    },
    /// A suggested run was accepted (the caller starts it).
    RunStarted,
    /// The user rejected it.
    Rejected,
    /// Apply was clicked but it no longer applies; the project is unchanged.
    Failed(String),
    /// The AI took it back.
    Withdrawn,
    /// Thrown away without an answer (another project was opened, …).
    Dropped(String),
}

/// One line of the log: applied, rejected, failed, withdrawn or dropped suggestions, in
/// order.
#[derive(Debug, Clone, PartialEq)]
pub struct LogEntry {
    /// The suggestion.
    pub suggestion: SuggestionId,
    /// Its summary.
    pub summary: String,
    /// Its reason.
    pub reason: String,
    /// The AI program that suggested it.
    pub client: String,
    /// True for a suggested run.
    pub run: bool,
    /// What happened.
    pub kind: LogKind,
    /// When.
    pub at: SystemTime,
}

impl LogEntry {
    /// Plain-English line: "Applied: Add fixture 'Base'", "Rejected: …",
    /// "Could not apply: … <why>".
    pub fn text(&self) -> String {
        let s = &self.summary;
        match &self.kind {
            LogKind::Applied { .. } => format!("Applied: {s}"),
            LogKind::RunStarted => format!("Started: {s}"),
            LogKind::Rejected => format!("Rejected: {s}"),
            LogKind::Failed(why) => format!("Could not apply: {s}. {why}"),
            LogKind::Withdrawn => format!("Withdrawn: {s}"),
            LogKind::Dropped(why) => format!("Dropped: {s} ({why})"),
        }
    }

    /// One word for the outcome, for the AI: "applied", "run_started", "rejected",
    /// "failed", "withdrawn" or "dropped".
    pub fn outcome(&self) -> &'static str {
        match self.kind {
            LogKind::Applied { .. } => "applied",
            LogKind::RunStarted => "run_started",
            LogKind::Rejected => "rejected",
            LogKind::Failed(_) => "failed",
            LogKind::Withdrawn => "withdrawn",
            LogKind::Dropped(_) => "dropped",
        }
    }
}

/// An item the user asked the AI about ("Ask AI about this").
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    /// Its id ("q1").
    pub id: QuestionId,
    /// Short title ("Fixture 'Base'").
    pub title: String,
    /// Plain-English details.
    pub details: String,
    /// Machine-readable details for the AI (ids, values with units).
    pub data: serde_json::Value,
    /// When it was asked.
    pub asked: SystemTime,
    /// True once the AI has read it.
    pub read: bool,
}

/// Pending suggestions, their log and the questions of one open window.
#[derive(Debug)]
pub struct Assistant {
    pending: Vec<Suggestion>,
    log: Vec<LogEntry>,
    questions: Vec<Question>,
    next_suggestion: u64,
    next_question: u32,
    generation: u64,
    /// Suggestions with an id up to this one have been seen (badge).
    seen_up_to: u64,
}

impl Default for Assistant {
    fn default() -> Self {
        Self::new()
    }
}

impl Assistant {
    /// Nothing pending, nothing logged, no questions.
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
            log: Vec::new(),
            questions: Vec::new(),
            next_suggestion: 1,
            next_question: 1,
            generation: 0,
            seen_up_to: 0,
        }
    }

    /// Queues a suggestion; the project is not changed.
    ///
    /// A `Commands` change must apply cleanly, all commands in order, to a copy of
    /// `project` (validated as by [`Session::apply_group`]); otherwise it is refused with
    /// the command's plain-English message and nothing is queued. An empty list is
    /// refused. A `Run` needs an existing study. `reason` must not be empty. Summary and
    /// reason are cut to [`MAX_TEXT_CHARS`]. The summary is worked out here ("Add fixture 'Base':
    /// fixed, on 1 face", "Run study 'Bracket'"); see [`Assistant::propose_timed`] for the
    /// summary the AI wrote.
    pub fn propose(
        &mut self,
        project: &Project,
        summary: Option<String>,
        reason: String,
        change: SuggestedChange,
        client: String,
    ) -> Result<SuggestionId, String> {
        self.propose_timed(project, summary, reason, change, client, None)
    }

    /// Like [`Assistant::propose`], with the time the last run of the study took (for a
    /// run suggestion: "Run study 'Bracket' (about 4 s)").
    ///
    /// The one-line summary is always worked out from the project before and after the
    /// commands ("Change load 'Push': 500 N → 750 N"). A summary the AI wrote is kept as
    /// part of the reason line: "<its summary> — <reason>".
    pub fn propose_timed(
        &mut self,
        project: &Project,
        summary: Option<String>,
        reason: String,
        change: SuggestedChange,
        client: String,
        took: Option<std::time::Duration>,
    ) -> Result<SuggestionId, String> {
        let reason = one_line(&reason);
        if reason.is_empty() {
            return Err("Give a reason for the suggestion (one line).".into());
        }
        let mut notes = Vec::new();
        let (default_summary, trial_created) = match &change {
            SuggestedChange::Commands(commands) => {
                if commands.is_empty() {
                    return Err("The suggestion has no changes.".into());
                }
                let trial = try_commands(project, commands)?;
                notes = trial.notes;
                (trial.descriptions.join("; "), trial.created)
            }
            SuggestedChange::Run { study } => {
                let Some(s) = project.study(*study) else {
                    return Err(CommandError::NotFound {
                        kind: "study",
                        id: study.0,
                    }
                    .to_string());
                };
                (
                    crate::assistant_summary::run_summary(&s.name, took),
                    Vec::new(),
                )
            }
            SuggestedChange::RunFine { model } => {
                let Some((s, f)) = project.fine_model(*model) else {
                    return Err(missing_fine(*model));
                };
                (
                    format!("Run fine model '{}' of study '{}'", f.name, s.name),
                    Vec::new(),
                )
            }
            SuggestedChange::RunDesign { design } => {
                let Some(d) = project.design_study(*design) else {
                    return Err(CommandError::NotFound {
                        kind: "design study",
                        id: design.0,
                    }
                    .to_string());
                };
                let n = crate::design::expand(&d.values).len();
                (
                    format!("Run design study '{}' ({n} runs)", d.name),
                    Vec::new(),
                )
            }
        };
        let own = summary.map(|s| one_line(&s)).filter(|s| !s.is_empty());
        let reason = match own {
            Some(own) => cut(&format!("{own} — {reason}")),
            None => reason,
        };
        let summary = cut(&default_summary);
        let id = SuggestionId(self.next_suggestion);
        self.next_suggestion += 1;
        let splits_before = match &change {
            SuggestedChange::Commands(commands)
                if commands.iter().any(|c| c.split_change().is_some()) =>
            {
                Some(splits_of(project))
            }
            _ => None,
        };
        self.pending.push(Suggestion {
            id,
            summary,
            reason,
            change,
            notes,
            client: client.trim().to_string(),
            created: SystemTime::now(),
            trial_created,
            splits_before,
        });
        self.changed();
        Ok(id)
    }

    /// The suggestions waiting for an answer, oldest first.
    pub fn pending(&self) -> &[Suggestion] {
        &self.pending
    }

    /// A pending suggestion.
    pub fn get(&self, id: SuggestionId) -> Option<&Suggestion> {
        self.pending.iter().find(|s| s.id == id)
    }

    /// The project as it would be after Apply (for the ghost preview). A run returns the
    /// project unchanged. An error if the suggestion is not pending or no longer applies.
    pub fn preview(&self, id: SuggestionId, project: &Project) -> Result<Project, String> {
        let s = self.get(id).ok_or_else(|| not_pending(id))?;
        match &s.change {
            SuggestedChange::Commands(commands) => {
                try_commands(project, commands).map(|t| t.project)
            }
            SuggestedChange::Run { .. }
            | SuggestedChange::RunFine { .. }
            | SuggestedChange::RunDesign { .. } => Ok(project.clone()),
        }
    }

    /// Applies a pending suggestion (the user clicked Apply). It leaves the pending list
    /// either way.
    ///
    /// Commands run as ONE undo step through [`Session::apply_group`], labelled with the
    /// summary. A run changes nothing and returns [`Applied::RunRequested`]: the caller
    /// starts it. If the project changed meanwhile and the commands no longer apply, the
    /// project is unchanged, the log says "Could not apply" and the reason is returned.
    pub fn apply(&mut self, id: SuggestionId, session: &mut Session) -> Result<Applied, String> {
        let index = self
            .pending
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| not_pending(id))?;
        let s = self.pending.remove(index);
        let result = match &s.change {
            SuggestedChange::Run { study } => {
                if session.project().study(*study).is_some() {
                    Ok(Applied::RunRequested { study: *study })
                } else {
                    Err(CommandError::NotFound {
                        kind: "study",
                        id: study.0,
                    }
                    .to_string())
                }
            }
            SuggestedChange::RunFine { model } => {
                if session.project().fine_model(*model).is_some() {
                    Ok(Applied::FineRunRequested { model: *model })
                } else {
                    Err(missing_fine(*model))
                }
            }
            SuggestedChange::RunDesign { design } => {
                if session.project().design_study(*design).is_some() {
                    Ok(Applied::DesignRunRequested { design: *design })
                } else {
                    Err(CommandError::NotFound {
                        kind: "design study",
                        id: design.0,
                    }
                    .to_string())
                }
            }
            SuggestedChange::Commands(commands) => apply_commands(&s, commands, session),
        };
        let kind = match &result {
            Ok(Applied::Changed { .. }) => LogKind::Applied {
                undo_len: session.undo_len(),
                step: session.last_step().unwrap_or(0),
            },
            Ok(
                Applied::RunRequested { .. }
                | Applied::FineRunRequested { .. }
                | Applied::DesignRunRequested { .. },
            ) => LogKind::RunStarted,
            Err(why) => LogKind::Failed(why.clone()),
        };
        self.log_entry(&s, kind);
        result
    }

    /// Applies every pending suggestion in order, each its own undo step. Returns each
    /// result in order; runs come back as [`Applied::RunRequested`].
    pub fn apply_all(
        &mut self,
        session: &mut Session,
    ) -> Vec<(SuggestionId, Result<Applied, String>)> {
        let ids: Vec<SuggestionId> = self.pending.iter().map(|s| s.id).collect();
        ids.into_iter()
            .map(|id| (id, self.apply(id, session)))
            .collect()
    }

    /// Rejects a pending suggestion (logged; changes nothing). False if it is not pending.
    pub fn reject(&mut self, id: SuggestionId) -> bool {
        self.take_logged(id, LogKind::Rejected)
    }

    /// The AI takes back its own pending suggestion (logged as withdrawn).
    pub fn withdraw(&mut self, id: SuggestionId, client: &str) -> Result<(), String> {
        let s = self.get(id).ok_or_else(|| not_pending(id))?;
        if s.client != client.trim() {
            return Err(format!(
                "Suggestion {id} was made by another program; only it can withdraw it."
            ));
        }
        self.take_logged(id, LogKind::Withdrawn);
        Ok(())
    }

    /// Applied, rejected, failed, withdrawn and dropped suggestions, oldest first.
    pub fn log(&self) -> &[LogEntry] {
        &self.log
    }

    /// True while the step that `entry` applied is the newest undo step, so the log's
    /// Undo would reverse exactly that change.
    pub fn can_undo(entry: &LogEntry, session: &Session) -> bool {
        match entry.kind {
            LogKind::Applied { undo_len, step } => {
                session.undo_len() == undo_len && session.last_step() == Some(step)
            }
            _ => false,
        }
    }

    /// Undoes the change of log entry `index` through the normal undo, if
    /// [`Assistant::can_undo`] allows it. Returns the undo label; an error (and no change)
    /// otherwise.
    pub fn undo_entry(&self, index: usize, session: &mut Session) -> Result<String, String> {
        let entry = self
            .log
            .get(index)
            .ok_or_else(|| "There is no such log entry.".to_string())?;
        if !Self::can_undo(entry, session) {
            return Err(format!(
                "'{}' can no longer be undone from here: later changes were made.",
                entry.summary
            ));
        }
        session
            .undo()
            .ok_or_else(|| "There is nothing to undo.".to_string())
    }

    /// Another project was opened or a new one started: drops the pending suggestions
    /// (logged "Dropped: … (`reason`)") and the questions.
    pub fn clear_for_new_project(&mut self, reason: &str) {
        let pending = std::mem::take(&mut self.pending);
        for s in &pending {
            self.log_entry(s, LogKind::Dropped(reason.to_string()));
        }
        self.questions.clear();
        self.changed();
    }

    /// Adds a question to "Questions for the AI".
    pub fn ask(&mut self, title: String, details: String, data: serde_json::Value) -> QuestionId {
        let id = QuestionId(self.next_question);
        self.next_question += 1;
        self.questions.push(Question {
            id,
            title,
            details,
            data,
            asked: SystemTime::now(),
            read: false,
        });
        self.changed();
        id
    }

    /// The questions, oldest first.
    pub fn questions(&self) -> &[Question] {
        &self.questions
    }

    /// A question.
    pub fn question(&self, id: QuestionId) -> Option<&Question> {
        self.questions.iter().find(|q| q.id == id)
    }

    /// Marks a question as read by the AI. False if there is no such question.
    pub fn mark_read(&mut self, id: QuestionId) -> bool {
        let Some(q) = self.questions.iter_mut().find(|q| q.id == id) else {
            return false;
        };
        if !q.read {
            q.read = true;
            self.changed();
        }
        true
    }

    /// Removes a question. False if there is no such question.
    pub fn remove(&mut self, id: QuestionId) -> bool {
        let before = self.questions.len();
        self.questions.retain(|q| q.id != id);
        let removed = self.questions.len() != before;
        if removed {
            self.changed();
        }
        removed
    }

    /// A number that grows on every change of the pending list, the log or the
    /// questions (for redrawing, the badge and the toast).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Pending suggestions that arrived since [`Assistant::mark_seen`] (the tab badge).
    pub fn unseen_count(&self) -> usize {
        self.pending
            .iter()
            .filter(|s| s.id.0 > self.seen_up_to)
            .count()
    }

    /// The user has seen every suggestion so far (the Agent tab was shown).
    pub fn mark_seen(&mut self) {
        self.seen_up_to = self.next_suggestion.saturating_sub(1);
    }

    fn changed(&mut self) {
        self.generation += 1;
    }

    fn take_logged(&mut self, id: SuggestionId, kind: LogKind) -> bool {
        let Some(index) = self.pending.iter().position(|s| s.id == id) else {
            return false;
        };
        let s = self.pending.remove(index);
        self.log_entry(&s, kind);
        true
    }

    fn log_entry(&mut self, s: &Suggestion, kind: LogKind) {
        self.log.push(LogEntry {
            suggestion: s.id,
            summary: s.summary.clone(),
            reason: s.reason.clone(),
            client: s.client.clone(),
            run: s.is_run(),
            kind,
            at: SystemTime::now(),
        });
        self.changed();
    }
}

fn not_pending(id: SuggestionId) -> String {
    format!("There is no pending suggestion {id}.")
}

/// What commands do to a copy of the project.
struct Trial {
    project: Project,
    /// Each command's description.
    descriptions: Vec<String>,
    /// The ids each created.
    created: Vec<Vec<u64>>,
    /// Their notes, all together.
    notes: Vec<String>,
}

/// Tries `commands` in order on a copy of `project`, exactly as one undo group.
fn try_commands(project: &Project, commands: &[Command]) -> Result<Trial, String> {
    let mut trial = Session::new(project.clone());
    let (descriptions, created, notes) = trial
        .apply_group("trial", |g| {
            let mut descriptions = Vec::new();
            let mut created = Vec::new();
            let mut notes = Vec::new();
            for cmd in commands {
                let before = g.project().clone();
                let outcome = g.apply(cmd.clone())?;
                descriptions.push(crate::assistant_summary::describe_command(
                    &before,
                    cmd,
                    g.project(),
                    &outcome,
                ));
                created.push(outcome.created);
                notes.extend(outcome.notes);
            }
            Ok((descriptions, created, notes))
        })
        .map_err(|e| e.to_string())?;
    Ok(Trial {
        project: trial.project().clone(),
        descriptions,
        created,
        notes,
    })
}

/// Applies a commands suggestion as one undo step. When a suggestion of several commands
/// creates objects, later commands may name those objects by the ids they had when it was
/// proposed; if the ids now come out differently (the project changed), it is refused
/// rather than risk acting on the wrong object.
fn apply_commands(
    s: &Suggestion,
    commands: &[Command],
    session: &mut Session,
) -> Result<Applied, String> {
    if s.splits_before
        .as_ref()
        .is_some_and(|before| *before != splits_of(session.project()))
    {
        return Err(
            "The split lines changed since this suggestion was made. Ask for it again.".into(),
        );
    }
    let check_ids = commands.len() > 1 && s.trial_created.iter().any(|c| !c.is_empty());
    session
        .apply_group(s.summary.clone(), |g| {
            let mut notes = Vec::new();
            for (i, cmd) in commands.iter().enumerate() {
                let outcome = g.apply(cmd.clone())?;
                if check_ids && s.trial_created.get(i) != Some(&outcome.created) {
                    return Err(CommandError::Rejected(
                        "The project changed since this suggestion was made.".into(),
                    ));
                }
                notes.extend(outcome.notes);
            }
            Ok(notes)
        })
        .map(|notes| Applied::Changed {
            description: crate::command::with_notes(&s.summary, &notes),
        })
        .map_err(|e| e.to_string())
}

/// The split lines and points of a project, to notice a change of them.
fn splits_of(project: &Project) -> String {
    let lines: Vec<_> = project
        .parts
        .iter()
        .map(|p| (p.id, &p.split_lines))
        .collect();
    let points: Vec<_> = project
        .sections
        .iter()
        .map(|s| (s.id, &s.split_points))
        .collect();
    format!("{lines:?}{points:?}")
}

/// Trims, joins lines with spaces and cuts to [`MAX_TEXT_CHARS`].
fn one_line(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    cut(&joined)
}

fn cut(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT_CHARS {
        return text.to_string();
    }
    let mut out: String = text.chars().take(MAX_TEXT_CHARS - 1).collect();
    out.push('…');
    out
}

/// How long ago `then` was, in plain English: "just now" (under a minute, or in the
/// future), "2 min ago", "1 h ago", "3 days ago".
pub fn ago_text(then: SystemTime, now: SystemTime) -> String {
    let secs = now.duration_since(then).unwrap_or(Duration::ZERO).as_secs();
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        _ => {
            let days = secs / 86_400;
            if days == 1 {
                "1 day ago".into()
            } else {
                format!("{days} days ago")
            }
        }
    }
}
