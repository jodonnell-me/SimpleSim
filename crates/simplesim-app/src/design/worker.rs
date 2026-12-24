//! The design study's background run: one worker thread that does the runs one after
//! another (each run already uses every core), reports progress and can be cancelled.
//! It uses the same `RunControl` and `crate::run::solve_study` as a normal run.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use simplesim_core::design;
use simplesim_core::run::{Progress, RunControl};
use simplesim_core::{DesignStudyId, Project};
use simplesim_solver::design_run::{DesignEvent, run_design, run_design_row};

/// What to do with the runs when a re-run of single rows has finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// Show the (one) run in the 3D view.
    Show,
    /// Open the chosen runs in the Compare view.
    Compare,
}

/// What the worker was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// Every row; the table is recorded.
    All {
        /// The design study.
        design: DesignStudyId,
    },
    /// Only these rows again, to have their results in memory (the table is not
    /// changed).
    Rows {
        /// The design study.
        design: DesignStudyId,
        /// The rows (0 based), in order.
        indexes: Vec<usize>,
        /// What to do afterwards.
        then: Then,
    },
}

impl Job {
    /// The design study.
    pub fn design(&self) -> DesignStudyId {
        match self {
            Job::All { design } | Job::Rows { design, .. } => *design,
        }
    }
}

/// What the worker sends.
#[derive(Debug)]
pub enum Update {
    /// A progress or row event.
    Event(DesignEvent),
    /// The worker ended (an error only when the design study was gone).
    Finished(Result<(), String>),
}

/// A running job.
pub struct DesignWorker {
    /// What it does.
    pub job: Job,
    control: RunControl,
    rx: Receiver<Update>,
    /// The run now going (0 based) and the number of runs, as last reported.
    pub current: (usize, usize),
    started: Instant,
}

impl DesignWorker {
    /// Starts `job` on a copy of `project`.
    pub fn start(project: &Project, job: Job) -> Self {
        let control = RunControl::new();
        let worker_control = control.clone();
        let project = project.clone();
        let (tx, rx) = mpsc::channel();
        let worker_job = job.clone();
        // A thread that cannot start drops the sender, which the window notices.
        let _ = simplesim_mesh::background::spawn("design-study", move || {
            let solve =
                |p: &Project, study, ctl: &RunControl| crate::run::solve_study(p, study, ctl);
            let result = match &worker_job {
                Job::All { design } => run_design(
                    &project,
                    *design,
                    &simplesim_mesh::joints_for_row,
                    solve,
                    &worker_control,
                    |e| {
                        let _ = tx.send(Update::Event(e));
                    },
                ),
                Job::Rows {
                    design, indexes, ..
                } => rerun_rows(&project, *design, indexes, solve, &worker_control, |e| {
                    let _ = tx.send(Update::Event(e));
                }),
            };
            let _ = tx.send(Update::Finished(result));
        });
        Self {
            job,
            control,
            rx,
            current: (0, 0),
            started: Instant::now(),
        }
    }

    /// Asks the runs to stop; the run going and the later ones end as cancelled.
    pub fn cancel(&self) {
        self.control.cancel();
    }

    /// Progress of the run going (meshing, solving).
    pub fn progress(&self) -> Progress {
        self.control.progress()
    }

    /// Seconds since the job started.
    pub fn elapsed_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    /// Everything the worker has sent since the last call.
    pub fn poll(&mut self) -> Vec<Update> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(update) => {
                    if let Update::Event(DesignEvent::Started { index, total }) = &update {
                        self.current = (*index, *total);
                    }
                    out.push(update);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    out.push(Update::Finished(Err(
                        "The design study run stopped unexpectedly. Try Run again.".into(),
                    )));
                    break;
                }
            }
        }
        out
    }
}

/// Runs only `indexes` of design study `id` (their results are wanted in memory).
fn rerun_rows(
    project: &Project,
    id: DesignStudyId,
    indexes: &[usize],
    mut solve: impl FnMut(
        &Project,
        simplesim_core::StudyId,
        &RunControl,
    ) -> Result<simplesim_core::run::RunResults, simplesim_solver::RunError>,
    control: &RunControl,
    mut on_event: impl FnMut(DesignEvent),
) -> Result<(), String> {
    let ds = project
        .design_study(id)
        .ok_or("That design study no longer exists.")?
        .clone();
    let values = design::expand(&ds.values);
    let total = values.len();
    for &index in indexes {
        let Some(value) = values.get(index).copied() else {
            continue;
        };
        on_event(DesignEvent::Started { index, total });
        let (row, results) = run_design_row(
            project,
            &ds,
            value,
            &simplesim_mesh::joints_for_row,
            &mut solve,
            control,
        );
        on_event(DesignEvent::Row {
            index,
            row,
            results: results.map(Box::new),
        });
        if control.is_cancelled() {
            break;
        }
    }
    Ok(())
}
