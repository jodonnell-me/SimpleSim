//! The open project: a [`Session`] (project plus undo history), the file it lives in and
//! the active study. Everything here goes through `simplesim-core`.

use std::path::{Path, PathBuf};

use simplesim_core::file::{self, FileError};
use simplesim_core::{Command, CommandError, Dimension, Outcome, Project, Session, Study, StudyId};

/// The window title: "SimpleSim 0.9.0 – Bracket.ssim", with "Untitled" for a new project and
/// `*` when modified. The version is the one of the package.
pub fn window_title(file_name: Option<&str>, modified: bool) -> String {
    title_with_version(crate::about::VERSION, file_name, modified)
}

/// [`window_title`] for a given version text.
pub fn title_with_version(version: &str, file_name: Option<&str>, modified: bool) -> String {
    let name = file_name.unwrap_or("Untitled");
    let star = if modified { "*" } else { "" };
    format!("SimpleSim {version} – {name}{star}")
}

/// An open project and where it is saved.
pub struct Document {
    session: Session,
    path: Option<PathBuf>,
    active_study: Option<StudyId>,
    /// True for a project restored from a recovery copy: it counts as changed until it is
    /// saved, although its undo history is empty.
    recovered: bool,
    /// The name shown for a project that has no file yet but came from somewhere, such
    /// as an example ("Bracket (example)"). Cleared when it is saved.
    unsaved_name: Option<String>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// A new, empty project with one study, not yet saved anywhere.
    pub fn new() -> Self {
        let mut session = Session::new(Project::new("Untitled"));
        // The first study of an empty project always succeeds.
        let _ = session.apply(Command::NewStudy {
            name: "Study 1".into(),
            dimension: Dimension::Solid3d,
            part: None,
            section: None,
        });
        // Start clean: creating the first study is not an undoable change.
        Self {
            session: Session::new(session.project().clone()),
            path: None,
            active_study: None,
            recovered: false,
            unsaved_name: None,
        }
    }

    /// A project restored from a recovery copy. It has no file yet and counts as changed,
    /// so closing asks first and saving asks for a name. The original file is not touched.
    pub fn from_recovered(project: Project) -> Self {
        Self {
            session: Session::new(project),
            path: None,
            active_study: None,
            recovered: true,
            unsaved_name: None,
        }
    }

    /// A copy of an example project. It has no file, counts as changed (so Save asks for a
    /// place, and the shipped file is never written) and shows as "`title` (example)".
    pub fn from_example(project: Project, title: &str) -> Self {
        Self {
            session: Session::new(project),
            path: None,
            active_study: None,
            recovered: true,
            unsaved_name: Some(format!("{title} (example)")),
        }
    }

    /// Opens a `.ssim` file. Errors are plain English.
    pub fn open(path: &Path) -> Result<Self, FileError> {
        let project = file::open(path)?;
        Ok(Self {
            session: Session::new(project),
            path: Some(path.to_path_buf()),
            active_study: None,
            recovered: false,
            unsaved_name: None,
        })
    }

    /// Saves to `path` and makes it the file of this project.
    pub fn save_to(&mut self, path: &Path) -> Result<(), FileError> {
        file::save(self.session.project(), path)?;
        self.path = Some(path.to_path_buf());
        self.session.mark_saved();
        self.recovered = false;
        self.unsaved_name = None;
        Ok(())
    }

    /// Saves to the current file. Returns `Ok(false)` if the project has no file yet.
    pub fn save(&mut self) -> Result<bool, FileError> {
        match self.path.clone() {
            Some(path) => self.save_to(&path).map(|()| true),
            None => Ok(false),
        }
    }

    /// The file this project lives in, if it has been saved or opened.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The file name only (for titles and messages).
    pub fn file_name(&self) -> Option<String> {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
    }

    /// Name shown in messages: the file name, or "Untitled".
    pub fn display_name(&self) -> String {
        self.file_name()
            .or_else(|| self.unsaved_name.clone())
            .unwrap_or_else(|| "Untitled".into())
    }

    /// The window title for the current state.
    pub fn title(&self) -> String {
        let name = self.file_name().or_else(|| self.unsaved_name.clone());
        window_title(name.as_deref(), self.is_modified())
    }

    /// True if there are changes since the last save or open.
    pub fn is_modified(&self) -> bool {
        self.recovered || self.session.is_modified()
    }

    /// The current project.
    pub fn project(&self) -> &Project {
        self.session.project()
    }

    /// The project and its undo history.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The project and its undo history, for code that applies or undoes whole steps
    /// itself (the AI assistant's Apply and log Undo). Changes still go through commands.
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// Applies a command (undoable).
    pub fn apply(&mut self, cmd: Command) -> Result<Outcome, CommandError> {
        self.session.apply(cmd)
    }

    /// Applies several commands as one undoable step, labelled `description`. If any of
    /// them fails, nothing is kept (see [`simplesim_core::Session::apply_group`]).
    pub fn apply_group<T>(
        &mut self,
        description: impl Into<String>,
        f: impl FnOnce(&mut simplesim_core::session::Group) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        self.session.apply_group(description, f)
    }

    /// Undoes the last command; returns its description.
    pub fn undo(&mut self) -> Option<String> {
        self.session.undo()
    }

    /// Redoes the last undone command; returns its description.
    pub fn redo(&mut self) -> Option<String> {
        self.session.redo()
    }

    /// Description of what undo would reverse.
    pub fn undo_description(&self) -> Option<&str> {
        self.session.undo_description()
    }

    /// Description of what redo would re-apply.
    pub fn redo_description(&self) -> Option<&str> {
        self.session.redo_description()
    }

    /// True if undo has something to reverse.
    pub fn can_undo(&self) -> bool {
        self.session.can_undo()
    }

    /// True if redo has something to re-apply.
    pub fn can_redo(&self) -> bool {
        self.session.can_redo()
    }

    /// The study shown in the study manager and work tree: the chosen one if it still
    /// exists, otherwise the first study.
    pub fn active_study(&self) -> Option<&Study> {
        let project = self.session.project();
        self.active_study
            .and_then(|id| project.study(id))
            .or_else(|| project.studies.first())
    }

    /// Makes `id` the active study (ignored if there is no such study).
    pub fn set_active_study(&mut self, id: StudyId) {
        if self.session.project().study(id).is_some() {
            self.active_study = Some(id);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::{Face, FaceId, FaceKind, FixtureKind, PartId, StepFile, Target, Vec3};

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("simplesim-app-{}-{name}.ssim", std::process::id()))
    }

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

    /// A document with one part, two faces and a fixed support on face 1.
    fn sample() -> Document {
        let mut doc = Document::new();
        let created = doc
            .apply(Command::AddPart {
                name: "Bracket".into(),
                step: StepFile::new("bracket.step", b"ISO-10303-21;".to_vec()),
                faces: vec![face(1), face(2)],
                edges: Vec::new(),
            })
            .unwrap();
        let part = PartId(created.created[0]);
        let study = doc.active_study().unwrap().id;
        doc.apply(Command::SetStudyPart {
            study,
            part: Some(part),
        })
        .unwrap();
        doc.apply(Command::AddFixture {
            study,
            name: "Fixed".into(),
            target: Target::Faces {
                part,
                faces: vec![FaceId(1)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
        doc
    }

    #[test]
    fn new_document_has_one_study_and_no_changes() {
        let doc = Document::new();
        assert_eq!(doc.project().studies.len(), 1);
        assert!(!doc.is_modified());
        assert!(!doc.can_undo());
        assert_eq!(doc.display_name(), "Untitled");
    }

    #[test]
    fn title_shows_untitled_file_name_and_star() {
        let v = "0.9.0";
        assert_eq!(
            title_with_version(v, None, false),
            "SimpleSim 0.9.0 – Untitled"
        );
        assert_eq!(
            title_with_version(v, Some("Bracket.ssim"), false),
            "SimpleSim 0.9.0 – Bracket.ssim"
        );
        assert_eq!(
            title_with_version(v, Some("Bracket.ssim"), true),
            "SimpleSim 0.9.0 – Bracket.ssim*"
        );
        assert_eq!(
            title_with_version(v, None, true),
            "SimpleSim 0.9.0 – Untitled*"
        );
    }

    #[test]
    fn the_title_uses_the_package_version() {
        let title = window_title(Some("A.ssim"), false);
        assert_eq!(
            title,
            format!("SimpleSim {} – A.ssim", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn document_title_follows_changes() {
        let mut doc = Document::new();
        assert_eq!(doc.title(), window_title(None, false));
        doc.apply(Command::SetProjectName {
            name: "Changed".into(),
        })
        .unwrap();
        assert_eq!(doc.title(), window_title(None, true));
    }

    #[test]
    fn save_and_open_round_trip() {
        let mut doc = sample();
        let path = temp_file("round-trip");
        doc.save_to(&path).unwrap();
        assert!(!doc.is_modified());
        assert_eq!(
            doc.file_name().as_deref(),
            path.file_name().and_then(|n| n.to_str())
        );

        let reopened = Document::open(&path).unwrap();
        assert_eq!(reopened.project(), doc.project());
        assert!(!reopened.is_modified());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_recovered_project_counts_as_changed_until_saved() {
        let source = sample();
        let mut doc = Document::from_recovered(source.project().clone());
        assert!(doc.is_modified());
        assert_eq!(doc.title(), window_title(None, true));
        assert_eq!(doc.project(), source.project());
        let path = temp_file("recovered");
        doc.save_to(&path).unwrap();
        assert!(!doc.is_modified());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_example_copy_has_no_file_and_asks_where_to_save() {
        let source = sample();
        let mut doc = Document::from_example(source.project().clone(), "Bracket");
        assert_eq!(doc.project(), source.project());
        assert!(doc.path().is_none());
        assert!(doc.is_modified());
        assert_eq!(doc.display_name(), "Bracket (example)");
        assert_eq!(doc.title(), window_title(Some("Bracket (example)"), true));
        assert!(!doc.save().unwrap(), "no file to save to yet");
        let path = temp_file("example-copy");
        doc.save_to(&path).unwrap();
        assert!(!doc.is_modified());
        assert_eq!(doc.display_name(), doc.file_name().unwrap());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn save_without_a_file_does_nothing() {
        let mut doc = sample();
        assert!(!doc.save().unwrap());
        assert!(doc.is_modified());
    }

    #[test]
    fn opening_a_missing_file_is_a_plain_error() {
        let path = temp_file("missing");
        let err = Document::open(&path).err().unwrap();
        assert!(err.to_string().contains("Could not access the file"));
    }

    #[test]
    fn undo_and_redo_go_through_the_session() {
        let mut doc = sample();
        assert!(doc.is_modified());
        let before = doc.project().clone();
        let study = doc.active_study().unwrap().id;
        doc.apply(Command::SetStudyPart { study, part: None })
            .unwrap();
        assert!(doc.undo_description().is_some());
        assert!(doc.undo().is_some());
        assert_eq!(doc.project(), &before);
        assert!(doc.redo().is_some());
        assert!(doc.can_undo());
    }
}
