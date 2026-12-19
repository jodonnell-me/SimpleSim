//! The Start page: what it knows (the examples list, the pictures, what the user asked
//! for) and what its buttons do. The drawing is in [`crate::layout::start_page`].
//!
//! The page shows every time SimpleSim starts without a file (owner decision 2026-12-19)
//! and has no switch to turn it off. The Home button opens it again. The page itself
//! replaces nothing: only an action on it can, and that one asks "Save changes?" first
//! when the project has unsaved changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use simplesim_core::examples::{Example, examples_dir, load_manifest};

use crate::app::{Discard, SimpleSimApp};
use crate::document::Document;

/// What was found in the examples folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExamplesList {
    /// The folder and the examples its list names, in order.
    Ready {
        /// The examples folder.
        dir: PathBuf,
        /// The examples to show.
        list: Vec<Example>,
    },
    /// There is no examples folder (they come with the download).
    NotFound,
    /// The folder is there but its list cannot be used; the plain-English reason.
    Broken(String),
}

/// Reads the examples folder `dir` (`None` when there is none).
pub fn load_examples(dir: Option<&Path>) -> ExamplesList {
    let Some(dir) = dir else {
        return ExamplesList::NotFound;
    };
    match load_manifest(dir) {
        Ok(list) => ExamplesList::Ready {
            dir: dir.to_path_buf(),
            list,
        },
        Err(message) => ExamplesList::Broken(message),
    }
}

/// What a button on the Start page asks for, kept while "Save changes?" is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartAction {
    /// Open a project from the recent list.
    OpenRecent(String),
    /// Open the example with this id as a new unsaved copy.
    OpenExample(String),
    /// A new project, then the CAD file dialog (Import part).
    NewFromStep,
}

/// The Start page's state.
pub struct StartState {
    /// True while the page is shown in place of the 3D view.
    pub open: bool,
    /// Where the examples folder is (none when SimpleSim cannot find it).
    pub examples_dir: Option<PathBuf>,
    /// The examples, read the first time the page is drawn.
    pub examples: Option<ExamplesList>,
    /// The action waiting for the "Save changes?" answer.
    pub pending: Option<StartAction>,
    /// The card pictures, by example id (`None`: no usable picture, draw a plain card).
    pub pictures: HashMap<String, Option<egui::TextureHandle>>,
}

impl StartState {
    /// A page that is open, looking for the examples next to the program.
    pub fn new() -> Self {
        Self {
            open: true,
            examples_dir: examples_dir(),
            examples: None,
            pending: None,
            pictures: HashMap::new(),
        }
    }

    /// The examples, read now if that has not happened yet.
    pub fn examples(&mut self) -> &ExamplesList {
        let dir = self.examples_dir.clone();
        self.examples
            .get_or_insert_with(|| load_examples(dir.as_deref()))
    }
}

impl Default for StartState {
    fn default() -> Self {
        Self::new()
    }
}

impl SimpleSimApp {
    /// The Home button: opens the Start page, or closes it again.
    pub fn toggle_start_page(&mut self) {
        self.start.open = !self.start.open;
    }

    /// Does `action` now, or asks "Save changes?" first if it would throw away changes.
    pub fn request_start_action(&mut self, action: StartAction) {
        self.start.pending = Some(action);
        self.request_discard(Discard::Start);
    }

    /// Carries out the action that waited for the answer.
    pub(crate) fn run_pending_start_action(&mut self) {
        match self.start.pending.take() {
            Some(StartAction::OpenRecent(path)) => self.open_recent(&path),
            Some(StartAction::OpenExample(id)) => self.open_example(&id),
            Some(StartAction::NewFromStep) => {
                self.new_project();
                self.pending_action = Some(crate::actions::Action::ImportPart);
            }
            None => {}
        }
    }

    /// Opens a project from the recent list, or says plainly that the file is gone.
    pub fn open_recent(&mut self, path: &str) {
        if Path::new(path).is_file() {
            self.open_path(Path::new(path));
        } else {
            self.error = Some(format!(
                "File not found: '{path}'. It was moved or deleted. You can remove it from the list."
            ));
        }
    }

    /// Opens the example `id` as a new unsaved copy ("Bracket (example)"): the shipped file
    /// is only read, never written, and Save asks for a place. Then its tour starts.
    pub fn open_example(&mut self, id: &str) {
        let found = match self.start.examples() {
            ExamplesList::Ready { dir, list } => list
                .iter()
                .find(|e| e.id == id)
                .map(|e| (e.file_path(dir), e.title.clone())),
            _ => None,
        };
        let Some((file, title)) = found else {
            self.error =
                Some("That example was not found. The examples come with the download.".into());
            return;
        };
        match simplesim_core::file::open(&file) {
            Ok(project) => {
                self.install_document(Document::from_example(project, &title));
                self.agent_new_project("an example was opened");
                self.status_note =
                    format!("Opened the example \"{title}\". Save it to keep your changes");
                self.start_tour_for_example(id);
            }
            Err(e) => self.error = Some(format!("Could not open the example \"{title}\". {e}")),
        }
    }

    /// Starts the guided tour of the example `id`. Does nothing until the tours arrive.
    pub fn start_tour_for_example(&mut self, _id: &str) {}

    /// Makes `doc` the open project, clears everything that belonged to the old one and
    /// closes the Start page.
    pub(crate) fn install_document(&mut self, doc: Document) {
        self.doc = doc;
        self.start.open = false;
        self.view.reset();
        self.forget_run();
        self.compare.leave();
        self.setup.reset();
        self.measure.reset();
        self.diagram.reset();
        self.section.reset();
    }

    /// Esc closes the Start page.
    pub(crate) fn start_page_keys(&mut self, ctx: &egui::Context) {
        if self.start.open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.start.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::settings::UiSettings;
    use simplesim_core::Command;

    fn repo_examples() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
    }

    fn app() -> SimpleSimApp {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.start.examples_dir = Some(repo_examples());
        app
    }

    fn modify(app: &mut SimpleSimApp) {
        app.doc
            .apply(Command::SetProjectName {
                name: "Changed".into(),
            })
            .unwrap();
    }

    fn frame(ctx: &egui::Context, app: &mut SimpleSimApp) {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::layout::square_corners(ui.ctx());
            egui::CentralPanel::no_frame().show(ui, |ui| crate::layout::start_page::show(app, ui));
        });
        output.textures_delta.clear();
    }

    #[test]
    fn a_new_app_without_a_file_shows_the_start_page() {
        let app = SimpleSimApp::with_settings(UiSettings::default());
        assert!(app.start.open);
    }

    #[test]
    fn opening_a_file_closes_the_start_page() {
        let mut app = app();
        let path =
            std::env::temp_dir().join(format!("simplesim-start-{}.ssim", std::process::id()));
        assert!(app.save_to(&path));
        let mut other = SimpleSimApp::with_settings(UiSettings::default());
        assert!(other.start.open);
        other.open_path(&path);
        assert!(
            !other.start.open,
            "a project on the command line has no Start page"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn home_toggles_the_page_and_escape_closes_it() {
        let mut app = app();
        app.start.open = false;
        app.toggle_start_page();
        assert!(app.start.open);
        app.toggle_start_page();
        assert!(!app.start.open);
        app.toggle_start_page();
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut output = ctx.run_ui(input, |ui| app.start_page_keys(ui.ctx()));
        output.textures_delta.clear();
        assert!(!app.start.open);
    }

    #[test]
    fn an_example_opens_as_an_unsaved_copy_and_the_shipped_file_is_untouched() {
        let mut app = app();
        let ExamplesList::Ready { dir, list } = app.start.examples().clone() else {
            panic!("the repository's examples folder should load");
        };
        assert!(list.len() >= 7);
        for example in &list {
            let file = example.file_path(&dir);
            let before = std::fs::read(&file).unwrap();
            let shipped = simplesim_core::file::open(&file).unwrap();
            app.open_example(&example.id);
            assert!(app.error.is_none(), "{:?}", app.error);
            assert_eq!(app.doc.project(), &shipped, "{}", example.id);
            assert!(app.doc.path().is_none(), "{}", example.id);
            assert!(app.doc.is_modified(), "Save must ask for a place");
            assert_eq!(
                app.doc.display_name(),
                format!("{} (example)", example.title)
            );
            assert!(!app.start.open);
            // Saving writes elsewhere and leaves the shipped bytes alone.
            let copy = std::env::temp_dir().join(format!(
                "simplesim-start-copy-{}-{}.ssim",
                std::process::id(),
                example.id
            ));
            assert!(app.save_to(&copy));
            assert_eq!(std::fs::read(&file).unwrap(), before, "{}", example.id);
            let _ = std::fs::remove_file(&copy);
            app.start.open = true;
        }
    }

    #[test]
    fn an_unknown_example_gives_a_message() {
        let mut app = app();
        app.open_example("no-such-example");
        assert!(app.error.unwrap().contains("not found"));
    }

    #[test]
    fn opening_and_saving_fill_the_recent_list() {
        let dir = std::env::temp_dir();
        let a = dir.join(format!("simplesim-recent-a-{}.ssim", std::process::id()));
        let b = dir.join(format!("simplesim-recent-b-{}.ssim", std::process::id()));
        let mut app = app();
        assert!(app.save_to(&a));
        assert!(app.save_to(&b));
        app.open_path(&a);
        let paths: Vec<&str> = app
            .settings
            .recent_projects
            .iter()
            .map(|r| r.path.as_str())
            .collect();
        assert_eq!(paths, [a.to_str().unwrap(), b.to_str().unwrap()]);
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn a_project_that_failed_to_open_is_not_listed() {
        let mut app = app();
        app.open_path(Path::new("/no/such/project.ssim"));
        assert!(app.settings.recent_projects.is_empty());
    }

    #[test]
    fn a_missing_recent_file_says_file_not_found() {
        let mut app = app();
        app.open_recent("/no/such/project.ssim");
        assert!(app.error.unwrap().starts_with("File not found"));
    }

    #[test]
    fn an_action_that_would_replace_changes_asks_first() {
        let mut app = app();
        // Nothing to lose: it just happens.
        app.request_start_action(StartAction::OpenExample("bracket".into()));
        assert!(app.confirm.is_none());
        assert!(app.doc.path().is_none() && app.doc.is_modified());
        // An example copy counts as changed, so the next action asks.
        app.start.open = true;
        app.request_start_action(StartAction::OpenExample("plate-with-hole".into()));
        assert_eq!(app.confirm, Some(Discard::Start));
        assert_eq!(
            app.start.pending,
            Some(StartAction::OpenExample("plate-with-hole".into()))
        );
        assert!(app.start.open, "nothing was replaced yet");
        modify(&mut app);
        assert!(app.doc.project().name == "Changed");
    }

    #[test]
    fn new_from_step_starts_a_new_project_and_the_import() {
        let mut app = app();
        app.request_start_action(StartAction::NewFromStep);
        assert_eq!(app.pending_action, Some(crate::actions::Action::ImportPart));
        assert!(!app.start.open);
    }

    #[test]
    fn a_missing_examples_folder_gives_a_message_and_no_panic() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.start.examples_dir = None;
        assert_eq!(*app.start.examples(), ExamplesList::NotFound);
        let ctx = egui::Context::default();
        frame(&ctx, &mut app);
        app.open_example("bracket");
        assert!(app.error.is_some());
    }

    #[test]
    fn a_broken_examples_list_is_explained() {
        let dir =
            std::env::temp_dir().join(format!("simplesim-start-broken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("examples.json"), "[ not json").unwrap();
        let loaded = load_examples(Some(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        let ExamplesList::Broken(message) = loaded else {
            panic!("a broken list should say so");
        };
        assert!(message.contains("not valid"));
    }

    #[test]
    fn the_page_draws_with_examples_recent_files_and_missing_files() {
        let mut app = app();
        app.settings
            .note_recent(Path::new("/no/such/old.ssim"), std::time::SystemTime::now());
        let ctx = egui::Context::default();
        for dark in [false, true] {
            app.settings.dark = dark;
            frame(&ctx, &mut app);
        }
        frame(&ctx, &mut app);
        // The pictures are read once, and the list holds one entry per example.
        let ExamplesList::Ready { list, .. } = app.start.examples().clone() else {
            panic!("examples should load");
        };
        assert_eq!(app.start.pictures.len(), list.len());
    }
}
