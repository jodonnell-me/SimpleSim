//! The support editor for Fixed and Roller supports: pick faces, then OK adds the fixture to
//! the study, or updates the fixture being edited (`UpdateFixture`). Both kinds use the same
//! editor; only the type and the default name differ.

use std::collections::BTreeSet;

use egui::Ui;
use simplesim_core::{
    Command, FaceGroupId, FaceId, Fixture, FixtureId, FixtureKind, PartEdgeId, PartId, Project,
    Study, Target,
};

use super::frame_picks::{FramePicks, NOT_WITH_FACES, OnBeams, without_part};
use super::{Click, HelpArea, Verdict, fixture_names, header, next_name};
use super::{face_group, part_edges};

/// Which support the editor makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportType {
    /// No movement at all.
    Fixed,
    /// Slides along the face, held straight into it.
    Roller,
}

impl SupportType {
    /// The support type of a fixture kind, or `None` for kinds this editor does not make.
    pub fn from_kind(kind: &FixtureKind) -> Option<Self> {
        match kind {
            FixtureKind::Fixed => Some(Self::Fixed),
            FixtureKind::Roller => Some(Self::Roller),
            _ => None,
        }
    }

    /// The fixture kind the command stores.
    pub fn kind(self) -> FixtureKind {
        match self {
            Self::Fixed => FixtureKind::Fixed,
            Self::Roller => FixtureKind::Roller,
        }
    }

    /// The heading of the editor, for example "Roller support".
    pub fn title(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed support",
            Self::Roller => "Roller support",
        }
    }

    /// The word used for default names, for example "Roller" for "Roller 1".
    pub fn base_name(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::Roller => "Roller",
        }
    }

    /// The type line shown in the editor.
    fn type_line(self) -> &'static str {
        match self {
            Self::Fixed => "Type: Fixed (no movement at all)",
            Self::Roller => "Type: Roller (slides along the face, held straight into it)",
        }
    }
}

/// The state of the support editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureEditor {
    /// The fixture being edited, or `None` for a new one.
    pub edit: Option<FixtureId>,
    /// The part whose faces are picked.
    pub part: Option<PartId>,
    /// Fixed or roller.
    pub support: SupportType,
    /// The name, for example "Fixed 1".
    pub name: String,
    /// The picked faces.
    pub faces: BTreeSet<FaceId>,
    /// A face group of the part to use instead of the picked faces, if chosen.
    pub group: Option<FaceGroupId>,
    /// The picked CAD edges of the part (a Fixed support along a line; not for a roller).
    pub edges: BTreeSet<PartEdgeId>,
    /// "Reading the part's edges…" or why they cannot be picked, set each frame.
    pub edges_note: Option<String>,
    /// The picked beams or points (a Fixed support).
    pub frame: FramePicks,
}

impl FixtureEditor {
    /// A new Fixed support on the study's part, with the next free default name and no
    /// faces.
    pub fn new(project: &Project, study: &Study) -> Self {
        Self::new_of(project, study, SupportType::Fixed)
    }

    /// A new support of the given type on the study's part, with the next free default
    /// name for that type and no faces.
    pub fn new_of(project: &Project, study: &Study, support: SupportType) -> Self {
        let taken = fixture_names(project);
        Self {
            edit: None,
            part: study.part,
            support,
            name: next_name(support.base_name(), taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
            group: None,
            edges: BTreeSet::new(),
            edges_note: None,
            frame: FramePicks::default(),
        }
    }

    /// The editor for an existing fixture. `None` if the fixture is not a Fixed or Roller
    /// support on faces or a face group, or a Fixed support on edges of the part.
    pub fn edit(project: &Project, _study: &Study, fixture: &Fixture) -> Option<Self> {
        let support = SupportType::from_kind(&fixture.kind)?;
        let (part, faces, group) = match &fixture.target {
            Target::Faces { part, faces } => (*part, faces.iter().copied().collect(), None),
            Target::FaceGroup { group } => {
                let g = project.face_group(*group)?;
                (g.part, BTreeSet::new(), Some(*group))
            }
            Target::PartEdges { part, .. } if support == SupportType::Fixed => {
                (*part, BTreeSet::new(), None)
            }
            Target::Beams { .. } | Target::BeamPoints { .. } if support == SupportType::Fixed => {
                (PartId(0), BTreeSet::new(), None)
            }
            _ => return None,
        };
        Some(Self {
            edit: Some(fixture.id),
            part: project.part(part).map(|_| part),
            support,
            name: fixture.name.clone(),
            faces,
            group,
            edges: part_edges::edges_of(&fixture.target),
            edges_note: None,
            frame: FramePicks::of(&fixture.target),
        })
    }

    /// True when this editor may pick CAD edges (a Fixed support; a roller needs faces).
    pub fn picks_edges(&self) -> bool {
        self.support == SupportType::Fixed
    }

    /// The command OK applies: `AddFixture` for a new fixture, `UpdateFixture` for an
    /// existing one. Refused (with the reason) until at least one face or edge is picked
    /// or a face group is chosen, and when faces and edges are both picked.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let on_beams = self.frame.target().filter(|_| self.picks_edges());
        let target = if let Some(target) = on_beams {
            if !self.faces.is_empty() || self.group.is_some() || !self.edges.is_empty() {
                return Err(NOT_WITH_FACES.into());
            }
            target
        } else {
            let takes = if self.picks_edges() {
                OnBeams::BeamsOrPoints
            } else {
                OnBeams::Nothing
            };
            let part = self
                .part
                .ok_or_else(|| without_part(project, study, takes))?;
            if self.picks_edges() {
                part_edges::target_of(project, part, &self.faces, self.group, &self.edges)?
            } else {
                face_group::target_of(project, part, &self.faces, self.group)?
            }
        };
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the fixture a name.".into());
        }
        let name = name.to_owned();
        let kind = self.support.kind();
        Ok(Some(match self.edit {
            Some(id) => Command::UpdateFixture {
                id,
                name,
                target,
                kind,
            },
            None => Command::AddFixture {
                study: study.id,
                name,
                target,
                kind,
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
    let click = header(ui, editor.support.title(), verdict, HelpArea::Supports);
    ui.add_space(4.0);
    ui.label(editor.support.type_line());
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    if editor.part.is_some() || project.frames.is_empty() {
        face_group::target_choice(
            project,
            editor.part,
            &mut editor.faces,
            &mut editor.group,
            ui,
        );
    }
    if editor.picks_edges() {
        part_edges::draw_picked(ui, &mut editor.edges, editor.edges_note.as_deref());
        super::frame_picks::hint(project, ui);
        editor.frame.draw(project, ui);
    }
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
            editor.command(doc.project(), study),
            Err(part_edges::PICK_SOMETHING.to_owned())
        );
        editor.faces.insert(FaceId(1));
        assert!(matches!(editor.command(doc.project(), study), Ok(Some(_))));
    }

    #[test]
    fn a_new_fixture_is_added_with_fixed_kind_on_the_picked_faces() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let part = study.part.unwrap();
        let mut editor = FixtureEditor::new(doc.project(), &study);
        editor.faces.insert(FaceId(2));
        editor.faces.insert(FaceId(1));
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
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
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let before = doc.project().clone();

        let fixture = doc.project().fixture_cells[0].fixtures[0].clone();
        let mut edit = FixtureEditor::edit(doc.project(), &study, &fixture).unwrap();
        assert_eq!(edit.edit, Some(fixture.id));
        edit.name = "Base".into();
        edit.faces.insert(FaceId(2));
        let command = edit.command(doc.project(), &study).unwrap().unwrap();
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
            editor.command(doc.project(), study),
            Err("Give the fixture a name.".to_owned())
        );
    }

    #[test]
    fn a_new_roller_is_added_as_one_undoable_command() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let part = study.part.unwrap();
        let before = doc.project().clone();
        let mut editor = FixtureEditor::new_of(doc.project(), &study, SupportType::Roller);
        assert_eq!(editor.name, "Roller 1");
        assert_eq!(editor.support.title(), "Roller support");
        editor.faces.insert(FaceId(2));
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        assert!(matches!(
            command,
            Command::AddFixture {
                kind: FixtureKind::Roller,
                ..
            }
        ));
        doc.apply(command).unwrap();

        let fixtures = &doc.project().fixture_cells[0].fixtures;
        assert_eq!(fixtures.len(), 1);
        assert_eq!(fixtures[0].name, "Roller 1");
        assert_eq!(fixtures[0].kind, FixtureKind::Roller);
        assert_eq!(
            fixtures[0].target,
            Target::Faces {
                part,
                faces: vec![FaceId(2)],
            }
        );

        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn editing_a_roller_keeps_it_a_roller() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let mut editor = FixtureEditor::new_of(doc.project(), &study, SupportType::Roller);
        editor.faces.insert(FaceId(1));
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();

        let fixture = doc.project().fixture_cells[0].fixtures[0].clone();
        let mut edit = FixtureEditor::edit(doc.project(), &study, &fixture).unwrap();
        assert_eq!(edit.support, SupportType::Roller);
        edit.faces.insert(FaceId(2));
        doc.apply(edit.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let fixtures = &doc.project().fixture_cells[0].fixtures;
        assert_eq!(fixtures.len(), 1);
        assert_eq!(fixtures[0].kind, FixtureKind::Roller);
    }

    #[test]
    fn a_roller_and_a_fixed_support_get_their_own_default_names() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let mut fixed = FixtureEditor::new(doc.project(), &study);
        fixed.faces.insert(FaceId(1));
        doc.apply(fixed.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let roller = FixtureEditor::new_of(doc.project(), &study, SupportType::Roller);
        assert_eq!(roller.name, "Roller 1");
        let fixed_again = FixtureEditor::new(doc.project(), &study);
        assert_eq!(fixed_again.name, "Fixed 2");
    }

    #[test]
    fn no_part_means_a_plain_hint() {
        let doc = Document::new();
        let study = doc.active_study().unwrap();
        let editor = FixtureEditor::new(doc.project(), study);
        assert_eq!(
            editor.command(doc.project(), study),
            Err("Import a part first.".to_owned())
        );
    }
}
