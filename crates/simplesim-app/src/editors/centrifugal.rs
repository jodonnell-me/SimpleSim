//! The Centrifugal load editor (`docs/UI.md`, "0.9.2 — owner decisions 2026-12-20", part
//! 2): the whole part spins about an axis, and each part's density gives the body force,
//! like gravity. Type the speed in rpm (the same speed in rad/s is shown beside the box,
//! read-only) and choose the axis: pick a round face or a round edge (its axis), or press
//! X, Y or Z for a global axis through the origin. The angular acceleration (rad/s²,
//! speeding up or slowing down) is Advanced mode only. 3D only.
//!
//! OK adds the load (`AddLoad` on [`Target::Body`]) or updates the one being edited
//! (`UpdateLoad`), one undo step. A face or edge axis is stored as that face or edge, so
//! it follows the part when its CAD file is replaced.

use std::collections::BTreeSet;

use egui::{RichText, TextEdit, Ui};
use simplesim_core::coords::{edge_axis, face_axis, rpm_to_rad_per_s, spin_axis};
use simplesim_core::{
    Command, FaceId, Load, LoadId, LoadKind, PartAxis, PartEdgeId, PartId, Project, SpinAxis,
    Study, Target,
};

use super::fixture_kinds::tidy;
use super::part_edges;
use super::{Click, HelpArea, Verdict, header, load_names, next_name, value_of};
use crate::settings::UiMode;
use crate::summary::fmt_number;

/// Where the spin axis comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpinChoice {
    /// The axis of the picked round face or round edge.
    Picked,
    /// The global X axis through the origin.
    X,
    /// The global Y axis through the origin.
    Y,
    /// The global Z axis through the origin.
    Z,
}

impl SpinChoice {
    /// The global axis of X, Y or Z; `None` for [`Self::Picked`].
    pub fn global(self) -> Option<PartAxis> {
        match self {
            Self::Picked => None,
            Self::X => Some(PartAxis::X),
            Self::Y => Some(PartAxis::Y),
            Self::Z => Some(PartAxis::Z),
        }
    }
}

/// The note under the axis choice.
pub const AXIS_NOTE: &str = "Spinning is right-handed about the axis: a positive speed turns \
     counter-clockwise when you look at the axis from its tip. Use a negative speed to turn \
     the other way.";

/// The state of the Centrifugal load editor.
#[derive(Debug, Clone, PartialEq)]
pub struct CentrifugalEditor {
    /// The load being edited, or `None` for a new one.
    pub edit: Option<LoadId>,
    /// The part whose faces and edges are picked.
    pub part: Option<PartId>,
    /// The name, for example "Centrifugal 1".
    pub name: String,
    /// The speed typed by the user, in revolutions per minute.
    pub rpm: String,
    /// Where the axis comes from.
    pub axis: SpinChoice,
    /// The picked round face (for the axis).
    pub faces: BTreeSet<FaceId>,
    /// The picked round edge (for the axis).
    pub edges: BTreeSet<PartEdgeId>,
    /// "Reading the part's edges…" or why they cannot be picked, set each frame.
    pub edges_note: Option<String>,
    /// The angular acceleration typed by the user, in rad/s² (Advanced mode).
    pub acceleration: String,
    /// An axis this editor cannot show (the Z axis of a coordinate system, or a typed
    /// line), kept as stored until another axis is chosen.
    pub kept: Option<SpinAxis>,
}

impl CentrifugalEditor {
    /// A new editor on the study's part, with the next free default name, spinning about
    /// the picked face (nothing picked yet).
    pub fn new(project: &Project, study: &Study) -> Self {
        let taken = load_names(project);
        Self {
            edit: None,
            part: study.part,
            name: next_name("Centrifugal", taken.iter().map(String::as_str)),
            rpm: String::new(),
            axis: SpinChoice::Picked,
            faces: BTreeSet::new(),
            edges: BTreeSet::new(),
            edges_note: None,
            acceleration: String::new(),
            kept: None,
        }
    }

    /// The editor for an existing centrifugal load; `None` for other loads.
    pub fn edit(_project: &Project, study: &Study, load: &Load) -> Option<Self> {
        let LoadKind::Centrifugal {
            rpm,
            axis,
            angular_acceleration,
        } = &load.kind
        else {
            return None;
        };
        let mut editor = Self {
            edit: Some(load.id),
            part: study.part,
            name: load.name.clone(),
            rpm: tidy(*rpm),
            axis: SpinChoice::Picked,
            faces: BTreeSet::new(),
            edges: BTreeSet::new(),
            edges_note: None,
            acceleration: if *angular_acceleration == 0.0 {
                String::new()
            } else {
                tidy(*angular_acceleration)
            },
            kept: None,
        };
        match axis {
            SpinAxis::Face { part, face } => {
                editor.part = Some(*part);
                editor.faces.insert(*face);
            }
            SpinAxis::Edge { part, edge } => {
                editor.part = Some(*part);
                editor.edges.insert(*edge);
            }
            SpinAxis::Global { axis } => {
                editor.axis = match axis {
                    PartAxis::X => SpinChoice::X,
                    PartAxis::Y => SpinChoice::Y,
                    PartAxis::Z => SpinChoice::Z,
                };
            }
            other @ (SpinAxis::System { .. } | SpinAxis::Line { .. }) => {
                editor.kept = Some(other.clone());
            }
        }
        Some(editor)
    }

    /// The face picks, for the editors that pick faces. Only the face-or-edge choice picks.
    pub fn picks(&self) -> Option<&BTreeSet<FaceId>> {
        (self.axis == SpinChoice::Picked).then_some(&self.faces)
    }

    /// The face picks, mutably (see [`Self::picks`]).
    pub fn picks_mut(&mut self) -> Option<&mut BTreeSet<FaceId>> {
        (self.axis == SpinChoice::Picked).then_some(&mut self.faces)
    }

    /// True when this editor may pick round edges (it does with the face-or-edge choice).
    pub fn picks_edges(&self) -> bool {
        self.axis == SpinChoice::Picked
    }

    /// The speed in rad/s of the typed rpm, if it is a number.
    pub fn rad_per_s(&self) -> Option<f64> {
        value_of(&self.rpm).map(rpm_to_rad_per_s)
    }

    /// The axis the choices make, or the plain reason there is none yet.
    pub fn spin_axis(&self, project: &Project, part: PartId) -> Result<SpinAxis, String> {
        if let Some(global) = self.axis.global() {
            return Ok(SpinAxis::Global { axis: global });
        }
        let picked = self.faces.len() + self.edges.len();
        if picked == 0 {
            if let Some(kept) = &self.kept {
                return Ok(kept.clone());
            }
            return Err(
                "Pick a round face or a round edge in the 3D view for the axis, or choose \
                 X, Y or Z."
                    .into(),
            );
        }
        if picked > 1 {
            return Err("Pick only one round face or round edge: it gives the axis.".into());
        }
        let shown = project
            .part(part)
            .ok_or_else(|| "Import a part first.".to_owned())?;
        if let Some(face) = self.faces.iter().next() {
            let f = shown
                .faces
                .iter()
                .find(|f| f.id == *face)
                .ok_or_else(|| "The picked face is not on this part.".to_owned())?;
            face_axis(f).map_err(|why| format!("Face {} has no axis. {why}", face.0))?;
            return Ok(SpinAxis::Face { part, face: *face });
        }
        let Some(edge) = self.edges.iter().next() else {
            return Err("Pick a round face or a round edge.".into());
        };
        let e = shown.edge(*edge).ok_or_else(|| {
            "The part's edges are not known. Replace the part with its CAD file first.".to_owned()
        })?;
        edge_axis(e).map_err(|why| format!("Edge {} has no axis. {why}", edge.0))?;
        Ok(SpinAxis::Edge { part, edge: *edge })
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let part = self.part.ok_or_else(|| "Import a part first.".to_owned())?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        let acceleration = if self.acceleration.trim().is_empty() {
            0.0
        } else {
            value_of(&self.acceleration).ok_or_else(|| {
                format!(
                    "'{}' is not a number. Type the angular acceleration in rad/s².",
                    self.acceleration.trim()
                )
            })?
        };
        let rpm = value_of(&self.rpm).ok_or_else(|| {
            "Type the speed in rpm (revolutions per minute), for example 3000.".to_owned()
        })?;
        if rpm == 0.0 && acceleration == 0.0 {
            return Err("Enter a speed above zero (rpm), or an angular acceleration.".into());
        }
        let axis = self.spin_axis(project, part)?;
        spin_axis(project, &axis).map_err(|why| format!("The spin axis is not right. {why}"))?;
        let kind = LoadKind::Centrifugal {
            rpm,
            axis,
            angular_acceleration: acceleration,
        };
        let name = name.to_owned();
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

/// Draws the editor: the OK / Cancel row, the name, the speed, the axis and (Advanced) the
/// angular acceleration.
pub fn draw(
    editor: &mut CentrifugalEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Centrifugal load", verdict, HelpArea::Loads);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    ui.label(
        RichText::new("The whole part spins. Its weight (density) gives the outward force.").weak(),
    );
    ui.horizontal(|ui| {
        ui.label("Speed (rpm)");
        let response = ui.add(TextEdit::singleline(&mut editor.rpm).desired_width(90.0));
        crate::ui_help::meta(ui, response, crate::ui_help::more::ids::EDITOR_RPM);
        // The same speed in rad/s, read-only.
        let shown = editor.rad_per_s().map_or_else(
            || "= – rad/s".to_owned(),
            |w| format!("= {} rad/s", fmt_number(w)),
        );
        ui.label(RichText::new(shown).weak());
    });
    ui.add_space(4.0);
    ui.label("Axis");
    let mut changed = false;
    ui.horizontal(|ui| {
        for (choice, label) in [
            (SpinChoice::Picked, "Round face or edge"),
            (SpinChoice::X, "X"),
            (SpinChoice::Y, "Y"),
            (SpinChoice::Z, "Z"),
        ] {
            let r = ui.radio_value(&mut editor.axis, choice, label);
            changed |= r.changed();
            crate::ui_help::meta(ui, r, crate::ui_help::more::ids::EDITOR_SPIN_AXIS);
        }
    });
    if changed {
        // A chosen axis replaces the one the editor kept as stored.
        editor.kept = None;
    }
    if editor.axis == SpinChoice::Picked {
        ui.label(
            RichText::new("Click a round face or a round edge in the 3D view. Its axis is used.")
                .weak(),
        );
        if let Some(kept) = &editor.kept
            && editor.faces.is_empty()
            && editor.edges.is_empty()
        {
            let what = match kept {
                SpinAxis::System { system } => project
                    .coordinate_system(*system)
                    .map_or_else(|| "a coordinate system".to_owned(), |c| c.name.clone()),
                _ => "a typed line".to_owned(),
            };
            ui.label(format!(
                "Spinning about the axis of {what} (kept as it is)."
            ));
        }
    } else {
        ui.label(RichText::new("A global axis through the origin (0, 0, 0).").weak());
    }
    ui.label(RichText::new(AXIS_NOTE).weak());
    if mode == UiMode::Advanced {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Angular acceleration (rad/s²)");
            let response =
                ui.add(TextEdit::singleline(&mut editor.acceleration).desired_width(70.0));
            crate::ui_help::meta(
                ui,
                response,
                crate::ui_help::more::ids::EDITOR_ANGULAR_ACCEL,
            );
        });
        ui.label(
            RichText::new(
                "Speeding up (positive) or slowing down (negative) in the turning direction. \
                 Leave empty for a steady speed.",
            )
            .weak(),
        );
    } else if !editor.acceleration.trim().is_empty() {
        ui.label(
            RichText::new(format!(
                "Angular acceleration: {} rad/s² (change it in Advanced mode).",
                editor.acceleration.trim()
            ))
            .weak(),
        );
    }
    if editor.axis == SpinChoice::Picked {
        super::face_box(project, editor.part, &mut editor.faces, ui);
        part_edges::draw_picked(ui, &mut editor.edges, editor.edges_note.as_deref());
    }
    click
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{Axis, Face, FaceKind, Vec3};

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

    fn doc() -> Document {
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "rotor.step",
            b"x".to_vec(),
            vec![face(1, false), face(2, true)],
        )
        .unwrap();
        doc
    }

    fn editor(doc: &Document) -> CentrifugalEditor {
        CentrifugalEditor::new(doc.project(), doc.active_study().unwrap())
    }

    fn apply(doc: &mut Document, e: &CentrifugalEditor) {
        let study = doc.active_study().unwrap().clone();
        let command = e.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
    }

    #[test]
    fn rad_per_s_is_shown_beside_the_rpm() {
        let doc = doc();
        let mut e = editor(&doc);
        assert_eq!(e.rad_per_s(), None);
        e.rpm = "60".into();
        assert!((e.rad_per_s().unwrap() - std::f64::consts::TAU).abs() < 1e-12);
    }

    #[test]
    fn a_global_axis_needs_only_a_speed() {
        let mut doc = doc();
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        assert_eq!(e.name, "Centrifugal 1");
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .contains("rpm")
        );
        e.rpm = "3000".into();
        // Nothing picked and no X, Y or Z: a plain message.
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .starts_with("Pick a round face")
        );
        e.axis = SpinChoice::Z;
        apply(&mut doc, &e);
        let load = &doc.project().load_cells[0].loads[0];
        assert_eq!(load.target, Target::Body);
        assert_eq!(
            load.kind,
            LoadKind::Centrifugal {
                rpm: 3000.0,
                axis: SpinAxis::Global { axis: PartAxis::Z },
                angular_acceleration: 0.0,
            }
        );
    }

    #[test]
    fn the_axis_comes_from_a_round_face_and_a_flat_face_is_refused() {
        let mut doc = doc();
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        e.rpm = "100".into();
        e.faces.insert(FaceId(1));
        let err = e.command(doc.project(), &study).unwrap_err();
        assert!(err.contains("Face 1 has no axis"), "{err}");
        e.faces.clear();
        e.faces.insert(FaceId(2));
        e.faces.insert(FaceId(1));
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .contains("only one")
        );
        e.faces.remove(&FaceId(1));
        apply(&mut doc, &e);
        let part = doc.project().parts[0].id;
        let LoadKind::Centrifugal { axis, .. } = &doc.project().load_cells[0].loads[0].kind else {
            panic!("not centrifugal");
        };
        assert_eq!(
            axis,
            &SpinAxis::Face {
                part,
                face: FaceId(2)
            }
        );
        // The stored axis resolves to the face's axis.
        assert_eq!(
            spin_axis(doc.project(), axis).unwrap().direction,
            Vec3::new(0.0, 1.0, 0.0)
        );
    }

    #[test]
    fn a_speed_of_zero_needs_an_angular_acceleration() {
        let doc = doc();
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        e.axis = SpinChoice::X;
        e.rpm = "0".into();
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .contains("above zero")
        );
        e.acceleration = "5".into();
        assert!(e.command(doc.project(), &study).unwrap().is_some());
        e.acceleration = "fast".into();
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .contains("rad/s²")
        );
    }

    #[test]
    fn editing_gives_back_the_axis_and_the_acceleration() {
        let mut doc = doc();
        let mut e = editor(&doc);
        e.rpm = "-120".into();
        e.axis = SpinChoice::Y;
        e.acceleration = "2.5".into();
        apply(&mut doc, &e);
        let load = doc.project().load_cells[0].loads[0].clone();
        let study = doc.active_study().unwrap().clone();
        let again = CentrifugalEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(again.rpm, "-120");
        assert_eq!(again.axis, SpinChoice::Y);
        assert_eq!(again.acceleration, "2.5");
        // Changing it updates the same load: one undo step each.
        let mut again = again;
        again.rpm = "200".into();
        apply(&mut doc, &again);
        assert_eq!(doc.project().load_cells[0].loads.len(), 1);
    }

    #[test]
    fn an_axis_of_a_coordinate_system_is_kept_as_stored() {
        let doc = doc();
        let study = doc.active_study().unwrap().clone();
        let load = Load {
            id: LoadId(900),
            name: "Spin".into(),
            suppressed: false,
            target: Target::Body,
            kind: LoadKind::Centrifugal {
                rpm: 10.0,
                axis: SpinAxis::Line {
                    axis: Axis {
                        origin: Vec3::new(1.0, 2.0, 3.0),
                        direction: Vec3::new(0.0, 0.0, 1.0),
                    },
                },
                angular_acceleration: 0.0,
            },
        };
        let e = CentrifugalEditor::edit(doc.project(), &study, &load).unwrap();
        assert!(e.kept.is_some());
        let Some(Command::UpdateLoad { kind, .. }) = e.command(doc.project(), &study).unwrap()
        else {
            panic!("no update");
        };
        assert!(matches!(
            kind,
            LoadKind::Centrifugal {
                axis: SpinAxis::Line { .. },
                ..
            }
        ));
    }

    #[test]
    fn only_the_face_or_edge_choice_picks() {
        let doc = doc();
        let mut e = editor(&doc);
        assert!(e.picks().is_some() && e.picks_edges());
        e.axis = SpinChoice::X;
        assert!(e.picks().is_none() && !e.picks_edges());
    }
}
