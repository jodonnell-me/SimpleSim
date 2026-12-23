//! Window tests of the 0.9.4 parts screens: they run the real frame code, click what is on
//! screen and read what it did.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use glam::Vec3;
use simplesim_core::{FaceId, PartId};
use simplesim_mesh::{Solid, build_step, build_step_bodies};

use crate::app::SimpleSimApp;
use crate::editors::Editor;
use crate::import::{self, ImportJob};
use crate::settings::UiSettings;
use crate::testing::WaitForGmsh;
use crate::view3d::{PartState, StandardView};

/// Three boxes: a plate, a block standing on it and a small cube beside it.
pub(crate) fn solids() -> [Solid; 3] {
    [
        Solid::cuboid([0.0; 3], [60.0, 40.0, 10.0]),
        Solid::cuboid([5.0, 5.0, 10.0], [20.0, 20.0, 25.0]),
        Solid::cuboid([80.0, 0.0, 0.0], [15.0, 15.0, 15.0]),
    ]
}

/// A STEP file of `solids` whose bodies have these names.
pub(crate) fn named_step(solids: &[Solid], names: &[&str]) -> Vec<u8> {
    let mut text = String::from_utf8(build_step_bodies(solids).unwrap()).unwrap();
    let start = text.find("'Open CASCADE STEP translator").unwrap() + 1;
    let whole = text[start..].split('\'').next().unwrap().to_string();
    for (i, name) in names.iter().enumerate() {
        text = text.replace(&format!("'{whole}.{}'", i + 1), &format!("'{name}'"));
    }
    text.into_bytes()
}

pub(crate) fn gmsh() -> bool {
    let there = simplesim_mesh::is_available();
    assert!(there || std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err());
    there
}

pub(crate) struct Window {
    pub(crate) ctx: Context,
    pub(crate) app: SimpleSimApp,
    pub(crate) texts: Vec<(String, Rect)>,
    pub(crate) size: egui::Vec2,
}

fn collect(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        egui::Shape::Text(t) => out.push((
            t.galley.text().to_string(),
            t.galley.rect.translate(t.pos.to_vec2()),
        )),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

impl Window {
    pub(crate) fn new() -> Self {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.start.open = false;
        let mut w = Self {
            ctx: Context::default(),
            app,
            texts: Vec::new(),
            size: vec2(1500.0, 950.0),
        };
        w.frames(3);
        w
    }

    pub(crate) fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        output.textures_delta.clear();
        self.texts.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut self.texts);
        }
    }

    pub(crate) fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Vec::new());
        }
    }

    pub(crate) fn until(&mut self, what: &str, done: impl Fn(&SimpleSimApp) -> bool) {
        let start = Instant::now();
        while !done(&self.app) {
            assert!(
                start.elapsed() < Duration::from_secs(90),
                "waited for {what}"
            );
            std::thread::sleep(Duration::from_millis(20));
            self.frame(Vec::new());
        }
        self.frames(3);
    }

    /// Where the text is (the first of its kind); a failure lists all texts.
    pub(crate) fn find(&self, text: &str) -> Rect {
        self.texts
            .iter()
            .find(|(t, _)| t == text)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| {
                let all: Vec<&str> = self.texts.iter().map(|t| t.0.as_str()).collect();
                panic!("no '{text}' on screen: {all:?}")
            })
    }

    /// Clicks the last text of its kind (menus are drawn over the tree).
    pub(crate) fn click_last(&mut self, text: &str) {
        let at = self.texts.iter().rev().find(|(t, _)| t == text);
        let at = at.map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| self.find(text).center());
        self.click_at(at);
    }

    pub(crate) fn shows(&self, part_of_text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(part_of_text))
    }

    fn press(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    pub(crate) fn click_with(&mut self, pos: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![Self::press(pos, button, true)]);
        self.frame(vec![Self::press(pos, button, false)]);
        self.frames(3);
    }

    pub(crate) fn click_at(&mut self, pos: Pos2) {
        self.click_with(pos, PointerButton::Primary);
    }

    pub(crate) fn click(&mut self, text: &str) {
        let at = self.find(text).center();
        self.click_at(at);
    }

    /// Reads a CAD file through the real import job.
    pub(crate) fn import(&mut self, name: &str, bytes: &[u8]) {
        // A folder of its own, so that the part is named after `name` alone.
        let thread = std::thread::current()
            .name()
            .unwrap_or("t")
            .replace(':', "-");
        let dir =
            std::env::temp_dir().join(format!("simplesim-parts-{}-{thread}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        self.app.setup.import = Some(ImportJob::start(&path).unwrap());
        self.until("the import", |a| a.setup.import.is_none());
        let _ = std::fs::remove_dir_all(dir);
        self.ready();
    }

    /// Waits for the background search for joints.
    pub(crate) fn joined(&mut self) {
        self.frames(2);
        self.until("the joints", |a| !a.joints.is_searching());
    }

    pub(crate) fn ready(&mut self) {
        // The drawings notice a change in a frame of their own.
        self.joined();
        self.until("the drawings", |a| {
            a.doc
                .project()
                .parts
                .iter()
                .all(|p| matches!(a.parts.get(p.id), Some(PartState::Ready(_))))
        });
    }

    /// Looks straight down, fitted, without gliding.
    pub(crate) fn look_down(&mut self) {
        self.app.settings.smooth_view_changes = false;
        self.app.view.show_view(StandardView::Top);
        self.frames(2);
        // Without a graphics card the view cannot fit itself: fit to all three boxes.
        let area = self.app.export.view_rect.unwrap();
        let aspect = area.width() / area.height();
        self.app
            .view
            .camera
            .fit(Vec3::new(47.0, 20.0, 17.0), 90.0, aspect);
        self.frames(2);
    }

    /// Where a point of the model is on screen.
    pub(crate) fn on_screen(&self, point: Vec3) -> Pos2 {
        let area = self.app.export.view_rect.unwrap();
        let ndc = self
            .app
            .view
            .camera
            .view_proj(area.width() / area.height())
            .project_point3(point);
        area.center() + vec2(ndc.x * area.width(), -ndc.y * area.height()) * 0.5
    }

    pub(crate) fn study_parts(&self) -> Vec<PartId> {
        self.app.doc.active_study().unwrap().parts()
    }

    pub(crate) fn part(&self, name: &str) -> PartId {
        let parts = &self.app.doc.project().parts;
        parts.iter().find(|p| p.name == name).unwrap().id
    }

    /// The three boxes imported as three parts.
    pub(crate) fn three() -> Self {
        let mut w = Self::new();
        w.import(
            "three.step",
            &named_step(&solids(), &["Plate", "Block", "Cube"]),
        );
        w.click("Import 3 parts");
        w.ready();
        w
    }

    /// The top face of a part (the plane with the largest normal Z) as it is drawn.
    pub(crate) fn top(&self, part: PartId) -> (FaceId, Vec3) {
        let p = self.app.doc.project().part(part).unwrap();
        let face = p
            .faces
            .iter()
            .max_by(|a, b| {
                let z = |f: &simplesim_core::Face| f.normal.map_or(0.0, |n| n.z);
                z(a).total_cmp(&z(b))
            })
            .unwrap();
        let c = face.centroid;
        (face.id, Vec3::new(c.x as f32, c.y as f32, c.z as f32))
    }
}

/// Points on the top of each box that nothing covers from above.
const ON_PLATE: Vec3 = Vec3::new(45.0, 20.0, 10.0);
const ON_BLOCK: Vec3 = Vec3::new(15.0, 15.0, 35.0);
const ON_CUBE: Vec3 = Vec3::new(87.0, 7.0, 15.0);

#[test]
fn a_file_with_three_bodies_opens_a_tick_list_and_cancel_changes_nothing() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let before = w.app.doc.project().clone();
    w.import(
        "three.step",
        &named_step(&solids(), &["Plate", "Block", "Cube"]),
    );
    for text in [
        "Plate",
        "Block",
        "Cube",
        "60 × 40 × 10 mm",
        "Import 3 parts",
    ] {
        w.find(text);
    }
    assert_eq!(w.app.doc.project(), &before, "nothing before Import");
    // Pointing at a row lights the body up.
    let row = w.find("20 × 20 × 25 mm").center();
    w.frame(vec![Event::PointerMoved(row)]);
    w.frames(2);
    assert_eq!(w.app.view.lit_part, Some(PartId(u64::MAX - 1)));
    // Untick one, then cancel.
    w.click("Cube");
    w.find("Import 2 parts");
    w.click("Cancel");
    assert!(w.app.setup.choose_bodies.is_none());
    assert_eq!(w.app.doc.project(), &before);
}

#[test]
fn the_import_list_stays_clear_of_the_tree_and_the_status_line_with_many_bodies() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let boxes: Vec<Solid> = (0..30)
        .map(|i| Solid::cuboid([f64::from(i) * 20.0, 0.0, 0.0], [10.0, 10.0, 10.0]))
        .collect();
    let names: Vec<String> = (0..30).map(|i| format!("Body {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut w = Window::new();
    w.size = vec2(1280.0, 800.0);
    w.frames(3);
    w.import("many.step", &named_step(&boxes, &names));
    let view = w.app.export.view_rect.unwrap();
    let tree = view.left() + crate::layout::work_tree::right_inset(&w.app);
    // The list scrolls: the buttons are on screen with the first rows above them.
    for text in ["Import parts", "Body 0", "Import 30 parts", "Cancel"] {
        let at = w.find(text);
        assert!(
            view.contains_rect(at),
            "{text}: {at:?} is not inside {view:?}"
        );
        assert!(at.left() > tree, "{text}: {at:?} is over the work tree");
    }
    assert!(!w.shows("Body 29"), "the list is scrolled");
    let status = w.find("Ready");
    assert!(status.top() > view.bottom(), "{status:?}");
    w.click("Import 30 parts");
    assert_eq!(w.app.doc.project().parts.len(), 30);
}

#[test]
fn ticked_bodies_become_parts_in_one_undo_step() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    w.import(
        "three.step",
        &named_step(&solids(), &["Plate", "Block", "Cube"]),
    );
    w.click("Cube");
    w.click("Import 2 parts");
    let names = |w: &Window| -> Vec<String> {
        w.app
            .doc
            .project()
            .parts
            .iter()
            .map(|p| p.name.clone())
            .collect()
    };
    assert_eq!(names(&w), ["Plate", "Block"]);
    assert_eq!(w.study_parts().len(), 2);
    w.find("Parts");
    w.find("Parts: 2");
    w.app.doc.undo();
    w.frames(3);
    assert!(names(&w).is_empty());
    w.app.doc.redo();
    w.frames(3);
    assert_eq!(names(&w), ["Plate", "Block"]);
}

#[test]
fn one_body_opens_directly_and_a_second_file_joins_the_study() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let [plate, _, cube] = solids();
    w.import("plate.step", &build_step(&plate).unwrap());
    assert!(w.app.setup.choose_bodies.is_none());
    // One part: the tree as before.
    w.find("Part");
    w.find("Part: plate");
    assert!(!w.shows("Parts"));
    w.import("cube.step", &build_step(&cube).unwrap());
    w.find("Parts");
    w.find("Parts: 2");
    assert_eq!(w.study_parts(), [w.part("plate"), w.part("cube")]);
}

#[test]
fn a_click_in_the_view_gives_the_right_part_and_face_and_hidden_parts_are_not_picked() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    w.look_down();
    let (plate, block, cube) = (w.part("Plate"), w.part("Block"), w.part("Cube"));
    for (part, at) in [(block, ON_BLOCK), (cube, ON_CUBE), (plate, ON_PLATE)] {
        w.click_at(w.on_screen(at));
        assert_eq!(w.app.setup.idle_part, Some(part));
        let top = w.top(part).0;
        assert_eq!(
            w.app
                .setup
                .idle_selection
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            [top]
        );
    }
    // The same face numbers are on each part, but only one part's face is marked.
    assert_eq!(w.app.view.face_part, Some(plate));
    // Hide the block by its eye; under it is the plate.
    let eye = egui_phosphor::regular::EYE;
    let row = w.find("Block").center().y;
    let eye_at = w
        .texts
        .iter()
        .find(|(t, r)| t == eye && (r.center().y - row).abs() < 8.0)
        .expect("the eye of the Block row")
        .1
        .center();
    w.click_at(eye_at);
    assert!(w.app.view.parts_view.hidden.contains(&block));
    w.find("1 part is hidden (it is still calculated)");
    w.click_at(w.on_screen(ON_BLOCK));
    assert_eq!(w.app.setup.idle_part, Some(plate));
    assert_eq!(w.study_parts().len(), 3, "a hidden part stays in the study");
    w.click("Show all");
    assert!(w.app.view.parts_view.hidden.is_empty());
    w.click_at(w.on_screen(ON_BLOCK));
    assert_eq!(w.app.setup.idle_part, Some(block));
}

#[test]
fn right_click_offers_hide_see_through_and_show_only_this() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    w.look_down();
    let cube = w.part("Cube");
    w.click_with(w.on_screen(ON_CUBE), PointerButton::Secondary);
    w.click("See-through");
    assert!(w.app.view.parts_view.see_through.contains(&cube));
    let row = w.find("Cube").center();
    w.click_with(row, PointerButton::Secondary);
    w.click("Show only this");
    assert_eq!(w.app.view.parts_view.hidden.len(), 2);
    w.find("2 parts are hidden (they are still calculated)");
}

#[test]
fn a_tick_in_the_tree_takes_a_part_out_of_the_study_and_undo_brings_it_back() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    let cube = w.part("Cube");
    let row = w.find("Cube");
    // The tick is the first thing left of the eye and the name.
    let tick = pos2(row.left() - 40.0, row.center().y);
    w.click_at(tick);
    assert!(!w.study_parts().contains(&cube), "{:?}", w.app.status_note);
    w.find("not in this study");
    w.app.doc.undo();
    w.frames(3);
    assert!(w.study_parts().contains(&cube));
    w.app.doc.redo();
    w.frames(3);
    assert!(!w.study_parts().contains(&cube));
}

#[test]
fn the_exploded_view_moves_parts_on_screen_only() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    let before = w.app.doc.project().clone();
    let undo = w.app.doc.undo_description().map(str::to_owned);
    w.find("Exploded view");
    let bounds = |w: &Window| w.app.view.assembly.as_ref().unwrap().bounds().unwrap();
    let at_rest = bounds(&w);
    w.app.view.parts_view.explode = 1.0;
    w.look_down();
    let apart = bounds(&w);
    assert!(apart.1.x - apart.0.x > at_rest.1.x - at_rest.0.x + 10.0);
    assert_eq!(w.app.doc.project(), &before);
    assert_eq!(w.app.doc.undo_description().map(str::to_owned), undo);
    // A pick follows the moved part.
    let cube = w.part("Cube");
    let offset = w
        .app
        .view
        .assembly
        .as_ref()
        .unwrap()
        .part(cube)
        .unwrap()
        .offset;
    w.click_at(w.on_screen(ON_CUBE + offset));
    assert_eq!(w.app.setup.idle_part, Some(cube));
}

#[test]
fn move_part_with_typed_values_and_face_to_face_each_one_undo_step() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    w.look_down();
    let (plate, cube) = (w.part("Plate"), w.part("Cube"));
    let row = w.find("Cube").center();
    w.click_with(row, PointerButton::Secondary);
    w.click("Move part…");
    let Some(Editor::MovePart(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    assert_eq!(e.moved, ["0", "0", "0"]);
    e.moved[1] = "50".into();
    w.frames(3);
    // The view shows the typed place before OK.
    let shown = w.app.view.assembly.as_ref().unwrap().part(cube).unwrap();
    assert!(
        (shown.display.center.y - 57.5).abs() < 1e-3,
        "{}",
        shown.display.center
    );
    assert_eq!(w.app.doc.project().part(cube).unwrap().placement, None);
    w.click(&format!("{} OK", egui_phosphor::regular::CHECK));
    let moved = |w: &Window| w.app.doc.project().part(cube).unwrap().placement;
    assert!((moved(&w).unwrap().offset.y - 50.0).abs() < 1e-9);
    w.app.doc.undo();
    w.frames(3);
    assert_eq!(moved(&w), None);
    w.app.doc.redo();
    w.ready();
    assert!(moved(&w).is_some());
    w.app.doc.undo();
    w.ready();

    // Face to face: the top of the cube against the top of the plate (click each).
    crate::editors::open_move_part(&mut w.app, cube);
    w.look_down();
    w.click_at(w.on_screen(ON_CUBE));
    w.click_at(w.on_screen(ON_PLATE));
    let Some(Editor::MovePart(e)) = w.app.setup.editor.as_ref() else {
        panic!("no editor");
    };
    assert_eq!(e.moving, Some(w.top(cube).0));
    assert_eq!(e.target, Some((plate, w.top(plate).0)));
    w.click(&format!("{} OK", egui_phosphor::regular::CHECK));
    // Against each other: the cube is turned over and its old top lies on the plate's top.
    let placed = moved(&w).unwrap();
    let top = simplesim_core::Vec3::new(87.5, 7.5, 15.0);
    assert!((placed.point(top).z - 10.0).abs() < 1e-6, "{placed:?}");
    w.app.doc.undo();
    assert_eq!(moved(&w), None);
}

#[test]
fn a_material_from_the_menu_or_dropped_on_a_part_is_that_parts_own() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    w.look_down();
    let cube = w.part("Cube");
    let steel = simplesim_core::materials::starter_materials()[0].clone();
    let aluminium = simplesim_core::materials::starter_materials()
        .into_iter()
        .find(|m| m.name.contains("lumin"))
        .unwrap();
    let study = w.app.doc.active_study().unwrap().id;
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &steel).unwrap();
    let of = |w: &Window, part: PartId| {
        let p = w.app.doc.project();
        let s = p.study(study).unwrap();
        p.part_material(s, part).unwrap().0.name.clone()
    };
    // Dropped on the part in the 3D view.
    let at = w.on_screen(ON_CUBE);
    w.frame(vec![Event::PointerMoved(at)]);
    egui::DragAndDrop::set_payload(&w.ctx, aluminium.clone());
    w.frame(vec![Window::press(at, PointerButton::Primary, true)]);
    w.frame(vec![Window::press(at, PointerButton::Primary, false)]);
    w.frames(3);
    assert_eq!(of(&w, cube), aluminium.name, "{:?}", w.app.error);
    assert_eq!(of(&w, w.part("Plate")), steel.name);
    w.find(&aluminium.name);
    w.app.doc.undo();
    w.frames(3);
    assert_eq!(of(&w, cube), steel.name);
    w.app.doc.redo();
    assert_eq!(of(&w, cube), aluminium.name);
    // By right-click: back to the study's.
    w.frames(3);
    let row = w.find("Cube").center();
    w.click_with(row, PointerButton::Secondary);
    w.click_last("Material");
    w.click(&format!("Same as the study ({})", steel.name));
    assert_eq!(of(&w, cube), steel.name);
}

#[test]
fn a_material_dropped_on_a_tree_row_is_that_parts_own() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    let materials = simplesim_core::materials::starter_materials();
    let study = w.app.doc.active_study().unwrap().id;
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &materials[0]).unwrap();
    w.frames(3);
    let cube = w.part("Cube");
    let at = w.find("Cube").center();
    w.frame(vec![Event::PointerMoved(at)]);
    egui::DragAndDrop::set_payload(&w.ctx, materials[1].clone());
    w.frame(vec![Window::press(at, PointerButton::Primary, true)]);
    w.frame(vec![Window::press(at, PointerButton::Primary, false)]);
    w.frames(3);
    let p = w.app.doc.project();
    let s = p.study(study).unwrap();
    let of = |part| p.part_material(s, part).unwrap().0.name.clone();
    assert_eq!(of(cube), materials[1].name, "{:?}", w.app.error);
    assert_eq!(of(s.parts()[0]), materials[0].name);
}

#[test]
fn moving_the_only_part_previews_before_ok() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let [plate, _, _] = solids();
    w.import("plate.step", &build_step(&plate).unwrap());
    let part = w.part("plate");
    crate::editors::open_move_part(&mut w.app, part);
    w.frames(2);
    let Some(Editor::MovePart(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    e.moved[0] = "100".into();
    w.frames(3);
    // The plate is 60 mm long from 0, so its middle is now at 130.
    let drawn = crate::parts_scene::preview_of(&w.app, part).expect("a preview");
    assert!((drawn.center.x - 130.0).abs() < 1e-3, "{}", drawn.center);
    assert_eq!(w.app.doc.project().part(part).unwrap().placement, None);
    w.click(&format!("{} OK", egui_phosphor::regular::CHECK));
    w.ready();
    let moved = w.app.doc.project().part(part).unwrap().placement.unwrap();
    assert!((moved.offset.x - 100.0).abs() < 1e-9);
    w.app.doc.undo();
    w.ready();
    assert_eq!(w.app.doc.project().part(part).unwrap().placement, None);
}

#[test]
fn a_2d_study_takes_one_body_only_and_says_why() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let [plate, _, _] = solids();
    w.import("first.step", &build_step(&plate).unwrap());
    let first = w.part("first");
    let edge = |id| simplesim_core::SectionEdge {
        id: simplesim_core::EdgeId(id),
        kind: simplesim_core::EdgeKind::Line,
        length: 10.0,
        start: simplesim_core::Vec3::default(),
        end: simplesim_core::Vec3::new(10.0, 0.0, 0.0),
        midpoint: simplesim_core::Vec3::new(5.0, 0.0, 0.0),
        fingerprint: format!("e{id}"),
    };
    let flat = w
        .app
        .doc
        .apply(simplesim_core::Command::NewStudy2d {
            name: "Flat".into(),
            dimension: simplesim_core::Dimension::PlaneStress { thickness: 1.0 },
            part: first,
            section_name: "Shape".into(),
            source: simplesim_core::SectionSource::Plane {
                origin: simplesim_core::Vec3::default(),
                normal: simplesim_core::Vec3::new(0.0, 0.0, 1.0),
            },
            axes: simplesim_core::InPlaneAxes {
                u: simplesim_core::Vec3::new(1.0, 0.0, 0.0),
                v: simplesim_core::Vec3::new(0.0, 1.0, 0.0),
            },
            axis: None,
            edges: vec![edge(1), edge(2)],
        })
        .unwrap();
    w.app
        .doc
        .set_active_study(simplesim_core::StudyId(flat.created[1]));
    w.import(
        "three.step",
        &named_step(&solids(), &["Plate", "Block", "Cube"]),
    );
    w.find(import::ONE_PART_2D);
    let before = w.app.doc.project().clone();
    w.click("Import 3 parts");
    assert_eq!(w.app.doc.project(), &before);
    w.click("Block");
    w.click("Cube");
    // One body is taken as in 0.9.3: a 2D study with a shape of another part refuses it.
    w.click("Import 1 part");
    assert_eq!(w.app.doc.project(), &before);
    let why = w.app.error.clone().unwrap();
    assert!(why.contains("on different parts"), "{why}");
}

#[test]
fn replacing_an_assembly_file_shows_the_matches_and_undoes_in_one_step() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    let cube = w.part("Cube");
    let before = w.app.doc.project().clone();
    // The new file: the block is taller, the cube is gone and a pin is new.
    let [plate, _, _] = solids();
    let new = [
        plate,
        Solid::cuboid([5.0, 5.0, 10.0], [20.0, 20.0, 30.0]),
        Solid::cylinder([50.0, 30.0, 10.0], [0.0, 0.0, 12.0], 4.0),
    ];
    let bytes = named_step(&new, &["Plate", "Block", "Pin"]);
    // Read on the background thread, as after the file dialog.
    let dir = std::env::temp_dir().join(format!("simplesim-replace-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("three-2.step");
    std::fs::write(&path, &bytes).unwrap();
    let job = crate::reimport::Job::start(&path, before.clone(), cube).unwrap();
    w.app.setup.reimport.job = Some(job);
    w.until("the new file", |a| a.setup.reimport.job.is_none());
    let _ = std::fs::remove_dir_all(dir);
    let update = w.app.setup.reimport.bodies.as_ref().expect("an assembly");
    assert_eq!(crate::replace_window::to_choose(update), [cube]);
    w.find("Choose…");
    w.find("No clear match: please check");
    w.click("Choose…");
    w.click(crate::replace_window::GONE);
    w.click(&format!("{} Replace", egui_phosphor::regular::CHECK));
    w.ready();
    assert!(w.app.setup.reimport.bodies.is_none(), "{:?}", w.app.error);
    let names: Vec<&str> = w
        .app
        .doc
        .project()
        .parts
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["Plate", "Block", "Cube", "Pin"]);
    assert!(!w.study_parts().contains(&cube));
    assert!(w.study_parts().contains(&w.part("Pin")));
    w.app.doc.undo();
    assert_eq!(w.app.doc.project().parts, before.parts);
    assert_eq!(w.app.doc.project().studies, before.studies);
}

#[test]
fn a_loose_part_is_named_and_a_click_selects_it() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    // The block floats above the plate and the cube stands beside it: nothing joins them.
    let [plate, _, cube] = solids();
    let floating = Solid::cuboid([5.0, 5.0, 20.0], [20.0, 20.0, 15.0]);
    w.import(
        "loose.step",
        &named_step(&[plate, floating, cube], &["Plate", "Block", "Cube"]),
    );
    w.click("Import 3 parts");
    w.ready();
    let study = w.app.doc.active_study().unwrap().id;
    assert!(simplesim_core::assembly::joints_current(
        w.app.doc.project(),
        study
    ));
    let steel = simplesim_core::materials::starter_materials()[0].clone();
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &steel).unwrap();
    let plate = w.part("Plate");
    let face = w.top(plate).0;
    let target = simplesim_core::Target::Faces {
        part: plate,
        faces: vec![face],
    };
    w.app
        .doc
        .apply(simplesim_core::Command::AddFixture {
            study,
            name: "Base".into(),
            target: target.clone(),
            kind: simplesim_core::FixtureKind::Fixed,
        })
        .unwrap();
    w.app
        .doc
        .apply(simplesim_core::Command::AddLoad {
            study,
            name: "Push".into(),
            target,
            kind: simplesim_core::LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        })
        .unwrap();
    // The real Run button: it stops before it starts.
    w.frames(3);
    w.click(&format!("{} Run", egui_phosphor::regular::PLAY));
    w.until("the run to stop", |a| {
        matches!(a.run.status, crate::run::RunStatus::Failed(_))
    });
    // The message box names the parts; its button selects one.
    w.click("Select 'Cube'");
    assert_eq!(w.app.view.lit_part, Some(w.part("Cube")));
    assert_eq!(w.app.error, None);
    // The line at the bottom selects them too, one click after another.
    w.app.view.lit_part = None;
    let text = w
        .texts
        .iter()
        .find(|t| t.0.contains("is not held or joined"))
        .map(|t| t.1.center())
        .unwrap();
    w.click_at(text);
    assert_eq!(w.app.view.lit_part, Some(w.part("Block")));
    w.click_at(text);
    assert_eq!(w.app.view.lit_part, Some(w.part("Cube")));
}

#[test]
fn moving_a_part_finds_the_joints_again_in_the_same_undo_step() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    let study = w.app.doc.active_study().unwrap().id;
    let current = |w: &Window| simplesim_core::assembly::joints_current(w.app.doc.project(), study);
    let joints = |w: &Window| {
        w.app
            .doc
            .project()
            .study(study)
            .unwrap()
            .assembly
            .joints
            .len()
    };
    // The block stands on the plate.
    assert!(current(&w));
    assert_eq!(joints(&w), 1);
    let block = w.part("Block");
    crate::editors::open_move_part(&mut w.app, block);
    w.frames(2);
    let Some(Editor::MovePart(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    e.moved[2] = "40".into();
    w.frames(2);
    w.click(&format!("{} OK", egui_phosphor::regular::CHECK));
    w.joined();
    assert!(current(&w));
    assert_eq!(joints(&w), 0);
    w.app.doc.undo();
    assert!(current(&w));
    assert_eq!(joints(&w), 1);
    w.app.doc.redo();
    w.joined();
    assert_eq!(joints(&w), 0);
    w.app.doc.undo();
    // Taking a part out of the study too.
    let row = w.part("Cube");
    crate::layout::parts_tree::tick_part(&mut w.app, row, false);
    w.joined();
    assert!(current(&w));
}

#[test]
fn an_edit_made_while_the_joints_are_found_is_kept() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    let study = w.app.doc.active_study().unwrap().id;
    let current = |w: &Window| simplesim_core::assembly::joints_current(w.app.doc.project(), study);
    let joints = |w: &Window| {
        let s = w.app.doc.project().study(study).unwrap();
        s.assembly.joints.len()
    };
    assert_eq!(joints(&w), 1);
    let start = w.app.doc.project().clone();
    let block = w.part("Block");
    // Move the block; the search starts in the next frame and nothing waits for it.
    let place = simplesim_core::Placement {
        offset: simplesim_core::Vec3::new(0.0, 0.0, 40.0),
        ..Default::default()
    };
    let command = simplesim_core::Command::SetPartPlacement {
        part: block,
        placement: Some(place),
    };
    crate::part_edits::apply(&mut w.app.doc, vec![command]).unwrap();
    w.frame(Vec::new());
    assert!(w.app.joints.is_searching());
    assert!(!current(&w));
    // Run waits for the joints.
    w.app.start_run();
    assert!(
        w.app.status_note.contains("finding joints"),
        "{:?}",
        w.app.error
    );
    // A second edit while the search runs: its answer is for the old project.
    let steel = simplesim_core::materials::starter_materials()[0].clone();
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &steel).unwrap();
    w.joined();
    assert!(current(&w));
    assert_eq!(joints(&w), 0);
    let s = w.app.doc.project().study(study).unwrap().clone();
    assert!(w.app.doc.project().part_material(&s, block).is_some());
    assert_eq!(
        w.app.doc.project().part(block).unwrap().placement,
        Some(place)
    );
    // Undo the material: the block stays moved, and its joints are found for that step.
    w.app.doc.undo();
    w.joined();
    assert!(current(&w));
    assert_eq!(joints(&w), 0);
    assert!(
        w.app.doc.session().can_redo(),
        "the material can still be redone"
    );
    // Undo the move: everything is as at the start.
    w.app.doc.undo();
    w.joined();
    assert_eq!(w.app.doc.project(), &start);
    w.app.doc.redo();
    w.app.doc.redo();
    w.joined();
    assert!(current(&w));
    assert!(
        w.app
            .doc
            .project()
            .material_cell(s.material_cell)
            .unwrap()
            .material
            .is_some()
    );
}
