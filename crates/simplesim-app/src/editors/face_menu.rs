//! The right-click menu on a face in the 3D view (`docs/UI.md`, "Right-click menus"). The
//! viewport opens it as an egui context menu when `ViewState::menu_face` is set (see
//! `layout/viewport.rs`). Its entries start an editor with the face picked, add the face to
//! a face group, or hide it while an editor is open.

use egui::{Button, RichText, Ui};
use simplesim_core::{Command, FaceGroupId, FaceId, FaceKind};

use super::{
    Editor, FaceGroupEditor, FixtureEditor, LoadChoice, LoadEditor, apply_and_report, face_label,
    open_with_face,
};
use crate::app::SimpleSimApp;

/// The menu's entries for the face in `ViewState::menu_face`. Called from the viewport's
/// context menu; does nothing when no face is set.
pub fn contents(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(face) = app.view.menu_face else {
        ui.close();
        return;
    };
    let (kind, groups) = face_info(app, face);
    ui.label(RichText::new(face_label(face, kind)).weak());
    ui.separator();
    if ui
        .button("Add fixture here")
        .on_hover_text("Open the fixed support with this face picked")
        .clicked()
    {
        ui.close();
        open_with_face(app, face, |p, s| Editor::Fixture(FixtureEditor::new(p, s)));
    }
    if ui
        .button("Add load here")
        .on_hover_text("Open the force editor with this face picked")
        .clicked()
    {
        ui.close();
        open_with_face(app, face, |p, s| {
            Editor::Load(LoadEditor::new(p, s, LoadChoice::Force))
        });
    }
    ui.add_enabled(false, Button::new("Measure"))
        .on_disabled_hover_text("Coming in this version");

    let mut chosen: Option<FaceGroupId> = None;
    if groups.is_empty() {
        ui.add_enabled(false, Button::new("Add to face group"))
            .on_disabled_hover_text("No face groups on this part yet. Make one with Face group.");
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
    if ui
        .button("New face group with this face")
        .on_hover_text("Open the face group editor with this face picked")
        .clicked()
    {
        ui.close();
        open_with_face(app, face, |p, s| {
            Editor::FaceGroup(FaceGroupEditor::new(p, s))
        });
    }
    if let Some(group) = chosen {
        ui.close();
        add_to_group(app, group, face);
    }

    ui.separator();
    let editing = app.setup.editor.is_some();
    if ui
        .add_enabled(editing, Button::new("Hide"))
        .on_hover_text(
            "Hide this face while you pick. Hidden faces come back when the editor closes.",
        )
        .on_disabled_hover_text("Hiding works while a fixture, load or face group is being set up")
        .clicked()
    {
        app.view.hidden_faces.insert(face);
        ui.close();
    }
}

/// The face's kind, and the face groups of the study's part (id and name).
fn face_info(app: &SimpleSimApp, face: FaceId) -> (Option<FaceKind>, Vec<(FaceGroupId, String)>) {
    let project = app.doc.project();
    let part = app.doc.active_study().and_then(|s| s.part);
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
