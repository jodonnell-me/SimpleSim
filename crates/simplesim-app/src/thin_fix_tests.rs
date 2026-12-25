//! Window tests of the corrections after the review of the 0.9.6 shell and beam screens.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use simplesim_core::cross_section::SectionShape;
use simplesim_core::{
    BeamId, BeamPointId, Command, CrossSectionId, DisplayUnits, FaceId, FrameId, PartId, StudyId,
    Target, Vec3,
};
use simplesim_mesh::{Solid, build_step};

use crate::actions::Action;
use crate::editors::{Editor, handle_action};
use crate::parts_window_tests::{Window, gmsh};
use crate::settings::UiMode;
use crate::testing::WaitForGmsh;
use crate::thin_scene::frame_part;
use crate::view3d::ViewEvent;
use crate::view3d::thin::point_face;

const CHECK: &str = egui_phosphor::regular::CHECK;

fn ok(w: &mut Window) {
    w.click(&format!("{CHECK} OK"));
    w.joined();
}

fn section(w: &mut Window) -> CrossSectionId {
    let made = w
        .app
        .doc
        .apply(Command::AddCrossSection {
            name: "Bar".into(),
            shape: SectionShape::RoundBar { diameter: 20.0 },
        })
        .unwrap();
    CrossSectionId(made.created[0])
}

fn beams(w: &mut Window) -> &mut crate::editors::BeamEditor {
    match w.app.setup.editor.as_mut() {
        Some(Editor::Beams(e)) => e,
        _ => panic!("the Beams editor is not open"),
    }
}

fn draw_points(w: &mut Window, points: &[[f64; 3]]) {
    for p in points {
        beams(w).place(Vec3::new(p[0], p[1], p[2]));
    }
    w.frames(3);
}

/// Two beams in an L with a section, in the project.
fn frame_of_two(w: &mut Window) -> FrameId {
    let section = section(w);
    crate::editors::open_beams(&mut w.app, None);
    beams(w).section = Some(section);
    draw_points(
        w,
        &[[0.0, 0.0, 0.0], [0.0, 0.0, 300.0], [200.0, 0.0, 300.0]],
    );
    ok(w);
    w.app.doc.project().frames[0].id
}

/// The same in a study that has beams only.
fn beams_only(w: &mut Window) -> (FrameId, StudyId) {
    let frame = frame_of_two(w);
    let study = w.app.doc.active_study().unwrap().id;
    (frame, study)
}

fn steel(w: &mut Window, study: StudyId) {
    let steel = simplesim_core::materials::starter_materials().remove(0);
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &steel).unwrap();
}

fn click_on(w: &mut Window, frame: FrameId, face: FaceId) {
    w.app.view.push_event(ViewEvent::FaceClick {
        part: frame_part(frame),
        face: Some(face),
        add: false,
        hide: false,
    });
    w.frames(2);
}

fn right_click(w: &mut Window, text: &str) {
    let at = w.find(text).center();
    w.click_with(at, PointerButton::Secondary);
}

fn ctrl(w: &mut Window, key: Key) {
    let modifiers = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    for pressed in [true, false] {
        w.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }]);
    }
    w.frames(2);
}

/// The texts holding `value` that reach out of the box they are drawn in, and how many such
/// texts there are.
fn cut_off(w: &mut Window, value: &str) -> (usize, Vec<String>) {
    fn texts(shape: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect, Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_string(),
                t.galley.rect.translate(t.pos.to_vec2()),
                clip,
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, clip, out)),
            _ => {}
        }
    }
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, w.size)),
        ..Default::default()
    };
    let app = &mut w.app;
    let mut output = w.ctx.run_ui(input, |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    output.textures_delta.clear();
    let mut all = Vec::new();
    for c in &output.shapes {
        texts(&c.shape, c.clip_rect, &mut all);
    }
    let found: Vec<_> = all.into_iter().filter(|t| t.0 == value).collect();
    let bad = (found.iter())
        .filter(|(_, r, clip)| r.min.x < clip.min.x - 0.5 || r.max.x > clip.max.x + 0.5)
        .map(|(t, r, clip)| format!("{t}: {r:?} in {clip:?}"))
        .collect();
    (found.len(), bad)
}

fn whole(w: &mut Window, value: &str) {
    let (n, bad) = cut_off(w, value);
    assert!(n > 0, "'{value}' is not on screen: {:?}", w.texts);
    assert!(bad.is_empty(), "{bad:?}");
}

fn units(w: &mut Window, units: DisplayUnits) {
    w.app.doc.apply(Command::SetDisplayUnits { units }).unwrap();
    w.frames(2);
}

// 1. No number box cuts a number off.
#[test]
fn the_points_list_and_the_section_sizes_show_whole_numbers() {
    let mut w = Window::new();
    let frame = frame_of_two(&mut w);
    crate::editors::open_beams(&mut w.app, Some(frame));
    // The first row of the list, which is in sight without scrolling.
    let far = Vec3::new(-1234.567, 12345.67, 600.0);
    beams(&mut w).draft.points[0].position = far;
    beams(&mut w).typed = ["-1234.567".into(), "12345.67".into(), "23.622047".into()];
    beams(&mut w).plane_at = "-1234.567".into();
    w.frames(2);
    w.click("Points (3)");
    w.frames(6);
    for value in ["-1234.567", "12345.67", "23.622047", "600"] {
        whole(&mut w, value);
    }
    // In inches: rounded on screen, whole, and the stored value unchanged.
    w.app.setup.editor = None;
    w.app.setup.drawing = None;
    units(&mut w, DisplayUnits::Ips);
    crate::editors::open_beams(&mut w.app, Some(frame));
    beams(&mut w).draft.points[0].position = far;
    w.frames(3);
    // The list is still unfolded.
    w.frames(6);
    for value in ["-48.605", "486.05", "23.62205"] {
        whole(&mut w, value);
    }
    assert_eq!(beams(&mut w).draft.points[0].position, far);

    w.app.setup.editor = None;
    w.app.setup.drawing = None;
    crate::editors::open_cross_section(&mut w.app, None);
    if let Some(Editor::CrossSection(e)) = w.app.setup.editor.as_mut() {
        e.sizes[0] = "-1234.567".into();
        e.sizes[1] = "23.622047".into();
    }
    w.frames(3);
    whole(&mut w, "-1234.567");
    whole(&mut w, "23.622047");
}

/// An L-shaped sheet and the two faces inside the L.
fn bracket(w: &mut Window, thickness: f64) -> (PartId, Vec<FaceId>) {
    let t = thickness;
    let outline = vec![
        [0.0, 0.0],
        [800.0, 0.0],
        [800.0, t],
        [t, t],
        [t, 600.0],
        [0.0, 600.0],
    ];
    let bytes = build_step(&Solid::prism(outline, 0.0, 500.0)).unwrap();
    w.import("bracket.step", &bytes);
    let part = w.part("bracket");
    let inner = (w.app.doc.project().part(part).unwrap().faces.iter())
        .filter(|f| {
            let c = f.centroid;
            f.normal
                .is_some_and(|n| (n.y > 0.9 && c.y < t + 1.0) || (n.x > 0.9 && c.x < t + 1.0))
        })
        .map(|f| f.id)
        .collect::<Vec<_>>();
    assert_eq!(inner.len(), 2);
    (part, inner)
}

fn measured(w: &mut Window) {
    w.until(
        "the thickness",
        |a| !matches!(&a.setup.editor, Some(Editor::Shell(e)) if e.is_measuring()),
    );
}

#[test]
fn the_shell_editor_shows_the_whole_measured_thickness_and_keeps_the_exact_value() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let (part, faces) = bracket(&mut w, 2.0);
    units(&mut w, DisplayUnits::Ips);
    crate::editors::shell::open(&mut w.app, part, None);
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.faces.extend(faces.iter().copied());
    }
    w.frames(2);
    measured(&mut w);
    // The grey measured value.
    whole(&mut w, "0.07874");
    for value in ["-1234.567", "12345.67", "23.622047"] {
        if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
            e.typed.insert(faces[0], value.into());
            e.all = value.into();
        }
        w.frames(3);
        whole(&mut w, value);
    }
    // A typed thickness that is shown rounded stays exactly what was stored.
    let mm = 25.4 * 0.078_740_157_48;
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.typed.clear();
        e.typed.insert(faces[0], "0.07874015748".into());
    }
    w.frames(3);
    ok(&mut w);
    crate::editors::shell::open(&mut w.app, part, None);
    w.frames(2);
    measured(&mut w);
    whole(&mut w, "0.07874");
    let Some(Editor::Shell(e)) = &w.app.setup.editor else {
        panic!("no editor");
    };
    let (sent, _) = e.shell(w.app.doc.project()).unwrap();
    let kept = sent.iter().find(|f| f.face == faces[0]).unwrap();
    assert!((kept.typed.unwrap() - mm).abs() < 1e-9, "{:?}", kept.typed);
}

// 2. Beams can be deleted.
#[test]
fn delete_takes_beams_out_of_their_study_in_one_undo_step() {
    let mut w = Window::new();
    let (_, study) = beams_only(&mut w);
    let before = w.app.doc.project().clone();
    right_click(&mut w, "Beams 1");
    w.click("Delete");
    assert_eq!(w.app.error, None);
    assert!(w.app.doc.project().frames.is_empty());
    assert!(
        w.app
            .doc
            .project()
            .study(study)
            .unwrap()
            .frames()
            .is_empty()
    );
    w.app.undo();
    w.frames(2);
    assert_eq!(*w.app.doc.project(), before);
}

#[test]
fn beams_with_a_load_are_not_deleted_and_the_message_names_it() {
    let mut w = Window::new();
    let (frame, study) = beams_only(&mut w);
    w.app
        .doc
        .apply(Command::AddFixture {
            study,
            name: "Foot".into(),
            target: Target::BeamPoints {
                frame,
                points: vec![BeamPointId(1)],
            },
            kind: simplesim_core::FixtureKind::Fixed,
        })
        .unwrap();
    w.frames(2);
    right_click(&mut w, "Beams 1");
    w.click("Delete");
    assert_eq!(
        w.app.error.as_deref(),
        Some("Beams 'Beams 1' are used by fixture 'Foot'. Remove those uses first.")
    );
    assert_eq!(w.app.doc.project().frames.len(), 1);
}

#[test]
fn beams_outside_the_study_can_be_deleted_and_so_can_the_last_line() {
    let mut w = Window::new();
    let (frame, study) = beams_only(&mut w);
    w.app
        .doc
        .apply(Command::SetStudyFrames {
            study,
            frames: Vec::new(),
        })
        .unwrap();
    w.frames(3);
    right_click(&mut w, "Beams 1 (not in this study)");
    assert!(w.shows("Add to this study"));
    w.click("Add to this study");
    assert!(w.app.doc.project().study(study).unwrap().has_frame(frame));

    // Deleting every line in the editor leaves no empty set of beams.
    let before = w.app.doc.project().clone();
    crate::editors::open_beams(&mut w.app, Some(frame));
    beams(&mut w).delete_beam(BeamId(1));
    beams(&mut w).delete_beam(BeamId(2));
    w.frames(3);
    ok(&mut w);
    assert_eq!(w.app.error, None);
    assert!(w.app.doc.project().frames.is_empty());
    w.app.undo();
    w.frames(2);
    assert_eq!(*w.app.doc.project(), before);

    // And so does "Delete beam" on the last one.
    right_click(&mut w, "Beam 1 · Bar");
    w.click("Delete beam");
    right_click(&mut w, "Beam 2 · Bar");
    w.click("Delete beam");
    assert!(w.app.doc.project().frames.is_empty(), "{:?}", w.app.error);

    // Outside the study, the grey row deletes too.
    w.app.undo();
    w.app
        .doc
        .apply(Command::SetStudyFrames {
            study,
            frames: Vec::new(),
        })
        .unwrap();
    w.frames(3);
    right_click(&mut w, "Beams 1 (not in this study)");
    w.click("Delete");
    assert!(w.app.doc.project().frames.is_empty());
}

// 3. A study with beams only says what to click.
#[test]
fn a_study_with_beams_only_never_asks_for_a_part() {
    let mut w = Window::new();
    let _ = beams_only(&mut w);
    w.app.settings.mode = UiMode::Advanced;
    let not = crate::editors::NOT_ON_BEAMS;
    let both = "Click a beam or one of its points in the 3D view.";
    for (action, expected) in [
        (Action::AddFixed, both),
        (Action::AddForce, both),
        (Action::AddDisplacement, both),
        (Action::AddTorque, "Click a point of a beam in the 3D view."),
        (Action::AddRoller, not),
        (Action::AddPressure, not),
        (Action::AddBearing, not),
        (Action::AddHinge, not),
        (Action::AddElastic, not),
        (Action::AddForcePerArea, not),
    ] {
        w.app.setup.editor = None;
        handle_action(&mut w.app, action);
        w.frames(3);
        assert!(w.shows(expected), "{action:?}: {:?}", w.texts);
        assert!(!w.shows("Import a part first"), "{action:?}");
    }
}

// 4. The rename window says what is renamed.
#[test]
fn renaming_beams_and_cross_sections_is_titled_after_them() {
    let mut w = Window::new();
    frame_of_two(&mut w);
    right_click(&mut w, "Beams 1");
    w.click("Rename");
    w.frames(3);
    assert!(w.shows("Rename beams"));
    w.app.setup.rename = None;
    w.frames(2);
    right_click(&mut w, "Bar");
    w.click("Rename");
    w.frames(3);
    assert!(w.shows("Rename cross-section"));
}

// 5. A drawing is not lost without a word.
#[test]
fn an_unfinished_drawing_keeps_through_the_button_and_ctrl_z_and_asks_before_it_goes() {
    let mut w = Window::new();
    let section = section(&mut w);
    let project = w.app.doc.project().clone();
    crate::editors::open_beams(&mut w.app, None);
    beams(&mut w).section = Some(section);
    draw_points(
        &mut w,
        &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 50.0, 0.0]],
    );

    // Beams again: the same drawing.
    handle_action(&mut w.app, Action::Beams);
    w.frames(3);
    assert_eq!(beams(&mut w).draft.points.len(), 3);

    // Ctrl+Z takes back the last point, not the step before the editor.
    ctrl(&mut w, Key::Z);
    assert_eq!(beams(&mut w).draft.points.len(), 2);
    assert_eq!(beams(&mut w).draft.beams.len(), 1);
    assert_eq!(*w.app.doc.project(), project);
    ctrl(&mut w, Key::Y);
    assert_eq!(beams(&mut w).draft.points.len(), 3);
    for _ in 0..5 {
        ctrl(&mut w, Key::Z);
    }
    assert!(beams(&mut w).draft.points.is_empty());
    assert_eq!(*w.app.doc.project(), project);
    draw_points(&mut w, &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]]);

    // Another editor asks. Stay.
    handle_action(&mut w.app, Action::AddFixed);
    w.frames(3);
    assert!(w.shows("Keep the beams you are drawing?"));
    w.click("Stay");
    assert_eq!(beams(&mut w).draft.points.len(), 2);

    // Discard: the other editor stays.
    handle_action(&mut w.app, Action::AddFixed);
    w.frames(3);
    w.click("Discard");
    assert!(matches!(w.app.setup.editor, Some(Editor::Fixture(_))));
    assert_eq!(*w.app.doc.project(), project);

    // OK keeps the beams.
    w.app.setup.editor = None;
    crate::editors::open_beams(&mut w.app, None);
    beams(&mut w).section = Some(section);
    draw_points(&mut w, &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]]);
    crate::editors::open_cross_section(&mut w.app, None);
    w.frames(3);
    assert!(
        !w.shows("Keep the beams"),
        "the drawing waits behind the section"
    );
    handle_action(&mut w.app, Action::AddFixed);
    w.frames(3);
    w.click("OK");
    assert_eq!(w.app.doc.project().frames.len(), 1, "{:?}", w.app.error);
}

#[test]
fn new_project_asks_about_a_drawing_first() {
    let mut w = Window::new();
    crate::editors::open_beams(&mut w.app, None);
    draw_points(&mut w, &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]]);
    assert!(!w.app.doc.is_modified());
    w.app.request_new();
    w.frames(3);
    assert!(w.shows("Keep the beams you are drawing?"));
    w.click("Stay");
    assert_eq!(beams(&mut w).draft.points.len(), 2);
    w.app.request_new();
    w.frames(3);
    w.click("Discard");
    assert!(w.app.setup.editor.is_none() && w.app.setup.asking.is_none());
    assert_eq!(w.app.status_note, "Started a new project");

    // Cancel is an answer already: nothing is asked.
    crate::editors::open_beams(&mut w.app, None);
    draw_points(&mut w, &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]]);
    w.click(&format!("{} Cancel", egui_phosphor::regular::X));
    assert!(!w.shows("Keep the beams"));
}

// 7. Bad input is said, and places nothing.
#[test]
fn a_bad_number_is_said_and_nothing_is_placed_or_turned() {
    let mut w = Window::new();
    // Tall enough for the whole editor, with the study manager under it.
    w.size = vec2(1500.0, 1400.0);
    w.app.settings.mode = UiMode::Advanced;
    let frame = frame_of_two(&mut w);
    crate::editors::open_beams(&mut w.app, Some(frame));
    for bad in ["1,5", "abc"] {
        beams(&mut w).plane_at = bad.into();
        w.frames(2);
        let message = format!("'{bad}' is not a number.");
        assert!(w.shows(&message), "{:?}", w.texts);
        let down = (
            glam::Vec3::new(10.0, 10.0, 500.0),
            glam::Vec3::new(0.0, 0.0, -1.0),
        );
        let project = w.app.doc.project().clone();
        beams(&mut w).clicked(&project, None, down, 1.0);
        assert_eq!(beams(&mut w).draft.points.len(), 3, "no point");
    }
    beams(&mut w).plane_at = "0".into();
    beams(&mut w).picked.insert(BeamId(1));
    beams(&mut w).turn = "ten".into();
    beams(&mut w).turn_typed();
    w.frames(3);
    assert!(w.shows("'ten' is not a number."));
    assert!(beams(&mut w).draft.beams[0].direction.is_none());

    // The points list keeps the entry, says why, and OK waits.
    beams(&mut w).picked.clear();
    w.frames(3);
    w.click("Points (3)");
    w.frames(6);
    let at = w.find("300").center();
    w.click_at(at);
    w.frame(vec![Event::Text("x".into())]);
    w.frames(3);
    assert!(w.shows("is not a number"), "{:?}", w.texts);
    w.click("Cross-section");
    w.frames(3);
    assert!(w.shows("is not a number"), "the entry stays: {:?}", w.texts);
    let project = w.app.doc.project().clone();
    assert!(beams(&mut w).commands(&project).is_err());
}

// 8. Cancel leaves no study behind.
#[test]
fn without_a_study_cancel_leaves_none_and_ok_makes_it_in_the_same_step() {
    let mut w = Window::new();
    let id = w.app.doc.active_study().unwrap().id;
    w.app.doc.apply(Command::Delete { id: id.0 }).unwrap();
    let empty = w.app.doc.project().clone();
    let history = w.app.doc.undo_description().map(str::to_owned);
    crate::editors::open_beams(&mut w.app, None);
    w.frames(3);
    w.click(&format!("{} Cancel", egui_phosphor::regular::X));
    assert_eq!(*w.app.doc.project(), empty);
    assert_eq!(w.app.doc.undo_description(), history.as_deref());

    crate::editors::open_beams(&mut w.app, None);
    draw_points(&mut w, &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]]);
    let drawn = frame_part(beams(&mut w).draft.id);
    assert!(w.app.thin.get(drawn).is_some(), "the drawing shows");
    ok(&mut w);
    assert_eq!(w.app.error, None);
    let p = w.app.doc.project();
    assert_eq!(p.studies.len(), 1);
    assert!(p.studies[0].has_frame(p.frames[0].id));
    w.app.undo();
    w.frames(2);
    assert_eq!(*w.app.doc.project(), empty);
}

// 10. A tall editor keeps OK and Cancel in sight and stays above the status bar.
#[test]
fn a_long_list_scrolls_by_itself_and_ok_stays_in_sight() {
    let mut w = Window::new();
    w.size = vec2(1024.0, 640.0);
    w.app.settings.mode = UiMode::Advanced;
    let section = section(&mut w);
    crate::editors::open_beams(&mut w.app, None);
    beams(&mut w).section = Some(section);
    for i in 0..60 {
        beams(&mut w).place(Vec3::new(10.0 * f64::from(i), 0.0, 0.0));
    }
    beams(&mut w).picked.insert(BeamId(1));
    w.frames(5);
    let ok_text = format!("{CHECK} OK");
    let at = w.find(&ok_text);
    // The editor ends where the study manager under it begins.
    let under = w.find("Studies").top().min(w.find("Ready").top());
    // Scroll far down.
    let inside = pos2(100.0, under - 40.0);
    for _ in 0..40 {
        w.frame(vec![
            Event::PointerMoved(inside),
            Event::MouseWheel {
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -200.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    w.frames(10);
    assert_eq!(w.find(&ok_text), at, "OK did not move");
    let seen: Vec<(&String, f32, f32)> = (w.texts.iter())
        .filter(|(_, r)| r.left() < 310.0 && r.top() > 100.0)
        .map(|(t, r)| (t, r.left(), r.top()))
        .collect();
    assert!(w.shows("Beam 59: points 59"), "{seen:?}");
    let (_, last) = (w.texts.iter())
        .find(|(t, _)| t.starts_with("Beam 59: points"))
        .map(|(t, r)| (t.clone(), *r))
        .unwrap();
    assert!(last.bottom() <= under, "{last:?} under {under}");
}

// 11. Only what exists is offered for the mesh.
#[test]
fn a_study_of_beams_or_shells_names_no_solid_elements() {
    let mut w = Window::new();
    beams_only(&mut w);
    assert!(!w.shows("Draft") && !w.shows("draft"), "{:?}", w.texts);
    handle_action(&mut w.app, Action::Mesh);
    w.frames(3);
    assert!(!w.shows("Element:") && !w.shows("Draft"), "{:?}", w.texts);
    let p = w.app.doc.project();
    let study = w.app.doc.active_study().unwrap().id;
    let text = simplesim_core::cells::cell_summary(p, study, simplesim_core::CellKind::Mesh);
    assert_eq!(text, "Beam elements");
}

#[test]
fn a_study_of_a_shell_offers_only_the_shell_elements() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let (part, faces) = bracket(&mut w, 2.0);
    crate::editors::shell::open(&mut w.app, part, None);
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.faces.extend(faces);
    }
    w.frames(2);
    measured(&mut w);
    ok(&mut w);
    handle_action(&mut w.app, Action::Mesh);
    w.frames(3);
    assert!(
        !w.shows("Element:") && !w.shows("for the solids"),
        "{:?}",
        w.texts
    );
    assert!(w.shows("Shells:"));
    let p = w.app.doc.project();
    let study = w.app.doc.active_study().unwrap().id;
    let text = simplesim_core::cells::cell_summary(p, study, simplesim_core::CellKind::Mesh);
    assert_eq!(text, "High (Tri6)");
}

// 13. A new section in an inch project starts with round inch sizes.
#[test]
fn a_new_section_in_inches_has_round_sizes() {
    let mut w = Window::new();
    units(&mut w, DisplayUnits::Ips);
    crate::editors::open_cross_section(&mut w.app, None);
    w.frames(3);
    let Some(Editor::CrossSection(e)) = &w.app.setup.editor else {
        panic!("no editor");
    };
    assert_eq!(e.sizes[..2], ["1.5".to_owned(), "0.12".to_owned()]);
    ok(&mut w);
    assert_eq!(
        w.app.doc.project().cross_sections[0].name,
        "Round tube 1.5 × 0.12"
    );
}

// 6 and 14. A part and beams from one file are told apart; New closes the import window.
#[test]
fn a_part_and_beams_from_one_file_have_different_names_in_their_joint() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let bytes =
        simplesim_mesh::testing::cad_of_script(crate::thin_window_tests::SHEETS, "step").unwrap();
    w.import("frame.step", &bytes);
    w.app.request_new();
    w.frames(3);
    assert!(w.app.setup.choose_bodies.is_none(), "New closes the window");

    w.import("frame.step", &bytes);
    let choice = w.app.setup.choose_bodies.as_mut().unwrap();
    choice.surfaces.as_mut().unwrap().thickness = "1.5".into();
    w.frames(2);
    w.click("Import");
    w.ready();
    let p = w.app.doc.project();
    assert_eq!(p.parts[0].name, "frame surfaces");
    assert_eq!(p.frames[0].name, "frame lines");
    let beam = Target::BeamPoints {
        frame: p.frames[0].id,
        points: vec![BeamPointId(1)],
    };
    let face = Target::Faces {
        part: p.parts[0].id,
        faces: vec![p.parts[0].faces[0].id],
    };
    let name = simplesim_core::assembly::joint_name(p, &beam, &face);
    assert!(
        name.starts_with("Beams 'frame lines' point 1")
            && name.contains("Part 'frame surfaces' face"),
        "{name}"
    );
}

// The tests the review had not made.
fn run(w: &mut Window, study: StudyId) {
    // A study that runs by itself after a change is waited for.
    w.until("a run by itself", |a| !a.run.is_running());
    w.app.start_run();
    assert_eq!(w.app.error, None);
    w.until("the run", |a| !a.run.is_running());
    w.frames(5);
    assert_eq!(w.app.error, None);
    assert!(w.app.store.get(study).is_some(), "{:?}", w.app.run.status);
    assert!(w.app.store.is_fresh(w.app.doc.project(), study));
}

/// The biggest movement of the last run (mm).
fn moved(w: &Window, study: StudyId) -> f64 {
    let run = &w.app.store.get(study).unwrap().results;
    (run.displacement_magnitude().into_iter()).fold(0.0, f64::max)
}

fn end_point(frame: FrameId) -> Target {
    Target::BeamPoints {
        frame,
        points: vec![BeamPointId(3)],
    }
}

#[test]
fn a_prescribed_displacement_with_a_value_moves_the_beams_by_it() {
    let mut w = Window::new();
    let (frame, study) = beams_only(&mut w);
    steel(&mut w, study);
    handle_action(&mut w.app, Action::AddFixed);
    w.frames(2);
    click_on(&mut w, frame, point_face(BeamPointId(1)));
    ok(&mut w);
    handle_action(&mut w.app, Action::AddDisplacement);
    w.frames(2);
    click_on(&mut w, frame, point_face(BeamPointId(3)));
    if let Some(Editor::FixtureKind(e)) = w.app.setup.editor.as_mut() {
        e.displacement.on = [false, false, true];
        e.displacement.text[2] = "-2".into();
    }
    w.frames(3);
    ok(&mut w);
    assert!(w.app.setup.editor.is_none(), "{:?}", w.app.error);
    assert_eq!(
        w.app.doc.project().fixture_cells[0].fixtures[1].target,
        end_point(frame)
    );
    // A study run needs a load (of solids too): a force far too small to matter.
    handle_action(&mut w.app, Action::AddForce);
    w.frames(2);
    click_on(&mut w, frame, point_face(BeamPointId(2)));
    if let Some(Editor::Load(e)) = w.app.setup.editor.as_mut() {
        e.components = ["0.001".into(), String::new(), String::new()];
    }
    w.frames(2);
    ok(&mut w);
    run(&mut w, study);
    // The end goes down by the 2 mm that were set, and nothing goes further down.
    let results = &w.app.store.get(study).unwrap().results;
    let down = (results.displacement.iter()).fold(0.0_f64, |a, d| a.min(d[2]));
    assert!((down + 2.0).abs() < 1e-6, "{down}");
}

#[test]
fn a_centrifugal_load_turns_beams_about_each_axis() {
    use crate::editors::centrifugal::SpinChoice;
    let mut w = Window::new();
    let (frame, study) = beams_only(&mut w);
    steel(&mut w, study);
    handle_action(&mut w.app, Action::AddFixed);
    w.frames(2);
    click_on(&mut w, frame, point_face(BeamPointId(1)));
    ok(&mut w);
    for axis in [SpinChoice::X, SpinChoice::Y, SpinChoice::Z] {
        handle_action(&mut w.app, Action::AddCentrifugal);
        w.frames(2);
        if let Some(Editor::Centrifugal(e)) = w.app.setup.editor.as_mut() {
            e.axis = axis;
            e.rpm = "600".into();
        }
        w.frames(3);
        ok(&mut w);
        assert!(w.app.setup.editor.is_none(), "{axis:?}: {:?}", w.app.error);
        run(&mut w, study);
        // Beam 1 is upright on the Z axis: turning about it moves only the arm.
        assert!(moved(&w, study) > 1e-6, "{axis:?}");
        w.app.undo();
        w.frames(2);
    }
}

#[test]
fn beams_take_a_material_from_the_library() {
    let mut w = Window::new();
    let (frame, study) = beams_only(&mut w);
    steel(&mut w, study);
    let other = simplesim_core::materials::starter_materials()
        .into_iter()
        .find(|m| m.name.contains("6061"))
        .unwrap();
    right_click(&mut w, "Beams 1");
    w.click_last("Material");
    w.frames(3);
    w.click("From the library");
    w.frames(5);
    w.click(&other.name);
    w.frames(3);
    let p = w.app.doc.project();
    let s = p.study(study).unwrap();
    assert_eq!(p.frame_material(s, frame).unwrap().name, other.name);
    w.app.undo();
    w.frames(2);
    let p = w.app.doc.project();
    let s = p.study(study).unwrap();
    assert_ne!(p.frame_material(s, frame).unwrap().name, other.name);
}

/// Runs the study, makes one edit and checks that the results are then out of date.
fn outdates(w: &mut Window, study: StudyId, what: &str, edit: impl FnOnce(&mut Window)) {
    run(w, study);
    edit(w);
    w.frames(3);
    assert_eq!(w.app.error, None, "{what}");
    assert!(
        !w.app.store.is_fresh(w.app.doc.project(), study),
        "{what}: the results still count as current"
    );
    w.app.undo();
    w.frames(3);
}

#[test]
fn every_edit_of_beams_makes_the_results_out_of_date() {
    let mut w = Window::new();
    let (frame, study) = beams_only(&mut w);
    steel(&mut w, study);
    let bar = w.app.doc.project().cross_sections[0].id;
    handle_action(&mut w.app, Action::AddFixed);
    w.frames(2);
    click_on(&mut w, frame, point_face(BeamPointId(1)));
    ok(&mut w);
    handle_action(&mut w.app, Action::AddForce);
    w.frames(2);
    click_on(&mut w, frame, point_face(BeamPointId(3)));
    if let Some(Editor::Load(e)) = w.app.setup.editor.as_mut() {
        e.components = [String::new(), String::new(), "-100".into()];
    }
    w.frames(2);
    ok(&mut w);

    let editor = |w: &mut Window, change: &dyn Fn(&mut Window)| {
        crate::editors::open_beams(&mut w.app, Some(frame));
        change(w);
        w.frames(3);
        ok(w);
    };
    outdates(&mut w, study, "a moved point", |w| {
        editor(w, &|w| {
            beams(w).draft.points[2].position = Vec3::new(250.0, 0.0, 300.0);
        });
    });
    outdates(&mut w, study, "a new line", |w| {
        editor(w, &|w| {
            beams(w).last = Some(BeamPointId(3));
            draw_points(w, &[[200.0, 100.0, 300.0]]);
        });
    });
    outdates(&mut w, study, "a deleted line", |w| {
        editor(w, &|w| {
            beams(w).last = Some(BeamPointId(1));
            draw_points(w, &[[0.0, 100.0, 0.0]]);
        });
        run(w, study);
        editor(w, &|w| beams(w).delete_beam(BeamId(3)));
    });
    outdates(&mut w, study, "a turned section", |w| {
        editor(w, &|w| {
            beams(w).picked.insert(BeamId(1));
            beams(w).turn_to(45.0);
        });
    });
    outdates(&mut w, study, "a hinge", |w| {
        editor(w, &|w| beams(w).draft.beams[1].hinge_a = true);
    });
    outdates(&mut w, study, "another size", |w| {
        crate::editors::open_cross_section(&mut w.app, Some(bar));
        if let Some(Editor::CrossSection(e)) = w.app.setup.editor.as_mut() {
            e.sizes[0] = "25".into();
        }
        w.frames(3);
        ok(w);
    });
    outdates(&mut w, study, "another material", |w| {
        let other = simplesim_core::materials::starter_materials().remove(3);
        crate::part_material::assign_frame(&mut w.app.doc, study, frame, Some(&other)).unwrap();
    });
}

#[test]
fn every_edit_of_a_shell_makes_the_results_out_of_date() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let (part, faces) = bracket(&mut w, 8.0);
    let study = w.app.doc.active_study().unwrap().id;
    crate::editors::shell::open(&mut w.app, part, None);
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.faces.extend(faces.iter().copied());
    }
    w.frames(2);
    measured(&mut w);
    ok(&mut w);
    steel(&mut w, study);
    let base = faces[0];
    for (action, face) in [
        (Action::AddFixed, faces[0]),
        (Action::AddPressure, faces[1]),
    ] {
        handle_action(&mut w.app, action);
        w.frames(2);
        w.app.view.push_event(ViewEvent::FaceClick {
            part,
            face: Some(face),
            add: false,
            hide: false,
        });
        w.frames(2);
        if let Some(Editor::Load(e)) = w.app.setup.editor.as_mut() {
            e.value = "0.01".into();
        }
        w.frames(2);
        ok(&mut w);
    }
    outdates(&mut w, study, "another thickness", |w| {
        crate::editors::shell::open(&mut w.app, part, None);
        if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
            e.typed.insert(base, "9".into());
        }
        w.frames(2);
        measured(w);
        ok(w);
    });
    outdates(&mut w, study, "shell mesh", |w| {
        handle_action(&mut w.app, Action::Mesh);
        w.frames(3);
        w.click_last("Draft (fast)");
        w.frames(2);
        ok(w);
    });
    outdates(&mut w, study, "a solid again", |w| {
        w.app.doc.apply(Command::SetPartSolid { part }).unwrap();
    });
}

// After the second review.

/// Runs one frame and returns what it asked of the window.
fn commands_of(w: &mut Window, events: Vec<Event>, close: bool) -> Vec<egui::ViewportCommand> {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, w.size)),
        events,
        ..Default::default()
    };
    if close {
        let id = input.viewport_id;
        let viewport = input.viewports.entry(id).or_default();
        viewport.events.push(egui::ViewportEvent::Close);
    }
    let app = &mut w.app;
    let mut output = w.ctx.run_ui(input, |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    output.textures_delta.clear();
    (output.viewport_output.values())
        .flat_map(|v| v.commands.iter().cloned())
        .collect()
}

/// Presses the close button of the window.
fn close_window(w: &mut Window) -> Vec<egui::ViewportCommand> {
    let out = commands_of(w, Vec::new(), true);
    w.frames(3);
    out
}

/// Clicks the text and returns what the frames of the click asked of the window.
fn click_and_listen(w: &mut Window, text: &str) -> Vec<egui::ViewportCommand> {
    let pos = w.find(text).center();
    let press = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    w.frame(vec![Event::PointerMoved(pos)]);
    w.frame(vec![Event::PointerMoved(pos)]);
    let mut out = commands_of(w, vec![press(true)], false);
    out.extend(commands_of(w, vec![press(false)], false));
    out.extend(commands_of(w, Vec::new(), false));
    out
}

const CLOSE: egui::ViewportCommand = egui::ViewportCommand::Close;
const STAY_OPEN: egui::ViewportCommand = egui::ViewportCommand::CancelClose;
const QUESTION: &str = "Keep the beams you are drawing?";

fn start_drawing(w: &mut Window) {
    crate::editors::open_beams(&mut w.app, None);
    draw_points(w, &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]]);
}

#[test]
fn closing_over_a_drawing_and_discard_closes_the_window_and_nothing_stays_open_to_loss() {
    let mut w = Window::new();
    start_drawing(&mut w);
    assert!(close_window(&mut w).contains(&STAY_OPEN));
    assert!(w.shows(QUESTION));
    let asked = click_and_listen(&mut w, "Discard");
    assert!(asked.contains(&CLOSE), "{asked:?}");
    // The request that follows goes through.
    assert!(!close_window(&mut w).contains(&STAY_OPEN));

    // Had the window stayed, a later change would be asked about again.
    w.frames(5);
    section(&mut w);
    w.frames(3);
    assert!(close_window(&mut w).contains(&STAY_OPEN));
    assert!(w.app.confirm.is_some());
}

#[test]
fn closing_with_changes_and_a_drawing_asks_both_questions_in_order() {
    for answer in ["Discard", "OK"] {
        let mut w = Window::new();
        section(&mut w);
        start_drawing(&mut w);
        assert!(close_window(&mut w).contains(&STAY_OPEN));
        assert!(w.shows(QUESTION) && !w.shows("Save changes to"));
        let asked = click_and_listen(&mut w, answer);
        assert!(!asked.contains(&CLOSE), "{answer}: {asked:?}");
        w.frames(3);
        assert!(w.shows("Save changes to"), "{answer}");
        assert_eq!(
            w.app.doc.project().frames.len(),
            usize::from(answer == "OK")
        );
        let asked = click_and_listen(&mut w, "Don't save");
        assert!(asked.contains(&CLOSE), "{answer}: {asked:?}");
    }
}

#[test]
fn ok_over_a_drawing_keeps_it_and_stay_keeps_asking_later() {
    let mut w = Window::new();
    start_drawing(&mut w);
    close_window(&mut w);
    click_and_listen(&mut w, "Stay");
    w.frames(3);
    assert_eq!(beams(&mut w).draft.points.len(), 2);
    assert!(close_window(&mut w).contains(&STAY_OPEN));
    click_and_listen(&mut w, "OK");
    w.frames(3);
    assert!(w.shows("Save changes to"), "the beams are a change");
    click_and_listen(&mut w, "Cancel");
    w.frames(3);
    assert!(close_window(&mut w).contains(&STAY_OPEN));
    assert!(w.app.confirm.is_some());

    // Open asks the same two questions in order.
    w.app.confirm = None;
    w.frames(2);
    start_drawing(&mut w);
    w.app.request_open();
    w.frames(3);
    assert!(w.shows(QUESTION) && w.app.confirm.is_none());
    w.click("Discard");
    w.frames(3);
    assert_eq!(w.app.confirm, Some(crate::app::Discard::Open));
}

#[test]
fn new_with_changes_and_a_drawing_asks_both_questions() {
    let mut w = Window::new();
    section(&mut w);
    start_drawing(&mut w);
    w.app.request_new();
    w.frames(3);
    w.click("Discard");
    w.frames(3);
    assert_eq!(w.app.confirm, Some(crate::app::Discard::New));
    w.click("Don't save");
    w.frames(3);
    assert!(w.app.doc.project().cross_sections.is_empty());
}

#[test]
fn an_open_editor_follows_a_change_of_units_and_keeps_the_stored_sizes() {
    let mut w = Window::new();
    let id = section(&mut w);
    crate::editors::open_cross_section(&mut w.app, Some(id));
    w.frames(2);
    units(&mut w, DisplayUnits::Ips);
    let size = |w: &Window| match &w.app.setup.editor {
        Some(Editor::CrossSection(e)) => e.sizes[0].clone(),
        _ => panic!("no editor"),
    };
    assert_eq!(size(&w), "0.7874", "the box says the same length in inches");
    let Some(Editor::CrossSection(e)) = &w.app.setup.editor else {
        panic!("no editor");
    };
    assert!(e.commands(w.app.doc.project()).unwrap().is_empty());
    // A typed size follows too.
    if let Some(Editor::CrossSection(e)) = w.app.setup.editor.as_mut() {
        e.sizes[0] = "1".into();
    }
    w.frames(2);
    units(&mut w, DisplayUnits::MmNMpa);
    assert_eq!(size(&w), "25.4");
}

#[test]
fn ok_in_the_shell_editor_without_an_edit_adds_nothing_and_keeps_redo() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let (part, faces) = bracket(&mut w, 8.0);
    crate::editors::shell::open(&mut w.app, part, None);
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.faces.extend(faces);
    }
    w.frames(2);
    measured(&mut w);
    ok(&mut w);
    section(&mut w);
    w.app.undo();
    w.frames(2);
    let before = w.app.doc.undo_description().map(str::to_owned);
    crate::editors::shell::open(&mut w.app, part, None);
    w.frames(2);
    measured(&mut w);
    ok(&mut w);
    assert!(w.app.setup.editor.is_none(), "{:?}", w.app.error);
    assert_eq!(w.app.doc.undo_description(), before.as_deref());
    w.app.redo();
    assert_eq!(w.app.doc.project().cross_sections.len(), 1, "Redo is kept");
}

fn new_study(w: &mut Window, name: &str) -> StudyId {
    let made = w
        .app
        .doc
        .apply(Command::NewStudy {
            name: name.into(),
            dimension: simplesim_core::Dimension::Solid3d,
            part: None,
            section: None,
        })
        .unwrap();
    StudyId(made.created[0])
}

#[test]
fn beams_go_into_the_study_that_is_shown_and_the_editor_says_which() {
    let mut w = Window::new();
    let first = w.app.doc.active_study().unwrap().id;
    let second = new_study(&mut w, "Second");
    w.app.doc.set_active_study(second);
    start_drawing(&mut w);
    assert!(w.shows("OK adds these beams to study 'Second'."));

    // The study of the drawing is deleted while drawing.
    w.app.doc.apply(Command::Delete { id: second.0 }).unwrap();
    w.frames(3);
    assert!(
        w.shows("OK adds these beams to study 'Study 1'."),
        "{:?}",
        w.texts
    );
    ok(&mut w);
    assert_eq!(w.app.error, None);
    assert!(w.app.setup.editor.is_none());
    let p = w.app.doc.project();
    assert!(p.study(first).unwrap().has_frame(p.frames[0].id));
}

#[test]
fn with_every_study_deleted_while_drawing_ok_makes_one() {
    let mut w = Window::new();
    let id = w.app.doc.active_study().unwrap().id;
    start_drawing(&mut w);
    w.app.doc.apply(Command::Delete { id: id.0 }).unwrap();
    w.frames(3);
    assert!(
        w.shows("OK makes Study 1 for these beams."),
        "{:?}",
        w.texts
    );
    ok(&mut w);
    let p = w.app.doc.project();
    assert!(p.studies.len() == 1 && p.studies[0].has_frame(p.frames[0].id));
}

// 6. The editor ends above the Studies area and the status bar, in every window.
#[test]
fn the_editor_panel_never_runs_over_the_studies_area_or_the_status_bar() {
    let mut w = Window::new();
    w.app.settings.mode = UiMode::Advanced;
    let section = section(&mut w);
    for size in [
        (900.0, 560.0),
        (1024.0, 640.0),
        (1280.0, 800.0),
        (1500.0, 950.0),
    ] {
        w.size = vec2(size.0, size.1);
        for what in ["beams", "fixture", "mesh", "section"] {
            w.app.setup.editor = None;
            w.app.setup.drawing = None;
            match what {
                "beams" => {
                    crate::editors::open_beams(&mut w.app, None);
                    beams(&mut w).section = Some(section);
                    draw_points(&mut w, &[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]]);
                    beams(&mut w).picked.insert(BeamId(1));
                }
                "fixture" => handle_action(&mut w.app, Action::AddFixed)
                    .then_some(())
                    .unwrap(),
                "mesh" => handle_action(&mut w.app, Action::Mesh)
                    .then_some(())
                    .unwrap(),
                _ => crate::editors::open_cross_section(&mut w.app, Some(section)),
            }
            w.frames(6);
            let panel = (w.ctx)
                .memory(|m| m.area_rect(egui::Id::unique("work_tree_overlay")))
                .unwrap();
            let view = w.app.export.view_rect.unwrap();
            assert!(
                panel.bottom() <= view.bottom() + 0.5,
                "{what} at {size:?}: panel {panel:?}, view {view:?}"
            );
        }
    }
}
