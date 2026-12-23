//! The coordinate system editor (`docs/UI.md`, "0.9.2 — owner decisions", part 3): a user's
//! own X, Y and Z axes, made in one of three ways:
//!
//! - **Three points**: the origin, a point on the X axis and a point in the XY plane. Click
//!   a corner of the part in the 3D view to fill the selected point, or type the numbers;
//! - **A face and an edge**: Z is the face normal (or a round face's axis), X runs along
//!   the edge;
//! - **Typed**: an origin and three angles in degrees.
//!
//! While the editor is open the 3D view shows a small labelled X/Y/Z triad for what is
//! entered so far ([`triads`]). OK is one undo step (`AddCoordinateSystem`, or
//! `UpdateCoordinateSystem` and `Rename`). The frame is worked out by
//! [`simplesim_core::coords::resolve`], whose plain-English refusals are shown as they
//! are. The whole feature is Advanced mode only; Simple mode never shows it.
//!
//! This module also has the "Coordinate system" drop-down the load and fixture editors
//! use ([`system_choice`]) and the triad symbols ([`triads`]).

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{ComboBox, RichText, TextEdit, Ui};
use glam::Vec3 as GVec3;
use simplesim_core::coords::{self, CoordinateSystem, CsDefinition, Frame};
use simplesim_core::{
    Command, CsId, DisplayUnits, FaceId, PartEdgeId, PartId, Project, Quantity, Study, Vec3,
};
use simplesim_mesh::{CadTopology, Pick};

use super::fixture_kinds::tidy;
use super::{Click, Editor, HelpArea, Verdict, face_label, header, next_name, value_of};
use crate::measure::overlay::Overlay;
use crate::settings::UiMode;
use crate::view3d::{Symbol, SymbolKind};

/// Colours of the X, Y and Z arrows of a triad (red, green, blue).
pub const AXIS_COLORS: [[f32; 3]; 3] = [[0.85, 0.14, 0.14], [0.10, 0.62, 0.25], [0.12, 0.42, 0.85]];

/// The labels of the three axes of a triad.
pub const AXIS_LABELS: [&str; 3] = ["X", "Y", "Z"];

/// The name of the work tree folder.
pub const FOLDER: &str = "Coordinate systems";

/// How the system is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Origin, a point on X and a point in the XY plane.
    ThreePoints,
    /// A face (Z) and an edge (X).
    FaceEdge,
    /// A typed origin and three angles.
    Typed,
}

/// The names of the three points of [`Way::ThreePoints`].
pub const POINT_NAMES: [&str; 3] = ["Origin", "Point on the X axis", "Point in the XY plane"];

/// The part's corners and edges, read on another thread.
enum Reader {
    /// Not asked for yet.
    NotStarted,
    /// Being read.
    Loading(Receiver<Result<CadTopology, String>>),
    /// Ready.
    Ready,
    /// Could not be read (plain English); typing the numbers still works.
    Failed(String),
}

/// The state of the coordinate system editor.
pub struct CoordSystemEditor {
    /// The system being edited, or `None` for a new one.
    pub edit: Option<CsId>,
    /// The part whose corners, faces and edges are picked.
    pub part: Option<PartId>,
    /// The name, for example "System 1".
    pub name: String,
    /// How it is made.
    pub way: Way,
    /// The three points as typed (display length units), for [`Way::ThreePoints`].
    pub points: [[String; 3]; 3],
    /// Which of the three points a click on a corner fills.
    pub slot: usize,
    /// The picked face, for [`Way::FaceEdge`].
    pub face: Option<FaceId>,
    /// The picked edge, for [`Way::FaceEdge`].
    pub edge: Option<PartEdgeId>,
    /// The typed origin (display length units), for [`Way::Typed`].
    pub origin: [String; 3],
    /// The typed angles about X, Y and Z in degrees, for [`Way::Typed`].
    pub angles: [String; 3],
    /// The corners of the part (id, position in mm), once read.
    corners: Vec<(u32, [f64; 3])>,
    overlay: Option<Overlay>,
    reader: Reader,
    /// What the system had when the editor opened, to tell whether OK changes anything.
    start: Option<(String, CsDefinition)>,
}

/// Reads typed numbers (blank counts as 0) for the three boxes of a row.
fn numbers(texts: &[String; 3], what: &str) -> Result<[f64; 3], String> {
    let mut out = [0.0; 3];
    for (slot, text) in out.iter_mut().zip(texts) {
        if text.trim().is_empty() {
            continue;
        }
        *slot =
            value_of(text).ok_or_else(|| format!("'{}' is not a number ({what}).", text.trim()))?;
    }
    Ok(out)
}

/// A point typed in display units as a point in mm.
fn point_mm(units: DisplayUnits, shown: [f64; 3]) -> Vec3 {
    Vec3::new(
        units.from_display(Quantity::Length, shown[0]),
        units.from_display(Quantity::Length, shown[1]),
        units.from_display(Quantity::Length, shown[2]),
    )
}

/// A point in mm as the boxes of a row show it.
fn point_texts(units: DisplayUnits, p: Vec3) -> [String; 3] {
    [p.x, p.y, p.z].map(|v| tidy(units.to_display(Quantity::Length, v)))
}

/// Names of all coordinate systems in the project.
pub fn system_names(project: &Project) -> Vec<String> {
    project
        .coordinate_systems
        .iter()
        .map(|c| c.name.clone())
        .collect()
}

impl CoordSystemEditor {
    /// A new editor on the study's part, with the next free default name.
    pub fn new(project: &Project, study: Option<&Study>) -> Self {
        let taken = system_names(project);
        Self {
            edit: None,
            part: study.and_then(|s| s.part),
            name: next_name("System", taken.iter().map(String::as_str)),
            way: Way::ThreePoints,
            points: Default::default(),
            slot: 0,
            face: None,
            edge: None,
            origin: Default::default(),
            angles: Default::default(),
            corners: Vec::new(),
            overlay: None,
            reader: Reader::NotStarted,
            start: None,
        }
    }

    /// The editor for an existing system, filled in from how it was made.
    pub fn edit(project: &Project, study: Option<&Study>, system: &CoordinateSystem) -> Self {
        let units = project.display_units;
        let mut e = Self::new(project, study);
        e.edit = Some(system.id);
        e.name = system.name.clone();
        e.start = Some((system.name.clone(), system.definition.clone()));
        match &system.definition {
            CsDefinition::ThreePoints {
                origin,
                x_point,
                xy_point,
            } => {
                e.way = Way::ThreePoints;
                e.points = [*origin, *x_point, *xy_point].map(|p| point_texts(units, p));
            }
            CsDefinition::FaceEdge { part, face, edge } => {
                e.way = Way::FaceEdge;
                e.part = Some(*part);
                e.face = Some(*face);
                e.edge = Some(*edge);
            }
            CsDefinition::Typed { origin, angles_deg } => {
                e.way = Way::Typed;
                e.origin = point_texts(units, *origin);
                e.angles = angles_deg.map(tidy);
            }
        }
        e
    }

    /// How the entries so far describe the system, or the plain reason they do not yet.
    pub fn definition(&self, project: &Project) -> Result<CsDefinition, String> {
        let units = project.display_units;
        match self.way {
            Way::ThreePoints => {
                if self.points.iter().flatten().any(|t| t.trim().is_empty()) {
                    return Err(
                        "Fill in all three points: click a corner of the part in the 3D view, \
                         or type the numbers."
                            .into(),
                    );
                }
                let [origin, x_point, xy_point] = [0, 1, 2]
                    .map(|i| numbers(&self.points[i], POINT_NAMES[i]).map(|p| point_mm(units, p)));
                Ok(CsDefinition::ThreePoints {
                    origin: origin?,
                    x_point: x_point?,
                    xy_point: xy_point?,
                })
            }
            Way::FaceEdge => {
                let part = self.part.ok_or_else(|| "Import a part first.".to_owned())?;
                let face = self
                    .face
                    .ok_or_else(|| "Click a face of the part in the 3D view.".to_owned())?;
                let edge = self.edge.ok_or_else(|| {
                    "Click an edge of the part in the 3D view (it sets the X direction).".to_owned()
                })?;
                Ok(CsDefinition::FaceEdge { part, face, edge })
            }
            Way::Typed => {
                let origin = numbers(&self.origin, "origin")?;
                let angles = numbers(&self.angles, "angle")?;
                Ok(CsDefinition::Typed {
                    origin: point_mm(units, origin),
                    angles_deg: angles,
                })
            }
        }
    }

    /// The frame the entries give, or the plain reason they give none (the message of
    /// [`coords::resolve`] where that refuses).
    pub fn frame(&self, project: &Project) -> Result<Frame, String> {
        coords::resolve(project, &self.definition(project)?)
    }

    /// What OK would do, or why it cannot yet.
    pub fn verdict(&self, project: &Project) -> Verdict {
        Ok(self.commands(project)?.into_iter().next())
    }

    /// Every command OK applies (none when nothing changed). A system that is renamed and
    /// changed gives two; they become one undo step.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the coordinate system a name.".into());
        }
        let definition = self.definition(project)?;
        coords::resolve(project, &definition)?;
        let taken = project
            .coordinate_systems
            .iter()
            .any(|c| Some(c.id) != self.edit && c.name == name);
        if taken {
            return Err(format!(
                "Another coordinate system is already called '{name}'."
            ));
        }
        let Some(id) = self.edit else {
            return Ok(vec![Command::AddCoordinateSystem {
                name: name.to_owned(),
                definition,
            }]);
        };
        let mut out = Vec::new();
        let (old_name, old_def) = self
            .start
            .as_ref()
            .map(|(n, d)| (n.as_str(), Some(d)))
            .unwrap_or(("", None));
        if old_def != Some(&definition) {
            out.push(Command::UpdateCoordinateSystem { id, definition });
        }
        if old_name != name {
            out.push(Command::Rename {
                id: id.0,
                name: name.to_owned(),
            });
        }
        Ok(out)
    }

    /// The name of the undo step when OK makes more than one command.
    pub fn description(&self) -> String {
        format!("Change coordinate system '{}'", self.name.trim())
    }

    /// Picks on `part` from now on; what was picked on another part is forgotten.
    pub fn switch_part(&mut self, part: PartId) {
        self.part = Some(part);
        self.face = None;
        self.edge = None;
        self.corners.clear();
        self.overlay = None;
        self.reader = Reader::NotStarted;
    }

    /// A click on a corner, edge or face in the 3D view.
    pub fn picked(&mut self, pick: Pick, project: &Project) {
        let units = project.display_units;
        match (self.way, pick) {
            (Way::ThreePoints, Pick::Vertex(id)) => {
                if let Some((_, p)) = self.corners.iter().find(|(v, _)| *v == id) {
                    let p = Vec3::new(p[0], p[1], p[2]);
                    self.points[self.slot] = point_texts(units, p);
                    // The next click fills the next point (the last one stays).
                    self.slot = (self.slot + 1).min(2);
                }
            }
            (Way::FaceEdge, Pick::Face(face)) => self.face = Some(face),
            (Way::FaceEdge, Pick::Edge(id)) => self.edge = Some(PartEdgeId(id)),
            _ => {}
        }
    }

    /// Starts reading the part's corners and edges when the editor needs them, takes the
    /// answer when it is ready, and returns what the 3D view draws for picking (`None` for
    /// typed numbers).
    pub fn overlay(&mut self, project: &Project, radius: f32) -> Option<Overlay> {
        let part_id = self.part?;
        if self.way == Way::Typed {
            return None;
        }
        if matches!(self.reader, Reader::NotStarted) {
            let part = project.part(part_id)?.clone();
            let (tx, rx) = channel();
            let spawned = std::thread::Builder::new()
                .name("coord-system-edges".into())
                .spawn(move || {
                    let _ =
                        tx.send(simplesim_mesh::solid_topology(&part).map_err(|e| e.to_string()));
                });
            self.reader = match spawned {
                Ok(_) => Reader::Loading(rx),
                Err(_) => Reader::Failed("Could not start reading the part's corners.".into()),
            };
        }
        if let Reader::Loading(rx) = &self.reader {
            match rx.try_recv() {
                Ok(Ok(topology)) => {
                    self.corners = topology
                        .vertices
                        .iter()
                        .map(|v| (v.id, v.position))
                        .collect();
                    self.overlay = Some(Overlay::new(part_id, &topology, radius));
                    self.reader = Reader::Ready;
                }
                Ok(Err(message)) => self.reader = Reader::Failed(message),
                Err(TryRecvError::Disconnected) => {
                    self.reader =
                        Reader::Failed("Reading the part's corners stopped unexpectedly.".into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let mut overlay = match (&self.reader, &self.overlay) {
            (Reader::Ready, Some(o)) => o.clone(),
            _ => Overlay {
                part: Some(part_id),
                ..Overlay::default()
            },
        };
        match self.way {
            // Corners only.
            Way::ThreePoints => overlay.edges.clear(),
            // Faces and edges.
            _ => overlay.vertices.clear(),
        }
        overlay.picked = match self.way {
            Way::FaceEdge => self
                .face
                .iter()
                .map(|f| Pick::Face(*f))
                .chain(self.edge.iter().map(|e| Pick::Edge(e.0)))
                .collect(),
            _ => Vec::new(),
        };
        Some(overlay)
    }

    /// True while the part's corners are being read.
    pub fn is_loading(&self) -> bool {
        matches!(self.reader, Reader::Loading(_))
    }
}

/// Plain-English text for a frame: its origin and axes.
pub fn describe_frame(frame: &Frame, units: DisplayUnits) -> Vec<String> {
    let unit = units.unit_label(Quantity::Length);
    // No "-0": a negative zero reads as plain 0.
    let show = |v: f64| crate::summary::fmt_number(if v == 0.0 { 0.0 } else { v });
    let o = frame.origin;
    let dir = |d: Vec3| format!("({}, {}, {})", show(d.x), show(d.y), show(d.z));
    vec![
        format!(
            "Origin ({}, {}, {}) {unit}",
            show(units.to_display(Quantity::Length, o.x)),
            show(units.to_display(Quantity::Length, o.y)),
            show(units.to_display(Quantity::Length, o.z)),
        ),
        format!("X points {}", dir(frame.x)),
        format!("Y points {}", dir(frame.y)),
        format!("Z points {}", dir(frame.z)),
    ]
}

fn row(ui: &mut Ui, texts: &mut [String; 3], labels: [&str; 3]) {
    ui.horizontal(|ui| {
        for (text, label) in texts.iter_mut().zip(labels) {
            ui.label(label);
            ui.add(TextEdit::singleline(text).desired_width(46.0));
        }
    });
}

/// Draws the editor: OK / Cancel, the name, the three ways with their entries, and a plain
/// summary of the axes.
pub fn draw(
    editor: &mut CoordSystemEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Coordinate system", verdict, HelpArea::Loads);
    let units = project.display_units;
    let unit = units.unit_label(Quantity::Length);
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Your own X, Y and Z axes. Loads, supports and result plots can use them. The \
             triad in the 3D view shows them.",
        )
        .weak(),
    );
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    ui.radio_value(&mut editor.way, Way::ThreePoints, "Three points");
    if editor.way == Way::ThreePoints {
        ui.label(
            RichText::new(
                "Select a point below, then click a corner of the part, or type the numbers.",
            )
            .weak(),
        );
        for i in 0..3 {
            ui.radio_value(&mut editor.slot, i, POINT_NAMES[i]);
            row(ui, &mut editor.points[i], ["X", "Y", "Z"]);
        }
        ui.label(RichText::new(format!("Numbers in {unit}.")).weak());
        reader_note(ui, editor);
    }
    ui.radio_value(&mut editor.way, Way::FaceEdge, "A face and an edge");
    if editor.way == Way::FaceEdge {
        ui.label(
            RichText::new(
                "Click a flat face (Z points out of it) or a round face (Z is its axis), then \
                 click an edge (X runs along it).",
            )
            .weak(),
        );
        let face = project
            .part(editor.part.unwrap_or(PartId(0)))
            .zip(editor.face)
            .map(|(p, id)| face_label(id, p.find_face(id).map(|f| f.kind)));
        ui.label(face.unwrap_or_else(|| "No face picked yet.".to_owned()));
        match editor.edge {
            Some(e) => ui.label(format!("Edge {} picked.", e.0)),
            None => ui.label("No edge picked yet."),
        };
        reader_note(ui, editor);
    }
    ui.radio_value(&mut editor.way, Way::Typed, "Typed origin and angles");
    if editor.way == Way::Typed {
        ui.label(format!("Origin ({unit})"));
        row(ui, &mut editor.origin, ["X", "Y", "Z"]);
        ui.label("Angles (degrees): turn about X, then Y, then Z");
        row(ui, &mut editor.angles, ["X", "Y", "Z"]);
    }
    ui.add_space(6.0);
    if let Ok(frame) = editor.frame(project) {
        for line in describe_frame(&frame, units) {
            ui.label(RichText::new(line).strong());
        }
    }
    click
}

/// The line about reading the part's corners and edges.
fn reader_note(ui: &mut Ui, editor: &CoordSystemEditor) {
    match &editor.reader {
        Reader::Loading(_) => {
            ui.label(RichText::new("Reading the part's corners and edges…").weak());
        }
        Reader::Failed(message) => {
            ui.label(
                RichText::new(format!("Corners and edges cannot be picked: {message}"))
                    .color(ui.visuals().warn_fg_color),
            );
        }
        _ => {}
    }
}

/// Whether the load and fixture editors show the "Coordinate system" drop-down: in
/// Advanced mode, when the project has a system or the item already uses one.
pub fn shows_choice(mode: UiMode, project: &Project, system: Option<CsId>) -> bool {
    mode == UiMode::Advanced && (!project.coordinate_systems.is_empty() || system.is_some())
}

/// The drop-down entries: the global axes, then every system by name.
pub fn choices(project: &Project) -> Vec<(Option<CsId>, String)> {
    std::iter::once((None, "Global axes".to_owned()))
        .chain(
            project
                .coordinate_systems
                .iter()
                .map(|c| (Some(c.id), c.name.clone())),
        )
        .collect()
}

/// The name of a choice, for the closed drop-down (a deleted system reads as missing).
pub fn choice_name(project: &Project, system: Option<CsId>) -> String {
    match system {
        None => "Global axes".to_owned(),
        Some(id) => project
            .coordinate_system(id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "(missing system)".to_owned()),
    }
}

/// The "Coordinate system" drop-down of a load or fixture editor. Draws nothing in Simple
/// mode, or when there is nothing to choose (see [`shows_choice`]).
pub fn system_choice(
    ui: &mut Ui,
    id_salt: &str,
    mode: UiMode,
    project: &Project,
    system: &mut Option<CsId>,
    what: &str,
) {
    if !shows_choice(mode, project, *system) {
        return;
    }
    ui.horizontal(|ui| {
        ui.label("Coordinate system");
        ComboBox::from_id_salt(id_salt)
            .selected_text(choice_name(project, *system))
            .show_ui(ui, |ui| {
                for (id, name) in choices(project) {
                    ui.selectable_value(system, id, name);
                }
            });
    });
    if system.is_some() {
        ui.label(RichText::new(format!("{what} follow the axes of this system.")).weak());
    }
}

fn gvec(v: Vec3) -> GVec3 {
    GVec3::new(v.x as f32, v.y as f32, v.z as f32)
}

/// The three arrows (X red, Y green, Z blue, each labelled) of a frame, from its origin.
pub fn triad(frame: &Frame) -> Vec<Symbol> {
    [frame.x, frame.y, frame.z]
        .into_iter()
        .zip(AXIS_COLORS)
        .zip(AXIS_LABELS)
        .map(|((axis, color), label)| {
            let direction = gvec(axis);
            Symbol {
                color: Some(color),
                label: Some(label.to_owned()),
                ..Symbol::new(
                    SymbolKind::CoordinateAxis,
                    gvec(frame.origin),
                    direction,
                    direction,
                )
            }
        })
        .collect()
}

/// The coordinate systems the open load or fixture editor uses now: the formula's, the force
/// per area direction's, the force components', the movement's, the centrifugal axis'.
pub fn editor_systems(editor: &Editor) -> Vec<CsId> {
    use super::load::{Direction, LoadChoice};
    match editor {
        Editor::Load(e) => match e.choice {
            LoadChoice::Force if e.direction == Direction::Components => {
                e.force_system.into_iter().collect()
            }
            LoadChoice::Force => Vec::new(),
            LoadChoice::Pressure => e.system.into_iter().collect(),
            LoadChoice::ForcePerArea => e.system.into_iter().chain(e.direction_system).collect(),
        },
        Editor::FixtureKind(e) => e.displacement.system.into_iter().collect(),
        Editor::Centrifugal(e) if e.axis == super::centrifugal::SpinChoice::System => {
            e.system.into_iter().collect()
        }
        Editor::Edge(super::edges::EdgeEditor::Load(e)) => e
            .force_system
            .into_iter()
            .chain(e.direction_system)
            .collect(),
        Editor::Edge(super::edges::EdgeEditor::FixtureKind(e)) => {
            e.displacement.system.into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// The frames to draw a triad for: the selected system, the system the open load or fixture
/// editor uses, and what the coordinate system editor has entered so far. Empty in Simple
/// mode.
pub fn triad_frames(
    project: &Project,
    mode: UiMode,
    editor: Option<&Editor>,
    selected: Option<CsId>,
) -> Vec<Frame> {
    if mode != UiMode::Advanced {
        return Vec::new();
    }
    let mut frames = Vec::new();
    let push_system = |id: CsId, frames: &mut Vec<Frame>| {
        if let Some(c) = project.coordinate_system(id)
            && !frames.contains(&c.frame)
        {
            frames.push(c.frame);
        }
    };
    if let Some(Editor::CoordSystem(e)) = editor {
        // The editor shows what it has now, in place of the saved frame of its system.
        if let Ok(frame) = e.frame(project) {
            frames.push(frame);
        }
        if let Some(id) = selected.filter(|id| Some(*id) != e.edit) {
            push_system(id, &mut frames);
        }
        return frames;
    }
    if let Some(id) = selected {
        push_system(id, &mut frames);
    }
    for id in editor.map(editor_systems).unwrap_or_default() {
        push_system(id, &mut frames);
    }
    frames
}

/// The triad symbols for [`triad_frames`].
pub fn triads(
    project: &Project,
    mode: UiMode,
    editor: Option<&Editor>,
    selected: Option<CsId>,
) -> Vec<Symbol> {
    triad_frames(project, mode, editor, selected)
        .iter()
        .flat_map(triad)
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;

    fn doc() -> Document {
        Document::new()
    }

    fn editor(doc: &Document) -> CoordSystemEditor {
        CoordSystemEditor::new(doc.project(), doc.active_study())
    }

    fn fill(points: [[&str; 3]; 3]) -> [[String; 3]; 3] {
        points.map(|p| p.map(str::to_owned))
    }

    #[test]
    fn a_new_system_gets_the_next_free_name() {
        let mut d = doc();
        assert_eq!(editor(&d).name, "System 1");
        d.apply(Command::AddCoordinateSystem {
            name: "System 1".into(),
            definition: CsDefinition::Typed {
                origin: Vec3::new(0.0, 0.0, 0.0),
                angles_deg: [0.0; 3],
            },
        })
        .unwrap();
        assert_eq!(editor(&d).name, "System 2");
    }

    #[test]
    fn three_points_need_all_nine_numbers() {
        let d = doc();
        let mut e = editor(&d);
        assert!(
            e.verdict(d.project())
                .unwrap_err()
                .contains("all three points")
        );
        e.points = fill([["0", "0", "0"], ["10", "0", "0"], ["", "5", "0"]]);
        assert!(e.verdict(d.project()).is_err());
        e.points = fill([["0", "0", "0"], ["10", "0", "0"], ["0", "5", "0"]]);
        let commands = e.commands(d.project()).unwrap();
        assert_eq!(commands.len(), 1);
        assert!(matches!(
            &commands[0],
            Command::AddCoordinateSystem {
                definition: CsDefinition::ThreePoints { .. },
                ..
            }
        ));
    }

    #[test]
    fn a_typed_letter_is_named_in_the_message() {
        let d = doc();
        let mut e = editor(&d);
        e.way = Way::ThreePoints;
        e.points = fill([["0", "0", "0"], ["abc", "0", "0"], ["0", "5", "0"]]);
        let message = e.verdict(d.project()).unwrap_err();
        assert!(message.contains("'abc' is not a number"), "{message}");
        assert!(message.contains("Point on the X axis"), "{message}");
    }

    #[test]
    fn points_on_one_line_give_the_core_message() {
        let d = doc();
        let mut e = editor(&d);
        e.points = fill([["0", "0", "0"], ["10", "0", "0"], ["20", "0", "0"]]);
        let message = e.verdict(d.project()).unwrap_err();
        assert_eq!(
            Err(message),
            coords::resolve(d.project(), &e.definition(d.project()).unwrap()).map(|_| ())
        );
    }

    #[test]
    fn typed_values_are_in_display_units_and_blank_is_zero() {
        let mut d = doc();
        d.apply(Command::SetDisplayUnits {
            units: simplesim_core::DisplayUnits::Si,
        })
        .unwrap();
        let mut e = editor(&d);
        e.way = Way::Typed;
        e.origin = ["0.01".into(), "".into(), "0.002".into()];
        e.angles = ["".into(), "".into(), "90".into()];
        let CsDefinition::Typed { origin, angles_deg } = e.definition(d.project()).unwrap() else {
            panic!("expected Typed");
        };
        assert!((origin.x - 10.0).abs() < 1e-9 && (origin.z - 2.0).abs() < 1e-9);
        assert_eq!(angles_deg, [0.0, 0.0, 90.0]);
        let frame = e.frame(d.project()).unwrap();
        assert!((frame.x.y - 1.0).abs() < 1e-12, "{frame:?}");
    }

    #[test]
    fn a_bad_angle_is_refused_in_plain_english() {
        let d = doc();
        let mut e = editor(&d);
        e.way = Way::Typed;
        e.angles = ["x".into(), "".into(), "".into()];
        assert_eq!(
            e.verdict(d.project()).unwrap_err(),
            "'x' is not a number (angle)."
        );
    }

    #[test]
    fn a_face_and_an_edge_must_both_be_picked() {
        let d = doc();
        let mut e = editor(&d);
        e.way = Way::FaceEdge;
        e.part = Some(PartId(99));
        assert!(e.verdict(d.project()).unwrap_err().contains("face"));
        e.face = Some(FaceId(1));
        assert!(e.verdict(d.project()).unwrap_err().contains("edge"));
        e.edge = Some(PartEdgeId(1));
        // The part does not exist: the core says so.
        assert!(e.verdict(d.project()).unwrap_err().contains("no part"));
    }

    #[test]
    fn clicking_a_corner_fills_the_selected_point_and_moves_on() {
        let d = doc();
        let mut e = editor(&d);
        e.corners = vec![(5, [1.0, 2.0, 3.0]), (6, [4.0, 5.0, 6.0])];
        e.picked(Pick::Vertex(5), d.project());
        assert_eq!(e.points[0], ["1".to_owned(), "2".into(), "3".into()]);
        assert_eq!(e.slot, 1);
        e.picked(Pick::Vertex(6), d.project());
        assert_eq!(e.points[1], ["4".to_owned(), "5".into(), "6".into()]);
        assert_eq!(e.slot, 2);
        // The last point stays selected.
        e.picked(Pick::Vertex(5), d.project());
        assert_eq!(e.points[2], ["1".to_owned(), "2".into(), "3".into()]);
        assert_eq!(e.slot, 2);
        // An edge click does nothing in this way; an unknown corner neither.
        e.picked(Pick::Edge(1), d.project());
        e.picked(Pick::Vertex(99), d.project());
        assert_eq!(e.slot, 2);
    }

    #[test]
    fn editing_changes_the_definition_and_the_name_in_one_go_and_undoes() {
        let mut d = doc();
        let e = {
            let mut e = editor(&d);
            e.points = fill([["0", "0", "0"], ["10", "0", "0"], ["0", "5", "0"]]);
            e
        };
        for c in e.commands(d.project()).unwrap() {
            d.apply(c).unwrap();
        }
        let before = d.project().clone();
        let system = d.project().coordinate_systems[0].clone();
        let mut edit = CoordSystemEditor::edit(d.project(), d.active_study(), &system);
        assert_eq!(edit.way, Way::ThreePoints);
        // Nothing changed: nothing to do.
        assert!(edit.commands(d.project()).unwrap().is_empty());
        assert_eq!(edit.verdict(d.project()), Ok(None));
        edit.points[1][0] = "20".into();
        edit.name = "Base".into();
        let commands = edit.commands(d.project()).unwrap();
        assert!(matches!(
            commands[0],
            Command::UpdateCoordinateSystem { .. }
        ));
        assert!(matches!(commands[1], Command::Rename { .. }));
        d.apply_group("Change", |g| {
            for c in commands {
                g.apply(c)?;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(d.project().coordinate_systems[0].name, "Base");
        d.undo().unwrap();
        assert_eq!(d.project(), &before);
    }

    #[test]
    fn two_systems_cannot_share_a_name() {
        let mut d = doc();
        let mut e = editor(&d);
        e.way = Way::Typed;
        for c in e.commands(d.project()).unwrap() {
            d.apply(c).unwrap();
        }
        e.name = "System 1".into();
        assert!(
            e.verdict(d.project())
                .unwrap_err()
                .contains("already called 'System 1'")
        );
        e.name = "  ".into();
        assert!(e.verdict(d.project()).unwrap_err().contains("name"));
    }

    #[test]
    fn the_drop_down_is_for_advanced_mode_with_a_system_only() {
        let mut d = doc();
        let none = doc();
        assert!(!shows_choice(UiMode::Advanced, none.project(), None));
        d.apply(Command::AddCoordinateSystem {
            name: "Bore".into(),
            definition: CsDefinition::Typed {
                origin: Vec3::new(0.0, 0.0, 0.0),
                angles_deg: [0.0; 3],
            },
        })
        .unwrap();
        let id = d.project().coordinate_systems[0].id;
        assert!(shows_choice(UiMode::Advanced, d.project(), None));
        assert!(!shows_choice(UiMode::Simple, d.project(), None));
        assert!(!shows_choice(UiMode::Simple, d.project(), Some(id)));
        // An item that already uses one keeps its drop-down, even with no systems left.
        assert!(shows_choice(UiMode::Advanced, none.project(), Some(id)));
        let list = choices(d.project());
        assert_eq!(list[0], (None, "Global axes".to_owned()));
        assert_eq!(list[1], (Some(id), "Bore".to_owned()));
        assert_eq!(
            choice_name(d.project(), Some(CsId(999))),
            "(missing system)"
        );
    }

    #[test]
    fn triads_show_in_advanced_mode_for_the_selected_system_and_the_editor() {
        let mut d = doc();
        d.apply(Command::AddCoordinateSystem {
            name: "Bore".into(),
            definition: CsDefinition::Typed {
                origin: Vec3::new(5.0, 0.0, 0.0),
                angles_deg: [0.0, 0.0, 90.0],
            },
        })
        .unwrap();
        let id = d.project().coordinate_systems[0].id;
        let p = d.project();
        assert!(triads(p, UiMode::Advanced, None, None).is_empty());
        assert!(triads(p, UiMode::Simple, None, Some(id)).is_empty());
        let selected = triads(p, UiMode::Advanced, None, Some(id));
        assert_eq!(selected.len(), 3);
        let labels: Vec<_> = selected.iter().filter_map(|s| s.label.clone()).collect();
        assert_eq!(labels, ["X", "Y", "Z"]);
        assert!((selected[0].anchor.x - 5.0).abs() < 1e-6);
        // X of a system turned 90 degrees about Z points along global Y.
        assert!((selected[0].direction.y - 1.0).abs() < 1e-6);
        // The editor of a new system shows what it has so far, with the selected one.
        let mut e = CoordSystemEditor::new(p, d.active_study());
        e.way = Way::Typed;
        let editor = Editor::CoordSystem(Box::new(e));
        assert_eq!(
            triads(p, UiMode::Advanced, Some(&editor), Some(id)).len(),
            6
        );
        // The editor of that system shows only its own entries.
        let own = CoordSystemEditor::edit(p, d.active_study(), &p.coordinate_systems[0]);
        let editor = Editor::CoordSystem(Box::new(own));
        assert_eq!(
            triads(p, UiMode::Advanced, Some(&editor), Some(id)).len(),
            3
        );
    }

    #[test]
    fn describe_frame_lists_origin_and_axes() {
        let lines = describe_frame(&Frame::GLOBAL, DisplayUnits::MmNMpa);
        assert_eq!(lines.len(), 4);
        assert!(lines[0].starts_with("Origin (0, 0, 0)"), "{lines:?}");
        assert_eq!(lines[3], "Z points (0, 0, 1)");
    }
}
