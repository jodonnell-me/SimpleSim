//! Window tests of the 0.9.6 shell and beam screens: they run the real frame code, click
//! what is on screen and read what it did.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::PointerButton;
use glam::Vec3;
use simplesim_core::assembly::joints_current;
use simplesim_core::cross_section::SectionShape;
use simplesim_core::{
    BeamId, BeamPointId, Command, Dimension, FaceId, PartId, ShellSource, SurfacePosition, Target,
};
use simplesim_mesh::testing::cad_of_script;
use simplesim_mesh::{Solid, build_step};

use crate::editors::Editor;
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

fn toolbar(w: &mut Window, icon: &str, label: &str) {
    w.click(&format!("{icon} {label}"));
}

fn shell_button(w: &mut Window) {
    toolbar(w, egui_phosphor::regular::STACK_SIMPLE, "Shell");
}

fn beams_button(w: &mut Window) {
    toolbar(w, egui_phosphor::regular::LINE_SEGMENTS, "Beams");
}

/// An L-shaped sheet 2 mm thick, imported, and the two faces on the inside of the L.
fn bracket(w: &mut Window) -> (PartId, Vec<FaceId>) {
    let outline = vec![
        [0.0, 0.0],
        [80.0, 0.0],
        [80.0, 2.0],
        [2.0, 2.0],
        [2.0, 60.0],
        [0.0, 60.0],
    ];
    let bytes = build_step(&Solid::prism(outline, 0.0, 50.0)).unwrap();
    w.import("bracket.step", &bytes);
    let part = w.part("bracket");
    let inner = (w.app.doc.project().part(part).unwrap().faces.iter())
        .filter(|f| {
            let c = f.centroid;
            f.normal
                .is_some_and(|n| (n.y > 0.9 && c.y < 3.0) || (n.x > 0.9 && c.x < 3.0))
        })
        .map(|f| f.id)
        .collect::<Vec<_>>();
    assert_eq!(inner.len(), 2);
    (part, inner)
}

fn face_click(w: &mut Window, part: PartId, face: FaceId) {
    w.app.view.push_event(ViewEvent::FaceClick {
        part,
        face: Some(face),
        add: false,
        hide: false,
    });
    w.frames(2);
}

fn measured(w: &mut Window) {
    w.until(
        "the thickness",
        |a| !matches!(&a.setup.editor, Some(Editor::Shell(e)) if e.is_measuring()),
    );
}

fn thicknesses(w: &Window, part: PartId) -> Vec<(Option<f64>, Option<f64>)> {
    let shell = w.app.doc.project().part(part).unwrap().shell.clone();
    shell.map_or_else(Vec::new, |s| {
        s.faces.iter().map(|f| (f.measured, f.typed)).collect()
    })
}

#[test]
fn a_shell_is_made_from_picked_faces_with_the_measured_thickness_and_undone() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let (part, faces) = bracket(&mut w);
    let solid = w.app.doc.project().clone();
    shell_button(&mut w);
    assert!(matches!(w.app.setup.editor, Some(Editor::Shell(_))));
    for &f in &faces {
        face_click(&mut w, part, f);
    }
    measured(&mut w);
    // Simple mode has no choice of the side the surface is.
    assert!(!w.shows("The surface in the file is"));
    ok(&mut w);
    assert!(w.app.setup.editor.is_none(), "{:?}", w.app.error);
    let got = thicknesses(&w, part);
    assert_eq!(got.len(), 2);
    for (measured, typed) in got {
        assert!((measured.unwrap() - 2.0).abs() < 1e-6 && typed.is_none());
    }
    assert!(w.shows("Shell, 2 mm"), "the work tree says it is a shell");
    // The view shows the sheet with its thickness.
    let sheet = w.app.thin.get(part).expect("a drawing of the sheet");
    let (lo, hi) = sheet.bounding_box().unwrap();
    assert!((hi.z - lo.z - 50.0).abs() < 1e-3);
    let drawn = &sheet.mesh.triangle_faces;
    assert!(drawn.iter().all(|f| faces.contains(f)));

    // A typed thickness for one face.
    crate::editors::shell::open(&mut w.app, part, None);
    w.frames(2);
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.typed.insert(faces[0], "3".into());
    }
    measured(&mut w);
    ok(&mut w);
    assert!(w.shows("Shell, 2 to 3 mm"));
    w.app.undo();
    w.app.undo();
    w.frames(3);
    assert_eq!(*w.app.doc.project(), solid);
    assert!(w.app.thin.get(part).is_none());
}

#[test]
fn a_face_without_one_thickness_says_why_and_ok_waits_for_a_number() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let (part, faces) = bracket(&mut w);
    // The rim of the sheet is not a sheet.
    let rim = (w.app.doc.project().part(part).unwrap().faces.iter())
        .find(|f| f.normal.is_some_and(|n| n.x > 0.9) && f.centroid.x > 70.0)
        .unwrap()
        .id;
    crate::editors::shell::open(&mut w.app, part, Some(rim));
    w.frames(2);
    measured(&mut w);
    let Some(Editor::Shell(e)) = &w.app.setup.editor else {
        panic!("no editor");
    };
    let why = e.verdict(w.app.doc.project()).unwrap_err();
    assert!(why.contains("rim"), "{why}");
    assert!(w.shows("rim"));
    let _ = faces;
}

#[test]
fn a_2d_study_refuses_shells_and_beams() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let (part, _) = bracket(&mut w);
    let id = w
        .app
        .doc
        .apply(Command::NewStudy2d {
            name: "Flat".into(),
            dimension: Dimension::PlaneStress { thickness: 1.0 },
            part,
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
            edges: vec![simplesim_core::SectionEdge {
                id: simplesim_core::EdgeId(1),
                kind: simplesim_core::EdgeKind::Line,
                length: 10.0,
                start: simplesim_core::Vec3::default(),
                end: simplesim_core::Vec3::new(10.0, 0.0, 0.0),
                midpoint: simplesim_core::Vec3::new(5.0, 0.0, 0.0),
                fingerprint: "e1".into(),
            }],
        })
        .unwrap();
    assert!(!id.created.is_empty());
    let study = w.app.doc.project().studies.last().unwrap().id;
    w.app.doc.set_active_study(study);
    w.frames(2);
    let before = w.app.doc.project().clone();
    crate::editors::handle_action(&mut w.app, crate::actions::Action::Beams);
    assert_eq!(w.app.status_note, crate::editors::BEAMS_NOT_IN_2D);
    crate::editors::handle_action(&mut w.app, crate::actions::Action::Shell);
    assert_eq!(w.app.status_note, crate::editors::shell::NOT_IN_2D);
    assert!(w.app.setup.editor.is_none());
    assert_eq!(*w.app.doc.project(), before);
}

pub(crate) const SHEETS: &str = "Rectangle(1) = {0,0,0, 120,60};
Rectangle(2) = {0,30,0, 120,40};
Rotate {{1,0,0}, {0,30,0}, Pi/2} {Surface{2};}
Point(100) = {0,0,80};
Point(101) = {180,0,80};
Point(102) = {90,0,80};
Point(103) = {90,60,80};
Line(100) = {100,101};
Line(101) = {102,103};";

#[test]
fn a_file_with_surfaces_and_lines_asks_for_the_thickness_and_shows_the_messages() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let empty = w.app.doc.project().clone();
    let bytes = cad_of_script(SHEETS, "step").unwrap();
    w.import("frame.step", &bytes);
    assert!(w.shows("2 surfaces, calculated as a shell"));
    assert!(w.shows("2 lines, calculated as beams"));
    assert!(w.shows("Type the thickness of the surfaces in mm."));
    let choice = w.app.setup.choose_bodies.as_ref().unwrap();
    assert!(!choice.notes.is_empty(), "the joined line is told");
    assert!(w.shows("joined"), "{:?}", choice.notes);
    // Without a thickness the button does nothing.
    w.click("Import");
    assert_eq!(*w.app.doc.project(), empty);
    let choice = w.app.setup.choose_bodies.as_mut().unwrap();
    choice.surfaces.as_mut().unwrap().thickness = "1.5".into();
    w.frames(2);
    w.click("Import");
    w.ready();
    let p = w.app.doc.project();
    let part = p.parts[0].id;
    assert_eq!(
        p.parts[0].shell.as_ref().unwrap().source,
        ShellSource::SurfaceFile
    );
    assert_eq!(p.frames.len(), 1);
    assert_eq!(
        p.frames[0].beams.len(),
        3,
        "one line is divided where the other ends"
    );
    assert!(thicknesses(&w, part).iter().all(|t| t.1 == Some(1.5)));
    let study = w.app.doc.active_study().unwrap().id;
    assert!(joints_current(w.app.doc.project(), study));
    assert!(w.app.doc.active_study().unwrap().active_joints().count() > 0);
    assert!(w.shows("Joints") && w.shows("Beams"));
    // Position of the surface: Advanced mode only.
    w.app.settings.mode = UiMode::Advanced;
    crate::editors::shell::open(&mut w.app, part, None);
    w.frames(3);
    assert!(w.shows("The surface in the file is"));
    let faces: Vec<FaceId> = w.app.doc.project().parts[0]
        .faces
        .iter()
        .map(|f| f.id)
        .collect();
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.position = faces.iter().map(|f| (*f, SurfacePosition::Top)).collect();
        e.all = "4".into();
        e.give_all();
    }
    w.frames(2);
    ok(&mut w);
    let shell = w.app.doc.project().parts[0].shell.clone().unwrap();
    assert!(shell.faces.iter().all(|f| f.typed == Some(4.0)));
    assert!(
        shell
            .faces
            .iter()
            .all(|f| f.position == Some(SurfacePosition::Top))
    );
    // The joints were searched again for the new thickness.
    assert!(joints_current(w.app.doc.project(), study));
    w.app.undo();
    w.app.undo();
    w.frames(3);
    assert_eq!(*w.app.doc.project(), empty, "the import is one undo step");
}

fn click_on_plane(w: &mut Window, x: f32, y: f32) {
    let at = w.on_screen(Vec3::new(x, y, 0.0));
    w.click_at(at);
}

/// Looks straight down at the drawing plane.
fn look_at_plane(w: &mut Window) {
    w.app.settings.smooth_view_changes = false;
    w.app.view.show_view(crate::view3d::StandardView::Top);
    w.frames(2);
    let area = w.app.export.view_rect.unwrap();
    w.app.view.camera.fit(
        Vec3::new(50.0, 50.0, 0.0),
        300.0,
        area.width() / area.height(),
    );
    w.app.view.fit_done();
    w.frames(2);
}

#[test]
fn beams_are_drawn_by_clicks_with_a_new_cross_section_and_undone() {
    let mut w = Window::new();
    let empty = w.app.doc.project().clone();
    beams_button(&mut w);
    assert!(matches!(w.app.setup.editor, Some(Editor::Beams(_))));
    look_at_plane(&mut w);

    // A new cross-section from the editor, and back to it.
    w.click("New cross-section…");
    assert!(matches!(w.app.setup.editor, Some(Editor::CrossSection(_))));
    ok(&mut w);
    assert!(
        matches!(w.app.setup.editor, Some(Editor::Beams(_))),
        "{:?}",
        w.app.error
    );
    let section = w.app.doc.project().cross_sections[0].id;

    click_on_plane(&mut w, 0.0, 0.0);
    click_on_plane(&mut w, 100.0, 0.0);
    click_on_plane(&mut w, 100.0, 80.0);
    let Some(Editor::Beams(e)) = &w.app.setup.editor else {
        panic!("no editor");
    };
    assert_eq!(e.draft.points.len(), 3);
    assert_eq!(e.draft.beams.len(), 2);
    assert!(e.draft.beams.iter().all(|b| b.section == Some(section)));
    let second = e.draft.points[1].position;
    assert!((second.x - 100.0).abs() <= 1.0 && second.y.abs() <= 1.0 && second.z == 0.0);
    // Simple mode: no hinges and no turning, even with a line picked.
    if let Some(Editor::Beams(e)) = w.app.setup.editor.as_mut() {
        e.picked.insert(BeamId(1));
    }
    w.frames(3);
    assert!(!w.shows("Hinges") && !w.shows("Section turned"));
    w.app.settings.mode = UiMode::Advanced;
    w.frames(3);
    assert!(w.shows("Hinges") && w.shows("Section turned"));
    ok(&mut w);
    assert!(w.app.setup.editor.is_none(), "{:?}", w.app.error);
    let p = w.app.doc.project();
    assert_eq!(p.frames[0].beams.len(), 2);
    assert!(w.app.doc.active_study().unwrap().has_frame(p.frames[0].id));
    assert!(w.shows("Beams") && w.shows("Cross-sections"));
    let frame = p.frames[0].id;
    assert!(w.app.thin.get(frame_part(frame)).is_some());

    // The frame is one undo step, the section another.
    w.app.undo();
    w.frames(2);
    assert!(w.app.doc.project().frames.is_empty());
    w.app.undo();
    w.frames(2);
    assert_eq!(*w.app.doc.project(), empty);
}

#[test]
fn a_wrong_size_of_a_section_is_said_in_plain_words() {
    let mut w = Window::new();
    crate::editors::open_cross_section(&mut w.app, None);
    if let Some(Editor::CrossSection(e)) = w.app.setup.editor.as_mut() {
        e.sizes[1] = "30".into();
    }
    w.frames(3);
    assert!(w.shows("The wall must be thinner than half the diameter."));
    if let Some(Editor::CrossSection(e)) = w.app.setup.editor.as_mut() {
        e.sizes[1] = "2".into();
    }
    w.frames(3);
    ok(&mut w);
    let p = w.app.doc.project();
    assert_eq!(p.cross_sections[0].name, "Round tube 40 × 2");
    assert_eq!(
        p.cross_sections[0].shape,
        SectionShape::RoundTube {
            diameter: 40.0,
            wall: 2.0
        }
    );
    w.app.undo();
    assert!(w.app.doc.project().cross_sections.is_empty());
}

/// Two beams in an L with a section.
fn frame_of_two(w: &mut Window) -> simplesim_core::FrameId {
    crate::editors::open_beams(&mut w.app, None);
    let section = w
        .app
        .doc
        .apply(Command::AddCrossSection {
            name: "Bar".into(),
            shape: SectionShape::RoundBar { diameter: 20.0 },
        })
        .unwrap()
        .created[0];
    let Some(Editor::Beams(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    e.section = Some(simplesim_core::CrossSectionId(section));
    for p in [[0.0, 0.0, 0.0], [0.0, 0.0, 300.0], [200.0, 0.0, 300.0]] {
        e.place(simplesim_core::Vec3::new(p[0], p[1], p[2]));
    }
    w.frames(2);
    ok(w);
    w.app.doc.project().frames[0].id
}

#[test]
fn fixtures_and_loads_go_on_points_and_beams_and_the_study_runs() {
    let mut w = Window::new();
    let frame = frame_of_two(&mut w);
    let part = frame_part(frame);
    let study = w.app.doc.active_study().unwrap().id;
    let steel = simplesim_core::materials::starter_materials().remove(0);
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &steel).unwrap();

    crate::editors::handle_action(&mut w.app, crate::actions::Action::AddFixed);
    w.frames(2);
    face_click(&mut w, part, point_face(BeamPointId(1)));
    ok(&mut w);
    crate::editors::handle_action(&mut w.app, crate::actions::Action::AddForce);
    w.frames(2);
    face_click(&mut w, part, FaceId(2));
    assert!(w.shows("1 beam of 'Beams 1' picked."));
    // A second kind is not taken.
    face_click(&mut w, part, point_face(BeamPointId(3)));
    assert_eq!(w.app.status_note, crate::editors::frame_picks::ONE_KIND);
    if let Some(Editor::Load(e)) = w.app.setup.editor.as_mut() {
        e.components = [String::new(), String::new(), "-100".into()];
    }
    w.frames(2);
    ok(&mut w);
    let p = w.app.doc.project();
    assert_eq!(
        p.fixture_cells[0].fixtures[0].target,
        Target::BeamPoints {
            frame,
            points: vec![BeamPointId(1)]
        }
    );
    assert_eq!(
        p.load_cells[0].loads[0].target,
        Target::Beams {
            frame,
            beams: vec![BeamId(2)]
        }
    );
    // Editing a load on beams shows its beams again.
    let load = p.load_cells[0].loads[0].id;
    crate::editors::edit_item(&mut w.app, load.0);
    w.frames(3);
    assert!(w.shows("1 beam of 'Beams 1' picked."));
    w.app.setup.editor = None;
    let symbols = crate::view3d::symbols::frame_symbols(
        w.app.doc.project(),
        w.app.doc.active_study().unwrap(),
        frame,
    );
    assert!(symbols.len() >= 4, "{symbols:?}");

    // The window shows the results of beams without failing.
    w.app.start_run();
    assert_eq!(w.app.error, None);
    w.until("the run", |a| !a.run.is_running());
    w.frames(5);
    assert_eq!(w.app.error, None);
    assert!(w.app.store.get(study).is_some(), "{:?}", w.app.run.status);
}

#[test]
fn a_right_click_on_a_beam_row_gives_its_menu() {
    let mut w = Window::new();
    let frame = frame_of_two(&mut w);
    let at = w.find("Beam 2 · Bar").center();
    w.click_with(at, PointerButton::Secondary);
    w.click("Delete beam");
    let f = w.app.doc.project().frame(frame).unwrap();
    assert_eq!((f.beams.len(), f.points.len()), (1, 2));
    w.app.undo();
    w.frames(2);
    assert_eq!(w.app.doc.project().frame(frame).unwrap().beams.len(), 2);
}

/// A file in a folder of its own.
fn file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("simplesim-thin-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_replaced_cad_file_has_the_thickness_of_its_shell_measured_again_in_the_same_undo_step() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let (part, faces) = bracket(&mut w);
    crate::editors::shell::open(&mut w.app, part, None);
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.faces.extend(faces);
    }
    w.frames(2);
    measured(&mut w);
    ok(&mut w);
    let before = w.app.doc.project().clone();

    // The same bracket, 3 mm thick.
    let outline = vec![
        [0.0, 0.0],
        [80.0, 0.0],
        [80.0, 3.0],
        [3.0, 3.0],
        [3.0, 60.0],
        [0.0, 60.0],
    ];
    let bytes = build_step(&Solid::prism(outline, 0.0, 50.0)).unwrap();
    let path = file("thicker.step", &bytes);
    let job = crate::reimport::Job::start(&path, before.clone(), part).unwrap();
    w.app.setup.reimport.job = Some(job);
    w.until("the new file", |a| a.setup.reimport.job.is_none());
    w.click(&format!("{CHECK} Replace"));
    w.until("the thickness", |a| !crate::shell_measure::is_busy(a));
    assert_eq!(w.app.error, None);
    let got = thicknesses(&w, part);
    assert!(!got.is_empty());
    assert!(
        got.iter().all(|t| (t.0.unwrap() - 3.0).abs() < 1e-6),
        "{got:?}"
    );
    w.app.undo();
    w.frames(3);
    assert_eq!(*w.app.doc.project(), before);
}

#[test]
fn a_newer_file_of_lines_replaces_the_beams_after_a_report() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let lines = |height: u32| {
        let script = format!(
            "Point(1) = {{0,0,0}};\nPoint(2) = {{0,0,{height}}};\nPoint(3) = {{100,0,{height}}};\n\
             Line(1) = {{1,2}};\nLine(2) = {{2,3}};"
        );
        cad_of_script(&script, "step").unwrap()
    };
    w.import("lines.step", &lines(200));
    w.click("Import");
    w.frames(3);
    let before = w.app.doc.project().clone();
    let frame = before.frames[0].id;
    crate::reimport_frame::start(&mut w.app, frame, file("newer.step", &lines(250)));
    w.until("the new file", |a| !crate::reimport_frame::is_reading(a));
    assert_eq!(*w.app.doc.project(), before, "nothing before Replace");
    w.click(&format!("{CHECK} Replace"));
    assert_eq!(w.app.error, None);
    let points = &w.app.doc.project().frames[0].points;
    assert!(points.iter().any(|p| (p.position.z - 250.0).abs() < 1e-6));
    w.app.undo();
    assert_eq!(*w.app.doc.project(), before);
}

#[test]
fn a_force_goes_on_a_clicked_edge_of_a_sheet() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    // Tall enough for the whole editor above the Studies area.
    w.size = egui::vec2(1500.0, 1300.0);
    let (part, faces) = bracket(&mut w);
    crate::editors::shell::open(&mut w.app, part, None);
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.faces.extend(faces);
    }
    w.frames(2);
    measured(&mut w);
    ok(&mut w);
    crate::editors::handle_action(&mut w.app, crate::actions::Action::AddForce);
    w.until("the edges", |a| {
        a.view.measure.as_ref().is_some_and(|o| !o.edges.is_empty())
    });
    // An edge of the shell's faces.
    let edge = w
        .app
        .doc
        .project()
        .part(part)
        .unwrap()
        .shell
        .clone()
        .unwrap()
        .edges[0];
    w.app.view.push_event(ViewEvent::MeasureClick {
        part,
        pick: Some(simplesim_mesh::Pick::Edge(edge.0)),
        hide: false,
    });
    w.frames(2);
    assert!(w.shows("1 edge picked."));
    if let Some(Editor::Load(e)) = w.app.setup.editor.as_mut() {
        e.components = [String::new(), String::new(), "-50".into()];
        e.direction = crate::editors::load::Direction::Components;
    }
    w.frames(2);
    assert!(w.shows("Total, shared by the edges"));
    ok(&mut w);
    assert_eq!(
        w.app.doc.project().load_cells[0].loads[0].target,
        Target::PartEdges {
            part,
            edges: vec![edge]
        }
    );
}

#[test]
fn a_design_study_offers_thickness_and_section_sizes_and_shows_the_note_of_a_row() {
    use simplesim_core::cross_section::SectionSize;
    use simplesim_core::design::{DesignParameter, DesignValues, RowState};
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let frame = frame_of_two(&mut w);
    let section = w.app.doc.project().cross_sections[0].id;
    let (part, faces) = bracket(&mut w);
    crate::editors::shell::open(&mut w.app, part, None);
    if let Some(Editor::Shell(e)) = w.app.setup.editor.as_mut() {
        e.faces.extend(faces.clone());
    }
    w.frames(2);
    measured(&mut w);
    ok(&mut w);
    let study = w.app.doc.active_study().unwrap().id;
    let offered: Vec<String> = crate::design::form::settings_for(w.app.doc.project(), study)
        .into_iter()
        .map(|s| s.0)
        .collect();
    for wanted in [
        "Part 'bracket': thickness".to_string(),
        format!("Part 'bracket': thickness of face {}", faces[0].0),
        "Cross-section 'Bar': diameter".to_string(),
    ] {
        assert!(offered.contains(&wanted), "{wanted}: {offered:?}");
    }

    // A frame alone, so that the runs are quick.
    w.app
        .doc
        .apply(Command::SetStudyParts {
            study,
            parts: Vec::new(),
        })
        .unwrap();
    let steel = simplesim_core::materials::starter_materials().remove(0);
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &steel).unwrap();
    let points = |id| Target::BeamPoints {
        frame,
        points: vec![BeamPointId(id)],
    };
    w.app
        .doc
        .apply(Command::AddFixture {
            study,
            name: "Base".into(),
            target: points(1),
            kind: simplesim_core::FixtureKind::Fixed,
        })
        .unwrap();
    w.app
        .doc
        .apply(Command::AddLoad {
            study,
            name: "Push".into(),
            target: points(3),
            kind: simplesim_core::LoadKind::Force {
                direction: simplesim_core::ForceDirection::Vector {
                    force: simplesim_core::Vec3::new(0.0, 0.0, -100.0),
                    system: None,
                },
                distribution: simplesim_core::ForceDistribution::Total,
            },
        })
        .unwrap();
    let id = w
        .app
        .doc
        .apply(Command::AddDesignStudy {
            name: "Bar size".into(),
            study,
            parameter: DesignParameter::CrossSection {
                cross_section: section,
                size: SectionSize::Diameter,
            },
            values: DesignValues::List {
                values: vec![20.0, 30.0],
            },
        })
        .unwrap()
        .created[0];
    let id = simplesim_core::DesignStudyId(id);
    w.app.settings.mode = UiMode::Advanced;
    w.app.design.open = true;
    w.app.design.selected = Some(id);
    w.joined();
    w.app.start_design_run(id);
    w.until("the runs", |a| !a.design.is_running());
    let table = w.app.doc.project().design_study(id).unwrap().table.clone();
    assert!(table.iter().all(|r| r.state == RowState::Done), "{table:?}");
    assert!(w.shows("Cross-section 'Bar' diameter (mm)"));

    // A row's note is on screen.
    let mut row = table[0].clone();
    row.note = Some("joint 'A' is gone".into());
    w.app
        .doc
        .apply(Command::RecordDesignRow { id, index: 0, row })
        .unwrap();
    w.frames(3);
    assert!(w.shows("Run 1: joint 'A' is gone."));
}
