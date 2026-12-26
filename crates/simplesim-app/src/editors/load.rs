//! The Force, Pressure and Force per area editors: pick faces, type a value, then OK adds
//! a load to the study (`AddLoad`) or updates the load being edited (`UpdateLoad`).
//!
//! Values are typed in the project's display units and converted to mm, N, MPa on the
//! way into the command. The pressure and the force per area can also be a formula of
//! position (`0.1 + 0.02*z`, see [`super::magnitude`]); the picked faces are then coloured
//! by it while the editor is open ([`super::preview`]).

use std::collections::BTreeSet;

use egui::{RichText, Ui};
use simplesim_core::{
    AreaDirection, Command, CsId, FaceGroupId, FaceId, ForceDirection, ForceDistribution, Load,
    LoadId, LoadKind, PartEdgeId, PartId, Project, Quantity, Study, Target, Vec3,
};

use super::face_group;
use super::frame_picks::{FramePicks, NOT_WITH_FACES, OnBeams, without_part};
use super::magnitude::{self, RangeNote};
use super::part_edges;
use super::{Click, HelpArea, Verdict, header, input_text, load_names, next_name, value_of};
use crate::settings::UiMode;

/// Which load the editor makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadChoice {
    /// A force.
    Force,
    /// A pressure.
    Pressure,
    /// A force spread over the faces whose size per area may change with position.
    ForcePerArea,
}

impl LoadChoice {
    /// The heading of the editor.
    pub fn title(self) -> &'static str {
        match self {
            Self::Force => "Force",
            Self::Pressure => "Pressure",
            Self::ForcePerArea => "Force per area",
        }
    }

    /// The word used for default names.
    pub fn base_name(self) -> &'static str {
        self.title()
    }

    /// True for the loads that can take a formula in the value box.
    pub fn takes_formula(self) -> bool {
        matches!(self, Self::Pressure | Self::ForcePerArea)
    }
}

/// How a force points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Along the face normal (one value).
    Normal,
    /// Along X, Y and Z, typed as three components.
    Components,
}

/// The state of the Force, Pressure or Force per area editor.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadEditor {
    /// The load being edited, or `None` for a new one.
    pub edit: Option<LoadId>,
    /// The part whose faces are picked.
    pub part: Option<PartId>,
    /// The name, for example "Force 1".
    pub name: String,
    /// The picked faces.
    pub faces: BTreeSet<FaceId>,
    /// Force or pressure.
    pub choice: LoadChoice,
    /// Direction of a force (ignored for pressure).
    pub direction: Direction,
    /// The magnitude typed by the user, in display units (N, or MPa for pressure).
    pub value: String,
    /// The X, Y and Z components typed by the user, in N.
    pub components: [String; 3],
    /// Whether the value is shared between the faces or applies to each face.
    pub distribution: ForceDistribution,
    /// A face group of the part to use instead of the picked faces, if chosen.
    pub group: Option<FaceGroupId>,
    /// The coordinate system the formula's x, y, z and r are measured in; `None` = the
    /// global axes. Chosen in Advanced mode.
    pub system: Option<CsId>,
    /// The coordinate system of a force per area's X, Y, Z direction; `None` = global.
    pub direction_system: Option<CsId>,
    /// The coordinate system the X, Y, Z components of a force follow (`None` = the global
    /// axes). Advanced mode only; the drop-down is hidden in Simple mode.
    pub force_system: Option<CsId>,
    /// The smallest and largest value of the formula on the picked faces, or why there is
    /// none. Set each frame by [`super::preview`]; not saved.
    pub range: Option<RangeNote>,
    /// The picked CAD edges of a shell.
    pub edges: BTreeSet<PartEdgeId>,
    /// True while the part is a shell, whose edges can be picked. Set each frame.
    pub on_shell: bool,
    /// "Reading the part's edges…" or why they cannot be picked, set each frame.
    pub edges_note: Option<String>,
    /// The picked beams or points.
    pub frame: FramePicks,
}

impl LoadEditor {
    /// A new load of the given kind on the study's part, with the next free default name.
    pub fn new(project: &Project, study: &Study, choice: LoadChoice) -> Self {
        let taken = load_names(project);
        Self {
            edit: None,
            part: study.part,
            name: next_name(choice.base_name(), taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
            choice,
            direction: Direction::Normal,
            value: String::new(),
            components: [String::new(), String::new(), String::new()],
            distribution: ForceDistribution::Total,
            group: None,
            system: None,
            direction_system: None,
            force_system: None,
            range: None,
            edges: BTreeSet::new(),
            on_shell: false,
            edges_note: None,
            frame: FramePicks::default(),
        }
    }

    /// The editor for an existing load. `None` if the load is not a force, pressure or
    /// force per area on faces.
    pub fn edit(project: &Project, _study: &Study, load: &Load) -> Option<Self> {
        let (part, faces, group) = match &load.target {
            Target::Faces { part, faces } => (*part, faces.iter().copied().collect(), None),
            Target::FaceGroup { group } => {
                let g = project.face_group(*group)?;
                (g.part, BTreeSet::new(), Some(*group))
            }
            Target::PartEdges { part, .. } => (*part, BTreeSet::new(), None),
            Target::Beams { .. } | Target::BeamPoints { .. } => (PartId(0), BTreeSet::new(), None),
            _ => return None,
        };
        let units = project.display_units;
        let mut editor = Self {
            edit: Some(load.id),
            part: project.part(part).map(|_| part),
            name: load.name.clone(),
            faces,
            choice: LoadChoice::Force,
            direction: Direction::Normal,
            value: String::new(),
            components: [String::new(), String::new(), String::new()],
            distribution: ForceDistribution::Total,
            group,
            system: None,
            direction_system: None,
            force_system: None,
            range: None,
            edges: part_edges::edges_of(&load.target),
            on_shell: project.is_shell(part),
            edges_note: None,
            frame: FramePicks::of(&load.target),
        };
        match &load.kind {
            LoadKind::Force {
                direction,
                distribution,
            } => {
                editor.choice = LoadChoice::Force;
                editor.distribution = *distribution;
                match direction {
                    ForceDirection::Normal { magnitude } => {
                        editor.direction = Direction::Normal;
                        editor.value = input_text(units.to_display(Quantity::Force, *magnitude));
                    }
                    ForceDirection::Vector { force, system } => {
                        editor.direction = Direction::Components;
                        editor.force_system = *system;
                        editor.components = [
                            input_text(units.to_display(Quantity::Force, force.x)),
                            input_text(units.to_display(Quantity::Force, force.y)),
                            input_text(units.to_display(Quantity::Force, force.z)),
                        ];
                    }
                }
            }
            LoadKind::Pressure { value } => {
                editor.choice = LoadChoice::Pressure;
                editor.value = magnitude::text_of(value, units, Quantity::Stress);
                editor.system = value.system();
            }
            LoadKind::ForcePerArea { value, direction } => {
                editor.choice = LoadChoice::ForcePerArea;
                editor.value = magnitude::text_of(value, units, Quantity::Stress);
                editor.system = value.system();
                match direction {
                    AreaDirection::Normal => editor.direction = Direction::Normal,
                    AreaDirection::Vector { direction, system } => {
                        editor.direction = Direction::Components;
                        editor.components = [
                            input_text(direction.x),
                            input_text(direction.y),
                            input_text(direction.z),
                        ];
                        editor.direction_system = *system;
                    }
                }
            }
            _ => return None,
        }
        Some(editor)
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let with_faces = !self.faces.is_empty() || self.group.is_some();
        let target = if let Some(target) = self.frame.target() {
            if with_faces || !self.edges.is_empty() {
                return Err(NOT_WITH_FACES.into());
            }
            target
        } else {
            let takes = if self.choice == LoadChoice::Force {
                OnBeams::BeamsOrPoints
            } else {
                OnBeams::Nothing
            };
            let part = self
                .part
                .ok_or_else(|| without_part(project, study, takes))?;
            if self.edges.is_empty() {
                face_group::target_of(project, part, &self.faces, self.group)?
            } else {
                part_edges::target_of(project, part, &self.faces, self.group, &self.edges)?
            }
        };
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        let units = project.display_units;
        let kind = match self.choice {
            LoadChoice::Pressure => LoadKind::Pressure {
                value: magnitude::magnitude(
                    &self.value,
                    self.system,
                    units,
                    Quantity::Stress,
                    "pressure",
                )?,
            },
            LoadChoice::ForcePerArea => {
                let value = magnitude::magnitude(
                    &self.value,
                    self.system,
                    units,
                    Quantity::Stress,
                    "force per area",
                )?;
                let direction = match self.direction {
                    Direction::Normal => AreaDirection::Normal,
                    Direction::Components => {
                        let mut v = [0.0; 3];
                        for (slot, text) in v.iter_mut().zip(&self.components) {
                            *slot = if text.trim().is_empty() {
                                0.0
                            } else {
                                value_of(text)
                                    .ok_or_else(|| format!("'{}' is not a number.", text.trim()))?
                            };
                        }
                        if v.iter().all(|x| *x == 0.0) {
                            return Err("Enter a direction: X, Y or Z must not all be zero.".into());
                        }
                        AreaDirection::Vector {
                            direction: Vec3::new(v[0], v[1], v[2]),
                            system: self.direction_system,
                        }
                    }
                };
                LoadKind::ForcePerArea { value, direction }
            }
            LoadChoice::Force => {
                let direction = match self.direction {
                    Direction::Normal => {
                        let shown =
                            value_of(&self.value).filter(|v| *v != 0.0).ok_or_else(|| {
                                format!(
                                    "Enter a force in {} that is not zero.",
                                    units.unit_label(Quantity::Force)
                                )
                            })?;
                        ForceDirection::Normal {
                            magnitude: units.from_display(Quantity::Force, shown),
                        }
                    }
                    Direction::Components => {
                        let mut shown = [0.0; 3];
                        for (slot, text) in shown.iter_mut().zip(&self.components) {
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
                        ForceDirection::Vector {
                            force: Vec3::new(
                                units.from_display(Quantity::Force, shown[0]),
                                units.from_display(Quantity::Force, shown[1]),
                                units.from_display(Quantity::Force, shown[2]),
                            ),
                            system: self.force_system,
                        }
                    }
                };
                LoadKind::Force {
                    direction,
                    distribution: self.distribution,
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

/// Draws the editor: the OK / Cancel row, the kind, the value, the faces.
pub fn draw(
    editor: &mut LoadEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, editor.choice.title(), verdict, HelpArea::Loads);
    let units = project.display_units;
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut editor.choice, LoadChoice::Force, "Force");
        ui.radio_value(&mut editor.choice, LoadChoice::Pressure, "Pressure");
        let area = ui.radio_value(
            &mut editor.choice,
            LoadChoice::ForcePerArea,
            "Force per area",
        );
        crate::ui_help::meta(ui, area, crate::ui_help::more::ids::EDITOR_FORCE_PER_AREA);
    });
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    match editor.choice {
        LoadChoice::Force => {
            ui.add_space(4.0);
            ui.label("Direction");
            ui.radio_value(&mut editor.direction, Direction::Normal, "Normal to face");
            ui.radio_value(
                &mut editor.direction,
                Direction::Components,
                "X, Y, Z components",
            );
            match editor.direction {
                Direction::Normal => {
                    value_row(
                        ui,
                        &format!("Force ({})", units.unit_label(Quantity::Force)),
                        &mut editor.value,
                    );
                }
                Direction::Components => {
                    super::coord_system::system_choice(
                        ui,
                        "force_system",
                        mode,
                        project,
                        &mut editor.force_system,
                        "The X, Y and Z components",
                    );
                    for (text, axis) in editor.components.iter_mut().zip(["X", "Y", "Z"]) {
                        value_row(
                            ui,
                            &format!("{axis} ({})", units.unit_label(Quantity::Force)),
                            text,
                        );
                    }
                }
            }
            ui.add_space(4.0);
            ui.label("How the value is spread");
            // What the value is shared by: faces, edges, beams or points.
            let (one, many) = if !editor.frame.beams.is_empty() {
                ("beam", "beams")
            } else if !editor.frame.points.is_empty() {
                ("point", "points")
            } else if !editor.edges.is_empty() {
                ("edge", "edges")
            } else {
                ("face", "faces")
            };
            ui.radio_value(
                &mut editor.distribution,
                ForceDistribution::Total,
                format!("Total, shared by the {many}"),
            );
            ui.radio_value(
                &mut editor.distribution,
                ForceDistribution::PerFace,
                format!("Per {one}, each {one} gets this"),
            );
        }
        LoadChoice::Pressure => {
            ui.add_space(4.0);
            let label = magnitude::box_label("Pressure", units, Quantity::Stress);
            magnitude::draw_box(ui, &label, &mut editor.value, editor.range.as_ref());
            magnitude::system_choice(ui, project, &mut editor.system, mode, "pressure_system");
            ui.label("Positive pushes into the face.");
        }
        LoadChoice::ForcePerArea => {
            ui.add_space(4.0);
            let label = magnitude::box_label("Force per area", units, Quantity::Stress);
            magnitude::draw_box(ui, &label, &mut editor.value, editor.range.as_ref());
            magnitude::system_choice(ui, project, &mut editor.system, mode, "area_system");
            ui.add_space(4.0);
            ui.label("Direction");
            ui.radio_value(
                &mut editor.direction,
                Direction::Normal,
                "Into the face (like a pressure)",
            );
            ui.radio_value(
                &mut editor.direction,
                Direction::Components,
                "Along a direction (X, Y, Z)",
            );
            if editor.direction == Direction::Components {
                for (text, axis) in editor.components.iter_mut().zip(["X", "Y", "Z"]) {
                    value_row(ui, &format!("Direction {axis}"), text);
                }
                ui.label(RichText::new("Only the way it points matters, not the size.").weak());
                magnitude::system_choice(
                    ui,
                    project,
                    &mut editor.direction_system,
                    mode,
                    "area_direction_system",
                );
            }
            ui.label("A positive value pushes the way the direction says.");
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
    if editor.on_shell {
        part_edges::draw_picked_titled(
            ui,
            &mut editor.edges,
            editor.edges_note.as_deref(),
            "Or click edges of the sheet",
        );
    }
    if editor.choice == LoadChoice::Force {
        super::frame_picks::hint(project, ui);
        editor.frame.draw(project, ui);
    }
    click
}

/// One labelled number field.
fn value_row(ui: &mut Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::TextEdit::singleline(text).desired_width(100.0));
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{Face, FaceKind, Magnitude};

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

    fn force_kind(doc: &Document) -> LoadKind {
        doc.project().load_cells[0].loads[0].kind.clone()
    }

    #[test]
    fn ok_is_refused_without_faces_or_a_value() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = LoadEditor::new(doc.project(), study, LoadChoice::Force);
        assert_eq!(editor.name, "Force 1");
        assert!(editor.command(doc.project(), study).is_err());
        editor.faces.insert(FaceId(1));
        assert_eq!(
            editor.command(doc.project(), study),
            Err("Enter a force in N that is not zero.".to_owned())
        );
        editor.value = "0".into();
        assert!(editor.command(doc.project(), study).is_err());
        editor.value = "500".into();
        assert!(editor.command(doc.project(), study).unwrap().is_some());
    }

    #[test]
    fn normal_force_total_is_added_as_a_normal_direction() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let mut editor = LoadEditor::new(doc.project(), &study, LoadChoice::Force);
        editor.faces.insert(FaceId(1));
        editor.faces.insert(FaceId(2));
        editor.value = "500".into();
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
        assert_eq!(
            force_kind(&doc),
            LoadKind::Force {
                direction: ForceDirection::Normal { magnitude: 500.0 },
                distribution: ForceDistribution::Total,
            }
        );
    }

    #[test]
    fn per_face_normal_force_keeps_the_distribution() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = LoadEditor::new(doc.project(), study, LoadChoice::Force);
        editor.faces.insert(FaceId(1));
        editor.value = "-20".into();
        editor.distribution = ForceDistribution::PerFace;
        let command = editor.command(doc.project(), study).unwrap().unwrap();
        assert_eq!(
            command,
            Command::AddLoad {
                study: study.id,
                name: "Force 1".into(),
                target: Target::Faces {
                    part: study.part.unwrap(),
                    faces: vec![FaceId(1)],
                },
                kind: LoadKind::Force {
                    direction: ForceDirection::Normal { magnitude: -20.0 },
                    distribution: ForceDistribution::PerFace,
                },
            }
        );
    }

    #[test]
    fn component_force_is_a_vector_and_needs_one_non_zero_component() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = LoadEditor::new(doc.project(), study, LoadChoice::Force);
        editor.faces.insert(FaceId(1));
        editor.direction = Direction::Components;
        assert!(editor.command(doc.project(), study).is_err());
        editor.components = ["10".into(), "".into(), "-5.5".into()];
        let command = editor.command(doc.project(), study).unwrap().unwrap();
        let Command::AddLoad { kind, .. } = command else {
            panic!("expected AddLoad");
        };
        assert_eq!(
            kind,
            LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(10.0, 0.0, -5.5),
                    system: None
                },
                distribution: ForceDistribution::Total,
            }
        );
        editor.components[0] = "x".into();
        assert!(editor.command(doc.project(), study).is_err());
    }

    #[test]
    fn pressure_is_positive_into_the_face_and_in_mpa() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut editor = LoadEditor::new(doc.project(), study, LoadChoice::Pressure);
        assert_eq!(editor.name, "Pressure 1");
        editor.faces.insert(FaceId(2));
        editor.value = "2.5".into();
        let command = editor.command(doc.project(), study).unwrap().unwrap();
        let Command::AddLoad { kind, .. } = command else {
            panic!("expected AddLoad");
        };
        assert_eq!(
            kind,
            LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(2.5)
            }
        );
    }

    #[test]
    fn typed_values_are_converted_from_display_units() {
        let mut doc = doc_with_part();
        doc.apply(Command::SetDisplayUnits {
            units: simplesim_core::DisplayUnits::Si,
        })
        .unwrap();
        let study = doc.active_study().unwrap();
        let mut editor = LoadEditor::new(doc.project(), study, LoadChoice::Pressure);
        editor.faces.insert(FaceId(1));
        // 1 MPa typed in SI (pascal): 1e6 Pa.
        editor.value = "1000000".into();
        let command = editor.command(doc.project(), study).unwrap().unwrap();
        let Command::AddLoad { kind, .. } = command else {
            panic!("expected AddLoad");
        };
        assert_eq!(
            kind,
            LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0)
            }
        );
    }

    #[test]
    fn editing_a_load_updates_it_and_undo_restores_the_old_one() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let mut editor = LoadEditor::new(doc.project(), &study, LoadChoice::Force);
        editor.faces.insert(FaceId(1));
        editor.value = "500".into();
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let before = doc.project().clone();

        let load = doc.project().load_cells[0].loads[0].clone();
        let mut edit = LoadEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(edit.value, "500");
        edit.value = "750".into();
        let command = edit.command(doc.project(), &study).unwrap().unwrap();
        assert!(matches!(command, Command::UpdateLoad { .. }));
        doc.apply(command).unwrap();
        assert_eq!(
            force_kind(&doc),
            LoadKind::Force {
                direction: ForceDirection::Normal { magnitude: 750.0 },
                distribution: ForceDistribution::Total,
            }
        );
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn a_force_along_a_coordinate_system_is_saved_and_the_editor_reopens_on_it() {
        let mut doc = doc_with_part();
        doc.apply(Command::AddCoordinateSystem {
            name: "Turned".into(),
            definition: simplesim_core::coords::CsDefinition::Typed {
                origin: Vec3::new(0.0, 0.0, 0.0),
                angles_deg: [0.0, 0.0, 90.0],
            },
        })
        .unwrap();
        let system = doc.project().coordinate_systems[0].id;
        let study = doc.active_study().unwrap().clone();
        let mut editor = LoadEditor::new(doc.project(), &study, LoadChoice::Force);
        editor.faces.insert(FaceId(1));
        editor.direction = Direction::Components;
        editor.components = ["10".into(), "".into(), "".into()];
        editor.force_system = Some(system);
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        assert_eq!(
            force_kind(&doc),
            LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(10.0, 0.0, 0.0),
                    system: Some(system)
                },
                distribution: ForceDistribution::Total,
            }
        );
        // The editor opens on it, shows the system, and keeps it when OK is pressed again.
        let load = doc.project().load_cells[0].loads[0].clone();
        let mut again = LoadEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(again.force_system, Some(system));
        assert_eq!(again.direction, Direction::Components);
        again.components[1] = "5".into();
        doc.apply(again.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let LoadKind::Force {
            direction:
                ForceDirection::Vector {
                    force,
                    system: kept,
                },
            ..
        } = force_kind(&doc)
        else {
            panic!("a component force");
        };
        assert_eq!((force.y, kept), (5.0, Some(system)));
        // A normal-to-face force has no system.
        again.direction = Direction::Normal;
        again.value = "7".into();
        let Command::UpdateLoad { kind, .. } =
            again.command(doc.project(), &study).unwrap().unwrap()
        else {
            panic!("an update");
        };
        assert_eq!(
            kind,
            LoadKind::Force {
                direction: ForceDirection::Normal { magnitude: 7.0 },
                distribution: ForceDistribution::Total,
            }
        );
    }

    fn study_of(doc: &Document) -> Study {
        doc.active_study().unwrap().clone()
    }

    #[test]
    fn a_pressure_formula_is_stored_as_an_equation_and_comes_back_on_edit() {
        let mut doc = doc_with_part();
        let study = study_of(&doc);
        let mut e = LoadEditor::new(doc.project(), &study, LoadChoice::Pressure);
        e.faces.insert(FaceId(1));
        e.value = "0.1 + 0.02*z".into();
        doc.apply(e.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let load = doc.project().load_cells[0].loads[0].clone();
        assert_eq!(
            load.kind,
            LoadKind::Pressure {
                value: Magnitude::Equation {
                    text: "0.1 + 0.02*z".into(),
                    system: None
                }
            }
        );
        let again = LoadEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(again.choice, LoadChoice::Pressure);
        assert_eq!(again.value, "0.1 + 0.02*z");
        // A plain number still gives the fixed value, as before.
        let mut plain = again;
        plain.value = "2.5".into();
        assert!(matches!(
            plain.command(doc.project(), &study).unwrap(),
            Some(Command::UpdateLoad {
                kind: LoadKind::Pressure {
                    value: Magnitude::Value(v)
                },
                ..
            }) if v == 2.5
        ));
    }

    #[test]
    fn a_formula_mistake_stops_ok_with_the_plain_message() {
        let doc = doc_with_part();
        let study = study_of(&doc);
        let mut e = LoadEditor::new(doc.project(), &study, LoadChoice::Pressure);
        e.faces.insert(FaceId(1));
        e.value = "0.1 + q".into();
        let err = e.command(doc.project(), &study).unwrap_err();
        assert!(err.starts_with("Unknown name 'q'"), "{err}");
        e.value = "0".into();
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .starts_with("Enter a pressure in MPa that is not zero")
        );
    }

    #[test]
    fn the_formula_keeps_its_coordinate_system() {
        let doc = doc_with_part();
        let study = study_of(&doc);
        let mut e = LoadEditor::new(doc.project(), &study, LoadChoice::Pressure);
        e.faces.insert(FaceId(1));
        e.value = "r".into();
        e.system = Some(CsId(3));
        let Some(Command::AddLoad { kind, .. }) = e.command(doc.project(), &study).unwrap() else {
            panic!("no add");
        };
        assert_eq!(
            kind,
            LoadKind::Pressure {
                value: Magnitude::Equation {
                    text: "r".into(),
                    system: Some(CsId(3))
                }
            }
        );
    }

    #[test]
    fn force_per_area_into_the_face_and_along_a_direction() {
        let mut doc = doc_with_part();
        let study = study_of(&doc);
        let mut e = LoadEditor::new(doc.project(), &study, LoadChoice::ForcePerArea);
        assert_eq!(e.name, "Force per area 1");
        e.faces.insert(FaceId(1));
        e.value = "0.3*x".into();
        doc.apply(e.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        assert_eq!(
            force_kind(&doc),
            LoadKind::ForcePerArea {
                value: Magnitude::Equation {
                    text: "0.3*x".into(),
                    system: None
                },
                direction: AreaDirection::Normal,
            }
        );
        // A direction: all zero is refused, otherwise it is stored as typed.
        e.direction = Direction::Components;
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .starts_with("Enter a direction")
        );
        e.components = ["0".into(), "".into(), "-1".into()];
        e.value = "2".into();
        let Some(Command::AddLoad { kind, .. }) = e.command(doc.project(), &study).unwrap() else {
            panic!("no add");
        };
        assert_eq!(
            kind,
            LoadKind::ForcePerArea {
                value: Magnitude::Value(2.0),
                direction: AreaDirection::Vector {
                    direction: Vec3::new(0.0, 0.0, -1.0),
                    system: None
                },
            }
        );
    }

    #[test]
    fn force_per_area_edits_back_to_what_was_saved() {
        let doc = doc_with_part();
        let study = study_of(&doc);
        // A load made by another route (the AI connection) with a direction in a local
        // coordinate system: the editor shows it and keeps the system.
        let load = Load {
            id: LoadId(900),
            name: "Area".into(),
            suppressed: false,
            target: Target::Faces {
                part: study.part.unwrap(),
                faces: vec![FaceId(2)],
            },
            kind: LoadKind::ForcePerArea {
                value: Magnitude::Equation {
                    text: "1 + z/100".into(),
                    system: Some(CsId(4)),
                },
                direction: AreaDirection::Vector {
                    direction: Vec3::new(1.0, 0.0, 0.0),
                    system: Some(CsId(5)),
                },
            },
        };
        let again = LoadEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(again.choice, LoadChoice::ForcePerArea);
        assert_eq!(again.value, "1 + z/100");
        assert_eq!(again.system, Some(CsId(4)));
        assert_eq!(again.direction, Direction::Components);
        assert_eq!(again.direction_system, Some(CsId(5)));
        assert_eq!(again.components[0], "1");
        // OK gives the same load back (an update of the same one).
        let Some(Command::UpdateLoad { kind, .. }) = again.command(doc.project(), &study).unwrap()
        else {
            panic!("no update");
        };
        assert_eq!(kind, load.kind);
    }

    #[test]
    fn only_pressure_and_force_per_area_take_a_formula() {
        assert!(!LoadChoice::Force.takes_formula());
        assert!(LoadChoice::Pressure.takes_formula());
        assert!(LoadChoice::ForcePerArea.takes_formula());
        assert_eq!(LoadChoice::ForcePerArea.title(), "Force per area");
    }
}
