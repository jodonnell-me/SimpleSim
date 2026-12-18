//! The 3D view: camera, face picking, fixture and load symbols and results drawing.
//!
//! Drawn with wgpu into an offscreen texture that egui shows (see [`render`]). Ported from
//! FEASolver's viewport (same owner, GPL) onto SimpleSim's types.
//!
//! # Drawing API for the editors and the results view
//!
//! * Face picking: the viewport collects clicks in [`ViewState::events`]; the editor calls
//!   [`ViewState::take_events`] each frame and turns [`ViewEvent::FaceClick`] into
//!   commands. It tells the view which faces to draw as selected with
//!   [`ViewState::selected_faces`]. Ctrl-click adds or removes a face, Alt-click hides it
//!   ([`ViewState::hidden_faces`]). A right click sets [`ViewState::menu_face`], which the
//!   app's face menu reads.
//! * Symbols: drawn automatically from the active study's fixtures and loads
//!   ([`symbols::symbols_for`]); [`ViewState::show_symbols`] switches them.
//! * Results: [`ViewState::set_results`] draws a [`ResultsView`] (a node value over the
//!   mesh surface) instead of the part; [`ViewState::show_deformed`] and
//!   [`ViewState::deform_scale`] show the deformed shape; [`ViewState::probe`] and
//!   [`ViewEvent::NodeProbe`] pick a node under the cursor.

pub mod camera;
pub mod colormap;
pub mod parts;
pub mod render;
pub mod scene;
pub mod symbols;
mod viridis_table;
pub mod widget;

use std::collections::BTreeSet;

use glam::Vec3;
use simplesim_core::{FaceId, PartId};

pub use camera::{Camera, StandardView};
pub use colormap::ColorMap;
pub use parts::{PartDisplays, PartState, shown_part};
pub use scene::{PartDisplay, ResultsSurface, ResultsView};
pub use symbols::{Symbol, SymbolKind, symbols_for};

/// Something the user did in the 3D view that the rest of the app should react to.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewEvent {
    /// A left click while no results are shown.
    FaceClick {
        /// The part that was clicked.
        part: PartId,
        /// The CAD face under the cursor, or `None` if the click hit empty space.
        face: Option<FaceId>,
        /// True when Ctrl was held: add or remove the face instead of replacing the
        /// selection. The editor decides what to do with it.
        add: bool,
        /// True when Alt was held: hide the face while picking, so faces behind it can
        /// be reached. The editor decides what to do with it.
        hide: bool,
    },
    /// A left click on the results surface.
    NodeProbe {
        /// Index of the nearest corner node (into `FeMesh::nodes`).
        node: usize,
        /// Where the ray hit the drawn surface (mm; deformed if the deformed shape is
        /// shown).
        point: [f64; 3],
    },
}

/// State of the 3D view. Lives in the app beside the document, not in the project.
pub struct ViewState {
    /// The camera.
    pub camera: Camera,
    /// Draw fixture and load symbols.
    pub show_symbols: bool,
    /// Draw the deformed shape (only used while results are shown).
    pub show_deformed: bool,
    /// The displacement scale for the deformed shape. The results view must show this to
    /// the user.
    pub deform_scale: f64,
    /// Draw the CAD edges.
    pub show_edges: bool,
    /// Faces drawn as selected (a stronger blue). The editors set this.
    pub selected_faces: BTreeSet<FaceId>,
    /// The face under the cursor in the last frame.
    pub hover_face: Option<FaceId>,
    /// The face a right click landed on (while no results are shown), for the face menu.
    /// `None` after a right click on empty space.
    pub menu_face: Option<FaceId>,
    /// Faces hidden while picking (Alt-click). They are not drawn and cannot be picked
    /// until the editor closes. The app clears them.
    pub hidden_faces: BTreeSet<FaceId>,
    results: Option<ResultsView>,
    results_rev: u64,
    events: Vec<ViewEvent>,
    fit_pending: bool,
    pub(crate) gpu: widget::GpuScene,
}

impl Default for ViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewState {
    /// A view with the default camera (isometric), symbols on, results off.
    pub fn new() -> Self {
        Self {
            camera: Camera::default(),
            show_symbols: true,
            show_deformed: false,
            deform_scale: 1.0,
            show_edges: true,
            selected_faces: BTreeSet::new(),
            hover_face: None,
            menu_face: None,
            hidden_faces: BTreeSet::new(),
            results: None,
            results_rev: 0,
            events: Vec::new(),
            fit_pending: true,
            gpu: widget::GpuScene::default(),
        }
    }

    /// Shows a result plot instead of the plain part, or the plain part again with `None`.
    pub fn set_results(&mut self, results: Option<ResultsView>) {
        self.results = results;
        self.results_rev += 1;
    }

    /// The result plot being shown, if any.
    pub fn results(&self) -> Option<&ResultsView> {
        self.results.as_ref()
    }

    /// True while a result plot is shown.
    pub fn showing_results(&self) -> bool {
        self.results.is_some()
    }

    /// Zoom to fit the whole part (F, or the Fit button) on the next frame.
    pub fn zoom_to_fit(&mut self) {
        self.fit_pending = true;
    }

    /// Looks from a standard view and fits the part (Ctrl+1 to Ctrl+7, Iso button).
    pub fn show_view(&mut self, view: StandardView) {
        self.camera.set_view(view);
        self.fit_pending = true;
    }

    /// Takes the clicks collected since the last call.
    pub fn take_events(&mut self) -> Vec<ViewEvent> {
        std::mem::take(&mut self.events)
    }

    /// The node under a screen position given in normalised device coordinates (x right,
    /// y up, both -1 to 1) for a view with the given width / height. Only while results
    /// are shown.
    pub fn probe(&self, ndc: glam::Vec2, aspect: f32) -> Option<(usize, Vec3)> {
        let surface = self.gpu.results_surface.as_ref()?;
        let (origin, dir) = self.camera.ray(ndc, aspect);
        surface.pick_node(origin, dir)
    }

    /// Forgets everything tied to the previous project (selection, results, clicks) and
    /// frames the new part. Keeps the display switches (symbols, edges).
    pub fn reset(&mut self) {
        self.selected_faces.clear();
        self.hover_face = None;
        self.hidden_faces.clear();
        self.menu_face = None;
        self.set_results(None);
        self.show_deformed = false;
        self.events.clear();
        self.gpu.forget_part();
        self.camera.set_view(StandardView::Isometric);
        self.fit_pending = true;
    }

    pub(crate) fn push_event(&mut self, event: ViewEvent) {
        // Nobody may be listening yet: keep only the latest few clicks.
        if self.events.len() >= 64 {
            self.events.remove(0);
        }
        self.events.push(event);
    }

    pub(crate) fn fit_requested(&self) -> bool {
        self.fit_pending
    }

    pub(crate) fn fit_done(&mut self) {
        self.fit_pending = false;
    }

    pub(crate) fn results_revision(&self) -> u64 {
        self.results_rev
    }
}
