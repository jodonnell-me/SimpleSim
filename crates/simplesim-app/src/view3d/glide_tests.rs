//! Smooth view changes on the whole view (#273): cube clicks and Ctrl+1 to Ctrl+7 end
//! fitted like F, the glide's timing, stopping it by hand, the setting off, Compare.

#![allow(clippy::unwrap_used)]

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2};
use glam::{Quat, Vec3};

use super::widget::{self, ViewInput};
use super::{Camera, StandardView, ViewState};
use crate::view_cube::{CubePick, view_rotation};

const CENTRE: Vec3 = Vec3::new(12.0, -4.0, 7.0);
const RADIUS: f32 = 30.0;
const ASPECT: f32 = 1.5;
const BOUNDS: Option<(Vec3, f32)> = Some((CENTRE, RADIUS));

/// Angle between two orientations (radians).
fn angle(a: Quat, b: Quat) -> f32 {
    2.0 * a.dot(b).abs().min(1.0).acos()
}

fn close(a: &Camera, b: &Camera) -> bool {
    angle(a.rot, b.rot) < 1e-4
        && (a.target - b.target).length() < 1e-4
        && (a.half_height - b.half_height).abs() < 1e-4 * b.half_height
        && (a.radius - b.radius).abs() < 1e-4
}

/// A view that has been drawn once (fitted from the front), with "Smooth view changes"
/// as given, at time 0.
fn view(smooth: bool) -> ViewState {
    let mut v = ViewState::new();
    v.camera.set_view(StandardView::Front);
    v.set_motion(smooth, 0.0);
    v.update_camera(BOUNDS, ASPECT);
    v
}

/// One frame at time `now`.
fn frame(v: &mut ViewState, now: f64) -> bool {
    v.set_motion(v.smooth, now);
    v.update_camera(BOUNDS, ASPECT)
}

/// The camera F gives after turning to `rot`.
fn turned_and_fitted(rot: Quat) -> Camera {
    let mut c = Camera {
        rot: rot.normalize(),
        ..Camera::default()
    };
    c.fit(CENTRE, RADIUS, ASPECT);
    c
}

#[test]
fn a_cube_click_ends_turned_to_the_place_and_fitted_like_f() {
    for pick in CubePick::all() {
        let rot = view_rotation(pick.direction());
        let mut v = view(true);
        // Zoomed and panned away first: the click fits the part again.
        v.camera.zoom(0.3, glam::Vec2::new(0.5, 0.2), ASPECT);
        v.look_from(rot);
        frame(&mut v, 0.0);
        frame(&mut v, 0.1);
        frame(&mut v, 0.3);
        assert!(!v.gliding(), "{}", pick.label());
        assert!(
            close(&v.camera, &turned_and_fitted(rot)),
            "{}",
            pick.label()
        );
        // The same as turning, then pressing F (with the setting off: one frame).
        let mut f = view(false);
        f.camera.rot = rot;
        f.glide_to_fit();
        frame(&mut f, 0.0);
        assert!(close(&v.camera, &f.camera), "{}", pick.label());
    }
}

#[test]
fn ctrl_1_to_7_end_fitted_from_the_standard_view() {
    for target in StandardView::SHORTCUT_ORDER {
        let mut v = view(true);
        v.camera.pan(glam::Vec2::new(40.0, -25.0), 600.0);
        v.show_view(target);
        frame(&mut v, 1.0);
        frame(&mut v, 1.4);
        let mut want = Camera::default();
        want.set_view(target);
        want.fit(CENTRE, RADIUS, ASPECT);
        assert!(close(&v.camera, &want), "{target:?}");
    }
}

#[test]
fn the_glide_is_in_between_at_0_15_s_and_there_at_0_3_s_the_short_way() {
    // Front to Right is a quarter turn about Z: half way it has turned less than the
    // whole quarter, and never the long way (three quarters) round.
    let mut v = view(true);
    let start = v.camera;
    v.show_view(StandardView::Right);
    // Until the view is drawn, everything else still sees the camera as shown.
    assert!(close(&v.camera, &start));
    assert!(frame(&mut v, 2.0), "the glide starts");
    assert!(close(&v.camera, &start), "it starts where it was");
    let mut end = Camera::default();
    end.set_view(StandardView::Right);
    end.fit(CENTRE, RADIUS, ASPECT);
    let total = angle(start.rot, end.rot);
    assert!((total - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
    let mut largest = 0.0_f32;
    for i in 1..30 {
        let t = 2.0 + 0.3 * i as f64 / 30.0;
        assert!(frame(&mut v, t), "still gliding at {t}");
        let done = angle(start.rot, v.camera.rot);
        assert!(done <= total + 1e-4, "went the long way: {done} at {t}");
        assert!(done + 1e-4 >= largest, "turned back at {t}");
        largest = done;
        // Never rolled: the screen-right axis stays level.
        assert!((v.camera.rot * Vec3::X).z.abs() < 1e-4);
    }
    // Half way in time it is clearly in between.
    let mut v = view(true);
    v.show_view(StandardView::Right);
    frame(&mut v, 2.0);
    frame(&mut v, 2.15);
    let done = angle(start.rot, v.camera.rot);
    assert!(
        done > 0.25 * total && done < 0.75 * total,
        "{done} of {total}"
    );
    assert!(v.gliding());
    // At 0.3 s (and after) it is there, and stays.
    assert!(!frame(&mut v, 2.3));
    assert!(close(&v.camera, &end));
    assert!(!frame(&mut v, 5.0));
    assert!(close(&v.camera, &end));
}

#[test]
fn with_the_setting_off_the_camera_jumps_in_one_frame() {
    let mut v = view(false);
    let rot = view_rotation(Vec3::new(1.0, 1.0, 1.0));
    v.look_from(rot);
    assert!(!frame(&mut v, 0.0));
    assert!(!v.gliding());
    assert!(close(&v.camera, &turned_and_fitted(rot)));
}

#[test]
fn a_hot_spot_fly_to_glides_to_the_spot() {
    let mut v = view(true);
    let start = v.camera;
    let spot = [20.0, 0.0, 10.0];
    v.glide_with(|c| crate::results::hot_spots::turn_to(c, spot, Some([1.0, 0.0, 0.0])));
    assert!(close(&v.camera, &start));
    frame(&mut v, 0.0);
    frame(&mut v, 0.15);
    assert!(v.gliding());
    frame(&mut v, 0.3);
    assert!((v.camera.target - Vec3::new(20.0, 0.0, 10.0)).length() < 1e-4);
    assert!((v.camera.back() - Vec3::X).length() < 1e-4);
}

#[test]
fn a_second_key_during_a_glide_builds_on_where_it_was_going() {
    // Ctrl+5 (top), then F half way: the view still ends at the top view, fitted.
    let mut v = view(true);
    v.show_view(StandardView::Top);
    frame(&mut v, 0.0);
    frame(&mut v, 0.1);
    v.glide_to_fit();
    frame(&mut v, 0.1);
    frame(&mut v, 0.5);
    let mut want = Camera::default();
    want.set_view(StandardView::Top);
    want.fit(CENTRE, RADIUS, ASPECT);
    assert!(close(&v.camera, &want));
}

/// Runs one frame of the 3D view widget (no graphics card: nothing is drawn, the mouse
/// still works) at time `now`.
fn widget_frame(ctx: &Context, v: &mut ViewState, now: f64, events: Vec<Event>) {
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(600.0, 400.0));
    v.set_motion(true, now);
    let input = RawInput {
        screen_rect: Some(area),
        time: Some(now),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        let view_input = ViewInput {
            part: None,
            symbols: &[],
            dark: false,
            message: None,
        };
        widget::show(v, ui, None, area, &view_input);
    });
    out.textures_delta.clear();
}

#[test]
fn a_drag_or_click_in_the_view_stops_the_glide_where_it_is() {
    for button in [
        PointerButton::Middle,
        PointerButton::Secondary,
        PointerButton::Primary,
    ] {
        let ctx = Context::default();
        let mut v = view(true);
        let at = Pos2::new(300.0, 200.0);
        widget_frame(&ctx, &mut v, 0.0, vec![Event::PointerMoved(at)]);
        v.show_view(StandardView::Top);
        // The widget draws nothing here, so the fit is done by hand.
        frame(&mut v, 0.0);
        frame(&mut v, 0.1);
        assert!(v.gliding());
        let press = Event::PointerButton {
            pos: at,
            button,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        widget_frame(&ctx, &mut v, 0.12, vec![press]);
        assert!(!v.gliding(), "{button:?} did not stop the glide");
        let shown = v.camera;
        // Nothing moves it on by itself afterwards.
        frame(&mut v, 0.5);
        assert!(close(&v.camera, &shown), "{button:?}");
        let mut end = Camera::default();
        end.set_view(StandardView::Top);
        end.fit(CENTRE, RADIUS, ASPECT);
        assert!(!close(&v.camera, &end), "{button:?}: jumped to the end");
    }
}

#[test]
fn hovering_the_view_does_not_stop_the_glide() {
    let ctx = Context::default();
    let mut v = view(true);
    v.show_view(StandardView::Top);
    frame(&mut v, 0.0);
    widget_frame(
        &ctx,
        &mut v,
        0.05,
        vec![Event::PointerMoved(pos2(100.0, 80.0))],
    );
    widget_frame(
        &ctx,
        &mut v,
        0.1,
        vec![Event::PointerMoved(pos2(140.0, 90.0))],
    );
    assert!(v.gliding());
}

#[test]
fn compare_panes_glide_together_and_a_hand_move_stops_them() {
    use crate::compare::camera::LinkedCameras;
    let mut start = Camera::default();
    start.set_view(StandardView::Front);
    start.fit(CENTRE, RADIUS, ASPECT);
    let mut cams = LinkedCameras::new(start);
    cams.shared_fitted = true;
    cams.show_view(StandardView::Top);
    cams.fit_shared(&[(CENTRE, RADIUS)], ASPECT);
    assert!(cams.advance_glide(0.0, true));
    assert!(close(&cams.shared, &start));
    assert!(cams.advance_glide(0.15, true));
    let half = angle(start.rot, cams.shared.rot);
    assert!(half > 0.2 && half < 1.4, "{half}");
    assert!(!cams.advance_glide(0.3, true));
    let mut end = Camera::default();
    end.set_view(StandardView::Top);
    end.fit(CENTRE, RADIUS, ASPECT);
    assert!(close(&cams.shared, &end));

    // A hand move in a pane mid-glide stops it there.
    let mut cams = LinkedCameras::new(start);
    cams.show_view(StandardView::Right);
    cams.fit_shared(&[(CENTRE, RADIUS)], ASPECT);
    cams.advance_glide(0.0, true);
    cams.advance_glide(0.1, true);
    let before = cams.shared;
    let mut after = before;
    after.orbit(glam::Vec2::new(5.0, 0.0));
    cams.moved(simplesim_core::StudyId(1), false, &before, &after);
    assert!(!cams.advance_glide(0.5, true));
    assert!(close(&cams.shared, &after));

    // The setting off: one frame.
    let mut cams = LinkedCameras::new(start);
    cams.show_view(StandardView::Top);
    cams.fit_shared(&[(CENTRE, RADIUS)], ASPECT);
    assert!(!cams.advance_glide(0.0, false));
    assert!(close(&cams.shared, &end));
}
