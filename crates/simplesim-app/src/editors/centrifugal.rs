//! The Centrifugal load editor (`docs/UI.md`, "0.9.2 — owner decisions 2026-12-20", part
//! 2): the whole part spins about an axis, and each part's density gives the body force,
//! like gravity. Type the speed in rpm (the same speed in rad/s is shown beside the box,
//! read-only) and choose the axis: pick a round face or a round edge (its axis), or press
//! X, Y or Z for a global axis through the origin. The angular acceleration (rad/s²,
//! speeding up or slowing down) is Advanced mode only.
//!
//! In a **2D study** there is no axis to pick (the solver accepts only these two):
//! axisymmetric studies spin about the symmetry axis and take no angular acceleration;
//! plane stress and plane strain studies spin about an axis square to the plane of the 2D
//! shape, through a point the person types (the middle of the shape at first).
//!
//! OK adds the load (`AddLoad` on [`Target::Body`]) or updates the one being edited
//! (`UpdateLoad`), one undo step. A face or edge axis is stored as that face or edge, so
//! it follows the part when its CAD file is replaced.

use std::collections::BTreeSet;

use egui::{RichText, TextEdit, Ui};
use simplesim_core::coords::{edge_axis, face_axis, rpm_to_rad_per_s, spin_axis};
use simplesim_core::{
    Axis, Command, Dimension, FaceId, Load, LoadId, LoadKind, PartAxis, PartEdgeId, PartId,
    Project, Quantity, Section, SectionId, SpinAxis, Study, Target, Vec3,
};

use super::fixture_kinds::tidy;
use super::part_edges;
use super::{Click, HelpArea, Verdict, header, load_names, next_name, value_of};
use crate::settings::UiMode;
use crate::summary::fmt_number;
use simplesim_core::CsId;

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
    /// The Z axis of a coordinate system (Advanced mode).
    System,
}

impl SpinChoice {
    /// The global axis of X, Y or Z; `None` for [`Self::Picked`].
    pub fn global(self) -> Option<PartAxis> {
        match self {
            Self::Picked | Self::System => None,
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
    /// The study's dimension: a 2D study has no axis to pick.
    pub dimension: Dimension,
    /// The 2D shape (2D studies).
    pub section: Option<SectionId>,
    /// A point on the axis of a plane study, typed in display length units (X, Y, Z).
    pub point: [String; 3],
    /// The coordinate system whose Z axis is the spin axis, for [`SpinChoice::System`].
    pub system: Option<CsId>,
}

impl CentrifugalEditor {
    /// A new editor on the study's part, with the next free default name, spinning about
    /// the picked face (nothing picked yet).
    pub fn new(project: &Project, study: &Study) -> Self {
        let taken = load_names(project);
        let point = study
            .section
            .and_then(|s| project.section(s))
            .and_then(shape_middle)
            .map_or(["0".into(), "0".into(), "0".into()], |m| {
                let units = project.display_units;
                m.to_array()
                    .map(|c| tidy(units.to_display(Quantity::Length, c)))
            });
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
            dimension: study.dimension,
            section: study.section,
            point,
            system: None,
        }
    }

    /// The editor for an existing centrifugal load; `None` for other loads.
    pub fn edit(project: &Project, study: &Study, load: &Load) -> Option<Self> {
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
            dimension: study.dimension,
            section: study.section,
            point: Self::new(project, study).point,
            system: None,
        };
        if study.dimension.is_2d() {
            // The axis is made again from the 2D shape; a stored line gives the point.
            if let SpinAxis::Line { axis } = axis {
                let units = project.display_units;
                editor.point = axis
                    .origin
                    .to_array()
                    .map(|c| tidy(units.to_display(Quantity::Length, c)));
            }
            return Some(editor);
        }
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
            SpinAxis::System { system } => {
                editor.axis = SpinChoice::System;
                editor.system = Some(*system);
            }
            other @ SpinAxis::Line { .. } => {
                editor.kept = Some(other.clone());
            }
        }
        Some(editor)
    }

    /// The face picks, for the editors that pick faces. Only the face-or-edge choice picks.
    pub fn picks(&self) -> Option<&BTreeSet<FaceId>> {
        (!self.dimension.is_2d() && self.axis == SpinChoice::Picked).then_some(&self.faces)
    }

    /// The face picks, mutably (see [`Self::picks`]).
    pub fn picks_mut(&mut self) -> Option<&mut BTreeSet<FaceId>> {
        (!self.dimension.is_2d() && self.axis == SpinChoice::Picked).then_some(&mut self.faces)
    }

    /// True when this editor may pick round edges (it does with the face-or-edge choice).
    pub fn picks_edges(&self) -> bool {
        !self.dimension.is_2d() && self.axis == SpinChoice::Picked
    }

    /// True in an axisymmetric study: the axis is the symmetry axis and the spin cannot
    /// speed up or slow down.
    pub fn is_axisymmetric(&self) -> bool {
        matches!(self.dimension, Dimension::Axisymmetric)
    }

    /// The axis of a 2D study: the symmetry axis, or a line square to the plane through
    /// the typed point.
    fn axis_2d(&self, project: &Project) -> Result<SpinAxis, String> {
        let section = self
            .section
            .and_then(|s| project.section(s))
            .ok_or_else(|| "Pick the 2D shape for this study first.".to_owned())?;
        if self.is_axisymmetric() {
            let axis = section
                .axis
                .ok_or_else(|| "The 2D shape has no symmetry axis.".to_owned())?;
            return Ok(SpinAxis::Line { axis });
        }
        let units = project.display_units;
        let mut origin = [0.0; 3];
        for (slot, text) in origin.iter_mut().zip(&self.point) {
            let shown = if text.trim().is_empty() {
                0.0
            } else {
                value_of(text).ok_or_else(|| format!("'{}' is not a number.", text.trim()))?
            };
            *slot = units.from_display(Quantity::Length, shown);
        }
        let (u, v) = (section.axes.u, section.axes.v);
        let direction = u
            .cross(v)
            .normalized()
            .ok_or_else(|| "The 2D shape has no plane to spin in.".to_owned())?;
        Ok(SpinAxis::Line {
            axis: Axis {
                origin: Vec3::new(origin[0], origin[1], origin[2]),
                direction,
            },
        })
    }

    /// The speed in rad/s of the typed rpm, if it is a number.
    pub fn rad_per_s(&self) -> Option<f64> {
        value_of(&self.rpm).map(rpm_to_rad_per_s)
    }

    /// The axis the choices make, or the plain reason there is none yet.
    pub fn spin_axis(&self, project: &Project, part: PartId) -> Result<SpinAxis, String> {
        if self.dimension.is_2d() {
            return self.axis_2d(project);
        }
        if let Some(global) = self.axis.global() {
            return Ok(SpinAxis::Global { axis: global });
        }
        if self.axis == SpinChoice::System {
            return self
                .system
                .map(|system| SpinAxis::System { system })
                .ok_or_else(|| {
                    "Choose the coordinate system whose Z axis is the spin axis.".to_owned()
                });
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
        let shown = project.part(part).ok_or_else(|| {
            "A face or an edge of a part gives this axis, and there is no part here. Choose X, Y \
             or Z."
                .to_owned()
        })?;
        if let Some(face) = self.faces.iter().next() {
            let f = shown
                .find_face(*face)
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
        // The whole model turns or falls: beams alone need no part (an id that no part
        // has then stands for "no faces").
        let beams = (!study.frames().is_empty()).then_some(PartId(0));
        let part = (self.part.or(beams)).ok_or_else(|| "Import a part first.".to_owned())?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        let acceleration = if self.is_axisymmetric() || self.acceleration.trim().is_empty() {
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

/// The axis lines of a 2D study.
fn draw_axis_2d(editor: &mut CentrifugalEditor, project: &Project, ui: &mut Ui) {
    if editor.is_axisymmetric() {
        ui.label("Spins about the symmetry axis.");
        ui.label(
            RichText::new(
                "In an axisymmetric study the part can only spin about its axis of symmetry, \
                 at a steady speed.",
            )
            .weak(),
        );
        return;
    }
    ui.label("Spins about an axis square to the 2D shape, through this point:");
    let unit = project.display_units.unit_label(Quantity::Length);
    for (text, name) in editor.point.iter_mut().zip(["X", "Y", "Z"]) {
        ui.horizontal(|ui| {
            ui.label(format!("{name} ({unit})"));
            ui.add(TextEdit::singleline(text).desired_width(90.0));
        });
    }
    ui.label(
        RichText::new(
            "It starts in the middle of the shape. Only the position in the plane of the \
             shape matters.",
        )
        .weak(),
    );
}

/// The middle of the box round a 2D shape's edge points (mm), to start the axis point at.
fn shape_middle(section: &Section) -> Option<Vec3> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for e in section.edges.iter() {
        for p in [e.start, e.end, e.midpoint] {
            for (k, c) in p.to_array().into_iter().enumerate() {
                lo[k] = lo[k].min(c);
                hi[k] = hi[k].max(c);
            }
        }
    }
    lo.iter().chain(&hi).all(|c| c.is_finite()).then(|| {
        Vec3::new(
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        )
    })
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
    if editor.dimension.is_2d() {
        draw_axis_2d(editor, project, ui);
    }
    if !editor.dimension.is_2d() {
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
            // The Z axis of a coordinate system: Advanced mode, once there is one.
            if super::coord_system::shows_choice(mode, project, editor.system) {
                let r = ui.radio_value(&mut editor.axis, SpinChoice::System, "Coordinate system");
                changed |= r.changed();
            }
        });
        if changed {
            // A chosen axis replaces the one the editor kept as stored.
            editor.kept = None;
        }
        if editor.axis == SpinChoice::Picked {
            ui.label(
                RichText::new(
                    "Click a round face or a round edge in the 3D view. Its axis is used.",
                )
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
        } else if editor.axis == SpinChoice::System {
            ui.horizontal(|ui| {
                ui.label("Spins about the Z axis of");
                egui::ComboBox::from_id_salt("spin_system")
                    .selected_text(match editor.system {
                        Some(_) => super::coord_system::choice_name(project, editor.system),
                        None => "Choose…".to_owned(),
                    })
                    .show_ui(ui, |ui| {
                        for (id, name) in super::coord_system::choices(project) {
                            if id.is_some() {
                                ui.selectable_value(&mut editor.system, id, name);
                            }
                        }
                    });
            });
        } else {
            ui.label(RichText::new("A global axis through the origin (0, 0, 0).").weak());
        }
    }
    ui.label(RichText::new(AXIS_NOTE).weak());
    if editor.is_axisymmetric() {
        // The solver refuses a speeding up or slowing down in an axisymmetric study.
    } else if mode == UiMode::Advanced {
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
    if editor.picks_edges() {
        super::face_box(project, editor.part, &mut editor.faces, ui);
        part_edges::draw_picked_titled(
            ui,
            &mut editor.edges,
            editor.edges_note.as_deref(),
            "Round edges",
        );
    }
    click
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{Axis, Dimension, Face, FaceKind, Vec3};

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
    fn the_z_axis_of_a_coordinate_system_can_be_the_spin_axis_and_reopens() {
        let mut doc = doc();
        doc.apply(Command::AddCoordinateSystem {
            name: "Shaft".into(),
            definition: simplesim_core::coords::CsDefinition::Typed {
                origin: Vec3::new(0.0, 0.0, 0.0),
                angles_deg: [90.0, 0.0, 0.0],
            },
        })
        .unwrap();
        let system = doc.project().coordinate_systems[0].id;
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        e.rpm = "300".into();
        e.axis = SpinChoice::System;
        // No system chosen yet.
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .contains("Choose the coordinate system")
        );
        // The choice picks no faces.
        assert!(e.picks().is_none() && !e.picks_edges());
        e.system = Some(system);
        apply(&mut doc, &e);
        let LoadKind::Centrifugal { axis, .. } = &doc.project().load_cells[0].loads[0].kind else {
            panic!("a centrifugal load");
        };
        assert_eq!(*axis, SpinAxis::System { system });
        let load = doc.project().load_cells[0].loads[0].clone();
        let again = CentrifugalEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(
            (again.axis, again.system),
            (SpinChoice::System, Some(system))
        );
        assert!(again.kept.is_none());
    }

    #[test]
    fn only_the_face_or_edge_choice_picks() {
        let doc = doc();
        let mut e = editor(&doc);
        assert!(e.picks().is_some() && e.picks_edges());
        e.axis = SpinChoice::X;
        assert!(e.picks().is_none() && !e.picks_edges());
    }

    // ---- 2D studies ----

    /// A copy of an example project with its first study of the wanted kind active, its
    /// own loads suppressed, or `None` when it is not there.
    fn example(file: &str, axisymmetric: bool) -> Document {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(file);
        let mut doc = Document::open(&path).unwrap();
        let study = doc
            .project()
            .studies
            .iter()
            .find(|s| {
                s.dimension.is_2d()
                    && matches!(s.dimension, Dimension::Axisymmetric) == axisymmetric
            })
            .unwrap()
            .clone();
        doc.set_active_study(study.id);
        let loads: Vec<LoadId> = doc
            .project()
            .load_cell(study.load_cell)
            .unwrap()
            .loads
            .iter()
            .map(|l| l.id)
            .collect();
        for id in loads {
            doc.apply(Command::SetSuppressed {
                id: id.0,
                suppressed: true,
            })
            .unwrap();
        }
        doc
    }

    #[test]
    fn an_axisymmetric_study_spins_about_the_symmetry_axis_with_no_acceleration() {
        let mut doc = example("vessel-axisymmetric.ssim", true);
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        assert!(e.is_axisymmetric() && !e.picks_edges() && e.picks().is_none());
        e.rpm = "3000".into();
        // An acceleration typed earlier is ignored: the solver would refuse it.
        e.acceleration = "5".into();
        apply(&mut doc, &e);
        let section = doc.project().section(study.section.unwrap()).unwrap();
        let loads = &doc.project().load_cell(study.load_cell).unwrap().loads;
        let spin = loads.last().unwrap();
        assert_eq!(spin.target, Target::Body);
        assert_eq!(
            spin.kind,
            LoadKind::Centrifugal {
                rpm: 3000.0,
                axis: SpinAxis::Line {
                    axis: section.axis.unwrap()
                },
                angular_acceleration: 0.0,
            }
        );
        // Editing it opens the same editor with the same speed.
        let again = CentrifugalEditor::edit(doc.project(), &study, spin).unwrap();
        assert_eq!(again.rpm, "3000");
    }

    #[test]
    fn a_plane_study_spins_about_an_axis_square_to_the_plane() {
        let mut doc = example("plate-2d.ssim", false);
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        assert!(!e.is_axisymmetric());
        e.rpm = "1200".into();
        e.acceleration = "2".into();
        e.point = ["10".into(), "0".into(), "5".into()];
        apply(&mut doc, &e);
        let section = doc.project().section(study.section.unwrap()).unwrap();
        let spin = doc
            .project()
            .load_cell(study.load_cell)
            .unwrap()
            .loads
            .last()
            .unwrap()
            .clone();
        let LoadKind::Centrifugal {
            axis: SpinAxis::Line { axis },
            angular_acceleration,
            ..
        } = &spin.kind
        else {
            panic!("not a spin about a line");
        };
        assert_eq!(*angular_acceleration, 2.0);
        assert_eq!(axis.origin, Vec3::new(10.0, 0.0, 5.0));
        let normal = section.axes.u.cross(section.axes.v);
        assert!(axis.direction.cross(normal).length() < 1e-12);
        let again = CentrifugalEditor::edit(doc.project(), &study, &spin).unwrap();
        assert_eq!(again.point, e.point);
        assert_eq!(again.acceleration, "2");
    }

    #[test]
    fn the_point_starts_in_the_middle_of_the_shape_and_must_be_a_number() {
        let doc = example("plate-2d.ssim", false);
        let study = doc.active_study().unwrap().clone();
        let mut e = editor(&doc);
        assert_ne!(e.point, ["0".to_owned(), "0".to_owned(), "0".to_owned()]);
        e.rpm = "100".into();
        e.point[1] = "far".into();
        assert!(
            e.command(doc.project(), &study)
                .unwrap_err()
                .contains("'far'")
        );
    }

    fn gmsh() -> bool {
        if simplesim_mesh::is_available() {
            return true;
        }
        assert!(
            std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
            "Gmsh is required but could not be loaded"
        );
        eprintln!("SKIPPED: the Gmsh library is not available");
        false
    }

    /// Runs the active 2D study with the real mesher and solver.
    fn run_2d(doc: &Document) -> Result<simplesim_core::run::RunResults, String> {
        let study = doc.active_study().unwrap().id;
        simplesim_solver::run_study_2d(
            doc.project(),
            study,
            |p, sec, st, c| simplesim_mesh::mesh_section(p, sec, st, c).map_err(|e| e.to_string()),
            &simplesim_core::run::RunControl::new(),
        )
        .map_err(|e| e.to_string())
    }

    #[test]
    fn a_spinning_axisymmetric_disc_made_by_the_editor_solves() {
        if !gmsh() {
            return;
        }
        let _idle = crate::testing::WaitForGmsh;
        let mut doc = example("vessel-axisymmetric.ssim", true);
        let mut e = editor(&doc);
        e.rpm = "6000".into();
        apply(&mut doc, &e);
        let r = run_2d(&doc).expect("the spin must solve, not be refused");
        let largest = r
            .displacement
            .iter()
            .map(|d| d[0].abs())
            .fold(0.0, f64::max);
        assert!(largest > 0.0, "{largest}");
    }

    #[test]
    fn a_spinning_plane_disc_with_acceleration_made_by_the_editor_solves() {
        if !gmsh() {
            return;
        }
        let _idle = crate::testing::WaitForGmsh;
        let mut doc = example("plate-2d.ssim", false);
        let mut e = editor(&doc);
        e.rpm = "6000".into();
        e.acceleration = "50".into();
        apply(&mut doc, &e);
        let r = run_2d(&doc).expect("the spin must solve, not be refused");
        assert!(r.displacement.iter().any(|d| d[0] != 0.0 || d[1] != 0.0));
    }
}
