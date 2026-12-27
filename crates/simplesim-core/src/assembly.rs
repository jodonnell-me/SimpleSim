//! Assemblies: several parts in one study, the joints between them and the connectors
//! (file format version 10; owner decisions 2026-12-22, `docs/UI.md`, 0.9.4).
//!
//! # Where things live
//! - [`crate::Study::part`] is the study's first part and [`Assembly::more_parts`] the
//!   others; [`crate::Study::parts`] gives them all. A one-part study has an empty
//!   [`Assembly`], which is left out of the file and of the inputs fingerprint.
//! - Joints and connectors belong to the study: duplicating the study copies them, linking
//!   its cells does not share them.
//! - The study's material applies to every part; [`crate::MaterialCell::own`] holds the
//!   parts that have their own. Read it with [`Project::part_material`].
//!
//! # Automatic joints
//! Finding faces that touch needs the CAD kernel, which this crate does not have. As for
//! `ReplacePartGeometry`, the front end works them out (`simplesim_mesh::joints`) and gives
//! them to `Command::SetFoundJoints`. Each search is stamped with [`joints_key`]: a
//! fingerprint of everything it depends on (the parts, their CAD files, bodies and places,
//! the gap limits and the faces picked by hand). When the stamp no longer fits,
//! [`joints_current`] is false and [`run_problems`] refuses the run, so a joint can never be
//! missing without a word. `simplesim_mesh::joints::with_joints` applies any commands and
//! brings the joints up to date in the same undo step.
//!
//! A new search keeps what the user changed (name, type, own gap, switched off), pair by
//! pair. A pair with a joint made by hand gets no automatic joint: the user has chosen. An
//! automatic joint whose parts no longer touch is removed; one the user had changed stays
//! with no faces, and the project's warnings name it. Joints with a part that is not in the
//! study do nothing and come back when the part does.
//!
//! # Joints of shells and beams (file format version 12)
//! A joint can also join edges of a shell with faces or edges, faces or edges of the *same*
//! shell part (sheets that touch in the CAD file while their middle surfaces do not), and
//! beams or points of a frame with faces of a shell ([`joint_problem`] has the rules). There
//! can be many of these between two parts, so a search finds them again by their picks
//! ([`FoundSheetJoint`]) and they are named after them. When their picks are not found any
//! more, one that the user changed keeps its picks, without measured facts.

use crate::command::{CommandError, Effects};
use crate::coords::Frame;
use crate::fasteners::{self, MetricSize, StrengthClass};
use crate::geom::{Axis, Vec3};
use crate::ids::*;
use crate::model::*;
use crate::sheet_holes;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// The smallest gap limit at the start (mm).
pub const GAP_LIMIT_MIN: f64 = 0.01;
/// The gap limit at the start as a fraction of the assembly size (the diagonal of the box
/// around the study's parts): 0.01 %.
pub const GAP_LIMIT_FRACTION: f64 = 1e-4;
/// Largest angle (as a sine) between the holes of a pin, or the two ends of a bolt.
const AXIS_ANGLE: f64 = 1e-3;

/// The gap that counts as touching when nothing is typed, for parts whose box has this
/// diagonal (mm).
pub fn default_gap_limit(diagonal: f64) -> f64 {
    (GAP_LIMIT_FRACTION * diagonal).max(GAP_LIMIT_MIN)
}

fn is_false(b: &bool) -> bool {
    !*b
}

// ---------------------------------------------------------------------------------
// The data.

/// The several-parts side of a study. Empty for a one-part study without connectors.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Assembly {
    /// The study's parts after the first one ([`crate::Study::part`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_parts: Vec<PartId>,
    /// The study's frames of beams (file format version 12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<FrameId>,
    /// The joints, automatic and by hand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<Joint>,
    /// The connectors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connectors: Vec<Connector>,
    /// The gap that counts as touching (mm); `None`: [`default_gap_limit`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_limit: Option<f64>,
    /// The last search for joints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<JointSearch>,
}

impl Assembly {
    /// True for a one-part study without frames, joints, connectors or typed values.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What the last search for joints was made for and what it found besides the joints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JointSearch {
    /// [`joints_key`] at the time.
    pub key: String,
    /// The study's gap limit that was used (mm).
    pub gap_limit: f64,
    /// Pairs of parts that occupy the same space by more than their gap limit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlaps: Vec<PartOverlap>,
}

/// Two parts that occupy the same space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PartOverlap {
    /// One part.
    pub a: PartId,
    /// The other.
    pub b: PartId,
    /// How deep they go into each other (mm).
    pub depth: f64,
    /// The volume they share (mm³).
    pub volume: f64,
}

/// How a joint holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JointKind {
    /// Glued: the faces move as one.
    #[default]
    Bonded,
    /// The faces can slide but not separate or go into each other; no friction.
    Sliding,
    /// The faces do not hold each other.
    NotJoined,
}

impl JointKind {
    /// "Bonded", "Sliding" or "Not joined".
    pub fn label(self) -> &'static str {
        match self {
            Self::Bonded => "Bonded",
            Self::Sliding => "Sliding",
            Self::NotJoined => "Not joined",
        }
    }
}

/// Something that a study analyses: a part, or a frame of beams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StudyItem {
    /// A part, solid or shell.
    Part(PartId),
    /// A frame of beams.
    Frame(FrameId),
}

/// Two places joined: faces of two parts, or edges and faces of shells, or beams and faces
/// of a shell (see [`joint_problem`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    /// Id.
    pub id: JointId,
    /// Name; "Plate – Lid" for an automatic joint the user did not rename.
    pub name: String,
    /// One side: [`Target::Faces`], or for shells and beams also [`Target::PartEdges`],
    /// [`Target::Beams`] or [`Target::BeamPoints`].
    pub a: Target,
    /// The other side.
    pub b: Target,
    /// How it holds.
    pub kind: JointKind,
    /// Switched off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub suppressed: bool,
    /// The user picked the faces; a search never changes them.
    #[serde(default, skip_serializing_if = "is_false")]
    pub by_hand: bool,
    /// The user changed an automatic joint (name, type, gap or switched it off); a search
    /// keeps that.
    #[serde(default, skip_serializing_if = "is_false")]
    pub edited: bool,
    /// The gap that counts as touching for this joint (mm); `None`: the study's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_limit: Option<f64>,
    /// What the last search measured between the faces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<JointFacts>,
}

/// Measured facts of a joint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JointFacts {
    /// Area where the faces are within the gap limit (mm²); 0 when a side is edges, beams or
    /// points.
    pub area: f64,
    /// Largest gap between the faces in that area (mm); 0 when they touch exactly.
    pub gap: f64,
    /// How deep the parts go into each other there (mm).
    pub overlap: f64,
    /// Length along which edges or beams touch the other side (mm). File format version 12;
    /// left out of the file when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// Distance between what is calculated on the two sides (mm): the middle surface of a
    /// shell, the line of a beam, the face of a solid. They do not touch while the sheets do;
    /// the calculation keeps this distance. File format version 12; left out of the file when
    /// `None` (two solids).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f64>,
}

impl Joint {
    /// The parts of the two sides (twice the same one for two sheets of a shell part); `None`
    /// when a side is a frame.
    pub fn parts(&self) -> Option<(PartId, PartId)> {
        match self.items()? {
            (StudyItem::Part(a), StudyItem::Part(b)) => Some((a, b)),
            _ => None,
        }
    }

    /// What the two sides are on.
    pub fn items(&self) -> Option<(StudyItem, StudyItem)> {
        Some((item_of(&self.a)?, item_of(&self.b)?))
    }

    pub(crate) fn is_on_part(&self, part: PartId) -> bool {
        [&self.a, &self.b]
            .into_iter()
            .any(|t| item_of(t) == Some(StudyItem::Part(part)))
    }

    /// True for a joint as in 0.9.4: faces of two different parts. A search makes at most one
    /// for two parts.
    fn is_faces_of_two_parts(&self) -> bool {
        faces_of_two_parts(&self.a, &self.b)
    }

    /// True when it joins these two parts, in either order.
    pub fn joins(&self, a: PartId, b: PartId) -> bool {
        self.parts().is_some_and(|p| p == (a, b) || p == (b, a))
    }

    /// True when it holds something: Bonded or Sliding and not switched off.
    pub fn holds(&self) -> bool {
        !self.suppressed && self.kind != JointKind::NotJoined
    }

    fn has_picks(&self) -> bool {
        [&self.a, &self.b]
            .into_iter()
            .all(|t| !pick_numbers(t).is_empty())
    }
}

/// What a joint side is on. `None` for a target that a joint cannot have.
fn item_of(t: &Target) -> Option<StudyItem> {
    match t {
        Target::Faces { part, .. } | Target::PartEdges { part, .. } => Some(StudyItem::Part(*part)),
        Target::Beams { frame, .. } | Target::BeamPoints { frame, .. } => {
            Some(StudyItem::Frame(*frame))
        }
        _ => None,
    }
}

/// The numbers of the faces, edges, beams or points of a target, sorted, each once.
fn pick_numbers(t: &Target) -> Vec<u32> {
    let mut out: Vec<u32> = match t {
        Target::Faces { faces, .. } => faces.iter().map(|x| x.0).collect(),
        Target::PartEdges { edges, .. } => edges.iter().map(|x| x.0).collect(),
        Target::Beams { beams, .. } => beams.iter().map(|x| x.0).collect(),
        Target::BeamPoints { points, .. } => points.iter().map(|x| x.0).collect(),
        _ => Vec::new(),
    };
    out.sort_unstable();
    out.dedup();
    out
}

fn faces_of_two_parts(a: &Target, b: &Target) -> bool {
    matches!((a, b), (Target::Faces { part: a, .. }, Target::Faces { part: b, .. }) if a != b)
}

/// How well joint sides (a, b) are the same place as (c, d), in either order: `None` when
/// they are not. Faces of two parts: the same two parts. Anything else: the same kinds of
/// picks on the same parts or frames, with at least one in common on each side; more in
/// common is better.
fn same_place((a, b): (&Target, &Target), (c, d): (&Target, &Target)) -> Option<usize> {
    let classic = faces_of_two_parts(a, b);
    if classic != faces_of_two_parts(c, d) {
        return None;
    }
    let common = |x: &Target, y: &Target| -> Option<usize> {
        if item_of(x)? != item_of(y)? || std::mem::discriminant(x) != std::mem::discriminant(y) {
            return None;
        }
        let (x, y) = (pick_numbers(x), pick_numbers(y));
        let n = x.iter().filter(|i| y.contains(i)).count();
        (classic || n > 0).then_some(n)
    };
    let both = |x, y| Some(common(a, x)? + common(b, y)?);
    both(c, d).max(both(d, c))
}

/// A connector: a stiff link, spring, pin or bolt between parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connector {
    /// Id.
    pub id: ConnectorId,
    /// Name.
    pub name: String,
    /// Switched off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub suppressed: bool,
    /// What it is.
    pub kind: ConnectorKind,
}

/// The kinds of connector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConnectorKind {
    /// The two places move as one stiff piece.
    RigidLink(RigidLink),
    /// A spring between two places, or a place and the ground.
    Spring(Spring),
    /// A pin through round holes.
    Pin(Pin),
    /// A tightened bolt.
    Bolt(Bolt),
}

/// See [`ConnectorKind::RigidLink`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigidLink {
    /// Faces (or a face group) of one part.
    pub a: Target,
    /// Faces of another part.
    pub b: Target,
}

/// See [`ConnectorKind::Spring`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spring {
    /// Faces (or a face group) of one part.
    pub a: Target,
    /// Faces of another part; `None`: the ground.
    pub b: Option<Target>,
    /// Stiffness along its line (N/mm).
    pub stiffness: f64,
    /// Stiffness square to its line (N/mm); 0: none.
    #[serde(default)]
    pub sideways_stiffness: f64,
    /// Turning stiffness about every axis (N·mm/rad); 0: none.
    #[serde(default)]
    pub turning_stiffness: f64,
    /// Force in the spring before any load (N); above 0 it pulls its ends together.
    #[serde(default)]
    pub start_force: f64,
    /// Its line. Needed for a spring to the ground, and when both ends are at one place;
    /// else `None`: from the middle of `a` to the middle of `b`. For the ground it points
    /// from the part to the ground.
    #[serde(default)]
    pub direction: Option<Vec3>,
}

/// See [`ConnectorKind::Pin`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    /// The round hole faces it goes through: one entry per part, at least two.
    pub holes: Vec<Target>,
    /// Diameter (mm); `None`: the smallest hole's (see [`pin_diameter`]).
    #[serde(default)]
    pub diameter: Option<f64>,
    /// Material; needed unless `stiff`.
    #[serde(default)]
    pub material: Option<MaterialId>,
    /// Fully stiff instead of a real pin that bends and shears.
    #[serde(default)]
    pub stiff: bool,
    /// The parts cannot turn round it.
    #[serde(default)]
    pub hold_turning: bool,
    /// The parts cannot slide along it.
    #[serde(default)]
    pub hold_sliding: bool,
}

/// See [`ConnectorKind::Bolt`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bolt {
    /// The round edge under the head ([`Target::PartEdges`]; a circle cut in several arcs
    /// has several edges).
    pub head: Target,
    /// Its other end.
    pub end: BoltEnd,
    /// Its size.
    pub size: BoltSize,
    /// Its strength.
    pub strength: BoltStrength,
    /// How it is tightened.
    pub tightening: Tightening,
}

/// The end of a bolt opposite its head.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BoltEnd {
    /// The round edge under the nut ([`Target::PartEdges`]).
    Nut {
        /// The edge.
        edge: Target,
    },
    /// The round faces of a threaded hole ([`Target::Faces`]).
    Thread {
        /// The faces.
        hole: Target,
    },
}

/// The size of a bolt.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BoltSize {
    /// A metric coarse thread, one of [`fasteners::METRIC_SIZES`].
    Metric {
        /// The number after the M.
        m: u32,
    },
    /// Any other bolt.
    Custom {
        /// Diameter (mm).
        diameter: f64,
        /// Diameter of the head and nut (mm); `None`: 1.5 × the diameter.
        #[serde(default)]
        head_diameter: Option<f64>,
        /// Tensile stress area (mm²); `None`: the full round, π d²/4.
        #[serde(default)]
        stress_area: Option<f64>,
    },
}

/// The strength of a bolt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BoltStrength {
    /// Steel of a strength class.
    Class {
        /// The class.
        class: StrengthClass,
    },
    /// A material of the project.
    Material {
        /// The material.
        material: MaterialId,
    },
}

/// How a bolt is tightened.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Tightening {
    /// Not tightened.
    None,
    /// By a known force.
    Force {
        /// Force (N).
        force: f64,
    },
    /// By a torque; the force is only approximate (±25 to 30 %).
    Torque {
        /// Torque (N·mm).
        torque: f64,
        /// Friction factor K, [`fasteners::FRICTION_FACTOR`] at the start.
        friction_factor: f64,
    },
}

impl BoltSize {
    /// Nominal diameter (mm).
    pub fn diameter(&self) -> f64 {
        match self {
            Self::Metric { m } => f64::from(*m),
            Self::Custom { diameter, .. } => *diameter,
        }
    }

    /// Tensile stress area (mm²).
    pub fn stress_area(&self) -> f64 {
        match self {
            Self::Metric { m } => MetricSize::find(*m).map_or(0.0, MetricSize::stress_area),
            Self::Custom {
                diameter,
                stress_area,
                ..
            } => stress_area.unwrap_or(std::f64::consts::PI / 4.0 * diameter * diameter),
        }
    }

    /// Outer diameter of the ring that presses under the head and nut (mm).
    pub fn head_diameter(&self) -> f64 {
        match self {
            Self::Metric { m } => MetricSize::find(*m).map_or(0.0, |s| s.head_diameter),
            Self::Custom {
                diameter,
                head_diameter,
                ..
            } => head_diameter.unwrap_or(1.5 * diameter),
        }
    }

    /// "M8" or "8 mm".
    pub fn name(&self) -> String {
        match self {
            Self::Metric { m } => format!("M{m}"),
            Self::Custom { diameter, .. } => format!("{diameter} mm"),
        }
    }
}

impl Bolt {
    /// The tightening force (N).
    pub fn preload(&self) -> f64 {
        match self.tightening {
            Tightening::None => 0.0,
            Tightening::Force { force } => force,
            Tightening::Torque {
                torque,
                friction_factor,
            } => fasteners::force_from_torque(torque, friction_factor, self.size.diameter()),
        }
    }

    /// (Young's modulus, Poisson's ratio) in MPa: the class's steel or the material's.
    pub fn elasticity(&self, p: &Project) -> Option<(f64, f64)> {
        match self.strength {
            BoltStrength::Class { .. } => Some((fasteners::BOLT_STEEL_E, fasteners::BOLT_STEEL_NU)),
            BoltStrength::Material { material } => p
                .material(material)
                .map(|m| (m.youngs_modulus, m.poisson_ratio)),
        }
    }

    /// Yield strength (MPa), when known.
    pub fn yield_strength(&self, p: &Project) -> Option<f64> {
        match self.strength {
            BoltStrength::Class { class } => {
                Some(class.strengths(self.size.diameter()).yield_strength)
            }
            BoltStrength::Material { material } => {
                p.material(material).and_then(|m| m.yield_strength)
            }
        }
    }
}

impl ConnectorKind {
    /// "rigid link", "spring", "pin" or "bolt".
    pub fn noun(&self) -> &'static str {
        match self {
            Self::RigidLink(_) => "rigid link",
            Self::Spring(_) => "spring",
            Self::Pin(_) => "pin",
            Self::Bolt(_) => "bolt",
        }
    }

    /// Every place it holds, in order.
    pub fn targets(&self) -> Vec<&Target> {
        match self {
            Self::RigidLink(l) => vec![&l.a, &l.b],
            Self::Spring(s) => std::iter::once(&s.a).chain(&s.b).collect(),
            Self::Pin(p) => p.holes.iter().collect(),
            Self::Bolt(b) => vec![
                &b.head,
                match &b.end {
                    BoltEnd::Nut { edge } => edge,
                    BoltEnd::Thread { hole } => hole,
                },
            ],
        }
    }

    /// As [`Self::targets`], for editing.
    pub(crate) fn targets_mut(&mut self) -> Vec<&mut Target> {
        match self {
            Self::RigidLink(l) => vec![&mut l.a, &mut l.b],
            Self::Spring(s) => std::iter::once(&mut s.a).chain(&mut s.b).collect(),
            Self::Pin(p) => p.holes.iter_mut().collect(),
            Self::Bolt(b) => vec![
                &mut b.head,
                match &mut b.end {
                    BoltEnd::Nut { edge } => edge,
                    BoltEnd::Thread { hole } => hole,
                },
            ],
        }
    }

    /// The material it names, if any.
    pub fn material(&self) -> Option<MaterialId> {
        match self {
            Self::Pin(p) => p.material,
            Self::Bolt(Bolt {
                strength: BoltStrength::Material { material },
                ..
            }) => Some(*material),
            _ => None,
        }
    }

    /// True when it holds its part to the ground.
    pub fn is_grounded(&self) -> bool {
        matches!(self, Self::Spring(Spring { b: None, .. }))
    }

    /// The parts it connects, each once.
    pub fn parts(&self, p: &Project) -> Vec<PartId> {
        let mut out = Vec::new();
        for part in self.targets().into_iter().filter_map(|t| p.target_part(t)) {
            if !out.contains(&part) {
                out.push(part);
            }
        }
        out
    }
}

/// One pair of touching parts, found by the front end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundJoint {
    /// One part.
    pub a: PartId,
    /// Its faces that touch.
    pub a_faces: Vec<FaceId>,
    /// The other part.
    pub b: PartId,
    /// Its faces that touch.
    pub b_faces: Vec<FaceId>,
    /// What was measured.
    pub facts: JointFacts,
}

/// One place where a sheet touches something other than as faces of two parts: an edge of a
/// shell on a face or edge, two sheets of one shell part, or beams on a shell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundSheetJoint {
    /// One side.
    pub a: Target,
    /// The other side.
    pub b: Target,
    /// What was measured, with the distance.
    pub facts: JointFacts,
}

/// The result of a search for joints, for `Command::SetFoundJoints`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundJoints {
    /// [`joints_key`] of the study the search was made for.
    pub key: String,
    /// The study's gap limit that was used (mm).
    pub gap_limit: f64,
    /// Every pair of parts that touches with faces within its gap limit, each pair once.
    pub pairs: Vec<FoundJoint>,
    /// Every other place where shells and beams touch something, each once.
    #[serde(default)]
    pub sheets: Vec<FoundSheetJoint>,
    /// What was measured between the faces of the joints made by hand (`None` where they
    /// are farther apart than the gap limit).
    #[serde(default)]
    pub by_hand: Vec<(JointId, Option<JointFacts>)>,
    /// Pairs that occupy the same space by more than their gap limit.
    #[serde(default)]
    pub overlaps: Vec<PartOverlap>,
}

// ---------------------------------------------------------------------------------
// Reading a study.

impl Study {
    /// All the study's parts, the first one first.
    pub fn parts(&self) -> Vec<PartId> {
        self.part
            .iter()
            .chain(&self.assembly.more_parts)
            .copied()
            .collect()
    }

    /// True when the study analyses this part.
    pub fn has_part(&self, part: PartId) -> bool {
        self.part == Some(part) || self.assembly.more_parts.contains(&part)
    }

    /// Everything the study analyses: its parts, then its frames.
    pub fn items(&self) -> Vec<StudyItem> {
        let parts = self.parts().into_iter().map(StudyItem::Part);
        let frames = self.assembly.frames.iter().copied().map(StudyItem::Frame);
        parts.chain(frames).collect()
    }

    /// True when the study analyses this part or frame.
    pub fn has_item(&self, item: StudyItem) -> bool {
        match item {
            StudyItem::Part(id) => self.has_part(id),
            StudyItem::Frame(id) => self.has_frame(id),
        }
    }

    /// True when the study has several parts.
    pub fn is_assembly(&self) -> bool {
        !self.assembly.more_parts.is_empty()
    }

    /// Finds a joint by id.
    pub fn joint(&self, id: JointId) -> Option<&Joint> {
        self.assembly.joints.iter().find(|j| j.id == id)
    }

    /// Finds a connector by id.
    pub fn connector(&self, id: ConnectorId) -> Option<&Connector> {
        self.assembly.connectors.iter().find(|c| c.id == id)
    }

    /// The joints whose two parts or frames are both in the study (the others do nothing).
    pub fn active_joints(&self) -> impl Iterator<Item = &Joint> {
        self.assembly.joints.iter().filter(|j| {
            j.items()
                .is_some_and(|(a, b)| self.has_item(a) && self.has_item(b))
        })
    }
}

impl Project {
    /// The directions of the material of `part` in `study` as they point now, with the part
    /// where it stands. `None` when it has no material.
    pub fn part_directions(&self, study: &Study, part: PartId) -> Option<MaterialOrientation> {
        let (_, stored) = self.part_material(study, part)?;
        Some(stored.on(self.part(part)?))
    }

    /// The material of `part` in `study` and its directions as they are stored, in the
    /// part's own axes ([`Project::part_directions`] has them as they point now): the
    /// part's own, else the study's. `None` when neither is chosen.
    pub fn part_material(
        &self,
        study: &Study,
        part: PartId,
    ) -> Option<(&Material, &MaterialOrientation)> {
        let cell = self.material_cell(study.material_cell)?;
        match cell.own.iter().find(|o| o.part == part) {
            Some(o) => Some((self.material(o.material)?, &o.orientation)),
            None => Some((self.material(cell.material?)?, &cell.orientation)),
        }
    }

    /// The study and joint with this id.
    pub fn joint(&self, id: JointId) -> Option<(&Study, &Joint)> {
        self.studies
            .iter()
            .find_map(|s| s.joint(id).map(|j| (s, j)))
    }

    /// The study and connector with this id.
    pub fn connector(&self, id: ConnectorId) -> Option<(&Study, &Connector)> {
        self.studies
            .iter()
            .find_map(|s| s.connector(id).map(|c| (s, c)))
    }

    /// The part a face or 3D edge target is on.
    pub fn target_part(&self, t: &Target) -> Option<PartId> {
        match t {
            Target::Faces { part, .. } | Target::PartEdges { part, .. } => Some(*part),
            Target::FaceGroup { group } => self.face_group(*group).map(|g| g.part),
            _ => None,
        }
    }

    /// The part or frame that a target is on; `None` for the whole model and 2D shapes.
    pub fn target_item(&self, t: &Target) -> Option<StudyItem> {
        item_of(t).or_else(|| self.target_part(t).map(StudyItem::Part))
    }

    /// The name of a part or frame of a study.
    pub fn item_name(&self, item: StudyItem) -> String {
        match item {
            StudyItem::Part(id) => self.part_name(id),
            StudyItem::Frame(id) => self.frame_name(id),
        }
    }

    /// The faces of a face target (a group resolved to its faces).
    pub fn target_faces(&self, t: &Target) -> Vec<&Face> {
        let (part, ids) = match t {
            Target::Faces { part, faces } => (*part, faces),
            Target::FaceGroup { group } => match self.face_group(*group) {
                Some(g) => (g.part, &g.faces),
                None => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        self.part(part).map_or_else(Vec::new, |p| {
            ids.iter()
                .filter_map(|id| p.faces.iter().find(|f| f.id == *id))
                .collect()
        })
    }

    /// The name of a part, or its number when there is no such part.
    pub fn part_name(&self, id: PartId) -> String {
        self.part(id)
            .map_or_else(|| id.to_string(), |p| p.name.clone())
    }
}

/// "Plate – Lid".
pub fn automatic_joint_name(p: &Project, a: PartId, b: PartId) -> String {
    format!("{} \u{2013} {}", p.part_name(a), p.part_name(b))
}

/// The name of an automatic joint: "Plate – Lid" for faces of two parts; the others say where
/// they are, as there can be many: "Bracket: edge 7 – face 3",
/// "Beams 'Rack' point 2 – Part 'Plate' face 1".
pub fn joint_name(p: &Project, a: &Target, b: &Target) -> String {
    let (Some(on_a), Some(on_b)) = (item_of(a), item_of(b)) else {
        return "Joint".into();
    };
    if let (StudyItem::Part(x), StudyItem::Part(y), true) = (on_a, on_b, faces_of_two_parts(a, b)) {
        return automatic_joint_name(p, x, y);
    }
    let picks = |t: &Target| {
        let (one, many) = match t {
            Target::Faces { .. } => ("face", "faces"),
            Target::PartEdges { .. } => ("edge", "edges"),
            Target::Beams { .. } => ("beam", "beams"),
            _ => ("point", "points"),
        };
        match pick_numbers(t).as_slice() {
            [] => format!("no {many}"),
            [x] => format!("{one} {x}"),
            list @ ([_, _] | [_, _, _]) => {
                let list: Vec<String> = list.iter().map(u32::to_string).collect();
                format!("{many} {}", list.join(", "))
            }
            list => format!("{} {many}", list.len()),
        }
    };
    // With beams, the name says which side is the part and which the beams: they can be
    // called the same (both from one file).
    let beams = [on_a, on_b]
        .iter()
        .any(|x| matches!(x, StudyItem::Frame(_)));
    let called = |item: StudyItem| match (beams, item) {
        (false, _) => p.item_name(item),
        (true, StudyItem::Part(_)) => format!("Part '{}'", p.item_name(item)),
        (true, StudyItem::Frame(_)) => format!("Beams '{}'", p.item_name(item)),
    };
    let (name_a, name_b) = (called(on_a), called(on_b));
    if on_a == on_b {
        format!("{name_a}: {} \u{2013} {}", picks(a), picks(b))
    } else {
        format!("{name_a} {} \u{2013} {name_b} {}", picks(a), picks(b))
    }
}

/// Middle of a face target: the faces' centres weighted by area.
pub fn target_centre(p: &Project, t: &Target) -> Option<Vec3> {
    let faces = p.target_faces(t);
    let area: f64 = faces.iter().map(|f| f.area).sum();
    if area.is_nan() || area <= 0.0 {
        return None;
    }
    let mean = |k: usize| {
        faces
            .iter()
            .map(|f| f.centroid.to_array()[k] * f.area)
            .sum::<f64>()
            / area
    };
    Some(Vec3::new(mean(0), mean(1), mean(2)))
}

/// The line of a spring, as a unit direction from `a` to `b` (or to the ground).
pub fn spring_direction(p: &Project, s: &Spring) -> Result<Vec3, String> {
    if let Some(d) = s.direction {
        return d
            .normalized()
            .ok_or_else(|| "its direction is zero".to_string());
    }
    let Some(b) = &s.b else {
        return Err("a spring to the ground needs a direction".into());
    };
    let (Some(from), Some(to)) = (target_centre(p, &s.a), target_centre(p, b)) else {
        return Err("it needs faces at both ends".into());
    };
    let d = to.minus(from);
    if d.length() < GAP_LIMIT_MIN {
        return Err("both ends are at the same place, so it needs a direction".into());
    }
    d.normalized().ok_or_else(|| "its direction is zero".into())
}

/// The diameter of a pin (mm): the typed one, else the smallest hole's.
pub fn pin_diameter(p: &Project, pin: &Pin) -> Option<f64> {
    pin.diameter.or_else(|| {
        let faces = (pin.holes.iter().flat_map(|t| p.target_faces(t))).filter_map(|f| f.radius);
        let edges = (pin.holes.iter())
            .filter_map(|t| edge_circle(p, t).ok())
            .map(|c| c.radius);
        faces.chain(edges).map(|r| 2.0 * r).min_by(f64::total_cmp)
    })
}

/// How far a point on `b` (the one nearest `near`) is from the line `a`, when the two lines
/// point the same way.
fn off_axis(a: &Axis, b: &Axis, near: Vec3) -> Option<f64> {
    let along = |x: &Axis, q: Vec3| {
        let t = q.minus(x.origin).dot(x.direction);
        Vec3::new(
            x.origin.x + t * x.direction.x,
            x.origin.y + t * x.direction.y,
            x.origin.z + t * x.direction.z,
        )
    };
    if a.direction.cross(b.direction).length() > AXIS_ANGLE {
        return None;
    }
    let q = along(b, near);
    Some(q.minus(along(a, q)).length())
}

/// How far apart the axes of a pin's holes or a bolt's ends may be (mm).
fn axis_tolerance(p: &Project, parts: &[PartId]) -> f64 {
    let points = parts
        .iter()
        .filter_map(|id| p.part(*id))
        .flat_map(|x| x.faces.iter().map(|f| f.centroid.to_array()));
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for c in points {
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let d = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
    default_gap_limit(if d.is_finite() { d } else { 0.0 })
}

/// The one axis of a pin's holes, through the middle of the first hole.
pub fn pin_axis(p: &Project, pin: &Pin) -> Result<Axis, String> {
    let mut holes = Vec::new();
    for t in &pin.holes {
        if matches!(t, Target::PartEdges { .. }) {
            // A hole in a shell: its round edge.
            let c = edge_circle(p, t)?;
            let direction = c
                .normal
                .normalized()
                .ok_or("the axis of a picked edge is not known")?;
            let axis = Axis {
                origin: c.centre,
                direction,
            };
            holes.push((axis, c.centre));
        } else {
            holes.extend(face_axes(&p.target_faces(t))?);
        }
    }
    let parts: Vec<PartId> = pin.holes.iter().filter_map(|t| p.target_part(t)).collect();
    round_axis(p, &holes, &parts, "its holes are not on one axis")
}

/// The axis and the middle of each round face.
fn face_axes(faces: &[&Face]) -> Result<Vec<(Axis, Vec3)>, String> {
    (faces.iter())
        .map(|f| {
            if f.kind != FaceKind::Cylinder {
                return Err("it needs round hole faces; a picked face is not round".to_string());
            }
            let axis = crate::coords::face_axis(f)
                .map_err(|_| "the axis of a picked face is not known".to_string())?;
            Ok((axis, f.centroid))
        })
        .collect()
}

/// The one axis of holes, each given by its axis and middle.
fn round_axis(
    p: &Project,
    holes: &[(Axis, Vec3)],
    parts: &[PartId],
    not_one: &str,
) -> Result<Axis, String> {
    let tolerance = axis_tolerance(p, parts);
    let mut found: Option<Axis> = None;
    for (axis, middle) in holes {
        match &found {
            None => found = Some(*axis),
            Some(first) => {
                if off_axis(first, axis, *middle).is_none_or(|d| d > tolerance) {
                    return Err(not_one.into());
                }
            }
        }
    }
    found.ok_or_else(|| "it needs round hole faces; none is picked".into())
}

/// The circle that the edges of a target lie on.
fn edge_circle(p: &Project, t: &Target) -> Result<EdgeCircle, String> {
    let Target::PartEdges { part, edges } = t else {
        return Err("pick the round edge of a hole".into());
    };
    let part = p.part(*part).ok_or("its part does not exist")?;
    let mut found: Option<EdgeCircle> = None;
    for id in edges {
        let c = part
            .edge(*id)
            .and_then(|e| e.circle)
            .ok_or("a picked edge is not round")?;
        match &found {
            None => found = Some(c),
            Some(f) => {
                let same = f.centre.minus(c.centre).length() < GAP_LIMIT_MIN
                    && (f.radius - c.radius).abs() < GAP_LIMIT_MIN;
                if !same {
                    return Err("the picked edges are not one circle".into());
                }
            }
        }
    }
    found.ok_or_else(|| "it needs the round edge of a hole; none is picked".into())
}

/// Where a bolt sits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoltPlace {
    /// Middle of the round edge under the head (mm); on a sheet, on the outside of the sheet.
    pub head: Vec3,
    /// Middle of the edge under the nut, on a sheet on the outside of the sheet; for a threaded
    /// hole, the point on the axis level with the middle of the thread faces (mm).
    pub end: Vec3,
    /// Unit direction from the head to the end.
    pub direction: Vec3,
    /// Diameter of the hole under the head (mm).
    pub head_hole: f64,
    /// Diameter of the hole at the end (mm).
    pub end_hole: f64,
}

/// Works out where a bolt sits, or why its picks do not make a bolt.
pub fn bolt_place(p: &Project, b: &Bolt) -> Result<BoltPlace, String> {
    let head = edge_circle(p, &b.head)?;
    let axis = Axis {
        origin: head.centre,
        direction: head
            .normal
            .normalized()
            .ok_or("the axis of the head's edge is not known")?,
    };
    let kind = ConnectorKind::Bolt(b.clone());
    let parts = kind.parts(p);
    let tolerance = axis_tolerance(p, &parts);
    let not_one = "its two ends are not on one axis";
    let (end, end_hole) = match &b.end {
        BoltEnd::Nut { edge } => {
            let c = edge_circle(p, edge)?;
            let other = Axis {
                origin: c.centre,
                direction: c.normal.normalized().unwrap_or(axis.direction),
            };
            if off_axis(&axis, &other, c.centre).is_none_or(|d| d > tolerance) {
                return Err(not_one.into());
            }
            (c.centre, 2.0 * c.radius)
        }
        BoltEnd::Thread { hole } => {
            let faces = p.target_faces(hole);
            let holes = face_axes(&faces)?;
            let line = round_axis(p, &holes, &parts, "its threaded faces are not on one axis")?;
            let middle = target_centre(p, hole).ok_or("its threaded faces have no size")?;
            if off_axis(&axis, &line, middle).is_none_or(|d| d > tolerance) {
                return Err(not_one.into());
            }
            let t = middle.minus(axis.origin).dot(axis.direction);
            let on = Vec3::new(
                axis.origin.x + t * axis.direction.x,
                axis.origin.y + t * axis.direction.y,
                axis.origin.z + t * axis.direction.z,
            );
            let r = faces
                .iter()
                .filter_map(|f| f.radius)
                .fold(f64::INFINITY, f64::min);
            (on, 2.0 * r)
        }
    };
    // From the middles of sheets: two that are drawn touching have their edges at one place.
    let at_head = sheet_holes::sheet_hole(p, &b.head, &head);
    let at_end = match &b.end {
        BoltEnd::Nut { edge } => {
            edge_circle(p, edge).map_or(None, |c| sheet_holes::sheet_hole(p, edge, &c))
        }
        BoltEnd::Thread { .. } => None,
    };
    let from = at_head.map_or(head.centre, |s| s.middle);
    let to = at_end.map_or(end, |s| s.middle);
    let d = to.minus(from);
    if d.length() < GAP_LIMIT_MIN && [at_head, at_end].iter().flatten().all(|s| s.sure) {
        return Err("its head and its other end are at the same place".into());
    }
    let direction = d.normalized().unwrap_or(axis.direction);
    let outside = |at: Vec3, sheet: Option<sheet_holes::SheetHole>, sign: f64| {
        sheet.map_or(at, |s| {
            let by = 0.5 * sign * s.thickness;
            let d = direction;
            Vec3::new(at.x + by * d.x, at.y + by * d.y, at.z + by * d.z)
        })
    };
    Ok(BoltPlace {
        head: outside(from, at_head, -1.0),
        end: outside(to, at_end, 1.0),
        direction,
        head_hole: 2.0 * head.radius,
        end_hole,
    })
}

/// Joints of the study that are Bonded, not switched off, and join two of the parts a pin or
/// bolt goes through: the editor offers to make them Sliding, as glue would carry the load.
/// Parts between the head and the nut that the bolt does not name are not known here. Joints along
/// edges of sheets cannot slide, so they are left out; of two sheets of one part, only a joint
/// between the sheets with the holes counts.
pub fn bonded_joints_of(p: &Project, study: StudyId, kind: &ConnectorKind) -> Vec<JointId> {
    let parts = kind.parts(p);
    let sheets: Vec<(PartId, FaceId)> = (kind.targets().into_iter())
        .filter_map(|t| {
            let circle = edge_circle(p, t).ok()?;
            let face = sheet_holes::sheet_hole(p, t, &circle)?.face;
            Some((p.target_part(t)?, face))
        })
        .collect();
    let has_hole = |t: &Target| {
        matches!(t, Target::Faces { part, faces }
            if sheets.iter().any(|(x, f)| x == part && faces.contains(f)))
    };
    p.study(study).map_or_else(Vec::new, |s| {
        s.active_joints()
            .filter(|j| j.kind == JointKind::Bonded && !j.suppressed)
            .filter(|j| {
                j.parts()
                    .is_some_and(|(a, b)| parts.contains(&a) && parts.contains(&b))
            })
            .filter(|j| j.is_faces_of_two_parts() || has_hole(&j.a) && has_hole(&j.b))
            .map(|j| j.id)
            .collect()
    })
}

// ---------------------------------------------------------------------------------
// Checks.

fn is_empty_target(p: &Project, t: &Target) -> bool {
    match t {
        Target::Faces { faces, .. } => faces.is_empty(),
        Target::PartEdges { edges, .. } => edges.is_empty(),
        Target::FaceGroup { group } => p.face_group(*group).is_some_and(|g| g.faces.is_empty()),
        _ => false,
    }
}

/// Which kind of thing a joint side is on.
enum Side {
    Solid(PartId),
    SolidEdge(PartId),
    Sheet,
    SheetEdge,
    Beam,
}

fn side(p: &Project, t: &Target) -> Option<Side> {
    Some(match t {
        Target::Faces { part, .. } if p.is_shell(*part) => Side::Sheet,
        Target::Faces { part, .. } => Side::Solid(*part),
        Target::PartEdges { part, .. } if p.is_shell(*part) => Side::SheetEdge,
        Target::PartEdges { part, .. } => Side::SolidEdge(*part),
        Target::Beams { .. } | Target::BeamPoints { .. } => Side::Beam,
        _ => return None,
    })
}

/// Why these two sides cannot be joined, as the rest of a sentence that starts with the
/// joint; `None` when they can. A joint joins
/// - faces of two parts, solid or shell (as in 0.9.4);
/// - edges of a shell with faces or edges: of another part, or of the same shell;
/// - faces of one sheet with faces of another sheet of the same shell part;
/// - beams, or points of a frame, with faces of a shell.
///
/// Only faces with faces can slide. Beams on a solid are refused (owner decision 2026-12-23).
pub fn joint_problem(p: &Project, a: &Target, b: &Target, kind: JointKind) -> Option<String> {
    use Side::*;
    let (Some(x), Some(y)) = (side(p, a), side(p, b)) else {
        return Some("goes on faces of two parts.".into());
    };
    match (&x, &y) {
        (SolidEdge(part), _) | (_, SolidEdge(part)) => {
            return Some(format!(
                "is on edges of part '{}', which is a solid. Edges can only be joined on a part \
                 calculated as a shell; pick faces instead.",
                p.part_name(*part)
            ));
        }
        (Beam, Beam) => {
            return Some(
                "is between beams. Beams are joined where they end at the same point.".into(),
            );
        }
        (Beam, Solid(part)) | (Solid(part), Beam) => {
            return Some(format!(
                "is between beams and part '{}', which is a solid. Beams can only be joined to a \
                 part calculated as a shell.",
                p.part_name(*part)
            ));
        }
        (Beam, SheetEdge) | (SheetEdge, Beam) => {
            return Some(
                "is between beams and edges. Join beams to the faces of a shell: pick faces \
                 instead of edges."
                    .into(),
            );
        }
        (Solid(a), Solid(b)) if a == b => {
            return Some("needs faces of two different parts.".into());
        }
        _ => {}
    }
    let same_kind =
        item_of(a) == item_of(b) && std::mem::discriminant(a) == std::mem::discriminant(b);
    if same_kind {
        let other = pick_numbers(b);
        if pick_numbers(a).iter().any(|n| other.contains(n)) {
            return Some("has the same face or edge on both sides.".into());
        }
    }
    let faces_only = matches!((&x, &y), (Solid(_) | Sheet, Solid(_) | Sheet));
    (kind == JointKind::Sliding && !faces_only).then(|| {
        "cannot be Sliding: only faces on faces can slide. Use Bonded or Not joined.".into()
    })
}

/// Why the picks of a connector do not work, as sentences without its name. These come and
/// go when parts move or files change, so they stop a run but never make the project
/// invalid. Empty = fine.
pub fn connector_problems(p: &Project, kind: &ConnectorKind) -> Vec<String> {
    if kind.targets().into_iter().any(|t| is_empty_target(p, t)) {
        return vec![match kind {
            ConnectorKind::Bolt(_) => "it needs edges or faces: pick them again".into(),
            ConnectorKind::Pin(pin)
                if (pin.holes.iter()).any(|t| matches!(t, Target::PartEdges { .. })) =>
            {
                "it needs edges or faces: pick them again".into()
            }
            _ => "it needs faces: pick them again".into(),
        }];
    }
    if let Some(why) = sheet_holes::sheet_problem(p, kind) {
        return vec![why];
    }
    let mut out = Vec::new();
    match kind {
        ConnectorKind::RigidLink(_) => {}
        ConnectorKind::Spring(s) => out.extend(spring_direction(p, s).err()),
        ConnectorKind::Pin(pin) => out.extend(pin_axis(p, pin).err()),
        ConnectorKind::Bolt(b) => match bolt_place(p, b) {
            Err(why) => out.push(why),
            Ok(place) => {
                let through = matches!(b.end, BoltEnd::Nut { .. });
                let smallest = if through {
                    place.head_hole.min(place.end_hole)
                } else {
                    place.head_hole
                };
                if b.size.diameter() > smallest + GAP_LIMIT_MIN {
                    out.push(format!(
                        "{} does not fit through the hole ({} across)",
                        b.size.name(),
                        crate::units::length_text(p.display_units, smallest)
                    ));
                }
                if b.size.head_diameter() <= smallest {
                    out.push("its head is not larger than the hole".into());
                }
            }
        },
    }
    out
}

fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

/// Values of a connector that can never be right, whatever the geometry.
fn value_problem(kind: &ConnectorKind) -> Option<&'static str> {
    let not_negative = |x: f64| x.is_finite() && x >= 0.0;
    match kind {
        ConnectorKind::RigidLink(_) => None,
        ConnectorKind::Spring(s) => {
            let all = [s.stiffness, s.sideways_stiffness, s.turning_stiffness];
            if !all.into_iter().all(not_negative) {
                Some("the stiffness must be zero or more")
            } else if all.iter().all(|k| *k == 0.0) {
                Some("it needs a stiffness above zero")
            } else if !s.start_force.is_finite() {
                Some("the starting force must be a number")
            } else if s.direction.is_some_and(|d| d.normalized().is_none()) {
                Some("its direction is zero")
            } else {
                None
            }
        }
        ConnectorKind::Pin(pin) => {
            if pin.diameter.is_some_and(|d| !positive(d)) {
                Some("the diameter must be above zero")
            } else if !pin.stiff && pin.material.is_none() {
                Some("a real pin needs a material")
            } else {
                None
            }
        }
        ConnectorKind::Bolt(b) => {
            let size_ok = match b.size {
                BoltSize::Metric { m } => MetricSize::find(m).is_some(),
                BoltSize::Custom {
                    diameter,
                    head_diameter,
                    stress_area,
                } => {
                    positive(diameter)
                        && head_diameter.is_none_or(positive)
                        && stress_area.is_none_or(positive)
                }
            };
            let tight_ok = match b.tightening {
                Tightening::None => true,
                Tightening::Force { force } => not_negative(force),
                Tightening::Torque {
                    torque,
                    friction_factor,
                } => not_negative(torque) && positive(friction_factor),
            };
            if !size_ok {
                Some("choose a size from M3 to M36, or a custom diameter above zero")
            } else if !tight_ok {
                Some("the tightening must be zero or more and the friction factor above zero")
            } else {
                None
            }
        }
    }
}

/// Whether the targets of a connector are of the right type and on different parts.
fn picks_problem(p: &Project, kind: &ConnectorKind) -> Option<&'static str> {
    let faces = |t: &Target| matches!(t, Target::Faces { .. } | Target::FaceGroup { .. });
    let edges = |t: &Target| matches!(t, Target::PartEdges { .. });
    // A hole in a shell has no wall, so its round edge is picked.
    let sheet = |t: &Target| p.target_part(t).is_some_and(|x| p.is_shell(x));
    let right = match kind {
        ConnectorKind::Pin(pin) => (pin.holes.iter()).all(|t| faces(t) || edges(t) && sheet(t)),
        ConnectorKind::Bolt(b) => {
            edges(&b.head)
                && match &b.end {
                    BoltEnd::Nut { edge } => edges(edge),
                    BoltEnd::Thread { hole } => faces(hole),
                }
        }
        _ => kind.targets().into_iter().all(faces),
    };
    if !right {
        return Some(match kind {
            ConnectorKind::Bolt(_) => {
                "it goes on the round edge under its head and under its nut (or on the faces of \
                 a threaded hole)"
            }
            ConnectorKind::Pin(_) => {
                "it goes on the faces of round holes, or on the round edges of holes in a part \
                 calculated as a shell"
            }
            _ => "it goes on faces",
        });
    }
    let parts: Vec<PartId> = kind
        .targets()
        .into_iter()
        .filter_map(|t| p.target_part(t))
        .collect();
    if matches!(kind, ConnectorKind::Pin(x) if x.holes.len() < 2) {
        return Some("a pin goes through holes of at least two parts");
    }
    // A bolt or pin may go through two sheets of one shell part.
    let through = matches!(kind, ConnectorKind::Pin(_) | ConnectorKind::Bolt(_));
    let twice = |i: usize| parts[..i].contains(&parts[i]) && !(through && p.is_shell(parts[i]));
    (0..parts.len())
        .any(twice)
        .then_some("its ends must be on different parts")
}

/// The checks of `Project::validate` for what format version 10 added. The refusals the
/// owner decided (2D, split lines and design studies with several parts) are here, so they
/// hold whichever command would break them.
pub(crate) fn check(p: &Project, out: &mut Vec<String>) {
    for part in &p.parts {
        if let Some(place) = &part.placement
            && let Some(why) = place.problem()
        {
            out.push(format!("Part '{}': {why}", part.name));
        }
        if part.placement.is_some() != part.file_geometry.is_some() {
            out.push(format!(
                "Part '{}' is moved, but its faces in the CAD file are not known.",
                part.name
            ));
        }
        if part.placement.is_some() && !part.split_lines.is_empty() {
            out.push(format!(
                "Part '{}' has split lines, so it cannot be moved. Delete its split lines first.",
                part.name
            ));
        }
    }
    for c in &p.material_cells {
        let mut seen = BTreeSet::new();
        for o in &c.own {
            if p.part(o.part).is_none() {
                out.push(format!(
                    "Material cell '{}' uses part {}, which does not exist.",
                    c.name, o.part
                ));
            }
            if p.material(o.material).is_none() {
                out.push(format!(
                    "Material cell '{}' uses material {}, which does not exist.",
                    c.name, o.material
                ));
            }
            if !seen.insert(o.part) {
                out.push(format!(
                    "Material cell '{}' has two materials for part '{}'.",
                    c.name,
                    p.part_name(o.part)
                ));
            }
        }
    }
    for s in &p.studies {
        check_study(p, s, out);
    }
}

/// What does not work yet in a study with several parts or connectors: 2D and split lines
/// (docs/UI.md, 0.9.4).
fn not_working_yet(p: &Project, s: &Study) -> Vec<String> {
    let mut out = Vec::new();
    let name = &s.name;
    if s.dimension.is_2d() && s.is_assembly() {
        out.push(format!(
            "Study '{name}' is 2D, and a 2D study works with one part only. Use a 3D study for \
             several parts."
        ));
    }
    if s.dimension.is_2d() && !s.assembly.connectors.is_empty() {
        out.push(format!(
            "Study '{name}' is 2D, and connectors only work in 3D."
        ));
    }
    if s.is_assembly() {
        for part in s.parts().into_iter().filter_map(|id| p.part(id)) {
            if !part.split_lines.is_empty() {
                out.push(format!(
                    "Part '{}' has split lines, which do not work yet in a study with several \
                     parts ('{name}'). Delete the split lines, or use the part in a study of \
                     its own.",
                    part.name
                ));
            }
        }
    }
    out
}

fn check_study(p: &Project, s: &Study, out: &mut Vec<String>) {
    let a = &s.assembly;
    if a.is_empty() {
        return;
    }
    let name = &s.name;
    if s.part.is_none() && s.is_assembly() {
        out.push(format!("Study '{name}' has parts but no first part."));
    }
    let mut seen = BTreeSet::new();
    for id in s.parts() {
        if !seen.insert(id) {
            out.push(format!(
                "Study '{name}' has part '{}' twice.",
                p.part_name(id)
            ));
        }
    }
    for id in a.more_parts.iter().filter(|id| p.part(**id).is_none()) {
        out.push(format!(
            "Study '{name}' uses part {id}, which does not exist."
        ));
    }
    out.extend(not_working_yet(p, s));
    if a.gap_limit.is_some_and(|g| !positive(g)) {
        out.push(format!(
            "Study '{name}': the gap that counts as touching must be above zero."
        ));
    }
    for j in &a.joints {
        let who = format!("Joint '{}'", j.name);
        p.check_target(&j.a, &who, out);
        p.check_target(&j.b, &who, out);
        if let Some(why) = joint_problem(p, &j.a, &j.b, j.kind) {
            out.push(format!("{who} {why}"));
        }
        if j.gap_limit.is_some_and(|g| !positive(g)) {
            out.push(format!(
                "{who}: the gap that counts as touching must be above zero."
            ));
        }
    }
    for c in &a.connectors {
        let who = format!("Connector '{}'", c.name);
        for t in c.kind.targets() {
            p.check_target(t, &who, out);
        }
        if let Some(m) = c.kind.material()
            && p.material(m).is_none()
        {
            out.push(format!("{who} uses material {m}, which does not exist."));
        }
        if let Some(why) = value_problem(&c.kind).or_else(|| picks_problem(p, &c.kind)) {
            out.push(format!("{who}: {why}."));
        }
    }
}

/// Lines for `Project::warnings`: joints and connectors that cannot work as they are.
pub(crate) fn warnings(p: &Project, s: &Study) -> Vec<String> {
    let mut out = Vec::new();
    for j in &s.assembly.joints {
        if !j.suppressed && !j.has_picks() {
            out.extend(joint_faces_problem(j));
        }
    }
    for c in s.assembly.connectors.iter().filter(|c| !c.suppressed) {
        for why in connector_problems(p, &c.kind) {
            out.push(format!("Connector '{}': {why}.", c.name));
        }
    }
    out
}

fn joint_faces_problem(j: &Joint) -> Option<String> {
    if j.kind == JointKind::NotJoined {
        return None; // it would hold nothing anyway
    }
    let other = |t: &Target| !matches!(t, Target::Faces { .. });
    Some(if other(&j.a) || other(&j.b) {
        format!(
            "Joint '{}' lost what it joins: pick it again or delete the joint.",
            j.name
        )
    } else if j.by_hand {
        format!(
            "Joint '{}' needs faces: pick them again or delete the joint.",
            j.name
        )
    } else {
        format!(
            "Joint '{}': the two parts do not touch any more. Move a part, type a larger gap, or \
             delete the joint.",
            j.name
        )
    })
}

/// The parts and frames of the study that nothing holds: no path over holding joints,
/// connectors and fixtures to a fixture (or a spring to the ground). In groups that are
/// joined to each other. Empty for a study of one part or frame (the solver's own check
/// covers it). A part held only by sliding joints or a pin can still move some ways: that
/// stays the solver's check.
pub fn loose_items(p: &Project, study: StudyId) -> Vec<Vec<StudyItem>> {
    let Some(s) = p.study(study) else {
        return Vec::new();
    };
    let items = s.items();
    if items.len() < 2 {
        return Vec::new();
    }
    let at = |id: StudyItem| items.iter().position(|x| *x == id);
    // `group[i]`: the group of item i; the last entry is the ground.
    let ground = items.len();
    let mut group: Vec<usize> = (0..=ground).collect();
    let mut join = |a: usize, b: usize| {
        let (from, to) = (group[a], group[b]);
        for g in &mut group {
            if *g == from {
                *g = to;
            }
        }
    };
    for j in s.active_joints().filter(|j| j.holds() && j.has_picks()) {
        if let Some((a, b)) = j.items()
            && let (Some(a), Some(b)) = (at(a), at(b))
        {
            join(a, b);
        }
    }
    for c in s.assembly.connectors.iter().filter(|c| !c.suppressed) {
        let parts = c.kind.parts(p).into_iter().map(StudyItem::Part);
        let on: Vec<usize> = parts.filter_map(at).collect();
        for w in on.windows(2) {
            join(w[0], w[1]);
        }
        if let (true, Some(first)) = (c.kind.is_grounded(), on.first()) {
            join(*first, ground);
        }
    }
    let fixtures = p
        .fixture_cell(s.fixture_cell)
        .map_or(&[][..], |c| &c.fixtures);
    for f in fixtures.iter().filter(|f| !f.suppressed) {
        if matches!(f.target, Target::Body) {
            return Vec::new();
        }
        if let Some(i) = p.target_item(&f.target).and_then(at) {
            join(i, ground);
        }
    }
    let mut out: Vec<(usize, Vec<StudyItem>)> = Vec::new();
    for (i, id) in items.iter().enumerate() {
        if group[i] == group[ground] {
            continue;
        }
        match out.iter_mut().find(|(g, _)| *g == group[i]) {
            Some((_, list)) => list.push(*id),
            None => out.push((group[i], vec![*id])),
        }
    }
    out.into_iter().map(|(_, list)| list).collect()
}

/// The parts of [`loose_items`].
pub fn loose_parts(p: &Project, study: StudyId) -> Vec<Vec<PartId>> {
    let parts = |group: Vec<StudyItem>| -> Vec<PartId> {
        (group.into_iter())
            .filter_map(|x| match x {
                StudyItem::Part(id) => Some(id),
                StudyItem::Frame(_) => None,
            })
            .collect()
    };
    (loose_items(p, study).into_iter())
        .map(parts)
        .filter(|g| !g.is_empty())
        .collect()
}

/// The sentences for [`loose_items`].
pub fn loose_part_problems(p: &Project, study: StudyId) -> Vec<String> {
    let has_shell = (p.study(study)).is_some_and(|s| s.parts().iter().any(|id| p.is_shell(*id)));
    loose_items(p, study)
        .into_iter()
        .map(|group| match group.as_slice() {
            // Beams are joined to shells only.
            [StudyItem::Frame(id)] => format!(
                "The beams '{}' are not held{}. {}, or remove them from this study.",
                p.frame_name(*id),
                if has_shell { " or joined" } else { "" },
                if has_shell {
                    "Add a fixture, or a joint with a part calculated as a shell"
                } else {
                    "Add a fixture to them (beams cannot be joined to a solid yet)"
                }
            ),
            [one] => format!(
                "The part '{}' is not held or joined. Add a joint, a connector or a fixture, or \
                 remove it from this study.",
                p.item_name(*one)
            ),
            many => {
                let names: Vec<String> = many
                    .iter()
                    .map(|id| format!("'{}'", p.item_name(*id)))
                    .collect();
                let frames = many.iter().any(|x| matches!(x, StudyItem::Frame(_)));
                format!(
                    "The parts {}{} are joined to each other but not held. Add a fixture, or join \
                     one of them to a part that is held.",
                    if frames { "and beams " } else { "" },
                    crate::command::join_and(&names)
                )
            }
        })
        .collect()
}

/// True when the study has a part calculated as a shell, or a frame of beams.
pub fn has_shells_or_beams(p: &Project, s: &Study) -> bool {
    !s.frames().is_empty() || s.parts().iter().any(|id| p.is_shell(*id))
}

/// True when things in the study can touch, so that its joints must be searched for: several
/// parts, a shell of several faces, or a shell and a frame.
fn has_joints(p: &Project, s: &Study) -> bool {
    let faces: usize = (s.parts().iter())
        .filter_map(|id| p.part(*id)?.shell.as_ref())
        .map(|shell| shell.faces.len())
        .sum();
    s.is_assembly() || faces > 1 || (faces > 0 && !s.frames().is_empty())
}

/// Everything about the study's parts, joints and connectors that must stop a run, in plain
/// English (empty = fine, always so for a study of one solid without connectors). The solver
/// calls it before it meshes; the app can show it before Run.
pub fn run_problems(p: &Project, study: StudyId) -> Vec<String> {
    let Some(s) = p.study(study) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    let thin = has_shells_or_beams(p, s);
    if s.assembly.is_empty() && !thin {
        return out;
    }
    if thin {
        for part in s.parts().into_iter().filter_map(|id| p.part(id)) {
            out.extend(crate::shell::problems(part));
        }
        for f in s.frames().iter().filter_map(|id| p.frame(*id)) {
            out.extend(crate::beams::problems(f));
        }
        out.extend(crate::beams::lonely_points(p, s));
    }
    for c in s.assembly.connectors.iter().filter(|c| !c.suppressed) {
        let problems = connector_problems(p, &c.kind);
        if problems.is_empty() {
            out.extend(sheet_holes::not_flat(p, c));
        }
        for why in problems {
            out.push(format!("Connector '{}': {why}.", c.name));
        }
    }
    // The commands refuse these already; a project made another way is stopped here.
    let early = not_working_yet(p, s);
    if s.items().len() < 2 && !has_joints(p, s) || !early.is_empty() {
        out.extend(early);
        return out;
    }
    if !joints_current(p, study) {
        out.push(format!(
            "The joints of study '{}' do not match its parts any more. Find the joints again.",
            s.name
        ));
        return out; // the rest would be about old joints
    }
    let search = s.assembly.search.as_ref();
    for o in search.map_or(&[][..], |x| &x.overlaps) {
        out.push(format!(
            "The parts '{}' and '{}' go into each other by {}. Move one of them or change the \
             CAD file; a very small overlap (below the gap limit) counts as touching.",
            p.part_name(o.a),
            p.part_name(o.b),
            crate::units::length_text(p.display_units, o.depth)
        ));
    }
    for j in s.active_joints().filter(|j| j.holds()) {
        if !j.has_picks() {
            out.extend(joint_faces_problem(j));
        } else if j.facts.is_none() && !j.is_faces_of_two_parts() {
            out.push(format!(
                "Joint '{}': its two sides do not touch. Type a larger gap for this joint, pick \
                 something else, or switch it off.",
                j.name
            ));
        } else if j.facts.is_none() {
            out.push(format!(
                "Joint '{}': its faces are farther apart than the gap that counts as touching. \
                 Type a larger gap for this joint, or pick other faces.",
                j.name
            ));
        }
    }
    let stop = s.solver_settings.free_parts.is_stop();
    if stop {
        out.extend(loose_part_problems(p, study));
    }
    out
}

// ---------------------------------------------------------------------------------
// The stamp of a search.

/// The version of the search for joints of shells and beams. One more when it finds other joints
/// than before, so that the joints of saved projects are found again.
const SHEET_SEARCH: u32 = 6;

/// The version of the calculation of edges of sheets that end inside a solid. One more when it gives other results for the
/// same joints, so that results from before are shown as out of date.
const BURIED_EDGES: u32 = 1;

/// Whether a joint holds an edge of a sheet that ends inside a solid, by what the search measured.
fn holds_buried_edge(p: &Project, s: &Study, j: &Joint) -> bool {
    let solid = |t: &Target| match t {
        Target::Faces { part, .. } => !p.is_shell(*part),
        _ => false,
    };
    let edge = |t: &Target| matches!(t, Target::PartEdges { .. });
    let limit = s.assembly.search.as_ref().map_or(0.0, |x| x.gap_limit);
    let deep = |f: JointFacts| f.distance.is_some_and(|d| d > f.gap.max(limit));
    (edge(&j.a) && solid(&j.b) || edge(&j.b) && solid(&j.a)) && j.facts.is_some_and(deep)
}

/// Fingerprint of everything a search for joints depends on. `None` for a study in which
/// nothing can touch (one solid, or beams only).
pub fn joints_key(p: &Project, study: StudyId) -> Option<String> {
    #[derive(Serialize)]
    struct Key<'a> {
        parts: Vec<(PartId, &'a str, Option<u32>, Option<&'a crate::Placement>)>,
        gap: Option<f64>,
        own_gaps: Vec<(PartId, PartId, f64)>,
        by_hand: Vec<(&'a Target, &'a Target, Option<f64>)>,
        // Shells and beams (file format version 12). Left out when there are none, so the
        // joints of a version 10 file stay up to date.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        shells: Vec<(PartId, ShellInputs)>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        frames: Vec<(FrameId, FrameShape<'a>)>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        sheet_gaps: Vec<(&'a Target, &'a Target, f64)>,
        /// [`SHEET_SEARCH`] in a study with shells or beams.
        #[serde(skip_serializing_if = "Option::is_none")]
        search: Option<u32>,
    }
    let s = p.study(study).filter(|s| has_joints(p, s))?;
    let mut parts: Vec<_> = s
        .parts()
        .into_iter()
        .filter_map(|id| p.part(id))
        .map(|x| {
            (
                x.id,
                x.step.sha256.as_str(),
                x.body.as_ref().map(|b| b.index),
                x.placement.as_ref(),
            )
        })
        .collect();
    parts.sort_by_key(|x| x.0);
    let hand = |a, b| {
        s.active_joints()
            .any(|j| j.by_hand && j.is_faces_of_two_parts() && j.joins(a, b))
    };
    let mut own_gaps: Vec<_> = s
        .active_joints()
        .filter(|j| !j.by_hand && j.is_faces_of_two_parts())
        .filter_map(|j| {
            let (a, b) = j.parts()?;
            Some((a.min(b), a.max(b), j.gap_limit.filter(|_| !hand(a, b))?))
        })
        .collect();
    own_gaps.sort_by_key(|x| (x.0, x.1));
    let by_hand = s
        .active_joints()
        .filter(|j| j.by_hand)
        .map(|j| (&j.a, &j.b, j.gap_limit))
        .collect();
    let shells = (s.parts().into_iter())
        .filter_map(|id| Some((id, shell_inputs(p.part(id)?)?)))
        .collect();
    let joined: Vec<&Target> = s.active_joints().flat_map(|j| [&j.a, &j.b]).collect();
    let frames = (s.frames().iter())
        .filter_map(|id| Some((*id, frame_shape(p, p.frame(*id)?, &joined))))
        .collect();
    let sheet_gaps = (s.active_joints())
        .filter(|j| !j.by_hand && !j.is_faces_of_two_parts())
        .filter_map(|j| Some((&j.a, &j.b, j.gap_limit?)))
        .collect();
    let key = Key {
        search: has_shells_or_beams(p, s).then_some(SHEET_SEARCH),
        shells,
        frames,
        sheet_gaps,
        parts,
        gap: s.assembly.gap_limit,
        own_gaps,
        by_hand,
    };
    let json = serde_json::to_vec(&key).ok()?;
    Some(format!("{:x}", Sha256::digest(&json)))
}

/// True when the study's joints match its parts as they are now, or it has no joints to
/// find (one solid).
pub fn joints_current(p: &Project, study: StudyId) -> bool {
    match joints_key(p, study) {
        None => true,
        key => {
            key.as_deref()
                == p.study(study)
                    .and_then(|s| s.assembly.search.as_ref())
                    .map(|x| x.key.as_str())
        }
    }
}

/// The studies whose joints must be found again.
pub fn stale_studies(p: &Project) -> Vec<StudyId> {
    p.studies
        .iter()
        .map(|s| s.id)
        .filter(|id| !joints_current(p, *id))
        .collect()
}

// ---------------------------------------------------------------------------------
// The inputs fingerprint.

/// The assembly side of a study's inputs, for `study_inputs_hash`. Parts are numbered by
/// their place in the study.
#[derive(Serialize)]
pub(crate) struct AssemblyInputs<'a> {
    parts: Vec<PartInputs<'a>>,
    /// The part of each fixture, load and mesh control in order (a face number alone does
    /// not say which part).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    on: Vec<Option<usize>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    joints: Vec<(JointKind, Place, Place, Option<f64>)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    connectors: Vec<(&'a ConnectorKind, Vec<Place>, Option<String>)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gap: Option<f64>,
    // File format version 12, left out when there are none.
    /// Joints other than faces on faces: a face, an edge, a beam and a point can have the
    /// same number, so each side says what it is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sheet_joints: Vec<(JointKind, SheetPlace, SheetPlace, Option<f64>)>,
    /// [`BURIED_EDGES`] if a joint holds such an edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    buried: Option<u32>,
    /// The frames, with their material.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    frames: Vec<(FrameId, FrameShape<'a>, Option<String>)>,
}

/// (kind of pick, item number, numbers of the picks sorted)
type SheetPlace = (&'static str, Option<usize>, Vec<u32>);

/// Each face of a shell in order of its number: (face, thickness, where the face is).
type ShellInputs = Vec<(FaceId, Option<f64>, crate::shell::SurfacePosition)>;

fn shell_inputs(part: &Part) -> Option<ShellInputs> {
    let shell = part.shell.as_ref()?;
    let mut out: ShellInputs = (shell.faces.iter())
        .map(|f| (f.face, f.thickness(), shell.position(f)))
        .collect();
    out.sort_by_key(|x| x.0);
    Some(out)
}

/// What a frame is, without names, without the lines it came from and without the points
/// that nothing uses.
#[derive(Serialize)]
struct FrameShape<'a> {
    points: Vec<&'a crate::beams::BeamPoint>,
    beams: Vec<BeamInputs>,
}

#[derive(Serialize)]
struct BeamInputs {
    id: BeamId,
    ends: (BeamPointId, BeamPointId),
    section: Option<crate::cross_section::SectionShape>,
    direction: Option<Vec3>,
    hinges: (bool, bool),
}

/// `on`: the targets whose points count as used, besides the ends of the beams.
fn frame_shape<'a>(p: &Project, f: &'a crate::beams::BeamFrame, on: &[&Target]) -> FrameShape<'a> {
    let mut used: BTreeSet<BeamPointId> = f.beams.iter().flat_map(|b| [b.a, b.b]).collect();
    for t in on {
        if let Target::BeamPoints { frame, points } = t
            && *frame == f.id
        {
            used.extend(points);
        }
    }
    let beam = |b: &crate::beams::Beam| BeamInputs {
        id: b.id,
        ends: (b.a, b.b),
        section: (b.section.and_then(|s| p.cross_section(s))).map(|s| s.shape),
        direction: b.direction,
        hinges: (b.hinge_a, b.hinge_b),
    };
    FrameShape {
        points: f.points.iter().filter(|x| used.contains(&x.id)).collect(),
        beams: f.beams.iter().map(beam).collect(),
    }
}

#[derive(Serialize)]
struct PartInputs<'a> {
    sha256: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    placement: Option<&'a crate::Placement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shell: Option<ShellInputs>,
}

/// (part number, faces or edges sorted)
type Place = (Option<usize>, Vec<u32>);

fn material_text(m: &Material, o: Option<&MaterialOrientation>) -> Option<String> {
    let orientation = o.filter(|o| m.orthotropic.is_some() && !o.is_default());
    serde_json::to_string(&(
        (m.youngs_modulus, m.poisson_ratio, m.density),
        (
            m.yield_strength,
            m.ultimate_strength,
            m.compressive_strength,
        ),
        &m.orthotropic,
        orientation,
    ))
    .ok()
}

/// `None` when the study is as in 0.9.3: one solid, whole file, not moved, no connectors.
/// (The material of a one-part study is hashed with the study.)
pub(crate) fn inputs<'a>(p: &'a Project, s: &'a Study) -> Option<AssemblyInputs<'a>> {
    let ids = s.parts();
    let several = s.is_assembly();
    let parts: Vec<PartInputs<'a>> = ids
        .iter()
        .filter_map(|id| p.part(*id))
        .map(|x| PartInputs {
            sha256: &x.step.sha256,
            body: x.body.as_ref().map(|b| b.index),
            placement: x.placement.as_ref(),
            material: several
                .then(|| p.part_material(s, x.id))
                .flatten()
                .and_then(|(m, o)| material_text(m, Some(o))),
            shell: shell_inputs(x),
        })
        .collect();
    let active: Vec<&Connector> = s
        .assembly
        .connectors
        .iter()
        .filter(|c| !c.suppressed)
        .collect();
    let plain = !several
        && active.is_empty()
        && s.frames().is_empty()
        && parts
            .iter()
            .all(|x| x.body.is_none() && x.placement.is_none() && x.shell.is_none());
    if plain {
        return None;
    }
    let number = |t: &Target| {
        let part = p.target_part(t)?;
        ids.iter().position(|x| *x == part)
    };
    let place = |t: &Target| -> Place {
        let mut items: Vec<u32> = match t {
            Target::PartEdges { edges, .. } => edges.iter().map(|e| e.0).collect(),
            _ => p.target_faces(t).iter().map(|f| f.id.0).collect(),
        };
        items.sort_unstable();
        items.dedup();
        (number(t), items)
    };
    let items = s.items();
    let sheet_place = |t: &Target| -> SheetPlace {
        let kind = match t {
            Target::Faces { .. } => "faces",
            Target::PartEdges { .. } => "edges",
            Target::Beams { .. } => "beams",
            _ => "points",
        };
        let on = item_of(t).and_then(|x| items.iter().position(|y| *y == x));
        (kind, on, pick_numbers(t))
    };
    let cell = p.material_cell(s.material_cell);
    let fixtures = (p.fixture_cell(s.fixture_cell).into_iter())
        .flat_map(|c| &c.fixtures)
        .filter(|f| !f.suppressed)
        .map(|f| &f.target);
    let loads = (p.load_cell(s.load_cell).into_iter())
        .flat_map(|c| &c.loads)
        .filter(|l| !l.suppressed)
        .map(|l| &l.target);
    let joined = (s.active_joints().filter(|j| j.holds())).flat_map(|j| [&j.a, &j.b]);
    let used: Vec<&Target> = fixtures.chain(loads).chain(joined).collect();
    let frames = (s.frames().iter())
        .filter_map(|id| p.frame(*id))
        .map(|f| {
            let material = (p.frame_material(s, f.id))
                .and_then(|m| material_text(m, cell.map(|c| &c.orientation)));
            (f.id, frame_shape(p, f, &used), material)
        })
        .collect();
    let mut on = Vec::new();
    if several {
        if let Some(c) = p.fixture_cell(s.fixture_cell) {
            on.extend(
                c.fixtures
                    .iter()
                    .filter(|f| !f.suppressed)
                    .map(|f| number(&f.target)),
            );
        }
        if let Some(c) = p.load_cell(s.load_cell) {
            on.extend(
                c.loads
                    .iter()
                    .filter(|l| !l.suppressed)
                    .map(|l| number(&l.target)),
            );
        }
        if let Some(c) = p.mesh_cell(s.mesh_cell) {
            on.extend(c.settings.controls.iter().map(|m| match &m.region {
                MeshRegion::Target { target } => number(target),
                _ => None,
            }));
        }
    }
    Some(AssemblyInputs {
        parts,
        on,
        joints: s
            .active_joints()
            .filter(|j| j.holds() && j.is_faces_of_two_parts())
            .map(|j| (j.kind, place(&j.a), place(&j.b), j.gap_limit))
            .collect(),
        sheet_joints: s
            .active_joints()
            .filter(|j| j.holds() && !j.is_faces_of_two_parts())
            .map(|j| (j.kind, sheet_place(&j.a), sheet_place(&j.b), j.gap_limit))
            .collect(),
        buried: (s
            .active_joints()
            .any(|j| j.holds() && holds_buried_edge(p, s, j)))
        .then_some(BURIED_EDGES),
        frames,
        connectors: active
            .into_iter()
            .map(|c| {
                let places = c.kind.targets().into_iter().map(place).collect();
                let material = c
                    .kind
                    .material()
                    .and_then(|m| p.material(m))
                    .and_then(|m| material_text(m, None));
                (&c.kind, places, material)
            })
            .collect(),
        gap: s.assembly.gap_limit.filter(|_| has_joints(p, s)),
    })
}

// ---------------------------------------------------------------------------------
// Commands.

fn rejected(msg: impl Into<String>) -> CommandError {
    CommandError::Rejected(msg.into())
}

fn study_mut(p: &mut Project, id: StudyId) -> Result<&mut Study, CommandError> {
    p.study_mut(id).ok_or(CommandError::NotFound {
        kind: "study",
        id: id.0,
    })
}

/// Sets the study's parts, the first one first.
pub(crate) fn set_parts(
    p: &mut Project,
    study: StudyId,
    parts: &[PartId],
) -> Result<(), CommandError> {
    for id in parts {
        if p.part(*id).is_none() {
            return Err(CommandError::NotFound {
                kind: "part",
                id: id.0,
            });
        }
    }
    let s = study_mut(p, study)?;
    s.part = parts.first().copied();
    s.assembly.more_parts = parts.get(1..).unwrap_or_default().to_vec();
    Ok(())
}

/// Keeps every study's joints in step with its parts after a command: an automatic joint
/// the user never touched goes when one of its parts leaves the study, and is named after
/// its parts as they are called now. A study in which nothing can touch keeps no search.
pub(crate) fn tidy(p: &mut Project) {
    for i in 0..p.studies.len() {
        if p.studies[i].assembly.is_empty() {
            continue;
        }
        let (items, search) = (p.studies[i].items(), has_joints(p, &p.studies[i]));
        let mut a = std::mem::take(&mut p.studies[i].assembly);
        a.joints.retain(|j| {
            j.by_hand
                || j.edited
                || (j.items()).is_some_and(|(x, y)| items.contains(&x) && items.contains(&y))
        });
        for j in a.joints.iter_mut().filter(|j| !j.by_hand && !j.edited) {
            j.name = joint_name(p, &j.a, &j.b);
        }
        if !search {
            a.search = None;
        }
        p.studies[i].assembly = a;
    }
}

fn same_picks(a: &Target, b: &Target) -> bool {
    item_of(a).is_some()
        && item_of(a) == item_of(b)
        && std::mem::discriminant(a) == std::mem::discriminant(b)
        && pick_numbers(a) == pick_numbers(b)
}

fn joint_picks(
    p: &Project,
    s: &Study,
    (a, b): (&Target, &Target),
    kind: JointKind,
) -> Result<(), CommandError> {
    let (Some(x), Some(y)) = (item_of(a), item_of(b)) else {
        return Err(rejected("Pick faces on two parts."));
    };
    if pick_numbers(a).is_empty() || pick_numbers(b).is_empty() {
        return Err(rejected(if faces_of_two_parts(a, b) {
            "Pick at least one face on each of the two parts."
        } else {
            "Pick something on both sides of the joint."
        }));
    }
    if let (StudyItem::Part(part), true) = (x, x == y)
        && !p.is_shell(part)
    {
        return Err(rejected("A joint needs faces of two different parts."));
    }
    if let Some(why) = joint_problem(p, a, b, kind) {
        return Err(rejected(format!("This joint {why}")));
    }
    for item in [x, y] {
        match item {
            StudyItem::Part(id) => in_study(p, s, &[id])?,
            StudyItem::Frame(id) if !s.has_frame(id) => {
                return Err(rejected(format!(
                    "Beams '{}' are not in study '{}'. Add them to the study first.",
                    p.frame_name(id),
                    s.name
                )));
            }
            StudyItem::Frame(_) => {}
        }
    }
    Ok(())
}

fn in_study(p: &Project, s: &Study, parts: &[PartId]) -> Result<(), CommandError> {
    match parts.iter().find(|id| !s.has_part(**id)) {
        Some(id) => Err(rejected(format!(
            "Part '{}' is not in study '{}'. Add it to the study first.",
            p.part_name(*id),
            s.name
        ))),
        None => Ok(()),
    }
}

fn get_study(p: &Project, id: StudyId) -> Result<&Study, CommandError> {
    p.study(id).ok_or(CommandError::NotFound {
        kind: "study",
        id: id.0,
    })
}

pub(crate) fn add_joint(
    p: &mut Project,
    study: StudyId,
    name: &str,
    (a, b): (&Target, &Target),
    kind: JointKind,
    gap_limit: Option<f64>,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    joint_picks(p, get_study(p, study)?, (a, b), kind)?;
    let id = JointId(p.allocate_id());
    let mut joint = Joint {
        id,
        name: name.trim().to_string(),
        a: a.clone(),
        b: b.clone(),
        kind,
        suppressed: false,
        by_hand: true,
        edited: false,
        gap_limit,
        facts: None,
    };
    if joint.name.is_empty() {
        joint.name = joint_name(p, a, b);
    }
    study_mut(p, study)?.assembly.joints.push(joint);
    fx.created.push(id.0);
    fx.touched.push(study);
    Ok(())
}

pub(crate) fn update_joint(
    p: &mut Project,
    id: JointId,
    name: &str,
    (a, b): (&Target, &Target),
    kind: JointKind,
    gap_limit: Option<f64>,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(rejected("Give the joint a name."));
    }
    let (s, old) = p.joint(id).ok_or(CommandError::NotFound {
        kind: "joint",
        id: id.0,
    })?;
    let study = s.id;
    let same_faces = same_picks(&old.a, a) && same_picks(&old.b, b);
    if !same_faces {
        joint_picks(p, s, (a, b), kind)?;
    }
    let j = study_mut(p, study)?
        .assembly
        .joints
        .iter_mut()
        .find(|j| j.id == id);
    if let Some(j) = j {
        if !same_faces {
            j.by_hand = true;
            j.facts = None;
            j.a = a.clone();
            j.b = b.clone();
        }
        j.edited |= !j.by_hand;
        j.name = name.trim().to_string();
        j.kind = kind;
        j.gap_limit = gap_limit;
    }
    fx.touched.push(study);
    Ok(())
}

/// `Command::SetFoundJoints` (see the module text for the rules).
pub(crate) fn set_found(
    p: &mut Project,
    study: StudyId,
    found: &FoundJoints,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    get_study(p, study)?;
    if joints_key(p, study).as_ref() != Some(&found.key) {
        return Err(rejected(
            "These joints were found for other parts or places. Find the joints again.",
        ));
    }
    let faces = |part: PartId, faces: &[FaceId]| Target::Faces {
        part,
        faces: faces.to_vec(),
    };
    let pairs =
        (found.pairs.iter()).map(|f| (faces(f.a, &f.a_faces), faces(f.b, &f.b_faces), f.facts));
    let sheets = (found.sheets.iter()).map(|f| (f.a.clone(), f.b.clone(), f.facts));
    let all: Vec<(Target, Target, JointFacts)> = pairs.chain(sheets).collect();
    let s = get_study(p, study)?;
    let unfit =
        || rejected("The joints found do not fit the parts of this study. Find the joints again.");
    for (i, (a, b, _)) in all.iter().enumerate() {
        let here = |t: &Target| item_of(t).is_some_and(|x| s.has_item(x));
        let picked = |t: &Target| !pick_numbers(t).is_empty();
        let sheet = i >= found.pairs.len();
        let twice = all[..i].iter().any(|(c, d, _)| {
            if sheet {
                same_picks(a, c) && same_picks(b, d) || same_picks(a, d) && same_picks(b, c)
            } else {
                same_place((a, b), (c, d)).is_some()
            }
        });
        if !here(a)
            || !here(b)
            || twice
            || sheet == faces_of_two_parts(a, b)
            || sheet && !(picked(a) && picked(b))
            || joint_problem(p, a, b, JointKind::Bonded).is_some()
        {
            return Err(unfit());
        }
    }
    let items = s.items();
    let mut a = std::mem::take(&mut study_mut(p, study)?.assembly);
    let before = a.joints.clone();
    let here = |j: &Joint| {
        j.items()
            .is_some_and(|(x, y)| items.contains(&x) && items.contains(&y))
    };
    let hand: Vec<Joint> = a.joints.iter().filter(|j| j.by_hand).cloned().collect();
    let by_hand = |x: &Target, y: &Target| {
        hand.iter()
            .any(|j| same_place((&j.a, &j.b), (x, y)).is_some())
    };
    // The automatic joints found again or made new.
    let mut touching: Vec<JointId> = Vec::new();
    for (sa, sb, facts) in all {
        if by_hand(&sa, &sb) {
            continue;
        }
        let mut best: Option<(usize, usize)> = None;
        for (i, j) in a.joints.iter().enumerate() {
            if !j.by_hand
                && !touching.contains(&j.id)
                && let Some(n) = same_place((&j.a, &j.b), (&sa, &sb))
                && best.is_none_or(|(_, most)| n > most)
            {
                best = Some((i, n));
            }
        }
        match best {
            Some((i, _)) => {
                let j = &mut a.joints[i];
                (j.a, j.b, j.facts) = (sa, sb, Some(facts));
                touching.push(j.id);
            }
            None => {
                let id = JointId(p.allocate_id());
                a.joints.push(Joint {
                    id,
                    name: joint_name(p, &sa, &sb),
                    a: sa,
                    b: sb,
                    kind: JointKind::Bonded,
                    suppressed: false,
                    by_hand: false,
                    edited: false,
                    gap_limit: None,
                    facts: Some(facts),
                });
                touching.push(id);
                fx.created.push(id.0);
            }
        }
    }
    // A place now joined by hand, or that no longer touches, has no automatic joint.
    a.joints.retain(|j| {
        j.by_hand || !here(j) || (touching.contains(&j.id) || j.edited) && !by_hand(&j.a, &j.b)
    });
    for j in &mut a.joints {
        if j.by_hand {
            if here(j) {
                j.facts = found
                    .by_hand
                    .iter()
                    .find(|(id, _)| *id == j.id)
                    .and_then(|(_, f)| *f);
            }
        } else if here(j) && !touching.contains(&j.id) {
            j.facts = None;
            // The others are found again by their picks, so they keep them.
            if let (true, Some((x, y))) = (j.is_faces_of_two_parts(), j.parts()) {
                (j.a, j.b) = (faces(x, &[]), faces(y, &[]));
            }
        }
    }
    a.search = Some(JointSearch {
        key: found.key.clone(),
        gap_limit: found.gap_limit,
        overlaps: found.overlaps.clone(),
    });
    if a.joints != before {
        fx.touched.push(study);
    }
    study_mut(p, study)?.assembly = a;
    // The own gap of a joint found by its picks is stamped with them, and the search may have
    // changed them.
    if let Some(key) = joints_key(p, study)
        && let Some(search) = &mut study_mut(p, study)?.assembly.search
    {
        search.key = key;
    }
    Ok(())
}

fn connector_ok(p: &Project, s: &Study, kind: &ConnectorKind) -> Result<(), CommandError> {
    let say = |why: &str| rejected(format!("This {} cannot be made: {why}.", kind.noun()));
    if s.dimension.is_2d() {
        return Err(rejected("Connectors only work in 3D studies."));
    }
    if let Some(why) = value_problem(kind).or_else(|| picks_problem(p, kind)) {
        return Err(say(why));
    }
    in_study(p, s, &kind.parts(p))?;
    match connector_problems(p, kind).first() {
        Some(why) => Err(say(why)),
        None => Ok(()),
    }
}

pub(crate) fn add_connector(
    p: &mut Project,
    study: StudyId,
    name: &str,
    kind: &ConnectorKind,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(rejected("Give the connector a name."));
    }
    connector_ok(p, get_study(p, study)?, kind)?;
    let id = ConnectorId(p.allocate_id());
    study_mut(p, study)?.assembly.connectors.push(Connector {
        id,
        name: name.trim().to_string(),
        suppressed: false,
        kind: kind.clone(),
    });
    fx.created.push(id.0);
    fx.touched.push(study);
    Ok(())
}

pub(crate) fn update_connector(
    p: &mut Project,
    id: ConnectorId,
    name: &str,
    kind: &ConnectorKind,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(rejected("Give the connector a name."));
    }
    let (s, _) = p.connector(id).ok_or(CommandError::NotFound {
        kind: "connector",
        id: id.0,
    })?;
    connector_ok(p, s, kind)?;
    let study = s.id;
    let all = &mut study_mut(p, study)?.assembly.connectors;
    if let Some(c) = all.iter_mut().find(|c| c.id == id) {
        c.name = name.trim().to_string();
        c.kind = kind.clone();
    }
    fx.touched.push(study);
    Ok(())
}

/// Moves a part, with everything that was made from its faces and edges.
pub(crate) fn set_placement(
    p: &mut Project,
    part: PartId,
    placement: Option<&crate::Placement>,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let placement = placement.filter(|x| !x.is_identity()).copied();
    if let Some(why) = placement.and_then(|x| x.problem()) {
        return Err(rejected(why));
    }
    let old = p
        .part(part)
        .ok_or(CommandError::NotFound {
            kind: "part",
            id: part.0,
        })?
        .clone();
    if !old.split_lines.is_empty() {
        return Err(rejected(format!(
            "Part '{}' has split lines, so it cannot be moved. Delete its split lines first.",
            old.name
        )));
    }
    let shapes: Vec<String> = p
        .sections
        .iter()
        .filter(|s| s.part == part)
        .map(|s| format!("'{}'", s.name))
        .collect();
    if !shapes.is_empty() {
        return Err(rejected(format!(
            "Part '{}' has 2D shapes cut from it ({}), which would not move with it. Delete \
             them first, or import the part again for the 3D study.",
            old.name,
            crate::command::join_and(&shapes)
        )));
    }
    if old.placement == placement {
        return Ok(());
    }
    if let Some(x) = p.part_mut(part) {
        x.place(placement);
    }

    let mut systems = Vec::new();
    for i in 0..p.coordinate_systems.len() {
        let c = &p.coordinate_systems[i];
        if !matches!(c.definition, crate::CsDefinition::FaceEdge { part: on, .. } if on == part) {
            continue;
        }
        let frame: Frame = crate::coords::resolve(p, &c.definition).map_err(rejected)?;
        if frame != c.frame {
            systems.push(c.id);
        }
        p.coordinate_systems[i].frame = frame;
    }
    // Material directions are in the part's own axes, so they turn with it by themselves.
    let spins = |c: &LoadCell| {
        c.loads.iter().any(|l| {
            matches!(&l.kind, LoadKind::Centrifugal {
                axis: SpinAxis::Face { part: on, .. } | SpinAxis::Edge { part: on, .. }, ..
            } if *on == part)
        })
    };
    fx.touched = p
        .studies
        .iter()
        .filter(|s| {
            s.has_part(part)
                || p.load_cell(s.load_cell).is_some_and(spins)
                || systems
                    .iter()
                    .any(|cs| crate::command::studies_using_system(p, *cs).contains(&s.id))
        })
        .map(|s| s.id)
        .collect();
    Ok(())
}
