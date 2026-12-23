//! "Replace with a newer STEP file…" (issue #121): right-click the Part row of the work
//! tree, pick the changed CAD file, read it in the background, then a dialog shows the
//! re-import report ("6 of 7 faces found …", what lost faces) with Replace and Cancel.
//! Replace applies `Command::ReplacePartGeometry` through the document: one undo step.
//!
//! Reading the file and cutting the part's 2D sections from it (for their new edges,
//! `simplesim_mesh::reimport_sections`) both use Gmsh, so both run on a background
//! thread, on a copy of the project. A section that cannot be updated keeps its old 2D
//! shape and the report says why.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{Align2, RichText, Ui, vec2};
use egui_phosphor::regular as icons;
use simplesim_core::reimport::{ReimportReport, plan};
use simplesim_core::run::DisplayMesh;
use simplesim_core::{Command, CommandError, Face, PartEdge, PartId, Project, StepFile};
use simplesim_mesh::{
    BodiesUpdate, SectionUpdates, parts_of_file, read_bodies, reimport_sections, replace_file,
};

use crate::app::SimpleSimApp;
use crate::import;

/// The words of the menu entry on the Part row.
pub const MENU_TEXT: &str = "Replace with a newer STEP file…";

/// What the background thread sends back: the new file read with Gmsh.
pub struct Read {
    /// Original file name of the new file.
    pub file_name: String,
    /// The new file's contents.
    pub bytes: Vec<u8>,
    /// The new file's faces.
    pub faces: Vec<Face>,
    /// The new file's CAD edges.
    pub edges: Vec<PartEdge>,
    /// The new display mesh.
    pub display: DisplayMesh,
    /// New edges of the part's sections, and the sections that keep their old shape.
    pub sections: SectionUpdates,
}

/// What the read found: one part to replace, or the parts of an assembly file.
pub enum Answer {
    /// One part from a file with one body.
    One(Box<Read>),
    /// Several bodies: each part of the old file with its body in the new one.
    Bodies(Box<BodiesUpdate>),
}

/// A newer CAD file that has been read and waits for the user's Replace or Cancel.
pub struct Pending {
    /// The part to replace.
    pub part: PartId,
    /// The new file read with Gmsh.
    pub read: Read,
    /// What replacing would do.
    pub report: ReimportReport,
}

/// A read in progress.
pub struct Job {
    part: PartId,
    file_name: String,
    rx: Receiver<Result<Answer, String>>,
}

impl Job {
    /// Reads the file at `path` and starts reading it as CAD, and cutting the sections
    /// of `part` in `project` from it, on a background thread.
    pub fn start(path: &Path, project: Project, part: PartId) -> Result<Self, String> {
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let bytes =
            std::fs::read(path).map_err(|e| format!("Could not read '{file_name}'. {e}"))?;
        let (tx, rx) = channel();
        let name = file_name.clone();
        std::thread::Builder::new()
            .name("cad-reimport".into())
            .spawn(move || {
                let _ = tx.send(read_new_file(&project, part, name, bytes));
            })
            .map_err(|e| format!("Could not start reading '{file_name}'. {e}"))?;
        Ok(Self {
            part,
            file_name,
            rx,
        })
    }

    /// Takes the result if the read has finished. `None` while it is still running.
    pub fn poll(&mut self) -> Option<Result<Answer, String>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(format!(
                "Could not read '{}'. The reading stopped unexpectedly.",
                self.file_name
            ))),
        }
    }
}

/// The body of the background thread.
fn read_new_file(
    project: &Project,
    part: PartId,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<Answer, String> {
    let failed = |e| import::import_message(&file_name, &e);
    // A part from a file with surfaces is replaced by the new file's surfaces.
    let surfaces = project.part(part).and_then(|p| p.shell.as_ref());
    if surfaces.is_some_and(|s| s.source == simplesim_core::ShellSource::SurfaceFile) {
        let cad = simplesim_mesh::read_cad(&file_name, &bytes).map_err(failed)?;
        let Some(found) = cad.surfaces else {
            return Err(format!(
                "Could not use '{file_name}'. It has no surfaces, and the part is calculated as \
                 a shell of surfaces."
            ));
        };
        return Ok(Answer::One(Box::new(Read {
            file_name,
            bytes,
            faces: found.part.faces,
            edges: found.part.edges,
            display: found.part.display,
            sections: SectionUpdates::default(),
        })));
    }
    let mut bodies = read_bodies(&file_name, &bytes).map_err(failed)?;
    // A part of a file with several bodies, or a new file with several: match the bodies.
    let assembly = bodies.len() > 1
        || project.part(part).is_some_and(|p| p.body.is_some())
        || parts_of_file(project, part).len() > 1;
    if assembly {
        let update = replace_file(project, part, &file_name, &bytes).map_err(failed)?;
        return Ok(Answer::Bodies(Box::new(update)));
    }
    let Some(imported) = bodies.pop().map(|b| b.part) else {
        return Err(format!(
            "Could not read '{file_name}'. It has no solid body."
        ));
    };
    let step = StepFile::new(file_name.clone(), bytes.clone());
    let sections = reimport_sections(project, part, &step, &imported.faces);
    Ok(Answer::One(Box::new(Read {
        file_name,
        bytes,
        faces: imported.faces,
        edges: imported.edges,
        display: imported.display,
        sections,
    })))
}

/// Re-import state kept between frames (in `Setup`).
#[derive(Default)]
pub struct ReimportState {
    /// The new file being read.
    pub job: Option<Job>,
    /// A read file waiting for Replace or Cancel.
    pub pending: Option<Pending>,
    /// A read assembly file waiting for the user's choices (see [`crate::replace_window`]).
    pub bodies: Option<BodiesUpdate>,
    /// The same for beams drawn from CAD lines.
    pub frames: crate::reimport_frame::FrameReimport,
}

/// The menu entry for beams drawn from CAD lines.
pub fn frame_entry(app: &mut SimpleSimApp, ui: &mut Ui, frame: simplesim_core::FrameId) {
    crate::reimport_frame::frame_entry(app, ui, frame);
}

/// The right-click menu of the work tree's Part row.
pub fn part_menu(app: &mut SimpleSimApp, ui: &mut Ui) {
    let part = app.doc.active_study().and_then(|s| s.part);
    menu_entry(app, ui, part);
}

/// "Replace with a newer STEP file…" for `part`.
pub fn menu_entry(app: &mut SimpleSimApp, ui: &mut Ui, part: Option<PartId>) {
    let button = ui.add_enabled(part.is_some(), egui::Button::new(MENU_TEXT));
    let button = button
        .on_hover_text("Read a changed CAD file of this part and keep its fixtures and loads")
        .on_disabled_hover_text("Import a part first");
    if button.clicked() {
        ui.close();
        if let Some(part) = part {
            start(app, part);
        }
    }
}

/// Opens the file dialog and starts reading the chosen file for `part`.
fn start(app: &mut SimpleSimApp, part: PartId) {
    if app.setup.import.is_some() || app.setup.reimport.job.is_some() {
        app.status_note = "Wait for the current import to finish".into();
        return;
    }
    let Some(path) = import::pick_cad_path() else {
        return;
    };
    match Job::start(&path, app.doc.project().clone(), part) {
        Ok(job) => {
            app.status_note = format!("Reading {}…", job.file_name);
            app.setup.reimport.job = Some(job);
        }
        Err(message) => app.error = Some(message),
    }
}

/// Builds the pending replacement from a finished read, or a plain-English message.
pub fn pending_from(app: &SimpleSimApp, part: PartId, read: Read) -> Result<Pending, String> {
    let mut report = plan(
        app.doc.project(),
        part,
        &StepFile::new(read.file_name.clone(), read.bytes.clone()),
        &read.faces,
        &read.edges,
        &read.sections.updated(),
    )
    .ok_or_else(|| "The part to replace is no longer in the project.".to_owned())?;
    report.kept_reasons = read.sections.kept.clone();
    Ok(Pending { part, read, report })
}

/// Applies a pending replacement as one undo step and shows the new part.
pub fn replace(app: &mut SimpleSimApp, pending: Pending) -> Result<(), CommandError> {
    let Pending { part, read, .. } = pending;
    let command = Command::ReplacePartGeometry {
        part,
        step: StepFile::new(read.file_name, read.bytes),
        faces: read.faces,
        edges: read.edges,
        sections: read.sections.edges,
    };
    let done = crate::part_edits::apply(&mut app.doc, vec![command])?;
    let description = done.into_iter().next().map(|o| o.text());
    // The drawing read from the file is at the file's place; a moved part is read again.
    let moved = app
        .doc
        .project()
        .part(part)
        .is_some_and(|p| p.placement.is_some());
    if !moved {
        app.parts
            .insert_ready(app.doc.project(), part, Arc::new(read.display));
    }
    app.setup.idle_selection.clear();
    app.status_note = description.unwrap_or_default();
    Ok(())
}

/// Each frame: picks up a finished read and draws the report dialog.
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    if let Some(job) = app.setup.reimport.job.as_mut() {
        let part = job.part;
        match job.poll() {
            Some(result) => {
                app.setup.reimport.job = None;
                let result = result.and_then(|answer| match answer {
                    Answer::One(read) => {
                        app.setup.reimport.pending = Some(pending_from(app, part, *read)?);
                        Ok(())
                    }
                    Answer::Bodies(update) => {
                        app.setup.reimport.bodies = Some(*update);
                        Ok(())
                    }
                });
                match result {
                    Ok(()) => {}
                    Err(message) => {
                        app.status_note = "Re-import failed".into();
                        app.error = Some(message);
                    }
                }
            }
            None => ctx.request_repaint_after(Duration::from_millis(200)),
        }
    }
    dialog(app, ctx);
    crate::replace_window::show(app, ctx);
    crate::reimport_frame::frame(app, ctx);
}

/// The re-import report with Replace and Cancel.
fn dialog(app: &mut SimpleSimApp, ctx: &egui::Context) {
    let Some(pending) = app.setup.reimport.pending.take() else {
        return;
    };
    let mut replace_clicked = false;
    let mut cancel = false;
    egui::Window::new("Replace with a newer STEP file")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(
                RichText::new(format!(
                    "Part '{}' from {}",
                    pending.report.part_name, pending.read.file_name
                ))
                .strong(),
            );
            ui.add_space(4.0);
            for line in pending.report.lines() {
                ui.label(line);
            }
            ui.add_space(6.0);
            ui.label(RichText::new("You can undo this with Undo.").weak());
            ui.horizontal(|ui| {
                if ui
                    .button(format!("{} Replace", icons::CHECK))
                    .on_hover_text("Use the new file and keep what was found")
                    .clicked()
                {
                    replace_clicked = true;
                }
                if ui
                    .button(format!("{} Cancel", icons::X))
                    .on_hover_text("Keep the old file")
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
    if replace_clicked {
        let name = pending.read.file_name.clone();
        if let Err(e) = replace(app, pending) {
            app.error = Some(format!("Could not replace the part with '{name}'. {e}"));
        }
    } else if !cancel {
        app.setup.reimport.pending = Some(pending);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::settings::UiSettings;
    use simplesim_core::{FaceId, FaceKind, FixtureKind, Target, Vec3};

    fn face(id: u32, x: f64) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::new(x, 0.0, 0.0),
            normal: Some(Vec3::new(0.0, 0.0, 1.0)),
            axis: None,
            radius: None,
            fingerprint: format!("plane {id} {x}"),
        }
    }

    fn done(faces: Vec<Face>) -> Read {
        Read {
            file_name: "bracket-v2.step".into(),
            bytes: b"V2".to_vec(),
            faces,
            edges: Vec::new(),
            display: DisplayMesh::default(),
            sections: SectionUpdates::default(),
        }
    }

    #[test]
    fn replace_keeps_found_faces_reports_lost_ones_and_undoes_in_one_step() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let faces = vec![face(1, 0.0), face(2, 100.0)];
        let part = import::add_part(&mut app.doc, "bracket.step", b"V1".to_vec(), faces).unwrap();
        let study = app.doc.active_study().unwrap().id;
        app.doc
            .apply(Command::AddFixture {
                study,
                name: "Base".into(),
                target: Target::Faces {
                    part,
                    faces: vec![FaceId(2)],
                },
                kind: FixtureKind::Fixed,
            })
            .unwrap();
        let before = app.doc.project().clone();

        // Face 1 is gone; face 2 moved 3 mm and is now numbered 5.
        let pending = pending_from(&app, part, done(vec![face(5, 103.0)])).unwrap();
        let lines = pending.report.lines();
        assert_eq!(
            lines[0],
            "1 of 2 faces found in the new file (0 unchanged, 1 found by position). \
             The new file has 1 face."
        );
        replace(&mut app, pending).unwrap();
        let p = app.doc.project();
        assert_eq!(p.part(part).unwrap().step.file_name, "bracket-v2.step");
        let target = &p.fixture_cells[0].fixtures[0].target;
        assert_eq!(
            *target,
            Target::Faces {
                part,
                faces: vec![FaceId(5)]
            }
        );
        assert_eq!(
            app.doc.undo().as_deref(),
            Some("Replace the CAD file of part 'bracket'")
        );
        assert_eq!(app.doc.project(), &before);
    }

    #[test]
    fn sections_left_out_are_reported_with_their_reason() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let faces = vec![face(1, 0.0)];
        let part = import::add_part(&mut app.doc, "bracket.step", b"V1".to_vec(), faces).unwrap();
        let mut read = done(vec![face(1, 0.0)]);
        read.sections.kept =
            vec!["Section 'Mid' keeps its old 2D shape: it misses the part.".into()];
        let pending = pending_from(&app, part, read).unwrap();
        assert!(
            pending
                .report
                .lines()
                .contains(&"Section 'Mid' keeps its old 2D shape: it misses the part.".to_owned())
        );
    }

    #[test]
    fn a_missing_file_is_a_plain_message() {
        let err = Job::start(
            Path::new("/no/such/file.step"),
            Project::new("t"),
            PartId(1),
        )
        .err()
        .unwrap();
        assert!(err.starts_with("Could not read 'file.step'."), "{err}");
    }
}
