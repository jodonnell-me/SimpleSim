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

pub mod animation;
pub mod assembly;
pub mod camera;
pub mod colormap;
pub mod context;
pub mod dead_zone;
pub mod ghost;
pub mod glide;
#[cfg(test)]
mod glide_tests;
pub mod iso;
pub mod parts;
pub mod preview;
pub mod render;
pub mod round_edges;
pub mod scene;
pub mod section2d;
pub mod slice;
pub mod style;
pub mod surface2d;
pub mod symbols;
pub mod thin;
mod viridis_table;
pub mod widget;

use std::collections::BTreeSet;

use glam::Vec3;
use simplesim_core::{FaceId, PartId};

pub use assembly::{AssemblyScene, PartsView, ScenePart};
pub use camera::{Camera, StandardView};
pub use colormap::ColorMap;
pub use parts::{DrawnFrom, PartDisplays, PartState, shown_part};
pub use scene::{PartDisplay, ResultsSurface, ResultsView};
pub use slice::{Axis, SectionPlane};
pub use style::DisplayStyle;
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
    /// A left click in the face-on view of a 2D study: the edges under the cursor, nearest
    /// first (none for empty space).
    EdgeClick {
        /// The edges within a few pixels of the cursor, nearest first.
        edges: Vec<simplesim_core::EdgeId>,
        /// True when Ctrl was held: add or remove the edge instead of replacing the
        /// selection. The editor decides what to do with it.
        add: bool,
        /// True when Alt was held: pick the edge behind when two lie on top of each other.
        behind: bool,
    },
    /// A left click while edges are drawn for picking (the Measure tool, the material
    /// direction editor, the Fixed and Prescribed displacement editors): the face, edge or
    /// corner under the cursor, or `None` for empty space.
    MeasureClick {
        /// The part that was clicked.
        part: PartId,
        /// What was picked.
        pick: Option<simplesim_mesh::Pick>,
        /// True when Alt was held: an editor that picks faces hides the face instead.
        hide: bool,
    },
    /// A left click while points are drawn (the Beams editor): the ray through the pointer,
    /// and what it hits, if anything.
    PointClick {
        /// Where the ray starts (mm).
        origin: Vec3,
        /// Its direction.
        dir: Vec3,
        /// The part (or stand-in part of a frame) and face under the pointer.
        hit: Option<(PartId, FaceId)>,
    },
    /// A left click on a round edge drawn for the bolt editor.
    EdgeOfPart {
        /// The part.
        part: PartId,
        /// The edge.
        edge: simplesim_core::PartEdgeId,
    },
    /// A left click on the results surface.
    NodeProbe {
        /// Index of the nearest corner node (into `FeMesh::nodes`).
        node: usize,
        /// Where the ray hit the drawn surface (mm; deformed if the deformed shape is
        /// shown).
        point: [f64; 3],
        /// The plotted value at the point when it is on a section view's cut face
        /// (interpolated, so it matches the colour under the cursor); `None` on the
        /// outer surface, where the value of `node` is used.
        value: Option<f64>,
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
    /// The deformed shape is moving (Animate button). A view setting only, off by default
    /// and never saved; a new run stops it.
    pub animate: bool,
    /// Where the animation is, 0 to 1 over one cycle (see [`animation`]).
    pub animation_phase: f64,
    /// How the part is drawn (shaded, with edges, wireframe or mesh).
    pub style: DisplayStyle,
    /// A note about the style, drawn over the view when it cannot be shown as asked.
    pub style_note: Option<&'static str>,
    /// The flat, face-on view of a 2D study: orbiting and the standard views are off.
    pub flat: bool,
    /// Section view on? (Per session; not saved with the project.)
    pub section_on: bool,
    /// The section plane. Only used while `section_on`.
    pub section: SectionPlane,
    /// A whole part drawn in see-through grey round the plotted results (a fine model in
    /// its full part), deformed like them. Only drawn while results are shown.
    pub context: Option<std::sync::Arc<simplesim_core::run::RunResults>>,
    /// Clicks place points (the Beams editor): they come as [`ViewEvent::PointClick`], and
    /// a part that appears does not turn the view.
    pub point_clicks: bool,
    /// Faces of the plotted results drawn in grey, as they have no value in this plot (beams
    /// in a plot per element).
    pub plain_faces: BTreeSet<FaceId>,
    /// Faces of the plotted results painted in the warning colour (a failed cut check).
    pub marked_faces: BTreeSet<FaceId>,
    /// Faces drawn as selected (a stronger blue). The editors set this.
    pub selected_faces: BTreeSet<FaceId>,
    /// While a Pressure or Force per area editor holds a formula: the picked faces or
    /// edges, coloured by it. The editors set this each frame; never saved.
    pub preview: Option<preview::LoadPreview>,
    /// How far from the view's left edge the work tree overlay reaches (points); the axis
    /// triad is drawn right of it. 0 when nothing covers the left edge.
    pub triad_inset: f32,
    /// The face under the cursor in the last frame.
    pub hover_face: Option<FaceId>,
    /// The face a right click landed on (while no results are shown), for the face menu.
    /// `None` after a right click on empty space.
    pub menu_face: Option<FaceId>,
    /// Faces hidden while picking (Alt-click). They are not drawn and cannot be picked
    /// until the editor closes. The app clears them.
    pub hidden_faces: BTreeSet<FaceId>,
    /// Several parts drawn in place of the single one, when the study has several (or a
    /// file's bodies are being chosen). The app sets it each frame.
    pub assembly: Option<AssemblyScene>,
    /// Which parts are hidden or see-through, and the exploded view. View only.
    pub parts_view: PartsView,
    /// With several parts: the part that `selected_faces`, `hidden_faces` and `preview`
    /// belong to (face numbers are only unique inside a part).
    pub face_part: Option<PartId>,
    /// With several parts: the part under the cursor in the last frame.
    pub hover_part: Option<PartId>,
    /// With several parts: the part a right click landed on.
    pub menu_part: Option<PartId>,
    /// A part selected as a whole (tree row, "part not held" message).
    pub lit_part: Option<PartId>,
    /// Selected faces of parts other than `face_part`.
    pub extra_selected: BTreeSet<(PartId, FaceId)>,
    /// Round edges drawn for picking (the bolt editor).
    pub round_edges: Option<round_edges::RoundEdges>,
    /// What the Measure tool draws over the view (edges, corners, picks), while it is open.
    pub measure: Option<crate::measure::overlay::Overlay>,
    results: Option<ResultsView>,
    results_rev: u64,
    /// The mouse controls (rotate, pan, zoom, add to the selection, wheel and speeds),
    /// copied from the binding table (`crate::keys`) each frame by the app.
    pub controls: crate::keys::CameraControls,
    /// Follows a left-button press so that a click still picks and a drag turns the view
    /// when a profile puts rotate on the left button (`dead_zone`).
    pub left_drag: dead_zone::LeftDrag,
    /// The Iso / clip panel is open.
    pub iso_open: bool,
    /// While iso / clip is on: the whole result that `results` was cut from.
    iso_source: Option<ResultsView>,
    /// The iso / clip settings (a view setting, never saved).
    iso: iso::IsoState,
    /// What the clip or iso-surface draws besides the results.
    pub(crate) iso_overlay: Option<iso::IsoOverlay>,
    /// Why the iso / clip could not be made (plain English), if it could not.
    pub iso_problem: Option<String>,
    iso_faces: Option<(usize, iso::FaceIndex)>,
    /// A camera direction asked for by the results (a 2D result face-on, a spun one from
    /// an angle): (towards the viewer, screen up). Applied and fitted on the next frame.
    view_request: Option<(Vec3, Vec3)>,
    events: Vec<ViewEvent>,
    fit_pending: bool,
    /// The camera's glide to a new view (see [`glide`]).
    glide: glide::CameraGlide,
    /// Personal setting "Smooth view changes": glide (true) or jump. Copied from the
    /// settings each frame by the app; off for views the app does not drive (screenshots,
    /// tests), so those always jump.
    smooth: bool,
    /// The window's clock (seconds), copied each frame by the app; times the glide.
    clock: f64,
    pub(crate) gpu: widget::GpuScene,
}

impl Default for ViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewState {
    /// Everything about the view the user controls (camera, deformed shape and its scale,
    /// display style, section, iso / clip) as text, to check that something left the view
    /// alone (the AI may never move it).
    pub fn fingerprint(&self) -> String {
        format!(
            "{:?}|{}|{}|{}|{:?}|{}|{:?}|{}|{:?}|{}|{:?}",
            self.camera,
            self.show_symbols,
            self.show_deformed,
            self.deform_scale,
            self.style,
            self.section_on,
            self.section,
            self.iso_open,
            self.iso,
            self.flat,
            self.parts_view,
        )
    }

    /// A view with the default camera (isometric), symbols on, results off.
    pub fn new() -> Self {
        Self {
            camera: Camera::default(),
            show_symbols: true,
            show_deformed: false,
            deform_scale: 1.0,
            animate: false,
            animation_phase: 0.0,
            style: DisplayStyle::default(),
            style_note: None,
            flat: false,
            section_on: false,
            section: SectionPlane {
                axis: Axis::Z,
                offset: 0.0,
                flip: false,
            },
            context: None,
            point_clicks: false,
            plain_faces: BTreeSet::new(),
            marked_faces: BTreeSet::new(),
            selected_faces: BTreeSet::new(),
            preview: None,
            triad_inset: 0.0,
            hover_face: None,
            menu_face: None,
            hidden_faces: BTreeSet::new(),
            assembly: None,
            parts_view: PartsView::default(),
            face_part: None,
            hover_part: None,
            menu_part: None,
            lit_part: None,
            extra_selected: BTreeSet::new(),
            round_edges: None,
            measure: None,
            results: None,
            results_rev: 0,
            controls: crate::keys::CameraControls::default(),
            left_drag: dead_zone::LeftDrag::default(),
            iso_open: false,
            iso_source: None,
            iso: iso::IsoState::default(),
            iso_overlay: None,
            iso_problem: None,
            iso_faces: None,
            view_request: None,
            events: Vec::new(),
            fit_pending: true,
            glide: glide::CameraGlide::default(),
            smooth: false,
            clock: 0.0,
            gpu: widget::GpuScene::default(),
        }
    }

    /// Shows a result plot instead of the plain part, or the plain part again with `None`.
    pub fn set_results(&mut self, results: Option<ResultsView>) {
        if self.iso.mode != iso::IsoMode::Off && results.is_some() {
            self.iso_source = results;
            self.apply_iso();
        } else {
            self.iso_source = None;
            self.iso_overlay = None;
            self.iso_problem = None;
            self.results = results;
            self.results_rev += 1;
        }
    }

    /// The iso / clip settings.
    pub fn iso(&self) -> iso::IsoState {
        self.iso
    }

    /// Changes the iso / clip settings and redraws the results with them. With no results
    /// shown the settings wait for the next ones.
    pub fn set_iso(&mut self, state: iso::IsoState) {
        let was_off = self.iso.mode == iso::IsoMode::Off;
        self.iso = state;
        if state.mode == iso::IsoMode::Off {
            if let Some(whole) = self.iso_source.take() {
                self.results = Some(whole);
                self.results_rev += 1;
            }
            self.iso_overlay = None;
            self.iso_problem = None;
            return;
        }
        if was_off || self.iso_source.is_none() {
            self.iso_source = self.results.take();
        }
        self.apply_iso();
    }

    /// Cuts `iso_source` with the current settings into `results`.
    fn apply_iso(&mut self) {
        let Some(base) = self.iso_source.as_ref() else {
            return;
        };
        let key = std::sync::Arc::as_ptr(&base.mesh) as usize;
        if self.iso_faces.as_ref().is_none_or(|(k, _)| *k != key) {
            self.iso_faces = None;
        }
        let mut index = self.iso_faces.take().map(|(_, i)| i);
        match iso::apply(base, self.iso, &mut index) {
            Ok((view, overlay)) => {
                self.results = Some(view);
                self.iso_overlay = overlay;
                self.iso_problem = None;
            }
            Err(message) => {
                self.results = Some(base.clone());
                self.iso_overlay = None;
                self.iso_problem = Some(message);
            }
        }
        self.iso_faces = index.map(|i| (key, i));
        self.results_rev += 1;
    }

    /// The displacement scale to draw now, or `None` for the original shape: the shown scale
    /// when the deformed shape is on, or that scale times the animation's factor while the
    /// animation runs (it shows the deformation even when the deformed shape is off).
    pub fn drawn_scale(&self) -> Option<f64> {
        // The iso-surface and the iso-lines are drawn on the original shape.
        if matches!(self.iso.mode, iso::IsoMode::Surface | iso::IsoMode::Lines)
            && self.iso_overlay.is_some()
        {
            return None;
        }
        if self.animate {
            Some(self.deform_scale * animation::scale_factor(self.animation_phase))
        } else {
            self.show_deformed.then_some(self.deform_scale)
        }
    }

    /// True if the deformed shape is drawn, moving or not. The scale label stays on screen
    /// while it is.
    pub fn shows_deformation(&self) -> bool {
        self.animate || self.show_deformed
    }

    /// The result plot being shown, if any.
    pub fn results(&self) -> Option<&ResultsView> {
        self.results.as_ref()
    }

    /// True while a result plot is shown.
    pub fn showing_results(&self) -> bool {
        self.results.is_some()
    }

    /// Zoom to fit the whole part on the next frame, at once (a new part, a new section
    /// shape). F and the Fit button use [`ViewState::glide_to_fit`].
    pub fn zoom_to_fit(&mut self) {
        self.fit_pending = true;
    }

    /// Zoom to fit the whole part (F, or the Fit button), gliding there when "Smooth view
    /// changes" is on.
    pub fn glide_to_fit(&mut self) {
        self.glide.begin(&mut self.camera);
        self.glide.hold(&mut self.camera, self.smooth);
        self.fit_pending = true;
    }

    /// Looks from a standard view and fits the part (Ctrl+1 to Ctrl+7, Iso button),
    /// gliding there when "Smooth view changes" is on.
    pub fn show_view(&mut self, view: StandardView) {
        self.glide.begin(&mut self.camera);
        self.camera.set_view(view);
        self.glide.hold(&mut self.camera, self.smooth);
        self.fit_pending = true;
    }

    /// Turns to the orientation `rot` and fits the part (a click on the view cube), gliding
    /// there when "Smooth view changes" is on. The end is the same as F after the turn.
    pub fn look_from(&mut self, rot: glam::Quat) {
        self.glide.begin(&mut self.camera);
        self.camera.rot = rot.normalize();
        self.glide.hold(&mut self.camera, self.smooth);
        self.fit_pending = true;
    }

    /// Any other camera change that should glide (a hot spot's "fly to"): `change` moves
    /// the camera to where it should end; the view glides there when "Smooth view
    /// changes" is on.
    pub fn glide_with(&mut self, change: impl FnOnce(&mut Camera)) {
        self.glide.begin(&mut self.camera);
        change(&mut self.camera);
        self.glide.hold(&mut self.camera, self.smooth);
    }

    /// Stops a glide at once; the camera stays where it is shown (a click or drag in the
    /// view or on the view cube).
    pub fn stop_glide(&mut self) {
        self.glide.stop(&mut self.camera);
    }

    /// True while the camera glides to a new view (it moves by itself; draw again).
    pub fn gliding(&self) -> bool {
        self.glide.gliding()
    }

    /// Sets "Smooth view changes" and the window's clock (seconds) for this frame. Called
    /// by the app every frame.
    pub fn set_motion(&mut self, smooth: bool, now: f64) {
        self.smooth = smooth;
        self.clock = now;
    }

    /// Fits the camera round `bounds` (centre, radius in mm; only read when a fit was asked
    /// for, so callers may pass `None` otherwise) when a fit was asked for, then
    /// starts or moves along a glide. Returns true while the camera glides (draw again).
    /// Called each frame before drawing, by [`ViewState::prepare`] (and by the 2D section
    /// view's fit, which then leaves the glide to `prepare`).
    pub(crate) fn update_camera(&mut self, bounds: Option<(Vec3, f32)>, aspect: f32) -> bool {
        self.glide.release(&mut self.camera);
        if self.fit_requested()
            && let Some((center, radius)) = bounds
        {
            self.camera.fit(center, radius, aspect);
            self.fit_done();
        }
        // A fit still waiting for something to fit round: the glide waits with it.
        if self.fit_requested() {
            return false;
        }
        self.glide.start(&mut self.camera, self.clock, self.smooth);
        self.glide.advance(&mut self.camera, self.clock)
    }

    /// Looks along a direction on the next frame and fits what is drawn: `back` points
    /// from the model towards the viewer, `up` is screen up (both need not be unit; `up`
    /// is made square to `back`). Used to show a 2D result face-on; it jumps.
    pub fn request_view(&mut self, back: Vec3, up: Vec3) {
        self.glide.stop(&mut self.camera);
        self.view_request = Some((back, up));
        self.fit_pending = true;
    }

    /// Applies a camera direction asked for with [`ViewState::request_view`].
    pub(crate) fn apply_view_request(&mut self) {
        if let Some((back, up)) = self.view_request.take() {
            self.camera.look_along(back, up);
        }
    }

    /// Hides one face of `part` while picking (Alt-click). Face numbers are only unique
    /// inside a part, so faces hidden on another part come back.
    pub fn hide_face(&mut self, part: PartId, face: FaceId) {
        if self.face_part != Some(part) {
            self.hidden_faces.clear();
            self.face_part = Some(part);
        }
        self.hidden_faces.insert(face);
    }

    /// The section plane, while the section view is on.
    pub fn section_plane(&self) -> Option<SectionPlane> {
        self.section_on.then_some(self.section)
    }

    /// The lowest and highest coordinate of what is drawn along `axis` (mm): the range
    /// of the section slider. `None` before anything has been drawn.
    pub fn section_range(&self, axis: Axis) -> Option<(f32, f32)> {
        let (lo, hi) = self.gpu.bounds?;
        let i = axis.index();
        Some((lo[i], hi[i]))
    }

    /// Switches the section view on (the plane starts in the middle of the part, cutting
    /// away the side that faces the camera) or off.
    pub fn set_section_on(&mut self, on: bool) {
        self.section_on = on;
        if on {
            self.place_section(self.section.axis);
        }
    }

    /// Cuts across another axis: the plane moves to the middle of the part.
    pub fn set_section_axis(&mut self, axis: Axis) {
        self.place_section(axis);
    }

    fn place_section(&mut self, axis: Axis) {
        self.section.axis = axis;
        if let Some((lo, hi)) = self.section_range(axis) {
            self.section.offset = 0.5 * (lo + hi);
        }
        // Cut away the side nearer the camera, so the cut face looks at the user.
        self.section.flip = self.camera.back().dot(axis.unit()) < 0.0;
    }

    /// Sets the section view from text such as `z` (the middle of the part), `x=12.5` (at
    /// 12.5 mm) or `-y` (the other side kept). Used by the screenshot command's
    /// `SIMPLESIM_SECTION` setting; `bounds` is the part's lowest and highest corner.
    pub fn set_section_from_text(
        &mut self,
        text: &str,
        bounds: Option<(Vec3, Vec3)>,
    ) -> Result<(), String> {
        let bad = || format!("'{text}' is not a section. Use for example z, x=12.5 or -y.");
        let (flip, rest) = match text.trim().strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, text.trim()),
        };
        let (axis_text, position) = match rest.split_once('=') {
            Some((a, p)) => (a, Some(p.trim().parse::<f32>().map_err(|_| bad())?)),
            None => (rest, None),
        };
        let axis = match axis_text.trim().to_ascii_lowercase().as_str() {
            "x" => Axis::X,
            "y" => Axis::Y,
            "z" => Axis::Z,
            _ => return Err(bad()),
        };
        let middle = bounds.map_or(0.0, |(lo, hi)| 0.5 * (lo[axis.index()] + hi[axis.index()]));
        self.section = SectionPlane {
            axis,
            offset: position.unwrap_or(middle),
            flip,
        };
        self.section_on = true;
        Ok(())
    }

    /// Takes the clicks collected since the last call.
    pub fn take_events(&mut self) -> Vec<ViewEvent> {
        std::mem::take(&mut self.events)
    }

    /// The node under a screen position given in normalised device coordinates (x right,
    /// y up, both -1 to 1) for a view with the given width / height. Only while results
    /// are shown.
    pub fn probe(&self, ndc: glam::Vec2, aspect: f32) -> Option<scene::ProbeHit> {
        let surface = self.gpu.results_surface.as_ref()?;
        let (origin, dir) = self.camera.ray(ndc, aspect);
        surface.pick_probe(origin, dir)
    }

    /// Forgets everything tied to the previous project (selection, results, clicks) and
    /// frames the new part. Keeps the display switches (symbols, style).
    pub fn reset(&mut self) {
        self.selected_faces.clear();
        self.context = None;
        self.point_clicks = false;
        self.marked_faces.clear();
        self.preview = None;
        self.hover_face = None;
        self.hidden_faces.clear();
        self.menu_face = None;
        self.assembly = None;
        self.parts_view = PartsView::default();
        self.face_part = None;
        self.hover_part = None;
        self.menu_part = None;
        self.lit_part = None;
        self.extra_selected.clear();
        self.round_edges = None;
        self.measure = None;
        self.iso = iso::IsoState::default();
        self.iso_open = false;
        self.set_results(None);
        self.show_deformed = false;
        self.animate = false;
        self.flat = false;
        self.section_on = false;
        self.gpu.bounds = None;
        self.events.clear();
        self.gpu.forget_part();
        self.glide.stop(&mut self.camera);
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn section_text_is_read_in_plain_forms() {
        let bounds = Some((Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 20.0, 30.0)));
        let mut v = ViewState::new();
        v.set_section_from_text("z", bounds).unwrap();
        assert_eq!(v.section_plane().unwrap().axis, Axis::Z);
        assert_eq!(v.section.offset, 15.0);
        assert!(!v.section.flip);
        v.set_section_from_text("-X=2.5", bounds).unwrap();
        let p = v.section_plane().unwrap();
        assert_eq!((p.axis, p.offset, p.flip), (Axis::X, 2.5, true));
        assert!(v.set_section_from_text("w", bounds).is_err());
        assert!(v.set_section_from_text("x=abc", bounds).is_err());
    }

    #[test]
    fn switching_the_section_on_starts_mid_part_facing_the_camera() {
        let mut v = ViewState::new();
        v.gpu.bounds = Some((Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 20.0, 30.0)));
        assert!(v.section_plane().is_none());
        // The default isometric camera is on the +X, -Y, +Z side.
        v.set_section_on(true);
        assert_eq!(v.section.axis, Axis::Z);
        assert_eq!(v.section.offset, 15.0);
        assert!(
            !v.section.flip,
            "the +Z side faces the camera and is cut away"
        );
        v.set_section_axis(Axis::Y);
        assert_eq!(v.section.offset, 10.0);
        assert!(
            v.section.flip,
            "the -Y side faces the camera and is cut away"
        );
        v.set_section_on(false);
        assert!(v.section_plane().is_none());
        assert_eq!(v.section_range(Axis::X), Some((0.0, 10.0)));
    }

    #[test]
    fn a_new_project_turns_the_section_off() {
        let mut v = ViewState::new();
        v.set_section_on(true);
        v.reset();
        assert!(!v.section_on);
    }

    #[test]
    fn the_cut_face_of_a_part_is_drawn_in_the_neutral_colour() {
        use crate::screenshot::{headless_device, render_image};
        use crate::view3d::scene::test_data::box_display;
        use crate::view3d::widget::ViewInput;
        let Ok((device, queue)) = headless_device() else {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1)"
            );
            return;
        };
        let part = PartDisplay::new(std::sync::Arc::new(box_display()));
        let input = ViewInput {
            part: Some((PartId(1), &part)),
            symbols: &[],
            dark: false,
            message: None,
        };
        let centre = |view: &mut ViewState| {
            let image = render_image(view, &input, &device, &queue, [320, 240]).unwrap();
            image.pixel(160, 120)
        };
        let mut plain = ViewState::new();
        plain.show_view(StandardView::Top);
        let plain_pixel = centre(&mut plain);

        let mut cut = ViewState::new();
        cut.show_view(StandardView::Top);
        cut.set_section_from_text("z", part.bounding_box()).unwrap();
        let cut_pixel = centre(&mut cut);
        let cap = render::CAP_COLOR.map(|c| (c * 255.0).round() as i32);
        for k in 0..3 {
            assert!(
                (i32::from(cut_pixel[k]) - cap[k]).abs() <= 2,
                "{cut_pixel:?}"
            );
        }
        assert_ne!(plain_pixel, cut_pixel, "the cut changes the picture");
    }

    /// Pixels in the edge colour (a very dark blue-grey; no plot or part colour is that
    /// close to it).
    fn dark_pixels(image: &crate::screenshot::Image) -> usize {
        let near = |a: u8, b: i32| (i32::from(a) - b).abs() <= 4;
        image
            .rgba
            .chunks(4)
            .filter(|p| near(p[0], 20) && near(p[1], 20) && near(p[2], 25))
            .count()
    }

    /// Pixels that differ from a picture of the empty view (the part or the plot).
    fn covered_pixels(image: &crate::screenshot::Image, empty: &crate::screenshot::Image) -> usize {
        image
            .rgba
            .chunks(4)
            .zip(empty.rgba.chunks(4))
            .filter(|(a, b)| a != b)
            .count()
    }

    #[test]
    fn the_four_styles_draw_differently_and_with_the_section_view() {
        use crate::screenshot::{headless_device, render_image};
        use crate::view3d::scene::test_data::box_display;
        use crate::view3d::widget::ViewInput;
        let Ok((device, queue)) = headless_device() else {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1)"
            );
            return;
        };
        // A second edge on the top face, which the cut takes away.
        let mut display = box_display();
        display
            .edges
            .push(vec![[0.0, 0.0, 30.0], [10.0, 0.0, 30.0]]);
        let part = PartDisplay::new(std::sync::Arc::new(display));
        let shown = ViewInput {
            part: Some((PartId(1), &part)),
            symbols: &[],
            dark: false,
            message: None,
        };
        let nothing = ViewInput {
            part: None,
            symbols: &[],
            dark: false,
            message: None,
        };
        let size = [320, 240];
        let empty = render_image(&mut ViewState::new(), &nothing, &device, &queue, size).unwrap();
        let draw = |style: DisplayStyle, section: bool| {
            let mut v = ViewState::new();
            v.style = style;
            if section {
                v.set_section_from_text("z", part.bounding_box()).unwrap();
            }
            let image = render_image(&mut v, &shown, &device, &queue, size).unwrap();
            (image, v.style_note)
        };
        let (shaded, _) = draw(DisplayStyle::Shaded, false);
        let (edges, _) = draw(DisplayStyle::ShadedWithEdges, false);
        let (wire, _) = draw(DisplayStyle::Wireframe, false);
        let (mesh, note) = draw(DisplayStyle::Mesh, false);
        assert_eq!(dark_pixels(&shaded), 0, "shaded has no lines");
        assert!(dark_pixels(&edges) > 0, "edges are drawn");
        assert!(
            covered_pixels(&wire, &empty) * 10 < covered_pixels(&shaded, &empty),
            "wireframe leaves the faces empty"
        );
        assert!(dark_pixels(&wire) > 0, "wireframe draws the CAD edges");
        assert_eq!(note, Some("No mesh yet \u{2014} Run first"));
        assert_eq!(mesh.rgba, edges.rgba, "no mesh: drawn as shaded with edges");
        // The section view still cuts in every style.
        for style in DisplayStyle::ALL {
            let (whole, _) = draw(style, false);
            let (cut, _) = draw(style, true);
            assert_ne!(
                whole.rgba, cut.rgba,
                "{style:?}: the cut changes the picture"
            );
        }
    }

    #[test]
    fn edges_on_the_far_wall_are_hidden_behind_the_cut_face() {
        use crate::screenshot::headless_device;
        use crate::view3d::scene::test_data::box_display;
        use crate::view3d::widget::ViewInput;
        let Ok((device, queue)) = headless_device() else {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1)"
            );
            return;
        };
        // An edge across the bottom of the box (z = 0): with the cut at z = 15 the bottom is
        // the far wall, seen from inside through the cut. Another on the outside of the
        // +X wall below the cut, which stays visible.
        let far = vec![[2.0, 2.0, 0.0], [8.0, 18.0, 0.0], [2.0, 18.0, 0.0]];
        let near = vec![[10.0, 2.0, 3.0], [10.0, 18.0, 12.0]];
        let with = |edge: &Vec<[f64; 3]>| {
            let mut display = box_display();
            display.edges.push(edge.clone());
            PartDisplay::new(std::sync::Arc::new(display))
        };
        let draw = |part: &PartDisplay, from_above: bool| {
            let input = ViewInput {
                part: Some((PartId(1), part)),
                symbols: &[],
                dark: false,
                message: None,
            };
            // Looking straight down: the first frame shows the part from the isometric
            // corner, so turn the camera after it.
            let mut v = ViewState::new();
            v.set_section_from_text("z", part.bounding_box()).unwrap();
            let mut renderer = render::Renderer::new(&device);
            v.prepare(&device, &mut renderer, &input, 4.0 / 3.0);
            if from_above {
                v.show_view(StandardView::Top);
            }
            let uniforms = v.prepare(&device, &mut renderer, &input, 4.0 / 3.0);
            renderer.draw(&device, &queue, [320, 240], &uniforms);
            let (rgba, width, height) = renderer.read_pixels(&device, &queue).unwrap();
            let image = crate::screenshot::Image {
                width,
                height,
                rgba,
            };
            dark_pixels(&image)
        };
        let plain_part = PartDisplay::new(std::sync::Arc::new(box_display()));
        let plain = draw(&plain_part, true);
        assert_eq!(
            draw(&with(&far), true),
            plain,
            "the far wall's edge shows through the cut face"
        );
        // The edge on the outside of the kept wall is still drawn (seen from the corner).
        let corner_plain = draw(&plain_part, false);
        let corner = draw(&with(&near), false);
        assert!(corner > corner_plain + 10, "{corner} {corner_plain}");
    }

    #[test]
    fn mesh_style_draws_the_mesh_edges_of_a_plot_and_the_section_clips_them() {
        use crate::screenshot::{headless_device, render_image};
        use crate::view3d::scene::test_data::two_tets;
        use crate::view3d::widget::ViewInput;
        let Ok((device, queue)) = headless_device() else {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1)"
            );
            return;
        };
        let mesh = std::sync::Arc::new(two_tets());
        let input = ViewInput {
            part: None,
            symbols: &[],
            dark: false,
            message: None,
        };
        let draw = |style: DisplayStyle, section: Option<&str>| {
            let mut v = ViewState::new();
            v.style = style;
            v.set_results(Some(ResultsView {
                displacement: vec![[0.0; 3]; mesh.nodes.len()],
                values: mesh.nodes.iter().map(|p| p[2]).collect(),
                mesh: std::sync::Arc::clone(&mesh),
                range: [0.0, 10.0],
                color_map: ColorMap::Viridis,
                bands: 0,
                reverse: false,
                element_values: None,
            }));
            if let Some(text) = section {
                v.set_section_from_text(text, None).unwrap();
            }
            let image = render_image(&mut v, &input, &device, &queue, [320, 240]).unwrap();
            (image, v.style_note)
        };
        let (shaded, _) = draw(DisplayStyle::Shaded, None);
        let (with_mesh, note) = draw(DisplayStyle::Mesh, None);
        assert!(note.is_none(), "a plot carries its mesh");
        assert!(
            dark_pixels(&with_mesh) > dark_pixels(&shaded) + 50,
            "mesh edges are drawn"
        );
        // Contours stay in the mesh and the edges styles, and the cut still works.
        let (edges, _) = draw(DisplayStyle::ShadedWithEdges, None);
        assert_eq!(edges.rgba, shaded.rgba, "a plot has no CAD edges to add");
        let (wire, wire_note) = draw(DisplayStyle::Wireframe, None);
        assert_eq!(wire.rgba, shaded.rgba, "a plot is never hidden");
        assert!(wire_note.is_some());
        let (cut, _) = draw(DisplayStyle::Mesh, Some("x=2"));
        assert_ne!(cut.rgba, with_mesh.rgba);
        assert!(
            dark_pixels(&cut) < dark_pixels(&with_mesh),
            "edges are clipped too"
        );
    }

    /// Pixels of the neutral cut colour.
    fn cap_pixels(image: &crate::screenshot::Image) -> usize {
        let cap = render::CAP_COLOR.map(|c| (c * 255.0).round() as i32);
        image
            .rgba
            .chunks(4)
            .filter(|p| (0..3).all(|k| (i32::from(p[k]) - cap[k]).abs() <= 2))
            .count()
    }

    #[test]
    fn wireframe_with_a_section_draws_the_neutral_cut_face_and_stays_see_through() {
        use crate::screenshot::{headless_device, render_image};
        use crate::view3d::scene::test_data::box_display;
        use crate::view3d::widget::ViewInput;
        let Ok((device, queue)) = headless_device() else {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1)"
            );
            return;
        };
        let part = PartDisplay::new(std::sync::Arc::new(box_display()));
        let shown = ViewInput {
            part: Some((PartId(1), &part)),
            symbols: &[],
            dark: false,
            message: None,
        };
        let draw = |style: DisplayStyle, section: bool| {
            let mut v = ViewState::new();
            v.style = style;
            if section {
                v.set_section_from_text("z", part.bounding_box()).unwrap();
            }
            render_image(&mut v, &shown, &device, &queue, [320, 240]).unwrap()
        };
        let wire = draw(DisplayStyle::Wireframe, false);
        let wire_cut = draw(DisplayStyle::Wireframe, true);
        let shaded_cut = draw(DisplayStyle::Shaded, true);
        assert_eq!(cap_pixels(&wire), 0, "no section: no cut face");
        let cap = cap_pixels(&wire_cut);
        assert!(cap > 500, "the neutral cut face is drawn: {cap} pixels");
        // The same cut face as the shaded part has (within the edge lines drawn over it).
        let shaded = cap_pixels(&shaded_cut);
        assert!(
            cap * 10 >= shaded * 8,
            "wireframe cut face {cap} against shaded {shaded}"
        );
        // Seen from the front the wireframe is still see-through: the outer walls that stay
        // are not filled (only the neutral cut face and the edge lines are drawn).
        let empty = render_image(
            &mut ViewState::new(),
            &ViewInput {
                part: None,
                symbols: &[],
                dark: false,
                message: None,
            },
            &device,
            &queue,
            [320, 240],
        )
        .unwrap();
        let walls = |image: &crate::screenshot::Image| {
            covered_pixels(image, &empty) - cap_pixels(image) - dark_pixels(image)
        };
        assert!(
            walls(&wire_cut) * 10 < walls(&shaded_cut),
            "{} against {}",
            walls(&wire_cut),
            walls(&shaded_cut)
        );
    }

    #[test]
    fn mesh_style_with_a_section_draws_mesh_lines_on_the_cut_face() {
        use crate::screenshot::headless_device;
        use crate::view3d::scene::test_data::two_tets;
        use crate::view3d::widget::ViewInput;
        let Ok((device, queue)) = headless_device() else {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1)"
            );
            return;
        };
        let mesh = std::sync::Arc::new(two_tets());
        let input = ViewInput {
            part: None,
            symbols: &[],
            dark: false,
            message: None,
        };
        let mut v = ViewState::new();
        v.style = DisplayStyle::Mesh;
        v.set_results(Some(ResultsView {
            displacement: vec![[0.0; 3]; mesh.nodes.len()],
            values: mesh.nodes.iter().map(|p| p[2]).collect(),
            mesh: std::sync::Arc::clone(&mesh),
            range: [0.0, 10.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        }));
        // Cut at z = 2 and look straight down at the cut face.
        v.set_section_from_text("z=2", None).unwrap();
        v.section.flip = false;
        let mut renderer = render::Renderer::new(&device);
        v.prepare(&device, &mut renderer, &input, 4.0 / 3.0);
        v.show_view(StandardView::Top);
        let uniforms = v.prepare(&device, &mut renderer, &input, 4.0 / 3.0);
        let picture = |renderer: &mut render::Renderer| {
            renderer.draw(&device, &queue, [320, 240], &uniforms);
            let (rgba, width, height) = renderer.read_pixels(&device, &queue).unwrap();
            crate::screenshot::Image {
                width,
                height,
                rgba,
            }
        };
        let with_lines = dark_pixels(&picture(&mut renderer));
        renderer.set_cut_lines(&device, &[]);
        let without = dark_pixels(&picture(&mut renderer));
        assert!(
            with_lines > without + 30,
            "lines on the cut face: {with_lines} dark pixels against {without}"
        );
    }

    #[test]
    fn the_drawn_scale_follows_the_deformed_shape_and_the_animation() {
        use super::animation::scale_factor;
        let mut view = ViewState::new();
        view.deform_scale = 200.0;
        assert_eq!(view.drawn_scale(), None);
        assert!(!view.shows_deformation());
        view.show_deformed = true;
        assert_eq!(view.drawn_scale(), Some(200.0));
        // The animation scales the shown scale between rest and full, deformed shape on or off.
        for shown in [true, false] {
            view.show_deformed = shown;
            view.animate = true;
            assert!(view.shows_deformation());
            view.animation_phase = 0.0;
            assert_eq!(view.drawn_scale(), Some(0.0));
            view.animation_phase = 0.5;
            assert_eq!(view.drawn_scale(), Some(200.0));
            view.animation_phase = 0.25;
            assert_eq!(view.drawn_scale(), Some(200.0 * scale_factor(0.25)));
        }
        view.animate = false;
        view.show_deformed = false;
        assert_eq!(view.drawn_scale(), None);
    }
}
