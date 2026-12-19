//! Import part: the file dialog, the background read of a STEP or IGES file with Gmsh,
//! and the commands that add the part to the project.
//!
//! Reading the file (`simplesim_mesh::import_cad`) takes a while, so it runs on a
//! background thread. The commands are applied on the window's thread, through
//! [`Document::apply`].

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use simplesim_core::{Command, CommandError, Dimension, Face, PartEdge, PartId, StepFile, StudyId};
use simplesim_mesh::{ImportedPart, MeshError};

use crate::document::Document;

/// Name of the file-type filter in the import dialog.
pub const FILTER_NAME: &str = "CAD file (*.step, *.stp, *.iges, *.igs)";

/// File extensions the import dialog accepts.
pub const EXTENSIONS: [&str; 4] = ["step", "stp", "iges", "igs"];

/// What the background read sends back.
#[derive(Debug)]
pub struct ImportDone {
    /// Original file name, for example "bracket.step".
    pub file_name: String,
    /// The file contents, kept so they can be embedded in the project.
    pub bytes: Vec<u8>,
    /// The faces and the display mesh, or a plain-English message.
    pub result: Result<ImportedPart, String>,
}

/// A read in progress. Poll it every frame.
pub struct ImportJob {
    file_name: String,
    rx: Receiver<ImportDone>,
}

impl ImportJob {
    /// Reads the file at `path` and starts reading it as CAD on a background thread.
    /// Errors (the file cannot be read, the thread cannot start) are plain English.
    pub fn start(path: &Path) -> Result<Self, String> {
        let file_name = file_name_of(path);
        let bytes =
            std::fs::read(path).map_err(|e| format!("Could not read '{file_name}'. {e}"))?;
        let (tx, rx): (Sender<ImportDone>, Receiver<ImportDone>) = channel();
        let thread_name = file_name.clone();
        let thread_bytes = bytes.clone();
        std::thread::Builder::new()
            .name("cad-import".into())
            .spawn(move || run_import(&thread_name, thread_bytes, &tx))
            .map_err(|e| format!("Could not start reading '{file_name}'. {e}"))?;
        Ok(Self { file_name, rx })
    }

    /// The name of the file being read.
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// Takes the result if the read has finished. `None` while it is still running.
    pub fn poll(&mut self) -> Option<ImportDone> {
        match self.rx.try_recv() {
            Ok(done) => Some(done),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(ImportDone {
                file_name: self.file_name.clone(),
                bytes: Vec::new(),
                result: Err(format!(
                    "Could not import '{}'. The reading stopped unexpectedly.",
                    self.file_name
                )),
            }),
        }
    }
}

/// The body of the background thread: read the CAD file, send the answer.
fn run_import(file_name: &str, bytes: Vec<u8>, tx: &Sender<ImportDone>) {
    let result =
        simplesim_mesh::import_cad(file_name, &bytes).map_err(|e| import_message(file_name, &e));
    let _ = tx.send(ImportDone {
        file_name: file_name.to_owned(),
        bytes,
        result,
    });
}

/// The plain-English message for a failed import.
pub fn import_message(file_name: &str, error: &MeshError) -> String {
    format!("Could not import '{file_name}'. {error}")
}

/// The part's name in the project: the file name without its extension.
pub fn part_name_for(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Part".into())
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Adds a part read from a CAD file to the project, as one undo step ("Import part 'x'").
///
/// Applies `AddPart`. If the project has no study, it also creates "Study 1" for the
/// part and makes it the active study; otherwise it points the active study at the new
/// part (`SetStudyPart`). Returns the new part's id.
pub fn add_part(
    doc: &mut Document,
    file_name: &str,
    bytes: Vec<u8>,
    faces: Vec<Face>,
) -> Result<PartId, CommandError> {
    add_part_with_edges(doc, file_name, bytes, faces, Vec::new())
}

/// [`add_part`] with the part's CAD edges (`simplesim_mesh::ImportedPart::edges`), as
/// a real import gives them; [`add_part`] leaves them empty ("not known").
pub fn add_part_with_edges(
    doc: &mut Document,
    file_name: &str,
    bytes: Vec<u8>,
    faces: Vec<Face>,
    edges: Vec<PartEdge>,
) -> Result<PartId, CommandError> {
    let name = part_name_for(file_name);
    let active = doc.active_study().map(|s| s.id);
    let file_name_owned = file_name.to_owned();
    let (part, new_study) = doc.apply_group(format!("Import part '{name}'"), |g| {
        let created = g.apply(Command::AddPart {
            name: name.clone(),
            step: StepFile::new(file_name_owned, bytes),
            faces,
            edges,
        })?;
        let part = PartId(created.created[0]);
        match active {
            Some(study) => {
                g.apply(Command::SetStudyPart {
                    study,
                    part: Some(part),
                })?;
                Ok((part, None))
            }
            None => {
                let created = g.apply(Command::NewStudy {
                    name: "Study 1".into(),
                    dimension: Dimension::Solid3d,
                    part: Some(part),
                    section: None,
                })?;
                Ok((part, Some(StudyId(created.created[0]))))
            }
        }
    })?;
    if let Some(study) = new_study {
        doc.set_active_study(study);
    }
    Ok(part)
}

/// Asks for a CAD file to import.
pub fn pick_cad_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(FILTER_NAME, &EXTENSIONS)
        .pick_file()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::{FaceId, FaceKind, Project, Vec3, file};

    fn face(id: u32) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: Some(Vec3::new(0.0, 0.0, 1.0)),
            axis: None,
            radius: None,
            fingerprint: format!("plane {id}"),
        }
    }

    #[test]
    fn part_name_is_the_file_stem() {
        assert_eq!(part_name_for("bracket.step"), "bracket");
        assert_eq!(part_name_for("My Part.v2.stp"), "My Part.v2");
        assert_eq!(part_name_for(".step"), ".step");
    }

    #[test]
    fn the_first_import_into_a_new_document_sets_the_part_on_the_study() {
        let mut doc = Document::new();
        let studies_before = doc.project().studies.len();
        let part = add_part(
            &mut doc,
            "bracket.step",
            b"x".to_vec(),
            vec![face(1), face(2)],
        )
        .unwrap();
        let project = doc.project();
        assert_eq!(project.studies.len(), studies_before);
        assert_eq!(project.parts.len(), 1);
        assert_eq!(project.parts[0].id, part);
        assert_eq!(project.parts[0].name, "bracket");
        assert_eq!(project.parts[0].faces.len(), 2);
        assert_eq!(project.parts[0].step.file_name, "bracket.step");
        assert_eq!(doc.active_study().unwrap().part, Some(part));
    }

    #[test]
    fn a_new_study_is_made_only_when_the_project_has_none() {
        let path = std::env::temp_dir().join(format!(
            "simplesim-import-{}-no-study.ssim",
            std::process::id()
        ));
        file::save(&Project::new("Empty"), &path).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(doc.project().studies.is_empty());

        let part = add_part(&mut doc, "plate.iges", b"y".to_vec(), vec![face(7)]).unwrap();
        let project = doc.project();
        assert_eq!(project.studies.len(), 1);
        let study = &project.studies[0];
        assert_eq!(study.name, "Study 1");
        assert_eq!(study.part, Some(part));
        assert_eq!(study.dimension, Dimension::Solid3d);
        assert_eq!(doc.active_study().unwrap().id, study.id);
    }

    #[test]
    fn importing_again_points_the_study_at_the_new_part() {
        let mut doc = Document::new();
        let first = add_part(&mut doc, "a.step", b"a".to_vec(), vec![face(1)]).unwrap();
        let second = add_part(&mut doc, "b.step", b"b".to_vec(), vec![face(1)]).unwrap();
        assert_ne!(first, second);
        assert_eq!(doc.project().studies.len(), 1);
        assert_eq!(doc.active_study().unwrap().part, Some(second));
        assert_eq!(doc.project().parts.len(), 2);
    }

    #[test]
    fn an_import_is_one_undo_step_that_restores_the_project() {
        let mut doc = Document::new();
        let before = doc.project().clone();
        add_part(&mut doc, "a.step", b"a".to_vec(), vec![face(1)]).unwrap();
        assert_eq!(doc.undo_description(), Some("Import part 'a'"));
        // AddPart and SetStudyPart are one step: a single undo restores everything.
        assert!(doc.undo().is_some());
        assert_eq!(doc.project(), &before);
        assert!(!doc.can_undo());
        assert!(doc.redo().is_some());
        assert_eq!(doc.project().parts.len(), 1);
    }

    #[test]
    fn a_failed_import_changes_nothing() {
        let mut doc = Document::new();
        let before = doc.project().clone();
        // An id that does not exist: the study is gone, so the second command fails.
        let result = doc.apply_group("Import part 'x'", |g| {
            g.apply(Command::AddPart {
                name: "x".into(),
                step: StepFile::new("x.step", b"x".to_vec()),
                faces: vec![],
                edges: Vec::new(),
            })?;
            g.apply(Command::SetStudyPart {
                study: StudyId(999_999),
                part: None,
            })?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(doc.project(), &before);
        assert!(!doc.can_undo());
    }

    #[test]
    fn import_errors_are_plain_english() {
        let message = import_message(
            "bad.step",
            &MeshError::Input("The file holds more than one solid.".into()),
        );
        assert_eq!(
            message,
            "Could not import 'bad.step'. The file holds more than one solid."
        );
    }

    #[test]
    fn a_missing_file_is_a_plain_message() {
        let path = std::env::temp_dir().join("simplesim-import-no-such-file.step");
        let err = ImportJob::start(&path).err().unwrap();
        assert!(err.starts_with("Could not read 'simplesim-import-no-such-file.step'."));
    }
}
