//! The view cube: a small clickable cube that turns the camera to look at one of its 26
//! places, 6 faces, 12 edges or 8 corners (`docs/UI.md`, "Keys and mouse"). It opens with
//! **Space** at the cursor, or from the heads-up "View cube" button, and closes with Esc,
//! with a click outside it, or after a choice.
//!
//! The cube turns with the model, so it always shows which way the part is facing. The
//! hit test and the drawing use the same projection, so what is clicked is what is drawn.
//!
//! **Dragging the cube** (left button, both the popup and the corner cube of
//! [`crate::layout::corner_cube`]) turns the model live with [`Camera::orbit`], the same
//! turntable as a middle-drag in the main view: left and right turn about Z, up and down
//! tilt, and Z stays up. A click without movement (under egui's drag threshold) picks the
//! place under the pointer instead. All of it is in [`interact`].

use egui::{
    Area, Color32, Context, Frame, Id, Key, Modifiers, Order, Painter, Pos2, RichText, Sense,
    Shape, Stroke, Vec2, vec2,
};
use glam::{Mat3, Quat, Vec3};

use crate::view3d::Camera;

use crate::app::SimpleSimApp;

/// Half the cube's edge on screen (points).
pub const CUBE_HALF_PX: f32 = 56.0;
/// Size of the cube's drawing area (points).
const AREA: Vec2 = Vec2::new(200.0, 200.0);

/// One of the 26 places on the cube. Each component is -1, 0 or 1: one non-zero
/// component is a face, two an edge and three a corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CubePick {
    sign: [i8; 3],
}

/// Whether a pick is a face, an edge or a corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    /// One of the six flat sides.
    Face,
    /// One of the twelve lines where two sides meet.
    Edge,
    /// One of the eight points where three sides meet.
    Corner,
}

impl CubePick {
    /// All 26 picks: 6 faces, 12 edges and 8 corners.
    pub fn all() -> Vec<CubePick> {
        let mut out = Vec::with_capacity(26);
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    if x != 0 || y != 0 || z != 0 {
                        out.push(CubePick { sign: [x, y, z] });
                    }
                }
            }
        }
        out
    }

    /// Face, edge or corner.
    pub fn kind(self) -> PickKind {
        match self.sign.iter().filter(|s| **s != 0).count() {
            1 => PickKind::Face,
            2 => PickKind::Edge,
            _ => PickKind::Corner,
        }
    }

    /// Unit vector from the part towards the viewer when looking at this pick.
    pub fn direction(self) -> Vec3 {
        self.anchor().normalize()
    }

    /// The point on the cube (half size 1) that stands for this pick: a face centre, an
    /// edge midpoint or a corner.
    fn anchor(self) -> Vec3 {
        Vec3::new(
            f32::from(self.sign[0]),
            f32::from(self.sign[1]),
            f32::from(self.sign[2]),
        )
    }

    /// Plain-English name, such as "Top", "Top-Front edge" or "Top-Front-Right corner".
    pub fn label(self) -> String {
        // Z first (Top/Bottom), then Y (Back/Front), then X (Right/Left).
        let mut parts = Vec::new();
        if self.sign[2] != 0 {
            parts.push(if self.sign[2] > 0 { "Top" } else { "Bottom" });
        }
        if self.sign[1] != 0 {
            parts.push(if self.sign[1] > 0 { "Back" } else { "Front" });
        }
        if self.sign[0] != 0 {
            parts.push(if self.sign[0] > 0 { "Right" } else { "Left" });
        }
        let name = parts.join("-");
        match self.kind() {
            PickKind::Face => name,
            PickKind::Edge => format!("{name} edge"),
            PickKind::Corner => format!("{name} corner"),
        }
    }
}

/// The camera rotation that looks at the part from `towards_viewer` (any non-zero
/// vector), with Z up on screen wherever that is possible. Top and Bottom keep the
/// standard views' up direction (Y), so they match Ctrl+5 and Ctrl+6 in the app.
pub fn view_rotation(towards_viewer: Vec3) -> Quat {
    let back = towards_viewer.normalize();
    let flat = Vec3::Z - back * back.dot(Vec3::Z);
    let up = if flat.length_squared() < 1e-6 {
        if back.z >= 0.0 { Vec3::Y } else { -Vec3::Y }
    } else {
        flat.normalize()
    };
    let right = up.cross(back);
    Quat::from_mat3(&Mat3::from_cols(right, up, back)).normalize()
}

/// Whether a pick faces the viewer for the camera rotation `rot`.
fn visible(rot: Quat, pick: CubePick) -> bool {
    (rot * Vec3::Z).dot(pick.direction()) > 0.0
}

/// Screen offset (points from the cube's centre, y down) of a point of the cube.
fn project(rot: Quat, p: Vec3, half: f32) -> Vec2 {
    let c = rot.inverse() * p;
    vec2(c.x, -c.y) * half
}

/// The pick under a pointer offset (points from the cube's centre, y down), or `None`
/// when the pointer is well outside the cube. The nearest visible place wins.
pub fn pick_at(rot: Quat, offset: Vec2, half: f32) -> Option<CubePick> {
    if offset.length() > half * 1.8 {
        return None;
    }
    let mut best: Option<(f32, CubePick)> = None;
    for pick in CubePick::all() {
        if !visible(rot, pick) {
            continue;
        }
        let distance = (project(rot, pick.anchor(), half) - offset).length();
        let better = match best {
            Some((d, _)) => distance < d,
            None => true,
        };
        if better {
            best = Some((distance, pick));
        }
    }
    best.map(|(_, pick)| pick)
}

/// The four corners of a face pick, in order around the face.
fn face_corners(pick: CubePick) -> [Vec3; 4] {
    let s = pick.anchor();
    let axis = (0..3).find(|&i| s[i] != 0.0).unwrap_or(0);
    let others: Vec<usize> = (0..3).filter(|&i| i != axis).collect();
    let (a, b) = (others[0], others[1]);
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(u, v)| {
        let mut p = Vec3::ZERO;
        p[axis] = s[axis];
        p[a] = u;
        p[b] = v;
        p
    })
}

/// The two ends of an edge pick.
fn edge_ends(pick: CubePick) -> (Vec3, Vec3) {
    let s = pick.anchor();
    let k = (0..3).find(|&i| s[i] == 0.0).unwrap_or(0);
    let mut a = s;
    let mut b = s;
    a[k] = -1.0;
    b[k] = 1.0;
    (a, b)
}

/// Draws the cube centred on `centre`, turned by `rot`, with `hovered` highlighted.
fn draw(
    painter: &Painter,
    centre: Pos2,
    rot: Quat,
    half: f32,
    hovered: Option<CubePick>,
    dark: bool,
) {
    let at = |p: Vec3| centre + project(rot, p, half);
    let (face_fill, face_hot, line, text) = if dark {
        (
            Color32::from_rgb(70, 80, 95),
            Color32::from_rgb(70, 130, 220),
            Color32::from_rgb(170, 180, 195),
            // Face names: strong contrast so they read at small sizes (#272).
            Color32::from_rgb(250, 251, 253),
        )
    } else {
        (
            Color32::from_rgb(214, 222, 234),
            Color32::from_rgb(70, 130, 220),
            Color32::from_rgb(90, 100, 115),
            Color32::from_rgb(12, 16, 24),
        )
    };
    let picks = CubePick::all();

    // Visible faces first, then the edges and points on top.
    for pick in picks.iter().copied().filter(|p| p.kind() == PickKind::Face) {
        if !visible(rot, pick) {
            continue;
        }
        let fill = if hovered == Some(pick) {
            face_hot
        } else {
            face_fill
        };
        let points: Vec<Pos2> = face_corners(pick).into_iter().map(at).collect();
        painter.add(Shape::convex_polygon(points, fill, Stroke::new(1.0, line)));
        // The name is printed on the face like a sticker and fades as the face turns
        // edge-on (issue #272).
        crate::view_cube_sticker::draw_sticker(
            painter,
            centre,
            rot,
            half,
            pick.anchor(),
            pick.label(),
            text,
        );
    }
    for pick in picks.iter().copied().filter(|p| p.kind() == PickKind::Edge) {
        if !visible(rot, pick) {
            continue;
        }
        let (a, b) = edge_ends(pick);
        painter.line_segment([at(a), at(b)], Stroke::new(1.0, line));
    }
    for pick in picks.iter().copied().filter(|p| p.kind() != PickKind::Face) {
        if !visible(rot, pick) {
            continue;
        }
        let hot = hovered == Some(pick);
        let (radius, colour) = if hot { (4.5, face_hot) } else { (2.5, line) };
        painter.circle_filled(at(pick.anchor()), radius, colour);
    }
}

/// What happened on a cube this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CubeEvent {
    /// The place under the pointer.
    pub hovered: Option<CubePick>,
    /// A click without movement picked this place.
    pub clicked: Option<CubePick>,
    /// The cube is being dragged (or was dragged this frame).
    pub dragging: bool,
    /// A mouse button is down on the cube (a click or drag begins or goes on): a glide of
    /// the camera stops at once.
    pub pressed: bool,
}

/// Turns the camera for a drag of `delta` pixels on the cube: the same turntable as a
/// middle-drag in the main view ([`Camera::orbit`]), so Z stays up. Does nothing in a flat
/// (2D) view, which does not turn.
pub fn drag_camera(camera: &mut Camera, delta: Vec2, flat: bool) {
    if !flat && delta != Vec2::ZERO {
        camera.orbit(glam::Vec2::new(delta.x, delta.y));
    }
}

/// Lays out a cube of drawing `size` in `ui`, turns the camera while it is dragged with the
/// left button, draws it (turned by the camera, so the drag shows live) and says what was
/// hovered or clicked. A click that is not a drag picks; a drag never picks.
pub fn interact(
    ui: &mut egui::Ui,
    size: Vec2,
    half: f32,
    camera: &mut Camera,
    flat: bool,
    dark: bool,
) -> (egui::Rect, egui::Response, CubeEvent) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let dragging = response.dragged_by(egui::PointerButton::Primary);
    if dragging {
        drag_camera(camera, response.drag_delta(), flat);
    }
    let rot = camera.rot;
    let centre = rect.center();
    let hovered = response
        .hover_pos()
        .or_else(|| dragging.then(|| response.interact_pointer_pos()).flatten())
        .and_then(|p| pick_at(rot, p - centre, half));
    draw(&ui.painter_at(rect), centre, rot, half, hovered, dark);
    let event = CubeEvent {
        hovered,
        clicked: if response.clicked() { hovered } else { None },
        dragging: dragging || response.drag_stopped(),
        pressed: response.is_pointer_button_down_on() || dragging,
    };
    (rect, response, event)
}

/// The state of the view cube popup.
#[derive(Debug, Default)]
pub struct ViewCubePopup {
    /// Where the popup's centre is, while it is open.
    at: Option<Pos2>,
    /// The frame it opened in: a click in that same frame must not close it again.
    opened_frame: u64,
    /// The last frame a drag on the cube was seen in: a release outside the popup right
    /// after a drag must not close it.
    last_drag_frame: u64,
}

impl ViewCubePopup {
    /// Whether the popup is on screen.
    pub fn is_open(&self) -> bool {
        self.at.is_some()
    }

    /// Opens the popup centred on `at`, in the frame number `frame`.
    pub fn open(&mut self, at: Pos2, frame: u64) {
        self.at = Some(at);
        self.opened_frame = frame;
        self.last_drag_frame = 0;
    }

    /// Closes the popup.
    pub fn close(&mut self) {
        self.at = None;
    }
}

/// Opens the view cube and closes the shortcut box, so only one popup is open.
pub fn open_cube(app: &mut SimpleSimApp, ctx: &Context, at: Pos2) {
    app.shortcut_box.close();
    app.view_cube.open(at, ctx.cumulative_frame_nr());
}

/// Esc closes the popup when it is open; the view cube's key (Space by default, from the
/// binding table) toggles it at the pointer, unless any widget has the keyboard focus (a
/// text field, or a focused button that Space would press).
pub fn handle_keys(app: &mut SimpleSimApp, ctx: &Context) {
    if app.view_cube.is_open() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        app.view_cube.close();
        return;
    }
    let mode = app.settings.mode;
    if crate::keys::dispatch::take(
        ctx,
        &app.settings.bindings,
        crate::keys::ActionId::ViewCube,
        mode,
    ) {
        toggle_at_pointer(app, ctx);
    }
}

/// Opens the view cube at the pointer, or closes it when it is open.
pub fn toggle_at_pointer(app: &mut SimpleSimApp, ctx: &Context) {
    if app.view_cube.is_open() {
        app.view_cube.close();
    } else {
        let at = ctx
            .input(|i| i.pointer.hover_pos())
            .unwrap_or_else(|| ctx.content_rect().center());
        open_cube(app, ctx, at);
    }
}

/// Draws the popup while it is open, turns the camera when a place is clicked, and closes
/// the popup on a click outside it.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    let Some(at) = app.view_cube.at else {
        return;
    };
    // A question or message on screen closes the popup rather than leaving it behind it.
    if app.confirm.is_some() || app.error.is_some() {
        app.view_cube.close();
        return;
    }
    let dark = app.settings.dark;
    let flat = app.view.flat;
    let top_left = at - AREA / 2.0;
    let camera = &mut app.view.camera;

    // A stable id: a drag needs the same widget from one frame to the next.
    let inner = Area::new(Id::NULL.with("view cube popup"))
        .order(Order::Foreground)
        .fixed_pos(top_left)
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .show(ui, |ui| {
                    let (_, _, event) = interact(ui, AREA, CUBE_HALF_PX, camera, flat, dark);
                    let hint = match event.hovered {
                        Some(pick) => pick.label(),
                        None => "Click a face, edge or corner, or drag to turn".to_string(),
                    };
                    ui.label(RichText::new(hint).size(12.0));
                    ui.label(RichText::new("Esc closes").weak().size(11.0));
                    event
                })
                .inner
        });

    let event = inner.inner;
    if event.pressed {
        app.view.stop_glide();
    }
    let frame = ctx.cumulative_frame_nr();
    if event.dragging {
        // A drag turns the model and keeps the popup open.
        app.view_cube.last_drag_frame = frame;
    }
    if let Some(pick) = event.clicked {
        // Turn to the place and zoom to fit, gliding when "Smooth view changes" is on.
        app.view.look_from(view_rotation(pick.direction()));
        app.status_note = format!("View: {}", pick.label());
        app.view_cube.close();
        return;
    }

    // A click outside the popup closes it. The frame it opened in is skipped, so the
    // click that opened it does not close it again; so is a release that ends a drag.
    let rect = inner.response.rect;
    let after_drag = frame <= app.view_cube.last_drag_frame + 1;
    if frame != app.view_cube.opened_frame && !after_drag {
        let outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !rect.contains(p));
        if outside {
            app.view_cube.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view3d::{Camera, StandardView};
    use egui::pos2;

    #[test]
    fn there_are_six_faces_twelve_edges_and_eight_corners() {
        let picks = CubePick::all();
        assert_eq!(picks.len(), 26);
        let count = |k: PickKind| picks.iter().filter(|p| p.kind() == k).count();
        assert_eq!(count(PickKind::Face), 6);
        assert_eq!(count(PickKind::Edge), 12);
        assert_eq!(count(PickKind::Corner), 8);
    }

    #[test]
    fn every_pick_has_its_own_plain_english_name() {
        let names: Vec<String> = CubePick::all().into_iter().map(CubePick::label).collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 26, "{names:?}");
        assert!(names.contains(&"Top".to_string()));
        assert!(names.contains(&"Front".to_string()));
        assert!(names.contains(&"Top-Front edge".to_string()));
        assert!(names.contains(&"Top-Front-Right corner".to_string()));
    }

    #[test]
    fn every_pick_turns_the_camera_to_its_direction_with_z_up() {
        for pick in CubePick::all() {
            let rot = view_rotation(pick.direction());
            let back = rot * Vec3::Z;
            assert!(
                (back - pick.direction()).length() < 1e-5,
                "{}",
                pick.label()
            );
            // A right-handed, orthonormal frame.
            let (right, up) = (rot * Vec3::X, rot * Vec3::Y);
            assert!((right.cross(up) - back).length() < 1e-5, "{}", pick.label());
            // Z stays up on screen unless looking straight down or up, and the screen
            // stays level (no roll about the view direction).
            if pick.direction().z.abs() < 0.999 {
                assert!(up.z > 0.0, "{} turns upside down", pick.label());
                assert!(right.z.abs() < 1e-5, "{} is tilted", pick.label());
            }
        }
    }

    #[test]
    fn face_views_match_the_standard_views() {
        let cases = [
            (CubePick { sign: [0, 0, 1] }, StandardView::Top),
            (CubePick { sign: [0, 0, -1] }, StandardView::Bottom),
            (CubePick { sign: [0, -1, 0] }, StandardView::Front),
            (CubePick { sign: [0, 1, 0] }, StandardView::Back),
            (CubePick { sign: [-1, 0, 0] }, StandardView::Left),
            (CubePick { sign: [1, 0, 0] }, StandardView::Right),
        ];
        for (pick, view) in cases {
            let mut cam = Camera::default();
            cam.set_view(view);
            let dot = view_rotation(pick.direction()).dot(cam.rot).abs();
            assert!(dot > 0.9999, "{} differs from {view:?}", pick.label());
        }
    }

    #[test]
    fn clicking_the_middle_of_a_face_view_picks_that_face() {
        for pick in CubePick::all()
            .into_iter()
            .filter(|p| p.kind() == PickKind::Face)
        {
            let rot = view_rotation(pick.direction());
            assert_eq!(
                pick_at(rot, Vec2::ZERO, CUBE_HALF_PX),
                Some(pick),
                "{}",
                pick.label()
            );
        }
    }

    #[test]
    fn every_visible_place_is_hit_where_it_is_drawn() {
        for view in CubePick::all() {
            let rot = view_rotation(view.direction());
            for pick in CubePick::all().into_iter().filter(|p| visible(rot, *p)) {
                let spot = project(rot, pick.anchor(), CUBE_HALF_PX);
                assert_eq!(
                    pick_at(rot, spot, CUBE_HALF_PX),
                    Some(pick),
                    "looking from {}: {}",
                    view.label(),
                    pick.label()
                );
            }
        }
    }

    #[test]
    fn a_click_well_outside_the_cube_picks_nothing() {
        let rot = view_rotation(Vec3::new(1.0, -1.0, 1.0));
        assert_eq!(
            pick_at(rot, vec2(CUBE_HALF_PX * 3.0, 0.0), CUBE_HALF_PX),
            None
        );
    }

    #[test]
    fn the_popup_opens_and_closes() {
        let mut popup = ViewCubePopup::default();
        assert!(!popup.is_open());
        popup.open(pos2(10.0, 20.0), 5);
        assert!(popup.is_open());
        popup.close();
        assert!(!popup.is_open());
    }

    #[test]
    fn pointer_on_a_hidden_side_is_not_picked() {
        // Looking straight down at the top: the bottom face is hidden, so the centre is
        // the top face and never the bottom.
        let rot = view_rotation(Vec3::Z);
        let pick = pick_at(rot, Vec2::ZERO, CUBE_HALF_PX);
        assert_eq!(pick.map(CubePick::label).as_deref(), Some("Top"));
    }

    // ---- Dragging the cube ----

    use crate::settings::UiSettings;
    use egui::{Context, Event, PointerButton, RawInput, Rect};

    /// Runs one egui frame with `events`, drawing the popup.
    fn frame(ctx: &Context, app: &mut SimpleSimApp, time: &mut f64, events: Vec<Event>) {
        *time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
            time: Some(*time),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            show(app, &ctx);
        });
        out.textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// An app with the popup open at (400, 300), three frames in so it is drawn.
    fn open_popup() -> (Context, SimpleSimApp, f64) {
        let ctx = Context::default();
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let mut time = 0.0;
        app.view_cube.open(pos2(400.0, 300.0), 0);
        for _ in 0..3 {
            frame(&ctx, &mut app, &mut time, vec![]);
        }
        (ctx, app, time)
    }

    #[test]
    fn a_drag_turns_the_camera_keeps_z_up_and_picks_nothing() {
        let mut cam = Camera::default();
        cam.set_view(StandardView::Isometric);
        let before = cam.rot;
        for delta in [
            vec2(40.0, 0.0),
            vec2(0.0, -25.0),
            vec2(-90.0, 60.0),
            vec2(500.0, 700.0),
        ] {
            drag_camera(&mut cam, delta, false);
            let (right, up) = (cam.rot * Vec3::X, cam.rot * Vec3::Y);
            assert!(right.z.abs() < 1e-5, "rolled after {delta:?}: {right:?}");
            assert!(up.z >= -1e-6, "upside down after {delta:?}: {up:?}");
        }
        assert!(
            cam.rot.dot(before).abs() < 0.9999,
            "the drag turned nothing"
        );
        // Same turntable as a middle-drag in the main view.
        let mut main = Camera::default();
        main.set_view(StandardView::Isometric);
        let mut cube = main;
        main.orbit(glam::Vec2::new(30.0, 12.0));
        drag_camera(&mut cube, vec2(30.0, 12.0), false);
        assert!(main.rot.dot(cube.rot).abs() > 0.99999);
        // A flat (2D) view does not turn.
        let mut flat = Camera::default();
        let rot = flat.rot;
        drag_camera(&mut flat, vec2(30.0, 12.0), true);
        assert_eq!(flat.rot, rot);
    }

    #[test]
    fn dragging_the_popup_cube_turns_the_model_live_and_the_popup_stays_open() {
        let (ctx, mut app, mut time) = open_popup();
        let rot0 = app.view.camera.rot;
        let start = pos2(408.0, 308.0);
        frame(&ctx, &mut app, &mut time, vec![Event::PointerMoved(start)]);
        frame(&ctx, &mut app, &mut time, vec![button(start, true)]);
        // Move in steps: the model turns while the button is still down.
        let mut at = start;
        for _ in 0..4 {
            at += vec2(12.0, 5.0);
            frame(&ctx, &mut app, &mut time, vec![Event::PointerMoved(at)]);
        }
        assert!(app.view_cube.is_open(), "open during the drag");
        let live = app.view.camera.rot;
        assert!(live.dot(rot0).abs() < 0.9999, "the model did not turn live");
        // Release well outside the popup: still open, nothing picked.
        let outside = pos2(700.0, 600.0);
        frame(
            &ctx,
            &mut app,
            &mut time,
            vec![Event::PointerMoved(outside)],
        );
        frame(&ctx, &mut app, &mut time, vec![button(outside, false)]);
        for _ in 0..3 {
            frame(&ctx, &mut app, &mut time, vec![]);
        }
        assert!(app.view_cube.is_open(), "open after a release outside");
        assert!(
            !app.status_note.starts_with("View:"),
            "a drag picked a place"
        );
        // Z is still up.
        let right = app.view.camera.rot * Vec3::X;
        assert!(right.z.abs() < 1e-5);
    }

    #[test]
    fn a_click_without_movement_still_picks_the_place_and_closes_the_popup() {
        let (ctx, mut app, mut time) = open_popup();
        let at = pos2(408.0, 308.0);
        frame(&ctx, &mut app, &mut time, vec![Event::PointerMoved(at)]);
        frame(&ctx, &mut app, &mut time, vec![button(at, true)]);
        frame(&ctx, &mut app, &mut time, vec![button(at, false)]);
        for _ in 0..2 {
            frame(&ctx, &mut app, &mut time, vec![]);
        }
        assert!(app.status_note.starts_with("View: "), "{}", app.status_note);
        assert!(!app.view_cube.is_open());
        // The camera looks at the place that was under the pointer.
        let rot = app.view.camera.rot;
        assert!((rot * Vec3::Z).length() > 0.99);
    }
}
