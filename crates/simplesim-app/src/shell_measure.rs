//! The thickness of a shell made from a solid is measured by the window. When its CAD file
//! is replaced, the measured values and the edges of the shell are cleared; this measures
//! them again, on a thread, and the answer joins the undo step that cleared them.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use simplesim_core::run::RunControl;
use simplesim_core::{Command, Part, PartId, Project, ShellSource};

use crate::app::SimpleSimApp;

struct Job {
    part: Part,
    rx: Receiver<Result<Command, String>>,
}

/// The measurement that is running, and the part for which the last one failed.
#[derive(Default)]
pub struct ShellMeasurer {
    job: Option<Job>,
    failed: Option<Part>,
}

/// A shell from faces of a solid that has no edges stored: not measured yet.
fn unmeasured(part: &Part) -> bool {
    (part.shell.as_ref()).is_some_and(|s| {
        s.source == ShellSource::SolidFaces && s.edges.is_empty() && !s.faces.is_empty()
    })
}

fn wanted(project: &Project, failed: Option<&Part>) -> Option<Part> {
    (project.parts.iter())
        .find(|p| unmeasured(p) && Some(*p) != failed)
        .cloned()
}

/// Measures the faces of `part`'s shell and gives the command that stores the result.
fn measure(part: &Part, units: simplesim_core::DisplayUnits) -> Result<Command, String> {
    let shell = part.shell.as_ref().ok_or("The part has no shell.")?;
    let faces: Vec<_> = shell.faces.iter().map(|f| f.face).collect();
    let picked = simplesim_mesh::pick_shell(part, &faces, units, &RunControl::default())
        .map_err(|e| e.to_string())?;
    let faces = (shell.faces.iter())
        .map(|f| {
            let measured = picked.faces.iter().find(|x| x.face == f.face);
            simplesim_core::ShellFace {
                measured: measured.and_then(|m| m.measured),
                ..*f
            }
        })
        .collect();
    Ok(Command::SetPartShell {
        part: part.id,
        faces,
        edges: picked.edges,
    })
}

/// Takes a finished measurement and starts the next. Call every frame.
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    if let Some(job) = app.shells.job.take() {
        match job.rx.try_recv() {
            Err(TryRecvError::Empty) => app.shells.job = Some(job),
            answer => {
                let answer = answer.unwrap_or_else(|_| {
                    Err("Measuring the thickness stopped unexpectedly.".into())
                });
                done(app, job.part, answer);
            }
        }
    }
    if app.shells.job.is_none()
        && let Some(part) = wanted(app.doc.project(), app.shells.failed.as_ref())
    {
        let (tx, rx) = channel();
        let copy = part.clone();
        let units = app.doc.project().display_units;
        let spawned = std::thread::Builder::new()
            .name("remeasure-shell".into())
            .spawn(move || {
                let _ = tx.send(measure(&copy, units));
            });
        match spawned {
            Ok(_) => app.shells.job = Some(Job { part, rx }),
            Err(e) => {
                app.shells.failed = Some(part);
                app.error = Some(format!("Could not start measuring the thickness. {e}"));
            }
        }
    }
    if app.shells.job.is_some() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// True while a shell waits for its thickness.
pub fn is_busy(app: &SimpleSimApp) -> bool {
    app.shells.job.is_some() || wanted(app.doc.project(), app.shells.failed.as_ref()).is_some()
}

fn done(app: &mut SimpleSimApp, asked_for: Part, answer: Result<Command, String>) {
    let part = asked_for.id;
    // Changed meanwhile: the answer is for something else.
    if part_of(app.doc.project(), part) != Some(&asked_for) {
        return;
    }
    let step = app.doc.session().last_step();
    let problem = match answer {
        Ok(command) => (app.doc.session_mut())
            .append_to_step(step, vec![command])
            .err()
            .map(|e| e.to_string()),
        Err(why) => Some(why),
    };
    if let Some(why) = problem {
        app.shells.failed = Some(asked_for.clone());
        app.error = Some(format!(
            "The thickness of the shell of '{}' could not be measured. {why} Type the thickness \
             in the shell editor.",
            asked_for.name
        ));
    }
}

fn part_of(project: &Project, id: PartId) -> Option<&Part> {
    project.part(id)
}
