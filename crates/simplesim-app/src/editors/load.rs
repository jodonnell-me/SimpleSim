//! The Force and Pressure editors: pick faces, type a value, then OK adds a load to the
//! study (`AddLoad`) or updates the load being edited (`UpdateLoad`).
//!
//! Values are typed in the project's display units and converted to mm, N, MPa on the
//! way into the command.

use std::collections::BTreeSet;

use egui::Ui;
use simplesim_core::{
    Command, CsId, FaceGroupId, FaceId, ForceDirection, ForceDistribution, Load, LoadId, LoadKind,
    PartId, Project, Quantity, Study, Target, Vec3,
};

use super::face_group;
use super::{Click, HelpArea, Verdict, header, input_text, load_names, next_name, value_of};
use crate::settings::UiMode;

/// Which load the editor makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadChoice {
    /// A force.
    Force,
    /// A pressure.
    Pressure,
}

/// How a force points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Along the face normal (one value).
    Normal,
    /// Along X, Y and Z, typed as three components.
    Components,
}

/// The state of the Force or Pressure editor.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// The coordinate system the X, Y, Z components follow (`None` = the global axes).
    /// Advanced mode only; the drop-down is hidden in Simple mode.
    pub system: Option<CsId>,
}

impl LoadEditor {
    /// A new load of the given kind on the study's part, with the next free default name.
    pub fn new(project: &Project, study: &Study, choice: LoadChoice) -> Self {
        let base = match choice {
            LoadChoice::Force => "Force",
            LoadChoice::Pressure => "Pressure",
        };
        let taken = load_names(project);
        Self {
            edit: None,
            part: study.part,
            name: next_name(base, taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
            choice,
            direction: Direction::Normal,
            value: String::new(),
            components: [String::new(), String::new(), String::new()],
            distribution: ForceDistribution::Total,
            group: None,
            system: None,
        }
    }

    /// The editor for an existing load. `None` if the load is not a force or pressure on
    /// faces (those are edited in a later version).
    pub fn edit(project: &Project, _study: &Study, load: &Load) -> Option<Self> {
        let (part, faces, group) = match &load.target {
            Target::Faces { part, faces } => (*part, faces.iter().copied().collect(), None),
            Target::FaceGroup { group } => {
                let g = project.face_group(*group)?;
                (g.part, BTreeSet::new(), Some(*group))
            }
            _ => return None,
        };
        let units = project.display_units;
        let mut editor = Self {
            edit: Some(load.id),
            part: Some(part),
            name: load.name.clone(),
            faces,
            choice: LoadChoice::Force,
            direction: Direction::Normal,
            value: String::new(),
            components: [String::new(), String::new(), String::new()],
            distribution: ForceDistribution::Total,
            group,
            system: None,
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
                        editor.system = *system;
                        editor.components = [
                            input_text(units.to_display(Quantity::Force, force.x)),
                            input_text(units.to_display(Quantity::Force, force.y)),
                            input_text(units.to_display(Quantity::Force, force.z)),
                        ];
                    }
                }
            }
            // A pressure by equation has no editor yet (issue #304).
            LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(value),
            } => {
                editor.choice = LoadChoice::Pressure;
                editor.value = input_text(units.to_display(Quantity::Stress, *value));
            }
            _ => return None,
        }
        Some(editor)
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let part = self.part.ok_or_else(|| "Import a part first.".to_owned())?;
        let target = face_group::target_of(project, part, &self.faces, self.group)?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        let units = project.display_units;
        let kind = match self.choice {
            LoadChoice::Pressure => {
                let shown = value_of(&self.value).filter(|v| *v != 0.0).ok_or_else(|| {
                    format!(
                        "Enter a pressure in {} that is not zero.",
                        units.unit_label(Quantity::Stress)
                    )
                })?;
                LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(
                        units.from_display(Quantity::Stress, shown),
                    ),
                }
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
                            system: self.system,
                        }
                    }
                };
                LoadKind::Force {
                    direction,
                    distribution: self.distribution,
                }
            }
        };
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
    let title = match editor.choice {
        LoadChoice::Force => "Force",
        LoadChoice::Pressure => "Pressure",
    };
    let click = header(ui, title, verdict, HelpArea::Loads);
    let units = project.display_units;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.radio_value(&mut editor.choice, LoadChoice::Force, "Force");
        ui.radio_value(&mut editor.choice, LoadChoice::Pressure, "Pressure");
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
                        &mut editor.system,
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
            ui.radio_value(
                &mut editor.distribution,
                ForceDistribution::Total,
                "Total, shared by the faces",
            );
            ui.radio_value(
                &mut editor.distribution,
                ForceDistribution::PerFace,
                "Per face, each face gets this",
            );
        }
        LoadChoice::Pressure => {
            ui.add_space(4.0);
            value_row(
                ui,
                &format!("Pressure ({})", units.unit_label(Quantity::Stress)),
                &mut editor.value,
            );
            ui.label("Positive pushes into the face.");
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
    use simplesim_core::{Face, FaceKind};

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
        editor.system = Some(system);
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
        assert_eq!(again.system, Some(system));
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
}
