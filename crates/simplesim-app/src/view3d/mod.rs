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
pub mod slice;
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
pub use slice::{Axis, SectionPlane};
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
    /// A left click while the Measure tool is open: the face, edge or corner under the
    /// cursor, or `None` for empty space.
    MeasureClick {
        /// The part that was clicked.
        part: PartId,
        /// What was picked.
        pick: Option<simplesim_mesh::Pick>,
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
    /// Section view on? (Per session; not saved with the project.)
    pub section_on: bool,
    /// The section plane. Only used while `section_on`.
    pub section: SectionPlane,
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
    /// What the Measure tool draws over the view (edges, corners, picks), while it is open.
    pub measure: Option<crate::measure::overlay::Overlay>,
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
            section_on: false,
            section: SectionPlane {
                axis: Axis::Z,
                offset: 0.0,
                flip: false,
            },
            selected_faces: BTreeSet::new(),
            hover_face: None,
            menu_face: None,
            hidden_faces: BTreeSet::new(),
            measure: None,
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
        self.measure = None;
        self.set_results(None);
        self.show_deformed = false;
        self.section_on = false;
        self.gpu.bounds = None;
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
}
