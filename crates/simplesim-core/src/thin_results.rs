//! What a run of a study with shells or frames of beams gives besides the fields every run
//! has (0.9.6, issues #364 and #365; owner decisions in `docs/UI.md`, "0.9.6 — owner decisions
//! 2026-12-23").
//!
//! It is in [`crate::run::RunResults::thin`], in memory only, never in the file. Units: mm, N,
//! MPa, N·mm, rad. `simplesim_solver` fills it in. The window, the command line, MCP and the
//! report all read this.
//!
//! # The fields per node
//! `RunResults::displacement`, `stress`, `strain` and `von_mises` have a value for every node of
//! the mesh, also those of shells and beams, so that everything that reads them works:
//! * **Movement:** of the middle of the sheet, or of the beam's line. A point at z above the
//!   middle of a sheet moves by u + θ × z n, with the turn θ of [`ThinResults::rotation`]; one at
//!   (y, z) of a beam's section by u + θ × (y e_y + z e_z).
//! * **Stress:** where the von Mises stress is highest at that node: over the two sides of a sheet
//!   and all sheets that meet there, or over the section and all beams that meet there. The strain
//!   is that of the same place.
//! * The **principal stresses, Tresca stress and factors of safety** that `RunResults` works out
//!   from the stress count both sides and the whole section: P1 is the largest and P3 the smallest
//!   anywhere at the node, the others the worst ([`ThinResults::each_state`]).
//!
//! The highest stress of a beam can be between two nodes, so ask
//! [`crate::run::RunResults::highest_von_mises`] and not the largest value of the list.
//!
//! # Sheets
//! [`ShellResult::values`] has everything per node **and sheet**. A value is averaged over the
//! elements round the node that belong to the same smooth sheet. It is never averaged over a
//! fold, a line where three or more sheets meet, or a change of thickness: each side has its own
//! value there. [`ShellResult::value_of`] says which value each corner of an element shows.
//!
//! The top is the side that the normal points to; for picked faces of a solid the outside.
//!
//! **A pressure p on a sheet** is in the stress of the side it pushes on, −p along the normal, and in the
//! middle half of it. One above zero pushes from the top and one below zero from the bottom.
//! Forces and moments per length do not have it.
//!
//! # Forces inside a beam
//! [`BeamForces`] are what the part of the beam beyond a cut (towards its end `b`) puts on the
//! part before it, along the beam's own axes ([`BeamResult::axes`]: x along it, y the section's
//! first axis, z = x × y), moments by the right-hand rule, at the centre of the area. A pull is
//! above zero. `moment_y` above zero pulls the side z > 0; `moment_z` above zero pushes the side
//! y > 0.
//!
//! # Stress in a beam
//! Along the beam from pull and bending, and shear from the shear forces and the torque
//! (Saint-Venant's), each from the exact two-dimensional problem on the section. **Inside corners
//! of the section have the peak of a rounding as large as the thinner wall** in the shear stress;
//! a sharper corner has more ([`SectionStress::corner_rounding`]). Stress along the beam has no
//! such peak. **Held warping is not in any stress**; [`ThinResults::warnings`] has an estimate.

use std::ops::Range;

use crate::assembly::StudyItem;
use crate::assembly_results::AtNode;
use crate::cross_section::SectionShape;
use crate::ids::{BeamId, BeamPointId, CrossSectionId, FaceId, FrameId, PartId};
use crate::run::{Point, von_mises};
use crate::stress::{Strengths, principal_stresses};

/// A stress that is not shown is told in Simple mode too when it adds more than this share to
/// the highest stress shown (owner decision 2026-12-23).
pub const WORTH_TELLING: f64 = 0.10;

/// Everything about the shells and beams of one run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThinResults {
    /// The display units the warnings and notes are written in: the run's.
    pub units: Option<crate::units::DisplayUnits>,
    /// The turn of every node of the mesh (rad, small, as a vector by the right-hand rule); zero
    /// for the nodes of solids, which have none.
    pub rotation: Vec<Point>,
    /// The study's parts, solids too, and then its frames, in its order.
    pub items: Vec<ItemResult>,
    /// The parts calculated as shells.
    pub shells: Vec<ShellResult>,
    /// The frames.
    pub frames: Vec<FrameResult>,
    /// Stress that is higher than shown, with a number.
    pub warnings: Vec<StressWarning>,
    /// How thin every sheet and how long every beam is, with the warnings.
    pub slenderness: Vec<Slenderness>,
    /// Frames whose corners are softer than calculated.
    pub soft_corners: Vec<SoftCorners>,
    /// Folded and joined sheets that are calculated much softer than the real part.
    pub sheet_corners: Vec<SheetCorners>,
    /// Sheets that stand on others, with elements too large for the stress there: the movement is less exact.
    pub coarse_tees: Vec<CoarseTee>,
    /// Sheets that go only a little way into a solid and so bend too much there.
    pub sunk_sheets: Vec<SunkSheet>,
    /// Parts with draft elements that show too little stress at their folds.
    pub draft_folds: Vec<DraftFold>,
    /// Where a pressure pushes on a side of the sheets that has another area than the drawn surface.
    pub pushed_sides: Vec<PushedSide>,
    /// How much of the pressures does not count, as sheets stand on the faces: one for each part.
    pub covered: Vec<CoveredLoad>,
    /// Somewhere a curved sheet is held, pushed at its edge or meets another one, and the elements there
    /// are larger than the narrow band in which it bends. A note says where.
    pub coarse_edges: bool,
    /// Plain-English notes: every approximation and warning, each once. They are in
    /// `FeMesh::notes` too, for places that show only those.
    pub notes: Vec<String>,
}

/// The numbers of one part or frame.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemResult {
    /// The part or frame.
    pub item: StudyItem,
    /// Its name.
    pub name: String,
    /// Its material's name.
    pub material: String,
    /// The strengths of its material.
    pub strengths: Strengths,
    /// Mass (t); 0 when the material has no density.
    pub mass: f64,
    /// Volume of its material (mm³).
    pub volume: f64,
    /// Its nodes in the mesh.
    pub nodes: Range<usize>,
    /// The highest von Mises stress and where it is.
    pub highest_stress: Option<StressPlace>,
    /// The same away from joints and connectors (`AssemblyResults::unreliable`); for a frame the
    /// same as `highest_stress`.
    pub highest_stress_elsewhere: Option<StressPlace>,
    /// The lowest factor of safety against yield (yield strength / highest von Mises stress), at
    /// the same place; `None` without a yield strength or stress.
    pub lowest_factor_of_safety: Option<f64>,
    /// The largest movement (mm).
    pub largest_displacement: Option<AtNode>,
}

/// A von Mises stress and where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StressPlace {
    /// The stress (MPa).
    pub value: f64,
    /// Where, before any movement (mm): for a sheet in its middle.
    pub position: Point,
    /// What it is on.
    pub on: PlaceOn,
}

/// What a place in the results is on: a part or frame, with its own number of the face, beam
/// or point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlaceOn {
    /// A solid.
    Solid {
        /// The part.
        part: PartId,
        /// The node of the mesh.
        node: usize,
    },
    /// A sheet.
    Sheet {
        /// The part.
        part: PartId,
        /// The CAD face, as numbered in the part.
        face: FaceId,
        /// The node of the mesh.
        node: usize,
        /// The side of the sheet.
        side: SheetSide,
    },
    /// A beam.
    Beam {
        /// The frame.
        frame: FrameId,
        /// The beam.
        beam: BeamId,
        /// The distance from its end `a` (mm).
        at: f64,
        /// (y, z) in its section (mm).
        section: [f64; 2],
    },
}

/// A side of a sheet, or its middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetSide {
    /// The side the normal points to.
    Top,
    /// Half-way through the thickness.
    Middle,
    /// The other side.
    Bottom,
}

impl SheetSide {
    /// "top", "middle" or "bottom".
    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Middle => "middle",
            Self::Bottom => "bottom",
        }
    }
}

/// One part calculated as a shell.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellResult {
    /// The part.
    pub part: PartId,
    /// Its elements in `ShellMesh::tris`.
    pub elements: Range<usize>,
    /// Area of the middle of its sheets (mm²).
    pub area: f64,
    /// The values, see the module text.
    pub values: Vec<SheetValue>,
    /// For every element, and there for every node in the order of `ShellMesh::nodes_of`: the
    /// index of its value.
    pub value_of: Vec<u32>,
}

impl ShellResult {
    /// The values at the nodes of element `element` (a number of `ShellMesh::tris`), in the
    /// order of `ShellMesh::nodes_of`.
    pub fn values_at(&self, element: usize) -> impl Iterator<Item = &SheetValue> {
        let count = self.elements.len().max(1);
        let each = self.value_of.len() / count;
        let from = element
            .checked_sub(self.elements.start)
            .filter(|_| self.elements.contains(&element))
            .map_or(0..0, |e| e * each..(e + 1) * each);
        (self.value_of.get(from).unwrap_or(&[]).iter()).filter_map(|i| self.values.get(*i as usize))
    }

    /// The value where the higher von Mises stress of the two sides is largest.
    pub fn highest(&self) -> Option<&SheetValue> {
        (self.values.iter()).max_by(|a, b| a.highest().1.total_cmp(&b.highest().1))
    }
}

/// Stress and forces of one sheet at one node. Stresses and forces per length are full tensors in
/// world axes, in the order xx, yy, zz, xy, yz, zx.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetValue {
    /// The node of the mesh.
    pub node: usize,
    /// A CAD face of the part that this value belongs to (one of them, where it is averaged over
    /// two).
    pub face: FaceId,
    /// The normal, towards the top.
    pub normal: Point,
    /// Thickness (mm).
    pub thickness: f64,
    /// Stress at the top (MPa).
    pub top: [f64; 6],
    /// Stress in the middle (MPa), with the shear stress across the sheet, 1.5 Q/t.
    pub middle: [f64; 6],
    /// Stress at the bottom (MPa).
    pub bottom: [f64; 6],
    /// Force per length in the sheet (N/mm): the pull on a cut square to the unit vector a is
    /// a·N·a, above zero for a pull.
    pub membrane: [f64; 6],
    /// Bending moment per length (N·mm/mm): a·M·a above zero pulls the top along a.
    pub moment: [f64; 6],
    /// Shear force per length across the sheet (N/mm): on a cut with the outward direction a the
    /// force along the normal is a·Q.
    pub shear: Point,
}

impl SheetValue {
    /// The stress at a side (MPa).
    pub fn stress(&self, side: SheetSide) -> &[f64; 6] {
        match side {
            SheetSide::Top => &self.top,
            SheetSide::Middle => &self.middle,
            SheetSide::Bottom => &self.bottom,
        }
    }

    /// The von Mises stress at a side (MPa).
    pub fn von_mises(&self, side: SheetSide) -> f64 {
        von_mises(self.stress(side))
    }

    /// The side with the higher von Mises stress, and that stress (MPa).
    pub fn highest(&self) -> (SheetSide, f64) {
        let (top, bottom) = (
            self.von_mises(SheetSide::Top),
            self.von_mises(SheetSide::Bottom),
        );
        // Equal but for rounding: always the top, so that a picture does not jump between the sides.
        if bottom > top * (1.0 + 1e-6) {
            (SheetSide::Bottom, bottom)
        } else {
            (SheetSide::Top, top.max(bottom))
        }
    }
}

/// One frame.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameResult {
    /// The frame.
    pub frame: FrameId,
    /// Its beams, in its order.
    pub beams: Vec<BeamResult>,
    /// The cross-sections they use.
    pub sections: Vec<SectionStress>,
}

impl FrameResult {
    /// The numbers of a beam.
    pub fn beam(&self, id: BeamId) -> Option<&BeamResult> {
        self.beams.iter().find(|b| b.beam == id)
    }

    /// The beam with the highest von Mises stress.
    pub fn highest(&self) -> Option<&BeamResult> {
        (self.beams.iter())
            .max_by(|a, b| (a.highest_stress.von_mises).total_cmp(&b.highest_stress.von_mises))
    }

    /// The von Mises stress at the points of [`SectionStress::loops`] of a beam's section, for
    /// the picture of its real shape, at one of its stations.
    pub fn picture(&self, beam: &BeamResult, station: &BeamStation) -> Vec<Vec<f64>> {
        let Some(s) = self.sections.get(beam.section) else {
            return Vec::new();
        };
        let one = |p: &SectionPoint| p.von_mises(&station.forces);
        s.loops
            .iter()
            .map(|l| l.iter().map(one).collect())
            .collect()
    }
}

/// The six forces inside a beam; see the module text for the signs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BeamForces {
    /// Along the beam, a pull above zero (N).
    pub pull: f64,
    /// Along the section's y (N).
    pub shear_y: f64,
    /// Along the section's z (N).
    pub shear_z: f64,
    /// About the beam (N·mm).
    pub torque: f64,
    /// Bending moment about the section's y (N·mm).
    pub moment_y: f64,
    /// Bending moment about the section's z (N·mm).
    pub moment_z: f64,
}

impl BeamForces {
    /// In the order of [`BeamQuantity::ALL`].
    pub fn list(&self) -> [f64; 6] {
        [
            self.pull,
            self.shear_y,
            self.shear_z,
            self.torque,
            self.moment_y,
            self.moment_z,
        ]
    }

    /// From a list in the order of [`BeamQuantity::ALL`].
    pub fn from_list([pull, shear_y, shear_z, torque, moment_y, moment_z]: [f64; 6]) -> Self {
        Self {
            pull,
            shear_y,
            shear_z,
            torque,
            moment_y,
            moment_z,
        }
    }

    /// One of them.
    pub fn get(&self, quantity: BeamQuantity) -> f64 {
        self.list()[quantity as usize]
    }
}

/// Which of the forces inside a beam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeamQuantity {
    /// Pull (N).
    Pull,
    /// Shear along y (N).
    ShearY,
    /// Shear along z (N).
    ShearZ,
    /// Torque (N·mm).
    Torque,
    /// Bending moment about y (N·mm).
    MomentY,
    /// Bending moment about z (N·mm).
    MomentZ,
}

impl BeamQuantity {
    /// All six, in the order of [`BeamForces::list`].
    pub const ALL: [Self; 6] = [
        Self::Pull,
        Self::ShearY,
        Self::ShearZ,
        Self::Torque,
        Self::MomentY,
        Self::MomentZ,
    ];

    /// "Pull", "Shear along y", ...
    pub fn label(self) -> &'static str {
        match self {
            Self::Pull => "Pull",
            Self::ShearY => "Shear along y",
            Self::ShearZ => "Shear along z",
            Self::Torque => "Torque",
            Self::MomentY => "Bending moment about y",
            Self::MomentZ => "Bending moment about z",
        }
    }
}

/// The largest and smallest value of a force along a beam.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ForceRange {
    /// The smallest value (N or N·mm).
    pub smallest: f64,
    /// Where it is, from the end `a` (mm).
    pub smallest_at: f64,
    /// The largest value (N or N·mm).
    pub largest: f64,
    /// Where it is, from the end `a` (mm).
    pub largest_at: f64,
}

/// One beam.
#[derive(Debug, Clone, PartialEq)]
pub struct BeamResult {
    /// The beam.
    pub beam: BeamId,
    /// Its cross-section.
    pub cross_section: CrossSectionId,
    /// The place of that in [`FrameResult::sections`].
    pub section: usize,
    /// Its length (mm).
    pub length: f64,
    /// Where its end `a` is (mm).
    pub start: Point,
    /// Its own axes x, y and z (unit vectors).
    pub axes: [Point; 3],
    /// Places along it, in order; the first is its end `a` and the last its end `b`. Two of them are at the
    /// same place where a joint along the beam acts on it at a node: the forces before it and after it. At an
    /// end that is what a fixture, a load or nothing puts on the beam, and then what is inside.
    pub stations: Vec<BeamStation>,
    /// The range of each force, in the order of [`BeamQuantity::ALL`]. Exact, not only at the
    /// stations.
    pub ranges: [ForceRange; 6],
    /// The highest von Mises stress.
    pub highest_stress: BeamStress,
    /// Yield strength / highest von Mises stress; `None` without a yield strength or stress.
    pub lowest_factor_of_safety: Option<f64>,
}

impl BeamResult {
    /// The place `at` mm from the end `a`, before any movement (mm).
    pub fn position(&self, at: f64) -> Point {
        std::array::from_fn(|k| self.start[k] + at * self.axes[0][k])
    }

    /// The range of a force.
    pub fn range(&self, quantity: BeamQuantity) -> ForceRange {
        self.ranges[quantity as usize]
    }
}

/// A place along a beam.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeamStation {
    /// Its distance from the end `a` (mm).
    pub at: f64,
    /// The node of the mesh there; `None` between two nodes.
    pub node: Option<usize>,
    /// The forces inside.
    pub forces: BeamForces,
    /// The highest von Mises stress in the section (MPa).
    pub von_mises: f64,
}

/// The highest von Mises stress of a beam, and what it is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeamStress {
    /// √(σ² + 3τ²) (MPa).
    pub von_mises: f64,
    /// Its distance from the end `a` (mm).
    pub at: f64,
    /// (y, z) in the section (mm).
    pub section: [f64; 2],
    /// Stress along the beam there, a pull above zero (MPa).
    pub along: f64,
    /// Shear stress there along y and z (MPa).
    pub shear: [f64; 2],
    /// It is in an inside corner of the section, where the shear stress has the peak of a
    /// rounding ([`SectionStress::corner_rounding`]).
    pub in_corner: bool,
}

/// The stress in a cross-section for any forces, at points of its outline.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionStress {
    /// The cross-section.
    pub cross_section: CrossSectionId,
    /// Its name.
    pub name: String,
    /// Its shape and sizes.
    pub shape: SectionShape,
    /// The rounding that its inside corners are calculated with (mm): the thinner of the walls.
    /// `None` when it has none.
    pub corner_rounding: Option<f64>,
    /// The outside and, for a tube, the hole, as closed loops (the last point is not the first
    /// one again), in the direction of `SectionShape::outline`.
    pub loops: Vec<Vec<SectionPoint>>,
}

/// A point of a cross-section, with its stress for each force of one unit, in the order of
/// [`BeamForces::list`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionPoint {
    /// (y, z) from the beam's line (mm).
    pub at: [f64; 2],
    /// Stress along the beam (MPa per N or N·mm).
    pub along: [f64; 6],
    /// Shear stress along y and z (MPa per N or N·mm).
    pub shear: [[f64; 6]; 2],
}

impl SectionPoint {
    /// The stress along the beam and the shear stress along y and z (MPa).
    pub fn stress(&self, forces: &BeamForces) -> (f64, [f64; 2]) {
        let f = forces.list();
        let sum = |c: &[f64; 6]| (0..6).map(|i| c[i] * f[i]).sum::<f64>();
        (sum(&self.along), [sum(&self.shear[0]), sum(&self.shear[1])])
    }

    /// √(σ² + 3τ²) (MPa): the other stresses are zero in a beam.
    pub fn von_mises(&self, forces: &BeamForces) -> f64 {
        let (s, [a, b]) = self.stress(forces);
        (s * s + 3.0 * (a * a + b * b)).sqrt()
    }
}

/// Stress that is higher than any value shown.
#[derive(Debug, Clone, PartialEq)]
pub struct StressWarning {
    /// The frame.
    pub frame: FrameId,
    /// The beams of the straight member, in order along it.
    pub beams: Vec<BeamId>,
    /// Why.
    pub cause: StressCause,
    /// An estimate of what is added to the stress along the beam at the worst place of the section
    /// (MPa).
    pub extra: f64,
    /// The highest von Mises stress with it, a ceiling for this estimate (MPa).
    pub with_it: f64,
    /// The highest von Mises stress shown for these beams (MPa).
    pub shown: f64,
    /// The warning in plain English.
    pub text: String,
}

/// Why a stress is higher than shown.
#[derive(Debug, Clone, PartialEq)]
pub enum StressCause {
    /// A twisted beam that cannot warp at these points.
    HeldWarping {
        /// The points of the frame.
        at: Vec<BeamPointId>,
    },
}

impl StressWarning {
    /// How much is missing from the highest stress shown (MPa).
    pub fn missing(&self) -> f64 {
        (self.with_it - self.shown).max(0.0)
    }

    /// The same as a share of the highest stress shown; infinite when that is zero.
    pub fn missing_share(&self) -> f64 {
        let missing = self.missing();
        if missing == 0.0 {
            0.0
        } else {
            missing / self.shown
        }
    }

    /// Whether Simple mode shows it too (owner decision 2026-12-23): more than about 10 % is
    /// missing. Compared with the highest stress shown **for the same beams**, which tells it
    /// more often than comparing with that of the whole study would.
    pub fn in_simple_mode(&self) -> bool {
        self.missing_share() > WORTH_TELLING
    }
}

/// Below this many times as long as thick (a sheet) or as high (a beam) the results have a warning
/// (owner decision 2026-12-23).
pub const WARN_BELOW: f64 = 10.0;
/// Below this many times the run stops (owner decision 2026-12-23).
pub const STOP_BELOW: f64 = 3.0;

/// How thin a sheet or how long a beam is, against [`WARN_BELOW`] and [`STOP_BELOW`].
#[derive(Debug, Clone, PartialEq)]
pub struct Slenderness {
    /// What it is about.
    pub on: SlenderOn,
    /// The length of the sheet, its middle diameter if it closes round, its width if `across`, or the
    /// length over which the member can bend (mm).
    pub size: f64,
    /// The thickness, or the larger side of the section (mm).
    pub thickness: f64,
    /// A sheet that closes round, like a tube.
    pub round: bool,
    /// A sheet that is long enough, but narrow between a fold or joint along it and its other side.
    pub across: bool,
    /// A small part of a whole that is thin enough: it has no warning of its own.
    pub detail: bool,
    /// The warning in plain English, for Simple mode too. A part or frame has one, with the worst of its
    /// sheets or members; the numbers of the others are here without a text.
    pub warning: Option<String>,
}

/// The corners of a frame of thin-walled beams give way, and so does a thick beam where a thin one goes on. The
/// calculation does not know that. For some joints there is an estimate, for the others only the points.
#[derive(Debug, Clone, PartialEq)]
pub struct SoftCorners {
    /// The frame.
    pub frame: FrameId,
    /// An estimate of how much larger the movement is (0.1 = 10 %), from the corners that there is an
    /// estimate for; 0 if they matter little.
    pub share: f64,
    /// The same from the places where a beam goes on as a much thicker one, which gives way there; 0 if that
    /// matters little.
    pub steps: f64,
    /// An estimate of how much too large the calculated movement is, because the joints of solid bars are stiffer
    /// than calculated; 0 below [`WORTH_TELLING`].
    pub blocks: f64,
    /// The points with joints that can matter and have no estimate.
    pub without_number: Vec<BeamPointId>,
    /// The points where a narrow beam presses on the thin wall of a wider tube, I or channel so much that the movement and the
    /// stress are higher than shown.
    pub pressed: Vec<BeamPointId>,
    /// The warning in plain English.
    pub text: String,
}

impl SoftCorners {
    /// Whether Simple mode shows it too: from [`WORTH_TELLING`] on, as for stress that is not shown, and
    /// always when there is no number that says how little it is.
    pub fn in_simple_mode(&self) -> bool {
        self.share + self.steps > WORTH_TELLING
            || self.blocks > 0.0
            || !self.without_number.is_empty()
            || !self.pressed.is_empty()
    }
}

/// Folded or joined sheets with short sides: each is calculated up to the middle of the other one, but the real
/// corner is a block that hardly bends. Only there if it matters more than [`WORTH_TELLING`], or a little less for thin
/// round walls, where the estimate is too low; Simple mode shows it too.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetCorners {
    /// The part, or the parts that joints connect.
    pub parts: Vec<PartId>,
    /// A rough estimate of how much too large the calculated movement is (0.1 = 10 %), for these loads. If a fixture gives a
    /// movement, it is only about how soft the corners are, and the note has no number.
    pub share: f64,
    /// The note in plain English.
    pub text: String,
}

/// Where a sheet stands on another one (a T), the elements are too large for the high stress at the end of that line, so
/// that the calculation is too stiff. With two parts in a joint, which gives way too, it can also be too soft. Only there if the
/// estimate is more than [`WORTH_TELLING`]; Simple mode shows it too.
#[derive(Debug, Clone, PartialEq)]
pub struct CoarseTee {
    /// The part, or the parts that joints connect.
    pub parts: Vec<PartId>,
    /// A rough estimate of how much the movement would change with small elements (0.1 = 10 %), for these loads: more in one part,
    /// more or less in two. If a fixture gives a movement, it is only about the mesh, and the note has no number.
    pub share: f64,
    /// Whether the movement can also be too large: with two parts in a joint, which gives way too.
    pub both_ways: bool,
    /// The note in plain English.
    pub text: String,
}

/// A sheet goes less than 1.5 of its thicknesses into a solid. The calculation lets it bend from below the surface on. Only there if that
/// matters more than [`WORTH_TELLING`] for the movement; Simple mode shows it too.
#[derive(Debug, Clone, PartialEq)]
pub struct SunkSheet {
    /// The part, or the parts that joints connect.
    pub parts: Vec<PartId>,
    /// A rough estimate of how much too large the calculated movement is (0.1 = 10 %), for these loads.
    pub share: f64,
    /// The note in plain English.
    pub text: String,
}

/// Draft elements show too little stress at the folds of a sheet. Only there if the highest stress of the part is probably more than
/// [`WORTH_TELLING`] higher than shown; Simple mode shows it too.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftFold {
    /// The part.
    pub part: PartId,
    /// How much higher the highest stress probably is than shown (0.1 = 10 %).
    pub share: f64,
    /// That stress (von Mises, MPa).
    pub stress: f64,
    /// The note in plain English.
    pub text: String,
}

/// A pressure on a part acts on the real side of its sheets, with their thickness (owner decision 2026-12-24),
/// and that side has another area than the drawn surface, by more than 1 %. The results are right, so
/// Simple mode does not show it.
#[derive(Debug, Clone, PartialEq)]
pub struct PushedSide {
    /// The part.
    pub part: PartId,
    /// How much more area the pushed side has than the drawn surface (0.1 = 10 % more, −0.1 = 10 % less), and
    /// so how much more the load is than the pressure times the drawn area.
    pub share: f64,
    /// The note in plain English.
    pub text: String,
}

/// Other sheets stand on faces with a pressure. The pressure does not count below their edges, where nothing can push.
/// One for all of them on a part, if that is more than 1 % of the pressure times the drawn area.
#[derive(Debug, Clone, PartialEq)]
pub struct CoveredLoad {
    /// The part with the pressure.
    pub part: PartId,
    /// How much that is of the pressure times the whole drawn area that it is put on (0.1 = 10 %).
    pub share: f64,
    /// The note in plain English.
    pub text: String,
}

impl CoveredLoad {
    /// Whether Simple mode shows it too: from [`WORTH_TELLING`] on.
    pub fn in_simple_mode(&self) -> bool {
        self.share > WORTH_TELLING
    }
}

/// What a [`Slenderness`] is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlenderOn {
    /// A smooth sheet of one thickness: these faces of a part.
    Sheet {
        /// The part.
        part: PartId,
        /// Its faces.
        faces: Vec<FaceId>,
    },
    /// Beams that go on into each other in one line or smooth curve, also past other beams.
    Member {
        /// The frame.
        frame: FrameId,
        /// Those with one cross-section, in order.
        beams: Vec<BeamId>,
    },
}

impl Slenderness {
    /// Size against thickness, or length against height.
    pub fn ratio(&self) -> f64 {
        self.size / self.thickness
    }
}

impl ThinResults {
    /// The warnings that Simple mode shows too, in plain English. They are in [`ThinResults::notes`] with
    /// all others.
    pub fn simple_mode_warnings(&self) -> Vec<&str> {
        let limits = self.slenderness.iter().filter_map(|s| s.warning.as_deref());
        let stress = self.warnings.iter().filter(|w| w.in_simple_mode());
        let corners = self.soft_corners.iter().filter(|c| c.in_simple_mode());
        let covered = self.covered.iter().filter(|c| c.in_simple_mode());
        limits
            .chain(covered.map(|c| c.text.as_str()))
            .chain(stress.map(|w| w.text.as_str()))
            .chain(self.sheet_corners.iter().map(|c| c.text.as_str()))
            .chain(self.coarse_tees.iter().map(|c| c.text.as_str()))
            .chain(self.sunk_sheets.iter().map(|c| c.text.as_str()))
            .chain(self.draft_folds.iter().map(|c| c.text.as_str()))
            .chain(corners.map(|c| c.text.as_str()))
            .collect()
    }

    /// The numbers of a part or frame.
    pub fn item(&self, item: StudyItem) -> Option<&ItemResult> {
        self.items.iter().find(|x| x.item == item)
    }

    /// The part or frame that a node belongs to.
    pub fn item_of_node(&self, node: usize) -> Option<&ItemResult> {
        self.items.iter().find(|x| x.nodes.contains(&node))
    }

    /// The numbers of a shell.
    pub fn shell(&self, part: PartId) -> Option<&ShellResult> {
        self.shells.iter().find(|x| x.part == part)
    }

    /// The numbers of a frame.
    pub fn frame(&self, frame: FrameId) -> Option<&FrameResult> {
        self.frames.iter().find(|x| x.frame == frame)
    }

    /// The highest von Mises stress of the study and where it is.
    pub fn highest_stress(&self) -> Option<StressPlace> {
        (self.items.iter())
            .filter_map(|x| x.highest_stress)
            .max_by(|a, b| a.value.total_cmp(&b.value))
    }

    /// The stress on both sides of every sheet and round the section at every station of the
    /// beams, handed to `to` with the node: the principal stresses P1 ≥ P2 ≥ P3 and the von Mises
    /// stress (MPa). A station between two nodes counts at the node before it.
    ///
    /// `RunResults::stress` has only the state with the highest von Mises stress of each node. In
    /// a bent sheet the other side can have the largest pull.
    pub fn each_state(&self, mut to: impl FnMut(usize, [f64; 3], f64)) {
        for v in self.shells.iter().flat_map(|s| &s.values) {
            for side in [SheetSide::Top, SheetSide::Bottom] {
                let s = v.stress(side);
                to(v.node, principal_stresses(s), von_mises(s));
            }
        }
        for f in &self.frames {
            for b in &f.beams {
                let Some(section) = f.sections.get(b.section) else {
                    continue;
                };
                let mut at = None;
                for x in &b.stations {
                    at = x.node.or(at);
                    let Some(node) = at else { continue };
                    for p in section.loops.iter().flatten() {
                        // One stress along the beam and shear: P = σ/2 ± √(σ²/4 + τ²).
                        let (s, [a, b]) = p.stress(&x.forces);
                        let shear = a * a + b * b;
                        let half = (0.25 * s * s + shear).sqrt();
                        let ends = [0.5 * s + half, 0.0, 0.5 * s - half];
                        to(node, ends, (s * s + 3.0 * shear).sqrt());
                    }
                }
            }
        }
    }

    /// The lowest factor of safety against yield, and the part or frame it is in. `None` when a
    /// part or frame has no yield strength, or nothing has stress.
    pub fn lowest_factor_of_safety(&self) -> Option<(f64, StudyItem)> {
        if (self.items.iter()).any(|x| x.strengths.yield_strength.is_none()) {
            return None;
        }
        (self.items.iter())
            .filter_map(|x| Some((x.lowest_factor_of_safety?, x.item)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn warning(with_it: f64, shown: f64) -> StressWarning {
        StressWarning {
            frame: FrameId(1),
            beams: vec![BeamId(1)],
            cause: StressCause::HeldWarping {
                at: vec![BeamPointId(1)],
            },
            extra: 5.0,
            with_it,
            shown,
            text: String::new(),
        }
    }

    /// The rule of docs/UI.md: Simple mode shows it when more than 10 % is missing.
    #[test]
    fn a_warning_is_for_simple_mode_above_ten_percent() {
        assert!(!warning(109.0, 100.0).in_simple_mode());
        assert!(warning(111.0, 100.0).in_simple_mode());
        assert!(!warning(90.0, 100.0).in_simple_mode());
        assert_eq!(warning(90.0, 100.0).missing(), 0.0);
        assert!(warning(1.0, 0.0).in_simple_mode());
        assert!(!warning(0.0, 0.0).in_simple_mode());
    }

    #[test]
    fn the_higher_side_of_a_sheet() {
        let bending = |s: f64| [s, 0.0, 0.0, 0.0, 0.0, 0.0];
        let v = SheetValue {
            node: 0,
            face: FaceId(1),
            normal: [0.0, 0.0, 1.0],
            thickness: 1.0,
            top: bending(10.0),
            middle: bending(-2.0),
            bottom: bending(-14.0),
            membrane: [0.0; 6],
            moment: [0.0; 6],
            shear: [0.0; 3],
        };
        assert_eq!(v.highest(), (SheetSide::Bottom, 14.0));
        assert_eq!(v.von_mises(SheetSide::Middle), 2.0);
    }

    /// A bent sheet of a brittle material: 30 MPa pull at the bottom, 30 MPa push at the top. The
    /// stress of the node is that of the top, but the pull counts for P1 and the factor of safety.
    /// And a bar with 40 MPa on one side, −50 on the other.
    #[test]
    fn both_sides_count_in_principal_stress_and_factors_of_safety() {
        use crate::results_sampling::test_meshes::results_with;
        use crate::run::FeMesh;
        use crate::stress::FosCriterion;
        use crate::{Dimension, StudyItem};
        let along = |s: f64| [s, 0.0, 0.0, 0.0, 0.0, 0.0];
        let brittle = Strengths {
            yield_strength: Some(90.0),
            tensile_strength: Some(60.0),
            compressive_strength: Some(300.0),
        };
        let item = |item, nodes| ItemResult {
            item,
            name: String::new(),
            material: String::new(),
            strengths: brittle,
            mass: 0.0,
            volume: 0.0,
            nodes,
            highest_stress: None,
            highest_stress_elsewhere: None,
            lowest_factor_of_safety: None,
            largest_displacement: None,
        };
        let sheet = SheetValue {
            node: 0,
            face: FaceId(1),
            normal: [0.0, 0.0, 1.0],
            thickness: 1.0,
            top: along(-30.0),
            middle: along(0.0),
            bottom: along(30.0),
            membrane: [0.0; 6],
            moment: [0.0; 6],
            shear: [0.0; 3],
        };
        let point = |y: f64, stress: f64| SectionPoint {
            at: [y, 0.0],
            along: along(stress),
            shear: [[0.0; 6]; 2],
        };
        let station = BeamStation {
            at: 0.0,
            node: Some(1),
            forces: BeamForces::from_list([1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            von_mises: 50.0,
        };
        let bar = BeamResult {
            beam: BeamId(1),
            cross_section: CrossSectionId(1),
            start: [0.0; 3],
            ranges: [ForceRange::default(); 6],
            section: 0,
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            length: 1.0,
            stations: vec![station],
            highest_stress: BeamStress {
                von_mises: 50.0,
                at: 0.0,
                section: [-1.0, 0.0],
                along: -50.0,
                shear: [0.0; 2],
                in_corner: false,
            },
            lowest_factor_of_safety: None,
        };
        let thin = ThinResults {
            items: vec![
                item(StudyItem::Part(PartId(1)), 0..1),
                item(StudyItem::Frame(FrameId(1)), 1..2),
            ],
            shells: vec![ShellResult {
                part: PartId(1),
                elements: 0..0,
                area: 0.0,
                values: vec![sheet],
                value_of: Vec::new(),
            }],
            frames: vec![FrameResult {
                frame: FrameId(1),
                beams: vec![bar],
                sections: vec![SectionStress {
                    cross_section: CrossSectionId(1),
                    name: String::new(),
                    shape: SectionShape::RoundBar { diameter: 2.0 },
                    corner_rounding: None,
                    loops: vec![vec![point(1.0, 40.0), point(-1.0, -50.0)]],
                }],
            }],
            ..ThinResults::default()
        };
        let mesh = FeMesh {
            nodes: vec![[0.0; 3], [1.0, 0.0, 0.0]],
            ..FeMesh::default()
        };
        let mut r = results_with(mesh, Dimension::Solid3d, vec![along(-30.0), along(-50.0)]);
        r.thin = Some(Box::new(thin));
        let p = r.principal_stresses();
        assert_eq!((p[0][0], p[0][2]), (30.0, -30.0));
        assert_eq!((p[1][0], p[1][2]), (40.0, -50.0));
        // The difference within one state, not across the thickness.
        assert_eq!(r.tresca(), [30.0, 50.0]);
        for (criterion, want) in [
            (FosCriterion::VonMises, [3.0, 1.8]),
            (FosCriterion::Tresca, [3.0, 1.8]),
            (FosCriterion::MaxNormal, [2.0, 1.5]),
            (FosCriterion::MohrCoulomb, [2.0, 1.5]),
        ] {
            let got = r.factor_of_safety_by(criterion).unwrap();
            assert!((0..2).all(|i| (got[i] - want[i]).abs() < 1e-12), "{got:?}");
        }
        // The check for greying a plot agrees with the plot, by the strengths of every item: the
        // results as a whole have none here.
        let none = Strengths::default();
        let no_push = Strengths {
            compressive_strength: None,
            ..brittle
        };
        for (bar, yields, breaks) in [
            (brittle, true, true),
            (no_push, true, false),
            (none, false, false),
        ] {
            r.thin.as_mut().unwrap().items[1].strengths = bar;
            for (criterion, ok) in [
                (FosCriterion::VonMises, yields),
                (FosCriterion::Tresca, yields),
                (FosCriterion::MohrCoulomb, breaks),
            ] {
                let check = r.check_strengths(criterion);
                assert_eq!(check.is_ok(), ok, "{criterion:?}");
                assert_eq!(check.err(), r.factor_of_safety_by(criterion).err());
            }
        }
    }

    #[test]
    fn section_points_add_up_the_forces() {
        let p = SectionPoint {
            at: [1.0, 2.0],
            along: [1.0, 0.0, 0.0, 0.0, 2.0, 0.0],
            shear: [
                [0.0, 3.0, 0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            ],
        };
        let f = BeamForces::from_list([1.0, 1.0, 0.0, 4.0, 1.0, 0.0]);
        assert_eq!(f.get(BeamQuantity::Torque), 4.0);
        assert_eq!(p.stress(&f), (3.0, [3.0, 4.0]));
        assert_eq!(p.von_mises(&f), (9.0_f64 + 3.0 * 25.0).sqrt());
    }
}
