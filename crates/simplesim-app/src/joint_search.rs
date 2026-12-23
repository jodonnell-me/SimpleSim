//! The automatic joints are found on a worker thread (`simplesim_mesh::with_joints` works
//! on a copy of the project), so that the search never freezes the window. When it is done
//! its commands join the undo step that made the joints out of date
//! ([`simplesim_core::Session::append_to_step`]): the edit and its joints undo and redo as
//! one.
//!
//! Nothing made meanwhile is lost: when the project has changed since the search started,
//! the answer is thrown away and the search starts again on the project as it is now. An
//! undo that brings back a state whose joints were not found yet starts one too.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use simplesim_core::Project;
use simplesim_core::assembly::joints_current;
use simplesim_mesh::JointUpdate;

use crate::app::SimpleSimApp;

/// The words shown while a search runs.
pub const SEARCHING: &str = "Finding joints…";

struct Job {
    /// The project the search was made for.
    project: Project,
    rx: Receiver<Result<JointUpdate, String>>,
}

/// The search that is running, and the project for which the last one failed.
#[derive(Default)]
pub struct JointSearcher {
    job: Option<Job>,
    failed: Option<Project>,
}

impl JointSearcher {
    /// True while a search runs.
    pub fn is_searching(&self) -> bool {
        self.job.is_some()
    }
}

/// True while a search runs, or one is about to start because a change made the joints out
/// of date. A run started now would be refused.
pub fn waiting(app: &SimpleSimApp) -> bool {
    let project = app.doc.project();
    app.joints.job.is_some() || (app.joints.failed.as_ref() != Some(project) && stale(project))
}

/// True when some study's joints do not match its parts.
fn stale(project: &Project) -> bool {
    project
        .studies
        .iter()
        .any(|s| !joints_current(project, s.id))
}

fn start(project: Project, ctx: Option<egui::Context>) -> Result<Job, String> {
    let (tx, rx) = channel();
    let copy = project.clone();
    std::thread::Builder::new()
        .name("find-joints".into())
        .spawn(move || {
            let result = simplesim_mesh::with_joints(&copy, Vec::new()).map_err(|e| e.to_string());
            let _ = tx.send(result);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        })
        .map_err(|e| format!("Could not start finding the joints. {e}"))?;
    Ok(Job { project, rx })
}

/// Takes a finished search and starts one when joints are out of date. Call every frame.
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    take(app);
    start_if_needed(app, Some(ctx));
    if app.joints.job.is_some() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

fn start_if_needed(app: &mut SimpleSimApp, ctx: Option<&egui::Context>) {
    let project = app.doc.project();
    // A search that failed is not repeated until something changes.
    if app.joints.job.is_some() || app.joints.failed.as_ref() == Some(project) || !stale(project) {
        return;
    }
    match start(project.clone(), ctx.cloned()) {
        Ok(job) => app.joints.job = Some(job),
        Err(why) => {
            app.joints.failed = Some(project.clone());
            app.error = Some(why);
        }
    }
}

fn take(app: &mut SimpleSimApp) {
    let Some(job) = app.joints.job.take() else {
        return;
    };
    match job.rx.try_recv() {
        Ok(result) => done(app, job.project, result),
        Err(TryRecvError::Empty) => app.joints.job = Some(job),
        Err(TryRecvError::Disconnected) => done(
            app,
            job.project,
            Err("Finding the joints stopped unexpectedly.".into()),
        ),
    }
}

fn done(app: &mut SimpleSimApp, asked_for: Project, result: Result<JointUpdate, String>) {
    if *app.doc.project() != asked_for {
        return;
    }
    let step = app.doc.session().last_step();
    let problems = match result {
        Ok(update) => match app.doc.session_mut().append_to_step(step, update.commands) {
            Ok(_) => update.problems,
            Err(e) => vec![format!("The joints could not be stored. {e}")],
        },
        Err(why) => vec![why],
    };
    if !problems.is_empty() {
        app.joints.failed = Some(app.doc.project().clone());
        crate::parts_scene::show_problems(app, &problems);
    }
}

/// Waits until the joints are up to date (screenshots and tests, not the window).
pub fn finish(app: &mut SimpleSimApp) {
    loop {
        start_if_needed(app, None);
        let Some(job) = app.joints.job.take() else {
            return;
        };
        let result = job
            .rx
            .recv()
            .unwrap_or_else(|_| Err("Finding the joints stopped unexpectedly.".into()));
        done(app, job.project, result);
    }
}
