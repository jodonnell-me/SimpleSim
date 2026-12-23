//! Window tests of the fine model screens (0.9.5): they run the real frame code, click what
//! is on screen and read what it did.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Event, Modifiers, PointerButton, pos2};
use glam::Vec3;
use simplesim_core::adaptive::{SizeField, StudyMesher};
use simplesim_core::fine_piece::{AreaMesh, AreaToMesh};
use simplesim_core::fine_results::BoxSide;
use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::{
    Command, DisplayUnits, ElementOrder, FineBox, FineMesh, FineModelId, FixtureKind, LoadKind,
    Magnitude, MeshSettings, MeshSize, Part, StudyId, Target, Vec3 as V,
};
use simplesim_mesh::{GmshMesher, Solid, build_step};
use simplesim_solver::FullRunKind;

use crate::editors::Editor;
use crate::editors::fine_model::{COVERS_WHOLE, FineModelEditor};
use crate::parts_window_tests::{Window, gmsh};
use crate::settings::UiMode;
use crate::status::UiStudyStatus;
use crate::testing::WaitForGmsh;

const CHECK: &str = egui_phosphor::regular::CHECK;
const X: &str = egui_phosphor::regular::X;

/// A plate with a hole, held at one end and pulled at the other. Draft mesh, as new
/// studies have.
pub(super) fn plate() -> Window {
    let mut w = Window::new();
    let solid = Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]).cut(Solid::cylinder(
        [50.0, 25.0, -1.0],
        [0.0, 0.0, 12.0],
        8.0,
    ));
    w.import("plate.step", &build_step(&solid).unwrap());
    let study = study_id(&w);
    let steel = simplesim_core::materials::starter_materials().remove(0);
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &steel).unwrap();
    let part = w.app.doc.project().parts[0].id;
    let end = |high: bool| {
        let p = &w.app.doc.project().parts[0];
        let face = (p.faces.iter())
            .filter(|f| f.normal.is_some_and(|n| n.x.abs() > 0.9))
            .find(|f| (f.centroid.x > 50.0) == high)
            .unwrap();
        Target::Faces {
            part,
            faces: vec![face.id],
        }
    };
    let commands = [
        Command::AddFixture {
            study,
            name: "Wall".into(),
            target: end(false),
            kind: FixtureKind::Fixed,
        },
        Command::AddLoad {
            study,
            name: "Pull".into(),
            target: end(true),
            kind: LoadKind::Pressure {
                value: Magnitude::Value(-10.0),
            },
        },
    ];
    for c in commands {
        w.app.doc.apply(c).unwrap();
    }
    w.app.settings.auto_rerun = false;
    w.frames(3);
    w
}

pub(super) fn study_id(w: &Window) -> StudyId {
    w.app.doc.active_study().unwrap().id
}

fn models(w: &Window) -> Vec<FineModelId> {
    let study = w.app.doc.active_study().unwrap();
    study.fine_models.iter().map(|f| f.id).collect()
}

/// A box of side `side` round the edge of the hole.
pub(super) fn box_at_hole(side: f64) -> FineBox {
    FineBox {
        centre: V::new(50.0, 33.0, 5.0),
        size: V::new(side, side, 20.0),
    }
}

pub(super) fn add(w: &mut Window, area: FineBox) -> FineModelId {
    let command = Command::AddFineModel {
        study: study_id(w),
        name: String::new(),
        area,
        mesh: FineMesh::default(),
        cut_limit: 0.05,
    };
    let done = w.app.doc.apply(command).unwrap();
    w.frames(3);
    FineModelId(done.created[0])
}

pub(super) fn set_element(w: &mut Window, element: ElementOrder) {
    let study = study_id(w);
    let settings = MeshSettings {
        element,
        ..MeshSettings::default()
    };
    w.app
        .doc
        .apply(Command::SetMeshSettings { study, settings })
        .unwrap();
    w.frames(3);
}

/// Switches the load off or on: a change of the full study.
pub(super) fn toggle_load(w: &mut Window, off: bool) {
    let study = w.app.doc.active_study().unwrap();
    let cell = w.app.doc.project().load_cell(study.load_cell).unwrap();
    let id = cell.loads[0].id.0;
    w.app
        .doc
        .apply(Command::SetSuppressed {
            id,
            suppressed: off,
        })
        .unwrap();
    w.frames(3);
}

pub(super) fn finish_run(w: &mut Window) {
    w.until("the run", |a| !a.run.is_running());
}

pub(super) fn run_study(w: &mut Window) {
    w.app.start_run();
    finish_run(w);
    assert_eq!(w.app.error, None);
}

pub(super) fn run_fine(w: &mut Window, id: FineModelId) {
    crate::fine::run(&mut w.app, id);
    finish_run(w);
}

fn status(w: &Window, id: FineModelId) -> UiStudyStatus {
    crate::fine::status(&w.app, id)
}

fn editor(w: &Window) -> &FineModelEditor {
    match &w.app.setup.editor {
        Some(Editor::FineModel(e)) => e,
        _ => panic!("no fine model editor: {}", w.app.status_note),
    }
}

fn editor_mut(w: &mut Window) -> &mut FineModelEditor {
    match &mut w.app.setup.editor {
        Some(Editor::FineModel(e)) => e,
        _ => panic!("no fine model editor"),
    }
}

/// The text on screen that starts with `start`.
fn starting(w: &Window, start: &str) -> String {
    let found = w.texts.iter().find(|(t, _)| t.starts_with(start));
    let all: Vec<&str> = w.texts.iter().map(|t| t.0.as_str()).collect();
    found
        .unwrap_or_else(|| panic!("nothing starts with '{start}': {all:?}"))
        .0
        .clone()
}

fn ok(w: &mut Window) {
    w.click(&format!("{CHECK} OK"));
}

#[test]
fn look_closer_on_a_hot_spot_suggests_a_box_and_adding_it_is_one_undo_step() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    assert!(!w.shows("Fine models"), "no folder before there is one");
    run_study(&mut w);
    // Tall enough for the list of hot spots at the foot of the tab.
    w.size.y = 1600.0;
    w.frames(3);
    let header = starting(&w, "Hot spots");
    w.click(&header);
    let first = starting(&w, "1  ");
    w.click(&first);
    // The mesh hint higher up can have a button with the same words, for its faces.
    let below = w.find(&first).bottom();
    let button = (w.texts.iter())
        .find(|(t, r)| t == crate::fine::LOOK_CLOSER && r.top() > below)
        .unwrap()
        .1;
    w.click_at(button.center());
    let e = editor(&w);
    assert_eq!(e.name, "Fine model 1");
    assert!(e.edit.is_none() && !e.covers_part());
    let hot = w.app.results.hot_rows().unwrap()[0].spot.point;
    let (lo, hi) = e.area.bounds();
    assert!(
        (0..3).all(|k| lo[k] <= hot[k] && hot[k] <= hi[k]),
        "{hot:?}"
    );
    // Of the point, not of faces: at most 10 % of the part's diagonal (112.2 mm) to each side
    // along the plate.
    assert!((0..2).all(|k| hi[k] - lo[k] < 22.5), "{lo:?} {hi:?}");
    // Simple mode: the box, no typed values, no mesh choice.
    assert!(w.shows("Size: ") && !w.shows("Centre (") && !w.shows("Cut check"));
    assert!(models(&w).is_empty(), "nothing before OK");
    ok(&mut w);
    assert!(w.app.setup.editor.is_none());
    assert_eq!(models(&w).len(), 1);
    w.find("Fine models");
    w.find("Fine model 1");
    assert_eq!(status(&w, models(&w)[0]), UiStudyStatus::NeedsReRun);
    assert!(!w.app.run.is_running(), "adding does not run it");
    w.app.undo();
    w.frames(3);
    assert!(models(&w).is_empty() && !w.shows("Fine models"));
    w.app.redo();
    w.frames(3);
    assert_eq!(models(&w).len(), 1);
}

/// Clicks at `at` and replaces what the text field there holds, key by key.
fn type_at(w: &mut Window, at: egui::Pos2, text: &str) {
    w.click_at(at);
    let select_all = Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    w.frame(vec![select_all]);
    w.frame(vec![Event::Text(text.into())]);
    w.frames(2);
}

/// The middle of the field to the right of a label.
fn right_of(w: &Window, label: &str) -> egui::Pos2 {
    let r = w.find(label);
    pos2(r.right() + 16.0, r.center().y)
}

#[test]
fn typed_values_are_in_display_units_and_edit_and_delete_are_one_undo_step_each() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    w.app.settings.mode = UiMode::Advanced;
    let id = add(&mut w, box_at_hole(20.0));
    crate::fine::edit(&mut w.app, id);
    w.frames(3);
    assert_eq!(editor(&w).size, ["20", "20", "20"]);
    // Nothing changed: OK leaves no undo step.
    let undo = w.app.doc.undo_description().map(str::to_owned);
    ok(&mut w);
    assert_eq!(w.app.doc.undo_description(), undo.as_deref());

    w.app
        .doc
        .apply(Command::SetDisplayUnits {
            units: DisplayUnits::Ips,
        })
        .unwrap();
    w.frames(2);
    let before = w.app.doc.project().clone();
    crate::fine::edit(&mut w.app, id);
    w.frames(3);
    w.find("Centre (in)");
    assert_eq!(editor(&w).centre[0], "1.9685");
    let name = w.find("Fine model 1").center();
    type_at(&mut w, name, "Hole");
    // The centre along X, typed in inches.
    let centre = w.find("1.9685").center();
    type_at(&mut w, centre, "2");
    w.click("Automatic element size");
    let size = right_of(&w, "Element size");
    type_at(&mut w, size, "0.05");
    w.click("Draft (fast)");
    let limit = right_of(&w, "Cut check: warn above");
    type_at(&mut w, limit, "8");
    ok(&mut w);
    assert_eq!(w.app.error, None);
    let (_, f) = w.app.doc.project().fine_model(id).unwrap();
    assert_eq!(f.name, "Hole");
    assert!((f.area.centre.x - 50.8).abs() < 1e-9, "{:?}", f.area);
    // What was not typed over is exactly as it was.
    assert_eq!(
        (f.area.centre.y, f.area.size),
        (33.0, box_at_hole(20.0).size)
    );
    assert_eq!(f.mesh.element, ElementOrder::Linear);
    assert!(matches!(f.mesh.size, MeshSize::Value { size } if (size - 1.27).abs() < 1e-9));
    assert!((f.cut_limit - 0.08).abs() < 1e-12);
    // One undo step for all of it.
    w.app.undo();
    w.frames(3);
    assert_eq!(w.app.doc.project(), &before);
    w.app.redo();
    w.frames(3);
    let after = w.app.doc.project().clone();

    // A box with no size cannot be kept; Cancel changes nothing.
    crate::fine::edit(&mut w.app, id);
    w.frames(3);
    editor_mut(&mut w).size[0] = "0".into();
    w.frames(2);
    w.find("The sizes of the box must be above zero.");
    w.click(&format!("{X} Cancel"));
    assert_eq!(w.app.doc.project(), &after);

    // Rename and Delete from the tree's menu.
    right_click(&mut w, "Hole");
    w.click("Rename");
    w.find("Rename fine model");
    w.click(&format!("{X} Cancel"));
    right_click(&mut w, "Hole");
    w.click("Delete");
    assert!(models(&w).is_empty() && !w.shows("Fine models"));
    w.app.undo();
    w.frames(3);
    assert_eq!(w.app.doc.project(), &after);
}

fn right_click(w: &mut Window, text: &str) {
    let at = w.find(text).center();
    w.click_with(at, PointerButton::Secondary);
}

#[test]
fn a_side_of_the_box_drags_in_the_view_and_a_box_over_the_whole_part_is_said() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    // Looking straight down: X to the right.
    w.look_down();
    let id = add(&mut w, box_at_hole(20.0));
    crate::fine::edit(&mut w.app, id);
    w.frames(3);
    let before = editor(&w).area;
    let from = crate::fine::box_view::handle_at(&w.app, BoxSide::XHigh).unwrap();
    let further = crate::fine::box_view::side_middle(&before, BoxSide::XHigh);
    // Where the handle would be 10 mm further along X.
    let to = w.on_screen(Vec3::new(
        further[0] as f32 + 10.0,
        further[1] as f32,
        further[2] as f32,
    ));
    let camera = w.app.view.camera.rot;
    drag(&mut w, from, to);
    let after = editor(&w).area;
    assert_eq!(w.app.view.camera.rot, camera, "the view does not turn");
    let (b, a) = (before.bounds(), after.bounds());
    assert_eq!(
        (a.0, a.1[1], a.1[2]),
        (b.0, b.1[1], b.1[2]),
        "one side only"
    );
    assert!((a.1[0] - b.1[0] - 10.0).abs() < 1.0, "{a:?}");
    assert_eq!(w.app.doc.project().fine_model(id).unwrap().1.area, before);
    assert!(!w.shows(COVERS_WHOLE));
    for side in BoxSide::ALL {
        let out = if side.is_high() { 200.0 } else { -200.0 };
        editor_mut(&mut w).drag_side(side, out, 0.1);
    }
    w.frames(3);
    w.find(COVERS_WHOLE);
    ok(&mut w);
    let (_, f) = w.app.doc.project().fine_model(id).unwrap();
    assert!(f.area.size.x > 400.0);
}

fn drag(w: &mut Window, from: egui::Pos2, to: egui::Pos2) {
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    w.frame(vec![Event::PointerMoved(from)]);
    w.frame(vec![Event::PointerMoved(from)]);
    w.frame(vec![press(from, true)]);
    for k in 1..=5 {
        w.frame(vec![Event::PointerMoved(
            from + (to - from) * (k as f32 / 5.0),
        )]);
    }
    w.frame(vec![press(to, false)]);
    w.frames(3);
}

/// Which faces the mesh hint marks depends on the mesh. With a large one among them the box
/// round them would be the whole part: then it is round the worst place.
#[test]
fn the_mesh_hint_never_suggests_the_whole_part() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    let faces: Vec<_> = (w.app.doc.project().parts[0].faces.iter())
        .map(|f| f.id)
        .collect();
    crate::fine::look_closer_hint(&mut w.app, &faces, Some([50.0, 17.0, 5.0]));
    w.frames(3);
    let (lo, hi) = editor(&w).area.bounds();
    assert!(!editor(&w).covers_part());
    assert!(lo[0] > 38.0 && hi[0] < 62.0 && lo[1] < 17.0 && hi[1] > 17.0);
    // Small faces: round all of them, as in the menu of a face.
    let hole = (w.app.doc.project().parts[0].faces.iter())
        .find(|f| f.radius.is_some())
        .unwrap()
        .id;
    crate::fine::look_closer_hint(&mut w.app, &[hole], Some([50.0, 17.0, 5.0]));
    w.frames(3);
    let (lo, hi) = editor(&w).area.bounds();
    assert!(lo[1] < 17.0 && hi[1] > 33.0 && !editor(&w).covers_part());
}

#[test]
fn the_face_menu_looks_closer_at_the_selected_faces() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    w.look_down();
    let at = w.on_screen(Vec3::new(20.0, 25.0, 10.0));
    w.click_with(at, PointerButton::Secondary);
    w.click(crate::fine::LOOK_CLOSER);
    // The whole top face is picked: the box round it covers the part, and says so.
    w.find(COVERS_WHOLE);
    w.click(&format!("{X} Cancel"));
    // The round face of the hole gives a box round the hole.
    let hole = (w.app.doc.project().parts[0].faces.iter())
        .find(|f| f.radius.is_some())
        .unwrap()
        .id;
    crate::fine::look_closer_faces(&mut w.app, &[hole]);
    w.frames(3);
    let (lo, hi) = editor(&w).area.bounds();
    assert!(lo[0] < 42.0 && hi[0] > 58.0 && lo[1] < 17.0 && hi[1] > 33.0);
    assert!(lo[0] > 0.0 && hi[0] < 100.0 && !editor(&w).covers_part());
}

#[test]
fn a_run_runs_the_full_study_first_and_changes_mark_what_they_change() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    set_element(&mut w, ElementOrder::Quadratic);
    let study = study_id(&w);
    let a = add(&mut w, box_at_hole(20.0));
    let b = add(&mut w, box_at_hole(26.0));
    assert!(crate::fine::needs_full_run(&w.app, a));
    w.click_last(&format!("{} Run", egui_phosphor::regular::PLAY));
    assert_eq!(w.app.run.running_fine(), Some(b), "the button of its row");
    finish_run(&mut w);
    assert_eq!(w.app.error, None);
    let message = "Study 'Study 1' had no results yet, so it was run first.";
    assert_eq!(w.app.status_note, message);
    w.find(message);
    // The full run is the study's result; the fine model's results are shown.
    assert!(w.app.store.is_fresh(w.app.doc.project(), study));
    assert_eq!(w.app.results.fine_model(), Some(b));
    assert_eq!(status(&w, b), UiStudyStatus::UpToDate);
    w.find("Showing: Fine model 2");
    starting(&w, "Difference at the cut: ");
    w.find("Loads and fixtures in the area");
    starting(
        &w,
        &format!("{} Wall: outside the area", egui_phosphor::regular::LOCK),
    );
    w.find("Change them in the full study.");
    let stored = w.app.fine.results(b).unwrap();
    assert_eq!(stored.full_run, FullRunKind::Own);
    assert!(stored.full.is_some());
    // The Reactions table counts the force through the cut, so that it balances.
    let mut table = crate::results::reactions::table(&stored.results);
    let share = stored.results.checks.force_balance;
    table.add_cut(stored.outcome.cut_force, stored.outcome.cut_moment, share);
    assert!(table.balance_share < 1e-3, "{}", table.balance_share);
    // A cut face has no number that the user knows.
    w.app.results.refresh_hot_spots();
    let places: Vec<String> = (w.app.results.hot_rows().unwrap().iter())
        .map(|r| r.place.clone())
        .collect();
    assert!(
        !places.iter().any(|p| p.contains("face 4000000")),
        "{places:?}"
    );

    // The second one needs no full run.
    assert!(!crate::fine::needs_full_run(&w.app, a));
    let full = Arc::clone(&w.app.store.get(study).unwrap().results);
    run_fine(&mut w, a);
    assert!(Arc::ptr_eq(&full, &w.app.store.get(study).unwrap().results));
    assert_eq!(w.app.fine.results(a).unwrap().message, None);

    // Name and limit change nothing.
    let command = Command::UpdateFineModel {
        id: a,
        name: "Other".into(),
        area: box_at_hole(20.0),
        mesh: FineMesh::default(),
        cut_limit: 0.2,
    };
    w.app.doc.apply(command).unwrap();
    w.frames(3);
    assert_eq!(status(&w, a), UiStudyStatus::UpToDate);
    // The box: that fine model only.
    let command = Command::UpdateFineModel {
        id: a,
        name: "Other".into(),
        area: box_at_hole(22.0),
        mesh: FineMesh::default(),
        cut_limit: 0.2,
    };
    w.app.doc.apply(command).unwrap();
    w.frames(3);
    assert_eq!(status(&w, a), UiStudyStatus::NeedsReRun);
    assert_eq!(status(&w, b), UiStudyStatus::UpToDate);
    assert!(w.app.store.is_fresh(w.app.doc.project(), study));
    // Old results are not shown as current.
    w.find(crate::fine::OUT_OF_DATE);
    assert!(!w.app.view.showing_results());

    // The full study: its results and every fine model.
    toggle_load(&mut w, true);
    assert_eq!(status(&w, b), UiStudyStatus::NeedsReRun);
    assert!(!w.app.store.is_fresh(w.app.doc.project(), study));
    w.app.undo();
    w.frames(3);
    assert_eq!(status(&w, b), UiStudyStatus::UpToDate);
    w.click("Results");
    assert_eq!(w.app.results.fine_model(), None, "back to the full study");
    w.click("Fine model 2");
    assert_eq!(w.app.results.fine_model(), Some(b));
    // The "Results" row goes back to the study.
    w.click("Results");
    assert_eq!(w.app.results.fine_model(), None);
}

#[test]
fn changes_never_start_a_fine_model_or_a_full_run_of_one() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    w.app.settings.auto_rerun = true;
    let a = add(&mut w, box_at_hole(20.0));
    let command = Command::UpdateFineModel {
        id: a,
        name: "Fine model 1".into(),
        area: box_at_hole(24.0),
        mesh: FineMesh::default(),
        cut_limit: 0.05,
    };
    w.app.doc.apply(command).unwrap();
    // Longer than the wait before an automatic re-run: the study never ran.
    let start = Instant::now();
    while start.elapsed() < crate::auto_rerun::DEBOUNCE + Duration::from_millis(500) {
        w.frame(Vec::new());
        assert!(!w.app.run.is_running());
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_draft_study_keeps_its_draft_results_and_its_mesh_setting() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    let study = study_id(&w);
    run_study(&mut w);
    let draft = Arc::clone(&w.app.store.get(study).unwrap().results);
    assert!(!draft.mesh.is_quadratic());
    let id = add(&mut w, box_at_hole(20.0));
    crate::fine::edit(&mut w.app, id);
    w.frames(3);
    w.find(crate::fine::DRAFT_NOTE);
    w.click(&format!("{X} Cancel"));
    run_fine(&mut w, id);
    assert_eq!(w.app.error, None);
    assert!(
        w.app.status_note.contains("set to draft quality"),
        "{}",
        w.app.status_note
    );
    w.find(&w.app.status_note.clone());
    starting(
        &w,
        "The full study is set to draft quality. The fine model and its",
    );
    assert!(Arc::ptr_eq(
        &draft,
        &w.app.store.get(study).unwrap().results
    ));
    let cell = w.app.doc.project().study(study).unwrap().mesh_cell;
    let settings = &w.app.doc.project().mesh_cell(cell).unwrap().settings;
    assert_eq!(settings.element, ElementOrder::Linear);
    let high = Arc::clone(w.app.fine.high_quality(study).unwrap());
    assert!(high.mesh.is_quadratic());
    assert_eq!(
        w.app.fine.results(id).unwrap().full_run,
        FullRunKind::HighQuality
    );
    // A later fine model uses it.
    let second = add(&mut w, box_at_hole(24.0));
    assert!(!crate::fine::needs_full_run(&w.app, second));
    run_fine(&mut w, second);
    assert!(Arc::ptr_eq(&high, w.app.fine.high_quality(study).unwrap()));
    // Out of date: dropped.
    toggle_load(&mut w, true);
    assert!(w.app.fine.high_quality(study).is_none());
    assert_eq!(status(&w, id), UiStudyStatus::NeedsReRun);
}

/// Where a run is stopped.
#[derive(Clone, Copy, PartialEq)]
enum CancelIn {
    FullRun,
    FineRun,
}

/// Gmsh, with Cancel pressed at a known place.
struct Cancelling(CancelIn);

impl StudyMesher for Cancelling {
    fn mesh_part(
        &self,
        part: &Part,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        if self.0 == CancelIn::FullRun {
            control.cancel();
        }
        GmshMesher.mesh_part(part, settings, sizes, control)
    }

    fn mesh_section(
        &self,
        part: &Part,
        section: &simplesim_core::Section,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        GmshMesher.mesh_section(part, section, settings, sizes, control)
    }

    fn mesh_area(
        &self,
        part: &Part,
        job: &AreaToMesh,
        control: &RunControl,
    ) -> Result<AreaMesh, String> {
        if self.0 == CancelIn::FineRun {
            control.cancel();
        }
        GmshMesher.mesh_area(part, job, control)
    }
}

#[test]
fn cancel_in_either_run_keeps_what_finished() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    set_element(&mut w, ElementOrder::Quadratic);
    let study = study_id(&w);
    let id = add(&mut w, box_at_hole(20.0));

    w.app.run.test_mesher = Some(Arc::new(Cancelling(CancelIn::FullRun)));
    run_fine(&mut w, id);
    assert_eq!(w.app.status_note, "Run cancelled");
    assert_eq!(w.app.error, None);
    assert!(w.app.store.get(study).is_none());
    assert!(w.app.fine.results(id).is_none());
    assert_eq!(status(&w, id), UiStudyStatus::NeedsReRun);

    w.app.run.test_mesher = Some(Arc::new(Cancelling(CancelIn::FineRun)));
    run_fine(&mut w, id);
    assert_eq!(w.app.status_note, "Run cancelled");
    assert!(
        w.app.store.is_fresh(w.app.doc.project(), study),
        "the full run finished"
    );
    assert!(w.app.fine.results(id).is_none());
    assert_eq!(status(&w, id), UiStudyStatus::NeedsReRun);
}

#[test]
fn a_failed_run_says_why_and_the_full_run_is_kept() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    set_element(&mut w, ElementOrder::Quadratic);
    let study = study_id(&w);
    let off = FineBox {
        centre: V::new(5000.0, 0.0, 0.0),
        size: V::new(10.0, 10.0, 10.0),
    };
    let id = add(&mut w, off);
    run_fine(&mut w, id);
    assert!(
        w.app
            .error
            .as_deref()
            .is_some_and(|e| e.contains("misses the part"))
    );
    assert_eq!(status(&w, id), UiStudyStatus::Failed);
    assert!(w.app.store.is_fresh(w.app.doc.project(), study));
}

#[test]
fn what_happens_while_it_runs_is_respected() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    set_element(&mut w, ElementOrder::Quadratic);
    let study = study_id(&w);

    // Changed while running: the results are not current.
    let id = add(&mut w, box_at_hole(20.0));
    crate::fine::run(&mut w.app, id);
    assert!(w.app.run.is_running());
    toggle_load(&mut w, true);
    finish_run(&mut w);
    assert_eq!(w.app.error, None);
    assert_eq!(status(&w, id), UiStudyStatus::NeedsReRun);
    toggle_load(&mut w, false);
    assert_eq!(status(&w, id), UiStudyStatus::UpToDate);

    // Deleted while running.
    let other = add(&mut w, box_at_hole(24.0));
    crate::fine::run(&mut w.app, other);
    w.app.doc.apply(Command::Delete { id: other.0 }).unwrap();
    finish_run(&mut w);
    assert_eq!(
        w.app.status_note,
        "The fine model was deleted while it ran."
    );
    assert!(w.app.fine.results(other).is_none());

    // A copy of the study has copies of the fine models, without results.
    let done = w
        .app
        .doc
        .apply(Command::DuplicateStudy {
            study,
            name: "Copy".into(),
        })
        .unwrap();
    let copy = StudyId(done.created[0]);
    w.app.doc.set_active_study(copy);
    w.frames(3);
    let copied = models(&w);
    assert_eq!(copied.len(), 1);
    assert_ne!(copied[0], id);
    assert_eq!(status(&w, copied[0]), UiStudyStatus::NeedsReRun);

    // The study of the running fine model deleted.
    toggle_load(&mut w, true);
    toggle_load(&mut w, false);
    crate::fine::run(&mut w.app, copied[0]);
    w.app.doc.apply(Command::Delete { id: copy.0 }).unwrap();
    finish_run(&mut w);
    assert_eq!(w.app.error, None);
    assert!(w.app.store.get(copy).is_none() && w.app.fine.results(copied[0]).is_none());
    assert!(w.app.fine.high_quality(copy).is_none());
}

#[test]
fn a_study_that_cannot_have_fine_models_says_why_and_stays_unchanged() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    let study = study_id(&w);
    let why = crate::fine::refusal(w.app.doc.project(), w.app.doc.active_study().unwrap()).unwrap();
    assert!(why.contains("several parts"), "{why}");
    let before = w.app.doc.project().clone();
    crate::fine::add(&mut w.app, study);
    w.frames(3);
    assert!(w.app.setup.editor.is_none());
    assert_eq!(w.app.status_note, why);
    let results = w.find("Results").center();
    w.click_with(results, PointerButton::Secondary);
    w.click("Add fine model…");
    assert!(w.app.setup.editor.is_none(), "the entry is grey");
    assert_eq!(w.app.doc.project(), &before);

    let mut w = Window::new();
    let flat =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plate-2d.ssim");
    w.app.open_path(&flat);
    w.frames(3);
    let why = crate::fine::refusal(w.app.doc.project(), w.app.doc.active_study().unwrap()).unwrap();
    assert!(why.contains("is 2D"), "{why}");
}
