//! The Remote load / mass editor (`docs/UI.md`, "M6 — full static feature set"). 3D only.
//! A point in space (typed), a force, a moment and an optional mass, joined to the picked
//! faces by a **Rigid** (default) or **Flexible** connection. OK adds the load (`AddLoad`)
//! or updates the one being edited (`UpdateLoad`); each OK is one undo step.
//!
//! Values are typed in display units. Force goes to N, moment to N·mm, length to mm and
//! mass to tonnes (the display mass is kg, or lb in inch units).

use std::collections::BTreeSet;

use egui::{RichText, TextEdit, Ui};
use simplesim_core::{
    Command, FaceGroupId, FaceId, Load, LoadId, LoadKind, PartId, Project, Quantity,
    RemoteConnection, Study, Target, Vec3,
};

use super::face_group;
use super::fixture_kinds::tidy;
use super::frame_picks::{OnBeams, without_part};
use super::{Click, HelpArea, Verdict, header, load_names, next_name, value_of};

/// The note under the connection choice.
pub const CONNECTION_NOTE: &str = "Rigid: the picked faces move together with the point and \
     cannot bend. Flexible: the faces may bend; the load is shared out over them so that it \
     adds up to the same force and moment about the point.";

/// The state of the Remote load editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEditor {
    /// The load being edited, or `None` for a new one.
    pub edit: Option<LoadId>,
    /// The part whose faces are picked.
    pub part: Option<PartId>,
    /// The name.
    pub name: String,
    /// The picked faces.
    pub faces: BTreeSet<FaceId>,
    /// A face group to use instead of the picked faces, if chosen.
    pub group: Option<FaceGroupId>,
    /// The point, typed in display length units.
    pub point: [String; 3],
    /// The force, typed in display force units.
    pub force: [String; 3],
    /// The moment, typed in display moment units.
    pub moment: [String; 3],
    /// The point mass, typed in display mass units (kg or lb). Empty for none.
    pub mass: String,
    /// How the point is joined to the faces.
    pub connection: RemoteConnection,
}

fn empty3() -> [String; 3] {
    [String::new(), String::new(), String::new()]
}

impl RemoteEditor {
    /// A new editor on the study's part, with the next free default name.
    pub fn new(project: &Project, study: &Study) -> Self {
        let taken = load_names(project);
        Self {
            edit: None,
            part: study.part,
            name: next_name("Remote load", taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
            group: None,
            point: ["0".into(), "0".into(), "0".into()],
            force: empty3(),
            moment: empty3(),
            mass: String::new(),
            connection: RemoteConnection::Rigid,
        }
    }

    /// The editor for an existing remote load on faces or a face group. `None` for other
    /// loads.
    pub fn edit(project: &Project, load: &Load) -> Option<Self> {
        let LoadKind::Remote {
            point,
            force,
            moment,
            mass,
            connection,
        } = &load.kind
        else {
            return None;
        };
        let (part, faces, group) = match &load.target {
            Target::Faces { part, faces } => (*part, faces.iter().copied().collect(), None),
            Target::FaceGroup { group } => {
                let g = project.face_group(*group)?;
                (g.part, BTreeSet::new(), Some(*group))
            }
            _ => return None,
        };
        let u = project.display_units;
        let three = |v: &Vec3, q: Quantity| {
            [
                tidy(u.to_display(q, v.x)),
                tidy(u.to_display(q, v.y)),
                tidy(u.to_display(q, v.z)),
            ]
        };
        Some(Self {
            edit: Some(load.id),
            part: Some(part),
            name: load.name.clone(),
            faces,
            group,
            point: three(point, Quantity::Length),
            force: three(force, Quantity::Force),
            moment: three(moment, Quantity::Moment),
            mass: mass.map_or_else(String::new, |m| tidy(u.to_display(Quantity::Mass, m))),
            connection: *connection,
        })
    }

    /// Reads three typed numbers (empty = 0) and converts them to internal units.
    fn vector(
        texts: &[String; 3],
        what: &str,
        convert: impl Fn(f64) -> f64,
    ) -> Result<Vec3, String> {
        let mut out = [0.0; 3];
        for (slot, text) in out.iter_mut().zip(texts) {
            *slot = if text.trim().is_empty() {
                0.0
            } else {
                convert(
                    value_of(text)
                        .ok_or_else(|| format!("'{}' is not a number ({what}).", text.trim()))?,
                )
            };
        }
        Ok(Vec3::new(out[0], out[1], out[2]))
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        if study.dimension.is_2d() {
            return Err("A remote load is for 3D studies only.".into());
        }
        let part = self
            .part
            .ok_or_else(|| without_part(project, study, OnBeams::Nothing))?;
        let target = face_group::target_of(project, part, &self.faces, self.group)?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        let u = project.display_units;
        let point = Self::vector(&self.point, "point", |v| {
            u.from_display(Quantity::Length, v)
        })?;
        let force = Self::vector(&self.force, "force", |v| u.from_display(Quantity::Force, v))?;
        let moment = Self::vector(&self.moment, "moment", |v| {
            u.from_display(Quantity::Moment, v)
        })?;
        let mass = if self.mass.trim().is_empty() {
            None
        } else {
            let shown = value_of(&self.mass)
                .ok_or_else(|| format!("'{}' is not a number (mass).", self.mass.trim()))?;
            if shown <= 0.0 {
                return Err(format!(
                    "The mass must be above zero ({}). Leave it empty for no mass.",
                    u.unit_label(Quantity::Mass)
                ));
            }
            Some(u.from_display(Quantity::Mass, shown))
        };
        let zero = |v: &Vec3| v.x == 0.0 && v.y == 0.0 && v.z == 0.0;
        if zero(&force) && zero(&moment) && mass.is_none() {
            return Err("Enter a force, a moment or a mass.".into());
        }
        let kind = LoadKind::Remote {
            point,
            force,
            moment,
            mass,
            connection: self.connection,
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

/// Draws the editor: OK / Cancel, the name, the values, the connection, the faces.
pub fn draw(editor: &mut RemoteEditor, project: &Project, ui: &mut Ui, verdict: &Verdict) -> Click {
    let click = header(ui, "Remote load / mass", verdict, HelpArea::Loads);
    let u = project.display_units;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    ui.label(RichText::new("Point the load acts at").strong());
    triple(
        ui,
        "Point",
        &mut editor.point,
        u.unit_label(Quantity::Length),
    );
    ui.label(RichText::new("Force").strong());
    triple(
        ui,
        "Force",
        &mut editor.force,
        u.unit_label(Quantity::Force),
    );
    ui.label(RichText::new("Moment").strong());
    triple(
        ui,
        "Moment",
        &mut editor.moment,
        u.unit_label(Quantity::Moment),
    );
    ui.horizontal(|ui| {
        ui.label(format!("Mass ({}), optional", u.unit_label(Quantity::Mass)));
        ui.add(TextEdit::singleline(&mut editor.mass).desired_width(80.0));
    });
    ui.add_space(4.0);
    ui.label(RichText::new("Connection to the faces").strong());
    ui.radio_value(&mut editor.connection, RemoteConnection::Rigid, "Rigid");
    ui.radio_value(
        &mut editor.connection,
        RemoteConnection::Flexible,
        "Flexible",
    );
    ui.label(RichText::new(CONNECTION_NOTE).weak());
    face_group::target_choice(
        project,
        editor.part,
        &mut editor.faces,
        &mut editor.group,
        ui,
    );
    click
}

fn triple(ui: &mut Ui, what: &str, texts: &mut [String; 3], unit: &str) {
    for (text, axis) in texts.iter_mut().zip(["X", "Y", "Z"]) {
        ui.horizontal(|ui| {
            ui.label(format!("{what} {axis} ({unit})"));
            ui.add(TextEdit::singleline(text).desired_width(100.0));
        });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{DisplayUnits, Face, FaceKind};

    fn face(id: u32) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: Some(Vec3::new(0.0, 0.0, 1.0)),
            axis: None,
            radius: None,
            fingerprint: format!("face {id}"),
        }
    }

    fn doc_with_part() -> Document {
        let mut doc = Document::new();
        crate::import::add_part(&mut doc, "b.step", b"x".to_vec(), vec![face(1), face(2)]).unwrap();
        doc
    }

    fn editor(doc: &Document) -> RemoteEditor {
        RemoteEditor::new(doc.project(), doc.active_study().unwrap())
    }

    fn apply(doc: &mut Document, e: &RemoteEditor) {
        let study = doc.active_study().unwrap().clone();
        let command = e.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
    }

    #[test]
    fn a_remote_load_is_rigid_by_default_and_undoes_in_one_step() {
        let mut doc = doc_with_part();
        let before = doc.project().clone();
        let mut e = editor(&doc);
        assert_eq!(e.name, "Remote load 1");
        assert_eq!(e.connection, RemoteConnection::Rigid);
        e.faces.insert(FaceId(1));
        e.point = ["10".into(), "20".into(), "30".into()];
        e.force = ["".into(), "".into(), "-100".into()];
        apply(&mut doc, &e);
        let LoadKind::Remote {
            point,
            force,
            moment,
            mass,
            connection,
        } = doc.project().load_cells[0].loads[0].kind
        else {
            panic!("not a remote load");
        };
        assert_eq!(point, Vec3::new(10.0, 20.0, 30.0));
        assert_eq!(force, Vec3::new(0.0, 0.0, -100.0));
        assert_eq!(moment, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(mass, None);
        assert_eq!(connection, RemoteConnection::Rigid);
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn units_convert_at_the_edge_and_round_trip() {
        let mut doc = doc_with_part();
        doc.apply(Command::SetDisplayUnits {
            units: DisplayUnits::Ips,
        })
        .unwrap();
        let mut e = editor(&doc);
        e.faces.insert(FaceId(1));
        e.point = ["1".into(), "0".into(), "0".into()];
        e.force = ["10".into(), "".into(), "".into()];
        e.mass = "2".into();
        e.connection = RemoteConnection::Flexible;
        apply(&mut doc, &e);
        let load = doc.project().load_cells[0].loads[0].clone();
        let LoadKind::Remote {
            point,
            force,
            mass,
            connection,
            ..
        } = load.kind
        else {
            panic!("not a remote load");
        };
        // 1 in = 25.4 mm; 10 lbf = 44.482216152605 N; 2 lb = 2 x 0.45359237e-3 t.
        assert!((point.x - 25.4).abs() < 1e-9);
        assert!((force.x - 44.482216152605).abs() < 1e-9);
        assert!((mass.unwrap() - 0.00090718474).abs() < 1e-12, "{mass:?}");
        assert_eq!(connection, RemoteConnection::Flexible);
        let again = RemoteEditor::edit(doc.project(), &load).unwrap();
        assert_eq!(value_of(&again.force[0]), Some(10.0));
        assert_eq!(value_of(&again.mass), Some(2.0));
        assert_eq!(again.connection, RemoteConnection::Flexible);
    }

    #[test]
    fn nothing_to_apply_is_refused_in_plain_english() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut e = editor(&doc);
        assert!(e.command(doc.project(), study).is_err()); // no faces
        e.faces.insert(FaceId(1));
        assert!(
            e.command(doc.project(), study)
                .unwrap_err()
                .contains("force, a moment or a mass")
        );
        e.mass = "0".into();
        assert!(
            e.command(doc.project(), study)
                .unwrap_err()
                .contains("above zero")
        );
        e.mass = "abc".into();
        assert!(
            e.command(doc.project(), study)
                .unwrap_err()
                .contains("not a number")
        );
        e.mass = "3".into();
        assert!(e.command(doc.project(), study).is_ok());
    }
}
