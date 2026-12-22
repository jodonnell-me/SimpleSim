//! Tests of the split editors: a 40 x 30 x 10 plate read with Gmsh. Skipped with a note
//! when Gmsh is missing, unless `SIMPLESIM_REQUIRE_GMSH=1`.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::time::Duration;

use simplesim_core::run::study_inputs_hash;
use simplesim_core::{DisplayUnits, FaceId, FaceKind, LoadKind, SplitId, Target};
use simplesim_mesh::{Solid, build_step};

use super::*;
use crate::editors::load::{LoadChoice, LoadEditor};
use crate::editors::section::{SectionPanel, StudyType, compute};
use crate::editors::split_line::{PlaneWay, SplitLineEditor, Way};

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH) but could not be loaded"
    );
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

fn app_with_plate() -> SimpleSimApp {
    let bytes = build_step(&Solid::cuboid([0.0; 3], [40.0, 30.0, 10.0])).unwrap();
    let cad = simplesim_mesh::import_cad("plate.step", &bytes).unwrap();
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    crate::import::add_part_with_edges(&mut app.doc, "plate.step", bytes, cad.faces, cad.edges)
        .unwrap();
    app
}

fn top_face(app: &SimpleSimApp) -> FaceId {
    let part = &app.doc.project().parts[0];
    part.whole_faces()
        .iter()
        .find(|f| f.kind == FaceKind::Plane && f.normal.is_some_and(|n| n.z > 0.9))
        .unwrap()
        .id
}

/// Waits for the open editor's preview, then returns the commands OK would apply.
fn wait(app: &SimpleSimApp, editor: &mut Editor) -> Result<Vec<Command>, String> {
    let project = app.doc.project();
    for _ in 0..600 {
        let busy = match editor {
            Editor::SplitLine(e) => e.sync(project),
            Editor::SplitPoint(e) => e.sync(project),
            _ => false,
        };
        if !busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    editor.commands(project, app.doc.active_study())
}

fn apply(app: &mut SimpleSimApp, commands: Vec<Command>) {
    app.doc
        .apply_group("test", |g| {
            for c in commands {
                g.apply(c)?;
            }
            Ok(())
        })
        .unwrap();
}

fn line_editor(app: &SimpleSimApp, face: FaceId) -> Editor {
    let part = app.doc.project().parts[0].id;
    Editor::SplitLine(Box::new(SplitLineEditor::new(
        app.doc.project(),
        part,
        &BTreeSet::from([face]),
    )))
}

#[test]
fn each_way_reads_the_typed_values_in_the_display_units() {
    if !gmsh_ready() {
        return;
    }
    let mut app = app_with_plate();
    app.doc
        .apply(Command::SetDisplayUnits {
            units: DisplayUnits::Ips,
        })
        .unwrap();
    let top = top_face(&app);
    let mut editor = line_editor(&app, top);
    let Editor::SplitLine(e) = &mut editor else {
        unreachable!()
    };
    e.way = Way::Circle;
    e.centre = ["1".into(), "0.5".into(), "0.3937".into()];
    e.diameter = "0.5".into();
    let kind = e.kind(app.doc.project()).unwrap();
    let simplesim_core::split::SplitLineKind::Circle {
        centre, diameter, ..
    } = kind
    else {
        panic!("{kind:?}")
    };
    assert!((centre.x - 25.4).abs() < 1e-9 && (centre.y - 12.7).abs() < 1e-9);
    assert!((diameter - 12.7).abs() < 1e-9);
    e.way = Way::Plane;
    e.plane = PlaneWay::Axis(simplesim_core::PartAxis::X);
    e.position = String::new();
    assert!(e.kind(app.doc.project()).unwrap_err().contains("in in"));
}

#[test]
fn a_new_line_is_one_command_that_makes_results_out_of_date_and_undoes() {
    if !gmsh_ready() {
        return;
    }
    let mut app = app_with_plate();
    let study = app.doc.active_study().unwrap().id;
    let before = study_inputs_hash(app.doc.project(), study);
    let top = top_face(&app);
    let mut editor = line_editor(&app, top);
    let Editor::SplitLine(e) = &mut editor else {
        unreachable!()
    };
    e.position = "15".into();
    assert_eq!(
        editor.commands(app.doc.project(), None),
        Err("Working out the split…".into())
    );
    let commands = wait(&app, &mut editor).unwrap();
    assert!(matches!(commands[..], [Command::AddSplitLine { .. }]));
    apply(&mut app, commands);
    let part = &app.doc.project().parts[0];
    assert_eq!(part.split_lines.len(), 1);
    assert_eq!(part.pieces_of(top).unwrap().len(), 2);
    assert_ne!(study_inputs_hash(app.doc.project(), study), before);

    // Editing: only a new name is a rename; a new position is an update.
    let id = part.split_lines[0].id;
    let mut editor = Editor::SplitLine(Box::new(
        SplitLineEditor::edit(app.doc.project(), id).unwrap(),
    ));
    assert_eq!(wait(&app, &mut editor).unwrap(), Vec::new());
    let Editor::SplitLine(e) = &mut editor else {
        unreachable!()
    };
    e.name = "Cut".into();
    assert!(matches!(
        wait(&app, &mut editor).unwrap()[..],
        [Command::Rename { .. }]
    ));
    let Editor::SplitLine(e) = &mut editor else {
        unreachable!()
    };
    e.position = "20".into();
    let commands = wait(&app, &mut editor).unwrap();
    assert!(matches!(
        commands[..],
        [Command::UpdateSplitLine { .. }, Command::Rename { .. }]
    ));

    // Deleting puts the whole face back; undo brings the split back.
    delete(&mut app, id);
    let ctx = egui::Context::default();
    for _ in 0..600 {
        delete_frame(&mut app, &ctx);
        if app.setup.split_delete.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(app.doc.project().parts[0].split_lines.is_empty());
    app.doc.undo().unwrap();
    assert_eq!(app.doc.project().parts[0].split_lines.len(), 1);
}

#[test]
fn a_line_that_divides_nothing_is_refused_in_plain_words() {
    if !gmsh_ready() {
        return;
    }
    let app = app_with_plate();
    let mut editor = line_editor(&app, top_face(&app));
    let Editor::SplitLine(e) = &mut editor else {
        unreachable!()
    };
    e.position = "500".into();
    let message = wait(&app, &mut editor).unwrap_err();
    assert!(message.len() > 20, "{message}");
    assert_eq!(app.doc.project().parts[0].split_lines.len(), 0);
}

#[test]
fn splitting_from_a_load_editor_keeps_what_was_typed_and_picks_the_pieces() {
    if !gmsh_ready() {
        return;
    }
    let mut app = app_with_plate();
    let top = top_face(&app);
    let mut load = LoadEditor::new(
        app.doc.project(),
        app.doc.active_study().unwrap(),
        LoadChoice::Pressure,
    );
    load.faces.insert(top);
    load.value = "2.5".into();
    load.name = "Clamp".into();
    let request = Request::Faces(load.faces.clone());
    start_from_editor(&mut app, Editor::Load(load), request);
    assert!(app.setup.suspended.is_some());
    let mut editor = app.setup.editor.take().unwrap();
    let Editor::SplitLine(e) = &mut editor else {
        panic!("the split editor opens")
    };
    assert_eq!(e.faces, BTreeSet::from([top]));
    e.position = "10".into();
    let commands = wait(&app, &mut editor).unwrap();
    let before = app.doc.project().clone();
    apply(&mut app, commands.clone());
    resume(&mut app, Some((before, commands)));
    let Some(Editor::Load(load)) = &app.setup.editor else {
        panic!("the load editor comes back")
    };
    assert_eq!((load.value.as_str(), load.name.as_str()), ("2.5", "Clamp"));
    let pieces = app.doc.project().parts[0].pieces_of(top).unwrap();
    assert_eq!(load.faces, pieces.into_iter().collect());
}

/// The load editor's `Split this face…` on `picked`, the new line at `position`, and OK.
fn split_again(app: &mut SimpleSimApp, picked: BTreeSet<FaceId>, position: &str) {
    let mut load = LoadEditor::new(
        app.doc.project(),
        app.doc.active_study().unwrap(),
        LoadChoice::Pressure,
    );
    load.faces = picked.clone();
    load.value = "2.5".into();
    start_from_editor(app, Editor::Load(load), Request::Faces(picked));
    let mut editor = app.setup.editor.take().unwrap();
    let Editor::SplitLine(e) = &mut editor else {
        panic!("the split editor opens")
    };
    e.position = position.into();
    let commands = wait(app, &mut editor).unwrap();
    let before = app.doc.project().clone();
    apply(app, commands.clone());
    resume(app, Some((before, commands)));
}

/// The faces of the load editor that came back.
fn back(app: &SimpleSimApp) -> BTreeSet<FaceId> {
    let Some(Editor::Load(load)) = &app.setup.editor else {
        panic!("the load editor comes back")
    };
    load.faces.clone()
}

#[test]
fn splitting_a_face_that_is_already_split_follows_the_picked_piece_only() {
    if !gmsh_ready() {
        return;
    }
    let mut app = app_with_plate();
    let top = top_face(&app);
    split_again(&mut app, BTreeSet::from([top]), "10");
    let pieces = app.doc.project().parts[0].pieces_of(top).unwrap();
    app.setup.editor = None;

    // Both pieces picked: the split editor names their face once, not on and off again.
    let both: BTreeSet<FaceId> = pieces.iter().copied().collect();
    let editor = SplitLineEditor::new(app.doc.project(), app.doc.project().parts[0].id, &both);
    assert_eq!(editor.faces, BTreeSet::from([top]));

    // One piece picked, then a second line: the pieces inside it, as a saved load gets.
    let part = &app.doc.project().parts[0];
    let small = *pieces
        .iter()
        .min_by(|a, b| {
            let area = |f: &FaceId| part.find_face(*f).unwrap().area;
            area(a).total_cmp(&area(b))
        })
        .unwrap();
    let area = part.find_face(small).unwrap().area;
    let mut load = LoadEditor::new(
        app.doc.project(),
        app.doc.active_study().unwrap(),
        LoadChoice::Pressure,
    );
    load.faces.insert(small);
    load.value = "2.5".into();
    load.name = "Saved".into();
    let editor = Editor::Load(load);
    let commands = editor.commands(app.doc.project(), app.doc.active_study());
    apply(&mut app, commands.unwrap());

    split_again(&mut app, BTreeSet::from([small]), "5");
    let part = &app.doc.project().parts[0];
    let picked = back(&app);
    assert!(!picked.is_empty());
    let sum: f64 = picked
        .iter()
        .map(|f| part.find_face(*f).unwrap().area)
        .sum();
    assert!((sum - area).abs() < 1e-6 * area, "{sum} {area}");
    let study = app.doc.active_study().unwrap();
    let cell = app.doc.project().load_cell(study.load_cell).unwrap();
    let Target::Faces { faces, .. } = &cell
        .loads
        .iter()
        .find(|l| l.name == "Saved")
        .unwrap()
        .target
    else {
        panic!("a load on faces")
    };
    let saved: BTreeSet<FaceId> = faces.iter().copied().collect();
    assert_eq!(saved, picked);
}

#[test]
fn an_item_left_without_faces_is_listed_before_ok() {
    if !gmsh_ready() {
        return;
    }
    let mut app = app_with_plate();
    let top = top_face(&app);
    let mut editor = line_editor(&app, top);
    if let Editor::SplitLine(e) = &mut editor {
        e.position = "10".into();
    }
    let commands = wait(&app, &mut editor).unwrap();
    apply(&mut app, commands);
    let part = app.doc.project().parts[0].clone();
    let piece = part.pieces_of(top).unwrap()[0];
    let study = app.doc.active_study().unwrap().id;
    app.doc
        .apply(Command::AddLoad {
            study,
            name: "On one piece".into(),
            target: Target::Faces {
                part: part.id,
                faces: vec![piece],
            },
            kind: LoadKind::Pressure { value: 1.0.into() },
        })
        .unwrap();
    let id: SplitId = part.split_lines[0].id;
    let mut editor = Editor::SplitLine(Box::new(
        SplitLineEditor::edit(app.doc.project(), id).unwrap(),
    ));
    if let Editor::SplitLine(e) = &mut editor {
        e.position = "20".into();
    }
    wait(&app, &mut editor).unwrap();
    let Editor::SplitLine(e) = &editor else {
        unreachable!()
    };
    assert!(
        e.notes.iter().any(|l| l.contains("On one piece")),
        "{:?}",
        e.notes
    );
}

/// The plate with a 2D plane-stress shape across Z.
fn app_with_shape() -> SimpleSimApp {
    let mut app = app_with_plate();
    let part = app.doc.project().parts[0].clone();
    let bounds = Some((
        simplesim_core::Vec3::new(0.0, 0.0, 0.0),
        simplesim_core::Vec3::new(40.0, 30.0, 10.0),
    ));
    let panel = SectionPanel::new(app.doc.project(), part.id, StudyType::PlaneStress, bounds);
    let request = panel.request(app.doc.project()).unwrap();
    let computed = compute(&part, &request).unwrap();
    for command in panel.commands(app.doc.project(), &computed).unwrap() {
        let outcome = app.doc.apply(command).unwrap();
        if let Some(study) = outcome.created.get(1) {
            app.doc.set_active_study(simplesim_core::StudyId(*study));
        }
    }
    app
}

#[test]
fn a_split_point_takes_a_distance_or_a_share_from_either_end() {
    if !gmsh_ready() {
        return;
    }
    let mut app = app_with_shape();
    let section = app.doc.project().sections[0].clone();
    let edge = section.edges.iter().find(|e| e.length > 39.0).unwrap().id;
    let mut editor = Editor::SplitPoint(Box::new(SplitPointEditor::new(
        app.doc.project(),
        section.id,
        Some(edge),
    )));
    let Editor::SplitPoint(e) = &mut editor else {
        unreachable!()
    };
    e.percent = false;
    e.from = simplesim_core::split::EdgeEnd::End;
    e.amount = "10".into();
    let commands = wait(&app, &mut editor).unwrap();
    assert!(matches!(commands[..], [Command::AddSplitPoint { .. }]));
    apply(&mut app, commands);
    let section = app.doc.project().sections[0].clone();
    let mut lengths: Vec<f64> = section
        .pieces_of(edge)
        .unwrap()
        .iter()
        .map(|id| section.edge(*id).unwrap().length)
        .collect();
    lengths.sort_by(f64::total_cmp);
    assert!((lengths[0] - 10.0).abs() < 1e-6 && (lengths[1] - 30.0).abs() < 1e-6);
    // The work tree lists it under "Split lines".
    let study = app.doc.active_study();
    let rows = crate::status::tree_rows(app.doc.project(), study, &app.run, &app.store);
    let row = rows.iter().position(|r| r.title == FOLDER).unwrap();
    assert_eq!(rows[row - 1].title, "2D shape");
    assert_eq!(rows[row].children[0].name, "Split point 1");
}

#[test]
fn the_folder_shows_only_when_there_is_a_split() {
    if !gmsh_ready() {
        return;
    }
    let app = app_with_plate();
    let rows = crate::status::tree_rows(
        app.doc.project(),
        app.doc.active_study(),
        &app.run,
        &app.store,
    );
    assert!(rows.iter().all(|r| r.title != FOLDER));
}

#[test]
fn splitting_a_2d_edge_that_is_already_split_follows_the_picked_piece_only() {
    use crate::editors::edges::{EdgeEditor, EdgeFixtureEditor};
    use crate::editors::fixture::SupportType;
    if !gmsh_ready() {
        return;
    }
    let mut app = app_with_shape();
    let section = app.doc.project().sections[0].id;
    let edge = app.doc.project().sections[0]
        .edges
        .iter()
        .find(|e| e.length > 39.0)
        .unwrap()
        .id;
    // The edge editor's split on `picked`, a point at `percent` of the whole edge.
    let split = |app: &mut SimpleSimApp, picked: EdgeId, percent: &str| {
        let study = app.doc.active_study().unwrap();
        let mut fixture = EdgeFixtureEditor::new(app.doc.project(), study, SupportType::Fixed);
        fixture.edges.insert(picked);
        app.setup.editor = None;
        let editor = Editor::Edge(EdgeEditor::Fixture(fixture));
        start_from_editor(app, editor, Request::Edge(picked));
        let mut editor = app.setup.editor.take().unwrap();
        let Editor::SplitPoint(e) = &mut editor else {
            panic!("the split editor opens")
        };
        e.percent = true;
        e.amount = percent.into();
        let commands = wait(app, &mut editor).unwrap();
        let before = app.doc.project().clone();
        apply(app, commands.clone());
        resume(app, Some((before, commands)));
        let Some(Editor::Edge(EdgeEditor::Fixture(back))) = &app.setup.editor else {
            panic!("the edge editor comes back")
        };
        back.edges.clone()
    };
    let halves = split(&mut app, edge, "50");
    assert_eq!(halves.len(), 2);
    let small = *halves.iter().next().unwrap();
    let length = |app: &SimpleSimApp, id: EdgeId| {
        let section = app.doc.project().section(section).unwrap();
        section.edges.iter().find(|e| e.id == id).unwrap().length
    };
    let had = length(&app, small);
    // A second point on the same edge, asked for from one half.
    let picked = split(&mut app, small, "25");
    let sum: f64 = picked.iter().map(|e| length(&app, *e)).sum();
    assert!((sum - had).abs() < 1e-6 * had, "{picked:?} {sum} {had}");
}

#[test]
fn another_command_discards_the_waiting_load_editor_with_the_split_editor() {
    use crate::actions::Action;
    if !gmsh_ready() {
        return;
    }
    let mut app = app_with_plate();
    let top = top_face(&app);
    let start = |app: &mut SimpleSimApp| {
        let study = app.doc.active_study().unwrap();
        let mut load = LoadEditor::new(app.doc.project(), study, LoadChoice::Pressure);
        load.value = "2.5".into();
        let request = Request::Faces(BTreeSet::from([top]));
        start_from_editor(app, Editor::Load(load), request);
    };
    // While the split editor is open the load editor waits, also from frame to frame.
    let ctx = egui::Context::default();
    start(&mut app);
    frame(&mut app, &ctx);
    let Some(Editor::Load(load)) = app.setup.suspended.as_deref() else {
        panic!("the load editor waits")
    };
    assert_eq!(load.value, "2.5");
    // A toolbar command discards any open editor, so also the one that waits: it must
    // not come back when the new editor closes.
    crate::editors::handle_action(&mut app, Action::AddFixed);
    frame(&mut app, &ctx);
    assert!(matches!(app.setup.editor, Some(Editor::Fixture(_))));
    assert!(app.setup.suspended.is_none());
    // The 2D shape panel discards an open editor, so also the one that waits.
    app.setup.editor = None;
    start(&mut app);
    crate::editors::close_for_panel(&mut app);
    assert!(app.setup.editor.is_none() && app.setup.suspended.is_none());
}
