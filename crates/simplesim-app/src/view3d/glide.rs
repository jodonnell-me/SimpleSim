//! Smooth view changes: the camera glides to a new view in about 0.3 s instead of jumping
//! (view cube, Ctrl+1 to Ctrl+7, F, the Isometric button, hot spot "fly to").
//!
//! How a change is made:
//! 1. [`CameraGlide::begin`] is called just before the camera is changed: it remembers the
//!    camera as it is shown now (the start of the glide).
//! 2. The camera is set to where it should end (turned; the fit comes later).
//! 3. [`CameraGlide::hold`] (when gliding) keeps that end aside and puts the shown camera
//!    back, so whatever else is drawn this frame (view cube, pins) still matches the
//!    picture; [`CameraGlide::release`] brings the end back just before the view is drawn.
//! 4. After the fit, [`CameraGlide::start`] swaps the end camera for the start one and
//!    remembers the end; [`CameraGlide::advance`] then moves the shown camera along each
//!    frame.
//!
//! The turn: when both ends keep Z up on the screen (the screen-right axis level, as every
//! standard view, every cube pick and every orbit does — see [`Camera::orbit`]), the turn
//! is split into a turn about the world Z axis and a tilt about the level screen-right
//! axis, and each is interpolated on its own the short way round. The right axis then stays
//! level all the way, so the horizon never rolls. Otherwise the two orientations are joined
//! by spherical linear interpolation (slerp) along the shorter of the two great arcs (Shoemake,
//! "Animating rotation with quaternion curves", SIGGRAPH 1985; the sign of one quaternion is
//! flipped when their dot product is negative, as `glam::Quat::slerp` does).
//! The target moves in a straight line and the zoom (visible height) changes by the same
//! factor each moment (geometric interpolation), both with the same ease-in-out
//! ("smoothstep" 3s² − 2s³) as the turn, so the glide starts and ends gently.

use glam::{Quat, Vec3};

use super::Camera;

/// How long a glide takes (seconds).
pub const GLIDE_SECONDS: f64 = 0.3;

/// How far (length of the z component of the unit screen-right axis) the screen-right axis
/// may lean out of level for a view to still count as "Z up". Orbiting keeps it below 1e-4.
const LEVEL_TOLERANCE: f32 = 1e-3;

/// One glide from one camera to another.
#[derive(Debug, Clone, Copy)]
struct Glide {
    from: Camera,
    to: Camera,
    /// The time the glide started (seconds, the window's clock).
    start: f64,
}

/// The glide state of one camera: a start remembered for a change about to be made, and
/// the glide under way, if any.
#[derive(Debug, Clone, Copy, Default)]
pub struct CameraGlide {
    /// The camera as shown when the change began (the start of the glide).
    pending: Option<Camera>,
    /// The end of the change, kept aside until the view is drawn (see [`CameraGlide::hold`]).
    held: Option<Camera>,
    active: Option<Glide>,
}

impl CameraGlide {
    /// Call just before an animated change to `camera`: remembers the camera as it is shown
    /// now as the start of the glide. A glide under way is ended at its end first, so a
    /// second change (F during a cube turn) builds on where the first one was going.
    pub fn begin(&mut self, camera: &mut Camera) {
        let shown = *camera;
        if let Some(end) = self.held.take() {
            *camera = end;
        } else if let Some(glide) = self.active.take() {
            *camera = glide.to;
        }
        self.pending.get_or_insert(shown);
    }

    /// Call right after the change when it will glide (`smooth`): keeps the changed camera
    /// aside and shows the camera as it was until [`CameraGlide::release`]. Does nothing
    /// when `smooth` is off (the change shows at once).
    pub fn hold(&mut self, camera: &mut Camera, smooth: bool) {
        if let (true, Some(shown)) = (smooth, self.pending) {
            self.held = Some(*camera);
            *camera = shown;
        }
    }

    /// Brings back a change kept aside by [`CameraGlide::hold`] (just before the fit and
    /// the drawing of the view).
    pub fn release(&mut self, camera: &mut Camera) {
        if let Some(end) = self.held.take() {
            *camera = end;
        }
    }

    /// Stops at once: the camera stays where it is shown now (a click or drag in the view).
    /// A change asked for but not yet drawn is not lost: it then shows at once.
    pub fn stop(&mut self, camera: &mut Camera) {
        self.release(camera);
        self.pending = None;
        self.active = None;
    }

    /// True while a glide is under way (the camera moves by itself).
    pub fn gliding(&self) -> bool {
        self.active.is_some()
    }

    /// The camera holds where the change ends: starts the glide there at time `now`
    /// (seconds) and puts the shown camera back at the start. With `smooth` off (or when
    /// nothing moved) the camera simply stays at the end: it jumped.
    pub fn start(&mut self, camera: &mut Camera, now: f64, smooth: bool) {
        let Some(from) = self.pending.take() else {
            return;
        };
        if smooth && !same(&from, camera) {
            self.active = Some(Glide {
                from,
                to: *camera,
                start: now,
            });
            *camera = from;
        }
    }

    /// Moves the shown camera along the glide for time `now` (seconds). Returns true while
    /// the glide goes on (the window should draw again); at its end the camera is exactly
    /// the end camera.
    pub fn advance(&mut self, camera: &mut Camera, now: f64) -> bool {
        let Some(glide) = self.active else {
            return false;
        };
        let elapsed = now - glide.start;
        // (A nanosecond of slack so that start + 0.3 s counts as the end despite rounding.)
        if elapsed >= GLIDE_SECONDS - 1e-9 {
            *camera = glide.to;
            self.active = None;
            false
        } else {
            let t = (elapsed / GLIDE_SECONDS).max(0.0);
            *camera = between(&glide.from, &glide.to, t as f32);
            true
        }
    }
}

/// True when two cameras are the same.
fn same(a: &Camera, b: &Camera) -> bool {
    a.target == b.target && a.rot == b.rot && a.half_height == b.half_height && a.radius == b.radius
}

/// Ease in and out: 0 at 0, 1 at 1, flat at both ends ("smoothstep", 3s² − 2s³).
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The camera a fraction `t` (0 to 1, before easing) of the way from `a` to `b`.
pub fn between(a: &Camera, b: &Camera, t: f32) -> Camera {
    let s = ease(t);
    let half_height = if a.half_height > 0.0 && b.half_height > 0.0 {
        a.half_height * (b.half_height / a.half_height).powf(s)
    } else {
        a.half_height + (b.half_height - a.half_height) * s
    };
    Camera {
        target: a.target.lerp(b.target, s),
        rot: turn_between(a.rot, b.rot, s),
        half_height,
        radius: a.radius + (b.radius - a.radius) * s,
    }
}

/// The orientation a fraction `s` (0 to 1) of the way from `a` to `b`: turn-and-tilt when
/// both keep Z up (no roll), the short-way slerp otherwise.
pub fn turn_between(a: Quat, b: Quat, s: f32) -> Quat {
    match (turn_and_tilt(a), turn_and_tilt(b)) {
        (Some((yaw_a, tilt_a)), Some((yaw_b, tilt_b))) => {
            let yaw = yaw_a + short_angle(yaw_b - yaw_a) * s;
            let tilt = tilt_a + (tilt_b - tilt_a) * s;
            from_turn_and_tilt(yaw, tilt)
        }
        _ => {
            // The short way: q and -q are the same orientation; take the nearer one.
            let b = if a.dot(b) < 0.0 { -b } else { b };
            a.slerp(b, s).normalize()
        }
    }
}

/// `rot` written as a turn about world Z (yaw) and then a tilt about the turned screen-right
/// axis: rot = Rz(yaw) · Rx(tilt), with the tilt from 0 (looking straight down, the
/// identity) to π (looking straight up). `None` when `rot` does not keep Z up (the
/// screen-right axis is not level, or the screen is upside down).
fn turn_and_tilt(rot: Quat) -> Option<(f32, f32)> {
    let right = rot * Vec3::X;
    let up = rot * Vec3::Y;
    if right.z.abs() > LEVEL_TOLERANCE || up.z < -LEVEL_TOLERANCE {
        return None;
    }
    let yaw = right.y.atan2(right.x);
    // Undo the turn: what is left is a tilt about X, which takes screen up from +Y towards
    // +Z.
    let up_local = Quat::from_rotation_z(-yaw) * up;
    let tilt = up_local.z.atan2(up_local.y);
    Some((yaw, tilt_in_range(tilt)))
}

/// Puts a tilt from `atan2` (−π to π) into 0 to π. A slightly negative tilt is float noise
/// on a view that is nearly straight down (0) or straight up (π): it goes to the nearer end,
/// so a view from below never becomes a view from above.
fn tilt_in_range(tilt: f32) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    if tilt >= 0.0 {
        tilt.min(PI)
    } else if tilt < -FRAC_PI_2 {
        PI
    } else {
        0.0
    }
}

fn from_turn_and_tilt(yaw: f32, tilt: f32) -> Quat {
    (Quat::from_rotation_z(yaw) * Quat::from_rotation_x(tilt)).normalize()
}

/// The same angle in (−π, π]: the short way round.
fn short_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let a = a.rem_euclid(TAU);
    if a > PI { a - TAU } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view3d::StandardView;

    fn looking(view: StandardView) -> Camera {
        let mut c = Camera::default();
        c.set_view(view);
        c
    }

    /// Angle between two orientations (radians).
    fn angle(a: Quat, b: Quat) -> f32 {
        2.0 * a.dot(b).abs().min(1.0).acos()
    }

    #[test]
    fn turn_and_tilt_rebuilds_every_z_up_view() {
        for view in StandardView::SHORTCUT_ORDER {
            let rot = looking(view).rot;
            let (yaw, tilt) = turn_and_tilt(rot).unwrap_or_else(|| panic!("{view:?}"));
            assert!(angle(from_turn_and_tilt(yaw, tilt), rot) < 1e-3, "{view:?}");
        }
        // A rolled view is not "Z up".
        let rolled = Quat::from_rotation_y(0.5) * looking(StandardView::Front).rot;
        assert!(turn_and_tilt(rolled).is_none());
    }

    #[test]
    fn a_bottom_view_with_float_noise_stays_a_view_from_below() {
        // A tiny tilt either way about the screen-right axis gives up_local ≈ (0, −1, ∓ε):
        // atan2 is then just below −π or just below π; both must read as π (from below),
        // never as 0 (from above).
        let bottom = looking(StandardView::Bottom).rot;
        for eps in [1e-4_f32, -1e-4, 1e-6, -1e-6] {
            let rot = (bottom * Quat::from_rotation_x(eps)).normalize();
            let (_, tilt) = turn_and_tilt(rot).unwrap_or_else(|| panic!("{eps}"));
            assert!(
                (tilt - std::f32::consts::PI).abs() < 1e-3,
                "{eps}: tilt {tilt}"
            );
            // A glide from it to the front view never passes over the top.
            let front = looking(StandardView::Front).rot;
            for i in 0..=10 {
                let r = turn_between(rot, front, i as f32 / 10.0);
                assert!((r * Vec3::Z).z < 1e-3, "{eps}: looks from above at {i}");
            }
        }
        // And a top view with noise stays a view from above.
        let top = looking(StandardView::Top).rot;
        for eps in [1e-4_f32, -1e-4] {
            let rot = (top * Quat::from_rotation_x(eps)).normalize();
            let (_, tilt) = turn_and_tilt(rot).unwrap_or_else(|| panic!("{eps}"));
            assert!(tilt.abs() < 1e-3, "{eps}: tilt {tilt}");
        }
        assert_eq!(tilt_in_range(-3.1), std::f32::consts::PI);
        assert_eq!(tilt_in_range(-0.1), 0.0);
        assert_eq!(tilt_in_range(1.0), 1.0);
    }

    #[test]
    fn z_up_glides_never_roll_the_horizon() {
        // Every pair of standard views and cube-like corner views: the screen-right axis
        // stays level and the screen never turns upside down at any moment.
        let mut ends: Vec<Quat> = StandardView::SHORTCUT_ORDER
            .iter()
            .map(|v| looking(*v).rot)
            .collect();
        let mut corner = Camera::default();
        corner.look_along(Vec3::new(-1.0, 1.0, -1.0), Vec3::Z);
        ends.push(corner.rot);
        for a in &ends {
            for b in &ends {
                for i in 0..=20 {
                    let r = turn_between(*a, *b, i as f32 / 20.0);
                    let (right, up) = (r * Vec3::X, r * Vec3::Y);
                    assert!(right.z.abs() < 1e-4, "rolled: {right:?}");
                    assert!(up.z > -1e-4, "upside down: {up:?}");
                }
            }
        }
    }

    #[test]
    fn the_turn_takes_the_short_way_round() {
        // Front (looking along +Y) to Right (looking along -X) is a quarter turn about Z;
        // half way is 45 degrees, not 135.
        let front = looking(StandardView::Front).rot;
        let right = looking(StandardView::Right).rot;
        let mid = turn_between(front, right, 0.5);
        assert!((angle(front, mid) - std::f32::consts::FRAC_PI_4).abs() < 1e-3);
        assert!((angle(mid, right) - std::f32::consts::FRAC_PI_4).abs() < 1e-3);
        // Also when the stored quaternion has the other sign.
        let mid = turn_between(front, -right, 0.5);
        assert!((angle(front, mid) - std::f32::consts::FRAC_PI_4).abs() < 1e-3);
        // A turn that does not keep Z up (rolled end): slerp, also the short way.
        // (Right looks along -X with screen right = +Y; a roll about X tilts screen right.)
        let rolled = Quat::from_rotation_x(0.4) * right;
        assert!(turn_and_tilt(rolled).is_none());
        let total = angle(front, rolled);
        assert!(total < std::f32::consts::PI);
        let mid = turn_between(front, -rolled, 0.5);
        assert!((angle(front, mid) - total * 0.5).abs() < 1e-3);
        assert!((angle(mid, rolled) - total * 0.5).abs() < 1e-3);
    }

    #[test]
    fn yaw_wraps_the_short_way() {
        assert!(
            (short_angle(1.5 * std::f32::consts::PI) + 0.5 * std::f32::consts::PI).abs() < 1e-5
        );
        assert!(
            (short_angle(-1.5 * std::f32::consts::PI) - 0.5 * std::f32::consts::PI).abs() < 1e-5
        );
        assert!((short_angle(0.25) - 0.25).abs() < 1e-6);
    }

    fn two_cameras() -> (Camera, Camera) {
        let mut a = looking(StandardView::Front);
        a.fit(Vec3::ZERO, 10.0, 1.5);
        let mut b = looking(StandardView::Top);
        b.fit(Vec3::new(5.0, 0.0, 2.0), 40.0, 1.5);
        (a, b)
    }

    #[test]
    fn a_glide_is_in_between_half_way_and_at_the_end_after_0_3_s() {
        let (a, b) = two_cameras();
        let mut glide = CameraGlide::default();
        let mut camera = a;
        glide.begin(&mut camera);
        camera = b;
        glide.start(&mut camera, 10.0, true);
        assert!(same(&camera, &a), "starts where it was");
        assert!(glide.advance(&mut camera, 10.0));
        assert!(same(&camera, &a));
        assert!(glide.advance(&mut camera, 10.15));
        let total = angle(a.rot, b.rot);
        let done = angle(a.rot, camera.rot);
        assert!(
            done > 0.2 * total && done < 0.8 * total,
            "{done} of {total}"
        );
        assert!(camera.half_height > a.half_height && camera.half_height < b.half_height);
        assert!(camera.target.x > 0.0 && camera.target.x < 5.0);
        assert!(!glide.advance(&mut camera, 10.3));
        assert!(same(&camera, &b), "ends exactly at the end");
        assert!(!glide.gliding());
        // Later frames leave it alone.
        assert!(!glide.advance(&mut camera, 11.0));
        assert!(same(&camera, &b));
    }

    #[test]
    fn with_smooth_off_the_camera_jumps() {
        let (a, b) = two_cameras();
        let mut glide = CameraGlide::default();
        let mut camera = a;
        glide.begin(&mut camera);
        camera = b;
        glide.start(&mut camera, 0.0, false);
        assert!(same(&camera, &b));
        assert!(!glide.advance(&mut camera, 0.0));
        assert!(same(&camera, &b));
        assert!(!glide.gliding());
    }

    #[test]
    fn stop_leaves_the_camera_where_it_is_shown() {
        let (a, b) = two_cameras();
        let mut glide = CameraGlide::default();
        let mut camera = a;
        glide.begin(&mut camera);
        camera = b;
        glide.start(&mut camera, 0.0, true);
        glide.advance(&mut camera, 0.1);
        let shown = camera;
        glide.stop(&mut camera);
        assert!(!glide.advance(&mut camera, 0.5));
        assert!(same(&camera, &shown));
    }

    #[test]
    fn a_held_change_shows_the_old_camera_until_released() {
        let (a, b) = two_cameras();
        let mut glide = CameraGlide::default();
        let mut camera = a;
        glide.begin(&mut camera);
        camera = b;
        glide.hold(&mut camera, true);
        assert!(same(&camera, &a), "still shows the start");
        glide.release(&mut camera);
        assert!(same(&camera, &b));
        glide.start(&mut camera, 0.0, true);
        assert!(same(&camera, &a));
        assert!(glide.gliding());
        // Smooth off: nothing is held.
        let mut glide = CameraGlide::default();
        let mut camera = a;
        glide.begin(&mut camera);
        camera = b;
        glide.hold(&mut camera, false);
        assert!(same(&camera, &b));
        // A stop before the view is drawn shows the change at once.
        let mut glide = CameraGlide::default();
        let mut camera = a;
        glide.begin(&mut camera);
        camera = b;
        glide.hold(&mut camera, true);
        glide.stop(&mut camera);
        assert!(same(&camera, &b));
        glide.start(&mut camera, 0.0, true);
        assert!(!glide.gliding());
    }

    #[test]
    fn a_second_change_during_a_glide_starts_from_where_it_is_shown() {
        let (a, b) = two_cameras();
        let mut glide = CameraGlide::default();
        let mut camera = a;
        glide.begin(&mut camera);
        camera = b;
        glide.start(&mut camera, 0.0, true);
        glide.advance(&mut camera, 0.1);
        let shown = camera;
        // The second change sees the end of the first (to build on it) ...
        glide.begin(&mut camera);
        assert!(same(&camera, &b));
        let c = looking(StandardView::Right);
        camera = c;
        // ... but glides from where the camera was shown.
        glide.start(&mut camera, 0.1, true);
        assert!(same(&camera, &shown));
        glide.advance(&mut camera, 0.4);
        assert!(same(&camera, &c));
    }

    #[test]
    fn the_ends_of_between_are_the_two_cameras() {
        let (a, b) = two_cameras();
        let start = between(&a, &b, 0.0);
        let end = between(&a, &b, 1.0);
        assert!(angle(start.rot, a.rot) < 1e-4 && (start.target - a.target).length() < 1e-4);
        assert!((start.half_height - a.half_height).abs() < 1e-3);
        assert!(angle(end.rot, b.rot) < 1e-3 && (end.target - b.target).length() < 1e-4);
        assert!((end.half_height - b.half_height).abs() < 1e-3);
    }
}
