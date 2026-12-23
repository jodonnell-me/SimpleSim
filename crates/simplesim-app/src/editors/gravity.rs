//! The Gravity editor: one body load on the whole part (`LoadKind::Gravity`). Pick a
//! direction and a size in multiples of g, then OK adds the load to the study (`AddLoad`)
//! or updates the load being edited (`UpdateLoad`).
//!
//! One g is core's standard gravity, [`one_g`] = 9806.65 mm/s² (9.80665 m/s²). The
//! acceleration is stored in mm/s², the internal unit, so no conversion is needed on the
//! way into the command.

use std::collections::BTreeSet;

use egui::{RichText, TextEdit, Ui};
use simplesim_core::{
    Command, FaceId, FaceKind, Load, LoadId, LoadKind, PartId, Project, STANDARD_GRAVITY, Study,
    Target, Vec3,
};

use super::{Click, HelpArea, Verdict, face_box, header, input_text, value_of};
use crate::summary::fmt_number;

/// One g in mm/s²: the core's standard gravity (9.80665 m/s²).
pub fn one_g() -> f64 {
    STANDARD_GRAVITY.z.abs()
}

/// The direction gravity pulls in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GravityChoice {
    /// Straight down, −Z. The default.
    Down,
    /// Straight up, +Z.
    Up,
    /// Towards +X.
    PlusX,
    /// Towards −X.
    MinusX,
    /// Towards +Y.
    PlusY,
    /// Towards −Y.
    MinusY,
    /// Opposite to the normal of one picked flat face.
    OppositeFace,
}

impl GravityChoice {
    /// Every choice, in the order the editor lists them.
    pub const ALL: [GravityChoice; 7] = [
        Self::Down,
        Self::Up,
        Self::PlusX,
        Self::MinusX,
        Self::PlusY,
        Self::MinusY,
        Self::OppositeFace,
    ];

    /// The label shown in the editor.
    pub fn label(self) -> &'static str {
        match self {
            Self::Down => "Down (−Z)",
            Self::Up => "Up (+Z)",
            Self::PlusX => "+X",
            Self::MinusX => "−X",
            Self::PlusY => "+Y",
            Self::MinusY => "−Y",
            Self::OppositeFace => "Opposite to a picked face's normal",
        }
    }

    /// The unit direction of gravity for the six fixed directions; `None` for the face
    /// choice, whose direction comes from the picked face.
    pub fn unit(self) -> Option<Vec3> {
        match self {
            Self::Down => Some(Vec3::new(0.0, 0.0, -1.0)),
            Self::Up => Some(Vec3::new(0.0, 0.0, 1.0)),
            Self::PlusX => Some(Vec3::new(1.0, 0.0, 0.0)),
            Self::MinusX => Some(Vec3::new(-1.0, 0.0, 0.0)),
            Self::PlusY => Some(Vec3::new(0.0, 1.0, 0.0)),
            Self::MinusY => Some(Vec3::new(0.0, -1.0, 0.0)),
            Self::OppositeFace => None,
        }
    }

    /// Plain English used in names and summaries: "down", "toward +X".
    pub fn words(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::PlusX => "toward +X",
            Self::MinusX => "toward −X",
            Self::PlusY => "toward +Y",
            Self::MinusY => "toward −Y",
            Self::OppositeFace => "opposite a picked face",
        }
    }
}

/// The fixed choice that matches an acceleration exactly, if there is one.
fn axis_choice(acceleration: Vec3) -> Option<GravityChoice> {
    let len = length(acceleration);
    if len == 0.0 {
        return None;
    }
    GravityChoice::ALL
        .into_iter()
        .find(|choice| match choice.unit() {
            Some(u) => {
                acceleration.x == u.x * len
                    && acceleration.y == u.y * len
                    && acceleration.z == u.z * len
            }
            None => false,
        })
}

/// Length of a vector.
fn length(v: Vec3) -> f64 {
    (v.x * v.x + v.y * v.y + v.z * v.z).sqrt()
}

/// The size in multiples of g, rounded to 3 decimals for display.
fn size_in_g(acceleration: Vec3) -> f64 {
    let g = length(acceleration) / one_g();
    (g * 1000.0).round() / 1000.0
}

/// The one-line summary of a gravity load, for example "Gravity 1 g, down".
pub fn gravity_text(acceleration: Vec3) -> String {
    let words = match axis_choice(acceleration) {
        Some(choice) => choice.words(),
        None => "in a set direction",
    };
    format!("Gravity {} g, {words}", fmt_number(size_in_g(acceleration)))
}

/// The default name: "Gravity 1 g, down". Follows the choices until the user types a name.
fn auto_name(choice: GravityChoice, multiple: &str) -> String {
    let size = value_of(multiple)
        .filter(|v| *v > 0.0)
        .map_or_else(|| "–".to_owned(), fmt_number);
    format!("Gravity {size} g, {}", choice.words())
}

/// The state of the Gravity editor.
#[derive(Debug, Clone, PartialEq)]
pub struct GravityEditor {
    /// The load being edited, or `None` for a new one.
    pub edit: Option<LoadId>,
    /// The part the gravity acts on (the study's part when the editor opened).
    pub part: Option<PartId>,
    /// The name shown in the work tree.
    pub name: String,
    /// True until the user types a name: the name then follows the choices.
    pub name_is_auto: bool,
    /// The direction.
    pub choice: GravityChoice,
    /// The picked face, used only by the "opposite to a picked face" choice.
    pub faces: BTreeSet<FaceId>,
    /// The size typed by the user, in multiples of g.
    pub multiple: String,
    /// The unit direction of a saved "opposite to a face" load, kept until the user picks
    /// that option again. `None` for other loads and for a new load.
    pub kept: Option<Vec3>,
}

impl GravityEditor {
    /// A new gravity load on the study's part: down, 1 g.
    pub fn new(_project: &Project, study: &Study) -> Self {
        let choice = GravityChoice::Down;
        let multiple = "1".to_owned();
        Self {
            edit: None,
            part: study.part,
            name: auto_name(choice, &multiple),
            name_is_auto: true,
            choice,
            faces: BTreeSet::new(),
            multiple,
            kept: None,
        }
    }

    /// The editor for an existing gravity load. `None` if the load is not gravity on the
    /// whole part. A direction that came from a face is shown as "opposite to a picked
    /// face's normal" and kept unless a face is picked or another direction chosen.
    pub fn edit(_project: &Project, study: &Study, load: &Load) -> Option<Self> {
        if !matches!(load.target, Target::Body) {
            return None;
        }
        let LoadKind::Gravity { acceleration } = &load.kind else {
            return None;
        };
        let axis = axis_choice(*acceleration);
        let len = length(*acceleration);
        // A direction that is not on an axis came from a face: keep it as it is stored.
        let kept = match axis {
            None if len > 0.0 => Some(Vec3::new(
                acceleration.x / len,
                acceleration.y / len,
                acceleration.z / len,
            )),
            _ => None,
        };
        Some(Self {
            edit: Some(load.id),
            part: study.part,
            name: load.name.clone(),
            name_is_auto: false,
            choice: axis.unwrap_or(GravityChoice::OppositeFace),
            faces: BTreeSet::new(),
            multiple: input_text(len / one_g()),
            kept,
        })
    }

    /// Changes the direction. Leaving the face option drops a kept direction, so coming
    /// back to it needs a picked face.
    pub fn set_choice(&mut self, choice: GravityChoice) {
        if choice != self.choice {
            self.choice = choice;
            if choice != GravityChoice::OppositeFace {
                self.kept = None;
            }
        }
    }

    /// The face picks, for the editors that pick faces. Only the face choice picks.
    pub fn picks(&self) -> Option<&BTreeSet<FaceId>> {
        (self.choice == GravityChoice::OppositeFace).then_some(&self.faces)
    }

    /// The face picks, mutably (see [`Self::picks`]).
    pub fn picks_mut(&mut self) -> Option<&mut BTreeSet<FaceId>> {
        (self.choice == GravityChoice::OppositeFace).then_some(&mut self.faces)
    }

    /// The unit direction of gravity from the one picked flat face: into the part, so
    /// opposite to the face's outward normal.
    fn face_direction(&self, project: &Project, part: PartId) -> Result<Vec3, String> {
        if self.faces.len() > 1 {
            return Err("Pick only one face. Gravity points opposite to it.".into());
        }
        let Some(&id) = self.faces.iter().next() else {
            return Err("Pick one flat face in the 3D view.".into());
        };
        let face = project
            .part(part)
            .and_then(|p| p.faces.iter().find(|f| f.id == id))
            .ok_or_else(|| "The picked face is not on this part.".to_owned())?;
        let normal = match (face.kind, face.normal) {
            (FaceKind::Plane, Some(n)) if length(n) > 0.0 => n,
            _ => return Err("Pick a flat face. A curved face has no single direction.".into()),
        };
        let len = length(normal);
        Ok(Vec3::new(-normal.x / len, -normal.y / len, -normal.z / len))
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        // The whole model turns or falls: beams alone need no part (an id that no part
        // has then stands for "no faces").
        let beams = (!study.frames().is_empty()).then_some(PartId(0));
        let part = (self.part.or(beams)).ok_or_else(|| "Import a part first.".to_owned())?;
        let name = if self.name_is_auto {
            auto_name(self.choice, &self.multiple)
        } else {
            self.name.trim().to_owned()
        };
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        let size = value_of(&self.multiple)
            .filter(|v| *v > 0.0)
            .ok_or_else(|| "Enter a size in multiples of g that is above zero.".to_owned())?;
        let unit = match self.choice.unit() {
            Some(unit) => unit,
            None => match (self.faces.is_empty(), self.kept) {
                (true, Some(kept)) => kept,
                _ => self.face_direction(project, part)?,
            },
        };
        let acceleration = Vec3::new(
            unit.x * one_g() * size,
            unit.y * one_g() * size,
            unit.z * one_g() * size,
        );
        let kind = LoadKind::Gravity { acceleration };
        let target = Target::Body;
        Ok(Some(match self.edit {
            Some(id) => Command::UpdateLoad {
                id,
                name,
                target,
                kind,
            },
            None => Command::AddLoad {
                study: study.id,
                name,
                target,
                kind,
            },
        }))
    }
}

/// Draws the editor: the OK / Cancel row, the name, the direction, the size and, for the
/// face choice, the picked face.
pub fn draw(
    editor: &mut GravityEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Gravity", verdict, HelpArea::Loads);
    ui.add_space(4.0);
    if editor.name_is_auto {
        editor.name = auto_name(editor.choice, &editor.multiple);
    }
    ui.horizontal(|ui| {
        ui.label("Name");
        let name = ui.add(TextEdit::singleline(&mut editor.name).desired_width(200.0));
        if name.changed() {
            editor.name_is_auto = false;
        }
    });
    ui.add_space(4.0);
    ui.label("Direction");
    for choice in GravityChoice::ALL {
        if ui.radio(editor.choice == choice, choice.label()).clicked() {
            editor.set_choice(choice);
        }
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Size (multiples of g)");
        ui.add(TextEdit::singleline(&mut editor.multiple).desired_width(80.0));
    });
    ui.label(
        RichText::new("1 g = 9.80665 m/s² (core standard). Gravity acts on the whole part.").weak(),
    );
    if editor.choice == GravityChoice::OppositeFace {
        if editor.kept.is_some() && editor.faces.is_empty() {
            ui.label(
                RichText::new("The saved direction is kept. Pick a face only to change it.").weak(),
            );
        }
        face_box(project, editor.part, &mut editor.faces, ui);
    }
    click
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::Face;

    fn face(id: u32, kind: FaceKind, normal: Option<Vec3>) -> Face {
        Face {
            id: FaceId(id),
            kind,
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal,
            axis: None,
            radius: None,
            fingerprint: format!("face {id}"),
        }
    }

    fn doc_with_part() -> Document {
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "bracket.step",
            b"x".to_vec(),
            vec![
                face(1, FaceKind::Plane, Some(Vec3::new(0.0, 0.0, 1.0))),
                face(2, FaceKind::Plane, Some(Vec3::new(1.0, 0.0, 0.0))),
                face(3, FaceKind::Cylinder, None),
            ],
        )
        .unwrap();
        doc
    }

    fn gravity_kind(doc: &Document) -> (Target, LoadKind) {
        let load = &doc.project().load_cells[0].loads[0];
        (load.target.clone(), load.kind.clone())
    }

    #[test]
    fn the_default_is_down_at_one_g_on_the_whole_part() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let editor = GravityEditor::new(doc.project(), study);
        assert_eq!(editor.name, "Gravity 1 g, down");
        let Some(Command::AddLoad {
            target, kind, name, ..
        }) = editor.command(doc.project(), study).unwrap()
        else {
            panic!("expected AddLoad");
        };
        assert_eq!(name, "Gravity 1 g, down");
        assert_eq!(target, Target::Body);
        assert_eq!(
            kind,
            LoadKind::Gravity {
                acceleration: Vec3::new(0.0, 0.0, -one_g())
            }
        );
    }

    #[test]
    fn each_fixed_direction_gives_its_acceleration_vector() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = GravityEditor::new(doc.project(), study);
        let expected = [
            (GravityChoice::Down, (0.0, 0.0, -one_g())),
            (GravityChoice::Up, (0.0, 0.0, one_g())),
            (GravityChoice::PlusX, (one_g(), 0.0, 0.0)),
            (GravityChoice::MinusX, (-one_g(), 0.0, 0.0)),
            (GravityChoice::PlusY, (0.0, one_g(), 0.0)),
            (GravityChoice::MinusY, (0.0, -one_g(), 0.0)),
        ];
        for (choice, (x, y, z)) in expected {
            editor.choice = choice;
            let Some(Command::AddLoad { kind, .. }) = editor.command(doc.project(), study).unwrap()
            else {
                panic!("expected AddLoad");
            };
            assert_eq!(
                kind,
                LoadKind::Gravity {
                    acceleration: Vec3::new(x, y, z)
                },
                "{}",
                choice.label()
            );
        }
    }

    #[test]
    fn the_face_choice_points_opposite_to_the_picked_face_normal() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = GravityEditor::new(doc.project(), study);
        editor.choice = GravityChoice::OppositeFace;
        // Face 2 has outward normal +X, so gravity points −X.
        assert!(editor.command(doc.project(), study).is_err());
        editor.picks_mut().unwrap().insert(FaceId(2));
        let Some(Command::AddLoad { kind, .. }) = editor.command(doc.project(), study).unwrap()
        else {
            panic!("expected AddLoad");
        };
        assert_eq!(
            kind,
            LoadKind::Gravity {
                acceleration: Vec3::new(-one_g(), 0.0, 0.0)
            }
        );
    }

    #[test]
    fn the_face_choice_needs_exactly_one_flat_face() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = GravityEditor::new(doc.project(), study);
        editor.choice = GravityChoice::OppositeFace;
        editor.picks_mut().unwrap().insert(FaceId(1));
        editor.picks_mut().unwrap().insert(FaceId(2));
        assert_eq!(
            editor.command(doc.project(), study),
            Err("Pick only one face. Gravity points opposite to it.".to_owned())
        );
        editor.picks_mut().unwrap().clear();
        editor.picks_mut().unwrap().insert(FaceId(3));
        assert_eq!(
            editor.command(doc.project(), study),
            Err("Pick a flat face. A curved face has no single direction.".to_owned())
        );
    }

    #[test]
    fn picks_are_only_taken_by_the_face_choice() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = GravityEditor::new(doc.project(), study);
        assert!(editor.picks().is_none());
        editor.choice = GravityChoice::OppositeFace;
        assert!(editor.picks().is_some());
    }

    #[test]
    fn size_is_a_multiple_of_g_and_must_be_above_zero() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = GravityEditor::new(doc.project(), study);
        editor.multiple = "2.5".into();
        let Some(Command::AddLoad { kind, .. }) = editor.command(doc.project(), study).unwrap()
        else {
            panic!("expected AddLoad");
        };
        assert_eq!(
            kind,
            LoadKind::Gravity {
                acceleration: Vec3::new(0.0, 0.0, -2.5 * one_g())
            }
        );
        editor.multiple = "0".into();
        assert!(editor.command(doc.project(), study).is_err());
        editor.multiple = "lots".into();
        assert!(editor.command(doc.project(), study).is_err());
    }

    #[test]
    fn adding_gravity_then_undo_removes_it() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let before = doc.project().clone();
        let editor = GravityEditor::new(doc.project(), &study);
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        assert_eq!(gravity_kind(&doc).0, Target::Body);
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn editing_gravity_changes_it_in_one_step_and_undo_restores_it() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let editor = GravityEditor::new(doc.project(), &study);
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let before = doc.project().clone();

        let load = doc.project().load_cells[0].loads[0].clone();
        let mut edit = GravityEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(edit.choice, GravityChoice::Down);
        assert_eq!(edit.multiple, "1");
        edit.choice = GravityChoice::Up;
        let command = edit.command(doc.project(), &study).unwrap().unwrap();
        assert!(matches!(command, Command::UpdateLoad { .. }));
        doc.apply(command).unwrap();
        assert_eq!(
            gravity_kind(&doc).1,
            LoadKind::Gravity {
                acceleration: Vec3::new(0.0, 0.0, one_g())
            }
        );
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn a_saved_face_direction_is_kept_until_a_face_is_picked_anew() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        // A tilted direction (not on an axis), as a face on a slanted part would store it.
        let tilted = Vec3::new(0.6 * one_g(), 0.8 * one_g(), 0.0);
        doc.apply(Command::AddLoad {
            study: study.id,
            name: "Gravity 1 g, toward a slope".into(),
            target: Target::Body,
            kind: LoadKind::Gravity {
                acceleration: tilted,
            },
        })
        .unwrap();
        let load = doc.project().load_cells[0].loads[0].clone();

        // Reopen without picking: rename and change only the size; direction is kept.
        let mut edit = GravityEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(edit.choice, GravityChoice::OppositeFace);
        assert!(edit.faces.is_empty());
        edit.name = "Renamed".into();
        edit.name_is_auto = false;
        edit.multiple = "0.5".into();
        let Some(Command::UpdateLoad { kind, name, .. }) =
            edit.command(doc.project(), &study).unwrap()
        else {
            panic!("expected UpdateLoad");
        };
        assert_eq!(name, "Renamed");
        let LoadKind::Gravity { acceleration } = kind else {
            panic!("expected gravity");
        };
        assert!((acceleration.x - 0.6 * 0.5 * one_g()).abs() < 1e-9);
        assert!((acceleration.y - 0.8 * 0.5 * one_g()).abs() < 1e-9);
        assert_eq!(acceleration.z, 0.0);

        // Leaving the option and coming back needs a face pick again.
        let mut edit = GravityEditor::edit(doc.project(), &study, &load).unwrap();
        edit.set_choice(GravityChoice::Down);
        edit.set_choice(GravityChoice::OppositeFace);
        assert_eq!(
            edit.command(doc.project(), &study),
            Err("Pick one flat face in the 3D view.".to_owned())
        );
    }

    #[test]
    fn renaming_a_saved_gravity_keeps_its_exact_size() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        // 1 g is the core's standard gravity, so the size round-trips exactly.
        let standard = LoadKind::standard_gravity();
        let mut editor = GravityEditor::new(doc.project(), &study);
        editor.choice = GravityChoice::Down;
        editor.multiple = input_text(9806.65 / one_g());
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
        let load = doc.project().load_cells[0].loads[0].clone();
        assert_eq!(load.kind, standard);

        let mut edit = GravityEditor::edit(doc.project(), &study, &load).unwrap();
        edit.name = "Renamed".into();
        edit.name_is_auto = false;
        let Some(Command::UpdateLoad { kind, .. }) = edit.command(doc.project(), &study).unwrap()
        else {
            panic!("expected UpdateLoad");
        };
        let LoadKind::Gravity { acceleration } = kind else {
            panic!("expected gravity");
        };
        assert!(
            (acceleration.z + 9806.65).abs() < 1e-9,
            "{}",
            acceleration.z
        );
    }

    #[test]
    fn the_name_follows_the_choices_until_it_is_typed_over() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = GravityEditor::new(doc.project(), study);
        editor.choice = GravityChoice::PlusX;
        editor.multiple = "0.5".into();
        let Some(Command::AddLoad { name, .. }) = editor.command(doc.project(), study).unwrap()
        else {
            panic!("expected AddLoad");
        };
        assert_eq!(name, "Gravity 0.5 g, toward +X");
        editor.name_is_auto = false;
        editor.name = "Shaking table".into();
        let Some(Command::AddLoad { name, .. }) = editor.command(doc.project(), study).unwrap()
        else {
            panic!("expected AddLoad");
        };
        assert_eq!(name, "Shaking table");
    }

    #[test]
    fn work_tree_text_says_direction_and_size() {
        assert_eq!(
            gravity_text(Vec3::new(0.0, 0.0, -one_g())),
            "Gravity 1 g, down"
        );
        assert_eq!(
            gravity_text(Vec3::new(0.0, -one_g() * 2.0, 0.0)),
            "Gravity 2 g, toward −Y"
        );
        // The core default (9.80665 m/s²) reads as 1 g.
        assert_eq!(
            gravity_text(Vec3::new(0.0, 0.0, -9806.65)),
            "Gravity 1 g, down"
        );
        assert_eq!(
            gravity_text(Vec3::new(0.6 * one_g(), 0.8 * one_g(), 0.0)),
            "Gravity 1 g, in a set direction"
        );
    }
}
