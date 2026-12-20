//! The corner cube: a small view cube always shown in the top right corner of the 3D view
//! (`docs/UI.md`, "Keys and mouse"). It turns with the model like the popup cube, a click
//! on a face, edge or corner turns the view to it, and dragging it with the left button
//! turns the model live (Z stays up). The drawing, hit test and drag are the popup's
//! ([`crate::view_cube::interact`]).
//!
//! Panels that open in the top right corner take priority: while the Section panel or the
//! Iso / clip panel is open the corner cube is not drawn and takes no clicks. It is not
//! drawn in the flat view of a 2D study either, which does not turn.

use egui::{Area, Context, Id, Rect, Vec2, vec2};

use crate::app::SimpleSimApp;
use crate::view_cube::{interact, view_rotation};

/// Size of the cube's drawing area (points).
pub const SIZE: f32 = 92.0;
/// Half the cube's edge on screen (points). A corner reaches `HALF * sqrt(3)` from the
/// centre, which must fit in half of [`SIZE`].
pub const HALF: f32 = 26.0;
/// Distance from the corner of the view (points).
pub const MARGIN: f32 = 10.0;

/// Where the cube is drawn in a view occupying `area`.
pub fn rect(area: Rect) -> Rect {
    Rect::from_min_size(
        area.right_top() + vec2(-MARGIN - SIZE, MARGIN),
        Vec2::splat(SIZE),
    )
}

/// Whether another panel in the top right corner (or a flat 2D view) keeps the corner cube
/// away.
pub fn hidden(app: &SimpleSimApp) -> bool {
    hidden_for(&app.view)
}

/// [`hidden`] for a view.
pub fn hidden_for(view: &crate::view3d::ViewState) -> bool {
    view.section_on || view.iso_open || view.flat
}

/// Draws the cube and handles its clicks and drags. Returns the rectangle it was drawn in,
/// or `None` while it is hidden.
pub fn show(app: &mut SimpleSimApp, ctx: &Context, area: Rect) -> Option<Rect> {
    if hidden(app) {
        return None;
    }
    let dark = app.settings.dark;
    let flat = app.view.flat;
    let camera = &mut app.view.camera;
    let shown = Area::new(Id::NULL.with("corner view cube"))
        .order(super::VIEW_OVERLAY_ORDER)
        .fixed_pos(rect(area).min)
        .show(ctx, |ui| {
            let (rect, response, event) = interact(ui, Vec2::splat(SIZE), HALF, camera, flat, dark);
            let hint = match event.hovered {
                Some(pick) => format!("{} (click to look at it, drag to turn)", pick.label()),
                None => "View cube: drag to turn the model".to_owned(),
            };
            response.on_hover_text(hint);
            (rect, event)
        });
    let (rect, event) = shown.inner;
    if event.pressed {
        app.view.stop_glide();
    }
    if let Some(pick) = event.clicked {
        // Turn to the place and zoom to fit, gliding when "Smooth view changes" is on.
        app.view.look_from(view_rotation(pick.direction()));
        app.status_note = format!("View: {}", pick.label());
    }
    Some(rect)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::settings::UiSettings;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, pos2};

    const AREA: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 700.0));

    fn frame(
        ctx: &Context,
        app: &mut SimpleSimApp,
        time: &mut f64,
        events: Vec<Event>,
    ) -> Option<Rect> {
        *time += 0.05;
        let input = RawInput {
            screen_rect: Some(AREA),
            time: Some(*time),
            events,
            ..Default::default()
        };
        let mut shown = None;
        let mut out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            shown = show(app, &ctx, AREA);
        });
        out.textures_delta.clear();
        shown
    }

    fn click(ctx: &Context, app: &mut SimpleSimApp, time: &mut f64, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(ctx, app, time, vec![Event::PointerMoved(at)]);
        frame(ctx, app, time, vec![button(true)]);
        frame(ctx, app, time, vec![button(false)]);
        frame(ctx, app, time, vec![]);
    }

    #[test]
    fn the_cube_is_in_the_top_right_corner() {
        let r = rect(AREA);
        assert_eq!(r.right_top(), pos2(900.0 - MARGIN, MARGIN));
        assert_eq!(r.size(), Vec2::splat(SIZE));
    }

    #[test]
    fn a_click_on_the_corner_cube_turns_the_view_and_a_drag_turns_the_model() {
        let ctx = Context::default();
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let mut time = 0.0;
        for _ in 0..3 {
            frame(&ctx, &mut app, &mut time, vec![]);
        }
        let centre = rect(AREA).center();
        let rot0 = app.view.camera.rot;
        // A place off the middle (the middle of the isometric view is a corner that already
        // faces us).
        let offset = vec2(0.0, 24.0);
        let want = crate::view_cube::pick_at(rot0, offset, HALF).unwrap();
        click(&ctx, &mut app, &mut time, centre + offset);
        assert_eq!(app.status_note, format!("View: {}", want.label()));
        let expected = view_rotation(want.direction());
        assert!(app.view.camera.rot.dot(expected).abs() > 0.9999);
        assert!(app.view.camera.rot.dot(rot0).abs() < 0.9999);
        // A drag: the model turns, nothing is picked.
        app.status_note.clear();
        let before = app.view.camera.rot;
        let down = Event::PointerButton {
            pos: centre,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, &mut time, vec![Event::PointerMoved(centre)]);
        frame(&ctx, &mut app, &mut time, vec![down]);
        let mut at = centre;
        for _ in 0..4 {
            at += vec2(-14.0, 6.0);
            frame(&ctx, &mut app, &mut time, vec![Event::PointerMoved(at)]);
        }
        assert!(app.view.camera.rot.dot(before).abs() < 0.9999);
        assert!(app.status_note.is_empty(), "a drag picked a place");
        let right = app.view.camera.rot * glam::Vec3::X;
        assert!(right.z.abs() < 1e-5, "the drag rolled the view");
    }

    #[test]
    fn pressing_or_dragging_the_cube_stops_a_glide_where_it_is() {
        let ctx = Context::default();
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let mut time = 0.0;
        for _ in 0..3 {
            frame(&ctx, &mut app, &mut time, vec![]);
        }
        let bounds = Some((glam::Vec3::ZERO, 20.0));
        // A glide to the bottom view under way (the view is drawn by hand here).
        app.view.set_motion(true, time);
        app.view.update_camera(bounds, 1.3);
        app.view.show_view(crate::view3d::StandardView::Bottom);
        app.view.update_camera(bounds, 1.3);
        app.view.set_motion(true, time + 0.1);
        app.view.update_camera(bounds, 1.3);
        assert!(app.view.gliding());
        let centre = rect(AREA).center();
        let down = Event::PointerButton {
            pos: centre,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, &mut time, vec![Event::PointerMoved(centre)]);
        frame(&ctx, &mut app, &mut time, vec![down]);
        assert!(!app.view.gliding(), "the press did not stop the glide");
        frame(
            &ctx,
            &mut app,
            &mut time,
            vec![Event::PointerMoved(centre + vec2(-15.0, 4.0))],
        );
        let dragged = app.view.camera;
        app.view.set_motion(true, time + 1.0);
        app.view.update_camera(bounds, 1.3);
        assert_eq!(
            app.view.camera.rot, dragged.rot,
            "the glide took over again"
        );
    }

    #[test]
    fn panels_in_the_top_right_corner_hide_the_cube_and_it_comes_back() {
        let ctx = Context::default();
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let mut time = 0.0;
        for _ in 0..3 {
            assert!(frame(&ctx, &mut app, &mut time, vec![]).is_some());
        }
        let centre = rect(AREA).center();
        app.status_note.clear();
        for panel in ["section", "iso"] {
            match panel {
                "section" => app.view.set_section_on(true),
                _ => app.view.iso_open = true,
            }
            assert!(hidden(&app));
            assert!(
                frame(&ctx, &mut app, &mut time, vec![]).is_none(),
                "{panel}"
            );
            // A click in its place changes nothing.
            let rot = app.view.camera.rot;
            click(&ctx, &mut app, &mut time, centre);
            assert_eq!(app.view.camera.rot, rot, "{panel}");
            assert!(app.status_note.is_empty());
            match panel {
                "section" => app.view.set_section_on(false),
                _ => app.view.iso_open = false,
            }
            assert!(
                frame(&ctx, &mut app, &mut time, vec![]).is_some(),
                "back after {panel}"
            );
        }
        // Not drawn in the flat view of a 2D study.
        app.view.flat = true;
        assert!(frame(&ctx, &mut app, &mut time, vec![]).is_none());
    }

    /// The cube must be above the 3D view but below windows such as Help and Settings,
    /// and below the tour box.
    #[test]
    fn the_cube_is_below_windows_and_above_the_view() {
        let ctx = Context::default();
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let centre = rect(AREA).center();
        let mut at_centre = None;
        for pass in 0..3 {
            let input = RawInput {
                screen_rect: Some(AREA),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    ui.label("the 3D view");
                });
                let ctx = ui.ctx().clone();
                show(&mut app, &ctx, AREA);
                // Seen from above, before any window: the cube is the top layer.
                if pass == 0 {
                    at_centre = ctx.layer_id_at(centre);
                }
                egui::Window::new("Help")
                    .fixed_pos(centre - vec2(40.0, 40.0))
                    .fixed_size(vec2(200.0, 200.0))
                    .show(&ctx, |ui| {
                        ui.label("a page");
                    });
            });
            out.textures_delta.clear();
        }
        let cube = ctx
            .layer_id_at(centre)
            .expect("something is at the cube's place");
        // The window is on top of the cube now.
        assert_eq!(cube.order, egui::Order::Middle, "{cube:?}");
        assert!(crate::layout::VIEW_OVERLAY_ORDER < egui::Order::Middle);
        assert!(crate::layout::VIEW_OVERLAY_ORDER < egui::Order::Foreground);
        // Without the window the cube itself is what is there (not the view under it).
        let layer = at_centre.unwrap();
        assert_eq!(layer.order, crate::layout::VIEW_OVERLAY_ORDER);
        assert_ne!(layer.id, egui::Id::NULL, "the cube is its own layer");
    }
}
