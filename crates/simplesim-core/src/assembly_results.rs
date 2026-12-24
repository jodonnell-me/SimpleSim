//! What a run of a study with several parts or connectors gives besides the fields every
//! run has: numbers per part, joint and connector, the areas where the stress is not
//! reliable, and the notes about every approximation (docs/UI.md, "0.9.4 — owner decisions
//! 2026-12-22", sections 2, 3 and 5).
//!
//! It is in [`crate::run::RunResults::assembly`], in memory only, never in the file. Units:
//! mm, N, MPa, N·mm. `simplesim_solver` fills it in.
//!
//! # Signs
//! - The force and moment of a joint ([`JointResult`]) act **on its first side**
//!   (`Joint::a`); the other side gets the opposite. The moment is about
//!   [`JointResult::point`].
//! - The force and moment at each end of a connector ([`ConnectorEnd`]) act **on the part**
//!   there, the moment about [`ConnectorEnd::point`].
//! - A pull ([`SectionForces::pull`], [`ConnectorResult::pull`]) is above zero in tension.

use std::ops::Range;

use crate::assembly::{JointKind, StudyItem};
use crate::ids::{ConnectorId, JointId, PartId};
use crate::run::{FeMesh, Point};
use crate::stress::Strengths;

/// A value at a node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtNode {
    /// The value.
    pub value: f64,
    /// The node (index into `FeMesh::nodes`).
    pub node: usize,
    /// Its place (mm).
    pub position: Point,
}

/// The numbers of one part.
#[derive(Debug, Clone, PartialEq)]
pub struct PartResult {
    /// The part.
    pub part: PartId,
    /// Its name.
    pub name: String,
    /// Its material's name.
    pub material: String,
    /// The strengths of its material.
    pub strengths: Strengths,
    /// Mass (t); 0 when the material has no density.
    pub mass: f64,
    /// Volume of its mesh (mm³).
    pub volume: f64,
    /// Its nodes in the mesh.
    pub nodes: Range<usize>,
    /// Its elements in the mesh.
    pub elements: Range<usize>,
    /// The highest von Mises stress (MPa).
    pub highest_stress: Option<AtNode>,
    /// The highest von Mises stress away from joint edges and connectors (MPa); `None` when
    /// the whole part is near one.
    pub highest_stress_elsewhere: Option<AtNode>,
    /// The lowest factor of safety against yield (yield strength / von Mises stress) with
    /// the part's own strength; `None` when its material has no yield strength or it has no
    /// stress.
    pub lowest_factor_of_safety: Option<AtNode>,
    /// The same away from joint edges and connectors.
    pub lowest_factor_of_safety_elsewhere: Option<AtNode>,
    /// The largest displacement (mm).
    pub largest_displacement: Option<AtNode>,
    /// Its estimated error (%), as `ErrorEstimate::overall_percent` but over this part
    /// alone; `None` without an estimate.
    pub error_percent: Option<f64>,
}

/// How the two sides of a joint were connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointMethod {
    /// One mesh across the joint: every node of one side has its partner on the other.
    SharedMesh,
    /// Two meshes tied by calculation.
    Tied,
}

/// The numbers of one joint that holds (Bonded or Sliding).
#[derive(Debug, Clone, PartialEq)]
pub struct JointResult {
    /// The joint.
    pub joint: JointId,
    /// Its name.
    pub name: String,
    /// Bonded or Sliding.
    pub kind: JointKind,
    /// How it was connected.
    pub method: JointMethod,
    /// What its two sides are on: parts, or a frame of beams.
    pub items: [StudyItem; 2],
    /// Their names.
    pub names: [String; 2],
    /// Force on the first side (N).
    pub force: Point,
    /// Moment on the first side about `point` (N·mm).
    pub moment: Point,
    /// The middle of the joined area (mm).
    pub point: Point,
    /// The joined area (mm²); 0 for edges and beams.
    pub area: f64,
    /// The joined length (mm) of edges on something and of beams along a sheet.
    pub length: Option<f64>,
    /// Distance between what is calculated on the two sides (mm), when a sheet or beams are on
    /// one: the calculation bridges it with a stiff arm.
    pub distance: Option<f64>,
    /// The largest gap between the faces (mm), as the search for joints measured it.
    pub gap: f64,
    /// Sliding joints: where the faces pull on each other (real faces would open there).
    pub pulls: Option<JointPull>,
}

/// Where a sliding joint pulls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointPull {
    /// Area where it pulls (mm²).
    pub area: f64,
    /// The highest pull (MPa).
    pub stress: f64,
    /// Where that is (mm).
    pub position: Point,
}

/// The kind of a connector, as [`crate::ConnectorKind`] without its picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectorType {
    /// A rigid link.
    RigidLink,
    /// A spring.
    Spring,
    /// A pin.
    Pin,
    /// A bolt.
    Bolt,
}

/// What a connector does to one of the places it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectorEnd {
    /// The part; `None`: the ground.
    pub part: Option<PartId>,
    /// The point its force and moment are given for (mm).
    pub point: Point,
    /// Force on the part (N).
    pub force: Point,
    /// Moment on the part about `point` (N·mm).
    pub moment: Point,
}

/// The forces inside a pin or bolt at one place along it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionForces {
    /// Where (mm).
    pub point: Point,
    /// Pull along it, tension above zero (N).
    pub pull: f64,
    /// Shear across it (N, never negative).
    pub shear: f64,
    /// Bending moment (N·mm, never negative).
    pub bending: f64,
    /// Torque about it (N·mm, never negative).
    pub torque: f64,
}

/// A pin's or bolt's factor of safety against yield.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FastenerCheck {
    /// The highest combined stress (von Mises, MPa); see [`FASTENER_FORMULA`].
    pub stress: f64,
    /// The place along the pin or bolt where it is (index into
    /// [`ConnectorResult::sections`]).
    pub section: usize,
    /// Yield strength (MPa), when known.
    pub yield_strength: Option<f64>,
    /// Yield strength / stress; `None` without a yield strength or stress.
    pub factor_of_safety: Option<f64>,
}

/// The formula of [`FastenerCheck`], for the results and the report.
pub const FASTENER_FORMULA: &str = "Combined stress = \u{221a}(\u{3c3}\u{b2} + 3\u{3c4}\u{b2}) with \
     \u{3c3} = |pull|/A + 32\u{b7}bending/(\u{3c0}d\u{b3}) and \u{3c4} = 4\u{b7}shear/(3A) + \
     16\u{b7}torque/(\u{3c0}d\u{b3}); factor of safety = yield strength / combined stress. A is the \
     cross-section of a pin, or the tensile stress area of a bolt, and d = \u{221a}(4A/\u{3c0}). \
     The highest bending and shear stresses are added although they are not at the same point, \
     which is on the safe side.";
/// Where the formula comes from.
pub const FASTENER_SOURCE: &str = "Stresses in a round bar (Shigley's Mechanical Engineering \
     Design, chapter 3) and the von Mises criterion for ductile materials (chapter 5).";
/// What the check leaves out.
pub const FASTENER_LIMITS: &str = "This is not a full check to a design code: thread stripping, \
     fatigue, slipping of the parts and the pressure in the hole are not checked.";

/// The numbers of one connector.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectorResult {
    /// The connector.
    pub connector: ConnectorId,
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: ConnectorType,
    /// What it does to each place it holds, in the order of `ConnectorKind::targets` (a
    /// spring to the ground has the ground as its second end). Forces and moments of all
    /// ends together balance.
    pub ends: Vec<ConnectorEnd>,
    /// Pull along a spring, pin or bolt, tension above zero (N); for a pin or bolt the
    /// largest along it. `None` for a rigid link.
    pub pull: Option<f64>,
    /// Springs: how much longer it gets (mm; below zero: shorter).
    pub length_change: Option<f64>,
    /// Pins and bolts: the forces inside at each end of each stretch between its places.
    pub sections: Vec<SectionForces>,
    /// Pins and bolts: the check against yield. `None` for a stiff pin without a material.
    pub check: Option<FastenerCheck>,
    /// Bolts: the force in it after all bolts are tightened and before the other loads (N).
    pub tightening: Option<f64>,
}

impl ConnectorResult {
    /// The largest of a value along the pin or bolt; `None` for other connectors.
    fn largest(&self, value: impl Fn(&SectionForces) -> f64) -> Option<f64> {
        self.sections.iter().map(value).reduce(f64::max)
    }

    /// The largest shear in a pin or bolt (N).
    pub fn shear(&self) -> Option<f64> {
        self.largest(|s| s.shear)
    }

    /// The largest bending moment in a pin or bolt (N·mm).
    pub fn bending(&self) -> Option<f64> {
        self.largest(|s| s.bending)
    }

    /// The largest torque in a pin or bolt (N·mm).
    pub fn torque(&self) -> Option<f64> {
        self.largest(|s| s.torque)
    }
}

/// What makes the stress of an area not reliable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AreaCause {
    /// The edge of a joint: the exact stress there may have no limit.
    JointEdge(JointId),
    /// The elements at a joint of two meshes tied by calculation, or of sheets or beams.
    TiedJoint(JointId),
    /// Near a pin or bolt, or at the faces of a rigid link or spring.
    Connector(ConnectorId),
}

/// An area where the stress is not reliable.
#[derive(Debug, Clone, PartialEq)]
pub struct UnreliableArea {
    /// Why.
    pub cause: AreaCause,
    /// Its elements of solids (indices into `FeMesh::tets`), in order.
    pub elements: Vec<usize>,
    /// Its elements of shells (indices into `ShellMesh::tris`), in order.
    pub shells: Vec<usize>,
    /// For a joint edge its line pieces (mm), to draw a mark; else empty.
    pub pieces: Vec<[Point; 2]>,
    /// What it is, for a sentence: "the edge of joint 'Plate – Lid'", "bolt 'M8'".
    pub text: String,
}

/// Everything about parts, joints and connectors of one run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AssemblyResults {
    /// The display units the warnings and notes are written in: the run's.
    pub units: Option<crate::units::DisplayUnits>,
    /// The study's parts, in its order.
    pub parts: Vec<PartResult>,
    /// The joints that hold, in the study's order.
    pub joints: Vec<JointResult>,
    /// The connectors that are not switched off, in the study's order.
    pub connectors: Vec<ConnectorResult>,
    /// The areas where the stress is not reliable.
    pub unreliable: Vec<UnreliableArea>,
    /// For every node of the mesh, whether it belongs to an element of one of those areas.
    pub unreliable_nodes: Vec<bool>,
    /// The highest von Mises stress away from joint edges and connectors (MPa).
    pub highest_stress_elsewhere: Option<AtNode>,
    /// Plain-English notes: every approximation and warning, each once. They are in
    /// `FeMesh::notes` too, for places that show only those.
    pub notes: Vec<String>,
}

impl AssemblyResults {
    /// The numbers of a part.
    pub fn part(&self, id: PartId) -> Option<&PartResult> {
        self.parts.iter().find(|p| p.part == id)
    }

    /// The part a node belongs to.
    pub fn part_of_node(&self, node: usize) -> Option<&PartResult> {
        self.parts.iter().find(|p| p.nodes.contains(&node))
    }

    /// The numbers of a joint.
    pub fn joint(&self, id: JointId) -> Option<&JointResult> {
        self.joints.iter().find(|j| j.joint == id)
    }

    /// The numbers of a connector.
    pub fn connector(&self, id: ConnectorId) -> Option<&ConnectorResult> {
        self.connectors.iter().find(|c| c.connector == id)
    }

    /// The areas a node is in.
    pub fn areas_at(&self, mesh: &FeMesh, node: usize) -> Vec<&UnreliableArea> {
        if !self.unreliable_nodes.get(node).copied().unwrap_or(false) {
            return Vec::new();
        }
        self.unreliable
            .iter()
            .filter(|a| {
                a.elements.iter().any(|&e| {
                    let corner = mesh.tets.get(e).is_some_and(|t| t.contains(&node));
                    corner || mesh.mid.get(e).is_some_and(|m| m.contains(&node))
                }) || (a.shells.iter()).any(|&e| mesh.shells.nodes_of(e).contains(&node))
            })
            .collect()
    }
}
