//! "Replace with a newer STEP file…" for beams drawn from the lines of a CAD file (0.9.6):
//! the file is read in the background, a window says what changes, and Replace applies it
//! as one undo step.

use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{Align2, RichText, vec2};
use egui_phosphor::regular as icons;
use simplesim_core::{Command, FrameId, NewFrameFile, StepFile};

use crate::app::SimpleSimApp;
use crate::import;

/// A read file that waits for Replace or Cancel.
pub struct Pending {
    /// The frame.
    pub frame: FrameId,
    /// The new file with its beams.
    pub file: NewFrameFile,
    /// What replacing would do.
    pub lines: Vec<String>,
}

type Read = Result<(NewFrameFile, Vec<String>), String>;

/// What is being read or waits for an answer.
#[derive(Default)]
pub struct FrameReimport {
    job: Option<(FrameId, Receiver<Read>)>,
    /// The report window, while it is open.
    pub pending: Option<Pending>,
}

/// Reads the lines of a CAD file, as the background thread does.
pub fn read(path: &Path) -> Read {
    let name = (path.file_name()).map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read '{name}'. {e}"))?;
    let cad =
        simplesim_mesh::read_cad(&name, &bytes).map_err(|e| import::import_message(&name, &e))?;
    let Some(lines) = cad.lines else {
        return Err(format!(
            "Could not use '{name}'. It has no lines for beams."
        ));
    };
    let notes = cad.notes.into_iter().chain(lines.notes.clone()).collect();
    Ok((lines.new_file(StepFile::new(name, bytes)), notes))
}

/// The menu entry for a frame that came from a CAD file.
pub fn frame_entry(app: &mut SimpleSimApp, ui: &mut egui::Ui, frame: FrameId) {
    if !(app.doc.project().frame(frame)).is_some_and(|f| f.source.is_some()) {
        return;
    }
    if ui.button(crate::reimport::MENU_TEXT).clicked() {
        ui.close();
        let Some(path) = import::pick_cad_path() else {
            return;
        };
        start(app, frame, path);
    }
}

/// Starts reading `path` for `frame`.
pub fn start(app: &mut SimpleSimApp, frame: FrameId, path: std::path::PathBuf) {
    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new()
        .name("cad-reimport-lines".into())
        .spawn(move || {
            let _ = tx.send(read(&path));
        });
    match spawned {
        Ok(_) => app.setup.reimport.frames.job = Some((frame, rx)),
        Err(e) => app.error = Some(format!("Could not start reading the file. {e}")),
    }
}

/// True while a file is being read.
pub fn is_reading(app: &SimpleSimApp) -> bool {
    app.setup.reimport.frames.job.is_some()
}

/// Each frame: picks up a finished read and draws the report window.
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    if let Some((id, rx)) = &app.setup.reimport.frames.job {
        let id = *id;
        match rx.try_recv() {
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            answer => {
                app.setup.reimport.frames.job = None;
                let read =
                    answer.unwrap_or_else(|_| Err("Reading the file stopped unexpectedly.".into()));
                let pending = read.and_then(|(file, notes)| {
                    let report = simplesim_core::beams::plan(app.doc.project(), id, &file)?;
                    let mut lines = report.lines();
                    lines.extend(notes);
                    Ok(Pending {
                        frame: id,
                        file,
                        lines,
                    })
                });
                match pending {
                    Ok(p) => app.setup.reimport.frames.pending = Some(p),
                    Err(message) => app.error = Some(message),
                }
            }
        }
    }
    window(app, ctx);
}

fn window(app: &mut SimpleSimApp, ctx: &egui::Context) {
    let Some(pending) = app.setup.reimport.frames.pending.take() else {
        return;
    };
    let mut replace = false;
    let mut cancel = false;
    egui::Window::new("Replace the lines with a newer file")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(RichText::new(&pending.file.step.file_name).strong());
            for line in &pending.lines {
                ui.label(crate::glyphs::glyphs(line));
            }
            ui.add_space(6.0);
            ui.label(RichText::new("You can undo this with Undo.").weak());
            ui.horizontal(|ui| {
                replace = ui.button(format!("{} Replace", icons::CHECK)).clicked();
                cancel = ui.button(format!("{} Cancel", icons::X)).clicked();
            });
        });
    if replace {
        crate::editors::apply_and_report(
            app,
            Command::ReplaceFrameFile {
                frame: pending.frame,
                file: pending.file,
            },
        );
    } else if !cancel {
        app.setup.reimport.frames.pending = Some(pending);
    }
}
