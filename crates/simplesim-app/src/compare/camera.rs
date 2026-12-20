//! Linked cameras for Compare: orbit, pan or zoom in any pane moves the others.
//!
//! * Every 3D pane (and a 2D pane drawn spun into 3D or as a slab) looks through one
//!   shared camera, so the panes always show the parts from the same place.
//! * A flat 2D pane stays face-on in its own frame (its own direction and centre), but
//!   shares the zoom: zooming any pane by a factor zooms every pane by that factor.

use std::collections::HashMap;

use glam::Vec3;
use simplesim_core::StudyId;

use crate::view3d::glide::CameraGlide;
use crate::view3d::{Camera, StandardView};

/// The cameras of the panes.
#[derive(Debug, Clone)]
pub struct LinkedCameras {
    /// The camera of every 3D pane.
    pub shared: Camera,
    /// True once the shared camera has been fitted to the 3D panes.
    pub shared_fitted: bool,
    /// The face-on camera of each flat 2D pane, by study.
    flat: HashMap<StudyId, Camera>,
    /// The shared camera's glide to a new view (F, Ctrl+1 to Ctrl+7): every 3D pane glides
    /// together. Flat 2D panes are fitted again at once.
    pub glide: CameraGlide,
}

impl LinkedCameras {
    /// Cameras that start looking like `start` (its direction is kept; the panes are
    /// fitted once they have results).
    pub fn new(start: Camera) -> Self {
        Self {
            shared: start,
            shared_fitted: false,
            flat: HashMap::new(),
            glide: CameraGlide::default(),
        }
    }

    /// The camera a pane draws with: its own for a flat 2D pane (the shared one until it
    /// has been fitted), the shared one otherwise.
    pub fn camera(&self, study: StudyId, flat: bool) -> Camera {
        if flat {
            self.flat.get(&study).copied().unwrap_or(self.shared)
        } else {
            self.shared
        }
    }

    /// True when the flat 2D pane of `study` has its own face-on camera.
    pub fn has_flat(&self, study: StudyId) -> bool {
        self.flat.contains_key(&study)
    }

    /// Forgets the face-on camera of every flat pane (they are fitted again).
    pub fn forget_flat(&mut self) {
        self.flat.clear();
    }

    /// The pane of `study` moved its camera from `before` to `after` (orbit, pan or zoom in
    /// that pane). A 3D pane's move becomes the shared camera; a flat pane keeps its own
    /// direction and centre. The zoom (the change of the visible height) is passed on to
    /// every other pane.
    /// A move by hand stops a glide of the shared camera at once.
    pub fn moved(&mut self, study: StudyId, flat: bool, before: &Camera, after: &Camera) {
        // `after` is where the hand moved the shown camera; the glide is dropped.
        let mut shown = self.shared;
        self.glide.stop(&mut shown);
        let zoom = if before.half_height > 0.0 && after.half_height.is_finite() {
            after.half_height / before.half_height
        } else {
            1.0
        };
        if flat {
            self.flat.insert(study, *after);
            self.shared.half_height *= zoom;
        } else {
            self.shared = *after;
        }
        for (id, camera) in &mut self.flat {
            if !(flat && *id == study) {
                camera.half_height *= zoom;
            }
        }
    }

    /// Fits the shared camera round every 3D pane's bounding sphere (centre, radius in
    /// mm) for panes of width / height `aspect`, keeping its direction.
    pub fn fit_shared(&mut self, spheres: &[(Vec3, f32)], aspect: f32) {
        if let Some((centre, radius)) = enclosing_sphere(spheres) {
            self.shared.fit(centre, radius, aspect);
            self.shared_fitted = true;
        }
    }

    /// Looks at a flat 2D pane face-on (`back` towards the viewer, `up` screen up) and fits
    /// its bounding sphere.
    pub fn fit_flat(
        &mut self,
        study: StudyId,
        (back, up): (Vec3, Vec3),
        (centre, radius): (Vec3, f32),
        aspect: f32,
    ) {
        let mut camera = Camera::default();
        camera.look_along(back, up);
        camera.fit(centre, radius, aspect);
        self.flat.insert(study, camera);
    }

    /// Ctrl+1 to Ctrl+7 in Compare: the 3D panes look from a standard view (flat panes
    /// stay face-on). The turn glides (see [`CompareState::show_view`]) when
    /// "Smooth view changes" is on.
    ///
    /// [`CompareState::show_view`]: super::CompareState::show_view
    pub fn show_view(&mut self, view: StandardView) {
        self.glide.begin(&mut self.shared);
        self.shared.set_view(view);
    }

    /// Remembers the shared camera as shown now as the start of a glide (F in Compare).
    pub fn begin_glide(&mut self) {
        self.glide.begin(&mut self.shared);
    }

    /// Starts or moves along the shared camera's glide at time `now` (seconds). Returns
    /// true while it glides (draw again).
    pub fn advance_glide(&mut self, now: f64, smooth: bool) -> bool {
        self.glide.start(&mut self.shared, now, smooth);
        self.glide.advance(&mut self.shared, now)
    }
}

/// True when two cameras are the same (to see whether a pane moved its camera).
pub fn same(a: &Camera, b: &Camera) -> bool {
    a.target == b.target && a.rot == b.rot && a.half_height == b.half_height && a.radius == b.radius
}

/// A sphere round all of `spheres` (centre, radius): centred on the middle of their
/// bounding box, just large enough to hold each one.
pub fn enclosing_sphere(spheres: &[(Vec3, f32)]) -> Option<(Vec3, f32)> {
    let first = spheres.first()?;
    let (mut lo, mut hi) = (first.0 - first.1, first.0 + first.1);
    for (c, r) in spheres {
        lo = lo.min(*c - *r);
        hi = hi.max(*c + *r);
    }
    let centre = (lo + hi) * 0.5;
    let radius = spheres
        .iter()
        .map(|(c, r)| c.distance(centre) + r)
        .fold(0.0_f32, f32::max);
    Some((centre, radius.max(1e-6)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use glam::Vec2;

    use super::*;

    const A: StudyId = StudyId(1);
    const B: StudyId = StudyId(2);
    const FLAT_C: StudyId = StudyId(3);
    const FLAT_D: StudyId = StudyId(4);

    fn linked() -> LinkedCameras {
        let mut cams = LinkedCameras::new(Camera::default());
        cams.fit_shared(&[(Vec3::new(0.0, 0.0, 30.0), 40.0)], 1.0);
        cams.fit_flat(
            FLAT_C,
            (Vec3::Y, Vec3::Z),
            (Vec3::new(5.0, 0.0, 30.0), 20.0),
            1.0,
        );
        cams.fit_flat(FLAT_D, (Vec3::X, Vec3::Z), (Vec3::ZERO, 10.0), 1.0);
        cams
    }

    #[test]
    fn orbit_pan_and_zoom_in_one_3d_pane_move_every_3d_pane() {
        let mut cams = linked();
        let before = cams.camera(A, false);
        let mut after = before;
        after.orbit(Vec2::new(40.0, -15.0));
        after.pan(Vec2::new(12.0, 3.0), 400.0);
        cams.moved(A, false, &before, &after);
        assert!(
            same(&cams.camera(B, false), &after),
            "pane B follows pane A"
        );
        assert!(same(&cams.camera(A, false), &after));
        // An orbit or pan in 3D leaves the flat panes alone.
        let flat_before = cams.camera(FLAT_C, true);
        assert_eq!(flat_before.rot, {
            let mut c = Camera::default();
            c.look_along(Vec3::Y, Vec3::Z);
            c.rot
        });
        // A zoom in 3D zooms the flat panes by the same factor, about their own centre.
        let before = cams.camera(B, false);
        let mut after = before;
        after.zoom(0.5, Vec2::ZERO, 1.0);
        cams.moved(B, false, &before, &after);
        let flat_after = cams.camera(FLAT_C, true);
        assert!((flat_after.half_height - 0.5 * flat_before.half_height).abs() < 1e-4);
        assert_eq!(flat_after.target, flat_before.target);
        assert_eq!(flat_after.rot, flat_before.rot);
    }

    #[test]
    fn a_flat_pane_keeps_its_own_frame_but_shares_the_zoom() {
        let mut cams = linked();
        let shared = cams.shared;
        let other = cams.camera(FLAT_D, true);
        let before = cams.camera(FLAT_C, true);
        // Pan: only this pane's centre moves.
        let mut after = before;
        after.pan(Vec2::new(30.0, 0.0), 400.0);
        cams.moved(FLAT_C, true, &before, &after);
        assert!(same(&cams.camera(FLAT_C, true), &after));
        assert!(
            same(&cams.shared, &shared),
            "a 2D pan does not move the 3D panes"
        );
        assert!(same(&cams.camera(FLAT_D, true), &other));
        // Zoom: every pane zooms by the same factor.
        let before = cams.camera(FLAT_C, true);
        let mut after = before;
        after.zoom(0.8, Vec2::ZERO, 1.0);
        cams.moved(FLAT_C, true, &before, &after);
        assert!((cams.shared.half_height - 0.8 * shared.half_height).abs() < 1e-3);
        assert_eq!(cams.shared.rot, shared.rot);
        let d = cams.camera(FLAT_D, true);
        assert!((d.half_height - 0.8 * other.half_height).abs() < 1e-4);
        assert_eq!(d.target, other.target);
        // A 2D pane with no camera of its own yet draws with the shared one.
        assert!(same(&cams.camera(StudyId(9), true), &cams.shared));
    }

    #[test]
    fn the_shared_fit_holds_every_3d_part() {
        let spheres = [
            (Vec3::new(0.0, 0.0, 0.0), 10.0),
            (Vec3::new(50.0, 0.0, 0.0), 5.0),
        ];
        let (centre, radius) = enclosing_sphere(&spheres).unwrap();
        for (c, r) in spheres {
            assert!(c.distance(centre) + r <= radius + 1e-4);
        }
        assert!((radius - 32.5).abs() < 1e-4, "{radius}");
        let mut cams = LinkedCameras::new(Camera::default());
        assert!(!cams.shared_fitted);
        cams.fit_shared(&spheres, 1.5);
        assert!(cams.shared_fitted);
        assert_eq!(cams.shared.target, centre);
    }
}
