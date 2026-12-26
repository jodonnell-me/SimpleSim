//! Face groups (`docs/UI.md`, "Face groups"): a named set of faces on the part. The editor
//! picks the faces and makes the group (`AddFaceGroup`) or changes it (`Rename` and
//! `SetFaceGroupFaces`, one undo step). The fixture and load editors can also use a group
//! instead of picked faces; [`target_of`] and [`target_choice`] are shared by them.
//! The rename dialog from the work tree lives here too.

use std::collections::BTreeSet;

use egui::{Align2, Ui, vec2};
use simplesim_core::{Command, FaceGroup, FaceGroupId, FaceId, PartId, Project, Study, Target};

use super::{Click, HelpArea, Verdict, face_box, header, next_name};
use crate::app::SimpleSimApp;

/// The state of the face group editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceGroupEditor {
    /// The group being changed, or `None` for a new one.
    pub edit: Option<FaceGroupId>,
    /// The part the faces are on.
    pub part: Option<PartId>,
    /// The group's name, for example "Face group 1".
    pub name: String,
    /// The picked faces.
    pub faces: BTreeSet<FaceId>,
}

impl FaceGroupEditor {
    /// A new group on the study's part, with the next free default name and no faces.
    pub fn new(project: &Project, study: &Study) -> Self {
        let taken: Vec<String> = project.face_groups.iter().map(|g| g.name.clone()).collect();
        Self {
            edit: None,
            part: study.part,
            name: next_name("Face group", taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
        }
    }

    /// The editor for an existing group, with its current name and faces.
    pub fn edit(group: &FaceGroup) -> Self {
        Self {
            edit: Some(group.id),
            part: Some(group.part),
            name: group.name.clone(),
            faces: group.faces.iter().copied().collect(),
        }
    }

    /// The commands OK applies, in order: nothing when nothing changed, otherwise the
    /// rename and/or the new faces (or the new group). Refused with a plain reason when
    /// the name is blank or no face is picked.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let part = self.part.ok_or_else(|| "Import a part first.".to_owned())?;
        if self.faces.is_empty() {
            return Err("Pick at least one face in the 3D view.".into());
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the face group a name.".into());
        }
        let faces: Vec<FaceId> = self.faces.iter().copied().collect();
        let Some(id) = self.edit else {
            return Ok(vec![Command::AddFaceGroup {
                name: name.to_owned(),
                part,
                faces,
            }]);
        };
        let group = project
            .face_group(id)
            .ok_or_else(|| "That face group no longer exists.".to_owned())?;
        let mut commands = Vec::new();
        if group.name != name {
            commands.push(Command::Rename {
                id: id.0,
                name: name.to_owned(),
            });
        }
        let before: BTreeSet<FaceId> = group.faces.iter().copied().collect();
        if before != self.faces {
            commands.push(Command::SetFaceGroupFaces { id, faces });
        }
        Ok(commands)
    }

    /// The step name shown in Undo when the change is more than one command.
    pub fn description(&self) -> String {
        let name = self.name.trim();
        match self.edit {
            Some(_) => format!("Change face group '{name}'"),
            None => format!("Add face group '{name}'"),
        }
    }
}

/// The face or face group a fixture or load acts on. Picked faces must not be empty; a
/// group must exist on `part`.
pub fn target_of(
    project: &Project,
    part: PartId,
    faces: &BTreeSet<FaceId>,
    group: Option<FaceGroupId>,
) -> Result<Target, String> {
    match group {
        Some(group) => {
            project
                .face_group(group)
                .filter(|g| g.part == part)
                .ok_or_else(|| "Pick a face group on this part.".to_owned())?;
            Ok(Target::FaceGroup { group })
        }
        None => {
            if faces.is_empty() {
                return Err("Pick at least one face in the 3D view.".into());
            }
            Ok(Target::Faces {
                part,
                faces: faces.iter().copied().collect(),
            })
        }
    }
}

/// Draws the "Apply to" choice of a fixture or load: the picked faces, or a face group of
/// the part. With the picked faces, the picked list is shown as well.
pub fn target_choice(
    project: &Project,
    part: Option<PartId>,
    faces: &mut BTreeSet<FaceId>,
    group: &mut Option<FaceGroupId>,
    ui: &mut Ui,
) {
    let groups: Vec<(FaceGroupId, String)> = part
        .map(|p| {
            project
                .face_groups
                .iter()
                .filter(|g| g.part == p)
                .map(|g| (g.id, g.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Apply to").strong());
    if ui
        .radio(group.is_none(), "Faces picked in the 3D view")
        .clicked()
    {
        *group = None;
    }
    ui.horizontal(|ui| {
        let chosen = group.is_some();
        let other = ui.add_enabled(
            !groups.is_empty(),
            egui::RadioButton::new(chosen, "A face group"),
        );
        if other.clicked() && !chosen {
            *group = groups.first().map(|(id, _)| *id);
        }
        if let Some(current) = *group {
            let text = groups
                .iter()
                .find(|(id, _)| *id == current)
                .map_or_else(|| "Choose a group".to_owned(), |(_, n)| n.clone());
            egui::ComboBox::from_id_salt("face_group_choice")
                .selected_text(text)
                .show_ui(ui, |ui| {
                    for (id, name) in &groups {
                        ui.selectable_value(group, Some(*id), name);
                    }
                });
        }
    });
    if groups.is_empty() {
        ui.label(
            egui::RichText::new("No face groups on this part yet. Make one with Face group.")
                .weak(),
        );
    }
    if group.is_none() {
        face_box(project, part, faces, ui);
        let request = (!faces.is_empty()).then(|| super::splits::Request::Faces(faces.clone()));
        super::splits::button(ui, request);
    }
}

/// Draws the face group editor: the OK / Cancel row, the name and the picked faces.
pub fn draw(
    editor: &mut FaceGroupEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Face group", verdict, HelpArea::FaceGroup);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    face_box(project, editor.part, &mut editor.faces, ui);
    click
}

/// A face group being renamed from the work tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameDialog {
    /// The group's global id.
    pub id: u64,
    /// The name as typed so far.
    pub name: String,
}

/// Shows the rename dialog while one is open. OK applies `Rename` (one undo step); Cancel
/// closes it without changes.
pub fn rename_window(app: &mut SimpleSimApp, ctx: &egui::Context) {
    let Some(mut dialog) = app.setup.rename.take() else {
        return;
    };
    let mut ok = false;
    let mut cancel = false;
    let title = if app
        .doc
        .project()
        .coordinate_system(simplesim_core::CsId(dialog.id))
        .is_some()
    {
        "Rename coordinate system"
    } else if app
        .doc
        .project()
        .edge_group(simplesim_core::EdgeGroupId(dialog.id))
        .is_some()
    {
        "Rename edge group"
    } else if app
        .doc
        .project()
        .fine_model(simplesim_core::FineModelId(dialog.id))
        .is_some()
    {
        "Rename fine model"
    } else if app
        .doc
        .project()
        .frame(simplesim_core::FrameId(dialog.id))
        .is_some()
    {
        "Rename beams"
    } else if app
        .doc
        .project()
        .cross_section(simplesim_core::CrossSectionId(dialog.id))
        .is_some()
    {
        "Rename cross-section"
    } else {
        "Rename face group"
    };
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(220.0));
            if dialog.name.trim().is_empty() {
                ui.label(egui::RichText::new("Give it a name.").weak());
            }
            ui.horizontal(|ui| {
                let blank = dialog.name.trim().is_empty();
                if ui
                    .add_enabled(
                        !blank,
                        egui::Button::new(format!("{} OK", egui_phosphor::regular::CHECK)),
                    )
                    .clicked()
                {
                    ok = true;
                }
                if ui
                    .button(format!("{} Cancel", egui_phosphor::regular::X))
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
    if ok {
        let name = dialog.name.trim().to_owned();
        crate::editors::apply_and_report(
            app,
            Command::Rename {
                id: dialog.id,
                name,
            },
        );
    } else if !cancel {
        app.setup.rename = Some(dialog);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use crate::settings::UiSettings;
    use simplesim_core::{Face, FaceKind, FixtureKind, Vec3};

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

    /// A document with one part (faces 1 to 4) on its study.
    fn doc_with_part() -> Document {
        let mut doc = Document::new();
        let faces = (1..=4).map(face).collect();
        crate::import::add_part(&mut doc, "bracket.step", b"x".to_vec(), faces).unwrap();
        doc
    }

    #[test]
    fn a_new_group_is_one_add_command_with_the_picked_faces() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = FaceGroupEditor::new(doc.project(), study);
        assert_eq!(editor.name, "Face group 1");
        assert!(editor.commands(doc.project()).is_err());
        editor.faces.insert(FaceId(2));
        editor.faces.insert(FaceId(1));
        let commands = editor.commands(doc.project()).unwrap();
        assert!(matches!(
            commands.as_slice(),
            [Command::AddFaceGroup { faces, .. }] if *faces == vec![FaceId(1), FaceId(2)]
        ));
    }

    #[test]
    fn a_blank_name_is_refused_with_a_plain_reason() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = FaceGroupEditor::new(doc.project(), study);
        editor.faces.insert(FaceId(1));
        editor.name = "  ".into();
        assert_eq!(
            editor.commands(doc.project()),
            Err("Give the face group a name.".to_owned())
        );
    }

    #[test]
    fn editing_renames_and_changes_faces_as_one_undo_step() {
        // Goes through the same code path as the OK button: `apply_commands`.
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let faces = (1..=4).map(face).collect();
        crate::import::add_part(&mut app.doc, "bracket.step", b"x".to_vec(), faces).unwrap();
        let study = app.doc.active_study().unwrap().clone();

        let mut editor = FaceGroupEditor::new(app.doc.project(), &study);
        editor.faces.insert(FaceId(1));
        let commands = editor.commands(app.doc.project()).unwrap();
        crate::editors::apply_commands(&mut app, commands, &editor.description()).unwrap();
        let before = app.doc.project().clone();

        let group = app.doc.project().face_groups[0].clone();
        let mut edit = FaceGroupEditor::edit(&group);
        edit.name = "Base".into();
        edit.faces.insert(FaceId(3));
        let commands = edit.commands(app.doc.project()).unwrap();
        assert_eq!(commands.len(), 2, "a rename and a face change");
        let description = edit.description();
        crate::editors::apply_commands(&mut app, commands, &description).unwrap();

        let after = &app.doc.project().face_groups[0];
        assert_eq!(after.name, "Base");
        assert_eq!(after.faces, vec![FaceId(1), FaceId(3)]);
        assert_eq!(app.doc.undo_description(), Some(description.as_str()));

        // One undo takes back both the rename and the faces.
        app.doc.undo().unwrap();
        assert_eq!(app.doc.project(), &before);
    }

    #[test]
    fn an_unchanged_group_has_nothing_to_apply() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let mut editor = FaceGroupEditor::new(doc.project(), &study);
        editor.faces.insert(FaceId(4));
        doc.apply(editor.commands(doc.project()).unwrap().remove(0))
            .unwrap();
        let group = doc.project().face_groups[0].clone();
        let edit = FaceGroupEditor::edit(&group);
        assert_eq!(edit.commands(doc.project()), Ok(vec![]));
    }

    #[test]
    fn a_group_used_by_a_fixture_cannot_be_deleted() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let part = study.part.unwrap();
        let mut editor = FaceGroupEditor::new(doc.project(), &study);
        editor.faces.insert(FaceId(1));
        doc.apply(editor.commands(doc.project()).unwrap().remove(0))
            .unwrap();
        let group = doc.project().face_groups[0].id;
        doc.apply(Command::AddFixture {
            study: study.id,
            name: "Base".into(),
            target: Target::FaceGroup { group },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
        let message = doc
            .apply(Command::Delete { id: group.0 })
            .unwrap_err()
            .to_string();
        assert!(message.contains("is used by"), "{message}");
        assert!(message.contains("Base"), "{message}");
        assert_eq!(doc.project().face_groups.len(), 1);
        assert_eq!(part, doc.project().face_groups[0].part);
    }

    #[test]
    fn a_fixture_target_needs_a_group_on_its_own_part() {
        let doc = doc_with_part();
        let picked = BTreeSet::new();
        let part = doc.active_study().unwrap().part.unwrap();
        assert_eq!(
            target_of(doc.project(), part, &picked, None),
            Err("Pick at least one face in the 3D view.".to_owned())
        );
        assert_eq!(
            target_of(doc.project(), part, &picked, Some(FaceGroupId(999))),
            Err("Pick a face group on this part.".to_owned())
        );
    }
}
