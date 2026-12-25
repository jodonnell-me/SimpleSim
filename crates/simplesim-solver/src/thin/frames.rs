//! Frames of beams in a study: their elements, fixtures and loads, points where all ends are
//! hinges, and frames that can move although they are held.
//!
//! # Elements
//! One element is exact between two points, but a beam gets [`PIECES`] of them: the movements,
//! forces and stress are then known along it, and the mesh has them at its nodes. The mesher asks
//! [`beam_elements`]. Results do not depend on the number, but for a spinning frame and for a beam that a joint
//! holds along its length: the joint acts on its nodes, so the forces inside go in steps there, which are
//! smaller with more elements ([`TIED_PIECES`]).
//!
//! # Loads
//! A force along a beam and gravity are even line loads on the line through the centre of the
//! area, which the element takes exactly. The load of a **spinning** frame changes along the
//! beam: with the offset r of a point from the axis it is b = ρ (ω² r⊥ − α a × r), so linear in the
//! place, b(x) = b(m) + B (x − m). An element of length L gets the even load A b(m), which has
//! the exact force, and as moments on its ends the moment of the rest about its middle m,
//!
//! ```text
//!   ∫ (x − m) × B (x − m) dV = L Σ Iᵢⱼ eᵢ × B eⱼ + A L³/12 t × B t
//! ```
//!
//! with the second moments Iᵢⱼ = ∫ sᵢ sⱼ dA of the section (eᵢ its axes y and z) and t along the
//! beam. So the whole force and moment are exact (the torque that turns a shaft faster too); how
//! the moment is spread within an element is not, which is an error of the order 1/n² for n
//! elements.
//!
//! # A beam that is fixed along its length
//! Its nodes are held, and the short pieces between them cannot move either. The load on them
//! goes straight to the nodes, so that no bending between the nodes is shown.

use super::shells::not_on_everything;
use super::{AXES, Thin, density, isotropic};
use crate::beam::{Beam, Forces, Material as BeamMaterial};
use crate::constraints::{Constraints, NodeFrame};
use crate::coupling::cross;
use crate::field_loads;
use crate::section_values::{SectionError, SectionValues};
use crate::solve::{
    self, LinearSystem, MoreStiffness, SolveError, TakeMatrix, area_load, point_conditions,
};
use crate::surface::{add_scaled, dot};
use simplesim_core::beams::BeamFrame;
use simplesim_core::run::{MeshFrame, Point, RunControl};
use simplesim_core::{
    BeamId, BeamPointId, CrossSection, Fixture, FixtureKind, ForceDistribution, FrameId, Load,
    LoadKind, Material, Project, Study, Target,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// Elements of a beam.
const PIECES: usize = 12;
/// Elements of a beam along a sheet that it is joined to: the pull and the bending moment on both sides of a node
/// are then within about 1 % of the highest (docs/BENCHMARKS.md, section 17).
const TIED_PIECES: usize = 96;
/// Elements of all beams together, about: with very many beams each gets fewer.
const MOST_PIECES: usize = 24_000;
/// Turns whose pivot is below this share of the largest diagonal term of their point are
/// resisted by nothing; see "Hinges" in [`crate::beam`].
const NOTHING: f64 = 1e-12;
/// The most points with nothing but hinges in one frame: their turns are looked at together, in a
/// full matrix.
const MOST_HINGED: usize = 3000;
/// A frame that resists some movement with less than this share of its own stiffness can move
/// freely.
const FREE: f64 = 1e-13;
/// A moment on a turn that nothing resists, against the largest moment in the frame.
const NO_MOMENT: f64 = 1e-6;

/// How many elements each beam of a study gets.
pub(crate) fn beam_elements(
    project: &Project,
    study: &Study,
) -> BTreeMap<(FrameId, BeamId), usize> {
    let frames = || study.frames().iter().filter_map(|id| project.frame(*id));
    let all: usize = frames().map(|f| f.beams.len()).sum();
    let each = (MOST_PIECES / all.max(1)).clamp(2, PIECES);
    let tied: BTreeSet<(FrameId, BeamId)> = (study.active_joints())
        .filter(|j| j.holds())
        .flat_map(|j| [&j.a, &j.b])
        .filter_map(|t| match t {
            Target::Beams { frame, beams } => Some(beams.iter().map(|b| (*frame, *b))),
            _ => None,
        })
        .flatten()
        .collect();
    let each_tied = (MOST_PIECES / tied.len().max(1)).clamp(each, TIED_PIECES);
    let mut out = BTreeMap::new();
    for f in frames() {
        for b in &f.beams {
            // A curve is cut into many beams already.
            let chain = b.line.map_or(1, |l| f.beams_of_line(l).len().max(1));
            let least = each.min((2 * PIECES).div_ceil(chain)).max(2);
            let n = if tied.contains(&(f.id, b.id)) {
                each_tied.min(TIED_PIECES.div_ceil(chain)).max(least)
            } else {
                least
            };
            out.insert((f.id, b.id), n);
        }
    }
    out
}

/// A cross-section of a frame, in the frame's material.
pub(super) struct SectionUse<'a> {
    pub section: &'a CrossSection,
    pub values: SectionValues,
}

impl SectionUse<'_> {
    /// The distance of the farthest place of the section from the beam's line (mm).
    pub fn reach(&self) -> f64 {
        self.section.shape.reach()
    }

    /// The larger side of the section (mm).
    pub fn height(&self) -> f64 {
        let outline = self.section.shape.outline(24).outer;
        let side = |k: usize| {
            let all = || outline.iter().map(|p| p[k]);
            all().fold(f64::NEG_INFINITY, f64::max) - all().fold(f64::INFINITY, f64::min)
        };
        side(0).max(side(1))
    }
}

/// A frame of the study.
pub(super) struct Frame<'a> {
    pub frame: &'a BeamFrame,
    pub material: &'a Material,
    pub elastic: BeamMaterial,
    pub mesh: &'a MeshFrame,
    /// Its elements in `Thin::rods`.
    pub rods: Range<usize>,
    pub sections: Vec<SectionUse<'a>>,
}

impl Frame<'_> {
    /// The work of bending, twisting and pulling one of its elements (N·mm); `ends`: the forces at its ends.
    pub fn work(&self, r: &Rod, ends: &[Forces; 2]) -> f64 {
        let values = &self.sections[r.section].values;
        let (e, g) = (self.elastic.youngs_modulus, self.elastic.shear_modulus);
        let mean = |a: f64, b: f64| (a * a + a * b + b * b) / 3.0;
        let [p, q] = ends;
        0.5 * r.beam.length
            * (mean(p.moment_y, q.moment_y) / (e * values.second_moment_y)
                + mean(p.moment_z, q.moment_z) / (e * values.second_moment_z)
                + mean(p.torque, q.torque) / (g * values.torsion_constant)
                + mean(p.axial, q.axial) / (e * values.area))
    }

    /// The work of its shear forces (N·mm).
    pub fn shear_work(&self, r: &Rod, ends: &[Forces; 2]) -> f64 {
        let [y, both, z] = self.sections[r.section].values.for_beam().shear_flexibility;
        let mean = |a: [f64; 2], b: [f64; 2]| {
            (a[0] * b[0] + 0.5 * (a[0] * b[1] + a[1] * b[0]) + a[1] * b[1]) / 3.0
        };
        let [p, q] = ends;
        let (v, w) = ([p.shear_y, q.shear_y], [p.shear_z, q.shear_z]);
        0.5 * r.beam.length / self.elastic.shear_modulus
            * (y * mean(v, v) + 2.0 * both * mean(v, w) + z * mean(w, w))
    }
}

/// An element of a beam.
pub(super) struct Rod {
    pub beam: Beam,
    /// The place in [`Frame::sections`].
    pub section: usize,
    pub nodes: [usize; 2],
    pub hinges: [bool; 2],
    /// The number of its beam in the frame.
    pub id: BeamId,
    /// Even load along it (N/mm).
    pub line: Point,
    /// It is fixed along its length.
    pub held: bool,
}

impl<'a> Thin<'a> {
    pub(super) fn add_frames(
        &mut self,
        project: &'a Project,
        study: &'a Study,
    ) -> Result<(), SolveError> {
        let mesh = self.mesh;
        for m in &mesh.beams.frames {
            let missing =
                || SolveError::Numerical("a frame of the mesh is not in the study.".into());
            let frame = project.frame(m.frame).ok_or_else(missing)?;
            let who = format!("Beams '{}'", frame.name);
            let material = (project.frame_material(study, frame.id))
                .ok_or_else(|| SolveError::NotSupported(format!("{who} have no material.")))?;
            let material = isotropic(material, &who, "beams")?;
            let refuse = |why: String| SolveError::NotSupported(format!("{who}: {why}"));
            let elastic = BeamMaterial::isotropic(material.youngs_modulus, material.poisson_ratio)
                .map_err(|e| refuse(e.to_string()))?;
            let first = self.rods.len();
            let mut sections: Vec<SectionUse> = Vec::new();
            for b in mesh.beams.beams.iter().filter(|b| b.frame == frame.id) {
                let beam = frame.beam(b.beam).ok_or_else(missing)?;
                let name = format!("beam {} of beams '{}'", b.beam.0, frame.name);
                let section = (beam.section.and_then(|s| project.cross_section(s)))
                    .ok_or_else(|| refuse(format!("beam {} has no cross-section.", b.beam.0)))?;
                let place = match sections.iter().position(|s| s.section.id == section.id) {
                    Some(i) => i,
                    None => {
                        // Worked out once: it takes up to 0.2 s.
                        let values = SectionValues::new(&section.shape, material.poisson_ratio)
                            .map_err(|e| section_refused(section, &e))?;
                        sections.push(SectionUse { section, values });
                        sections.len() - 1
                    }
                };
                let [_, y, _] = frame.axes(beam).ok_or_else(|| {
                    refuse(format!(
                        "{name} has no length, or its section has no direction."
                    ))
                })?;
                let last = b.elements.end.saturating_sub(1);
                for e in b.elements.clone() {
                    let nodes = mesh.beams.elements[e];
                    let hinges = [
                        beam.hinge_a && e == b.elements.start,
                        beam.hinge_b && e == last,
                    ];
                    let general = sections[place].values.for_beam();
                    let ends = nodes.map(|n| mesh.nodes[n]);
                    let element = Beam::general(ends, y.to_array(), &general, &elastic, hinges)
                        .map_err(|e| SolveError::NotSupported(format!("{who}, {name}: {e}")))?;
                    self.rods.push(Rod {
                        beam: element,
                        section: place,
                        nodes,
                        hinges,
                        id: b.beam,
                        line: [0.0; 3],
                        held: false,
                    });
                }
            }
            self.frames.push(Frame {
                frame,
                material,
                elastic,
                mesh: m,
                rods: first..self.rods.len(),
                sections,
            });
        }
        Ok(())
    }

    fn frame_of(&self, id: FrameId, name: &str) -> Result<&Frame<'a>, SolveError> {
        (self.frames.iter().find(|f| f.frame.id == id))
            .ok_or_else(|| SolveError::EmptyTarget(name.to_string()))
    }

    /// The nodes at points of a frame, each once.
    pub(super) fn at_points(
        &self,
        id: FrameId,
        points: &[BeamPointId],
        name: &str,
    ) -> Result<Vec<usize>, SolveError> {
        let frame = self.frame_of(id, name)?;
        let points: BTreeSet<BeamPointId> = points.iter().copied().collect();
        if points.is_empty() {
            return Err(SolveError::EmptyTarget(name.to_string()));
        }
        let node = |p: &BeamPointId| {
            frame.mesh.points.get(p).copied().ok_or_else(|| {
                SolveError::NotSupported(format!(
                    "'{name}' is on point {} of beams '{}', where no beam ends.",
                    p.0, frame.frame.name
                ))
            })
        };
        points.iter().map(node).collect()
    }

    /// The elements of each of some beams.
    pub(super) fn on_beams(
        &self,
        id: FrameId,
        beams: &[BeamId],
        name: &str,
    ) -> Result<Vec<Vec<usize>>, SolveError> {
        let frame = self.frame_of(id, name)?;
        let beams: BTreeSet<BeamId> = beams.iter().copied().collect();
        let of = |b: &BeamId| -> Vec<usize> {
            let rods = frame.rods.clone();
            rods.filter(|r| self.rods[*r].id == *b).collect()
        };
        let out: Vec<Vec<usize>> = beams.iter().map(of).collect();
        if out.is_empty() || out.iter().any(Vec::is_empty) {
            return Err(SolveError::EmptyTarget(name.to_string()));
        }
        Ok(out)
    }

    pub(super) fn frame_fixture(
        &mut self,
        project: &Project,
        fx: &Fixture,
        fi: usize,
        cons: &mut Constraints,
    ) -> Result<(), SolveError> {
        if let Some(why) = simplesim_core::validate::beam_fixture_problem(&fx.kind) {
            return Err(SolveError::NotSupported(format!(
                "'{}' is on beams, but {why}",
                fx.name
            )));
        }
        let each = point_conditions(&fx.kind, &project.coordinate_systems, &fx.name)?;
        let nodes = match &fx.target {
            Target::BeamPoints { frame, points } => self.at_points(*frame, points, &fx.name)?,
            Target::Beams { frame, beams } => {
                let rods = self.on_beams(*frame, beams, &fx.name)?.concat();
                if each.len() == 3 {
                    rods.iter().for_each(|r| self.rods[*r].held = true);
                }
                let all: BTreeSet<usize> = rods.iter().flat_map(|r| self.rods[*r].nodes).collect();
                all.into_iter().collect()
            }
            _ => return Err(SolveError::EmptyTarget(fx.name.clone())),
        };
        for &n in &nodes {
            for (e, v) in &each {
                cons.add(n, *e, *v, Some(fi))?;
            }
        }
        for &n in &nodes {
            let to = self.beams_held.entry(n).or_default();
            to.extend(each.iter().map(|x| x.0));
        }
        if let Target::Beams { frame, beams } = &fx.target {
            (self.held_along).extend(beams.iter().map(|b| (*frame, *b)));
        }
        if fx.kind == FixtureKind::Fixed {
            self.stop_turning(&nodes, fi, cons)?;
        }
        Ok(())
    }

    /// Adds an even load along an element (N/mm).
    fn add_line_load(&mut self, rod: usize, q: Point, f: &mut [f64]) {
        let r = &mut self.rods[rod];
        let (nodes, own) = if r.held {
            let half = q.map(|c| c * r.beam.length / 2.0);
            let mut own = [0.0; 12];
            own[..3].copy_from_slice(&half);
            own[6..9].copy_from_slice(&half);
            (r.nodes, own)
        } else {
            r.line = add_scaled(r.line, 1.0, q);
            (r.nodes, r.beam.line_load(q))
        };
        self.put(f, &nodes, &own);
    }

    /// A load on beams or on points of a frame.
    pub(super) fn frame_load(
        &mut self,
        project: &Project,
        load: &Load,
        f: &mut [f64],
    ) -> Result<(), SolveError> {
        if let Some(why) =
            simplesim_core::validate::load_target_problem(project, &load.kind, &load.target)
        {
            return Err(SolveError::NotSupported(format!("'{}' {why}", load.name)));
        }
        let (force, moment, per_one) = match &load.kind {
            LoadKind::Torque { value, axis } => {
                let d = axis.direction.normalized().ok_or_else(|| {
                    SolveError::NotSupported(format!(
                        "'{}': the torque axis has no direction.",
                        load.name
                    ))
                })?;
                ([0.0; 3], d.to_array().map(|c| value * c), false)
            }
            LoadKind::Force { distribution, .. } => {
                let (kind, _) = area_load(load, &project.coordinate_systems, None)?;
                let crate::loads::FaceLoad::Vector(v) = kind else {
                    return Err(not_on_everything(load));
                };
                (v, [0.0; 3], *distribution == ForceDistribution::PerFace)
            }
            _ => return Err(not_on_everything(load)),
        };
        match &load.target {
            Target::BeamPoints { frame, points } => {
                let nodes = self.at_points(*frame, points, &load.name)?;
                let share = if per_one {
                    1.0
                } else {
                    1.0 / nodes.len() as f64
                };
                for n in nodes {
                    let (v, m) = (force.map(|c| share * c), moment.map(|c| share * c));
                    self.put(f, &[n], &[v[0], v[1], v[2], m[0], m[1], m[2]]);
                }
            }
            Target::Beams { frame, beams } => {
                let on = self.on_beams(*frame, beams, &load.name)?;
                let length = |rods: &[usize]| -> f64 {
                    rods.iter().map(|r| self.rods[*r].beam.length).sum()
                };
                let all: f64 = on.iter().map(|r| length(r)).sum();
                let shares: Vec<f64> = (on.iter())
                    .map(|rods| 1.0 / if per_one { length(rods) } else { all })
                    .collect();
                for (rods, share) in on.iter().zip(shares) {
                    for r in rods {
                        self.add_line_load(*r, force.map(|c| share * c), f);
                    }
                }
            }
            _ => return Err(not_on_everything(load)),
        }
        Ok(())
    }

    /// Gravity and spinning, on every frame with its own density.
    pub(super) fn frame_body_load(
        &mut self,
        project: &Project,
        load: &Load,
        f: &mut [f64],
    ) -> Result<(), SolveError> {
        for i in 0..self.frames.len() {
            let frame = &self.frames[i];
            let rho = density(
                frame.material,
                &load.name,
                &format!("beams '{}'", frame.frame.name),
            )?;
            let rods = frame.rods.clone();
            match &load.kind {
                LoadKind::Gravity { acceleration } => {
                    let a = acceleration.to_array();
                    if !a.iter().all(|v| v.is_finite()) {
                        return Err(SolveError::NotSupported(format!(
                            "'{}': the gravity direction is not a number.",
                            load.name
                        )));
                    }
                    for r in rods {
                        let area = self.area_of(i, r);
                        self.add_line_load(r, a.map(|v| rho * area * v), f);
                    }
                }
                LoadKind::Centrifugal {
                    rpm,
                    axis,
                    angular_acceleration,
                } => {
                    let systems = &project.coordinate_systems;
                    let line = field_loads::spin_line(axis, &[], systems, &load.name)?;
                    let (w, a) =
                        field_loads::spin_values(*rpm, *angular_acceleration, rho, &load.name)?;
                    for r in rods {
                        let b = |x| field_loads::centrifugal_force(&line, rho, w, a, x);
                        self.add_linear_load(i, r, &b, f);
                    }
                }
                _ => return Err(not_on_everything(load)),
            }
        }
        Ok(())
    }

    fn area_of(&self, frame: usize, rod: usize) -> f64 {
        self.frames[frame].sections[self.rods[rod].section]
            .values
            .area
    }

    /// A force per volume that is linear in the place; see the module notes.
    pub(super) fn add_linear_load(
        &mut self,
        frame: usize,
        rod: usize,
        b: &dyn Fn(Point) -> Point,
        f: &mut [f64],
    ) {
        let r = &self.rods[rod];
        let v = &self.frames[frame].sections[r.section].values;
        let (l, area) = (r.beam.length, v.area);
        let ends = r.nodes.map(|n| self.points[n]);
        let middle: Point = std::array::from_fn(|k| 0.5 * (ends[0][k] + ends[1][k]));
        let even = b(middle);
        let grows = |e: Point| add_scaled(b(add_scaled(middle, 1.0, e)), -1.0, even);
        let [t, y, z] = r.beam.axes;
        let mut m = cross(t, grows(t)).map(|c| c * area * l.powi(3) / 12.0);
        for (i, e, second) in [
            (y, y, v.second_moment_z),
            (z, z, v.second_moment_y),
            (y, z, v.product),
            (z, y, v.product),
        ] {
            m = add_scaled(m, l * second, cross(i, grows(e)));
        }
        // Not on a hinge, where only the twist would go into the beam.
        let share = match r.hinges {
            [true, false] => [0.0, 1.0],
            [false, true] => [1.0, 0.0],
            _ => [0.5, 0.5],
        };
        let nodes = r.nodes;
        self.add_line_load(rod, even.map(|c| c * area), f);
        for (n, s) in nodes.into_iter().zip(share) {
            self.put(f, &[n], &[0.0, 0.0, 0.0, s * m[0], s * m[1], s * m[2]]);
        }
    }

    // ------------------------------------------------------------- frames that can move

    /// At points where all beams end in hinges some turns meet no resistance, although nothing is
    /// wrong with the frame: a rod with hinges at both ends can spin about itself. These turns are
    /// held at zero here, by the rule of "Hinges" in [`crate::beam`]. A rod counts with its whole
    /// length, or its inner nodes would seem to stop it.
    pub(super) fn free_turns(&self) -> Result<Vec<(usize, Point)>, SolveError> {
        let mut out = Vec::new();
        for frame in &self.frames {
            // The points with hinges only, and their beams.
            let ends = |p: BeamPointId| {
                (frame.frame.beams.iter()).flat_map(move |b| {
                    [(b.a, b.hinge_a), (b.b, b.hinge_b)]
                        .into_iter()
                        .filter(move |(at, _)| *at == p)
                        .map(|(_, hinge)| hinge)
                })
            };
            let points: Vec<(BeamPointId, usize)> = (frame.mesh.points.iter())
                .map(|(p, n)| (*p, *n))
                .filter(|(p, n)| {
                    !self.turns_held[*n] && !self.turns_tied[*n] && ends(*p).all(|hinge| hinge)
                })
                .collect();
            if points.is_empty() {
                continue;
            }
            if points.len() > MOST_HINGED {
                return Err(SolveError::NotSupported(format!(
                    "Beams '{}' have more than {MOST_HINGED} points where all beams end in hinges. \
                     Split them into smaller groups of beams.",
                    frame.frame.name
                )));
            }
            let place: BTreeMap<BeamPointId, usize> =
                points.iter().enumerate().map(|(i, p)| (p.0, i)).collect();
            let n = 3 * points.len();
            let mut k = vec![0.0; n * n];
            for b in &frame.frame.beams {
                let (Some(length), Some([x, _, _]), Some(r)) = (
                    frame.frame.length(b),
                    frame.frame.axes(b),
                    frame.rods.clone().find(|r| self.rods[*r].id == b.id),
                ) else {
                    continue;
                };
                let values = &frame.sections[self.rods[r].section].values;
                let twist = frame.elastic.shear_modulus * values.torsion_constant / length;
                let x = x.to_array();
                let ends = [place.get(&b.a), place.get(&b.b)];
                for (i, a) in ends.iter().enumerate() {
                    for (j, c) in ends.iter().enumerate() {
                        let (Some(a), Some(c)) = (a, c) else { continue };
                        let s = if i == j { twist } else { -twist };
                        for p in 0..3 {
                            for q in 0..3 {
                                k[(3 * *a + p) * n + 3 * *c + q] += s * x[p] * x[q];
                            }
                        }
                    }
                }
            }
            for turn in not_resisted(&mut k, n) {
                out.push((points[turn / 3].1, AXES[turn % 3]));
            }
        }
        Ok(out)
    }

    /// Holds the turns that nothing resists.
    pub fn hold_idle_turns(&mut self, cons: &mut Constraints) -> Result<(), SolveError> {
        self.idle = self.free_turns()?;
        for (n, e) in &self.idle {
            cons.add(self.turn(*n), *e, 0.0, None)?;
        }
        Ok(())
    }

    /// Refuses a moment that turns a point which nothing keeps from turning. `left` is what holds
    /// every node, K u − f.
    pub fn check_idle_turns(&self, u: &[f64], left: &[f64]) -> Result<(), SolveError> {
        for frame in &self.frames {
            let on = |n: usize| frame.mesh.nodes.contains(&n);
            if !self.idle.iter().any(|(n, _)| on(*n)) {
                continue;
            }
            let mut largest = 0.0_f64;
            for r in &self.rods[frame.rods.clone()] {
                let state: [f64; 12] = std::array::from_fn(|i| {
                    let node = r.nodes[i / 6];
                    let node = if i % 6 < 3 { node } else { self.turn(node) };
                    u[3 * node + i % 3]
                });
                for f in r.beam.end_forces(&state, r.line) {
                    let forces = f.axial.abs().max(f.shear_y.abs()).max(f.shear_z.abs());
                    let moments = f.torque.abs().max(f.moment_y.abs()).max(f.moment_z.abs());
                    largest = largest.max(moments).max(forces * r.beam.length);
                }
            }
            for (n, e) in self.idle.iter().filter(|(n, _)| on(*n)) {
                let t = 3 * self.turn(*n);
                let m = dot(*e, [left[t], left[t + 1], left[t + 2]]).abs();
                if m > NO_MOMENT * largest.max(f64::MIN_POSITIVE) {
                    let point = frame.mesh.points.iter().find(|(_, x)| *x == n);
                    return Err(SolveError::FreeMotion(format!(
                        "Point {} of beams '{}' can turn freely under the moment on it: all beams \
                         end there in hinges. Take out a hinge, or put the moment somewhere else.",
                        point.map_or(0, |p| p.0.0),
                        frame.frame.name
                    )));
                }
            }
        }
        Ok(())
    }

    /// Every beam of a frame as one element, with the places of its ends.
    fn whole_beams(
        &self,
        frame: &Frame,
        place: &BTreeMap<usize, usize>,
    ) -> Result<Vec<([usize; 2], Beam)>, SolveError> {
        let mut out = Vec::new();
        for b in &frame.frame.beams {
            let section = (self.rods[frame.rods.clone()].iter())
                .find(|r| r.id == b.id)
                .map(|r| frame.sections[r.section].values.for_beam());
            let node = |p: &BeamPointId| frame.mesh.points.get(p).copied();
            let (Some(section), Some([_, y, _]), Some(m), Some(n)) =
                (section, frame.frame.axes(b), node(&b.a), node(&b.b))
            else {
                continue;
            };
            let ends = [m, n].map(|n| self.points[n]);
            let hinges = [b.hinge_a, b.hinge_b];
            let beam = Beam::general(ends, y.to_array(), &section, &frame.elastic, hinges)
                .map_err(|e| {
                    SolveError::NotSupported(format!(
                        "Beams '{}', beam {}: {e}",
                        frame.frame.name, b.id.0
                    ))
                })?;
            if let (Some(a), Some(c)) = (place.get(&m), place.get(&n)) {
                out.push(([*a, *c], beam));
            }
        }
        Ok(out)
    }

    /// Looks for a movement that a frame does not resist, with the fixtures `held` (by the nodes of
    /// the mesh and the turning nodes): hinges can let a frame fold although it is held. Without a
    /// hinge every beam passes on all forces and moments, so a frame that is held as a whole
    /// cannot move at all, and nothing is looked for.
    ///
    /// It is the movement x with the smallest λ in K x = λ D x, D the diagonal of K, found by
    /// inverse iteration, x ← (K + σD)⁻¹ D x. Without the shift σ the matrix could not be
    /// factorised. λ is the resistance against that of the parts of the frame by themselves. Every
    /// beam is one element here, which is exact: in a line of n beams the least λ goes with
    /// 1/n⁴, and the pieces that the results have would bring it down to the round-off.
    pub fn check_mechanisms(
        &self,
        held: &[Option<NodeFrame>],
        control: &RunControl,
    ) -> Result<(), SolveError> {
        for frame in &self.frames {
            if !frame.frame.beams.iter().any(|b| b.hinge_a || b.hinge_b) {
                continue;
            }
            let nodes: Vec<usize> = frame.mesh.points.values().copied().collect();
            let own = self.group(&nodes);
            let place: BTreeMap<usize, usize> =
                nodes.iter().enumerate().map(|(i, n)| (*n, i)).collect();
            let local = WholeBeams {
                beams: self.whole_beams(frame, &place)?,
            };
            let positions: Vec<Point> = nodes.iter().flat_map(|n| [self.points[*n]; 2]).collect();
            let frames: Vec<Option<NodeFrame>> = own.iter().map(|n| held[*n].clone()).collect();
            if frames
                .iter()
                .all(|f| f.as_ref().is_some_and(|f| f.n_free == 0))
            {
                continue;
            }
            let f = vec![0.0; 3 * own.len()];
            let sys = LinearSystem {
                conn: &[],
                nn: 4,
                positions: &positions,
                frames: &frames,
                f: &f,
                element_count: 1,
                springs: &[],
                couplings: &[],
                slave_of: &[],
                ties: Some(&local),
                held: &[],
                turning_from: usize::MAX,
            };
            let system = solve::assemble(&sys, |_, _, _| Ok(()), control)?;
            let Some(x) = system.weakest(FREE)? else {
                continue;
            };
            let u = system.displacements(&sys, &x);
            // Movements, and turns as movements over a tenth of the frame.
            let far = crate::surface::norm(
                simplesim_core::run::bounds_of(&positions)
                    .map_or([1.0; 3], |(a, b)| crate::surface::sub(b, a)),
            );
            let size = |n: usize| {
                let i = 6 * place.get(&n).copied().unwrap_or(0);
                let part = |i: usize| crate::surface::norm([u[i], u[i + 1], u[i + 2]]);
                part(i).max(0.1 * far * part(i + 3))
            };
            let most = nodes.iter().map(|n| size(*n)).fold(0.0, f64::max);
            let mut points: Vec<u32> = (frame.mesh.points.iter())
                .filter(|(_, n)| size(**n) > 0.3 * most)
                .map(|(p, _)| p.0)
                .collect();
            points.sort_unstable();
            let more = points.len().saturating_sub(5);
            let list: Vec<String> = points.iter().take(5).map(u32::to_string).collect();
            let text = match list.as_slice() {
                [] => "between its points".to_string(),
                [one] => format!("at point {one}"),
                many if more > 0 => format!("at points {} and {more} more", many.join(", ")),
                [rest @ .., last] => format!("at points {} and {last}", rest.join(", ")),
            };
            return Err(SolveError::FreeMotion(format!(
                "Beams '{}' can move freely {text} although they are held: their hinges let them fold. Add \
                 a fixture or a beam across, or take out a hinge.",
                frame.frame.name
            )));
        }
        Ok(())
    }
}

fn section_refused(section: &CrossSection, why: &SectionError) -> SolveError {
    SolveError::NotSupported(format!("Cross-section '{}': {why}", section.name))
}

/// The beams of one frame as one element each, between the places of their points; places and their
/// turning places alternate.
struct WholeBeams {
    beams: Vec<([usize; 2], Beam)>,
}

impl WholeBeams {
    fn group(ends: &[usize; 2]) -> Vec<usize> {
        ends.iter().flat_map(|n| [2 * n, 2 * n + 1]).collect()
    }
}

impl MoreStiffness for WholeBeams {
    fn groups(&self) -> Vec<Vec<usize>> {
        self.beams
            .iter()
            .map(|(ends, _)| Self::group(ends))
            .collect()
    }

    fn matrices(&self, each: TakeMatrix) -> Result<(), SolveError> {
        for (ends, beam) in &self.beams {
            each(&Self::group(ends), beam.stiffness().as_flattened())?;
        }
        Ok(())
    }
}

/// Factorises `k` (`n` square, without negative energy, three unknowns per point) by Cholesky,
/// always taking next the unknown whose pivot is the largest against the largest diagonal term of
/// its own point at the start. Gives the unknowns left when that is below [`NOTHING`].
pub(super) fn not_resisted(k: &mut [f64], n: usize) -> Vec<usize> {
    let own: Vec<f64> = (0..n)
        .map(|i| {
            let at = i / 3 * 3;
            (at..at + 3).map(|j| k[j * n + j]).fold(0.0, f64::max)
        })
        .collect();
    let mut left: Vec<usize> = (0..n).collect();
    loop {
        let share = |i: &usize| k[i * n + i] / own[*i].max(f64::MIN_POSITIVE);
        let best = (left.iter().enumerate()).max_by(|a, b| share(a.1).total_cmp(&share(b.1)));
        let Some((at, &p)) = best.filter(|(_, p)| share(p) > NOTHING) else {
            return left;
        };
        left.swap_remove(at);
        let pivot = k[p * n + p];
        let row: Vec<f64> = left.iter().map(|j| k[p * n + j]).collect();
        for (i, a) in left.iter().zip(&row).filter(|(_, a)| **a != 0.0) {
            for (j, b) in left.iter().zip(&row) {
                k[i * n + j] -= a * b / pivot;
            }
        }
    }
}
