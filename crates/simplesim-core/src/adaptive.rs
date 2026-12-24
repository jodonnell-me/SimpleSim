//! Adaptive meshing: what the passes of a run gave, and what the mesher needs to make the
//! mesh of the next pass (docs/UI.md, "0.9.3 — owner decisions 2026-12-21", part 1).
//!
//! The passes themselves are run by `simplesim_solver::adaptive`; the settings (target
//! error, limits) are [`AdaptiveSettings`]. Everything here belongs to the results: it is
//! in memory with [`crate::run::RunResults`] and never saved in the project file. Units:
//! mm, MPa, seconds.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::assembly::GAP_LIMIT_MIN;
use crate::beams::BeamFrame;
use crate::design_table::number_text;
use crate::fine_piece::{AreaMesh, AreaToMesh};
use crate::ids::{BeamId, EdgeId, FaceId, FrameId, JointId, PartEdgeId, PartId, StudyId};
use crate::model::{AdaptiveSettings, MeshSettings, Part, Project, Section};
use crate::run::{FeMesh, Point, RunControl};
use crate::units::{DisplayUnits, Quantity};
use crate::{Study, Target, Vec3};

/// The element sizes asked for in the next mesh: a size at every corner node of the mesh
/// of the pass before, linear in between. The mesher takes the smallest of this, the
/// user's local sizes, the curvature rule and the overall size times `coarsest`.
#[derive(Debug, Clone, PartialEq)]
pub struct SizeField {
    /// The mesh the sizes are given on (the pass before).
    pub mesh: Arc<FeMesh>,
    /// The element size wanted at each node of `mesh` (mm, as a mesh setting: the length
    /// of an element edge). Only the corner nodes are read.
    pub node_size: Vec<f64>,
    /// How much coarser than the first mesh's overall size an element may be (1 = not).
    pub coarsest: f64,
}

/// Makes the meshes of a run. `simplesim_mesh::GmshMesher` is the real one; the solver
/// takes this trait because it has no mesher of its own.
pub trait StudyMesher {
    /// The mesh of a 3D part. `sizes` is `None` for the study's own mesh.
    fn mesh_part(
        &self,
        part: &Part,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String>;

    /// The mesh of a 2D section. `sizes` is `None` for the study's own mesh.
    fn mesh_section(
        &self,
        part: &Part,
        section: &Section,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String>;

    /// The mesh of a study with several parts: all of them in one [`FeMesh`], with
    /// `FeMesh::parts` in the order of `assembly.parts` and `FeMesh::matched` for every
    /// joint of `assembly.joints` that got one mesh across its faces (the others are tied
    /// by calculation). A mesher that cannot do this refuses.
    fn mesh_assembly(
        &self,
        assembly: &AssemblyToMesh,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        let _ = (assembly, settings, sizes, control);
        Err("This mesher cannot mesh several parts together.".into())
    }

    /// The mesh of a study that holds shells or frames of beams, with or without solids: all
    /// in one [`FeMesh`], see [`StudyToMesh`]. A mesher that cannot do this refuses.
    fn mesh_study(
        &self,
        study: &StudyToMesh,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        let _ = (study, settings, sizes, control);
        Err("This mesher cannot mesh shells and beams.".into())
    }

    /// The mesh of a fine model: the piece of `part` inside a box. A mesher that cannot do
    /// this refuses.
    fn mesh_area(
        &self,
        part: &Part,
        area: &AreaToMesh,
        control: &RunControl,
    ) -> Result<AreaMesh, String> {
        let _ = (part, area, control);
        Err("This mesher cannot mesh a fine model.".into())
    }
}

/// What [`StudyMesher::mesh_assembly`] meshes.
#[derive(Debug, Clone)]
pub struct AssemblyToMesh<'a> {
    /// The parts, in the order of the study.
    pub parts: Vec<&'a Part>,
    /// The joints whose faces touch exactly and that hold: each should get one mesh across
    /// its faces.
    pub joints: Vec<JointToMesh>,
}

/// Largest gap or overlap (mm) of a joint whose faces count as touching exactly. CAD files
/// give positions to about this precision; the mesher finds out whether the faces really
/// are one face and leaves the joint to be tied by calculation if not.
pub const TOUCHING: f64 = 1e-4;

/// What [`StudyMesher::mesh_study`] meshes.
#[derive(Debug, Clone)]
pub struct StudyToMesh<'a> {
    /// The parts, solids and shells, in the order of the study, and the joints between solids
    /// (those with a shell are tied by calculation).
    pub assembly: AssemblyToMesh<'a>,
    /// The frames, in the order of the study.
    pub frames: Vec<&'a BeamFrame>,
    /// How many elements a beam gets, where one is not enough (a beam joined to a shell along
    /// its length). One for every beam that is not here.
    pub beam_elements: BTreeMap<(FrameId, BeamId), usize>,
    /// Where beams end on shells: the mesh is made finer there.
    pub feet: Vec<FootToMesh>,
    /// Where a fixture or a joint holds shells: the automatic mesh is made finer there if the sheet is
    /// curved.
    pub held: Vec<HeldSheet>,
}

/// An edge or a face of a shell that something holds.
#[derive(Debug, Clone, PartialEq)]
pub struct HeldSheet {
    /// The shell.
    pub part: PartId,
    /// What is held.
    pub on: HeldOn,
    /// The directions in which it is held (unit vectors); empty for all.
    pub directions: Vec<Vec3>,
}

/// See [`HeldSheet::on`].
#[derive(Debug, Clone, PartialEq)]
pub enum HeldOn {
    /// An edge.
    Edge(PartEdgeId),
    /// A face: the sheets beside it are held at its border.
    Face(FaceId),
    /// A line on a face, where the edge of another sheet is joined to it: places along that edge (mm).
    Line(FaceId, Vec<Vec3>),
}

/// The end of a beam on a shell. The joint holds the sheet over the beam's cross-section, so the
/// elements must be smaller than that.
#[derive(Debug, Clone, PartialEq)]
pub struct FootToMesh {
    /// The shell.
    pub part: PartId,
    /// The end of the beam (mm).
    pub at: Vec3,
    /// The elements are finer up to this distance from it (mm).
    pub radius: f64,
    /// Their size (mm).
    pub size: f64,
}

/// Elements across a beam's cross-section where it ends on a shell. With 4 to 16 of them the movement
/// of a post on a plate changes by 1 to 3 % (docs/BENCHMARKS.md, section 17).
pub const ELEMENTS_ACROSS_A_FOOT: f64 = 6.0;

/// The ends of beams that joints hold on shells.
fn feet(project: &Project, s: &Study) -> Vec<FootToMesh> {
    let mut out: Vec<FootToMesh> = Vec::new();
    for j in s.active_joints().filter(|j| j.holds()) {
        for (ends, faces) in [(&j.a, &j.b), (&j.b, &j.a)] {
            let Target::BeamPoints { frame, points } = ends else {
                continue;
            };
            let (Some(part), Some(frame)) = (project.target_part(faces), project.frame(*frame))
            else {
                continue;
            };
            let far = j.facts.and_then(|f| f.distance).unwrap_or(0.0);
            for p in points {
                let at = frame.points.iter().find(|x| x.id == *p).map(|x| x.position);
                // The largest section that ends there.
                let reach = (frame.beams.iter())
                    .filter(|b| b.a == *p || b.b == *p)
                    .filter_map(|b| {
                        let id = b.section?;
                        let section = project.cross_sections.iter().find(|c| c.id == id)?;
                        Some(section.shape.reach())
                    })
                    .fold(0.0, f64::max);
                if let Some(at) = at.filter(|_| reach > 0.0) {
                    out.push(FootToMesh {
                        part,
                        at,
                        radius: 1.3 * reach + far,
                        size: 2.0 * reach / ELEMENTS_ACROSS_A_FOOT,
                    });
                }
            }
        }
    }
    out
}

impl<'a> StudyToMesh<'a> {
    /// The parts, joints and frames of a study. `None` when one is missing.
    pub fn of(project: &'a Project, study: StudyId) -> Option<Self> {
        let s = project.study(study)?;
        let mut assembly = AssemblyToMesh::of(project, study)?;
        (assembly.joints).retain(|j| j.sides.iter().all(|(part, _)| !project.is_shell(*part)));
        Some(Self {
            assembly,
            frames: (s.frames().iter())
                .map(|id| project.frame(*id))
                .collect::<Option<_>>()?,
            beam_elements: BTreeMap::new(),
            feet: feet(project, s),
            held: Vec::new(),
        })
    }
}

impl<'a> AssemblyToMesh<'a> {
    /// The parts of a study and its joints that hold and touch exactly. `None` when a part
    /// is missing.
    pub fn of(project: &'a Project, study: StudyId) -> Option<Self> {
        let s = project.study(study)?;
        let parts = s
            .parts()
            .into_iter()
            .map(|id| project.part(id))
            .collect::<Option<Vec<&Part>>>()?;
        let joints = s
            .active_joints()
            .filter(|j| j.holds())
            .filter_map(|j| {
                let facts = j
                    .facts
                    .filter(|f| f.gap <= TOUCHING && f.overlap <= TOUCHING)?;
                let (a, b) = j.parts()?;
                let faces = |t| project.target_faces(t).iter().map(|f| f.id).collect();
                Some(JointToMesh {
                    joint: j.id,
                    sides: [(a, faces(&j.a)), (b, faces(&j.b))],
                    area: facts.area,
                    gap_limit: (j.gap_limit)
                        .or(s.assembly.gap_limit)
                        .or(s.assembly.search.as_ref().map(|x| x.gap_limit))
                        .unwrap_or(GAP_LIMIT_MIN),
                })
            })
            .collect();
        Some(Self { parts, joints })
    }
}

/// A joint in [`AssemblyToMesh`].
#[derive(Debug, Clone, PartialEq)]
pub struct JointToMesh {
    /// The joint.
    pub joint: JointId,
    /// Its two sides: a part and its faces.
    pub sides: [(PartId, Vec<FaceId>); 2],
    /// The area where they touch (mm²), as the search for joints measured it.
    pub area: f64,
    /// Up to this distance (mm) faces count as touching in this joint.
    pub gap_limit: f64,
}

/// The numbers of one pass: one row of the table of passes, one point of the convergence
/// graph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdaptivePass {
    /// 1 for the first pass (the study's own mesh).
    pub pass: u32,
    /// Mesh nodes (corner and mid-edge).
    pub nodes: usize,
    /// Elements.
    pub elements: usize,
    /// Equations solved.
    pub equations: usize,
    /// The estimated overall error (%) that the target is compared with: without the
    /// small areas at sharp corners known at this pass.
    pub error_percent: f64,
    /// The estimated overall error (%) with nothing left out.
    pub error_percent_all: f64,
    /// Share of the model's volume left out of `error_percent` (%); 0 when nothing is.
    pub left_out_percent: f64,
    /// The largest von Mises stress anywhere (MPa), sharp corners included.
    pub max_von_mises: f64,
    /// Where it is (mm).
    pub max_von_mises_at: Point,
    /// The largest von Mises stress outside the areas at sharp corners (MPa); equal to
    /// `max_von_mises` when there are none.
    pub max_von_mises_elsewhere: f64,
    /// Where that is (mm).
    pub max_von_mises_elsewhere_at: Point,
    /// The estimated error at the highest stress (%), at `max_von_mises_elsewhere_at` (with beams,
    /// which have no estimate: at the highest stress of the solids and shells): the
    /// Zienkiewicz–Zhu relative error √(Σ‖e‖² / Σ(‖u‖² + ‖e‖²)) of the elements that touch
    /// that node only. The stress there may be wrong by about this much, relative to
    /// itself.
    pub peak_error_percent: f64,
    /// The largest displacement (mm).
    pub max_displacement: f64,
    /// Time of the pass, meshing included (s).
    pub seconds: f64,
}

/// Why the passes stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum AdaptiveStop {
    /// The overall error is at or below the target. With any other reason it can be so too, but is not
    /// certain: [`AdaptiveOutcome::meets_target_uncertainly`].
    TargetReached,
    /// The largest number of passes was run.
    PassLimit,
    /// A finer mesh would have more nodes than the limit.
    NodeLimit,
    /// A finer mesh is not possible or does not lower the error any more.
    NoImprovement {
        /// Why not.
        why: NoGain,
    },
    /// A later pass could not be meshed or solved; the results are those of the pass before.
    PassFailed {
        /// The pass that failed.
        pass: u32,
        /// Its message.
        why: String,
    },
}

/// Why another pass would not help.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoGain {
    /// The error of the result could not be estimated.
    NoEstimate,
    /// Two finer meshes in a row did not lower the estimated error.
    ErrorStays,
    /// No area is left that a finer mesh would improve.
    NothingLeft,
    /// The smallest element size of the mesh settings (mm) does not allow a finer mesh.
    SmallestSize(f64),
}

impl NoGain {
    fn is_size(self) -> bool {
        matches!(self, NoGain::SmallestSize(_))
    }

    /// One plain-English sentence, with a size in `units`; it starts with a small letter.
    pub fn text(self, units: DisplayUnits) -> String {
        match self {
            NoGain::NoEstimate => "the error of this result could not be estimated.".into(),
            NoGain::ErrorStays => {
                "two finer meshes in a row did not lower the estimated error.".into()
            }
            NoGain::NothingLeft => "no area is left that a finer mesh would improve.".into(),
            NoGain::SmallestSize(size) => format!(
                "the smallest element size in the mesh settings ({} {}) does not allow the \
                 finer mesh that some areas need.",
                number_text(units.to_display(Quantity::Length, size)),
                units.unit_label(Quantity::Length)
            ),
        }
    }
}

/// What makes a place a sharp corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharpKind {
    /// An inside corner of the shape without a rounding.
    InsideCorner,
    /// The border of a fixture: the part is held on one side of a line and free on the other.
    FixtureBorder,
    /// A fixture that holds the part along a line only.
    HeldEdge,
    /// Shells: a corner of a face that is held, with more than half of the sheet round it free.
    HeldCorner,
    /// Shells: a line where sheets meet at an angle.
    Fold,
    /// Shells: the border of a load on some of the faces, or an edge with a load.
    LoadBorder,
}

impl SharpKind {
    /// "a sharp inside corner", "the border of a fixture", ...
    pub fn text(self) -> &'static str {
        match self {
            SharpKind::InsideCorner => "a sharp inside corner",
            SharpKind::FixtureBorder => "the border of a fixture",
            SharpKind::HeldEdge => "an edge that a fixture holds",
            SharpKind::HeldCorner => "a corner of a fixture",
            SharpKind::Fold => "a sharp fold",
            SharpKind::LoadBorder => "the edge of a load",
        }
    }
}

/// How sure the finding is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SharpEvidence {
    /// The passes show it: the stress kept rising as the mesh became finer, by about
    /// `h^-rate` with h the element size (0 would be a stress that settles), and the error
    /// there did not fall. The area is left out of the target error and not refined.
    Passes {
        /// The measured rate.
        rate: f64,
    },
    /// The run stopped before the passes could show it, but the highest stress is at (or
    /// one element away from) a place whose shape makes the exact stress infinite. Nothing is left out.
    Shape,
}

/// A place where the calculated stress does not settle: a point in 2D, a line in 3D.
#[derive(Debug, Clone, PartialEq)]
pub struct SharpCorner {
    /// What it is.
    pub kind: SharpKind,
    /// How it was found.
    pub evidence: SharpEvidence,
    /// The point with the highest stress on it (mm): where to put a mark.
    pub position: Point,
    /// The place itself, as line pieces (mm); in 2D one piece of length zero.
    pub pieces: Vec<[Point; 2]>,
    /// Elements within this distance (mm) are left out of the target error and not refined
    /// (0 when nothing is left out).
    pub radius: f64,
    /// 3D: the CAD edges it lies on, with the part each belongs to for a study with several.
    pub part_edges: Vec<(Option<PartId>, PartEdgeId)>,
    /// 2D: the edges that meet there.
    pub edges: Vec<EdgeId>,
}

impl SharpCorner {
    /// The message for the user, e.g. "The stress at a sharp inside corner (X 20, Y 10,
    /// Z 5 mm) does not settle ...".
    pub fn message(&self, units: DisplayUnits) -> String {
        let place = format!(
            "{} ({})",
            self.kind.text(),
            position_text(self.position, units)
        );
        match self.evidence {
            SharpEvidence::Passes { .. } => format!(
                "The stress at {place} does not settle: it rises each time the mesh becomes \
                 finer, so the maximum stress there is not reliable. SimpleSim stopped making \
                 the mesh finer at this place and left this small area out of the target error. \
                 {}",
                self.remedy()
            ),
            SharpEvidence::Shape => format!(
                "The highest stress is at {place}. The exact stress at such a place has no \
                 limit, so this maximum is not reliable: a finer mesh gives a higher value. {}",
                self.remedy()
            ),
        }
    }

    fn remedy(&self) -> &'static str {
        match self.kind {
            SharpKind::InsideCorner => {
                "Add the rounding (fillet) that the real part has to get a true value."
            }
            SharpKind::FixtureBorder | SharpKind::HeldEdge | SharpKind::HeldCorner => {
                "Read the stress a little away from the fixture."
            }
            SharpKind::Fold => {
                "Read the stress a little away from the fold, or draw the fold with its rounding."
            }
            SharpKind::LoadBorder => "Read the stress a little away from the load.",
        }
    }
}

/// An error for a message: one decimal below 10 %, so that "2.4 %, above the target of 2 %"
/// does not read as "2 %, above 2 %".
fn percent_text(p: f64) -> String {
    if !p.is_finite() {
        "?".to_string()
    } else if p < 9.95 {
        format!("{p:.1}")
    } else {
        format!("{p:.0}")
    }
}

/// A percentage `p` for a message that sets it against `limit`: as [`percent_text`], with more
/// decimals where rounding would hide on which side it is. A value above the limit never reads
/// as within it ("12.03 %, above the target of 12 %"), and one within it never as above it.
pub(crate) fn beside_text(p: f64, limit: f64) -> String {
    let short = percent_text(p);
    if !p.is_finite() {
        return short;
    }
    let true_to = |t: &String| t.parse::<f64>().is_ok_and(|v| (v > limit) == (p > limit));
    if true_to(&short) {
        return short;
    }
    (1..=12)
        .map(|digits| format!("{p:.digits$}"))
        .find(true_to)
        // All of its digits.
        .unwrap_or_else(|| p.to_string())
}

/// "X 20, Y 10, Z 5 mm" in display units.
fn position_text(p: Point, units: DisplayUnits) -> String {
    let v = p.map(|c| {
        let shown = units.to_display(Quantity::Length, c);
        // Two decimals are enough to find a place; no "-0".
        let r = (shown * 100.0).round() / 100.0;
        if r == 0.0 { 0.0 } else { r }
    });
    format!(
        "X {}, Y {}, Z {} {}",
        v[0],
        v[1],
        v[2],
        units.unit_label(Quantity::Length)
    )
}

/// Why adaptive meshing and draft elements for shells do not go together: the error estimate of those
/// elements can be too low by a factor of nearly 2 (docs/BENCHMARKS.md, section 18), so "Target reached"
/// would not be true.
pub const NO_DRAFT_SHELLS: &str = "Adaptive meshing needs high-quality shell elements. Turn adaptive \
     meshing off first to use draft elements.";

/// What the user is told about the beams of an adaptive study.
pub const BEAMS_LEFT_OUT: &str = "The estimated error is that of the solids and shells only. The error \
     of the beams is not known, and their elements stay as they are.";

/// What an adaptive run did: kept with the results of its last pass.
#[derive(Debug, Clone, PartialEq)]
pub struct AdaptiveOutcome {
    /// The settings used.
    pub settings: AdaptiveSettings,
    /// One entry per solved pass, first to last. The results are those of the last one.
    pub passes: Vec<AdaptivePass>,
    /// Why it stopped.
    pub stop: AdaptiveStop,
    /// The places where the stress does not settle.
    pub sharp_corners: Vec<SharpCorner>,
    /// The elements of the last mesh left out of the target error, in order: numbered as in
    /// [`crate::error_estimate::ErrorEstimate`] (`tets` and then shells, or `tris`).
    pub left_out: Vec<usize>,
    /// The joint edges and connectors among the places left out, by name ("bolt 'M8'"),
    /// in a study with several parts or connectors.
    pub left_out_areas: Vec<String>,
    /// The smallest element size of the mesh settings (mm), when it held the refinement
    /// back in some areas.
    pub held_by_min_size: Option<f64>,
    /// How many beam elements the study has: they have no estimate, count nowhere in the
    /// errors above and are not refined.
    pub beams_left_out: usize,
}

impl AdaptiveOutcome {
    /// The last pass (the one the results belong to).
    pub fn last(&self) -> Option<&AdaptivePass> {
        self.passes.last()
    }

    /// True when the target error was reached.
    pub fn reached_target(&self) -> bool {
        self.stop == AdaptiveStop::TargetReached
    }

    /// True when the estimate is within the target, but the target does not count as reached: the
    /// first mesh of a curved sheet could hide an error ([`crate::thin_results::ThinResults::coarse_edges`]),
    /// and there was no second one to show it.
    pub fn meets_target_uncertainly(&self) -> bool {
        !self.reached_target()
            && (self.last()).is_some_and(|p| p.error_percent <= self.settings.target_percent)
    }

    /// True when a sharp corner makes the maximum stress of the results unreliable: one
    /// was found, and the highest stress is in its area.
    pub fn maximum_is_unreliable(&self) -> bool {
        self.sharp_corners
            .iter()
            .any(|c| c.evidence == SharpEvidence::Shape)
            || self
                .last()
                .is_some_and(|p| p.max_von_mises > p.max_von_mises_elsewhere)
    }

    /// Why it stopped, as one or two plain-English sentences with the numbers.
    pub fn stop_text(&self, units: DisplayUnits) -> String {
        let passes = match self.passes.len() {
            1 => "1 pass".to_string(),
            n => format!("{n} passes"),
        };
        let error = self
            .last()
            .map_or_else(|| "?".to_string(), |p| percent_text(p.error_percent));
        let target = number(self.settings.target_percent);
        let above = self.last().map_or_else(
            || "?".to_string(),
            |p| beside_text(p.error_percent, self.settings.target_percent),
        );
        let missed = if self.meets_target_uncertainly() {
            let help = match self.stop {
                AdaptiveStop::PassLimit => " Allow at least 2 passes.",
                AdaptiveStop::NodeLimit => " Raise the node limit.",
                _ => "",
            };
            format!(
                "The estimated overall error is {above} %, within the target of {target} %, but that is \
                 not certain, and the real error can be much larger: where a curved sheet is held, \
                 pushed or meets another one the elements are large, and only a second, finer mesh \
                 shows the error that they hide.{help}"
            )
        } else {
            format!("The estimated overall error is {above} %, above the target of {target} %.")
        };
        match &self.stop {
            AdaptiveStop::TargetReached => format!(
                "Target reached after {passes}: the estimated overall error is {error} % \
                 (target {target} %)."
            ),
            AdaptiveStop::PassLimit => {
                format!("Stopped at the limit of {passes}. {missed}")
            }
            AdaptiveStop::NodeLimit => format!(
                "Stopped after {passes} at the limit of {} nodes. {missed}",
                self.settings.max_nodes
            ),
            AdaptiveStop::NoImprovement { why } => {
                format!("Stopped after {passes}: {} {missed}", why.text(units))
            }
            AdaptiveStop::PassFailed { pass, why } => format!(
                "Pass {pass} did not finish ({}), so these are the results of pass {}. {missed}",
                why.trim_end_matches('.'),
                pass.saturating_sub(1)
            ),
        }
    }

    /// The warning about the error at the highest stress, when it is above the target.
    pub fn peak_warning(&self) -> Option<String> {
        let p = self.last()?;
        (p.peak_error_percent > self.settings.target_percent).then(|| {
            let what = if self.left_out.is_empty() {
                "at the highest stress"
            } else if self.left_out_areas.is_empty() {
                "at the highest stress away from the sharp corners"
            } else {
                "at the highest stress away from the areas left out"
            };
            format!(
                "The estimated error {what} is {} %, above the target of {} % for the whole model.",
                beside_text(p.peak_error_percent, self.settings.target_percent),
                number(self.settings.target_percent)
            )
        })
    }

    /// What was left out of the target error, when anything was.
    pub fn left_out_text(&self) -> Option<String> {
        let p = self.last()?;
        (!self.left_out.is_empty()).then(|| {
            let mut places = self.left_out_areas.clone();
            if places.is_empty() || !self.sharp_corners.is_empty() {
                places.insert(0, "sharp corners".into());
            }
            let places = crate::command::join_and(&places);
            format!(
                "Left out of the target error at {places}: {} % of the volume. With \
                 nothing left out the estimated overall error is {} %.",
                small_percent(p.left_out_percent),
                percent_text(p.error_percent_all)
            )
        })
    }

    /// Everything the user must be told, one entry each: why it stopped, the sharp corners,
    /// what was left out, the error at the highest stress and the other notes.
    pub fn messages(&self, units: DisplayUnits) -> Vec<String> {
        let mut out = vec![self.stop_text(units)];
        for c in &self.sharp_corners {
            // Two places so near each other that their positions read the same.
            let text = c.message(units);
            if !out.contains(&text) {
                out.push(text);
            }
        }
        out.extend(self.left_out_text());
        if self.beams_left_out > 0 {
            out.push(BEAMS_LEFT_OUT.to_string());
        }
        out.extend(self.peak_warning());
        let already = matches!(self.stop, AdaptiveStop::NoImprovement { why } if why.is_size());
        if let Some(size) = self.held_by_min_size.filter(|_| !already) {
            let mut text = NoGain::SmallestSize(size).text(units);
            text.replace_range(..1, "T");
            out.push(text);
        }
        out
    }
}

/// A share as text; a very small one is never shown as 0.
fn small_percent(p: f64) -> String {
    if p > 0.0 && p < 0.01 {
        "less than 0.01".to_string()
    } else if p < 1.0 {
        format!("{p:.2}")
    } else {
        format!("{p:.1}")
    }
}

/// A typed number without needless zeros.
fn number(v: f64) -> String {
    format!("{v}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn pass(n: u32, error: f64) -> AdaptivePass {
        AdaptivePass {
            pass: n,
            nodes: 1000,
            elements: 500,
            equations: 3000,
            error_percent: error,
            error_percent_all: error,
            left_out_percent: 0.0,
            max_von_mises: 100.0,
            max_von_mises_at: [0.0; 3],
            max_von_mises_elsewhere: 100.0,
            max_von_mises_elsewhere_at: [0.0; 3],
            peak_error_percent: 3.0,
            max_displacement: 0.1,
            seconds: 1.0,
        }
    }

    fn outcome(stop: AdaptiveStop) -> AdaptiveOutcome {
        AdaptiveOutcome {
            settings: AdaptiveSettings::default(),
            passes: vec![pass(1, 12.0), pass(2, 7.0)],
            stop,
            sharp_corners: Vec::new(),
            left_out: Vec::new(),
            left_out_areas: Vec::new(),
            held_by_min_size: None,
            beams_left_out: 0,
        }
    }

    #[test]
    fn an_uncertain_estimate_within_the_target_does_not_read_as_reached_or_missed() {
        let mut o = outcome(AdaptiveStop::PassLimit);
        o.passes = vec![pass(1, 30.6)];
        assert!(!o.meets_target_uncertainly());
        o.settings.target_percent = 31.0;
        for (stop, start, end) in [
            (
                AdaptiveStop::PassLimit,
                "Stopped at the limit of 1 pass.",
                "Allow at least 2 passes.",
            ),
            (
                AdaptiveStop::NodeLimit,
                "Stopped after 1 pass at the limit of",
                "Raise the node limit.",
            ),
            (
                AdaptiveStop::PassFailed {
                    pass: 2,
                    why: "x".into(),
                },
                "Pass 2 did not finish",
                "that they hide.",
            ),
        ] {
            o.stop = stop;
            assert!(o.meets_target_uncertainly() && !o.reached_target());
            let text = o.stop_text(DisplayUnits::default());
            assert!(text.starts_with(start) && text.ends_with(end), "{text}");
            assert!(text.contains("within the target of 31 %, but that is not certain"));
            assert!(!text.contains("above the target"));
        }
        o.stop = AdaptiveStop::TargetReached;
        assert!(!o.meets_target_uncertainly());
    }

    #[test]
    fn an_error_just_above_the_target_never_reads_as_the_target() {
        assert_eq!(beside_text(12.03, 12.0), "12.03");
        assert_eq!(beside_text(12.4, 12.0), "12.4");
        assert_eq!(beside_text(5.04, 5.0), "5.04");
        assert_eq!(beside_text(7.0, 5.0), "7.0");
        assert_eq!(beside_text(15.2, 12.0), "15");
        // Within the limit: never as above it.
        assert_eq!(beside_text(4.96, 4.97), "4.96");
        assert_eq!(beside_text(5.0, 5.0), "5.0");
        assert_eq!(beside_text(f64::NAN, 12.0), "?");
    }

    #[test]
    fn the_stop_text_names_the_rule_and_the_numbers() {
        let t = outcome(AdaptiveStop::NodeLimit).stop_text(DisplayUnits::MmNMpa);
        assert_eq!(
            t,
            "Stopped after 2 passes at the limit of 300000 nodes. The estimated overall error \
             is 7.0 %, above the target of 5 %."
        );
        let t = outcome(AdaptiveStop::PassFailed {
            pass: 3,
            why: "Not enough memory.".into(),
        })
        .stop_text(DisplayUnits::MmNMpa);
        assert!(
            t.starts_with(
                "Pass 3 did not finish (Not enough memory), so these are the results of pass 2."
            ),
            "{t}"
        );
        let mut o = outcome(AdaptiveStop::TargetReached);
        o.passes = vec![pass(1, 4.0)];
        assert_eq!(
            o.stop_text(DisplayUnits::MmNMpa),
            "Target reached after 1 pass: the estimated overall error is 4.0 % (target 5 %)."
        );
        assert_eq!(o.messages(DisplayUnits::MmNMpa).len(), 1);
    }

    #[test]
    fn the_smallest_element_size_is_in_display_units_and_said_once() {
        let mut o = outcome(AdaptiveStop::PassLimit);
        o.held_by_min_size = Some(2.54);
        let last = |o: &AdaptiveOutcome, units| o.messages(units).pop().unwrap();
        assert_eq!(
            last(&o, DisplayUnits::MmNMpa),
            "The smallest element size in the mesh settings (2.54 mm) does not allow the \
             finer mesh that some areas need."
        );
        assert!(last(&o, DisplayUnits::Ips).contains("(0.1 in)"));
        o.stop = AdaptiveStop::NoImprovement {
            why: NoGain::SmallestSize(2.54),
        };
        assert!(o.stop_text(DisplayUnits::Ips).starts_with(
            "Stopped after 2 passes: the smallest element size in the mesh settings (0.1 in)"
        ));
        assert_eq!(o.messages(DisplayUnits::Ips).len(), 1);
    }

    #[test]
    fn corners_whose_messages_read_the_same_are_said_once() {
        let mut o = outcome(AdaptiveStop::TargetReached);
        for x in [20.0, 20.001] {
            o.sharp_corners.push(SharpCorner {
                kind: SharpKind::FixtureBorder,
                evidence: SharpEvidence::Passes { rate: 0.2 },
                position: [x, 0.0, 0.0],
                pieces: Vec::new(),
                radius: 0.5,
                part_edges: Vec::new(),
                edges: Vec::new(),
            });
        }
        assert_eq!(o.messages(DisplayUnits::MmNMpa).len(), 2);
    }

    #[test]
    fn a_sharp_corner_makes_the_maximum_unreliable_and_says_so() {
        let mut o = outcome(AdaptiveStop::TargetReached);
        assert!(!o.maximum_is_unreliable());
        o.sharp_corners.push(SharpCorner {
            kind: SharpKind::InsideCorner,
            evidence: SharpEvidence::Passes { rate: 0.45 },
            position: [20.0, 10.004, -0.0001],
            pieces: vec![[[20.0, 10.0, 0.0]; 2]],
            radius: 0.5,
            part_edges: Vec::new(),
            edges: vec![EdgeId(1), EdgeId(2)],
        });
        o.left_out = vec![4, 5];
        let last = o.passes.last_mut().unwrap();
        last.max_von_mises_elsewhere = 80.0;
        last.left_out_percent = 0.002;
        last.error_percent_all = 9.0;
        last.peak_error_percent = 8.0;
        assert!(o.maximum_is_unreliable());
        let all = o.messages(DisplayUnits::MmNMpa);
        assert_eq!(all.len(), 4);
        assert!(all[1].contains("(X 20, Y 10, Z 0 mm)"), "{}", all[1]);
        assert!(all[1].contains("the maximum stress there is not reliable"));
        assert!(
            all[2].contains("less than 0.01 % of the volume"),
            "{}",
            all[2]
        );
        assert!(
            all[3].contains("away from the sharp corners is 8.0 %"),
            "{}",
            all[3]
        );
    }
}
