//! The Beams editor (0.9.6): draw points (typed or clicked) and the lines between them,
//! change and delete them, and give the lines their cross-section. It works on a copy of
//! the frame; OK applies the changes as one undo step.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

use egui::{Context, RichText, Ui};
use glam::Vec3 as Ray;
use simplesim_core::{
    Beam, BeamFrame, BeamId, BeamPoint, BeamPointId, Command, CrossSectionId, Dimension, FrameId,
    Project, Quantity, Study, StudyId, Vec3,
};

use super::number_box;
use super::{Click, HelpArea, Verdict, header, picks, value_of};
use crate::settings::UiMode;
use crate::view3d::thin::face_point;

/// The plane a click in the view puts a point on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    /// Level (Z stays).
    Xy,
    /// Upright, Y stays.
    Xz,
    /// Upright, X stays.
    Yz,
}

impl Plane {
    /// The axis that stays.
    pub fn fixed(self) -> usize {
        match self {
            Self::Xy => 2,
            Self::Xz => 1,
            Self::Yz => 0,
        }
    }

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Xy => "X–Y (level)",
            Self::Xz => "X–Z (upright)",
            Self::Yz => "Y–Z (upright)",
        }
    }
}

/// Points closer than this are the same point (mm).
const SAME: f64 = 0.01;

/// The id under which a frame that is not in the project yet is drawn.
pub const NEW_FRAME: FrameId = FrameId(u64::MAX - 1_000_000);

/// What the editor asks the window for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Open the cross-section editor, and come back.
    NewSection,
}

/// The height the list of points and lines scrolls in (screen points).
const LIST_HEIGHT: (f32, f32) = (150.0, 320.0);

/// What one step of a drawing changed, so that Ctrl+Z can take it back.
#[derive(Debug, Clone)]
struct Step {
    draft: BeamFrame,
    last: Option<BeamPointId>,
    next_point: u32,
    next_beam: u32,
}

/// The state of the Beams editor.
#[derive(Clone)]
pub struct BeamEditor {
    /// Tells this editor from another one.
    pub token: u64,
    /// The study that is shown, where new beams go; `None` in a project without one (OK
    /// makes it).
    pub study: Option<StudyId>,
    /// True while the study shown is a 2D one.
    flat: bool,
    /// The units the typed boxes are in.
    units: simplesim_core::DisplayUnits,
    /// The frame being changed; `None` for a new one.
    pub frame: Option<FrameId>,
    /// The frame as drawn now.
    pub draft: BeamFrame,
    old: Option<BeamFrame>,
    /// The picked lines.
    pub picked: BTreeSet<BeamId>,
    /// The point the next line starts at.
    pub last: Option<BeamPointId>,
    /// Join each new point to the one before.
    pub chain: bool,
    /// The plane clicks put points on.
    pub plane: Plane,
    /// Its place along the third axis, as typed.
    pub plane_at: String,
    /// The X, Y and Z of a point to add, as typed.
    pub typed: [String; 3],
    /// The section new lines get.
    pub section: Option<CrossSectionId>,
    /// The turn about the axis, as typed (degrees).
    pub turn: String,
    texts: BTreeMap<BeamPointId, [String; 3]>,
    /// The drawing as it was when the last step was recorded, and the steps before it.
    seen: Step,
    done: Vec<Step>,
    undone: Vec<Step>,
    /// The text box whose typing is the last step, so that one entry is one step.
    typing_in: Option<egui::Id>,
    turn_note: Option<String>,
    next_point: u32,
    next_beam: u32,
    /// What the window should do after this frame.
    pub request: Option<Request>,
    /// Why the last click or entry was not taken.
    pub note: Option<String>,
}

fn shown(project: &Project, mm: f64) -> String {
    number_box::length_text(project.display_units, mm)
}

impl BeamEditor {
    /// A new frame for `study`.
    pub fn new(project: &Project, study: Option<&Study>) -> Self {
        let name = super::next_name("Beams", project.frames.iter().map(|f| f.name.as_str()));
        let draft = BeamFrame {
            id: NEW_FRAME,
            name,
            points: Vec::new(),
            beams: Vec::new(),
            source: None,
        };
        Self::of(project, study.map(|s| s.id), None, draft)
    }

    /// An editor on an existing frame.
    pub fn edit(project: &Project, study: Option<&Study>, id: FrameId) -> Option<Self> {
        let frame = project.frame(id)?.clone();
        Some(Self::of(project, study.map(|s| s.id), Some(id), frame))
    }

    fn of(
        project: &Project,
        study: Option<StudyId>,
        frame: Option<FrameId>,
        draft: BeamFrame,
    ) -> Self {
        static TOKENS: AtomicU64 = AtomicU64::new(1);
        let section = (draft.beams.iter().rev().find_map(|b| b.section))
            .or_else(|| project.cross_sections.last().map(|s| s.id));
        let seen = Step {
            draft: draft.clone(),
            last: None,
            next_point: draft.next_point().0,
            next_beam: draft.next_beam().0,
        };
        Self {
            token: TOKENS.fetch_add(1, Ordering::Relaxed),
            study,
            flat: false,
            units: project.display_units,
            frame,
            old: frame.map(|_| draft.clone()),
            next_point: seen.next_point,
            next_beam: seen.next_beam,
            seen,
            done: Vec::new(),
            undone: Vec::new(),
            typing_in: None,
            turn_note: None,
            draft,
            picked: BTreeSet::new(),
            last: None,
            chain: true,
            plane: Plane::Xy,
            plane_at: "0".into(),
            typed: Default::default(),
            section,
            turn: String::new(),
            texts: BTreeMap::new(),
            request: None,
            note: None,
        }
    }

    /// Keeps the editor in step with the window: new beams go into the study that is
    /// shown, and typed lengths stay the same when the units change.
    pub fn follow(&mut self, project: &Project, shown: Option<&Study>) {
        self.study = shown.map(|s| s.id);
        self.flat = shown.is_some_and(|s| s.dimension.is_2d());
        let units = project.display_units;
        if units == self.units {
            return;
        }
        for text in self.typed.iter_mut().chain([&mut self.plane_at]) {
            number_box::follow_units(text, None, self.units, units);
        }
        self.texts.clear();
        self.units = units;
    }

    /// Where OK puts new beams, in words.
    fn goes_to(&self, project: &Project) -> Option<String> {
        if self.old.is_some() || self.flat {
            return None;
        }
        Some(match self.study.and_then(|id| project.study(id)) {
            Some(s) => format!("OK adds these beams to study '{}'.", s.name),
            None => "OK makes Study 1 for these beams.".to_owned(),
        })
    }

    /// The place of the drawing plane along its fixed axis (mm), or why the typed text
    /// gives none. An empty box is 0.
    pub fn plane_offset(&self, project: &Project) -> Result<f64, String> {
        if self.plane_at.trim().is_empty() {
            return Ok(0.0);
        }
        match number_box::not_a_number(&self.plane_at) {
            Some(why) => Err(why),
            None => Ok(project
                .display_units
                .from_display(Quantity::Length, value_of(&self.plane_at).unwrap_or(0.0))),
        }
    }

    /// True when closing the editor would lose something drawn or changed.
    pub fn unfinished(&self) -> bool {
        match &self.old {
            None => !self.draft.points.is_empty(),
            Some(old) => {
                old.name != self.draft.name.trim()
                    || old.points != self.draft.points
                    || old.beams != self.draft.beams
            }
        }
    }

    fn state(&self) -> Step {
        Step {
            draft: self.draft.clone(),
            last: self.last,
            next_point: self.next_point,
            next_beam: self.next_beam,
        }
    }

    /// Records what changed since the last call as one step (nothing when nothing did).
    /// `typing`: the text box the change was typed in, whose keystrokes are one step.
    fn settle(&mut self, typing: Option<egui::Id>) {
        let now = self.state();
        if now.draft.points == self.seen.draft.points && now.draft.beams == self.seen.draft.beams {
            self.seen = now;
            return;
        }
        if typing.is_none() || typing != self.typing_in {
            self.done.push(self.seen.clone());
            self.undone.clear();
        }
        self.typing_in = typing;
        self.seen = now;
    }

    fn restore(&mut self, step: Step) {
        let name = std::mem::take(&mut self.draft.name);
        self.draft = step.draft.clone();
        self.draft.name = name;
        self.last = step.last;
        self.next_point = step.next_point;
        self.next_beam = step.next_beam;
        self.seen = step;
        self.picked.retain(|b| self.draft.beam(*b).is_some());
        self.texts.clear();
        self.typing_in = None;
        self.note = None;
    }

    /// Takes back the last step of the drawing. False when there is none.
    pub fn undo(&mut self) -> bool {
        self.settle(None);
        let Some(step) = self.done.pop() else {
            return false;
        };
        self.undone.push(self.state());
        self.restore(step);
        true
    }

    /// Does the step taken back again. False when there is none.
    pub fn redo(&mut self) -> bool {
        let Some(step) = self.undone.pop() else {
            return false;
        };
        self.done.push(self.state());
        self.restore(step);
        true
    }

    fn line_between(&self, a: BeamPointId, b: BeamPointId) -> bool {
        (self.draft.beams.iter()).any(|x| (x.a, x.b) == (a, b) || (x.a, x.b) == (b, a))
    }

    fn add_line(&mut self, a: BeamPointId, b: BeamPointId) {
        if a == b || self.line_between(a, b) {
            return;
        }
        let mut beam = Beam::new(BeamId(self.next_beam), a, b);
        beam.section = self.section;
        self.next_beam += 1;
        self.draft.beams.push(beam);
    }

    /// A point that was clicked or typed again: the line goes on from it.
    pub fn use_point(&mut self, id: BeamPointId) {
        self.note = None;
        if let (true, Some(last)) = (self.chain, self.last) {
            self.add_line(last, id);
        }
        self.last = Some(id);
        self.settle(None);
    }

    /// A new point (mm), or the one that is there already.
    pub fn place(&mut self, at: Vec3) {
        let there = (self.draft.points.iter())
            .find(|p| p.position.minus(at).length() < SAME)
            .map(|p| p.id);
        let id = there.unwrap_or_else(|| {
            let id = BeamPointId(self.next_point);
            self.next_point += 1;
            self.draft.points.push(BeamPoint { id, position: at });
            id
        });
        self.use_point(id);
    }

    /// Adds the typed point.
    pub fn add_typed(&mut self, project: &Project) {
        let mut at = [0.0; 3];
        for (slot, text) in at.iter_mut().zip(&self.typed) {
            let text = text.trim();
            let value = if text.is_empty() {
                Some(0.0)
            } else {
                value_of(text)
            };
            let Some(v) = value else {
                self.note = Some(format!("'{text}' is not a number."));
                return;
            };
            *slot = project.display_units.from_display(Quantity::Length, v);
        }
        self.place(Vec3::new(at[0], at[1], at[2]));
        self.typed = Default::default();
    }

    /// A click in the view: on the drawing of this frame (`hit`: the beam or point there),
    /// or elsewhere along the ray `origin`, `dir`. `step` is what positions are rounded to
    /// (mm).
    pub fn clicked(
        &mut self,
        project: &Project,
        hit: Option<simplesim_core::FaceId>,
        (origin, dir): (Ray, Ray),
        step: f64,
    ) {
        match hit {
            Some(face) => match face_point(face) {
                Some(point) => self.use_point(point),
                None => {
                    self.note = None;
                    let id = BeamId(face.0);
                    if !self.picked.remove(&id) {
                        self.picked.insert(id);
                    }
                }
            },
            None => {
                let k = self.plane.fixed();
                let offset = match self.plane_offset(project) {
                    Ok(offset) => offset,
                    Err(why) => {
                        self.note = Some(why);
                        return;
                    }
                };
                let (o, d) = (origin.to_array(), dir.to_array());
                let t = (offset - f64::from(o[k])) / f64::from(d[k]);
                // Looking along the plane, or away from it, no place is meant.
                if !(d[k].abs() > 0.02 && t > 0.0) {
                    self.note = Some(
                        "The drawing plane is seen edge-on here. Turn the view, or choose \
                         another plane."
                            .into(),
                    );
                    return;
                }
                let step = if step > 0.0 { step } else { 1.0 };
                let mut at = [0.0; 3];
                for i in 0..3 {
                    let v = f64::from(o[i]) + t * f64::from(d[i]);
                    at[i] = (v / step).round() * step + 0.0;
                }
                at[k] = offset;
                self.place(Vec3::new(at[0], at[1], at[2]));
            }
        }
    }

    /// Deletes one line, and the points that were only its ends.
    pub fn delete_beam(&mut self, id: BeamId) {
        let Some(beam) = self.draft.beam(id).copied() else {
            return;
        };
        self.draft.beams.retain(|b| b.id != id);
        self.picked.remove(&id);
        for end in [beam.a, beam.b] {
            if !self.draft.beams.iter().any(|b| b.a == end || b.b == end) {
                self.draft.points.retain(|p| p.id != end);
                self.last = self.last.filter(|l| *l != end);
            }
        }
    }

    /// Deletes a point with the lines that end there.
    pub fn delete_point(&mut self, id: BeamPointId) {
        let gone: Vec<BeamId> = (self.draft.beams.iter())
            .filter(|b| b.a == id || b.b == id)
            .map(|b| b.id)
            .collect();
        self.draft.beams.retain(|b| !gone.contains(&b.id));
        self.picked.retain(|b| !gone.contains(b));
        self.draft.points.retain(|p| p.id != id);
        self.last = self.last.filter(|l| *l != id);
    }

    /// A point that lies on the middle of a line without being one of its ends.
    pub fn point_on_line(&self) -> Option<(BeamPointId, BeamId)> {
        self.draft.points.iter().find_map(|p| {
            self.draft.beams.iter().find_map(|b| {
                if b.a == p.id || b.b == p.id {
                    return None;
                }
                let (a, z) = self.draft.ends(b)?;
                let way = z.minus(a);
                let t = p.position.minus(a).dot(way) / way.dot(way);
                let foot = Vec3::new(a.x + t * way.x, a.y + t * way.y, a.z + t * way.z);
                (t > 0.0 && t < 1.0 && p.position.minus(foot).length() < SAME)
                    .then_some((p.id, b.id))
            })
        })
    }

    /// Divides the line at the point, so that they are joined.
    pub fn divide(&mut self, point: BeamPointId, beam: BeamId) {
        let Some(old) = self.draft.beam(beam).copied() else {
            return;
        };
        let second = Beam {
            id: BeamId(self.next_beam),
            a: point,
            b: old.b,
            hinge_a: false,
            line: None,
            ..old
        };
        self.next_beam += 1;
        if let Some(first) = self.draft.beams.iter_mut().find(|b| b.id == beam) {
            *first = Beam {
                b: point,
                hinge_b: false,
                ..old
            };
        }
        self.draft.beams.push(second);
    }

    /// Changes every picked line.
    fn each_picked(&mut self, change: impl Fn(&BeamFrame, &mut Beam)) {
        let frame = self.draft.clone();
        for beam in &mut self.draft.beams {
            if self.picked.contains(&beam.id) {
                change(&frame, beam);
            }
        }
    }

    /// Turns the section of the picked lines about their axis to `degrees` from the usual
    /// way up.
    pub fn turn_to(&mut self, degrees: f64) {
        self.each_picked(|frame, beam| {
            beam.direction = None;
            if degrees.rem_euclid(360.0).abs() < 1e-9 {
                return;
            }
            if let Some([x, y, _]) = frame.axes(beam) {
                let (s, c) = degrees.to_radians().sin_cos();
                let z = x.cross(y);
                beam.direction = Some(Vec3::new(
                    c * y.x + s * z.x,
                    c * y.y + s * z.y,
                    c * y.z + s * z.z,
                ));
            }
        });
    }

    /// "Turn": turns the picked lines to the typed angle, or says why not.
    pub fn turn_typed(&mut self) {
        self.turn_note = number_box::not_a_number(&self.turn);
        if let (None, Some(degrees)) = (&self.turn_note, value_of(&self.turn)) {
            self.turn_to(degrees);
        }
    }

    /// How far the section of a line is turned from the usual way up (degrees).
    pub fn turn_of(&self, beam: &Beam) -> f64 {
        let usual = Beam {
            direction: None,
            ..*beam
        };
        match (self.draft.axes(beam), self.draft.axes(&usual)) {
            (Some([x, y, _]), Some([_, y0, _])) => y0.cross(y).dot(x).atan2(y0.dot(y)).to_degrees(),
            _ => 0.0,
        }
    }

    /// Why a box of the list of points is not taken.
    fn bad_box(&self) -> Option<String> {
        self.draft.points.iter().find_map(|p| {
            let texts = self.texts.get(&p.id)?;
            let why = texts.iter().find_map(|t| number_box::not_a_number(t))?;
            Some(format!("Point {}: {why}", p.id.0))
        })
    }

    /// The commands OK applies (none when nothing changed), or why OK is off.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        if self.draft.name.trim().is_empty() {
            return Err("Give the beams a name.".into());
        }
        if let Some(why) = self.bad_box() {
            return Err(why);
        }
        if self.draft.beams.is_empty() && self.old.is_none() {
            return Err("Draw at least one line: add two points.".into());
        }
        let Some(old) = &self.old else {
            if self.flat {
                return Err(super::BEAMS_NOT_IN_2D.into());
            }
            // A project without a study gets one in the same undo step.
            return picks::plan(project, |g| {
                let study = match self.study {
                    Some(study) => study,
                    None => {
                        let made = g.apply(Command::NewStudy {
                            name: "Study 1".into(),
                            dimension: Dimension::Solid3d,
                            part: None,
                            section: None,
                        })?;
                        StudyId(made.created.first().copied().unwrap_or_default())
                    }
                };
                g.apply(Command::AddFrame {
                    name: self.draft.name.trim().to_owned(),
                    points: self.draft.points.clone(),
                    beams: self.draft.beams.clone(),
                    source: None,
                    studies: vec![study],
                })
                .map(drop)
            });
        };
        let frame = old.id;
        // Beams without a single line are not kept.
        if self.draft.beams.is_empty() {
            return trial(project, vec![Command::DeleteFrame { frame }]);
        }
        let new_points: Vec<BeamPoint> = (self.draft.points.iter())
            .filter(|p| old.point(p.id).is_none())
            .copied()
            .collect();
        let new_beams: Vec<Beam> = (self.draft.beams.iter())
            .filter(|b| old.beam(b.id).is_none())
            .copied()
            .collect();
        let changed: Vec<Beam> = (self.draft.beams.iter())
            .filter(|b| old.beam(b.id).is_some_and(|o| o != *b))
            .copied()
            .collect();
        let moved: Vec<BeamPoint> = (self.draft.points.iter())
            .filter(|p| old.point(p.id).is_some_and(|o| o.position != p.position))
            .copied()
            .collect();
        let gone_beams: Vec<BeamId> = (old.beams.iter())
            .filter(|b| self.draft.beam(b.id).is_none())
            .map(|b| b.id)
            .collect();
        let gone_points: Vec<BeamPointId> = (old.points.iter())
            .filter(|p| self.draft.point(p.id).is_none())
            .map(|p| p.id)
            .collect();
        let mut out = Vec::new();
        if !new_points.is_empty() || !new_beams.is_empty() {
            out.push(Command::AddBeams {
                frame,
                points: new_points,
                beams: new_beams,
            });
        }
        if !changed.is_empty() {
            out.push(Command::UpdateBeams {
                frame,
                beams: changed,
            });
        }
        if !moved.is_empty() {
            out.push(Command::MoveBeamPoints {
                frame,
                points: moved,
            });
        }
        if !gone_beams.is_empty() || !gone_points.is_empty() {
            out.push(Command::DeleteBeams {
                frame,
                beams: gone_beams,
                points: gone_points,
            });
        }
        if self.draft.name.trim() != old.name {
            out.push(Command::Rename {
                id: frame.0,
                name: self.draft.name.trim().to_owned(),
            });
        }
        trial(project, out)
    }

    /// OK's state.
    pub fn verdict(&self, project: &Project) -> Verdict {
        self.commands(project).map(|c| c.into_iter().next())
    }

    /// The name of the undo step.
    pub fn description(&self) -> String {
        match &self.old {
            Some(f) if self.draft.beams.is_empty() => format!("Delete beams '{}'", f.name),
            None => format!("Draw beams '{}'", self.draft.name.trim()),
            Some(f) => format!("Change beams '{}'", f.name),
        }
    }
}

/// The commands, or why the project would refuse them.
fn trial(project: &Project, commands: Vec<Command>) -> Result<Vec<Command>, String> {
    picks::plan(project, |g| {
        for command in commands {
            g.apply(command)?;
        }
        Ok(())
    })
}

/// The section chooser; true when another one was chosen.
fn section_choice(
    ui: &mut Ui,
    id: &str,
    project: &Project,
    current: &mut Option<CrossSectionId>,
    shown: &str,
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown)
        .width(170.0)
        .show_ui(ui, |ui| {
            for s in &project.cross_sections {
                if ui
                    .selectable_label(*current == Some(s.id), &s.name)
                    .clicked()
                {
                    *current = Some(s.id);
                    changed = true;
                }
            }
        });
    changed
}

fn section_name(project: &Project, id: Option<CrossSectionId>) -> String {
    id.and_then(|i| project.cross_section(i))
        .map_or_else(|| "none yet".to_owned(), |s| s.name.clone())
}

/// Draws the editor: OK and Cancel stay at the top, the rest scrolls below them.
pub fn draw(
    editor: &mut BeamEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    // What changed outside this function (a click in the view) is a step of its own.
    editor.settle(None);
    let click = header(ui, "Beams", verdict, HelpArea::Shells);
    let room = ui.available_height().max(20.0);
    egui::ScrollArea::vertical()
        .id_salt("beam_editor_body")
        .min_scrolled_height(20.0)
        .max_height(room)
        .auto_shrink([false, true])
        .show(ui, |ui| body(editor, project, ui, mode, room));
    let typing = ui.memory(|m| m.focused());
    editor.settle(typing);
    if typing.is_none() {
        editor.typing_in = None;
    }
    click
}

fn body(editor: &mut BeamEditor, project: &Project, ui: &mut Ui, mode: UiMode, room: f32) {
    let top = ui.cursor().top();
    let unit = project.display_units.unit_label(Quantity::Length);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut editor.draft.name).desired_width(160.0));
    });
    if let Some(text) = editor.goes_to(project) {
        ui.label(RichText::new(text).weak());
    }
    ui.add_space(4.0);
    ui.label(RichText::new("Add points").strong());
    ui.label(RichText::new("Click in the view, or type a point.").weak());
    ui.horizontal(|ui| {
        ui.label("Click on");
        egui::ComboBox::from_id_salt("beam_plane")
            .selected_text(editor.plane.label())
            .show_ui(ui, |ui| {
                for p in [Plane::Xy, Plane::Xz, Plane::Yz] {
                    ui.selectable_value(&mut editor.plane, p, p.label());
                }
            });
    });
    ui.horizontal(|ui| {
        ui.label(format!("at {} = ", ["X", "Y", "Z"][editor.plane.fixed()]));
        number_box::show(ui, &mut editor.plane_at, "0", 60.0);
        ui.label(unit);
    });
    if let Err(why) = editor.plane_offset(project) {
        ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
    }
    ui.horizontal_wrapped(|ui| {
        for (text, axis) in editor.typed.iter_mut().zip(["X", "Y", "Z"]) {
            ui.horizontal(|ui| {
                ui.label(axis);
                number_box::show(ui, text, "0", 42.0);
            });
        }
    });
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    if ui.button("Add point").clicked()
        || (enter && editor.typed.iter().any(|t| !t.trim().is_empty()))
    {
        editor.add_typed(project);
    }
    ui.checkbox(&mut editor.chain, "Join each new point to the one before");
    if let Some(last) = editor.last.filter(|_| editor.chain) {
        ui.horizontal(|ui| {
            ui.label(format!("The line goes on from point {}.", last.0));
            if ui.button("End the line").clicked() {
                editor.last = None;
            }
        });
    }
    if let Some(note) = &editor.note {
        ui.label(RichText::new(note).color(ui.visuals().warn_fg_color));
    }
    if let Some((point, beam)) = editor.point_on_line() {
        ui.label(
            RichText::new(format!(
                "Point {} lies on beam {} but is not joined to it.",
                point.0, beam.0
            ))
            .color(ui.visuals().warn_fg_color),
        );
        if ui.button(format!("Divide beam {} there", beam.0)).clicked() {
            editor.divide(point, beam);
        }
    }

    ui.separator();
    section_part(editor, project, ui, mode);
    ui.separator();
    // The list scrolls by itself: what is left of the panel, within sensible limits.
    let left = room - (ui.cursor().top() - top);
    egui::ScrollArea::vertical()
        .id_salt("beam_lists")
        .max_height(left.clamp(LIST_HEIGHT.0, LIST_HEIGHT.1))
        .auto_shrink([false, true])
        .show(ui, |ui| lists(editor, project, ui, unit));
}

/// The cross-section, and for picked lines the direction and the hinges.
fn section_part(editor: &mut BeamEditor, project: &Project, ui: &mut Ui, mode: UiMode) {
    editor.picked.retain(|b| editor.draft.beam(*b).is_some());
    let picked: Vec<Beam> = (editor.draft.beams.iter())
        .filter(|b| editor.picked.contains(&b.id))
        .copied()
        .collect();
    ui.label(RichText::new("Cross-section").strong());
    if picked.is_empty() {
        ui.label(RichText::new("For new lines. Click a line to change it alone.").weak());
        let shown = section_name(project, editor.section);
        section_choice(ui, "new_lines", project, &mut editor.section, &shown);
        if !editor.draft.beams.is_empty()
            && editor.section.is_some()
            && ui.button("Give it to all lines").clicked()
        {
            for b in &mut editor.draft.beams {
                b.section = editor.section;
            }
        }
    } else {
        ui.label(match picked.len() {
            1 => format!("Beam {} is picked.", picked[0].id.0),
            n => format!("{n} beams are picked."),
        });
        let first = picked[0].section;
        let same = picked.iter().all(|b| b.section == first);
        let shown = if same {
            section_name(project, first)
        } else {
            "several".to_owned()
        };
        let mut current = first.filter(|_| same);
        if section_choice(ui, "picked_lines", project, &mut current, &shown) {
            editor.each_picked(|_, b| b.section = current);
            editor.section = current;
        }
    }
    if ui.button("New cross-section…").clicked() {
        editor.request = Some(Request::NewSection);
    }
    let without = editor
        .draft
        .beams
        .iter()
        .filter(|b| b.section.is_none())
        .count();
    if without > 0 {
        ui.label(
            RichText::new(match without {
                1 => "1 line has no cross-section. The study cannot run until it has one.".into(),
                n => {
                    format!("{n} lines have no cross-section. The study cannot run until they do.")
                }
            })
            .color(ui.visuals().warn_fg_color),
        );
    }
    if picked.is_empty() {
        return;
    }
    // Turning and hinges are Advanced; what is set shows in Simple mode too.
    let advanced = mode == UiMode::Advanced;
    let turned = editor.turn_of(&picked[0]);
    if advanced || picked.iter().any(|b| b.direction.is_some()) {
        ui.add_space(4.0);
        ui.label(format!(
            "Section turned {}° about the line",
            (turned * 10.0).round() / 10.0 + 0.0
        ));
        ui.horizontal(|ui| {
            number_box::show(ui, &mut editor.turn, "degrees", 60.0);
            if ui.button("Turn").clicked() {
                editor.turn_typed();
            }
            if ui.button("Turn 90°").clicked() {
                editor.turn_note = None;
                editor.turn_to(turned + 90.0);
            }
        });
        if let Some(note) = &editor.turn_note {
            ui.label(RichText::new(note).color(ui.visuals().warn_fg_color));
        }
    }
    if advanced || picked.iter().any(|b| b.hinge_a || b.hinge_b) {
        ui.add_space(4.0);
        ui.label(RichText::new("Hinges (no bending moment passes)").strong());
        let mut a = picked.iter().all(|b| b.hinge_a);
        let mut b = picked.iter().all(|x| x.hinge_b);
        let (at_a, at_b) = match picked.as_slice() {
            [one] => (
                format!("Hinge at point {}", one.a.0),
                format!("Hinge at point {}", one.b.0),
            ),
            _ => ("Hinge at the start".into(), "Hinge at the end".into()),
        };
        if ui.checkbox(&mut a, at_a).changed() {
            editor.each_picked(|_, x| x.hinge_a = a);
        }
        if ui.checkbox(&mut b, at_b).changed() {
            editor.each_picked(|_, x| x.hinge_b = b);
        }
    }
}

/// The points with their places, and the lines.
fn lists(editor: &mut BeamEditor, project: &Project, ui: &mut Ui, unit: &str) {
    let mut delete_point = None;
    egui::CollapsingHeader::new(format!("Points ({})", editor.draft.points.len()))
        .id_salt("beam_points")
        .show(ui, |ui| {
            ui.label(RichText::new(format!("X, Y, Z in {unit}")).weak());
            for p in &mut editor.draft.points {
                let places = p.position.to_array().map(|v| shown(project, v));
                let texts = editor.texts.entry(p.id).or_insert_with(|| places.clone());
                // An entry that stands for another place was overtaken (undo, a new frame).
                // One that is no number stays, with the reason, until it is corrected.
                let stands =
                    |i: usize| value_of(&texts[i]).is_none_or(|v| Some(v) == value_of(&places[i]));
                let typing = ui.memory(|m| m.focused()).is_some();
                if !typing && !(0..3).all(stands) {
                    *texts = places.clone();
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}", p.id.0));
                    let mut at = p.position.to_array();
                    for i in 0..3 {
                        let r = number_box::show(ui, &mut texts[i], "", 52.0);
                        if r.changed()
                            && let Some(v) = value_of(&texts[i])
                        {
                            at[i] = project.display_units.from_display(Quantity::Length, v);
                        }
                    }
                    p.position = Vec3::new(at[0], at[1], at[2]);
                    if ui.small_button("×").clicked() {
                        delete_point = Some(p.id);
                    }
                });
            }
        });
    let mut delete_beam = None;
    egui::CollapsingHeader::new(format!("Lines ({})", editor.draft.beams.len()))
        .id_salt("beam_lines")
        .default_open(true)
        .show(ui, |ui| {
            for b in &editor.draft.beams {
                ui.horizontal(|ui| {
                    let text = format!("Beam {}: points {} – {}", b.id.0, b.a.0, b.b.0);
                    let on = editor.picked.contains(&b.id);
                    if ui.selectable_label(on, text).clicked() && !editor.picked.remove(&b.id) {
                        editor.picked.insert(b.id);
                    }
                    if ui.small_button("×").clicked() {
                        delete_beam = Some(b.id);
                    }
                });
            }
        });
    if let Some(why) = editor.bad_box() {
        ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
    }
    if let Some(id) = delete_point {
        editor.delete_point(id);
    }
    if let Some(id) = delete_beam {
        editor.delete_beam(id);
    }
}

/// Keeps the view drawing while the editor is open.
pub fn repaint(ctx: &Context) {
    ctx.request_repaint_after(std::time::Duration::from_millis(200));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;

    fn section(doc: &mut Document) -> CrossSectionId {
        let made = doc
            .apply(Command::AddCrossSection {
                name: "Bar".into(),
                shape: simplesim_core::cross_section::SectionShape::RoundBar { diameter: 10.0 },
            })
            .unwrap();
        CrossSectionId(made.created[0])
    }

    fn apply(doc: &mut Document, editor: &BeamEditor) {
        let commands = editor.commands(doc.project()).unwrap();
        let text = editor.description();
        doc.apply_group(text, |g| {
            for c in commands {
                g.apply(c)?;
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn typed_points_make_lines_and_every_ok_is_one_undo_step() {
        let mut doc = Document::new();
        let bar = section(&mut doc);
        let study = doc.active_study().unwrap().clone();
        let empty = doc.project().clone();
        let mut editor = BeamEditor::new(doc.project(), Some(&study));
        assert!(editor.commands(doc.project()).is_err(), "nothing drawn yet");
        for point in [["0", "0", "0"], ["0", "0", "500"], ["300", "", "500"]] {
            editor.typed = point.map(str::to_owned);
            editor.add_typed(doc.project());
        }
        assert_eq!(
            (editor.draft.points.len(), editor.draft.beams.len()),
            (3, 2)
        );
        assert!(editor.draft.beams.iter().all(|b| b.section == Some(bar)));
        apply(&mut doc, &editor);
        let drawn = doc.project().clone();
        let id = drawn.frames[0].id;
        assert!(doc.active_study().unwrap().has_frame(id));
        doc.undo().unwrap();
        assert_eq!(doc.project(), &empty);
        doc.redo().unwrap();

        // Change: move a point, add a line, delete one, set a hinge and turn a section.
        let study = doc.active_study().unwrap().clone();
        let mut editor = BeamEditor::edit(doc.project(), Some(&study), id).unwrap();
        assert_eq!(editor.commands(doc.project()).unwrap(), Vec::new());
        editor.draft.points[2].position = Vec3::new(400.0, 0.0, 500.0);
        editor.last = Some(BeamPointId(3));
        editor.place(Vec3::new(400.0, 0.0, 0.0));
        editor.delete_beam(BeamId(1));
        editor.picked = BTreeSet::from([BeamId(2)]);
        editor.each_picked(|_, b| b.hinge_a = true);
        editor.turn_to(90.0);
        assert!((editor.turn_of(editor.draft.beam(BeamId(2)).unwrap()) - 90.0).abs() < 1e-9);
        apply(&mut doc, &editor);
        let frame = doc.project().frame(id).unwrap();
        let numbers: Vec<u32> = frame.beams.iter().map(|b| b.id.0).collect();
        assert_eq!(numbers, [2, 3]);
        assert_eq!(frame.points.len(), 3, "point 1 had only the deleted line");
        assert!(frame.beams[0].hinge_a && frame.beams[0].direction.is_some());
        doc.undo().unwrap();
        assert_eq!(doc.project(), &drawn);
    }

    #[test]
    fn a_point_on_the_middle_of_a_line_can_be_joined_to_it() {
        let mut doc = Document::new();
        section(&mut doc);
        let study = doc.active_study().unwrap().clone();
        let mut editor = BeamEditor::new(doc.project(), Some(&study));
        editor.place(Vec3::new(0.0, 0.0, 0.0));
        editor.place(Vec3::new(100.0, 0.0, 0.0));
        editor.last = None;
        editor.place(Vec3::new(50.0, 0.0, 0.0));
        editor.place(Vec3::new(50.0, 0.0, 80.0));
        let (point, beam) = editor.point_on_line().unwrap();
        editor.divide(point, beam);
        assert_eq!(editor.draft.beams.len(), 3);
        assert_eq!(editor.point_on_line(), None);
        assert!(editor.commands(doc.project()).is_ok());
    }

    #[test]
    fn a_click_puts_a_rounded_point_on_the_drawing_plane() {
        let doc = Document::new();
        let study = doc.active_study().unwrap();
        let mut editor = BeamEditor::new(doc.project(), Some(study));
        editor.plane_at = "20".into();
        let down = (Ray::new(12.4, 3.6, 500.0), Ray::new(0.0, 0.0, -1.0));
        editor.clicked(doc.project(), None, down, 1.0);
        assert_eq!(editor.draft.points[0].position, Vec3::new(12.0, 4.0, 20.0));
        // Along the plane there is no place to put it.
        let along = (Ray::new(0.0, 0.0, 30.0), Ray::new(1.0, 0.0, 0.0));
        editor.clicked(doc.project(), None, along, 1.0);
        assert_eq!(editor.draft.points.len(), 1);
        assert!(editor.note.is_some());
    }
}
