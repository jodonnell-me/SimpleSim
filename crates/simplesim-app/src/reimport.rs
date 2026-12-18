//! "Replace with a newer STEP file…" (issue #121): right-click the Part row of the work
//! tree, pick the changed CAD file, read it in the background, then a dialog shows the
//! re-import report ("6 of 7 faces found …", what lost faces) with Replace and Cancel.
//! Replace applies `Command::ReplacePartGeometry` through the document: one undo step.
//!
//! Sections keep their 2D shape: the app cannot recompute section edges yet (that
//! needs the section cut from issue #105), so no section edges are sent and the report
//! says so for each section of the part.

use std::sync::Arc;
use std::time::Duration;

use egui::{Align2, RichText, Ui, vec2};
use egui_phosphor::regular as icons;
use simplesim_core::reimport::{ReimportReport, plan};
use simplesim_core::run::DisplayMesh;
use simplesim_core::{Command, CommandError, Face, PartId, StepFile};

use crate::app::SimpleSimApp;
use crate::import::{self, ImportDone, ImportJob};

/// The words of the menu entry on the Part row.
pub const MENU_TEXT: &str = "Replace with a newer STEP file…";

/// A newer CAD file that has been read and waits for the user's Replace or Cancel.
pub struct Pending {
    /// The part to replace.
    pub part: PartId,
    /// Original file name of the new file.
    pub file_name: String,
    /// The new file's contents.
    pub bytes: Vec<u8>,
    /// The new file's faces.
    pub faces: Vec<Face>,
    /// The new display mesh.
    pub display: Arc<DisplayMesh>,
    /// What replacing would do.
    pub report: ReimportReport,
}

/// Re-import state kept between frames (in `Setup`).
#[derive(Default)]
pub struct ReimportState {
    /// The new file being read, and the part it will replace.
    pub job: Option<(PartId, ImportJob)>,
    /// A read file waiting for Replace or Cancel.
    pub pending: Option<Pending>,
}

/// The right-click menu of the work tree's Part row.
pub fn part_menu(app: &mut SimpleSimApp, ui: &mut Ui) {
    let part = app.doc.active_study().and_then(|s| s.part);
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
    match ImportJob::start(&path) {
        Ok(job) => {
            app.status_note = format!("Reading {}…", job.file_name());
            app.setup.reimport.job = Some((part, job));
        }
        Err(message) => app.error = Some(message),
    }
}

/// Builds the pending replacement from a finished read, or a plain-English message.
pub fn pending_from(app: &SimpleSimApp, part: PartId, done: ImportDone) -> Result<Pending, String> {
    let imported = done.result?;
    let report = plan(app.doc.project(), part, &imported.faces, &[])
        .ok_or_else(|| "The part to replace is no longer in the project.".to_owned())?;
    Ok(Pending {
        part,
        file_name: done.file_name,
        bytes: done.bytes,
        faces: imported.faces,
        display: Arc::new(imported.display),
        report,
    })
}

/// Applies a pending replacement as one undo step and shows the new part.
pub fn replace(app: &mut SimpleSimApp, pending: Pending) -> Result<(), CommandError> {
    let Pending {
        part,
        file_name,
        bytes,
        faces,
        display,
        ..
    } = pending;
    let outcome = app.doc.apply(Command::ReplacePartGeometry {
        part,
        step: StepFile::new(file_name, bytes),
        faces,
        sections: Vec::new(),
    })?;
    app.parts.insert_ready(app.doc.project(), part, display);
    app.setup.idle_selection.clear();
    app.status_note = outcome.description;
    Ok(())
}

/// Each frame: picks up a finished read and draws the report dialog.
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    if let Some((part, job)) = app.setup.reimport.job.as_mut() {
        let part = *part;
        match job.poll() {
            Some(done) => {
                app.setup.reimport.job = None;
                match pending_from(app, part, done) {
                    Ok(p) => app.setup.reimport.pending = Some(p),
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
                    pending.report.part_name, pending.file_name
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
        let name = pending.file_name.clone();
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
    use simplesim_mesh::ImportedPart;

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

    fn done(faces: Vec<Face>) -> ImportDone {
        ImportDone {
            file_name: "bracket-v2.step".into(),
            bytes: b"V2".to_vec(),
            result: Ok(ImportedPart {
                faces,
                display: DisplayMesh::default(),
            }),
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
    fn a_failed_read_is_a_plain_message() {
        let app = SimpleSimApp::with_settings(UiSettings::default());
        let failed = ImportDone {
            file_name: "x.step".into(),
            bytes: Vec::new(),
            result: Err("Could not import 'x.step'. Bad file.".into()),
        };
        let err = pending_from(&app, PartId(1), failed).err().unwrap();
        assert_eq!(err, "Could not import 'x.step'. Bad file.");
    }
}
