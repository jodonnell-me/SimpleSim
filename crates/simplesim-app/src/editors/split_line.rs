//! The split line editor (`docs/UI.md`, "0.9.3 — owner decisions", part 3): divides flat or
//! round faces of the part so that a load or fixture can act on a piece. Four ways: a plane
//! cut, a circle on a flat face, a line between two points and an offset from an edge.
//!
//! The pieces are worked out by [`simplesim_mesh::split::preview_line`] on another thread
//! (it uses Gmsh); the 3D view draws the split lines of the preview. OK applies
//! `AddSplitLine` (or `UpdateSplitLine` and `Rename`) built from that preview, so nothing
//! waits for Gmsh when the user clicks.

use std::collections::BTreeSet;

use egui::{Color32, Painter, Rect, RichText, Stroke, TextEdit, Ui};
use simplesim_core::split::{SplitLine, SplitLineKind, SplitPlane, plan};
use simplesim_core::{
    Command, DisplayUnits, FaceId, PartAxis, PartEdgeId, PartId, Project, Quantity, SplitId, Vec3,
};
use simplesim_mesh::split::{LinePreview, preview_line};
use simplesim_mesh::{CadTopology, Pick};

use super::fixture_kinds::tidy;
use super::splits::{Preview, part_name_taken};
use super::{Click, HelpArea, Verdict, face_label, header, value_of};
use crate::editors::section::BgJob;
use crate::measure::overlay::Overlay;
use crate::view3d::Camera;

/// The colour of the split lines drawn over the 3D view.
const LINE_COLOR: Color32 = Color32::from_rgb(235, 120, 20);

/// What the hint under the circle says.
pub const CIRCLE_HINT: &str = "Draft elements cover a small round area with straight sides, so \
                               high quality is better there.";

/// How the face is divided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// A plane cut.
    Plane,
    /// A circle on a flat face.
    Circle,
    /// A line between two points on a flat face.
    Line,
    /// A line at a distance from an edge.
    Offset,
}

impl Way {
    /// All four, in the order of the editor.
    pub const ALL: [(Self, &str); 4] = [
        (Self::Plane, "Plane cut"),
        (Self::Circle, "Circle on a flat face"),
        (Self::Line, "Line between two points"),
        (Self::Offset, "Offset from an edge"),
    ];
}

/// Which plane of [`Way::Plane`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaneWay {
    /// Square to a global axis.
    Axis(PartAxis),
    /// Parallel to a flat face.
    Parallel,
}

/// What the preview was asked for: the line and the part's other lines.
type Key = (SplitLineKind, Vec<SplitLine>);

/// The part's corners and edges, read on another thread for picking.
enum Reader {
    NotStarted,
    Loading(BgJob<Result<CadTopology, String>>),
    Ready(CadTopology),
    Failed(String),
}

/// The state of the split line editor.
pub struct SplitLineEditor {
    /// The split line being changed, or `None` for a new one.
    pub edit: Option<SplitId>,
    /// The part.
    pub part: PartId,
    /// The name, for example "Split line 1".
    pub name: String,
    /// The way chosen.
    pub way: Way,
    /// The faces to divide (whole faces; one for every way but the plane cut).
    pub faces: BTreeSet<FaceId>,
    /// Which plane, for [`Way::Plane`].
    pub plane: PlaneWay,
    /// Position of an axis plane (display length units).
    pub position: String,
    /// The flat face a parallel plane follows (whole).
    pub to: Option<FaceId>,
    /// The next face click picks `to`.
    pub picking_to: bool,
    /// Distance of a parallel plane (display length units).
    pub distance: String,
    /// Centre of the circle (display length units).
    pub centre: [String; 3],
    /// What `centre` was filled with from the face, to tell whether the user typed.
    centre_auto: [String; 3],
    /// Diameter of the circle (display length units).
    pub diameter: String,
    /// The two points of the line (display length units).
    pub points: [[String; 3]; 2],
    /// Which point a corner click fills.
    pub slot: usize,
    /// The edge of [`Way::Offset`] (whole).
    pub edge: Option<PartEdgeId>,
    /// Distance from that edge (display length units).
    pub offset: String,
    /// The preview of the pieces.
    pub(crate) preview: Preview<Key, LinePreview>,
    /// What OK would make need faces again, for the preview above.
    pub notes: Vec<String>,
    /// The name and line when the editor opened.
    start: Option<(String, SplitLineKind)>,
    reader: Reader,
}

/// The next free name "Split line N" over all parts.
pub fn next_line_name(project: &Project) -> String {
    let taken = project.parts.iter().flat_map(|p| &p.split_lines);
    super::next_name("Split line", taken.map(|l| l.name.as_str()))
}

fn typed(text: &str, what: &str, units: DisplayUnits) -> Result<f64, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(format!(
            "Type {what} in {}.",
            units.unit_label(Quantity::Length)
        ));
    }
    let v = value_of(text).ok_or_else(|| format!("'{text}' is not a number ({what})."))?;
    Ok(units.from_display(Quantity::Length, v))
}

fn typed_point(texts: &[String; 3], what: &str, units: DisplayUnits) -> Result<Vec3, String> {
    let mut p = [0.0; 3];
    for (out, text) in p.iter_mut().zip(texts) {
        *out = typed(text, what, units)?;
    }
    Ok(Vec3::new(p[0], p[1], p[2]))
}

fn texts(units: DisplayUnits, p: Vec3) -> [String; 3] {
    [p.x, p.y, p.z].map(|v| tidy(units.to_display(Quantity::Length, v)))
}

impl SplitLineEditor {
    /// A new split line on `part`, with `faces` (any pieces count as their whole face)
    /// already picked.
    pub fn new(project: &Project, part: PartId, faces: &BTreeSet<FaceId>) -> Self {
        let mut e = Self {
            edit: None,
            part,
            name: next_line_name(project),
            way: Way::Plane,
            faces: BTreeSet::new(),
            plane: PlaneWay::Axis(PartAxis::X),
            position: String::new(),
            to: None,
            picking_to: false,
            distance: String::new(),
            centre: Default::default(),
            centre_auto: Default::default(),
            diameter: String::new(),
            points: Default::default(),
            slot: 0,
            edge: None,
            offset: String::new(),
            preview: Preview::default(),
            notes: Vec::new(),
            start: None,
            reader: Reader::NotStarted,
        };
        // Put in, not toggled: two pieces of one face must not cancel each other out.
        if let Some(part) = project.part(e.part) {
            for f in faces {
                e.faces.insert(part.whole_face_of(*f).unwrap_or(*f));
            }
            if e.way != Way::Plane {
                e.faces = e.faces.iter().next_back().copied().into_iter().collect();
            }
            e.fill_defaults(project);
        }
        e
    }

    /// The editor for an existing split line.
    pub fn edit(project: &Project, id: SplitId) -> Option<Self> {
        let (part, line) = project.split_line(id)?;
        let units = project.display_units;
        let len = |v: f64| tidy(units.to_display(Quantity::Length, v));
        let mut e = Self::new(project, part.id, &BTreeSet::new());
        e.edit = Some(id);
        e.name = line.name.clone();
        match &line.kind {
            SplitLineKind::Plane { faces, plane } => {
                e.way = Way::Plane;
                e.faces = faces.iter().copied().collect();
                match plane {
                    SplitPlane::Axis { axis, position } => {
                        e.plane = PlaneWay::Axis(*axis);
                        e.position = len(*position);
                    }
                    SplitPlane::Parallel { to, distance } => {
                        e.plane = PlaneWay::Parallel;
                        e.to = Some(*to);
                        e.distance = len(*distance);
                    }
                }
            }
            SplitLineKind::Circle {
                face,
                centre,
                diameter,
            } => {
                e.way = Way::Circle;
                e.faces = BTreeSet::from([*face]);
                e.centre = texts(units, *centre);
                e.diameter = len(*diameter);
            }
            SplitLineKind::Line { face, from, to } => {
                e.way = Way::Line;
                e.faces = BTreeSet::from([*face]);
                e.points = [texts(units, *from), texts(units, *to)];
            }
            SplitLineKind::Offset {
                face,
                edge,
                distance,
            } => {
                e.way = Way::Offset;
                e.faces = BTreeSet::from([*face]);
                e.edge = Some(*edge);
                e.offset = len(*distance);
            }
        }
        e.start = e.kind(project).ok().map(|k| (line.name.clone(), k));
        Some(e)
    }

    /// Adds or (for the plane cut) removes a face; the other ways keep one face.
    fn add_face(&mut self, project: &Project, face: FaceId) {
        let Some(part) = project.part(self.part) else {
            return;
        };
        let whole = part.whole_face_of(face).unwrap_or(face);
        if self.way == Way::Plane {
            if !self.faces.remove(&whole) {
                self.faces.insert(whole);
            }
        } else {
            self.faces = BTreeSet::from([whole]);
        }
        self.fill_defaults(project);
    }

    /// Fills the centre of the circle and the plane position from the picked face, while
    /// the user has not typed their own.
    fn fill_defaults(&mut self, project: &Project) {
        let Some(part) = project.part(self.part) else {
            return;
        };
        let units = project.display_units;
        let Some(face) = self.faces.iter().next().and_then(|f| part.find_face(*f)) else {
            return;
        };
        let blank = self.centre.iter().all(|t| t.trim().is_empty());
        if blank || self.centre == self.centre_auto {
            self.centre = [face.centroid.x, face.centroid.y, face.centroid.z]
                .map(|v| tidy((units.to_display(Quantity::Length, v) * 100.0).round() / 100.0));
            self.centre_auto = self.centre.clone();
        }
        if let PlaneWay::Axis(axis) = self.plane
            && self.position.trim().is_empty()
        {
            let c = face.centroid;
            let v = match axis {
                PartAxis::X => c.x,
                PartAxis::Y => c.y,
                PartAxis::Z => c.z,
            };
            let shown = units.to_display(Quantity::Length, v);
            self.position = tidy((shown * 100.0).round() / 100.0);
        }
    }

    /// A click on a face in the 3D view.
    pub fn face_clicked(&mut self, face: FaceId, project: &Project) {
        if self.way == Way::Plane && self.plane == PlaneWay::Parallel && self.picking_to {
            self.to = project
                .part(self.part)
                .and_then(|p| p.whole_face_of(face))
                .or(Some(face));
            self.picking_to = false;
            return;
        }
        self.add_face(project, face);
    }

    /// A click on a corner, edge or face while the part's corners and edges are shown.
    pub fn picked(&mut self, pick: Pick, project: &Project) {
        match pick {
            Pick::Face(f) => self.face_clicked(f, project),
            Pick::Vertex(id) if self.way == Way::Line => {
                let Reader::Ready(topology) = &self.reader else {
                    return;
                };
                if let Some(v) = topology.vertices.iter().find(|v| v.id == id) {
                    let p = v.position;
                    self.points[self.slot] =
                        texts(project.display_units, Vec3::new(p[0], p[1], p[2]));
                    self.slot = 1;
                }
            }
            Pick::Edge(id) if self.way == Way::Offset => {
                let id = PartEdgeId(id);
                let whole = project.part(self.part).and_then(|p| p.whole_edge_of(id));
                self.edge = Some(whole.unwrap_or(id));
            }
            _ => {}
        }
    }

    /// The split line the entries give, or the plain reason they give none.
    pub fn kind(&self, project: &Project) -> Result<SplitLineKind, String> {
        let units = project.display_units;
        let one = || {
            self.faces
                .iter()
                .next()
                .copied()
                .ok_or_else(|| "Click the flat face to split in the 3D view.".to_owned())
        };
        Ok(match self.way {
            Way::Plane => {
                if self.faces.is_empty() {
                    return Err("Click the faces to split in the 3D view.".into());
                }
                let plane = match self.plane {
                    PlaneWay::Axis(axis) => SplitPlane::Axis {
                        axis,
                        position: typed(&self.position, "the position of the plane", units)?,
                    },
                    PlaneWay::Parallel => SplitPlane::Parallel {
                        to: self
                            .to
                            .ok_or("Pick the flat face the plane is parallel to.")?,
                        distance: typed(&self.distance, "the distance from that face", units)?,
                    },
                };
                SplitLineKind::Plane {
                    faces: self.faces.iter().copied().collect(),
                    plane,
                }
            }
            Way::Circle => SplitLineKind::Circle {
                face: one()?,
                centre: typed_point(&self.centre, "the centre of the circle", units)?,
                diameter: typed(&self.diameter, "the diameter", units)?,
            },
            Way::Line => SplitLineKind::Line {
                face: one()?,
                from: typed_point(&self.points[0], "the first point", units)?,
                to: typed_point(&self.points[1], "the second point", units)?,
            },
            Way::Offset => SplitLineKind::Offset {
                face: one()?,
                edge: self
                    .edge
                    .ok_or("Click a straight or round edge of the face.")?,
                distance: typed(&self.offset, "the distance from the edge", units)?,
            },
        })
    }

    /// The line to work out, if the entries give one that the part can take.
    fn wanted(&self, project: &Project) -> Option<Key> {
        let part = project.part(self.part)?;
        let kind = self.kind(project).ok()?;
        // An unchanged line is worked out too, so that the view can draw it.
        kind.problem(part)
            .is_none()
            .then(|| (kind, part.split_lines.clone()))
    }

    fn unchanged_kind(&self, kind: &SplitLineKind) -> bool {
        self.start.as_ref().is_some_and(|(_, k)| k == kind)
    }

    /// Starts or collects the preview, and works out what it would leave needing faces.
    /// True while it is running.
    pub fn sync(&mut self, project: &Project) -> bool {
        let wanted = self.wanted(project);
        let (name, replacing) = (self.name.clone(), self.edit);
        let part = project.part(self.part);
        let busy = self.preview.sync(wanted.clone(), |key| {
            let part = part.cloned();
            let kind = key.0.clone();
            move || match part {
                Some(part) => {
                    preview_line(&part, &name, &kind, replacing).map_err(|e| e.to_string())
                }
                None => Err("The part is not in the project.".into()),
            }
        });
        self.notes = match (&wanted, self.command(project)) {
            (Some(_), Ok(Some(c))) => plan(project, &c).map(|p| p.lines).unwrap_or_default(),
            _ => Vec::new(),
        };
        busy
    }

    /// The command for the split itself (not the rename), once the preview is ready.
    fn command(&self, project: &Project) -> Result<Option<Command>, String> {
        let part = project
            .part(self.part)
            .ok_or_else(|| "The part is no longer in the project.".to_owned())?;
        let kind = self.kind(project)?;
        if self.edit.is_some() && self.unchanged_kind(&kind) {
            return Ok(None);
        }
        if let Some(problem) = kind.problem(part) {
            return Err(sentence(&problem));
        }
        let key = (kind.clone(), part.split_lines.clone());
        let preview = match self.preview.get(&key) {
            None => return Err("Working out the split…".into()),
            Some(Err(message)) => return Err(message.clone()),
            Some(Ok(p)) => p,
        };
        let divided = preview.divided.clone();
        let kind = kind.on_whole_faces(part);
        Ok(Some(match self.edit {
            Some(id) => Command::UpdateSplitLine { id, kind, divided },
            None => Command::AddSplitLine {
                part: self.part,
                name: self.name.trim().to_owned(),
                kind,
                divided,
            },
        }))
    }

    /// Every command OK applies, in order.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the split line a name.".into());
        }
        if part_name_taken(project, self.edit, name) {
            return Err(format!("Another split is already called '{name}'."));
        }
        let mut out: Vec<Command> = self.command(project)?.into_iter().collect();
        if let (Some(id), Some((old, _))) = (self.edit, &self.start)
            && old != name
        {
            out.push(Command::Rename {
                id: id.0,
                name: name.to_owned(),
            });
        }
        Ok(out)
    }

    /// What OK would do, or why it cannot yet.
    pub fn verdict(&self, project: &Project) -> Verdict {
        Ok(self.commands(project)?.into_iter().next())
    }

    /// The name of the undo step when OK makes more than one command.
    pub fn description(&self) -> String {
        format!("Change split line '{}'", self.name.trim())
    }

    /// The faces to tint in the 3D view: every piece of the picked whole faces.
    pub fn shown_faces(&self, project: &Project) -> BTreeSet<FaceId> {
        let Some(part) = project.part(self.part) else {
            return BTreeSet::new();
        };
        let mut out = BTreeSet::new();
        for f in self.faces.iter().chain(self.to.iter()) {
            match part.pieces_of(*f) {
                Some(pieces) => out.extend(pieces),
                None => {
                    out.insert(*f);
                }
            }
        }
        out
    }

    /// Starts reading the part's corners and edges when the way needs them and returns what
    /// the 3D view draws for picking (`None` for the plane cut and the circle).
    pub fn picking_overlay(&mut self, project: &Project, radius: f32) -> Option<Overlay> {
        if !matches!(self.way, Way::Line | Way::Offset) {
            return None;
        }
        if matches!(self.reader, Reader::NotStarted) {
            let part = project.part(self.part)?.clone();
            self.reader = match BgJob::start("split-edges", move || {
                simplesim_mesh::solid_topology(&part).map_err(|e| e.to_string())
            }) {
                Some(job) => Reader::Loading(job),
                None => Reader::Failed("Could not start reading the part's edges.".into()),
            };
        }
        if let Reader::Loading(job) = &self.reader {
            match job.poll() {
                Ok(Some(Ok(t))) => self.reader = Reader::Ready(t),
                Ok(Some(Err(m))) => self.reader = Reader::Failed(m),
                Err(()) => {
                    self.reader =
                        Reader::Failed("Reading the part's edges stopped unexpectedly.".into());
                }
                Ok(None) => {}
            }
        }
        let mut overlay = match &self.reader {
            Reader::Ready(t) => Overlay::new(self.part, t, radius),
            _ => Overlay {
                part: Some(self.part),
                ..Overlay::default()
            },
        };
        match self.way {
            Way::Line => overlay.edges.clear(),
            _ => {
                overlay.vertices.clear();
                let part = project.part(self.part)?;
                overlay.picked = overlay
                    .edges
                    .iter()
                    .filter(|(id, _)| {
                        let id = PartEdgeId(*id);
                        self.edge
                            .is_some_and(|e| part.whole_edge_of(id).unwrap_or(id) == e)
                    })
                    .map(|(id, _)| Pick::Edge(*id))
                    .collect();
            }
        }
        Some(overlay)
    }

    /// True while something is being worked out.
    pub fn is_loading(&self) -> bool {
        matches!(self.reader, Reader::Loading(_)) || self.preview.is_busy()
    }

    /// Draws the split lines of the preview (and the two typed points) over the 3D view.
    pub fn draw_lines(&self, painter: &Painter, camera: &Camera, rect: Rect, project: &Project) {
        let at = |p: [f64; 3]| {
            crate::view3d::section2d::project_point(
                camera,
                rect,
                glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32),
            )
        };
        let Some(key) = self.wanted(project) else {
            return;
        };
        let Some(Ok(preview)) = self.preview.get(&key) else {
            return;
        };
        for line in &preview.lines {
            let screen: Vec<_> = line.iter().filter_map(|p| at(*p)).collect();
            painter.add(egui::Shape::line(screen, Stroke::new(3.0, LINE_COLOR)));
        }
        if self.way == Way::Line
            && let SplitLineKind::Line { from, to, .. } = &key.0
        {
            for p in [from, to] {
                if let Some(s) = at(p.to_array()) {
                    painter.circle_filled(s, 4.0, LINE_COLOR);
                }
            }
        }
    }
}

/// The first letter in capitals, with a full stop.
pub(crate) fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    let mut out = first.unwrap_or_default() + chars.as_str();
    if !out.ends_with(['.', '…', '?']) {
        out.push('.');
    }
    out
}

fn value_row(ui: &mut Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(text).desired_width(70.0));
    });
}

fn point_row(ui: &mut Ui, texts: &mut [String; 3]) {
    ui.horizontal(|ui| {
        for (text, label) in texts.iter_mut().zip(["X", "Y", "Z"]) {
            ui.label(label);
            ui.add(TextEdit::singleline(text).desired_width(54.0));
        }
    });
}

fn weak(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).weak());
}

/// The picked faces, each with a × to remove it.
fn face_list(editor: &mut SplitLineEditor, project: &Project, ui: &mut Ui) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(if editor.way == Way::Plane {
            "Faces"
        } else {
            "Face"
        })
        .strong(),
    );
    let part = project.part(editor.part);
    let mut remove = None;
    for id in &editor.faces {
        let kind = part.and_then(|p| p.find_face(*id)).map(|f| f.kind);
        ui.horizontal(|ui| {
            ui.label(face_label(*id, kind));
            if ui.small_button("×").clicked() {
                remove = Some(*id);
            }
        });
    }
    if let Some(id) = remove {
        editor.faces.remove(&id);
    }
    if editor.faces.is_empty() {
        weak(ui, "Click a face of the part in the 3D view.");
    }
}

/// The notes that every split editor shows before OK: items that will need faces.
pub(crate) fn notes(ui: &mut Ui, lines: &[String]) {
    for line in lines {
        ui.label(RichText::new(line).color(ui.visuals().warn_fg_color));
    }
}

/// Draws the editor.
pub fn draw(
    editor: &mut SplitLineEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Split line", verdict, HelpArea::Loads);
    let unit = project.display_units.unit_label(Quantity::Length);
    ui.add_space(4.0);
    weak(
        ui,
        "Divides a face so that a load or fixture can act on a piece of it. The shape of the \
         part does not change.",
    );
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    let before = editor.way;
    for (way, label) in Way::ALL {
        ui.radio_value(&mut editor.way, way, label);
    }
    if editor.way != before {
        editor.picking_to = false;
        // Every way but the plane cut takes one face.
        if editor.way != Way::Plane {
            editor.faces = editor.faces.iter().take(1).copied().collect();
        }
        editor.fill_defaults(project);
    }
    face_list(editor, project, ui);
    ui.add_space(4.0);
    match editor.way {
        Way::Plane => {
            weak(ui, "Flat or round faces, cut by a plane.");
            ui.horizontal(|ui| {
                for axis in [PartAxis::X, PartAxis::Y, PartAxis::Z] {
                    let label = format!("{axis:?}");
                    ui.radio_value(&mut editor.plane, PlaneWay::Axis(axis), label);
                }
            });
            ui.radio_value(
                &mut editor.plane,
                PlaneWay::Parallel,
                "Parallel to a flat face",
            );
            match editor.plane {
                PlaneWay::Axis(axis) => {
                    let label = format!("Position on {axis:?} ({unit})");
                    value_row(ui, &label, &mut editor.position);
                }
                PlaneWay::Parallel => {
                    let part = project.part(editor.part);
                    let to = editor
                        .to
                        .map(|f| face_label(f, part.and_then(|p| p.find_face(f)).map(|x| x.kind)));
                    ui.horizontal(|ui| {
                        ui.label(to.unwrap_or_else(|| "No face picked yet.".into()));
                        if ui
                            .selectable_label(editor.picking_to, "Pick face")
                            .clicked()
                        {
                            editor.picking_to = !editor.picking_to;
                        }
                    });
                    value_row(
                        ui,
                        &format!("Distance into the part ({unit})"),
                        &mut editor.distance,
                    );
                }
            }
        }
        Way::Circle => {
            ui.label(format!("Centre ({unit})"));
            point_row(ui, &mut editor.centre);
            value_row(ui, &format!("Diameter ({unit})"), &mut editor.diameter);
            weak(ui, CIRCLE_HINT);
        }
        Way::Line => {
            weak(
                ui,
                "Two points on the face: click corners, or type the numbers. The line runs on \
                 to the edges of the face.",
            );
            for (i, name) in ["First point", "Second point"].into_iter().enumerate() {
                ui.radio_value(&mut editor.slot, i, name);
                point_row(ui, &mut editor.points[i]);
            }
            weak(ui, &format!("Numbers in {unit}."));
        }
        Way::Offset => {
            weak(
                ui,
                "Click a straight or round edge of the face. A straight edge gives a parallel \
                 line, a round edge a full circle.",
            );
            match editor.edge {
                Some(e) => ui.label(format!("Edge {} picked.", e.0)),
                None => ui.label("No edge picked yet."),
            };
            value_row(ui, &format!("Distance ({unit})"), &mut editor.offset);
        }
    }
    if let Reader::Failed(m) = &editor.reader
        && matches!(editor.way, Way::Line | Way::Offset)
    {
        ui.label(
            RichText::new(format!("Corners and edges cannot be picked: {m}"))
                .color(ui.visuals().warn_fg_color),
        );
    }
    notes(ui, &editor.notes);
    click
}
