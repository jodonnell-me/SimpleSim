//! The right-click menu on a face in the 3D view (`docs/UI.md`, "Right-click menus"). The
//! viewport opens it as an egui context menu when `ViewState::menu_face` is set (see
//! `layout/viewport.rs`). Its entries start an editor with the face picked, add the face to
//! the open editor, add the face to a face group, or hide it while an editor is open.
//!
//! While an editor is open, the "here" entries never replace it: they add the face to the
//! open editor's picks when that editor takes faces of that kind, and are greyed with a
//! reason otherwise.

use egui::{Button, RichText, Ui};
use simplesim_core::{Command, FaceGroupId, FaceId, FaceKind};

use super::{
    Editor, FaceGroupEditor, FixtureEditor, LoadChoice, LoadEditor, apply_and_report, face_label,
    open_with_face,
};
use crate::actions::Action;
use crate::app::SimpleSimApp;

/// The kind of "here" entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Here {
    /// Add fixture here.
    Fixture,
    /// Add load here.
    Load,
    /// New face group with this face.
    FaceGroup,
}

/// Whether the open editor can take the face for `want`. `Ok(())` when no editor is open or
/// the open editor takes faces of that kind; otherwise the plain-English reason the entry
/// is greyed.
pub fn here_state(editor: Option<&Editor>, want: Here) -> Result<(), String> {
    let Some(editor) = editor else {
        return Ok(());
    };
    let accepts = match (editor, want) {
        (Editor::Fixture(e), Here::Fixture) => e.group.is_none(),
        (Editor::Load(e), Here::Load) => e.group.is_none(),
        (Editor::FaceGroup(_), Here::FaceGroup) => true,
        _ => false,
    };
    if accepts {
        Ok(())
    } else {
        Err("Finish or cancel the open editor first".into())
    }
}

/// Applies a "here" entry. `Ok(true)`: the face was added to the open editor's picks.
/// `Ok(false)`: no editor is open, so the caller opens a new one. `Err`: nothing changed.
pub fn add_here(editor: &mut Option<Editor>, face: FaceId, want: Here) -> Result<bool, String> {
    here_state(editor.as_ref(), want)?;
    let Some(open) = editor.as_mut() else {
        return Ok(false);
    };
    if let Some(picks) = open.picks_mut() {
        picks.insert(face);
    }
    Ok(true)
}

/// The entries for a beam or a point of a frame.
fn beam_contents(
    app: &mut SimpleSimApp,
    ui: &mut Ui,
    frame: simplesim_core::FrameId,
    face: FaceId,
) {
    let point = crate::view3d::thin::face_point(face);
    let title = match point {
        Some(p) => format!("Point {}", p.0),
        None => format!("Beam {}", face.0),
    };
    ui.label(RichText::new(title).weak());
    ui.separator();
    let open = app.setup.editor.is_some();
    let fixture = ui.add_enabled(!open, Button::new("Add fixture here"));
    if fixture.clicked() {
        ui.close();
        super::open(app, |p, s| Editor::Fixture(FixtureEditor::new(p, s)));
        pick(app, frame, face);
    }
    let load = ui.add_enabled(!open, Button::new("Add load here"));
    if load.clicked() {
        ui.close();
        super::open(app, |p, s| {
            Editor::Load(LoadEditor::new(p, s, LoadChoice::Force))
        });
        pick(app, frame, face);
    }
    if point.is_none() && !open {
        ui.separator();
        crate::layout::thin_tree::beam_menu(app, ui, frame, face.0);
    }
}

fn pick(app: &mut SimpleSimApp, frame: simplesim_core::FrameId, face: FaceId) {
    if let Some(editor) = app.setup.editor.as_mut() {
        // A new editor has nothing picked, so nothing can stand in the way.
        let _ = editor.frame_clicked(frame, face);
    }
}

/// The menu's entries for the face in `ViewState::menu_face`. Called from the viewport's
/// context menu; does nothing when no face is set.
pub fn contents(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(face) = app.view.menu_face else {
        ui.close();
        return;
    };
    // Beams and their points have entries of their own.
    if let Some(part) = app.view.menu_part
        && let Some(frame) = app.doc.project().frame(simplesim_core::FrameId(part.0))
    {
        let frame = frame.id;
        beam_contents(app, ui, frame, face);
        return;
    }
    let (kind, groups) = face_info(app, face);
    ui.label(RichText::new(face_label(face, kind)).weak());
    ui.separator();

    // With several parts: what can be done to the part under the cursor.
    if let Some(part) = app.view.menu_part
        && app.doc.active_study().is_some_and(|s| s.is_assembly())
    {
        crate::layout::parts_tree::view_menu(app, ui, part);
        ui.separator();
    }

    let fixture = here_state(app.setup.editor.as_ref(), Here::Fixture);
    if here_button(
        ui,
        "Add fixture here",
        crate::ui_help::more::ids::FACE_ADD_FIXTURE,
        &fixture,
    ) {
        ui.close();
        act_here(app, face, Here::Fixture, |p, s| {
            Editor::Fixture(FixtureEditor::new(p, s))
        });
    }
    let load = here_state(app.setup.editor.as_ref(), Here::Load);
    if here_button(
        ui,
        "Add load here",
        crate::ui_help::more::ids::FACE_ADD_LOAD,
        &load,
    ) {
        ui.close();
        act_here(app, face, Here::Load, |p, s| {
            Editor::Load(LoadEditor::new(p, s, LoadChoice::Force))
        });
    }
    // Measure replaces an open editor, so it is offered only when no editor is open.
    let measure = match app.setup.editor {
        Some(_) => Err("Finish or cancel the open editor first".to_owned()),
        None => Ok(()),
    };
    if here_button(
        ui,
        "Measure",
        crate::ui_help::more::ids::FACE_MEASURE,
        &measure,
    ) {
        ui.close();
        let part = app.view.menu_part;
        crate::measure::handle_action(app, Action::Measure);
        if let Some(part) = part {
            crate::measure::choose_part(app, part);
        }
    }

    let part = (app.view.menu_part).or_else(|| app.doc.active_study().and_then(|s| s.part));
    if let Some(part) = part
        && app.doc.active_study().is_some_and(|s| !s.dimension.is_2d())
    {
        let free = match app.setup.editor {
            Some(_) => Err("Finish or cancel the open editor first".to_owned()),
            None => Ok(()),
        };
        if app.doc.project().is_shell(part) {
            if free.is_ok() {
                crate::layout::thin_tree::shell_menu(app, ui, part);
            }
        } else {
            let entry = ui.add_enabled(free.is_ok(), Button::new("Make a shell from this face"));
            let entry = match free {
                Ok(()) => entry,
                Err(why) => entry.on_disabled_hover_text(why),
            };
            if entry.clicked() {
                ui.close();
                super::shell::open(app, part, Some(face));
            }
        }
    }

    look_closer_entry(app, ui, face);

    let editing_group = matches!(app.setup.editor, Some(Editor::FaceGroup(_)));
    let mut chosen: Option<FaceGroupId> = None;
    if groups.is_empty() {
        ui.add_enabled(false, Button::new("Add to face group"))
            .on_disabled_hover_text("No face groups on this part yet. Make one with Face group.");
    } else if editing_group {
        ui.add_enabled(false, Button::new("Add to face group"))
            .on_disabled_hover_text("Finish or cancel the open face group first");
    } else {
        ui.menu_button("Add to face group", |ui| {
            for (id, name) in &groups {
                if ui.button(name.as_str()).clicked() {
                    chosen = Some(*id);
                    ui.close();
                }
            }
        });
    }
    let group = here_state(app.setup.editor.as_ref(), Here::FaceGroup);
    if here_button(
        ui,
        "New face group with this face",
        crate::ui_help::more::ids::FACE_NEW_GROUP,
        &group,
    ) {
        ui.close();
        act_here(app, face, Here::FaceGroup, |p, s| {
            Editor::FaceGroup(FaceGroupEditor::new(p, s))
        });
    }
    if let Some(group) = chosen {
        ui.close();
        add_to_group(app, group, face);
    }

    ui.separator();
    let editing = app.setup.editor.is_some();
    let hide = ui.add_enabled(editing, Button::new("Hide"));
    let hide = crate::ui_help::meta(ui, hide, crate::ui_help::more::ids::FACE_HIDE);
    if hide
        .on_disabled_hover_text("Hiding works while a fixture, load or face group is being set up")
        .clicked()
    {
        ui.close();
        hide_here(app, face);
    }

    // "Ask AI about this": the fixtures and loads that act on this face.
    let choices = app.face_ask_choices(face);
    match choices.len() {
        0 => {}
        1 => {
            if let Some((_, subject)) = choices.into_iter().next() {
                app.ask_ai_entry(ui, subject);
            }
        }
        _ => {
            let mut picked = None;
            ui.menu_button(crate::agent::ask::ENTRY, |ui| {
                for (label, subject) in &choices {
                    if ui.button(label.as_str()).clicked() {
                        picked = Some(subject.clone());
                        ui.close();
                    }
                }
            });
            if let Some(subject) = picked {
                let ctx = ui.ctx().clone();
                app.ask_ai(&ctx, subject);
            }
        }
    }
}

/// "Look closer here": a fine model round the clicked face, or round all the selected faces
/// when the clicked one is among them.
fn look_closer_entry(app: &mut SimpleSimApp, ui: &mut Ui, face: FaceId) {
    let why = match (app.setup.editor.is_some(), app.doc.active_study()) {
        (true, _) => Some("Finish or cancel the open editor first".to_owned()),
        (false, Some(study)) => crate::fine::refusal(app.doc.project(), study),
        (false, None) => Some("Add a study first.".to_owned()),
    };
    let button = ui.add_enabled(why.is_none(), Button::new(crate::fine::LOOK_CLOSER));
    let button = crate::ui_help::meta(ui, button, crate::ui_help::more::ids::FINE_LOOK_CLOSER);
    let button = match why {
        Some(why) => button.on_disabled_hover_text(why),
        None => button,
    };
    if button.clicked() {
        ui.close();
        let picked = &app.setup.idle_selection;
        let faces = if picked.contains(&face) && app.setup.idle_part == app.view.menu_part {
            picked.iter().copied().collect()
        } else {
            vec![face]
        };
        crate::fine::look_closer_faces(app, &faces);
    }
}

/// The menu's Hide. With several parts the editor picks on one of them, and only that
/// part's faces can be hidden.
fn hide_here(app: &mut SimpleSimApp, face: FaceId) {
    let Some(part) = app.view.menu_part else {
        app.view.hidden_faces.insert(face);
        return;
    };
    if app.doc.active_study().is_some_and(|s| s.is_assembly())
        && let Some(editor) = app.setup.editor.as_mut()
        && editor.part() != Some(part)
        && !editor.set_part(part)
    {
        app.status_note = "Only faces of the part being picked on can be hidden".into();
        return;
    }
    app.view.hide_face(part, face);
}

/// One "here" button: enabled when `state` is Ok, otherwise greyed with its reason. True
/// when clicked.
fn here_button(
    ui: &mut Ui,
    label: &str,
    id: crate::ui_help::UiId,
    state: &Result<(), String>,
) -> bool {
    match state {
        Ok(()) => {
            let button = ui.button(label);
            crate::ui_help::meta(ui, button, id).clicked()
        }
        Err(reason) => {
            ui.add_enabled(false, Button::new(label))
                .on_disabled_hover_text(reason.as_str());
            false
        }
    }
}

/// Runs a "here" entry: adds the face to the open editor, or opens a new editor with it.
fn act_here(
    app: &mut SimpleSimApp,
    face: FaceId,
    want: Here,
    make: impl FnOnce(&simplesim_core::Project, &simplesim_core::Study) -> Editor,
) {
    if let Some(part) = app.view.menu_part
        && here_state(app.setup.editor.as_ref(), want).is_ok()
        && let Some(editor) = app.setup.editor.as_mut()
        && editor.part().is_some_and(|p| p != part)
        && !editor.set_part(part)
    {
        app.status_note = super::OTHER_PART.into();
        return;
    }
    match add_here(&mut app.setup.editor, face, want) {
        Ok(true) => app.status_note = "Face added to the open editor".into(),
        Ok(false) => open_with_face(app, face, make),
        Err(reason) => app.status_note = reason,
    }
}

/// The face's kind, and the face groups of the study's part (id and name).
fn face_info(app: &SimpleSimApp, face: FaceId) -> (Option<FaceKind>, Vec<(FaceGroupId, String)>) {
    let project = app.doc.project();
    let part = app
        .view
        .menu_part
        .or_else(|| app.doc.active_study().and_then(|s| s.part));
    let kind = part
        .and_then(|p| project.part(p))
        .and_then(|p| p.faces.iter().find(|f| f.id == face).map(|f| f.kind));
    let groups = part.map_or_else(Vec::new, |p| {
        project
            .face_groups
            .iter()
            .filter(|g| g.part == p)
            .map(|g| (g.id, g.name.clone()))
            .collect()
    });
    (kind, groups)
}

/// Adds the face to a face group as one undo step. A face already in the group is left as
/// it is.
fn add_to_group(app: &mut SimpleSimApp, group: FaceGroupId, face: FaceId) {
    let Some(current) = app.doc.project().face_group(group).map(|g| g.faces.clone()) else {
        return;
    };
    if current.contains(&face) {
        app.status_note = "That face is already in this face group".into();
        return;
    }
    let mut faces = current;
    faces.push(face);
    faces.sort();
    apply_and_report(app, Command::SetFaceGroupFaces { id: group, faces });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{Face, FaceKind, Vec3};
    use std::collections::BTreeSet;

    fn face(id: u32) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: Some(Vec3::new(0.0, 0.0, 1.0)),
            axis: None,
            radius: None,
            fingerprint: format!("plane {id}"),
        }
    }

    fn doc() -> Document {
        let mut doc = Document::new();
        let faces = (1..=3).map(face).collect();
        crate::import::add_part(&mut doc, "bracket.step", b"x".to_vec(), faces).unwrap();
        doc
    }

    #[test]
    fn with_no_editor_open_a_new_one_is_opened_and_nothing_is_added() {
        let mut editor = None;
        assert_eq!(add_here(&mut editor, FaceId(1), Here::Fixture), Ok(false));
        assert!(editor.is_none());
    }

    #[test]
    fn a_face_is_added_to_an_open_fixture_without_losing_its_picks() {
        let doc = doc();
        let study = doc.active_study().unwrap();
        let mut fixture = FixtureEditor::new(doc.project(), study);
        fixture.faces.insert(FaceId(1));
        let mut editor = Some(Editor::Fixture(fixture));
        assert_eq!(add_here(&mut editor, FaceId(2), Here::Fixture), Ok(true));
        let Some(Editor::Fixture(f)) = &editor else {
            panic!("the fixture editor must stay open");
        };
        assert_eq!(f.faces, BTreeSet::from([FaceId(1), FaceId(2)]));
    }

    #[test]
    fn a_face_is_added_to_an_open_face_group_editor() {
        let doc = doc();
        let study = doc.active_study().unwrap();
        let mut editor = Some(Editor::FaceGroup(FaceGroupEditor::new(
            doc.project(),
            study,
        )));
        assert_eq!(add_here(&mut editor, FaceId(3), Here::FaceGroup), Ok(true));
        let Some(Editor::FaceGroup(g)) = &editor else {
            panic!("the face group editor must stay open");
        };
        assert!(g.faces.contains(&FaceId(3)));
    }

    #[test]
    fn an_entry_that_does_not_fit_the_open_editor_is_refused_and_changes_nothing() {
        let doc = doc();
        let study = doc.active_study().unwrap();
        let mut load = LoadEditor::new(doc.project(), study, LoadChoice::Force);
        load.faces.insert(FaceId(1));
        let before = load.clone();
        let mut editor = Some(Editor::Load(load));
        assert!(add_here(&mut editor, FaceId(2), Here::Fixture).is_err());
        assert!(add_here(&mut editor, FaceId(2), Here::FaceGroup).is_err());
        let Some(Editor::Load(l)) = &editor else {
            panic!("the load editor must stay open");
        };
        assert_eq!(l, &before);
    }

    #[test]
    fn a_fixture_set_to_a_face_group_does_not_take_picked_faces() {
        let doc = doc();
        let study = doc.active_study().unwrap();
        let mut fixture = FixtureEditor::new(doc.project(), study);
        fixture.group = Some(FaceGroupId(999));
        let editor = Some(Editor::Fixture(fixture));
        assert!(here_state(editor.as_ref(), Here::Fixture).is_err());
    }
}
