//! Shells and frames of beams in a study run (0.9.6, issues #364 and #365). The elements are in
//! [`crate::shell`] and [`crate::beam`]; this puts them into the equations of
//! [`crate::assembly`] and takes the results out again.
//!
//! # Turning nodes
//! The solver has three unknowns per node. Every node of a shell or a beam gets a second node at
//! the same place, its **turning node**, whose three "movements" are its turns (rad) and whose
//! "forces" are moments (N·mm). They are numbered behind all nodes of the mesh, so everything
//! from there on is a turn. Ordering, fixtures and assembly then stay as they are for solids.
//!
//! Mixed units need no scaling in the factorisation: Cholesky gives the same digits for D K D
//! with any diagonal D, but for the last bit. They do in the checks, which add up squares of
//! forces and moments: there a moment counts as a force on an arm of the size of the elements
//! round the node ([`Thin::residual_scale`]).
//!
//! # Where the nodes of a shell are
//! In the middle of the sheet. The mesh has them on the CAD face, which can be the top or the
//! bottom. A pull on an edge would then bend the sheet, and an edge that is held in place but
//! free to turn would hold the sheet at its side and make a plate up to four times as stiff.
//! Where sheets meet in a fold the node is where their middles meet: the point p with
//! nᵢ·(p − x) = offsetᵢ for all of them, nearest to the CAD node x ([`middle_point`]). Each
//! element is joined to it stiffly from its own middle.
//!
//! So the movement of a node is that of the middle of the sheet, a fixture holds the middle, and
//! a load on an edge acts in the middle. A load on a **face** acts on the CAD face that was
//! picked, as on a solid, but a pressure acts on the real side that it pushes on ([`sides`]).
//!
//! # The stress of a pressure through the thickness
//! See [`push`]: it is added to the stresses that are shown, and changes nothing else.
//!
//! # What is refused
//! * Materials that are stiffer in one direction.
//! * Beams that touch a solid ([`touching`]).

mod coarse_tees;
mod cover;
mod draft_folds;
pub(crate) mod estimate;
mod frames;
mod hats;
mod held;
mod holes;
mod joints;
mod limits;
mod linked;
mod middles;
mod push;
mod relief;
mod report;
mod rims;
mod sheet_corners;
mod shells;
mod sides;
mod sunk;
#[cfg(test)]
mod tests;
mod touching;
mod wedges;

use crate::constraints::Constraints;
use crate::coupling::{RigidCoupling, cross};
use crate::loads::EdgeMap;
use crate::local_axes::CylAxis;
use crate::shell::{Elasticity, NodeResult, Shell};
use crate::solve::{CANCEL_STRIDE, SolveError, TakeMatrix, check_cancel, set_stage};
use crate::springs::Spring;
use crate::surface::{norm, sub};
use simplesim_core::run::{FeMesh, Point, RunControl, Stage};
use simplesim_core::{
    BeamId, Fixture, FrameId, Load, Material, PartId, Project, Study, StudyItem, Target,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::OnceLock;

pub(crate) use coarse_tees::{add_coarse_tees, tell_together};
pub(crate) use frames::beam_elements;
pub(crate) use held::held_sheets;
pub(crate) use holes::{Grips, SheetHole, sheets_at};
pub(crate) use joints::{Holding, SheetTie};
pub(crate) use linked::Linked;
pub(crate) use report::{Sheets, Solution, away_from_joints, report};
pub(crate) use sunk::add_sunk_sheets;

/// No turning node.
const NONE: usize = usize::MAX;

/// A part calculated as a shell.
struct ShellPart<'a> {
    id: PartId,
    name: &'a str,
    material: &'a Material,
    elasticity: Elasticity,
    /// Its elements in `ShellMesh::tris`.
    elements: Range<usize>,
}

/// The shells and beams of a study. Empty for solids only.
pub(crate) struct Thin<'a> {
    mesh: &'a FeMesh,
    /// For every node of the mesh its place in the equations: for shells in the middle.
    pub points: Vec<Point>,
    /// Where the middles of the sheets are near folds.
    middles: middles::Middles,
    /// Gentle folds between sheets of different thickness.
    wedges: wedges::Wedges,
    /// The mesh node of every turning node, in their order behind the nodes of the mesh.
    pub turning: Vec<usize>,
    turn_of: Vec<usize>,
    /// About the size of the elements round every turning node (mm).
    reach: Vec<f64>,
    shells: Vec<ShellPart<'a>>,
    /// The nodes on the edges of shell elements with six nodes.
    edges: Option<EdgeMap>,
    frames: Vec<frames::Frame<'a>>,
    rods: Vec<frames::Rod>,
    /// For every node of the mesh whether a fixture stops its turns.
    turns_held: Vec<bool>,
    /// Whether a joint holds the turns of a node of a frame.
    turns_tied: Vec<bool>,
    /// The nodes on edges of sheets that a fixture or joint holds or a force pushes, and the directions.
    edges_held: BTreeMap<usize, Vec<Point>>,
    /// The directions in which fixtures stop the nodes of frames.
    beams_held: BTreeMap<usize, Vec<Point>>,
    /// The beams that a fixture holds along their length.
    held_along: BTreeSet<(FrameId, BeamId)>,
    /// Turns held because nothing resists them, by turning node; see `frames::free_turns`.
    idle: Vec<(usize, Point)>,
    /// What moves as one if nothing else holds it, beyond the parts of the mesh.
    pub pieces: Pieces,
    /// The digits of the movements that do not fit into them (see `assembly`, "Refinement"), in
    /// their order; empty before the solution.
    pub below: Vec<f64>,
    /// Notes on pieces that are not joined.
    side_by_side: Vec<String>,
    /// How the loads push on the sides of the shell elements.
    pushes: Vec<push::Push>,
    /// Edges of sheets that joints hold to edges of others, and those that stand on others.
    meets: Vec<sides::Meet>,
    stands: Vec<sides::Stand>,
    /// The real sides of the sheets, once a pressure needs them.
    sides: OnceLock<sides::Sides>,
    /// The fixtures on faces: their elements, and what they do with a push there.
    face_supports: Vec<(Vec<usize>, push::Takes)>,
}

/// The pieces of a study that are not connected to each other: parts, separate sheets of one
/// part, and separate groups of beams of one frame.
#[derive(Debug, Default)]
pub(crate) struct Pieces {
    /// For every node of the mesh its piece. The first pieces are the parts of the mesh.
    pub of: Vec<usize>,
    pub names: Vec<String>,
    /// From this one on they are frames.
    pub first_frame: usize,
}

impl Pieces {
    /// Adds the groups of `nodes`, the first with the number `own` if it has one. With several,
    /// `at` says where each is, from one of its nodes.
    fn add(
        &mut self,
        own: Option<usize>,
        nodes: Range<usize>,
        name: &str,
        group: &mut Groups,
        at: impl Fn(usize) -> Option<String>,
    ) {
        let mut seen: Vec<(usize, usize)> = Vec::new();
        for node in nodes {
            let root = group.root(node);
            let known = seen.iter().find(|s| s.0 == root).map(|s| s.1);
            self.of[node] = known.unwrap_or_else(|| {
                let piece = own.filter(|_| seen.is_empty()).unwrap_or_else(|| {
                    self.names.push(name.to_string());
                    self.names.len() - 1
                });
                seen.push((root, piece));
                piece
            });
        }
        if seen.len() > 1 {
            for (root, piece) in seen {
                self.names[piece] = format!("{name} ({})", at(root).unwrap_or_default());
            }
        }
    }
}

impl<'a> Thin<'a> {
    /// Everything about the shells and frames of `mesh`; empty when it has none.
    pub fn new(
        project: &'a Project,
        study: &'a Study,
        mesh: &'a FeMesh,
    ) -> Result<Self, SolveError> {
        let n = mesh.nodes.len();
        let mut out = Self {
            mesh,
            points: Vec::new(),
            middles: middles::Middles::default(),
            wedges: wedges::Wedges::default(),
            turning: Vec::new(),
            turn_of: Vec::new(),
            reach: Vec::new(),
            shells: Vec::new(),
            edges: None,
            frames: Vec::new(),
            rods: Vec::new(),
            turns_held: Vec::new(),
            turns_tied: Vec::new(),
            edges_held: BTreeMap::new(),
            beams_held: BTreeMap::new(),
            held_along: BTreeSet::new(),
            idle: Vec::new(),
            pieces: Pieces::default(),
            below: Vec::new(),
            side_by_side: Vec::new(),
            pushes: Vec::new(),
            meets: Vec::new(),
            stands: Vec::new(),
            sides: OnceLock::new(),
            face_supports: Vec::new(),
        };
        if mesh.shells.tris.is_empty() && mesh.beams.elements.is_empty() {
            return Ok(out);
        }
        out.points = mesh.nodes.clone();
        out.turn_of = vec![NONE; n];
        out.turns_held = vec![false; n];
        out.turns_tied = vec![false; n];
        out.add_shells(project, study)?;
        out.edges_held = held::nodes(project, study, mesh);
        out.add_frames(project, study)?;
        let nodes = (mesh.shells.parts.iter().map(|p| p.nodes.clone()))
            .chain(mesh.beams.frames.iter().map(|f| f.nodes.clone()));
        for node in nodes.flatten() {
            out.turn_of[node] = n + out.turning.len();
            out.turning.push(node);
        }
        out.reach = out.reaches();
        out.find_pieces(project);
        Ok(out)
    }

    /// True for a study of solids only.
    pub fn is_empty(&self) -> bool {
        self.turning.is_empty()
    }

    /// Whether the target is on a shell or a frame of the study.
    pub fn has(&self, project: &Project, t: &Target) -> bool {
        match project.target_item(t) {
            Some(StudyItem::Part(id)) => self.shells.iter().any(|s| s.id == id),
            Some(StudyItem::Frame(_)) => true,
            None => false,
        }
    }

    /// For the search for frames that fold: a joint holds this node of a frame, as if it were fixed.
    pub fn held_by_joint(&self, node: usize) -> Option<crate::constraints::NodeFrame> {
        let own = match node.checked_sub(self.points.len()) {
            Some(i) => self.turning[i],
            None => node,
        };
        (self.turns_tied.get(own).copied() == Some(true)).then_some(crate::constraints::NodeFrame {
            t: AXES,
            n_free: 0,
            g: [0.0; 3],
            owner: [None; 3],
        })
    }

    /// The turning node of a node of a shell or beam.
    fn turn(&self, node: usize) -> usize {
        self.turn_of[node]
    }

    /// A length for every turning node, so that a moment over it can be compared with a force.
    pub fn residual_scale(&self) -> &[f64] {
        &self.reach
    }

    /// The mean length of the elements' edges round every turning node.
    fn reaches(&self) -> Vec<f64> {
        let mut sum = vec![(0.0, 0.0); self.points.len()];
        let mut add = |a: usize, b: usize| {
            let l = norm(sub(self.mesh.nodes[a], self.mesh.nodes[b]));
            for n in [a, b] {
                sum[n].0 += l;
                sum[n].1 += 1.0;
            }
        };
        for e in 0..self.mesh.shells.tris.len() {
            let nodes = self.mesh.shells.nodes_of(e);
            for (k, (a, b)) in [(0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
                add(nodes[a], nodes[b]);
                if let Some(m) = nodes.get(3 + k) {
                    add(nodes[a], *m);
                }
            }
        }
        for [a, b] in &self.mesh.beams.elements {
            add(*a, *b);
        }
        (self.turning.iter())
            .map(|n| match sum[*n] {
                (l, count) if l > 0.0 => l / count,
                _ => 1.0,
            })
            .collect()
    }

    /// Numbers the separate pieces, and names them.
    fn find_pieces(&mut self, project: &Project) {
        let mesh = self.mesh;
        let n = mesh.nodes.len();
        let mut group = Groups::new(n);
        for e in 0..mesh.shells.tris.len() {
            let nodes = mesh.shells.nodes_of(e);
            nodes[1..].iter().for_each(|m| group.join(nodes[0], *m));
        }
        for [a, b] in &mesh.beams.elements {
            group.join(*a, *b);
        }
        let mut pieces = Pieces {
            of: vec![0; n],
            names: Vec::new(),
            first_frame: 0,
        };
        for (i, p) in mesh.parts.iter().enumerate() {
            pieces.of[p.nodes.clone()].fill(i);
            let name = project.item_name(StudyItem::Part(p.keys.part));
            pieces.names.push(name);
        }
        for (s, p) in self.shells.iter().zip(&mesh.shells.parts) {
            // The first group of a part keeps the number of the part.
            let own = mesh.parts.iter().position(|x| x.keys.part == s.id);
            pieces.add(own, p.nodes.clone(), s.name, &mut group, |node| {
                let e = (p.elements.clone()).find(|e| mesh.shells.nodes_of(*e).contains(&node))?;
                let face = mesh.shells.face_of(e)?.face;
                Some(format!("face {}", mesh.cad_face(face).1.0))
            });
        }
        pieces.first_frame = pieces.names.len();
        for (f, m) in self.frames.iter().zip(&mesh.beams.frames) {
            pieces.add(None, m.nodes.clone(), &f.frame.name, &mut group, |node| {
                let e = (m.elements.clone()).find(|e| mesh.beams.elements[*e].contains(&node))?;
                let b = mesh.beams.beams.iter().find(|b| b.elements.contains(&e))?;
                Some(format!("beam {}", b.beam.0))
            });
        }
        self.pieces = pieces;
    }

    /// The conditions and springs of a fixture on a shell or a frame (`fi`: its place in the
    /// list; its target has the keys of the mesh). `cons` has the turning nodes too.
    #[allow(clippy::too_many_arguments)]
    pub fn add_fixture(
        &mut self,
        project: &Project,
        fx: &Fixture,
        fi: usize,
        size: f64,
        cons: &mut Constraints,
        springs: &mut Vec<Spring>,
        cylinders: &mut Vec<(usize, CylAxis)>,
    ) -> Result<(), SolveError> {
        match &fx.target {
            Target::Beams { .. } | Target::BeamPoints { .. } => {
                self.frame_fixture(project, fx, fi, cons)
            }
            _ => self.shell_fixture(project, fx, fi, size, cons, springs, cylinders),
        }
    }

    /// Stops all turns of these nodes.
    fn stop_turning(
        &mut self,
        nodes: &[usize],
        fi: usize,
        cons: &mut Constraints,
    ) -> Result<(), SolveError> {
        for &n in nodes {
            self.turns_held[n] = true;
            for e in AXES {
                cons.add(self.turn(n), e, 0.0, Some(fi))?;
            }
        }
        Ok(())
    }

    /// The nodal forces and moments of a load, or of its share for the shells and beams when it
    /// acts on everything. `gravity`: of all loads, for a remote mass.
    pub fn add_load(
        &mut self,
        project: &Project,
        load: &Load,
        gravity: Point,
        size: f64,
        f: &mut [f64],
        couplings: &mut Vec<(String, RigidCoupling)>,
    ) -> Result<(), SolveError> {
        match &load.target {
            Target::Beams { .. } | Target::BeamPoints { .. } => self.frame_load(project, load, f),
            Target::Body => {
                self.shell_body_load(project, load, f)?;
                self.frame_body_load(project, load, f)
            }
            _ => {
                let own = self.shell_load(project, load, gravity, size, f, couplings)?;
                self.pushes.extend(own);
                Ok(())
            }
        }
    }

    /// Hands over the stiffness of every element. The nodes are those of the mesh and turning
    /// nodes. Moves the progress from `from` by `by`.
    pub fn matrices(
        &self,
        control: &RunControl,
        (from, by): (f64, f64),
        each: TakeMatrix,
    ) -> Result<(), SolveError> {
        let all = self.mesh.shells.tris.len().max(1) as f64;
        for s in &self.shells {
            for e in s.elements.clone() {
                if e % CANCEL_STRIDE == 0 {
                    check_cancel(control)?;
                    set_stage(control, Stage::Assembling, from + by * e as f64 / all);
                }
                let shell = self.element(s, e, true)?;
                each(
                    &self.group(&self.mesh.shells.nodes_of(e)),
                    &shell.stiffness(),
                )?;
            }
        }
        for r in &self.rods {
            each(&self.group(&r.nodes), r.beam.stiffness().as_flattened())?;
        }
        Ok(())
    }

    /// The nodes of every matrix of [`Thin::matrices`].
    pub fn groups(&self) -> impl Iterator<Item = Vec<usize>> + '_ {
        let shells = (0..self.mesh.shells.tris.len()).map(|e| self.mesh.shells.nodes_of(e));
        let rods = self.rods.iter().map(|r| r.nodes.to_vec());
        shells.chain(rods).map(|nodes| self.group(&nodes))
    }

    /// Every node followed by its turning node.
    fn group(&self, nodes: &[usize]) -> Vec<usize> {
        nodes.iter().flat_map(|n| [*n, self.turn(*n)]).collect()
    }

    /// The movements and turns of some nodes of an element, less the rigid movement of its first node:
    ///
    /// ```text
    ///   u − u₁ − θ₁ × (x − x₁),   θ − θ₁
    /// ```
    ///
    /// A rigid movement needs no force and gives no stress, but in thin sheets it can be 1e10 times
    /// the rest, and its rounding would be all that is left of the forces. `below`: the digits of `u`
    /// that do not fit into it, or nothing.
    fn state(&self, u: &[f64], below: &[f64], nodes: &[usize]) -> Vec<f64> {
        let at = |v: &[f64], n: usize| match v.get(3 * n..3 * n + 3) {
            Some(v) => [v[0], v[1], v[2]],
            None => [0.0; 3],
        };
        let Some(&first) = nodes.first() else {
            return Vec::new();
        };
        let less = |n: usize, m: usize| -> Point {
            let whole = sub(at(u, n), at(u, m));
            let below = sub(at(below, n), at(below, m));
            std::array::from_fn(|k| whole[k] + below[k])
        };
        let turn = at(u, self.turn(first));
        (nodes.iter())
            .flat_map(|&n| {
                let rigid = cross(turn, sub(self.points[n], self.points[first]));
                let moved = sub(less(n, first), rigid);
                let turned = less(self.turn(n), self.turn(first));
                [moved, turned].concat()
            })
            .collect()
    }

    /// Adds six values for each node to the three of the node and of its turning node.
    fn put(&self, to: &mut [f64], nodes: &[usize], values: &[f64]) {
        for (n, v) in self.group(nodes).into_iter().zip(values.chunks(3)) {
            (0..3).for_each(|k| to[3 * n + k] += v[k]);
        }
    }

    /// Adds a force that acts at `x`, joined stiffly to `node`.
    fn put_force(&self, to: &mut [f64], node: usize, x: Point, force: Point) {
        let m = cross(sub(x, self.points[node]), force);
        self.put(
            to,
            &[node],
            &[force[0], force[1], force[2], m[0], m[1], m[2]],
        );
    }

    /// What the elements need at their nodes, K u, added to `internal`; and the results of the
    /// shell elements, handed to `each` with the number of the element, the element, the movements of its
    /// nodes and the place of its part among the shells.
    pub fn forces(
        &self,
        u: &[f64],
        below: &[f64],
        internal: &mut [f64],
        control: &RunControl,
        mut each: impl FnMut(usize, &Shell, &[f64], usize, Vec<NodeResult>),
    ) -> Result<(), SolveError> {
        for (part, s) in self.shells.iter().enumerate() {
            for e in s.elements.clone() {
                if e % CANCEL_STRIDE == 0 {
                    check_cancel(control)?;
                }
                let shell = self.element(s, e, true)?;
                let nodes = self.mesh.shells.nodes_of(e);
                let state = self.state(u, below, &nodes);
                self.put(internal, &nodes, &shell.end_forces(&state));
                let results = shell.results(&state).map_err(|why| s.named(why))?;
                each(e, &shell, &state, part, results);
            }
        }
        for r in &self.rods {
            let state = self.state(u, below, &r.nodes);
            let k = r.beam.stiffness();
            let f: Vec<f64> = (k.iter())
                .map(|row| row.iter().zip(&state).map(|(k, u)| k * u).sum())
                .collect();
            self.put(internal, &r.nodes, &f);
        }
        Ok(())
    }
}

const AXES: [Point; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Nodes that are connected.
struct Groups(Vec<usize>);

impl Groups {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    fn root(&mut self, mut n: usize) -> usize {
        while self.0[n] != n {
            self.0[n] = self.0[self.0[n]];
            n = self.0[n];
        }
        n
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// A material that has the same stiffness in every direction, or a refusal in words.
fn isotropic<'m>(
    material: &'m Material,
    who: &str,
    what: &str,
) -> Result<&'m Material, SolveError> {
    if material.orthotropic.is_none() {
        return Ok(material);
    }
    Err(SolveError::NotSupported(format!(
        "{who} is calculated as {what}, and its material '{}' is stiffer in one direction. That \
         does not work yet. Choose a material that is the same in every direction{}.",
        material.name,
        if what == "beams" {
            ""
        } else {
            ", or calculate the part as a solid"
        }
    )))
}

/// The density of a material, or why there is no weight.
fn density(material: &Material, load: &str, who: &str) -> Result<f64, SolveError> {
    let rho = material.density;
    if rho > 0.0 && rho.is_finite() {
        return Ok(rho);
    }
    Err(SolveError::NotSupported(format!(
        "'{load}': the material of {who} has no density, so there is no weight to apply. Enter a \
         density for the material."
    )))
}
