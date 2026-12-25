//! The application: window state, the commands behind the buttons, the "Save changes?"
//! and error dialogs, and the top-level layout.
//!
//! Every change to the project goes through [`Document::apply`] (simplesim-core
//! commands). Toolbar buttons that are not connected yet set [`SimpleSimApp::pending_action`];
//! [`SimpleSimApp::handle_pending_action`] is where later issues handle them.

use std::path::{Path, PathBuf};

use egui::{Id, Modal, RichText, Theme, ViewportCommand};

use crate::actions::Action;
use crate::document::Document;
use crate::editors;
use crate::layout;
use crate::results::{ResultsPanel, ResultsStore};
use crate::run::RunWorker;
use crate::settings::{STORAGE_KEY, UiSettings};
use crate::view3d::{PartDisplays, ViewState};

/// Name of the file-type filter in the open and save dialogs.
const FILTER_NAME: &str = "SimpleSim project (*.ssim)";

/// The right panel's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightTab {
    /// Results and plots.
    #[default]
    Results,
    /// The AI assistant.
    Agent,
    /// Details of the selected item.
    Properties,
    /// The material library.
    Materials,
}

impl RightTab {
    /// All tabs, in display order.
    pub const ALL: [RightTab; 4] = [
        Self::Results,
        Self::Agent,
        Self::Properties,
        Self::Materials,
    ];

    /// Tab title.
    pub fn label(self) -> &'static str {
        match self {
            Self::Results => "Results",
            Self::Agent => "Agent",
            Self::Properties => "Properties",
            Self::Materials => "Materials",
        }
    }
}

/// Something that would throw away unsaved changes. It waits for the "Save changes?"
/// answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discard {
    /// Start a new project.
    New,
    /// Open another project.
    Open,
    /// Close the window.
    Close,
    /// An action on the Start page (see [`crate::start::StartAction`]).
    Start,
}

/// The whole application state.
pub struct SimpleSimApp {
    /// The open project and its undo history.
    pub doc: Document,
    /// Remembered window settings.
    pub settings: UiSettings,
    /// The toolbar action clicked this frame, waiting to be handled.
    pub pending_action: Option<Action>,
    /// The one-line note in the progress strip.
    pub status_note: String,
    /// The mode of the previous frame (to notice a switch to Simple mode).
    pub last_mode: crate::settings::UiMode,
    /// The tab chosen in the right panel.
    pub right_tab: RightTab,
    /// A change that waits for the "Save changes?" answer.
    pub confirm: Option<Discard>,
    /// A message waiting for the user to acknowledge it.
    pub error: Option<String>,
    /// The 3D view: camera, selection, symbols and results drawing.
    pub view: ViewState,
    /// The background run and its progress.
    pub run: RunWorker,
    /// The latest results: plots, probe and whether they are out of date.
    pub results: ResultsPanel,
    /// The latest results of every study (the panel shows the active study's).
    pub store: ResultsStore,
    /// The results of fine models and which of them is on screen (not saved).
    pub fine: crate::fine::FineState,
    /// Compare: studies side by side (a view mode, not saved).
    pub compare: crate::compare::CompareState,
    /// The Design study window, its runs and their in-memory results.
    pub design: crate::design::DesignState,
    /// The convergence graph of adaptive meshing.
    pub convergence: crate::convergence::State,
    /// Automatic re-run and the queue of "Run all studies that need a re-run".
    pub auto: crate::auto_rerun::AutoState,
    /// The drawing of each part, read from its CAD file in the background.
    pub parts: PartDisplays,
    /// The drawings of sheets and beams.
    pub thin: crate::thin_scene::ThinCache,
    /// Shells whose thickness is measured again.
    pub shells: crate::shell_measure::ShellMeasurer,
    /// The set-up editors (Fixed, Force, Pressure, Mesh), the CAD import in progress and
    /// the Materials tab's search.
    pub setup: editors::Setup,
    /// The Measure tool: what is picked and the numbers read off the part.
    pub measure: crate::measure::MeasureState,
    /// The Diagram window.
    pub diagram: crate::diagram::DiagramState,
    /// The graphs along beams (0.9.6).
    pub beam_graphs: crate::beam_graphs::BeamGraphs,
    /// The 2D shape panel, and the 2D shape drawn for the active 2D study.
    pub section: editors::section::SectionState,
    /// The graphics device the 3D view draws with (none in tests).
    pub render_state: Option<egui_wgpu::RenderState>,
    /// The view cube popup (Space, or the heads-up "View cube" button).
    pub view_cube: crate::view_cube::ViewCubePopup,
    /// The search for joints running in the background.
    pub joints: crate::joint_search::JointSearcher,
    /// The shortcut box (S): command search and pinned tools.
    pub shortcut_box: crate::shortcut_box::ShortcutBox,
    /// Export of results: where the 3D view is, and a picture on its way.
    pub export: crate::export::ExportState,
    /// The study manager: rename box, delete question and zoom messages.
    pub studies: layout::study_drag::ManagerState,
    /// Writes recovery copies while the project has unsaved changes.
    pub recovery: crate::recovery::Recovery,
    /// Recovery copies from an earlier crash that the user has not answered yet.
    pub recovered: Vec<crate::recovery::Found>,
    /// The AI assistant: suggestions, their log, questions and connected programs (not
    /// saved in the project).
    pub agent: crate::agent::AgentState,
    /// The Start page: shown at start without a file, and by the Home button.
    pub start: crate::start::StartState,
    /// The help window and the page it shows.
    pub help: crate::help::HelpState,
    /// The guided tour that runs now (not saved).
    pub tour: crate::tour::TourState,
    /// True while the Settings window is open.
    pub settings_open: bool,
    /// The Report window (title page texts, plots, logo, Save as PDF).
    pub report: layout::report_window::ReportWindow,
    /// The work tree is folded to a strip at the left edge (T; not saved).
    pub work_tree_folded: bool,
    /// The study manager is folded (M; not saved).
    pub study_manager_folded: bool,
    /// The first-start question "Which program are you used to?" is open (not saved).
    /// Only the real start sets it, never `with_settings`, so tests and screenshots are
    /// not asked.
    pub ask_profile: bool,
    /// Set once the user has chosen to close without saving.
    /// The frame in which the window was asked to close: the request that follows it goes
    /// through, and only that one, so that a window that stays open asks again.
    allow_close: Option<u64>,
    /// The window title last sent to the window.
    last_title: String,
    /// In tests: waits for the background threads when the app is dropped, so that no test
    /// program ends while one of them is on its way into Gmsh.
    #[cfg(test)]
    _idle: crate::testing::WaitForGmsh,
}

impl SimpleSimApp {
    /// The kind of study the plot menus fit: the kind of the latest results while there
    /// are any, else the kind of the active study (3D when there is none).
    pub fn plot_dimension(&self) -> simplesim_core::Dimension {
        self.results
            .dimension()
            .or_else(|| self.doc.active_study().map(|s| s.dimension))
            .unwrap_or(simplesim_core::Dimension::Solid3d)
    }

    /// Builds the app, applies the font set-up and the saved settings, and opens
    /// `startup` if one was given on the command line.
    pub fn new(cc: &eframe::CreationContext<'_>, startup: Option<PathBuf>) -> Self {
        cc.egui_ctx.set_fonts(crate::fonts::definitions());

        let settings = cc
            .storage
            .and_then(|s| eframe::get_value::<UiSettings>(s, STORAGE_KEY))
            .unwrap_or_default();
        let mut app = Self::with_settings(settings);
        app.setup.user_library = crate::user_materials::UserLibrary::load_default();
        app.render_state = cc.wgpu_render_state.clone();
        app.start_recovery();
        if let Some(path) = startup {
            app.open_path(&path);
        }
        crate::tour::start_from_env(&mut app);
        // Ask once which program the user is used to (not when a tour starts by itself).
        app.ask_profile = !app.settings.profiles.asked && !app.tour.is_running();
        app.start_agent_server(Some(cc.egui_ctx.clone()));
        app
    }

    /// Turns autosave on in the settings folder and looks for copies a crash left behind
    /// (they are offered for restoring). Called once at start.
    pub fn start_recovery(&mut self) {
        self.recovery = crate::recovery::Recovery::at_default_location();
        self.recovered = crate::recovery::find_default();
    }

    /// An app with a new, empty project and the given settings (no window needed).
    pub fn with_settings(settings: UiSettings) -> Self {
        let mode = settings.mode;
        Self {
            doc: Document::new(),
            settings: settings.clamped(),
            pending_action: None,
            status_note: "Ready".into(),
            last_mode: mode,
            right_tab: RightTab::default(),
            confirm: None,
            error: None,
            view: ViewState::new(),
            run: RunWorker::new(),
            results: ResultsPanel::new(),
            store: ResultsStore::new(),
            fine: Default::default(),
            compare: Default::default(),
            design: Default::default(),
            convergence: Default::default(),
            auto: Default::default(),
            parts: PartDisplays::new(),
            thin: Default::default(),
            shells: Default::default(),
            setup: editors::Setup::default(),
            measure: crate::measure::MeasureState::new(),
            diagram: crate::diagram::DiagramState::default(),
            beam_graphs: Default::default(),
            section: Default::default(),
            render_state: None,
            view_cube: Default::default(),
            joints: Default::default(),
            shortcut_box: Default::default(),
            export: Default::default(),
            studies: Default::default(),
            recovery: crate::recovery::Recovery::disabled(),
            recovered: Vec::new(),
            agent: crate::agent::AgentState::new(),
            start: crate::start::StartState::new(),
            help: Default::default(),
            tour: Default::default(),
            settings_open: false,
            report: Default::default(),
            work_tree_folded: false,
            study_manager_folded: false,
            ask_profile: false,
            allow_close: None,
            last_title: String::new(),
            #[cfg(test)]
            _idle: crate::testing::WaitForGmsh,
        }
    }

    /// Opens a project file, or shows a plain-English error. Callers check for unsaved
    /// changes first.
    pub fn open_path(&mut self, path: &Path) {
        match Document::open(path) {
            Ok(doc) => {
                self.install_document(doc);
                self.settings
                    .note_recent(path, std::time::SystemTime::now());
                self.agent_new_project("another project was opened");
                self.status_note = format!("Opened {}", self.doc.display_name());
            }
            Err(e) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                self.error = Some(format!("Could not open '{name}'. {e}"));
            }
        }
    }

    /// Runs the toolbar action that was clicked this frame. Run, Stop and the plot
    /// actions are handled in [`crate::run`], set-up actions by the editors; anything else
    /// says it is not connected yet.
    pub fn handle_pending_action(&mut self) {
        if let Some(action) = self.pending_action.take() {
            // Every route (toolbar, key, S box) ends here, so this is where "used" counts.
            self.shortcut_box.recent.record(action);
            match action {
                Action::Run
                | Action::Stop
                | Action::RunAllStale
                | Action::PlotVonMises
                | Action::PlotDisplacement
                | Action::PlotFactorOfSafety
                | Action::PlotPrincipalP1
                | Action::PlotPrincipalP2
                | Action::PlotPrincipalP3
                | Action::PlotTresca
                | Action::Plot2d(_)
                | Action::PlotMeshQuality => self.run_action(action),
                Action::ToggleSection => {
                    let on = !self.view.section_on;
                    self.view.set_section_on(on);
                }
                Action::Compare => crate::compare::view::toggle(self),
                Action::DesignStudy => self.toggle_design_window(),
                _ => {
                    if !crate::measure::handle_action(self, action)
                        && !crate::diagram::handle_action(self, action)
                        && !editors::handle_action(self, action)
                        && !editors::section::handle_action(self, action)
                    {
                        self.status_note = action.not_connected_note();
                    }
                }
            }
        }
    }

    /// New project (Ctrl+N), after the "Save changes?" question if needed.
    pub fn request_new(&mut self) {
        self.request_discard(Discard::New);
    }

    /// Open project (Ctrl+O), after the "Save changes?" question if needed.
    pub fn request_open(&mut self) {
        self.request_discard(Discard::Open);
    }

    /// Does `what` now if there are no unsaved changes, otherwise asks first.
    pub(crate) fn request_discard(&mut self, what: Discard) {
        self.request_discard_in(what, None);
    }

    /// [`Self::request_discard`] from a place that can close the window.
    pub(crate) fn request_discard_in(&mut self, what: Discard, ctx: Option<&egui::Context>) {
        // A drawing of beams that is not finished is asked about first.
        if crate::editors::unfinished::hold(self, what) {
            return;
        }
        if self.doc.is_modified() {
            self.confirm = Some(what);
        } else {
            self.perform(what, ctx);
        }
    }

    /// Carries out a discard. `ctx` is needed only to close the window.
    pub(crate) fn perform(&mut self, what: Discard, ctx: Option<&egui::Context>) {
        match what {
            Discard::New => self.new_project(),
            Discard::Start => self.run_pending_start_action(),
            Discard::Open => {
                if let Some(path) = pick_open_path() {
                    self.open_path(&path);
                }
            }
            // Nothing changes unless the window is really asked to close. The recovery
            // copy goes when the app exits (`on_exit`).
            Discard::Close => {
                if let Some(ctx) = ctx {
                    self.allow_close = Some(ctx.cumulative_frame_nr());
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    /// Replaces the project with a new, empty one (no question asked here).
    pub(crate) fn new_project(&mut self) {
        self.install_document(Document::new());
        self.agent_new_project("a new project was started");
        self.status_note = "Started a new project".into();
    }

    /// Save (Ctrl+S). Asks for a file name first if the project has none. Returns true
    /// when the project was saved.
    pub fn save(&mut self) -> bool {
        if self.doc.path().is_none() {
            return self.save_as();
        }
        match self.doc.save() {
            Ok(saved) => {
                self.status_note = format!("Saved {}", self.doc.display_name());
                self.note_saved_path();
                saved
            }
            Err(e) => {
                self.error = Some(format!("Could not save '{}'. {e}", self.doc.display_name()));
                false
            }
        }
    }

    /// Save As: always asks for a file name. Returns true when the project was saved.
    pub fn save_as(&mut self) -> bool {
        match pick_save_path(&self.doc.display_name()) {
            Some(path) => self.save_to(&path),
            None => false,
        }
    }

    /// Saves the project to `path`, or shows a plain-English error. Returns true when
    /// the project was saved.
    pub fn save_to(&mut self, path: &Path) -> bool {
        match self.doc.save_to(path) {
            Ok(()) => {
                self.status_note = format!("Saved {}", self.doc.display_name());
                self.note_saved_path();
                true
            }
            Err(e) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.error = Some(format!("Could not save '{name}'. {e}"));
                false
            }
        }
    }

    /// Puts the project's file at the top of the recent list.
    fn note_saved_path(&mut self) {
        if let Some(path) = self.doc.path().map(Path::to_path_buf) {
            self.settings
                .note_recent(&path, std::time::SystemTime::now());
        }
    }

    /// Undo (Ctrl+Z).
    pub fn undo(&mut self) {
        if crate::editors::unfinished::undo_redo(self, false) {
            return;
        }
        if let Some(desc) = self.doc.undo() {
            self.setup.close_editor();
            self.status_note = format!("Undid: {desc}");
        }
    }

    /// Redo (Ctrl+Y).
    pub fn redo(&mut self) {
        if crate::editors::unfinished::undo_redo(self, true) {
            return;
        }
        if let Some(desc) = self.doc.redo() {
            self.setup.close_editor();
            self.status_note = format!("Redid: {desc}");
        }
    }

    /// Keyboard shortcuts, from the binding table (`crate::keys`): the popups first (with
    /// their Esc), then every key action, then Esc for the results probe.
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        // A key button of Settings > Keys and mouse waiting for a key takes it first.
        crate::keys::capture::run(self, ctx);
        // While a question or message is on screen, the shortcuts must not act behind it.
        if self.confirm.is_some() || self.error.is_some() || self.setup.asking.is_some() {
            return;
        }
        self.start_page_keys(ctx);
        crate::view_cube::handle_keys(self, ctx);
        crate::shortcut_box::handle_keys(self, ctx);
        crate::compare::view::handle_keys(self, ctx);
        crate::keys::dispatch::handle(self, ctx);
        self.run_shortcuts(ctx);
    }

    /// Catches the window's close button while there are unsaved changes.
    fn intercept_close(&mut self, ctx: &egui::Context) {
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        // The close that this app asked for arrives within a frame or two.
        let asked_for = (self.allow_close)
            .is_some_and(|frame| ctx.cumulative_frame_nr().saturating_sub(frame) <= 2);
        if close_requested && !asked_for {
            if crate::editors::unfinished::hold(self, Discard::Close) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            } else if self.doc.is_modified() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.confirm = Some(Discard::Close);
            }
        }
    }

    /// Writes the recovery copy when it is due, and asks again soon while there are
    /// unsaved changes (the window sleeps when nothing happens). Called once per frame.
    pub fn autosave(&mut self, ctx: &egui::Context) {
        if let Err(message) = self.recovery.check(&self.doc, std::time::Instant::now()) {
            self.status_note = message;
        }
        if self.doc.is_modified() {
            let wait = std::time::Duration::from_secs(15).min(self.recovery.interval());
            ctx.request_repaint_after(wait);
        }
    }

    /// Restores recovery copy `index` as the open project, or reports why it cannot be.
    pub fn restore_recovered(&mut self, index: usize) {
        if index >= self.recovered.len() {
            return;
        }
        let found = self.recovered.remove(index);
        match found.project {
            Ok(project) => {
                self.doc = Document::from_recovered(*project);
                self.start.open = false;
                self.view.reset();
                self.forget_run();
                self.compare.leave();
                self.setup.reset();
                self.measure.reset();
                self.diagram.reset();
                self.agent_new_project("a recovered project was restored");
                self.recovery.adopt(found.path);
                self.status_note = format!("Restored \"{}\". Save it to keep it", found.name);
            }
            Err(reason) => self.error = Some(reason),
        }
    }

    /// Deletes recovery copy `index` for good.
    pub fn discard_recovered(&mut self, index: usize) {
        if index >= self.recovered.len() {
            return;
        }
        let found = self.recovered.remove(index);
        if let Err(message) = crate::recovery::discard(&found.path) {
            self.error = Some(message);
        }
    }

    /// Keeps the window title in step with the file name and the `*`.
    fn sync_title(&mut self, ctx: &egui::Context) {
        let title = self.doc.title();
        if title != self.last_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    /// "SimpleSim closed unexpectedly": restore, discard or decide later, one copy at a time.
    fn recovery_dialog(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() || self.error.is_some() || self.doc.is_modified() {
            return;
        }
        let Some(found) = self.recovered.first() else {
            return;
        };
        let question = found.question(std::time::SystemTime::now());
        let usable = found.project.is_ok();
        let mut restore = false;
        let mut discard = false;
        let mut later = false;
        Modal::new(Id::unique("recovery question")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(question).size(15.0));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if usable && ui.button(RichText::new("Restore").strong()).clicked() {
                    restore = true;
                }
                if ui.button("Discard").clicked() {
                    discard = true;
                }
                if ui.button("Later").clicked() {
                    later = true;
                }
            });
        });
        if restore {
            self.restore_recovered(0);
        } else if discard {
            self.discard_recovered(0);
        } else if later {
            // Keep the file for the next start; stop asking in this session.
            self.recovered.remove(0);
        }
    }

    /// The "Save changes?" question and the error message.
    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        crate::editors::unfinished::dialog(self, ctx);
        if let Some(what) = self.confirm {
            let question = format!("Save changes to \"{}\"?", self.doc.display_name());
            let mut choice = None;
            let modal = Modal::new(Id::unique("save changes question")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new(question).strong().size(16.0));
                ui.add_space(4.0);
                ui.label("Your changes will be lost if you don't save them.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Save").strong()).clicked() {
                        choice = Some(true);
                    }
                    if ui.button("Don't save").clicked() {
                        choice = Some(false);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = None;
                        self.confirm = None;
                    }
                });
            });
            if modal.should_close() {
                self.confirm = None;
            }
            match choice {
                Some(true) => {
                    self.confirm = None;
                    // If the save failed or was cancelled, the project is still modified:
                    // do not throw it away.
                    if self.save() && !self.doc.is_modified() {
                        self.perform(what, Some(ctx));
                    }
                }
                Some(false) => {
                    self.confirm = None;
                    self.perform(what, Some(ctx));
                }
                None => {}
            }
        }

        self.recovery_dialog(ctx);

        if let Some(message) = self.error.clone() {
            let mut dismissed = false;
            let modal = Modal::new(Id::unique("error message")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(RichText::new(&message).size(15.0));
                ui.add_space(10.0);
                dismissed |= crate::parts_scene::loose_buttons(self, ui, &message);
                if ui.button("OK").clicked() {
                    dismissed = true;
                }
            });
            if dismissed || modal.should_close() {
                self.error = None;
            }
        }
    }
}

impl eframe::App for SimpleSimApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        crate::layout::square_corners(&ctx);
        ctx.set_theme(if self.settings.dark {
            Theme::Dark
        } else {
            Theme::Light
        });
        self.intercept_close(&ctx);
        crate::ui_help::set_tooltips(&ctx, self.settings.show_tooltips);
        crate::tour::keys(self, &ctx);
        self.shortcuts(&ctx);
        self.view.controls = self.settings.bindings.camera_controls();
        let now = ctx.input(|i| i.time);
        self.view.set_motion(self.settings.smooth_view_changes, now);
        self.compare
            .set_motion(self.settings.smooth_view_changes, now);
        crate::ui_help::set_bindings(&ctx, &self.settings.bindings);
        self.sync_title(&ctx);
        self.autosave(&ctx);
        self.parts.sync(self.doc.project(), &ctx);
        self.parts.poll();
        self.run_frame(&ctx);
        self.design_frame(&ctx);
        self.agent_pump(Some(&ctx));
        self.agent_frame(&ctx);
        self.poll_export();
        crate::measure::frame(self, &ctx);
        editors::section::frame(self, &ctx);
        editors::frame(self, &ctx);
        crate::shell_measure::frame(self, &ctx);
        crate::joint_search::frame(self, &ctx);
        crate::thin_scene::sync(self);
        crate::measure::after_editors(self);

        egui::Panel::top("quick_access").show(ui, |ui| layout::quick_access::show(self, ui));
        crate::simple_mode::follow_mode(self);
        egui::Panel::top("toolbar").show(ui, |ui| layout::toolbar::show(self, ui));
        egui::Panel::bottom("progress").show(ui, |ui| layout::status_strip::show(self, ui));
        // Folded, the manager is a thin bar in a panel of its own, so the saved height of
        // the open manager is not disturbed.
        if self.study_manager_folded {
            egui::Panel::bottom("study_manager_folded")
                .resizable(false)
                .exact_size(layout::study_fold::BAR_HEIGHT)
                .show(ui, |ui| layout::study_manager::show(self, ui));
        } else {
            let study = egui::Panel::bottom("study_manager")
                .resizable(true)
                .default_size(self.settings.study_height)
                .show(ui, |ui| layout::study_manager::show(self, ui));
            self.settings.study_height = study.response.rect.height();
        }
        let right = egui::Panel::right("right_panel")
            .resizable(true)
            .default_size(self.settings.right_width)
            .show(ui, |ui| layout::right_panel::show(self, ui));
        self.settings.right_width = right.response.rect.width();
        crate::ui_help::register(&ctx, crate::tour::RIGHT_PANEL, right.response.rect);
        layout::agent_toast::show(self, &ctx, right.response.rect);

        let view = egui::CentralPanel::no_frame().show(ui, |ui| {
            if self.start.open {
                layout::start_page::show(self, ui)
            } else {
                layout::viewport::show(self, ui)
            }
        });
        crate::ui_help::register(&ctx, crate::tour::VIEWPORT, view.response.rect);
        crate::view_cube::show(self, &ctx);
        crate::shortcut_box::show(self, &ctx);
        crate::help::show(self, &ctx);
        crate::tour::frame(self, &ctx);
        layout::settings_window::show(self, &ctx);
        crate::design::window::show(self, &ctx);
        layout::report_window::show(self, &ctx);
        crate::convergence::window(self, &ctx);
        layout::profile_question::show(self, &ctx);

        self.dialogs(&ctx);
        self.handle_pending_action();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, STORAGE_KEY, &self.settings);
    }

    fn on_exit(&mut self) {
        // A normal exit: the window only closes after Save, Don't save or no changes.
        self.recovery.close();
        // Background reads and measurements may still be inside Gmsh, or on their way
        // there: wait for the one inside and let no other in before the process ends.
        simplesim_mesh::shutdown();
    }
}

/// Asks for a project file to open.
fn pick_open_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(FILTER_NAME, &["ssim"])
        .pick_file()
}

/// Asks where to save, with `.ssim` added if the name has no extension.
fn pick_save_path(suggested: &str) -> Option<PathBuf> {
    let mut path = rfd::FileDialog::new()
        .add_filter(FILTER_NAME, &["ssim"])
        .set_file_name(suggested)
        .save_file()?;
    if path.extension().is_none() {
        path.set_extension("ssim");
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use egui::{Key, Modifiers};
    use simplesim_core::Command;

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("simplesim-app-{}-{name}.ssim", std::process::id()))
    }

    fn modify(app: &mut SimpleSimApp) {
        app.doc
            .apply(Command::SetProjectName {
                name: "Changed".into(),
            })
            .unwrap();
    }

    #[test]
    fn material_button_opens_the_materials_tab() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        assert_eq!(app.status_note, "Ready");
        app.pending_action = Some(Action::Material);
        app.handle_pending_action();
        assert_eq!(app.pending_action, None);
        assert_eq!(app.right_tab, RightTab::Materials);
    }

    #[test]
    fn fixed_support_button_opens_the_editor_with_a_default_name() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.pending_action = Some(Action::AddFixed);
        app.handle_pending_action();
        assert!(app.setup.editor.is_some());
        assert_eq!(app.setup.editor.as_ref().unwrap().title(), "Fixed support");
    }

    #[test]
    fn roller_button_opens_the_support_editor_as_a_roller() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.pending_action = Some(Action::AddRoller);
        app.handle_pending_action();
        assert_eq!(app.pending_action, None);
        let editor = app.setup.editor.as_ref().unwrap();
        assert_eq!(editor.title(), "Roller support");
        assert!(matches!(
            editor,
            editors::Editor::Fixture(e) if e.support == editors::SupportType::Roller
        ));
    }

    #[test]
    fn the_new_fixture_and_load_buttons_open_their_editors() {
        for (action, title) in [
            (Action::AddHinge, "Hinge"),
            (Action::AddDisplacement, "Prescribed displacement"),
            (Action::AddElastic, "Elastic support"),
            (Action::AddCylindrical, "Cylindrical fixture"),
            (Action::AddForcePerArea, "Force per area"),
            (Action::AddCentrifugal, "Centrifugal load"),
            (Action::AddTorque, "Torque"),
            (Action::AddBearing, "Bearing load"),
            (Action::AddRemote, "Remote load / mass"),
        ] {
            let mut app = SimpleSimApp::with_settings(UiSettings::default());
            app.pending_action = Some(action);
            app.handle_pending_action();
            assert_eq!(app.pending_action, None);
            let editor = app.setup.editor.as_ref().unwrap();
            assert_eq!(editor.title(), title);
        }
    }

    #[test]
    fn save_and_open_round_trip_through_the_app() {
        let path = temp_file("app-round-trip");
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        modify(&mut app);
        assert!(app.save_to(&path));
        assert!(!app.doc.is_modified());
        assert!(app.status_note.starts_with("Saved "));

        let mut reopened = SimpleSimApp::with_settings(UiSettings::default());
        reopened.open_path(&path);
        assert!(reopened.error.is_none());
        assert_eq!(reopened.doc.project(), app.doc.project());
        assert!(!reopened.doc.is_modified());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn opening_a_missing_file_shows_a_plain_message() {
        let path = temp_file("app-missing");
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.open_path(&path);
        let message = app.error.clone().unwrap();
        assert!(
            message.starts_with("Could not open 'simplesim-app-"),
            "{message}"
        );
        assert!(message.contains("Could not access the file"));
    }

    #[test]
    fn new_asks_first_when_there_are_unsaved_changes() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        modify(&mut app);
        app.request_new();
        assert_eq!(app.confirm, Some(Discard::New));
        assert_eq!(app.doc.project().name, "Changed");

        app.confirm = None;
        app.perform(Discard::New, None);
        assert_eq!(app.doc.project().name, "Untitled");
        assert!(!app.doc.is_modified());
    }

    #[test]
    fn undo_and_redo_report_what_changed() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        modify(&mut app);
        app.undo();
        assert!(app.status_note.starts_with("Undid: "));
        assert_eq!(app.doc.project().name, "Untitled");
        app.redo();
        assert!(app.status_note.starts_with("Redid: "));
        assert_eq!(app.doc.project().name, "Changed");
    }

    /// Presses one key in a frame of the given context, as the window would.
    fn press(ctx: &egui::Context, app: &mut SimpleSimApp, key: Key) {
        let event = egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let input = egui::RawInput {
            events: vec![event],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            crate::view_cube::handle_keys(app, &ctx);
            crate::shortcut_box::handle_keys(app, &ctx);
        });
        // Nothing draws these frames, so the texture changes are simply dropped.
        output.textures_delta.clear();
    }

    #[test]
    fn space_opens_the_view_cube_and_s_the_shortcut_box_one_at_a_time() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let ctx = egui::Context::default();

        press(&ctx, &mut app, Key::Space);
        assert!(app.view_cube.is_open());
        assert!(!app.shortcut_box.is_open());

        press(&ctx, &mut app, Key::S);
        assert!(app.shortcut_box.is_open());
        assert!(!app.view_cube.is_open(), "only one popup at a time");

        press(&ctx, &mut app, Key::Escape);
        assert!(!app.shortcut_box.is_open());

        press(&ctx, &mut app, Key::Space);
        press(&ctx, &mut app, Key::Space);
        assert!(!app.view_cube.is_open(), "Space toggles the cube");
    }

    #[test]
    fn escape_closes_the_view_cube() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let ctx = egui::Context::default();
        press(&ctx, &mut app, Key::Space);
        press(&ctx, &mut app, Key::Escape);
        assert!(!app.view_cube.is_open());
    }

    #[test]
    fn a_crashed_session_is_restored_as_a_changed_project() {
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("simplesim-app-{}-crash", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let before = {
            let mut app = SimpleSimApp::with_settings(UiSettings::default());
            app.recovery =
                crate::recovery::Recovery::new(Some(dir.clone()), Duration::from_secs(1));
            modify(&mut app);
            app.recovery.request_write();
            app.autosave(&ctx);
            assert!(app.recovery.written_path().is_some());
            app.doc.project().clone()
            // Dropped without a clean close: a crash.
        };

        let mut next = SimpleSimApp::with_settings(UiSettings::default());
        next.recovery = crate::recovery::Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        next.recovered = crate::recovery::find(&dir);
        assert_eq!(next.recovered.len(), 1);
        next.restore_recovered(0);
        assert!(next.error.is_none());
        assert_eq!(next.doc.project(), &before);
        assert!(next.doc.is_modified(), "the title shows it needs saving");
        assert!(next.doc.path().is_none(), "the original file is untouched");
        assert!(next.recovered.is_empty());

        // Until it is saved, the old copy stays, so a second crash loses nothing.
        assert_eq!(crate::recovery::find(&dir).len(), 1);
        // The restored project is saved: the recovery copy goes.
        let path = temp_file("crash-saved");
        assert!(next.save_to(&path));
        next.autosave(&ctx);
        assert!(crate::recovery::find(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn discarding_a_recovery_copy_deletes_it() {
        use std::time::Duration;
        let dir =
            std::env::temp_dir().join(format!("simplesim-app-{}-discard", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.recovery = crate::recovery::Recovery::new(Some(dir.clone()), Duration::from_secs(1));
        modify(&mut app);
        app.recovery.request_write();
        app.autosave(&ctx);
        drop(app);
        let mut next = SimpleSimApp::with_settings(UiSettings::default());
        next.recovered = crate::recovery::find(&dir);
        next.discard_recovered(0);
        assert!(crate::recovery::find(&dir).is_empty());
        assert!(next.error.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_settings_are_clamped_on_start() {
        let app = SimpleSimApp::with_settings(UiSettings {
            right_width: 5000.0,
            ..UiSettings::default()
        });
        assert_eq!(app.settings.right_width, 640.0);
    }
}
