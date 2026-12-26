//! The editors for Torque and Bearing load (`docs/UI.md`, "M6 — full static feature set").
//! Both are 3D only. Pick faces, fill in the values, then OK adds the load (`AddLoad`) or
//! updates the one being edited (`UpdateLoad`). Each OK is one undo step.
//!
//! - **Torque**: a value, and an axis. The axis comes from the picked round face, or it is
//!   X, Y or Z through a typed point. "Reverse" turns the torque the other way: it flips
//!   the stored axis direction, so the stored value stays positive.
//! - **Bearing load**: a force vector (X, Y, Z). The solver spreads it as a cosine push over
//!   the half of the hole that faces the force.

use std::collections::BTreeSet;

use egui::{RichText, TextEdit, Ui};
use simplesim_core::{
    Axis, Command, FaceGroupId, FaceId, Load, LoadId, LoadKind, PartEdgeId, PartId, Project,
    Quantity, Study, Target, Vec3,
};

use super::face_group;
use super::fixture_kinds::{is_round, target_faces, tidy};
use super::frame_picks::{FramePicks, NOT_WITH_FACES, OnBeams, without_part};
use super::part_edges;
use super::{Click, HelpArea, Verdict, header, load_names, next_name, value_of};

/// Which load the editor makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadKindChoice {
    /// A torque about an axis.
    Torque,
    /// A bearing load on a hole.
    Bearing,
}

impl LoadKindChoice {
    /// The heading of the editor.
    pub fn title(self) -> &'static str {
        match self {
            Self::Torque => "Torque",
            Self::Bearing => "Bearing load",
        }
    }

    /// The word used for default names.
    pub fn base_name(self) -> &'static str {
        match self {
            Self::Torque => "Torque",
            Self::Bearing => "Bearing",
        }
    }
}

/// Where the torque axis comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorqueAxis {
    /// The axis of the picked round face.
    FromFace,
    /// Along X through the typed point.
    X,
    /// Along Y through the typed point.
    Y,
    /// Along Z through the typed point.
    Z,
}

impl TorqueAxis {
    /// The world direction of X, Y or Z; `None` for [`Self::FromFace`].
    pub fn world(self) -> Option<Vec3> {
        match self {
            Self::FromFace => None,
            Self::X => Some(Vec3::new(1.0, 0.0, 0.0)),
            Self::Y => Some(Vec3::new(0.0, 1.0, 0.0)),
            Self::Z => Some(Vec3::new(0.0, 0.0, 1.0)),
        }
    }
}

/// The note under the bearing load fields.
pub const BEARING_NOTE: &str = "The force is pushed onto the half of the hole that faces it, \
     strongest in the middle and fading to nothing at the sides (a cosine shape).";

/// The state of the Torque and Bearing load editors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadKindEditor {
    /// The load being edited, or `None` for a new one.
    pub edit: Option<LoadId>,
    /// The part whose faces are picked.
    pub part: Option<PartId>,
    /// Torque or bearing.
    pub choice: LoadKindChoice,
    /// The name.
    pub name: String,
    /// The picked faces.
    pub faces: BTreeSet<FaceId>,
    /// A face group to use instead of the picked faces, if chosen.
    pub group: Option<FaceGroupId>,
    /// The torque typed by the user, in display units (a positive number).
    pub torque: String,
    /// Where the torque axis comes from.
    pub axis: TorqueAxis,
    /// The point the X, Y or Z axis passes through, typed in display length units.
    pub point: [String; 3],
    /// Turn the torque the other way.
    pub reverse: bool,
    /// The bearing force components typed by the user, in display force units.
    pub force: [String; 3],
    /// The picked CAD edges of a shell (a torque).
    pub edges: BTreeSet<PartEdgeId>,
    /// True while the part is a shell, whose edges can be picked. Set each frame.
    pub on_shell: bool,
    /// "Reading the part's edges…" or why they cannot be picked, set each frame.
    pub edges_note: Option<String>,
    /// The picked points of a frame (a torque).
    pub frame: FramePicks,
}

impl LoadKindEditor {
    /// A new editor of the given kind on the study's part, with the next free default name.
    pub fn new(project: &Project, study: &Study, choice: LoadKindChoice) -> Self {
        let taken = load_names(project);
        Self {
            edit: None,
            part: study.part,
            choice,
            name: next_name(choice.base_name(), taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
            group: None,
            torque: String::new(),
            axis: TorqueAxis::FromFace,
            point: ["0".into(), "0".into(), "0".into()],
            reverse: false,
            force: [String::new(), String::new(), String::new()],
            edges: BTreeSet::new(),
            on_shell: false,
            edges_note: None,
            frame: FramePicks::default(),
        }
    }

    /// The editor for an existing torque or bearing load on faces or a face group. `None`
    /// for other loads, and for a torque whose axis is neither the axis of a picked round
    /// face nor along X, Y or Z.
    pub fn edit(project: &Project, load: &Load) -> Option<Self> {
        let (part, faces, group) = match &load.target {
            Target::Faces { part, faces } => (*part, faces.iter().copied().collect(), None),
            Target::FaceGroup { group } => {
                let g = project.face_group(*group)?;
                (g.part, BTreeSet::new(), Some(*group))
            }
            Target::PartEdges { part, .. } => (*part, BTreeSet::new(), None),
            Target::BeamPoints { .. } => (PartId(0), BTreeSet::new(), None),
            _ => return None,
        };
        let units = project.display_units;
        let mut editor = Self {
            edit: Some(load.id),
            part: project.part(part).map(|_| part),
            choice: LoadKindChoice::Torque,
            name: load.name.clone(),
            faces,
            group,
            torque: String::new(),
            axis: TorqueAxis::FromFace,
            point: ["0".into(), "0".into(), "0".into()],
            reverse: false,
            force: [String::new(), String::new(), String::new()],
            edges: part_edges::edges_of(&load.target),
            on_shell: project.is_shell(part),
            edges_note: None,
            frame: FramePicks::of(&load.target),
        };
        match &load.kind {
            LoadKind::Torque { value, axis } => {
                editor.torque = tidy(units.to_display(Quantity::Moment, value.abs()));
                // A negative stored value turns the torque the other way.
                let flip = *value < 0.0;
                let dir = axis.direction.normalized()?;
                let from_face = target_faces(project, part, &editor.faces, editor.group)
                    .iter()
                    .filter_map(|f| f.axis)
                    .find_map(|a| {
                        let d = a.direction.normalized()?;
                        (d.cross(dir).length() < 1e-9).then_some(d.dot(dir) < 0.0)
                    });
                if let Some(against) = from_face {
                    editor.axis = TorqueAxis::FromFace;
                    editor.reverse = against != flip;
                } else {
                    let (axis_choice, sign) = [TorqueAxis::X, TorqueAxis::Y, TorqueAxis::Z]
                        .into_iter()
                        .find_map(|c| {
                            let w = c.world()?;
                            (w.cross(dir).length() < 1e-9).then_some((c, w.dot(dir)))
                        })?;
                    editor.axis = axis_choice;
                    editor.reverse = (sign < 0.0) != flip;
                    editor.point = [
                        tidy(units.to_display(Quantity::Length, axis.origin.x)),
                        tidy(units.to_display(Quantity::Length, axis.origin.y)),
                        tidy(units.to_display(Quantity::Length, axis.origin.z)),
                    ];
                }
            }
            LoadKind::Bearing { force } => {
                editor.choice = LoadKindChoice::Bearing;
                editor.force = [
                    tidy(units.to_display(Quantity::Force, force.x)),
                    tidy(units.to_display(Quantity::Force, force.y)),
                    tidy(units.to_display(Quantity::Force, force.z)),
                ];
            }
            _ => return None,
        }
        Some(editor)
    }

    /// True when this editor may pick edges: a torque on a shell.
    pub fn picks_edges(&self) -> bool {
        self.choice == LoadKindChoice::Torque && self.on_shell
    }

    /// The axis of a torque, in mm, or the plain reason there is none yet.
    fn torque_axis(&self, project: &Project, part: Option<PartId>) -> Result<Axis, String> {
        let units = project.display_units;
        let mut axis = match self.axis.world() {
            Some(direction) => {
                let mut origin = [0.0; 3];
                for (slot, text) in origin.iter_mut().zip(&self.point) {
                    let shown = if text.trim().is_empty() {
                        0.0
                    } else {
                        value_of(text)
                            .ok_or_else(|| format!("'{}' is not a number.", text.trim()))?
                    };
                    *slot = units.from_display(Quantity::Length, shown);
                }
                Axis {
                    origin: Vec3::new(origin[0], origin[1], origin[2]),
                    direction,
                }
            }
            None => {
                let faces = part.map_or_else(Vec::new, |p| {
                    target_faces(project, p, &self.faces, self.group)
                });
                if let Some(flat) = faces.iter().find(|f| !is_round(f)) {
                    return Err(format!(
                        "Face {} is not round, so it has no axis. Pick round faces only, or \
                         choose X, Y or Z.",
                        flat.id.0
                    ));
                }
                let axes: Vec<Axis> = faces.iter().filter_map(|f| f.axis).collect();
                let first = axes.first().copied().ok_or_else(|| {
                    "Pick a round face for the axis, or choose X, Y or Z.".to_owned()
                })?;
                let dir = first
                    .direction
                    .normalized()
                    .ok_or_else(|| "The round face has no usable axis.".to_owned())?;
                for other in &axes[1..] {
                    let same_way = other
                        .direction
                        .normalized()
                        .is_some_and(|d| d.cross(dir).length() < 1e-6);
                    let offset = other.origin.minus(first.origin);
                    if !same_way || offset.cross(dir).length() > 1e-3 {
                        return Err(
                            "The round faces do not share one axis. Pick faces of one hole or \
                             choose X, Y or Z."
                                .into(),
                        );
                    }
                }
                Axis {
                    origin: first.origin,
                    direction: dir,
                }
            }
        };
        if self.reverse {
            let d = axis.direction;
            axis.direction = Vec3::new(-d.x, -d.y, -d.z);
        }
        Ok(axis)
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let on_points = (self.frame.target()).filter(|_| self.choice == LoadKindChoice::Torque);
        let part = self.part;
        let target = if let Some(target) = on_points {
            if !self.faces.is_empty() || self.group.is_some() || !self.edges.is_empty() {
                return Err(NOT_WITH_FACES.into());
            }
            target
        } else {
            let takes = if self.choice == LoadKindChoice::Torque {
                OnBeams::Points
            } else {
                OnBeams::Nothing
            };
            let part = part.ok_or_else(|| without_part(project, study, takes))?;
            if self.picks_edges() && !self.edges.is_empty() {
                part_edges::target_of(project, part, &self.faces, self.group, &self.edges)?
            } else {
                face_group::target_of(project, part, &self.faces, self.group)?
            }
        };
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        let units = project.display_units;
        let kind = match self.choice {
            LoadKindChoice::Torque => {
                let shown = value_of(&self.torque).filter(|v| *v > 0.0).ok_or_else(|| {
                    format!(
                        "Enter a torque above zero in {}. Use Reverse to turn it the other way.",
                        units.unit_label(Quantity::Moment)
                    )
                })?;
                LoadKind::Torque {
                    value: units.from_display(Quantity::Moment, shown),
                    axis: self.torque_axis(project, part)?,
                }
            }
            LoadKindChoice::Bearing => {
                let mut shown = [0.0; 3];
                for (slot, text) in shown.iter_mut().zip(&self.force) {
                    *slot = if text.trim().is_empty() {
                        0.0
                    } else {
                        value_of(text)
                            .ok_or_else(|| format!("'{}' is not a number.", text.trim()))?
                    };
                }
                if shown.iter().all(|v| *v == 0.0) {
                    return Err(format!(
                        "Enter a force in X, Y or Z that is not zero ({}).",
                        units.unit_label(Quantity::Force)
                    ));
                }
                LoadKind::Bearing {
                    force: Vec3::new(
                        units.from_display(Quantity::Force, shown[0]),
                        units.from_display(Quantity::Force, shown[1]),
                        units.from_display(Quantity::Force, shown[2]),
                    ),
                }
            }
        };
        if let Some(why) = simplesim_core::validate::load_target_problem(project, &kind, &target) {
            return Err(format!("This load {why}"));
        }
        let name = name.to_owned();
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

/// Draws the editor: the OK / Cancel row, the name, the values, the faces.
pub fn draw(
    editor: &mut LoadKindEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, editor.choice.title(), verdict, HelpArea::Loads);
    let units = project.display_units;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    match editor.choice {
        LoadKindChoice::Torque => {
            row(
                ui,
                &format!("Torque ({})", units.unit_label(Quantity::Moment)),
                &mut editor.torque,
            );
            ui.add_space(4.0);
            ui.label("Axis");
            ui.radio_value(
                &mut editor.axis,
                TorqueAxis::FromFace,
                "Axis of the picked round face",
            );
            ui.horizontal(|ui| {
                ui.radio_value(&mut editor.axis, TorqueAxis::X, "X");
                ui.radio_value(&mut editor.axis, TorqueAxis::Y, "Y");
                ui.radio_value(&mut editor.axis, TorqueAxis::Z, "Z");
                ui.label("through a point");
            });
            if editor.axis != TorqueAxis::FromFace {
                for (text, axis) in editor.point.iter_mut().zip(["X", "Y", "Z"]) {
                    row(
                        ui,
                        &format!("Point {axis} ({})", units.unit_label(Quantity::Length)),
                        text,
                    );
                }
            }
            ui.checkbox(&mut editor.reverse, "Reverse (turn the other way)");
        }
        LoadKindChoice::Bearing => {
            for (text, axis) in editor.force.iter_mut().zip(["X", "Y", "Z"]) {
                row(
                    ui,
                    &format!("Force {axis} ({})", units.unit_label(Quantity::Force)),
                    text,
                );
            }
            ui.label(RichText::new(BEARING_NOTE).weak());
            if let Some(part) = editor.part {
                let faces = target_faces(project, part, &editor.faces, editor.group);
                if faces.iter().any(|f| !is_round(f)) {
                    ui.label(
                        RichText::new("A bearing load is made for round faces (holes).")
                            .color(ui.visuals().warn_fg_color),
                    );
                }
            }
        }
    }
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
        part_edges::draw_picked_titled(
            ui,
            &mut editor.edges,
            editor.edges_note.as_deref(),
            "Or click edges of the sheet",
        );
    }
    if editor.choice == LoadKindChoice::Torque {
        super::frame_picks::hint(project, ui);
        editor.frame.draw(project, ui);
    }
    click
}

fn row(ui: &mut Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(text).desired_width(100.0));
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{DisplayUnits, Face, FaceKind};

    fn face(id: u32, round: bool) -> Face {
        Face {
            id: FaceId(id),
            kind: if round {
                FaceKind::Cylinder
            } else {
                FaceKind::Plane
            },
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: (!round).then(|| Vec3::new(0.0, 0.0, 1.0)),
            axis: round.then(|| Axis {
                origin: Vec3::new(10.0, 20.0, 0.0),
                direction: Vec3::new(0.0, 1.0, 0.0),
            }),
            radius: round.then_some(5.0),
            fingerprint: format!("face {id}"),
        }
    }

    fn doc_with_part() -> Document {
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "bracket.step",
            b"x".to_vec(),
            vec![face(1, false), face(2, true)],
        )
        .unwrap();
        doc
    }

    fn editor(doc: &Document, choice: LoadKindChoice) -> LoadKindEditor {
        LoadKindEditor::new(doc.project(), doc.active_study().unwrap(), choice)
    }

    fn apply(doc: &mut Document, e: &LoadKindEditor) {
        let study = doc.active_study().unwrap().clone();
        let command = e.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
    }

    #[test]
    fn a_torque_takes_its_axis_from_the_round_face() {
        let mut doc = doc_with_part();
        let before = doc.project().clone();
        let mut e = editor(&doc, LoadKindChoice::Torque);
        assert_eq!(e.name, "Torque 1");
        e.faces.insert(FaceId(2));
        e.torque = "50000".into();
        apply(&mut doc, &e);
        let load = &doc.project().load_cells[0].loads[0];
        let LoadKind::Torque { value, axis } = &load.kind else {
            panic!("not a torque");
        };
        assert_eq!(*value, 50000.0);
        assert_eq!(axis.origin, Vec3::new(10.0, 20.0, 0.0));
        assert_eq!(axis.direction, Vec3::new(0.0, 1.0, 0.0));
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn reverse_flips_the_axis_and_a_flat_face_gives_no_axis() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc, LoadKindChoice::Torque);
        e.faces.insert(FaceId(1));
        e.torque = "10".into();
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .contains("not round")
        );
        e.faces.remove(&FaceId(1));
        e.faces.insert(FaceId(2));
        e.reverse = true;
        apply(&mut doc, &e);
        let LoadKind::Torque { value, axis } = &doc.project().load_cells[0].loads[0].kind else {
            panic!("not a torque");
        };
        assert_eq!(*value, 10.0);
        assert_eq!(axis.direction, Vec3::new(0.0, -1.0, 0.0));
    }

    #[test]
    fn an_si_torque_about_z_through_a_typed_point_is_stored_in_n_mm() {
        let mut doc = doc_with_part();
        doc.apply(Command::SetDisplayUnits {
            units: DisplayUnits::Si,
        })
        .unwrap();
        let mut e = editor(&doc, LoadKindChoice::Torque);
        e.faces.insert(FaceId(1));
        e.torque = "50".into();
        e.axis = TorqueAxis::Z;
        e.point = ["0.01".into(), "0.02".into(), "0".into()];
        apply(&mut doc, &e);
        let load = doc.project().load_cells[0].loads[0].clone();
        let LoadKind::Torque { value, axis } = &load.kind else {
            panic!("not a torque");
        };
        // 50 N·m = 50 000 N·mm; 0.01 m = 10 mm.
        assert!((*value - 50_000.0).abs() < 1e-9, "{value}");
        assert!((axis.origin.x - 10.0).abs() < 1e-9 && (axis.origin.y - 20.0).abs() < 1e-9);
        assert_eq!(axis.direction, Vec3::new(0.0, 0.0, 1.0));
        // Opening it again gives the same entries back.
        let again = LoadKindEditor::edit(doc.project(), &load).unwrap();
        assert_eq!(again.axis, TorqueAxis::Z);
        assert!(!again.reverse);
        assert_eq!(value_of(&again.torque), Some(50.0));
        assert_eq!(value_of(&again.point[0]), Some(0.01));
    }

    #[test]
    fn a_zero_or_missing_torque_is_refused() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut e = editor(&doc, LoadKindChoice::Torque);
        e.faces.insert(FaceId(2));
        assert!(e.command(doc.project(), study).is_err());
        e.torque = "0".into();
        assert!(e.command(doc.project(), study).is_err());
    }

    #[test]
    fn a_bearing_load_stores_the_force_in_newtons_and_round_trips() {
        let mut doc = doc_with_part();
        doc.apply(Command::SetDisplayUnits {
            units: DisplayUnits::Ips,
        })
        .unwrap();
        let mut e = editor(&doc, LoadKindChoice::Bearing);
        assert_eq!(e.name, "Bearing 1");
        e.faces.insert(FaceId(2));
        let study = doc.active_study().unwrap().clone();
        assert!(e.command(doc.project(), &study).is_err());
        e.force = ["".into(), "-100".into(), "".into()];
        apply(&mut doc, &e);
        let load = doc.project().load_cells[0].loads[0].clone();
        let LoadKind::Bearing { force } = load.kind else {
            panic!("not a bearing load");
        };
        assert!((force.y + 444.82216152605).abs() < 1e-9, "{}", force.y);
        assert_eq!((force.x, force.z), (0.0, 0.0));
        let again = LoadKindEditor::edit(doc.project(), &load).unwrap();
        assert_eq!(again.choice, LoadKindChoice::Bearing);
        assert_eq!(value_of(&again.force[1]), Some(-100.0));
    }

    #[test]
    fn editing_a_reversed_torque_gives_reverse_back() {
        let mut doc = doc_with_part();
        let mut e = editor(&doc, LoadKindChoice::Torque);
        e.faces.insert(FaceId(2));
        e.torque = "5".into();
        e.reverse = true;
        apply(&mut doc, &e);
        let load = doc.project().load_cells[0].loads[0].clone();
        let mut again = LoadKindEditor::edit(doc.project(), &load).unwrap();
        assert!(again.reverse && again.axis == TorqueAxis::FromFace);
        again.torque = "7".into();
        apply(&mut doc, &again);
        assert_eq!(doc.project().load_cells[0].loads.len(), 1);
        assert!(matches!(
            doc.project().load_cells[0].loads[0].kind,
            LoadKind::Torque { value, .. } if value == 7.0
        ));
    }
}
