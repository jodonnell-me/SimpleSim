//! The design study window and its runs (docs/UI.md 0.9.2 part 6): pick a setting and
//! its values, run the base study once per value in the background, read the table and
//! the graph, click a row to see that run in the 3D view, and open runs side by side in
//! Compare.
//!
//! Only the set-up and the table are saved in the project (core `design` module). The
//! full results of each run stay in memory here, keyed by design study and row, and a
//! row that is no longer in memory is run again when it is clicked or compared. Every
//! change to the project goes through a core Command (`AddDesignStudy`,
//! `UpdateDesignStudy`, `RecordDesignRow`, `ClearDesignTable`, `Delete`).
//!
//! The runner itself is `simplesim_solver::design_run`, shared with the command line and
//! MCP; each run is made on a scratch copy of the project, never on the user's study.

pub mod form;
pub mod graph;
pub mod screenshot;
pub mod window;
pub mod worker;

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use simplesim_core::design::{self, RowState};
use simplesim_core::design_table::{self, DesignColumn};
use simplesim_core::run::RunResults;
use simplesim_core::{Command, DesignStudyId};
use simplesim_solver::design_run::DesignEvent;

use crate::app::SimpleSimApp;
use form::Form;
use worker::{DesignWorker, Job, Then, Update};

/// The most runs whose results are kept in memory at once (each holds a mesh and every
/// field); older ones are dropped and run again when needed.
pub const MAX_KEPT: usize = 12;

/// Shown when something else is running.
pub const BUSY: &str = "A run is already in progress. Wait for it to finish, or press Stop.";

/// The design study window's state (not saved).
pub struct DesignState {
    /// The window is open.
    pub open: bool,
    /// The design study shown.
    pub selected: Option<DesignStudyId>,
    /// The set-up being edited.
    pub form: Option<Form>,
    /// Why the set-up cannot be saved.
    pub form_error: Option<String>,
    /// The results of runs, in memory only.
    runs: HashMap<(DesignStudyId, usize), Arc<RunResults>>,
    /// The order the runs arrived in (the oldest is dropped first).
    order: VecDeque<(DesignStudyId, usize)>,
    /// Rows ticked for Compare.
    pub chosen: BTreeSet<usize>,
    /// The graph's column.
    pub column: DesignColumn,
    /// The run shown in the 3D view.
    pub viewing: Option<(DesignStudyId, usize)>,
    /// The running job.
    pub worker: Option<DesignWorker>,
    /// A line under the table.
    pub note: Option<String>,
    /// A delete question is open.
    pub confirm_delete: bool,
}

impl Default for DesignState {
    fn default() -> Self {
        Self {
            open: false,
            selected: None,
            form: None,
            form_error: None,
            runs: HashMap::new(),
            order: VecDeque::new(),
            chosen: BTreeSet::new(),
            column: DesignColumn::MaxVonMises,
            viewing: None,
            worker: None,
            note: None,
            confirm_delete: false,
        }
    }
}

impl DesignState {
    /// True while a job is running.
    pub fn is_running(&self) -> bool {
        self.worker.is_some()
    }

    /// The results of row `index` of `id`, if they are in memory.
    pub fn results(&self, id: DesignStudyId, index: usize) -> Option<&Arc<RunResults>> {
        self.runs.get(&(id, index))
    }

    /// How many runs are in memory.
    pub fn kept(&self) -> usize {
        self.runs.len()
    }

    /// Keeps the results of a run in memory (dropping the oldest when there are too many).
    pub fn keep(&mut self, id: DesignStudyId, index: usize, results: Arc<RunResults>) {
        let key = (id, index);
        self.order.retain(|k| *k != key);
        self.order.push_back(key);
        self.runs.insert(key, results);
        while self.order.len() > MAX_KEPT {
            if let Some(old) = self.order.pop_front() {
                self.runs.remove(&old);
                if self.viewing == Some(old) {
                    self.viewing = None;
                }
            }
        }
    }

    /// Forgets the runs of one design study (its set-up changed).
    pub fn forget_design(&mut self, id: DesignStudyId) {
        self.runs.retain(|(d, _), _| *d != id);
        self.order.retain(|(d, _)| *d != id);
        if self.viewing.is_some_and(|(d, _)| d == id) {
            self.viewing = None;
        }
        self.chosen.clear();
    }

    /// Forgets everything (another project was opened).
    pub fn reset(&mut self) {
        if let Some(w) = &self.worker {
            w.cancel();
        }
        *self = Self {
            open: self.open,
            column: self.column,
            ..Self::default()
        };
    }

    /// The results shown in the 3D view, if a run is being viewed.
    pub fn viewed(&self) -> Option<Arc<RunResults>> {
        let (id, index) = self.viewing?;
        self.runs.get(&(id, index)).cloned()
    }

    /// "Run 3 of 7" while the full job goes, "Re-running run 3" for a row job.
    pub fn progress_text(&self) -> Option<String> {
        let w = self.worker.as_ref()?;
        let (index, total) = w.current;
        Some(match w.job {
            Job::All { .. } => format!("Run {} of {}", index + 1, total.max(1)),
            Job::Rows { .. } => format!("Running run {} again", index + 1),
        })
    }
}

impl SimpleSimApp {
    /// Opens or closes the Design study window (toolbar button).
    pub fn toggle_design_window(&mut self) {
        self.design.open = !self.design.open;
        if self.design.open {
            let first = self.doc.project().design_studies.first().map(|d| d.id);
            if self
                .design
                .selected
                .is_none_or(|s| self.doc.project().design_study(s).is_none())
            {
                self.design.selected = first;
            }
        }
    }

    /// Runs every value of design study `id`: the table is cleared first, then each run
    /// is recorded as it ends.
    pub fn start_design_run(&mut self, id: DesignStudyId) {
        if self.run.is_running() || self.design.is_running() {
            self.error = Some(BUSY.into());
            return;
        }
        let Some(ds) = self.doc.project().design_study(id) else {
            self.error = Some("That design study no longer exists.".into());
            return;
        };
        let problems = design::warnings(self.doc.project(), ds);
        if !problems.is_empty() {
            self.error = Some(problems.join(" "));
            return;
        }
        if let Err(e) = self.doc.apply(Command::ClearDesignTable { id }) {
            self.error = Some(format!("Could not start the design study. {e}"));
            return;
        }
        self.design.forget_design(id);
        self.design.note = None;
        self.design.selected = Some(id);
        self.design.worker = Some(DesignWorker::start(
            self.doc.project(),
            Job::All { design: id },
        ));
        self.status_note = "Running the design study".into();
    }

    /// Starts a job for rows that are not in memory, to show or compare them.
    fn start_design_rows(&mut self, id: DesignStudyId, indexes: Vec<usize>, then: Then) {
        if self.run.is_running() || self.design.is_running() {
            self.error = Some(BUSY.into());
            return;
        }
        self.design.worker = Some(DesignWorker::start(
            self.doc.project(),
            Job::Rows {
                design: id,
                indexes,
                then,
            },
        ));
        self.status_note = "Running the design study run again".into();
    }

    /// Clicking a row: shows that run in the 3D view (run again if it is not in memory).
    /// Refused while the table is out of date: a run made now would not be the run in the
    /// table, and an old run would hide that the study changed.
    pub fn show_design_row(&mut self, id: DesignStudyId, index: usize) {
        let Some(ds) = self.doc.project().design_study(id) else {
            return;
        };
        if design_table::is_out_of_date(self.doc.project(), ds) {
            self.design.note = Some(design_table::OUT_OF_DATE.into());
            return;
        }
        let base = ds.study;
        match ds.table.get(index).map(|r| r.state.clone()) {
            Some(RowState::Done) => {}
            Some(RowState::Failed { message }) => {
                self.design.note = Some(format!("Run {} did not run: {message}", index + 1));
                return;
            }
            _ => {
                self.design.note = Some(format!("Run {} has no results yet.", index + 1));
                return;
            }
        }
        if self.design.results(id, index).is_some() {
            self.doc.set_active_study(base);
            self.compare.leave();
            self.design.viewing = Some((id, index));
            self.design.note = None;
            self.status_note = format!("Showing run {} of the design study", index + 1);
        } else {
            self.start_design_rows(id, vec![index], Then::Show);
        }
    }

    /// Stops showing a design run: the study's own results come back.
    pub fn stop_viewing_design_run(&mut self) {
        self.design.viewing = None;
    }

    /// Opens the ticked rows (2 to 4) in the Compare view, running again those that are
    /// not in memory.
    pub fn compare_design_rows(&mut self, id: DesignStudyId) {
        if self
            .doc
            .project()
            .design_study(id)
            .is_some_and(|ds| design_table::is_out_of_date(self.doc.project(), ds))
        {
            self.design.note = Some(design_table::OUT_OF_DATE.into());
            return;
        }
        let rows: Vec<usize> = self.design.chosen.iter().copied().collect();
        if rows.len() < 2 || rows.len() > crate::compare::MAX_PANES {
            self.design.note = Some(format!(
                "Tick from 2 to {} runs to compare.",
                crate::compare::MAX_PANES
            ));
            return;
        }
        let missing: Vec<usize> = rows
            .iter()
            .copied()
            .filter(|i| self.design.results(id, *i).is_none())
            .collect();
        if missing.is_empty() {
            self.enter_design_compare(id, &rows);
        } else {
            self.start_design_rows(id, missing, Then::Compare);
        }
    }

    fn enter_design_compare(&mut self, id: DesignStudyId, rows: &[usize]) {
        let project = self.doc.project();
        let Some(ds) = project.design_study(id) else {
            return;
        };
        let runs: Vec<crate::compare::DesignRun> = rows
            .iter()
            .enumerate()
            .filter_map(|(k, i)| {
                let row = ds.table.get(*i)?;
                let label = format!(
                    "Run {}: {}",
                    i + 1,
                    simplesim_core::design_table::value_text(
                        project,
                        ds,
                        &row.value,
                        project.display_units,
                    )
                );
                Some(crate::compare::DesignRun {
                    id: crate::compare::synthetic_study(k),
                    label,
                    results: Arc::clone(self.design.results(id, *i)?),
                })
            })
            .collect();
        if runs.len() < 2 {
            self.design.note =
                Some("Those runs are not available. Run the design study again.".into());
            return;
        }
        let start = if self.view.flat {
            crate::view3d::Camera::default()
        } else {
            self.view.camera
        };
        self.design.viewing = None;
        self.compare.enter_design(
            runs,
            (self.results.plots().current(), self.results.criterion()),
            start,
        );
        self.status_note = "Comparing design study runs side by side".into();
    }

    /// Cancels a running design job (Stop, Cancel).
    pub fn stop_design_run(&mut self) {
        if let Some(w) = &self.design.worker {
            w.cancel();
            self.status_note = "Stopping the design study".into();
        }
    }

    /// Once per frame: collects what the worker sent, records rows in the project and
    /// acts on a finished job.
    pub fn design_frame(&mut self, ctx: &egui::Context) {
        self.drop_out_of_date_design_runs();
        let Some(worker) = self.design.worker.as_mut() else {
            return;
        };
        let job = worker.job.clone();
        let updates = worker.poll();
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let id = job.design();
        for update in updates {
            match update {
                Update::Event(DesignEvent::Started { .. }) => {}
                Update::Event(DesignEvent::Row {
                    index,
                    row,
                    results,
                }) => {
                    if matches!(job, Job::All { .. })
                        && let Err(e) = self.doc.apply(Command::RecordDesignRow {
                            id,
                            index,
                            row: row.clone(),
                        })
                    {
                        self.design.note = Some(format!("Could not record run {}. {e}", index + 1));
                    }
                    if let Some(r) = results {
                        self.design.keep(id, index, Arc::new(*r));
                    }
                }
                Update::Finished(result) => {
                    self.design.worker = None;
                    self.finish_design_job(&job, result);
                    return;
                }
            }
        }
    }

    /// Forgets the in-memory runs (and stops showing one) of a design study whose base
    /// study changed since the runs: they are from before a change and must not be shown
    /// as current.
    fn drop_out_of_date_design_runs(&mut self) {
        if self.design.kept() == 0 && self.design.viewing.is_none() {
            return;
        }
        let project = self.doc.project();
        let stale: Vec<DesignStudyId> = project
            .design_studies
            .iter()
            .filter(|d| design_table::is_out_of_date(project, d))
            .map(|d| d.id)
            .collect();
        // A design study that no longer exists has no runs to keep.
        let gone: Vec<DesignStudyId> = self
            .design
            .runs
            .keys()
            .map(|(d, _)| *d)
            .filter(|d| project.design_study(*d).is_none())
            .collect();
        for id in stale.into_iter().chain(gone) {
            self.design.forget_design(id);
        }
    }

    fn finish_design_job(&mut self, job: &Job, result: Result<(), String>) {
        let id = job.design();
        if let Err(why) = result {
            self.design.note = Some(why);
            return;
        }
        let summary = self.doc.project().design_study(id).map(|d| {
            let done = d.table.iter().filter(|r| r.state == RowState::Done).count();
            let failed = d
                .table
                .iter()
                .filter(|r| matches!(r.state, RowState::Failed { .. }))
                .count();
            let cancelled = d
                .table
                .iter()
                .filter(|r| r.state == RowState::Cancelled)
                .count();
            (done, failed, cancelled)
        });
        match job {
            Job::All { .. } => {
                if let Some((done, failed, cancelled)) = summary {
                    let mut text = format!("Design study finished: {done} runs done");
                    if failed > 0 {
                        text.push_str(&format!(", {failed} failed"));
                    }
                    if cancelled > 0 {
                        text.push_str(&format!(", {cancelled} cancelled"));
                    }
                    self.status_note = text;
                }
                self.recovery.request_write();
            }
            Job::Rows { indexes, then, .. } => match then {
                Then::Show => {
                    if let Some(&index) = indexes.first() {
                        if self.design.results(id, index).is_some() {
                            self.show_design_row(id, index);
                        } else {
                            self.design.note =
                                Some(format!("Run {} could not be run again.", index + 1));
                        }
                    }
                }
                Then::Compare => {
                    let rows: Vec<usize> = self.design.chosen.iter().copied().collect();
                    if rows.iter().all(|i| self.design.results(id, *i).is_some()) {
                        self.enter_design_compare(id, &rows);
                    } else {
                        self.design.note = Some(
                            "Some runs could not be run again, so Compare did not open.".into(),
                        );
                    }
                }
            },
        }
    }

    /// Saves the set-up form through a command.
    pub fn save_design_form(&mut self) {
        let Some(form) = self.design.form.clone() else {
            return;
        };
        let command = match form.command(self.doc.project()) {
            Ok(c) => c,
            Err(e) => {
                self.design.form_error = Some(e);
                return;
            }
        };
        let renamed = form.id.is_some_and(|id| {
            self.doc
                .project()
                .design_study(id)
                .is_some_and(|d| d.name != form.name.trim())
        });
        match self.doc.apply(command) {
            Ok(outcome) => {
                let id = form
                    .id
                    .or_else(|| outcome.created.first().map(|n| DesignStudyId(*n)));
                if let Some(id) = id {
                    if renamed {
                        let _ = self.doc.apply(Command::Rename {
                            id: id.0,
                            name: form.name.trim().to_string(),
                        });
                    }
                    self.design.forget_design(id);
                    self.design.selected = Some(id);
                }
                self.design.form = None;
                self.design.form_error = None;
            }
            Err(e) => self.design.form_error = Some(e.to_string()),
        }
    }

    /// Writes the table of `id` as CSV where the user picks.
    pub fn export_design_csv(&mut self, id: DesignStudyId) {
        let Some(ds) = self.doc.project().design_study(id) else {
            return;
        };
        let text = simplesim_core::design_table::to_csv(
            self.doc.project(),
            ds,
            self.doc.project().display_units,
        );
        let suggested = format!("{}.csv", ds.name);
        let Some(path) = rfd::FileDialog::new()
            .add_filter("CSV table", &["csv"])
            .set_file_name(&suggested)
            .save_file()
        else {
            return;
        };
        self.design.note = Some(match std::fs::write(&path, text) {
            Ok(()) => format!("Saved {}", path.display()),
            Err(e) => format!("Could not save the table. {e}"),
        });
    }
}

#[cfg(test)]
mod tests;
