//! The Cylindrical fixture editor (`docs/UI.md`, "0.9.2 — owner decisions 2026-12-20",
//! part 4). Pick round faces (a hole or a pin; they must share one axis, as for the hinge),
//! then say for each of three directions whether the face is **Free**, **Fixed**, or moves
//! by a **given** amount: radial (away from the axis), round the axis (degrees) and along
//! the axis. OK adds the fixture (`AddFixture`) or updates the one being edited
//! (`UpdateFixture`), one undo step. 3D only, Advanced mode only; the axis always comes
//! from the picked round face.
//!
//! Movements are typed in the project's display length units (radial and axial) and in
//! degrees (round the axis) and stored in mm and degrees.

use std::collections::BTreeSet;

use egui::{RichText, TextEdit, Ui};
use simplesim_core::{
    Face, FaceGroupId, FaceId, Fixture, FixtureId, FixtureKind, Movement, PartId, Project,
    Quantity, Study, Target,
};

use super::fixture_kinds::{fixture_command, is_round, target_faces, tidy};
use super::frame_picks::{OnBeams, without_part};
use super::{Click, HelpArea, Verdict, face_group, fixture_names, header, next_name, value_of};

/// What a direction does, as chosen in the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveChoice {
    /// The faces may move freely this way.
    Free,
    /// The faces cannot move this way.
    Fixed,
    /// The faces move by the typed amount.
    Given,
}

impl MoveChoice {
    /// The three choices, in the order they are listed.
    pub const ALL: [MoveChoice; 3] = [Self::Free, Self::Fixed, Self::Given];

    /// The label of the choice.
    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Fixed => "Fixed",
            Self::Given => "Move by",
        }
    }
}

/// One of the three rows: the choice and, for a given movement, the typed value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRow {
    /// Free, fixed or a given movement.
    pub choice: MoveChoice,
    /// The typed movement (display length units, or degrees round the axis).
    pub text: String,
}

impl MoveRow {
    fn new(choice: MoveChoice) -> Self {
        Self {
            choice,
            text: String::new(),
        }
    }

    /// The stored movement. `factor` turns the typed number into mm (or degrees).
    fn movement(&self, name: &str, unit: &str, factor: f64) -> Result<Movement, String> {
        Ok(match self.choice {
            MoveChoice::Free => Movement::Free,
            MoveChoice::Fixed => Movement::Fixed,
            MoveChoice::Given => {
                let shown = value_of(&self.text)
                    .ok_or_else(|| format!("Type how far it moves {name} (a number in {unit})."))?;
                Movement::Given {
                    value: shown * factor,
                }
            }
        })
    }

    fn from_movement(movement: Movement, to_shown: f64) -> Self {
        match movement {
            Movement::Free => Self::new(MoveChoice::Free),
            Movement::Fixed => Self::new(MoveChoice::Fixed),
            Movement::Given { value } => Self {
                choice: MoveChoice::Given,
                text: tidy(value * to_shown),
            },
        }
    }
}

/// The names of the three directions, in the order of the rows.
pub const DIRECTIONS: [&str; 3] = ["Radial", "Round the axis", "Along the axis"];

/// What each direction means, for the tooltips and the words in messages.
pub const DIRECTION_HINTS: [&str; 3] = [
    "away from the axis (into or out of the hole)",
    "turning about the axis (the movement is an angle in degrees)",
    "along the axis (sliding in or out of the hole)",
];

/// The note under the faces when one of them is not round.
pub const NEEDS_ROUND: &str =
    "A cylindrical fixture needs round faces (a hole or a pin). Pick the round face instead.";

/// The state of the Cylindrical fixture editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CylindricalEditor {
    /// The fixture being edited, or `None` for a new one.
    pub edit: Option<FixtureId>,
    /// The part whose faces are picked.
    pub part: Option<PartId>,
    /// The name, for example "Cylindrical 1".
    pub name: String,
    /// The picked round faces.
    pub faces: BTreeSet<FaceId>,
    /// A face group to use instead of the picked faces, if chosen.
    pub group: Option<FaceGroupId>,
    /// Radial, round the axis and along the axis.
    pub rows: [MoveRow; 3],
}

impl CylindricalEditor {
    /// A new editor on the study's part: radial fixed, the other two free (a pin in a hole
    /// that may turn and slide).
    pub fn new(project: &Project, study: &Study) -> Self {
        let taken = fixture_names(project);
        Self {
            edit: None,
            part: study.part,
            name: next_name("Cylindrical", taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
            group: None,
            rows: [
                MoveRow::new(MoveChoice::Fixed),
                MoveRow::new(MoveChoice::Free),
                MoveRow::new(MoveChoice::Free),
            ],
        }
    }

    /// The editor for an existing cylindrical fixture on faces or a face group; `None`
    /// for other fixtures.
    pub fn edit(project: &Project, fixture: &Fixture) -> Option<Self> {
        let FixtureKind::Cylindrical {
            radial,
            tangential,
            axial,
        } = fixture.kind
        else {
            return None;
        };
        let (part, faces, group) = match &fixture.target {
            Target::Faces { part, faces } => (*part, faces.iter().copied().collect(), None),
            Target::FaceGroup { group } => {
                let g = project.face_group(*group)?;
                (g.part, BTreeSet::new(), Some(*group))
            }
            _ => return None,
        };
        let units = project.display_units;
        let per_length = units.to_display(Quantity::Length, 1.0);
        Some(Self {
            edit: Some(fixture.id),
            part: Some(part),
            name: fixture.name.clone(),
            faces,
            group,
            rows: [
                MoveRow::from_movement(radial, per_length),
                MoveRow::from_movement(tangential, 1.0),
                MoveRow::from_movement(axial, per_length),
            ],
        })
    }

    /// The fixture kind the rows make, or the plain reason they cannot yet.
    pub fn kind(&self, project: &Project) -> Result<FixtureKind, String> {
        let units = project.display_units;
        let to_mm = units.from_display(Quantity::Length, 1.0);
        let length = units.unit_label(Quantity::Length);
        let radial = self.rows[0].movement("away from or towards the axis", length, to_mm)?;
        let tangential = self.rows[1].movement("round the axis", "degrees", 1.0)?;
        let axial = self.rows[2].movement("along the axis", length, to_mm)?;
        if [radial, tangential, axial]
            .iter()
            .all(|m| matches!(m, Movement::Free))
        {
            return Err(
                "Every direction is free, so nothing is held. Set at least one \
                        to Fixed or to a movement."
                    .into(),
            );
        }
        Ok(FixtureKind::Cylindrical {
            radial,
            tangential,
            axial,
        })
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let part = self
            .part
            .ok_or_else(|| without_part(project, study, OnBeams::Nothing))?;
        let target = face_group::target_of(project, part, &self.faces, self.group)?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the fixture a name.".into());
        }
        let faces = target_faces(project, part, &self.faces, self.group);
        if let Some(problem) = round_problem(project, part, &faces) {
            return Err(problem);
        }
        let kind = self.kind(project)?;
        Ok(Some(fixture_command(
            self.edit,
            study,
            name.to_owned(),
            target,
            kind,
        )))
    }
}

/// Why `faces` cannot take a cylindrical fixture: one is not round, or they do not share
/// one axis. `None` when they can (or when nothing is picked yet).
pub fn round_problem(project: &Project, part: PartId, faces: &[&Face]) -> Option<String> {
    let bad: Vec<String> = faces
        .iter()
        .filter(|f| !is_round(f))
        .map(|f| format!("Face {}", f.id.0))
        .collect();
    if !bad.is_empty() {
        return Some(format!("{NEEDS_ROUND} ({} is not round.)", bad.join(", ")));
    }
    if faces.is_empty() {
        return None;
    }
    let all = project
        .part(part)
        .map(|p| p.faces.as_slice())
        .unwrap_or(&[]);
    simplesim_core::coords::round_faces_axis(faces, part_size(all))
        .err()
        .map(|why| format!("A cylindrical fixture is on faces of one hole or pin. {why}"))
}

/// The size of a part (mm) from its faces' centres: the largest side of the box round
/// them, at least 1 (the same rule as core's check).
fn part_size(faces: &[Face]) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for f in faces {
        for (k, c) in f.centroid.to_array().into_iter().enumerate() {
            lo[k] = lo[k].min(c);
            hi[k] = hi[k].max(c);
        }
    }
    (0..3).map(|k| hi[k] - lo[k]).fold(1.0_f64, f64::max)
}

/// Draws the editor: the OK / Cancel row, the name, the three rows and the faces.
pub fn draw(
    editor: &mut CylindricalEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Cylindrical fixture", verdict, HelpArea::Supports);
    let units = project.display_units;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    ui.label(
        RichText::new("The axis is the axis of the picked round face. For each direction choose:")
            .weak(),
    );
    let ids = [
        crate::ui_help::more::ids::EDITOR_CYL_RADIAL,
        crate::ui_help::more::ids::EDITOR_CYL_ROUND,
        crate::ui_help::more::ids::EDITOR_CYL_AXIAL,
    ];
    for (i, row) in editor.rows.iter_mut().enumerate() {
        ui.add_space(2.0);
        let label = ui.label(RichText::new(DIRECTIONS[i]).strong());
        crate::ui_help::meta(ui, label, ids[i]);
        ui.horizontal(|ui| {
            for choice in MoveChoice::ALL {
                ui.radio_value(&mut row.choice, choice, choice.label());
            }
        });
        if row.choice == MoveChoice::Given {
            let unit = if i == 1 {
                "degrees".to_owned()
            } else {
                units.unit_label(Quantity::Length).to_owned()
            };
            ui.horizontal(|ui| {
                ui.label(format!("Movement ({unit})"));
                ui.add(TextEdit::singleline(&mut row.text).desired_width(90.0));
            });
        }
    }
    if let Some(part) = editor.part {
        let faces = target_faces(project, part, &editor.faces, editor.group);
        if let Some(problem) = round_problem(project, part, &faces) {
            ui.add_space(4.0);
            ui.label(RichText::new(problem).color(ui.visuals().warn_fg_color));
        }
    }
    face_group::target_choice(
        project,
        editor.part,
        &mut editor.faces,
        &mut editor.group,
        ui,
    );
    click
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{Axis, DisplayUnits, FaceKind, Vec3};

    fn face(id: u32, round: bool, y: f64) -> Face {
        Face {
            id: FaceId(id),
            kind: if round {
                FaceKind::Cylinder
            } else {
                FaceKind::Plane
            },
            area: 100.0,
            centroid: Vec3::new(0.0, y, 0.0),
            normal: (!round).then(|| Vec3::new(0.0, 0.0, 1.0)),
            axis: round.then(|| Axis {
                origin: Vec3::new(10.0, 20.0, 0.0),
                direction: Vec3::new(0.0, 1.0, 0.0),
            }),
            radius: round.then_some(5.0),
            fingerprint: format!("face {id}"),
        }
    }

    fn doc() -> Document {
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "p.step",
            b"x".to_vec(),
            vec![face(1, true, 0.0), face(2, false, 0.0), face(3, true, 5.0)],
        )
        .unwrap();
        doc
    }

    fn editor(doc: &Document) -> CylindricalEditor {
        CylindricalEditor::new(doc.project(), doc.active_study().unwrap())
    }

    #[test]
    fn a_new_editor_holds_the_radial_direction_only() {
        let doc = doc();
        let e = editor(&doc);
        assert_eq!(e.name, "Cylindrical 1");
        assert_eq!(
            e.kind(doc.project()).unwrap(),
            FixtureKind::Cylindrical {
                radial: Movement::Fixed,
                tangential: Movement::Free,
                axial: Movement::Free,
            }
        );
    }

    #[test]
    fn nothing_picked_and_flat_faces_are_refused_in_plain_words() {
        let doc = doc();
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .contains("Pick")
        );
        e.faces.insert(FaceId(2));
        let err = e.command(doc.project(), &study).unwrap_err();
        assert!(
            err.contains("needs round faces") && err.contains("Face 2"),
            "{err}"
        );
        e.faces.clear();
        e.faces.insert(FaceId(1));
        assert!(e.command(doc.project(), &study).unwrap().is_some());
    }

    #[test]
    fn every_direction_free_holds_nothing() {
        let doc = doc();
        let mut e = editor(&doc);
        e.rows[0].choice = MoveChoice::Free;
        let err = e.kind(doc.project()).unwrap_err();
        assert!(err.starts_with("Every direction is free"), "{err}");
    }

    #[test]
    fn a_given_movement_needs_a_number_and_is_stored_in_mm_and_degrees() {
        let doc = doc();
        let mut e = editor(&doc);
        e.rows[1].choice = MoveChoice::Given;
        let err = e.kind(doc.project()).unwrap_err();
        assert!(
            err.contains("round the axis") && err.contains("degrees"),
            "{err}"
        );
        e.rows[1].text = "15".into();
        e.rows[2].choice = MoveChoice::Given;
        e.rows[2].text = "-0.5".into();
        assert_eq!(
            e.kind(doc.project()).unwrap(),
            FixtureKind::Cylindrical {
                radial: Movement::Fixed,
                tangential: Movement::Given { value: 15.0 },
                axial: Movement::Given { value: -0.5 },
            }
        );
    }

    #[test]
    fn typed_lengths_follow_the_display_units_but_degrees_do_not() {
        let mut doc = doc();
        doc.apply(simplesim_core::Command::SetDisplayUnits {
            units: DisplayUnits::Ips,
        })
        .unwrap();
        let mut e = editor(&doc);
        e.rows[0].choice = MoveChoice::Given;
        e.rows[0].text = "1".into();
        e.rows[1].choice = MoveChoice::Given;
        e.rows[1].text = "2".into();
        let FixtureKind::Cylindrical {
            radial, tangential, ..
        } = e.kind(doc.project()).unwrap()
        else {
            panic!("not cylindrical");
        };
        assert_eq!(radial, Movement::Given { value: 25.4 });
        assert_eq!(tangential, Movement::Given { value: 2.0 });
    }

    #[test]
    fn faces_on_different_axes_are_refused() {
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "q.step",
            b"y".to_vec(),
            vec![
                face(1, true, 0.0),
                Face {
                    axis: Some(Axis {
                        origin: Vec3::new(500.0, 20.0, 0.0),
                        direction: Vec3::new(0.0, 1.0, 0.0),
                    }),
                    ..face(2, true, 0.0)
                },
            ],
        )
        .unwrap();
        let part = doc.project().parts[0].id;
        let faces: Vec<&Face> = doc.project().part(part).unwrap().faces.iter().collect();
        let why = round_problem(doc.project(), part, &faces).unwrap();
        assert!(why.contains("one hole or pin"), "{why}");
        // Two faces of the same hole are fine.
        let same: Vec<&Face> = doc
            .project()
            .part(part)
            .unwrap()
            .faces
            .iter()
            .take(1)
            .collect();
        assert_eq!(round_problem(doc.project(), part, &same), None);
    }

    #[test]
    fn ok_adds_the_fixture_and_editing_gives_it_back() {
        let mut doc = doc();
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        e.faces.insert(FaceId(1));
        e.rows[1].choice = MoveChoice::Given;
        e.rows[1].text = "10".into();
        let command = e.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
        let fixture = doc.project().fixture_cells[0].fixtures[0].clone();
        assert!(matches!(fixture.kind, FixtureKind::Cylindrical { .. }));
        let again = CylindricalEditor::edit(doc.project(), &fixture).unwrap();
        assert_eq!(again.rows, e.rows);
        assert_eq!(again.faces, e.faces);
        // The undo step is one.
        doc.undo().unwrap();
        assert!(doc.project().fixture_cells[0].fixtures.is_empty());
    }

    #[test]
    fn other_fixtures_have_no_cylindrical_editor() {
        let mut doc = doc();
        let study = doc.active_study().unwrap().clone();
        doc.apply(simplesim_core::Command::AddFixture {
            study: study.id,
            name: "F".into(),
            target: Target::Faces {
                part: study.part.unwrap(),
                faces: vec![FaceId(2)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
        let fixture = doc.project().fixture_cells[0].fixtures[0].clone();
        assert!(CylindricalEditor::edit(doc.project(), &fixture).is_none());
    }
}
