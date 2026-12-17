//! The Fixed support editor: pick faces, then OK adds a Fixed fixture to the study, or
//! updates the fixture being edited (`UpdateFixture`).

use std::collections::BTreeSet;

use egui::Ui;
use simplesim_core::{
    Command, FaceId, Fixture, FixtureId, FixtureKind, PartId, Project, Study, Target,
};

use super::{Click, Verdict, face_box, fixture_names, header, next_name};

/// The state of the Fixed support editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureEditor {
    /// The fixture being edited, or `None` for a new one.
    pub edit: Option<FixtureId>,
    /// The part whose faces are picked.
    pub part: Option<PartId>,
    /// The name, for example "Fixed 1".
    pub name: String,
    /// The picked faces.
    pub faces: BTreeSet<FaceId>,
}

impl FixtureEditor {
    /// A new fixture on the study's part, with the next free default name and no faces.
    pub fn new(project: &Project, study: &Study) -> Self {
        let taken = fixture_names(project);
        Self {
            edit: None,
            part: study.part,
            name: next_name("Fixed", taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
        }
    }

    /// The editor for an existing fixture. `None` if the fixture is not a Fixed support
    /// on faces (those are edited in a later version).
    pub fn edit(_project: &Project, _study: &Study, fixture: &Fixture) -> Option<Self> {
        if fixture.kind != FixtureKind::Fixed {
            return None;
        }
        let Target::Faces { part, faces } = &fixture.target else {
            return None;
        };
        Some(Self {
            edit: Some(fixture.id),
            part: Some(*part),
            name: fixture.name.clone(),
            faces: faces.iter().copied().collect(),
        })
    }

    /// The command OK applies: `AddFixture` for a new fixture, `UpdateFixture` for an
    /// existing one. Refused (with the reason) until at least one face is picked.
    pub fn command(&self, study: &Study) -> Verdict {
        let part = self.part.ok_or_else(|| "Import a part first.".to_owned())?;
        if self.faces.is_empty() {
            return Err("Pick at least one face in the 3D view.".into());
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the fixture a name.".into());
        }
        let target = Target::Faces {
            part,
            faces: self.faces.iter().copied().collect(),
        };
        let name = name.to_owned();
        Ok(Some(match self.edit {
            Some(id) => Command::UpdateFixture {
                id,
                name,
                target,
                kind: FixtureKind::Fixed,
            },
            None => Command::AddFixture {
                study: study.id,
                name,
                target,
                kind: FixtureKind::Fixed,
            },
        }))
    }
}

/// Draws the editor: the OK / Cancel row, the name, the picked faces.
pub fn draw(
    editor: &mut FixtureEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Fixed support", verdict);
    ui.add_space(4.0);
    ui.label("Type: Fixed (no movement at all)");
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    face_box(project, editor.part, &mut editor.faces, ui);
    click
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{Face, FaceKind, Vec3};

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

    /// A document with one part (faces 1 and 2) on its study.
    fn doc_with_part() -> Document {
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "bracket.step",
            b"x".to_vec(),
            vec![face(1), face(2)],
        )
        .unwrap();
        doc
    }

    #[test]
    fn ok_is_refused_until_a_face_is_picked() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = FixtureEditor::new(doc.project(), study);
        assert_eq!(editor.name, "Fixed 1");
        assert_eq!(
            editor.command(study),
            Err("Pick at least one face in the 3D view.".to_owned())
        );
        editor.faces.insert(FaceId(1));
        assert!(matches!(editor.command(study), Ok(Some(_))));
    }

    #[test]
    fn a_new_fixture_is_added_with_fixed_kind_on_the_picked_faces() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let part = study.part.unwrap();
        let mut editor = FixtureEditor::new(doc.project(), &study);
        editor.faces.insert(FaceId(2));
        editor.faces.insert(FaceId(1));
        let command = editor.command(&study).unwrap().unwrap();
        doc.apply(command).unwrap();

        let fixtures = &doc.project().fixture_cells[0].fixtures;
        assert_eq!(fixtures.len(), 1);
        assert_eq!(fixtures[0].name, "Fixed 1");
        assert_eq!(fixtures[0].kind, FixtureKind::Fixed);
        assert_eq!(
            fixtures[0].target,
            Target::Faces {
                part,
                faces: vec![FaceId(1), FaceId(2)],
            }
        );
    }

    #[test]
    fn editing_updates_the_same_fixture_and_undo_restores_it() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let mut editor = FixtureEditor::new(doc.project(), &study);
        editor.faces.insert(FaceId(1));
        doc.apply(editor.command(&study).unwrap().unwrap()).unwrap();
        let before = doc.project().clone();

        let fixture = doc.project().fixture_cells[0].fixtures[0].clone();
        let mut edit = FixtureEditor::edit(doc.project(), &study, &fixture).unwrap();
        assert_eq!(edit.edit, Some(fixture.id));
        edit.name = "Base".into();
        edit.faces.insert(FaceId(2));
        let command = edit.command(&study).unwrap().unwrap();
        assert!(matches!(command, Command::UpdateFixture { .. }));
        doc.apply(command).unwrap();
        assert_eq!(doc.project().fixture_cells[0].fixtures.len(), 1);
        assert_eq!(doc.project().fixture_cells[0].fixtures[0].name, "Base");

        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn a_blank_name_is_refused() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = FixtureEditor::new(doc.project(), study);
        editor.faces.insert(FaceId(1));
        editor.name = "   ".into();
        assert_eq!(
            editor.command(study),
            Err("Give the fixture a name.".to_owned())
        );
    }

    #[test]
    fn no_part_means_a_plain_hint() {
        let doc = Document::new();
        let study = doc.active_study().unwrap();
        let editor = FixtureEditor::new(doc.project(), study);
        assert_eq!(
            editor.command(study),
            Err("Import a part first.".to_owned())
        );
    }
}
