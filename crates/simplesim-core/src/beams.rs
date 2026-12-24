//! Frames of beams: points joined by straight beams with a cross-section (file format
//! version 12; owner decisions 2026-12-23, `docs/UI.md`, 0.9.6).
//!
//! # The data
//! A [`BeamFrame`] is an object of the project beside its parts. Its points and beams have
//! numbers of their own, given by whoever makes them ([`BeamFrame::next_point`],
//! [`BeamFrame::next_beam`]), as faces have in a part. Beams that share a point are joined
//! stiffly there, unless an end is a hinge. Positions are in the project's axes (mm). A study
//! holds frames beside its parts, or frames only ([`crate::Study::frames`]).
//!
//! # Section axes
//! x runs along the beam from its point `a` to its point `b`; y is the section's first axis;
//! z = x × y. [`Beam::direction`] says where y points and is made square to x. Without one y
//! points up, and for an upright beam (within 1°) along X. The outline of a section is in
//! (y, z), see [`crate::cross_section`].
//!
//! # Frames from a CAD file
//! The lines of the file are kept in [`FrameSource`], and [`Beam::line`] says which one a beam
//! came from. A curved line is a chain of straight beams, one after the other in the list and
//! along the line. When the user moves a point of a line, gives a beam other ends, or deletes
//! one beam of a chain, the beams of that line become drawn ones: they no longer follow the
//! file.
//!
//! [`replace_file`] brings in a changed file. Lines are found again as edges of a part are
//! ([`crate::reimport::match_edges`]):
//! - the beams of a line found again get their new place and keep their section, direction and
//!   hinges, and their numbers when there are as many as before. A line that is now cut into
//!   another number of beams gets new numbers; a load on all its beams stays on all of them,
//!   one on some of them needs beams again, and a hinge inside the line is gone
//!   ([`FrameReport::hinges_lost`]);
//! - the beams of a line that is gone are removed; a new line gives beams without a section;
//! - a line whose beams the user deleted or changed into drawn ones stays out;
//! - drawn beams stay, and follow the points that they share with the file's lines.

use crate::assembly::GAP_LIMIT_MIN;
use crate::command::{CommandError, Effects};
use crate::geom::Vec3;
use crate::ids::*;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Points joined by beams.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeamFrame {
    /// Id.
    pub id: FrameId,
    /// Name.
    pub name: String,
    /// The points.
    pub points: Vec<BeamPoint>,
    /// The beams.
    pub beams: Vec<Beam>,
    /// The CAD file it came from; `None`: drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<FrameSource>,
}

/// A point of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BeamPoint {
    /// Its number in the frame.
    pub id: BeamPointId,
    /// Where it is (mm).
    pub position: Vec3,
}

/// A straight beam between two points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Beam {
    /// Its number in the frame.
    pub id: BeamId,
    /// The point where it starts.
    pub a: BeamPointId,
    /// The point where it ends.
    pub b: BeamPointId,
    /// Its cross-section; `None`: not chosen yet, which stops a run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<CrossSectionId>,
    /// Where the section's first axis points (any length; made square to the beam). `None`:
    /// up, or along X for an upright beam.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Vec3>,
    /// The end at `a` is a hinge: it passes on no bending moment (about either section axis).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hinge_a: bool,
    /// The same for the end at `b`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hinge_b: bool,
    /// The line of the CAD file it came from ([`FrameSource::lines`]); `None`: drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<PartEdgeId>,
}

/// The CAD file of a frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameSource {
    /// The embedded file.
    pub step: StepFile,
    /// The lines (straight or curved) of the file, with the facts of a part's edges.
    pub lines: Arc<Vec<PartEdge>>,
}

impl Beam {
    /// A drawn beam without a cross-section.
    pub fn new(id: BeamId, a: BeamPointId, b: BeamPointId) -> Self {
        Self {
            id,
            a,
            b,
            section: None,
            direction: None,
            hinge_a: false,
            hinge_b: false,
            line: None,
        }
    }
}

impl BeamFrame {
    /// Finds a point by its number.
    pub fn point(&self, id: BeamPointId) -> Option<&BeamPoint> {
        self.points.iter().find(|p| p.id == id)
    }

    /// Finds a beam by its number.
    pub fn beam(&self, id: BeamId) -> Option<&Beam> {
        self.beams.iter().find(|b| b.id == id)
    }

    /// A number for a new point.
    pub fn next_point(&self) -> BeamPointId {
        BeamPointId(self.points.iter().map(|p| p.id.0).max().unwrap_or(0) + 1)
    }

    /// A number for a new beam.
    pub fn next_beam(&self) -> BeamId {
        BeamId(self.beams.iter().map(|b| b.id.0).max().unwrap_or(0) + 1)
    }

    /// The two ends of a beam (mm).
    pub fn ends(&self, beam: &Beam) -> Option<(Vec3, Vec3)> {
        Some((self.point(beam.a)?.position, self.point(beam.b)?.position))
    }

    /// Length of a beam (mm).
    pub fn length(&self, beam: &Beam) -> Option<f64> {
        self.ends(beam).map(|(a, b)| b.minus(a).length())
    }

    /// The local axes x, y and z of a beam (unit vectors, see the module text). `None` when
    /// it has no length or its direction is along it.
    pub fn axes(&self, beam: &Beam) -> Option<[Vec3; 3]> {
        let (a, b) = self.ends(beam)?;
        let x = b.minus(a).normalized()?;
        let y = match beam.direction {
            Some(d) => square_to(d, x)?,
            None => {
                square_to(PartAxis::Z.unit(), x).or_else(|| square_to(PartAxis::X.unit(), x))?
            }
        };
        Some([x, y, x.cross(y)])
    }

    /// The beams of a CAD line, in order along it.
    pub fn beams_of_line(&self, line: PartEdgeId) -> Vec<&Beam> {
        self.beams.iter().filter(|b| b.line == Some(line)).collect()
    }
}

/// `d` made square to the unit vector `x`; `None` when it is zero or within 1° of `x`.
fn square_to(d: Vec3, x: Vec3) -> Option<Vec3> {
    let d = d.normalized()?;
    if d.cross(x).length() < crate::orthotropic::PARALLEL_LIMIT_DEG.to_radians().sin() {
        return None;
    }
    let along = d.dot(x);
    Vec3::new(d.x - along * x.x, d.y - along * x.y, d.z - along * x.z).normalized()
}

impl Study {
    /// The frames of beams that the study analyses.
    pub fn frames(&self) -> &[FrameId] {
        &self.assembly.frames
    }

    /// True when the study analyses this frame.
    pub fn has_frame(&self, frame: FrameId) -> bool {
        self.assembly.frames.contains(&frame)
    }
}

impl Project {
    /// The material of a frame in `study`: its own, else the study's. `None` when neither is
    /// chosen.
    pub fn frame_material(&self, study: &Study, frame: FrameId) -> Option<&Material> {
        let cell = self.material_cell(study.material_cell)?;
        match cell.own_frames.iter().find(|o| o.frame == frame) {
            Some(o) => self.material(o.material),
            None => self.material(cell.material?),
        }
    }

    pub(crate) fn frame_name(&self, id: FrameId) -> String {
        self.frame(id)
            .map_or_else(|| id.to_string(), |f| f.name.clone())
    }
}

// ---------------------------------------------------------------------------------
// Checks.

/// The points of beams that follow each other; `None` when they do not.
fn chain_points<'a>(beams: impl IntoIterator<Item = &'a Beam>) -> Option<Vec<BeamPointId>> {
    let mut out: Vec<BeamPointId> = Vec::new();
    for b in beams {
        match out.last() {
            None => out.push(b.a),
            Some(last) if *last == b.a => {}
            Some(_) => return None,
        }
        out.push(b.b);
    }
    Some(out)
}

fn check_frame(p: &Project, f: &BeamFrame, out: &mut Vec<String>) {
    let who = format!("Beams '{}'", f.name);
    let mut points = BTreeSet::new();
    for x in &f.points {
        if !points.insert(x.id) {
            out.push(format!("{who} has point {} twice.", x.id.0));
        }
        if !x.position.to_array().into_iter().all(f64::is_finite) {
            out.push(format!(
                "{who}: the position of point {} must be numbers.",
                x.id.0
            ));
        }
    }
    let mut beams = BTreeSet::new();
    for b in &f.beams {
        let beam = format!("Beam {} of beams '{}'", b.id.0, f.name);
        if !beams.insert(b.id) {
            out.push(format!("{who} has beam {} twice.", b.id.0));
        }
        if let Some(missing) = [b.a, b.b].into_iter().find(|x| !points.contains(x)) {
            out.push(format!(
                "{beam} ends at point {}, which does not exist.",
                missing.0
            ));
            continue;
        }
        // Also true when a position is not a number, which is reported above.
        if f.length(b).is_some_and(|l| l < GAP_LIMIT_MIN) {
            out.push(format!(
                "{beam} has no length: its two ends are at the same place."
            ));
        } else if f.axes(b).is_none() && f.length(b).is_some_and(f64::is_finite) {
            out.push(format!(
                "{beam}: the direction of its section points along the beam. Give one across it."
            ));
        }
        if let Some(s) = b.section
            && p.cross_section(s).is_none()
        {
            out.push(format!(
                "{beam} uses cross-section {s}, which does not exist."
            ));
        }
        if let Some(line) = b.line {
            let known = (f.source.as_ref()).is_some_and(|s| s.lines.iter().any(|l| l.id == line));
            if !known {
                out.push(format!(
                    "{beam} came from line {}, which is not in its CAD file.",
                    line.0
                ));
            }
        }
    }
    let lines: BTreeSet<PartEdgeId> = f.beams.iter().filter_map(|b| b.line).collect();
    for line in lines {
        if chain_points(f.beams_of_line(line)).is_none() {
            out.push(format!(
                "{who}: the beams of line {} of its CAD file do not follow each other.",
                line.0
            ));
        }
    }
}

/// The checks of `Project::validate`.
pub(crate) fn check(p: &Project, out: &mut Vec<String>) {
    for c in &p.cross_sections {
        if let Some(why) = c.shape.problem() {
            out.push(format!("Cross-section '{}': {why}.", c.name));
        }
    }
    for f in &p.frames {
        check_frame(p, f, out);
    }
    for c in &p.material_cells {
        let mut seen = BTreeSet::new();
        for o in &c.own_frames {
            if p.frame(o.frame).is_none() {
                out.push(format!(
                    "Material cell '{}' uses beams {}, which do not exist.",
                    c.name, o.frame
                ));
            }
            if p.material(o.material).is_none() {
                out.push(format!(
                    "Material cell '{}' uses material {}, which does not exist.",
                    c.name, o.material
                ));
            }
            if !seen.insert(o.frame) {
                out.push(format!(
                    "Material cell '{}' has two materials for beams '{}'.",
                    c.name,
                    p.frame_name(o.frame)
                ));
            }
        }
    }
    for s in &p.studies {
        let mut seen = BTreeSet::new();
        for id in s.frames() {
            if p.frame(*id).is_none() {
                out.push(format!(
                    "Study '{}' uses beams {id}, which do not exist.",
                    s.name
                ));
            }
            if !seen.insert(*id) {
                out.push(format!(
                    "Study '{}' has beams '{}' twice.",
                    s.name,
                    p.frame_name(*id)
                ));
            }
        }
        if s.dimension.is_2d() && !s.frames().is_empty() {
            out.push(format!(
                "Study '{}' is 2D, and beams only work in 3D. Use a 3D study for them.",
                s.name
            ));
        }
    }
}

/// What must be fixed before a study with this frame can run, as whole sentences (empty =
/// fine).
pub fn problems(f: &BeamFrame) -> Vec<String> {
    let name = &f.name;
    if f.beams.is_empty() {
        return vec![format!(
            "Beams '{name}' have no lines. Draw a beam between two points."
        )];
    }
    let mut out = Vec::new();
    match f.beams.iter().filter(|b| b.section.is_none()).count() {
        0 => {}
        1 => out.push(format!(
            "1 beam of beams '{name}' has no cross-section. Choose one."
        )),
        n => out.push(format!(
            "{n} beams of beams '{name}' have no cross-section. Choose one."
        )),
    }
    out
}

/// Points of a frame at the same place that are not one point, so that the beams there are
/// not joined: one line each pair of neighbours.
pub(crate) fn double_points(f: &BeamFrame) -> Vec<String> {
    let used: BTreeSet<BeamPointId> = f.beams.iter().flat_map(|b| [b.a, b.b]).collect();
    let mut points: Vec<&BeamPoint> = f.points.iter().filter(|p| used.contains(&p.id)).collect();
    points.sort_by(|a, b| a.position.x.total_cmp(&b.position.x).then(a.id.cmp(&b.id)));
    let mut out = Vec::new();
    for (i, a) in points.iter().enumerate() {
        let near = points[i + 1..]
            .iter()
            .take_while(|b| b.position.x - a.position.x < GAP_LIMIT_MIN);
        for b in near.filter(|b| b.position.minus(a.position).length() < GAP_LIMIT_MIN) {
            out.push(format!(
                "Points {} and {} of beams '{}' are at the same place, but the beams there are \
                 not joined. Let the beams end at the same point.",
                a.id.min(b.id).0,
                a.id.max(b.id).0,
                f.name
            ));
        }
    }
    out
}

/// Loads and fixtures of a study on points that no beam ends at.
pub(crate) fn lonely_points(p: &Project, s: &Study) -> Vec<String> {
    let mut out = Vec::new();
    let mut look = |who: String, t: &Target| {
        let Target::BeamPoints { frame, points } = t else {
            return;
        };
        let Some(f) = p.frame(*frame) else { return };
        for id in points {
            if !f.beams.iter().any(|b| b.a == *id || b.b == *id) {
                out.push(format!(
                    "{who} is on point {} of beams '{}', where no beam ends.",
                    id.0, f.name
                ));
            }
        }
    };
    if let Some(c) = p.fixture_cell(s.fixture_cell) {
        for f in c.fixtures.iter().filter(|f| !f.suppressed) {
            look(format!("Fixture '{}'", f.name), &f.target);
        }
    }
    if let Some(c) = p.load_cell(s.load_cell) {
        for l in c.loads.iter().filter(|l| !l.suppressed) {
            look(format!("Load '{}'", l.name), &l.target);
        }
    }
    out
}

// ---------------------------------------------------------------------------------
// Commands.

fn rejected(msg: impl Into<String>) -> CommandError {
    CommandError::Rejected(msg.into())
}

fn missing(kind: &'static str, id: u64) -> CommandError {
    CommandError::NotFound { kind, id }
}

fn get_mut(p: &mut Project, id: FrameId) -> Result<&mut BeamFrame, CommandError> {
    p.frame_mut(id).ok_or_else(|| missing("set of beams", id.0))
}

fn touch(p: &Project, frame: FrameId, fx: &mut Effects) {
    fx.touched
        .extend(crate::command::studies_with(p, |s| s.has_frame(frame)));
}

/// `Command::AddFrame`.
pub(crate) fn add(
    p: &mut Project,
    name: &str,
    (points, beams): (&[BeamPoint], &[Beam]),
    source: Option<&FrameSource>,
    studies: &[StudyId],
    fx: &mut Effects,
) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(rejected("Give the beams a name."));
    }
    let id = FrameId(p.allocate_id());
    p.frames.push(BeamFrame {
        id,
        name: name.trim().to_string(),
        points: points.to_vec(),
        beams: beams.to_vec(),
        source: source.cloned(),
    });
    fx.created.push(id.0);
    for study in studies {
        let s = p
            .study_mut(*study)
            .ok_or_else(|| missing("study", study.0))?;
        s.assembly.frames.push(id);
        fx.touched.push(*study);
    }
    Ok(())
}

/// `Command::AddBeams`.
pub(crate) fn add_beams(
    p: &mut Project,
    frame: FrameId,
    points: &[BeamPoint],
    beams: &[Beam],
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let f = get_mut(p, frame)?;
    f.points.extend(points);
    // A beam drawn in the window does not come from a line of the file.
    f.beams
        .extend(beams.iter().map(|b| Beam { line: None, ..*b }));
    // Nothing uses a new point without a beam yet, so results stay as they are.
    if !beams.is_empty() {
        touch(p, frame, fx);
    }
    Ok(())
}

/// Turns the beams of these lines into drawn ones. Gives the note about it, if there are any.
fn detach(f: &mut BeamFrame, lines: &BTreeSet<PartEdgeId>) -> Option<String> {
    let mut cut = Vec::new();
    for b in &mut f.beams {
        if b.line.is_some_and(|l| lines.contains(&l)) {
            b.line = None;
            cut.push(b.id.0.to_string());
        }
    }
    let (list, name) = (crate::command::join_and(&cut), &f.name);
    match cut.len() {
        0 => None,
        1 => Some(format!(
            "Beam {list} of beams '{name}' no longer follows its line in the CAD file: it stays as \
             it is when the file is replaced."
        )),
        _ => Some(format!(
            "Beams {list} of beams '{name}' no longer follow their line in the CAD file: they stay \
             as they are when the file is replaced."
        )),
    }
}

/// `Command::MoveBeamPoints`.
pub(crate) fn move_points(
    p: &mut Project,
    frame: FrameId,
    points: &[BeamPoint],
    fx: &mut Effects,
) -> Result<(), CommandError> {
    // Points that something uses; the others change no result.
    let on = (crate::command::all_targets(p).into_iter()).filter_map(|(_, t)| match t {
        Target::BeamPoints { frame: on, points } if *on == frame => Some(points),
        _ => None,
    });
    let mut used: BTreeSet<BeamPointId> = on.flatten().copied().collect();
    let f = get_mut(p, frame)?;
    used.extend(f.beams.iter().flat_map(|b| [b.a, b.b]));
    let mut lines = BTreeSet::new();
    let mut matters = false;
    for new in points {
        let old = (f.points.iter_mut().find(|x| x.id == new.id))
            .ok_or_else(|| missing("beam point", new.id.0.into()))?;
        if old.position == new.position {
            continue;
        }
        old.position = new.position;
        matters |= used.contains(&new.id);
        let there = f.beams.iter().filter(|b| b.a == new.id || b.b == new.id);
        lines.extend(there.filter_map(|b| b.line));
    }
    fx.notes.extend(detach(f, &lines));
    if matters {
        touch(p, frame, fx);
    }
    Ok(())
}

/// `Command::UpdateBeams`.
pub(crate) fn update_beams(
    p: &mut Project,
    frame: FrameId,
    beams: &[Beam],
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let f = get_mut(p, frame)?;
    let mut lines = BTreeSet::new();
    for new in beams {
        let old = (f.beams.iter_mut().find(|x| x.id == new.id))
            .ok_or_else(|| missing("beam", new.id.0.into()))?;
        let line = old.line;
        if (old.a, old.b) != (new.a, new.b) {
            lines.extend(line);
        }
        *old = Beam { line, ..*new };
    }
    fx.notes.extend(detach(f, &lines));
    touch(p, frame, fx);
    Ok(())
}

/// `Command::DeleteFrame`.
pub(crate) fn delete_frame(
    p: &mut Project,
    frame: FrameId,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let f = p
        .frame(frame)
        .ok_or_else(|| missing("set of beams", frame.0))?;
    let on_it = |t: &Target| {
        matches!(t, Target::Beams { frame: on, .. } | Target::BeamPoints { frame: on, .. }
            if *on == frame)
    };
    // A joint that a search found goes with its beams.
    let found: Vec<&Target> = (p.studies.iter())
        .flat_map(|s| &s.assembly.joints)
        .filter(|j| !j.by_hand)
        .flat_map(|j| [&j.a, &j.b])
        .collect();
    let mut users: Vec<String> = Vec::new();
    for (who, t) in crate::command::all_targets(p) {
        if on_it(t) && !found.iter().any(|x| std::ptr::eq(*x, t)) && !users.contains(&who) {
            users.push(who);
        }
    }
    for d in &p.design_studies {
        let crate::design::DesignParameter::CrossSection { cross_section, .. } = d.parameter else {
            continue;
        };
        let uses = |f: &BeamFrame| f.beams.iter().any(|b| b.section == Some(cross_section));
        let only_here = (p.study(d.study)).is_some_and(|s| {
            s.has_frame(frame)
                && !(s.frames().iter())
                    .filter(|x| **x != frame)
                    .any(|x| p.frame(*x).is_some_and(uses))
        });
        if only_here && uses(f) {
            users.push(format!("design study '{}'", d.name));
        }
    }
    if !users.is_empty() {
        return Err(CommandError::InUse(format!(
            "Beams '{}' are used by {}. Remove those uses first.",
            f.name,
            crate::command::join_and(&users)
        )));
    }
    touch(p, frame, fx);
    for s in &mut p.studies {
        s.assembly.frames.retain(|x| *x != frame);
        (s.assembly.joints).retain(|j| !on_it(&j.a) && !on_it(&j.b));
    }
    for c in &mut p.material_cells {
        c.own_frames.retain(|o| o.frame != frame);
    }
    p.frames.retain(|x| x.id != frame);
    Ok(())
}

/// `Command::DeleteBeams`.
pub(crate) fn delete_beams(
    p: &mut Project,
    frame: FrameId,
    beams: &[BeamId],
    points: &[BeamPointId],
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let f = p
        .frame(frame)
        .ok_or_else(|| missing("set of beams", frame.0))?;
    if let Some(id) = beams.iter().find(|id| f.beam(**id).is_none()) {
        return Err(missing("beam", id.0.into()));
    }
    if let Some(id) = points.iter().find(|id| f.point(**id).is_none()) {
        return Err(missing("beam point", id.0.into()));
    }
    let name = f.name.clone();
    for id in points {
        let mut there = (f.beams.iter()).filter(|b| b.a == *id || b.b == *id);
        if let Some(b) = there.find(|b| !beams.contains(&b.id)) {
            return Err(CommandError::InUse(format!(
                "Point {} of beams '{name}' is an end of beam {}. Delete that beam too.",
                id.0, b.id.0
            )));
        }
    }
    // The joints that a search finds again, by themselves: names need not differ.
    let automatic: Vec<&Target> = (p.studies.iter())
        .flat_map(|s| &s.assembly.joints)
        .filter(|j| !j.by_hand)
        .flat_map(|j| [&j.a, &j.b])
        .collect();
    let found_again = |t: &Target| automatic.iter().any(|x| std::ptr::eq(*x, t));
    for (who, t) in crate::command::all_targets(p) {
        let used = match t {
            Target::Beams {
                frame: on,
                beams: x,
            } if *on == frame => (x.iter())
                .find(|id| beams.contains(id))
                .map(|id| format!("Beam {}", id.0)),
            Target::BeamPoints {
                frame: on,
                points: x,
            } if *on == frame => (x.iter())
                .find(|id| points.contains(id))
                .map(|id| format!("Point {}", id.0)),
            _ => None,
        };
        if let Some(what) = used.filter(|_| !found_again(t)) {
            return Err(CommandError::InUse(format!(
                "{what} of beams '{name}' is used by {who}. Remove that use first."
            )));
        }
    }
    let f = get_mut(p, frame)?;
    let gone = f.beams.iter().filter(|b| beams.contains(&b.id));
    let lines: BTreeSet<PartEdgeId> = gone.filter_map(|b| b.line).collect();
    f.beams.retain(|b| !beams.contains(&b.id));
    f.points.retain(|x| !points.contains(&x.id));
    fx.notes.extend(detach(f, &lines));
    // Only automatic joints are left on them. They are found again.
    let mut matters = !beams.is_empty();
    for (owner, t) in crate::split::owned_targets_mut(p) {
        let before = match t {
            Target::Beams { beams, .. } => beams.len(),
            Target::BeamPoints { points, .. } => points.len(),
            _ => continue,
        };
        let after = match t {
            Target::Beams {
                frame: on,
                beams: x,
            } if *on == frame => {
                x.retain(|id| !beams.contains(id));
                x.len()
            }
            Target::BeamPoints {
                frame: on,
                points: x,
            } if *on == frame => {
                x.retain(|id| !points.contains(id));
                x.len()
            }
            _ => before,
        };
        matters |= after < before;
        if after < before && !owner.untouched {
            fx.notes.push(if after == 0 {
                format!(
                    "{} was only on what is deleted. It is kept: pick what it joins again or \
                     delete it.",
                    owner.who
                )
            } else {
                format!("{} lost what is deleted.", owner.who)
            });
        }
    }
    if matters {
        touch(p, frame, fx);
    }
    Ok(())
}

/// The new version of a frame's CAD file, as the CAD reader gives it: its lines, and the
/// points and beams made from them, every beam with its line and numbered in any way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewFrameFile {
    /// The file.
    pub step: StepFile,
    /// Its lines.
    pub lines: Vec<PartEdge>,
    /// The points of the beams.
    pub points: Vec<BeamPoint>,
    /// The beams, those of one line in order along it.
    pub beams: Vec<Beam>,
}

/// What a changed CAD file does to a frame, to show before it is applied.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameReport {
    /// How many lines the old file had.
    pub lines_before: usize,
    /// How many of them are in the new file.
    pub lines_found: usize,
    /// How many lines the new file has.
    pub lines_after: usize,
    /// Beams whose line is gone.
    pub beams_removed: usize,
    /// Lines that are new and become beams without a cross-section.
    pub lines_new: usize,
    /// Lines that stay out, as the user deleted their beams or made them drawn ones.
    pub lines_left_out: usize,
    /// Lines cut into another number of beams, whose beams did not all have the same section
    /// and direction: both must be chosen again.
    pub sections_unset: usize,
    /// Hinges inside a line that is now cut into another number of beams, as (beam, point) of
    /// the old frame: there is no such end any more, so they are gone.
    pub hinges_lost: Vec<(BeamId, BeamPointId)>,
    /// One line for each fixture, load and joint that loses beams or points.
    pub items: Vec<String>,
}

impl FrameReport {
    /// Plain-English lines for the window and the command line.
    pub fn lines(&self) -> Vec<String> {
        let count = |n: usize, one: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {one}s")
            }
        };
        let mut out = vec![format!(
            "{} of {} found in the new file, which has {}.",
            self.lines_found,
            count(self.lines_before, "line"),
            count(self.lines_after, "line")
        )];
        if self.beams_removed > 0 {
            let n = count(self.beams_removed, "beam");
            let verb = if self.beams_removed == 1 { "is" } else { "are" };
            out.push(format!("{n} {verb} removed, because the line is gone."));
        }
        if self.lines_new > 0 {
            let n = count(self.lines_new, "new line");
            out.push(format!("{n} added as beams without a cross-section."));
        }
        if self.lines_left_out > 0 {
            let n = count(self.lines_left_out, "line");
            out.push(format!(
                "{n} left out, because you deleted or redrew the beams."
            ));
        }
        if self.sections_unset > 0 {
            let n = count(self.sections_unset, "line");
            out.push(format!(
                "{n} now cut into another number of beams: choose the cross-section and its \
                 direction again."
            ));
        }
        for (beam, point) in &self.hinges_lost {
            out.push(format!(
                "The hinge of beam {} at point {} is gone, because its line is now cut into \
                 another number of beams. Set it again where it must be.",
                beam.0, point.0
            ));
        }
        out.extend(self.items.iter().cloned());
        out
    }
}

/// Works out what `Command::ReplaceFrameFile` with this file would do, without changing
/// anything.
pub fn plan(project: &Project, frame: FrameId, new: &NewFrameFile) -> Result<FrameReport, String> {
    let mut trial = project.clone();
    replace_file(&mut trial, frame, new, &mut Effects::default()).map_err(|e| e.to_string())
}

/// Which old beams and points are which new ones.
#[derive(Default)]
struct Followed {
    /// Beams that keep their number.
    same: BTreeSet<BeamId>,
    /// Chains with another number of beams: all the old ones become all the new ones.
    chains: Vec<(Vec<BeamId>, Vec<BeamId>)>,
    points: BTreeSet<BeamPointId>,
}

impl Followed {
    /// The beams of a target after the change, and whether any was lost.
    fn beams(&self, old: &[BeamId]) -> (Vec<BeamId>, bool) {
        let mut out: Vec<BeamId> = Vec::new();
        let mut lost = false;
        for id in old {
            let chain = (self.chains.iter())
                .find(|(was, _)| was.contains(id) && was.iter().all(|x| old.contains(x)));
            let now: &[BeamId] = match chain {
                Some((_, now)) => now,
                None if self.same.contains(id) => std::slice::from_ref(id),
                None => {
                    lost = true;
                    continue;
                }
            };
            out.extend(
                now.iter()
                    .filter(|x| !out.contains(x))
                    .copied()
                    .collect::<Vec<_>>(),
            );
        }
        (out, lost)
    }
}

/// `Command::ReplaceFrameFile` (see the module text for the rules).
pub(crate) fn replace_file(
    p: &mut Project,
    frame: FrameId,
    new: &NewFrameFile,
    fx: &mut Effects,
) -> Result<FrameReport, CommandError> {
    let old = p
        .frame(frame)
        .ok_or_else(|| missing("set of beams", frame.0))?
        .clone();
    let Some(source) = &old.source else {
        return Err(rejected(format!(
            "The set of beams '{}' was drawn here, so it has no CAD file to replace.",
            old.name
        )));
    };
    let mut report = FrameReport {
        lines_before: source.lines.len(),
        lines_after: new.lines.len(),
        ..FrameReport::default()
    };
    if source.step.sha256 == new.step.sha256 {
        report.lines_found = source.lines.len();
        report.lines_after = source.lines.len();
        return Ok(report); // the identical file changes nothing
    }
    let (frame_now, followed) = rebuild(&old, &source.lines, new, &mut report)?;
    if let Some(f) = p.frame_mut(frame) {
        *f = frame_now;
    }
    for (owner, t) in crate::split::owned_targets_mut(p) {
        let (what, left, lost) = match t {
            Target::Beams { frame: on, beams } if *on == frame => {
                let (now, lost) = followed.beams(beams);
                *beams = now;
                ("beams", beams.len(), lost)
            }
            Target::BeamPoints { frame: on, points } if *on == frame => {
                let before = points.len();
                points.retain(|x| followed.points.contains(x));
                ("points", points.len(), points.len() < before)
            }
            _ => continue,
        };
        if !lost || owner.untouched {
            continue;
        }
        let who = owner.who;
        report.items.push(if left == 0 {
            format!(
                "{who} lost all its {what}. It is kept and marked \"needs {what}\": pick its \
                 {what} again or delete it."
            )
        } else {
            format!("{who} lost some of its {what}.")
        });
    }
    touch(p, frame, fx);
    Ok(report)
}

/// The frame made from the new file, with what the user set on the old one.
fn rebuild(
    old: &BeamFrame,
    old_lines: &[PartEdge],
    new: &NewFrameFile,
    report: &mut FrameReport,
) -> Result<(BeamFrame, Followed), CommandError> {
    let unfit = || rejected("The beams do not fit the lines of the new file. Read the file again.");
    let positions: BTreeMap<BeamPointId, Vec3> =
        new.points.iter().map(|x| (x.id, x.position)).collect();
    let mut chains: BTreeMap<PartEdgeId, Vec<Beam>> = BTreeMap::new();
    for b in &new.beams {
        let line = b.line.filter(|l| new.lines.iter().any(|x| x.id == *l));
        chains.entry(line.ok_or_else(unfit)?).or_default().push(*b);
    }
    for chain in chains.values() {
        let points = chain_points(chain).ok_or_else(unfit)?;
        if !points.iter().all(|x| positions.contains_key(x)) {
            return Err(unfit());
        }
    }
    let m = crate::reimport::match_edges(old_lines, &new.lines);
    report.lines_found = m.pairs.len();

    // Each line found again, with its new beams in the direction of the old ones.
    let mut now_of: BTreeMap<PartEdgeId, Vec<Beam>> = BTreeMap::new();
    // New point → point of the frame.
    let mut point_of: BTreeMap<BeamPointId, BeamPointId> = BTreeMap::new();
    let mut taken: BTreeSet<BeamPointId> = BTreeSet::new();
    for (line, (new_line, _)) in &m.pairs {
        let was = old.beams_of_line(*line);
        let Some(mut chain) = chains.remove(new_line) else {
            continue;
        };
        if was.is_empty() {
            report.lines_left_out += 1;
            continue;
        }
        let points = chain_points(was.iter().copied()).ok_or_else(unfit)?;
        let mut now = chain_points(&chain).ok_or_else(unfit)?;
        let far = |a: BeamPointId, b: BeamPointId| {
            let (a, b) = (old.point(a).map(|x| x.position), positions.get(&b));
            match (a, b) {
                (Some(a), Some(b)) => a.minus(*b).length(),
                _ => f64::INFINITY,
            }
        };
        let (first, last) = (points[0], points[points.len() - 1]);
        let (start, end) = (now[0], now[now.len() - 1]);
        if far(first, end) + far(last, start) < far(first, start) + far(last, end) {
            now.reverse();
            chain.reverse();
            for b in &mut chain {
                (b.a, b.b) = (b.b, b.a);
            }
        }
        let ends = [(now[0], first), (now[now.len() - 1], last)];
        let pairs: Vec<(BeamPointId, BeamPointId)> = if now.len() == points.len() {
            now.iter().copied().zip(points.iter().copied()).collect()
        } else {
            ends.to_vec()
        };
        for (n, o) in pairs {
            if !point_of.contains_key(&n) && taken.insert(o) {
                point_of.insert(n, o);
            }
        }
        now_of.insert(*line, chain);
    }

    let mut next_point = old.next_point().0;
    let mut next_beam = old.next_beam().0;
    let mut place: BTreeMap<BeamPointId, Vec3> = BTreeMap::new();
    let in_line: BTreeSet<BeamPointId> = (old.beams.iter().filter(|b| b.line.is_some()))
        .flat_map(|b| [b.a, b.b])
        .collect();
    let drawn: BTreeSet<BeamPointId> = (old.beams.iter().filter(|b| b.line.is_none()))
        .flat_map(|b| [b.a, b.b])
        .collect();
    for x in &old.points {
        if drawn.contains(&x.id) || !in_line.contains(&x.id) {
            place.insert(x.id, x.position);
        }
    }
    let mut out = BeamFrame {
        id: old.id,
        name: old.name.clone(),
        points: Vec::new(),
        beams: Vec::new(),
        source: Some(FrameSource {
            step: new.step.clone(),
            lines: Arc::new(new.lines.clone()),
        }),
    };
    let mut followed = Followed::default();
    let mut on_frame = |b: Beam, place: &mut BTreeMap<BeamPointId, Vec3>| {
        let mut one = |n: BeamPointId| {
            let id = *point_of.entry(n).or_insert_with(|| {
                next_point += 1;
                BeamPointId(next_point - 1)
            });
            if let Some(x) = positions.get(&n) {
                place.insert(id, *x);
            }
            id
        };
        let (a, z) = (one(b.a), one(b.b));
        Beam { a, b: z, ..b }
    };
    let mut done: BTreeSet<PartEdgeId> = BTreeSet::new();
    for b in &old.beams {
        let Some(line) = b.line else {
            followed.same.insert(b.id);
            out.beams.push(*b);
            continue;
        };
        if !done.insert(line) {
            continue;
        }
        let was = old.beams_of_line(line);
        let Some(chain) = now_of.remove(&line) else {
            report.beams_removed += was.len();
            continue;
        };
        if chain.len() == was.len() {
            for (o, n) in was.iter().zip(chain) {
                let n = on_frame(n, &mut place);
                followed.same.insert(o.id);
                out.beams.push(Beam {
                    a: n.a,
                    b: n.b,
                    line: n.line,
                    ..**o
                });
            }
            continue;
        }
        let (first, last) = (was[0], was[was.len() - 1]);
        let alike = |x: &&Beam| (x.section, x.direction) == (first.section, first.direction);
        let uniform = was.iter().all(alike);
        report.sections_unset += usize::from(!uniform);
        for (i, b) in was.iter().enumerate() {
            let inside = [
                (b.hinge_a && i > 0, b.a),
                (b.hinge_b && i + 1 < was.len(), b.b),
            ];
            let lost = inside.into_iter().filter(|(hinge, _)| *hinge);
            report.hinges_lost.extend(lost.map(|(_, at)| (b.id, at)));
        }
        let count = chain.len();
        let mut ids = Vec::new();
        for (i, n) in chain.into_iter().enumerate() {
            let n = on_frame(n, &mut place);
            let id = BeamId(next_beam);
            next_beam += 1;
            ids.push(id);
            out.beams.push(Beam {
                id,
                section: first.section.filter(|_| uniform),
                direction: first.direction.filter(|_| uniform),
                hinge_a: i == 0 && first.hinge_a,
                hinge_b: i + 1 == count && last.hinge_b,
                ..n
            });
        }
        followed
            .chains
            .push((was.iter().map(|x| x.id).collect(), ids));
    }
    report.lines_new = chains.len();
    for n in chains.into_values().flatten() {
        let n = on_frame(n, &mut place);
        out.beams.push(Beam {
            line: n.line,
            ..Beam::new(BeamId(next_beam), n.a, n.b)
        });
        next_beam += 1;
    }
    // Read before the new points get in.
    followed.points = (place.keys().copied())
        .filter(|x| old.point(*x).is_some())
        .collect();
    out.points = (place.into_iter())
        .map(|(id, position)| BeamPoint { id, position })
        .collect();
    Ok((out, followed))
}
