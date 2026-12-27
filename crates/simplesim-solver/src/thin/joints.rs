//! Joints that have a sheet or beams on a side (0.9.6, issue #366): an edge on a face or an edge,
//! sheets on each other or on a solid, beams along a sheet and their ends on one.
//!
//! # Method
//! What is calculated of two sheets are their middles, which do not touch. A stiff arm carries force
//! and moment from one to the other. At a point c of the joint both sides have a movement,
//!
//! ```text
//!   u_side(c) = u(x) + θ(x) × (c − x)          x: the place of the side nearest to c
//! ```
//!
//! and the opening is ⟦u⟧ = u_a(c) − u_b(c), with ⟦θ⟧ = θ_a − θ_b for the turns. The joint does **not**
//! hold ⟦u⟧ at zero everywhere: two meshes that do not match have no common shape but the simplest
//! ones, so that would make both sides stiff along the joint. It holds the mean of ⟦u⟧ under every
//! hat function ψ of one side, which is 1 at one corner of its elements and falls to 0 at the next
//! ones,
//!
//! ```text
//!   g = ∫ ψ ⟦u⟧ ds ,      energy = ½ K |g|² / ∫ ψ ds       for every hat ψ
//! ```
//!
//! That is the mortar method with linear multipliers, and with lumped springs in place of the
//! multipliers (C. Bernardi, Y. Maday, A. T. Patera 1994; B. Wohlmuth 2001 — from memory, to be
//! checked; what is used here is shown below and tested):
//! * The force per length that the joint passes on is λ = Σ ψ K g / ∫ψ. An even one is among
//!   these, and both sides get the consistent nodal forces of the same λ. So an **even force or
//!   moment passes two meshes that do not match without an error**.
//! * There is one hat for every corner of the elements, fewer than the nodes on the edge with their
//!   nodes halfway. Nothing is held twice, so the joint does not lock.
//! * λ and −λ act at the same point c, and every rigid movement of all together gives g = 0. **Force
//!   and moment pass without loss**, to the last digits, with any arm.
//!
//! K is [`STIFF`] times the stiffness of one element of the softer side. A joint gives way like an
//! extra 1/[`STIFF`] of an element.
//!
//! # What each kind of joint holds
//! * **Edge on a sheet:** ⟦u⟧ along the edge, and ⟦θ⟧ about the edge. The turns about the other axes
//!   follow from ⟦u⟧ along the edge. c is the middle of the sheet that ends there, so the arm is
//!   in the other one: half its thickness for a T joint. A web thicker than [`THICKER`] times its base
//!   also holds ⟦u⟧ along both sides of its end, half its thickness from the middle, if the elements
//!   of the base are small enough ([`RESOLVES`]). A line alone leaves the base below a thick web free to
//!   bend.
//!   *At its ends* the force per length is highest, most of all if one of the sheets is held there and the other one
//!   is not. With a hat for every corner the last node of an edge with six-node elements can move away from the other
//!   sheet, as long as the node halfway goes the other way. A wall on a plate that is held at its end gave way by 19 % more
//!   than with a common mesh (elements of 20 mm). So the last elements have a hat for the node halfway
//!   too, which makes 1 %. They cannot lock: there is one hat for each node of the edge.
//! * **Edge on an edge.** The same, with one of the two edges on the whole other sheet: the one that is nearer to
//!   it on average. They are not the same where a sheet goes on beyond the other one, as a lid that is
//!   drawn as wide as the outside of its box. The end of the wall is on the middle of the lid, and the rim of the
//!   lid is half a thickness away from the wall. Held at its rim, the lid would span from outside to outside, and a
//!   round one of 200 × 10 moved 12 % too much. If both are as near ([`AS_NEAR`]) the one with the shorter elements
//!   is taken. The two give the same but for the mesh, also with two thicknesses (next point).
//! * **The block at a corner.** Where a thick sheet and a thin one meet in a corner, the material there is a block that
//!   hardly bends, and the thin sheet bends only from the side of it on. So the thin one is held there and not where the
//!   middles meet: half the thickness of the thick one from its middle, less what the block gives way
//!   ([`in_block`], with the number that `super::sheet_corners` has from other solids). The strip in the
//!   block hangs on it and carries nothing. It is one line, as any other hold, so elements of any size can do it, and it
//!   does not matter which of the two edges is taken. Sheets of the same thickness are joined at their middles, as in
//!   one part. Against solids that is −1 to +6 %, and with the middles joined +12 to +40 % (docs/BENCHMARKS.md,
//!   section 17). So two parts of different thickness are nearer to the solid than one part, which has a note.
//! * **Where the other side is finer.** The elements of the sheet below, or of the solid, can move away from the edge
//!   between two hats. So an edge with elements more than [`FINER`] times as long gets more hats, one for that many
//!   elements of the other side.
//! * **Edge on a solid.** A solid has no turns. The end of the sheet has a thickness, so c goes over
//!   the strip as wide as the sheet is thick, u_a(c) = u + θ × ζ n, and besides the mean of ⟦u⟧ its
//!   first moment ∫ ζ ⟦u⟧ dζ is held: square to the face, which carries the bending moment, and along
//!   the edge, which carries the twist. The movement across the thickness is left free but for its
//!   mean, as a sheet cannot get thicker or thinner. The solid gets forces that are linear over
//!   the thickness. The real ones are higher at both sides of the sheet, so within about one
//!   thickness the stress in the solid is not right.
//!   If the edge is **inside** the solid, as that of a wall that is cast into a block, the sheet is held where it comes out,
//!   and not at its edge: otherwise it would bend all the way down as if there were no block. The strip inside hangs on it
//!   and carries nothing. That is so from 1.5 thicknesses on. Up to half a thickness, as for a wall that is drawn from the middle of
//!   a plate, it is held at its edge with a stiff arm: there it bends hardly more, and with large elements in the plate
//!   a hold at its surface was 17 % too stiff. In between the place moves evenly from one to the other. A place that is below the
//!   face but beside it, as where a wall goes on beyond the end of its block, is not held if another joint
//!   holds the line through which the sheet leaves the solid there ([`Maker::is_there`]). If none does, as where a wall leaves its block
//!   through a face on which it has no edge, the hold beside the face stands for that line: without it such walls are far too soft.
//! * **Face on face:** ⟦u⟧ over the common area, at the place where the two layers touch. The offset of
//!   the middles, and the bending that comes from it, are in it. For two sheets also ⟦θ⟧ in the
//!   sheets, which matters only where the area is narrower than the elements. Sliding holds ⟦u⟧
//!   square to the sheets only.
//! * **Below a corner.** Where a sheet meets another one in a fold, their middles meet in a line, but the
//!   material there is a block as thick as both. Neither sheet can bend inside it, and it lies on the
//!   other part from the outside of the corner to the inside. At the fold of an angle it goes on half a
//!   thickness beyond the middles. So the joint holds a **pad** there that moves as one with the nodes at
//!   the fold, u + θ × r, in place of the part of the sheet that is on it, with hats of its own along the
//!   fold. Under every hat the mean of the opening is held, and its first moment across the pad: the movement
//!   and the turn, as those of an edge on a solid do. With t₁ the thickness of this sheet, t₂ that of the
//!   other and β the angle by which the fold turns, the pad goes to
//!
//!   ```text
//!     (t₂/2 − t₁/2 cos β)/sin β
//!   ```
//!
//!   on both sides of the line: where the touching side of this sheet meets the outside of the other, and
//!   where its upper side meets the inside (t₂/2 at 90°). Below a sheet that stands on this one (a T)
//!   there is a pad too. Without it an angle on a block turned at the end of the joint as if its upright
//!   were about 0.8 thicknesses longer. A free edge has no pad.
//! * **The give below a pad.** A narrow strip that is pressed or turned goes into a solid more than the
//!   mesh of the solid shows, when its elements are larger than the strip. For a strip of the half width a
//!   on a half space, with E' = E/(1 − ν²) and per length,
//!
//!   ```text
//!     turn:      θ/M = 4/(π E' a²)
//!     movement:  δ/F = 2/(π E') ln(r/a) + …          at the distance r
//!   ```
//!
//!   (rigid flat punch and line load, K. L. Johnson, *Contact Mechanics*, 1985, chapters 2 and 5; from
//!   memory, to be checked). The mesh with elements of the size h shows about what a strip of the half
//!   width √(a² + h²) would give. The difference of the two is put in line with the springs of the pad: it is nothing with
//!   small elements, and goes on smoothly to no hold at all when a goes to 0. So the result does not
//!   jump where a pad begins. It counts for as much of a as a pad at 90° has more, and as the sheet does not go
//!   on over the other part beside the pad, which holds the turn there: the share 1 − g min(1, 2a/t), with g
//!   from 0 to 1 over one thickness, and t the thinner of the two sheets. With all of it the pad of a usual
//!   angle would be right against its mesh but not against the solid, as the theory of sheets is too soft at a
//!   corner by about the same (docs/BENCHMARKS.md, section 20).
//! * **A beam along a sheet:** ⟦u⟧ on the middle of the sheet below the beam's line and ⟦θ⟧ about the
//!   beam. The arm is in the beam: the distance from its line to the middle of the sheet.
//!   The elements of the beam are often shorter than those of the sheet. A hat for each of its nodes would then
//!   ask the sheet for a shape that it does not have, and the forces of the joint would jump up and down
//!   along it. So a hat is at least [`APART`] distances between the nodes of the sheet long, over
//!   several elements of the beam if need be; the force along the joint is then a straight line over them.
//!   Where the hats lie follows from the geometry alone, not from how the beams are drawn ([`super::hats`]).
//! * **The end of a beam on a sheet:** a force on one point of a sheet moves it by an amount that grows
//!   with a finer mesh, and a moment about its normal meets almost no resistance. So the end holds
//!   the sheet over the beam's cross-section, projected onto the sheet along the beam. The section is
//!   rigid, and the opening between it and the sheet,
//!
//!   ```text
//!     ⟦u⟧(q) = u(c) + θ × (q − c) − u_sheet(q)          q: a place below the material of the section
//!   ```
//!
//!   is held in the mean under hats that lie on the **section**: products of the usual hats in y and
//!   z, [`PITCH`] elements apart. With few elements there are few hats and the sheet can still bend
//!   between them; with many it is held over all walls of the section, and more hats change nothing.
//!   That holds the mean movement and the mean turn too, as the hats add up to 1 and to any straight
//!   line. A lumped spring at each hat is softer against a turn when there are only a few; then these
//!   means are held besides ([`least_share`] decides),
//!
//!   ```text
//!     u(c) = Σ w u(q) ,   θ = J⁻¹ Σ w r × u(q) ,   r = q − c ,   J = Σ w (r² − r rᵀ)
//!   ```
//!
//!   so that the end is held by the sheet however coarse the mesh is. They join all nodes below the
//!   section in one full matrix, so with a fine mesh they are left out, or taken from [`SAMPLE`]
//!   elements for a very thin section. Alone they would leave the sheet free to bend below the
//!   section; that made posts on thin plates up to half too soft.
//!   The mesh is made finer there (`simplesim_core::adaptive::FootToMesh`). A real section is not
//!   rigid, and it is joined to the top of the sheet and not to its middle; docs/BENCHMARKS.md,
//!   section 17, has the errors. The stress at the outline of a rigid thing grows with a finer mesh.

use super::hats::{self, APART};
use super::sides::{Meet, Stand};
use super::sunk::{SheetSoftness, Strip, SunkEdge};
use super::{AXES, Thin};
use crate::coupling::cross;
use crate::loads::{tri_nodes, tri_shape};
use crate::shell::Motion;
use crate::solve::{Opening, SolveError, TakeMatrix};
use crate::surface::{add_scaled, dot, norm, sub, unit};
use crate::ties::{Grid, clip};
use simplesim_core::assembly::{Joint, JointKind};
use simplesim_core::assembly_results::JointPull;
use simplesim_core::cross_section::SectionShape;
use simplesim_core::patches::{Foot, Patch, Patches};
use simplesim_core::run::{FeMesh, Point, ShellFaceMesh};
use simplesim_core::stress::principal_stresses;
use simplesim_core::units::Quantity;
use simplesim_core::{BeamPointId, DisplayUnits, FaceId, JointId, PartId, Project, Target};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// How much stiffer a joint is than an element of its softer side. With 1e4 the movements of the tests
/// in `simplesim-bench/tests/thin/joints.rs` differ by up to 0.07 %, and the round-off in the forces is
/// ten times as large.
const STIFF: f64 = 1e3;
/// At least this share of a beam's cross-section must be on the sheet it stands on.
const LEAST_ON: f64 = 0.1;
/// Below this share a note says how much is not.
const MOSTLY_ON: f64 = 0.9;
/// A web this many times as thick as its base holds the base over its own width.
pub(super) const THICKER: f64 = 1.2;
/// Places that are looked at on the way from an edge inside a solid to its surface.
const BURIED: usize = 32;
/// Two edges are as near to each other's sheet if the difference is less than this share of the thickness.
const AS_NEAR: f64 = 0.01;
/// How far from the middle of the thicker of two sheets the thinner one begins to bend at their corner (mm): to the
/// side of the block, less what the block gives way ([`super::sheet_corners::GIVES`]). Nothing for two sheets of
/// the same thickness, which are joined at their middles as in one part, and all of it from [`THICKER`] on, evenly
/// in between so that there is no step.
pub(super) fn in_block(t: f64, other: f64) -> f64 {
    let (thin, thick) = (t.min(other), t.max(other));
    let share = ((thick / thin - 1.0) / (THICKER - 1.0)).clamp(0.0, 1.0);
    let give = super::sheet_corners::GIVES[0] * 0.5 * (thin + thick);
    share * (0.5 * thick - give).max(0.0)
}
/// Elements up to this many times the thickness of the web can do that. Larger ones would be held as
/// a whole, and the base would be up to a fifth too stiff.
const RESOLVES: f64 = 1.5;
/// The hats on a cross-section are this many elements apart, measured on nine posts: with 1 the result
/// changes more with the mesh.
const PITCH: f64 = 0.7;
/// Fewer elements than this across a cross-section get a note.
const LEAST_ACROSS: f64 = 3.0;
/// √(3/5) and the weights of the Gauss points of degree 5 on −1..1, for a length of 1.
const GAUSS: [(f64, f64); 3] = [
    (-0.774_596_669_241_483_4, 5.0 / 18.0),
    (0.0, 8.0 / 18.0),
    (0.774_596_669_241_483_4, 5.0 / 18.0),
];

/// Conditions that a joint holds, on the unknowns of some nodes.
struct Hold {
    /// Nodes of the equations (three unknowns each), those of side a first.
    nodes: Vec<usize>,
    /// How many are on side a.
    on_a: usize,
    /// For every condition its numbers for all unknowns.
    rows: Vec<Vec<f64>>,
    /// For every condition its stiffness.
    k: Vec<f64>,
    /// ∫ψ (mm or mm²).
    size: f64,
    /// The middle of the hat's share of the joint.
    at: Point,
    /// Its conditions have unknowns of their own in the equations, see [`SheetTie::divide`].
    apart: bool,
    /// For the edge of a sheet in a solid; and the elements of the sheet there with how much each turns along the edge per length.
    sunk: Option<Sunk>,
    sunk_on: BTreeMap<usize, f64>,
}

/// How far below the surface of a solid a sheet is held, see [`super::sunk`]: means under a hat.
#[derive(Clone, Copy, Default)]
struct Sunk {
    /// The length that bends and should not (mm).
    short: f64,
    /// Along the sheet, out of the solid; the normal of the sheet.
    up: Point,
    normal: Point,
    /// From the place where the sheet is held to the solid, where the joint pushes; and that times ζ, the distance from the middle
    /// of the sheet.
    arm: Point,
    arm_across: Point,
    /// The direction of the fourth condition.
    out: Point,
    thick: f64,
    soft: SheetSoftness,
}

/// One joint, ready for the equations.
pub(crate) struct SheetTie {
    holds: Vec<Hold>,
    /// Joined length (mm), of edges and beams.
    pub length: f64,
    /// Joined area (mm²), of faces.
    pub area: f64,
    /// Its middle.
    pub centre: Point,
    /// The shell elements at the joint.
    pub shells: BTreeSet<usize>,
    /// The elements of beams at the joint.
    pub rods: BTreeSet<usize>,
    /// The nodes of solids at the joint.
    pub solids: BTreeSet<usize>,
    /// Places along it, and how far from them the stress in a solid is not right (mm).
    pub points: Vec<Point>,
    /// See `points`.
    pub reach: f64,
    /// Whether it slides: the first condition of every hat is then the push between the sides.
    sliding: bool,
    /// Whether it joins faces.
    on_faces: bool,
    /// The area that the pull of a sliding joint is a mean over (mm²): a strip as long as the thinner
    /// sheet is thick, and half as wide.
    spread: f64,
    /// The edges of sheets that it holds: (element, its edge).
    pub edges: Vec<(usize, usize)>,
    /// Those of them that end on another sheet: of two edges on each other only one side.
    pub ending: Vec<(usize, usize)>,
    /// Elements of a sheet inside the solid that it is joined to.
    pub buried: BTreeSet<usize>,
    /// Whether both sides are edges, as at a corner.
    pub corner: bool,
    /// The elements at those edges that hold the other sheet over their own thickness.
    pub wide: BTreeSet<usize>,
    /// Plain-English notes.
    pub notes: Vec<String>,
}

/// Where a sheet is held by a solid.
struct Hole {
    /// The middle of the sheet there, and its normal.
    at: Point,
    normal: Point,
    /// Where on the sheet that is if it is not its edge.
    foot: Option<Foot>,
    /// How far it is below the surface, if the edge is inside the solid.
    short: f64,
    /// Along the sheet, out of the solid.
    up: Point,
}

/// A side of a joint.
enum Side {
    /// Elements of shells.
    Sheets(Vec<usize>),
    /// (element of a shell, its edge)
    Edges(Vec<(usize, usize)>),
    /// Triangles of solids (corners).
    Solid(Vec<[usize; 3]>),
    /// Elements of beams.
    Beams(Vec<usize>),
    /// Nodes at the ends of beams.
    Ends(Vec<(BeamPointId, usize)>),
}

/// Surfaces that places are looked for on: the middles of shell elements, or faces of solids.
struct Ground {
    patches: Patches,
    /// For shells the element of every patch.
    elements: Vec<usize>,
    /// For solids the corners of every patch.
    corners: Vec<[usize; 3]>,
    /// How far the mesh can be from the real surface, for every patch.
    room: Vec<f64>,
    /// The last patches: the pads below corners.
    pads: Vec<Pad>,
}

/// A triangle of the pad below a corner; see "Below a corner" in the module notes.
struct Pad {
    /// Which edge of the element is at the fold.
    edge: usize,
    /// Where its corners are along that edge, 0 to 1, and across the pad from its middle (mm), from the
    /// sheet with the lower number to the other one.
    along: [f64; 3],
    across: [f64; 3],
    /// The name of its hats: the two sheets it is below.
    name: usize,
    /// Half the width of the whole pad, and the thickness of the thinner of the two sheets at the corner (mm).
    half: f64,
    thin: f64,
    /// Whether the sheet goes on over the other part beside the pad, for one thickness: 0 to 1.
    goes_on: f64,
}

impl Ground {
    fn pad(&self, patch: usize) -> Option<&Pad> {
        let first = self.patches.list.len() - self.pads.len();
        self.pads.get(patch.checked_sub(first)?)
    }

    /// The numbers of the pads that lie on another patch of the same sheet, or on an earlier pad.
    fn pads_on(&self, grid: Option<&Grid>, patch: usize) -> Vec<usize> {
        let first = self.patches.list.len() - self.pads.len();
        let own = &self.patches.list[patch];
        let Some((grid, n)) = grid.zip(flat_normal(own)) else {
            return Vec::new();
        };
        let mut on = grid.near(grown(&own.at, 0.0));
        on.retain(|i| {
            let pad = &self.patches.list[first + i];
            // In one plane: parallel sheets are farther apart than this.
            let level = (0..3).all(|k| {
                let d = sub(pad.at[k], own.at[0]);
                dot(d, n).abs() < 0.2 * side(pad).min(side(own))
            });
            let same = flat_normal(pad).is_some_and(|m| dot(m, n).abs() > 0.95);
            // A pad only leaves out the ones before it.
            (patch < first || first + i < patch) && level && same
        });
        on.into_iter().map(|i| first + i).collect()
    }

    fn pad_grid(&self) -> Option<Grid> {
        let first = self.patches.list.len() - self.pads.len();
        let boxes: Vec<(Point, Point)> = (self.patches.list[first..].iter())
            .map(|p| grown(&p.at, 0.0))
            .collect();
        (!boxes.is_empty()).then(|| Grid::new(&boxes, 0.0))
    }
}

/// What is left of the convex `poly` without the triangle `less`, in convex pieces.
fn without(poly: Vec<[f64; 2]>, mut less: [[f64; 2]; 3]) -> Vec<Vec<[f64; 2]>> {
    let area = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    if area(less[0], less[1], less[2]) < 0.0 {
        less.reverse();
    }
    let part = |poly: &[[f64; 2]], f: &dyn Fn([f64; 2]) -> f64| -> Vec<[f64; 2]> {
        let mut out = Vec::with_capacity(poly.len() + 1);
        for (i, p) in poly.iter().enumerate() {
            let q = poly[(i + 1) % poly.len()];
            let (a, b) = (f(*p), f(q));
            if a >= 0.0 {
                out.push(*p);
            }
            if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
                let s = a / (a - b);
                out.push([p[0] + s * (q[0] - p[0]), p[1] + s * (q[1] - p[1])]);
            }
        }
        out
    };
    let mut out = Vec::new();
    let mut rest = poly.clone();
    for k in 0..3 {
        let (a, b) = (less[k], less[(k + 1) % 3]);
        out.push(part(&rest, &|p| -area(a, b, p)));
        rest = part(&rest, &|p| area(a, b, p));
        if rest.len() < 3 {
            // They do not meet: it stays in one piece.
            return vec![poly];
        }
    }
    out.retain(|p| p.len() > 2);
    out
}

impl Pad {
    /// The hats at the place `rs` of the pad of element `e`, those of an edge on elements with sides of
    /// `other`; and how far across the pad the place is.
    fn hats(&self, e: usize, rs: [f64; 2], maker: &Maker, other: f64) -> (Vec<(Hat, f64)>, f64) {
        let nodes = maker.mesh().shells.tris[e];
        let ends = [nodes[self.edge], nodes[(self.edge + 1) % 3]];
        let parts = parts(maker.edge_length(e, self.edge), other, MANY, SPAN);
        let t = between(&self.along, rs).clamp(0.0, 1.0);
        // Kinds of their own, beside those of the elements.
        let kind = PADS + 2 * self.name;
        let hats = on_line(ends, 3 * e + self.edge, parts, t)
            .map(|([own, id, sub], hat)| ([kind + own, id, sub], hat));
        (hats.to_vec(), between(&self.across, rs))
    }
}

/// The movement of a place that is joined stiffly to the place of `m`.
fn carried(mut m: Motion, to: Point) -> Motion {
    let r = sub(to, m.at);
    for c in 0..3 {
        let (i, j) = ((c + 1) % 3, (c + 2) % 3);
        for (k, v) in m.moves[c].iter_mut().enumerate() {
            *v += m.turns[i][k] * r[j] - m.turns[j][k] * r[i];
        }
    }
    m.at = to;
    m
}

/// Sums conditions by the hats of the corners.
#[derive(Default)]
struct Gather {
    hats: BTreeMap<Hat, Sum>,
}

/// Which hat: its kind, the node or element it belongs to, and its number in that element.
type Hat = [usize; 3];
/// Kinds of hats from this number on are those of pads.
const PADS: usize = 2;
/// 1/(1 − ν²) for ν = 0.3, which makes Young's modulus that of a slice that cannot get wider.
const PLANE: f64 = 1.1;
/// A strip narrower than this share of its pad gets a note.
const NARROW: f64 = 0.75;
/// Where one sheet is this many times as thick as the next, with a step between them, a joint of the thinner
/// one gets a note.
const STEP: f64 = 1.3;
/// More than the faces of any shell.
const NAMES: usize = 1 << 28;

/// What is summed up for one hat.
#[derive(Default)]
struct Sum {
    /// ∫ψ.
    size: f64,
    /// ∫ψ x.
    place: Point,
    /// Per condition the numbers for the unknowns of side a and side b.
    conditions: Vec<[Numbers; 2]>,
    /// For a pad: ∫ψ s and ∫ψ s² of the distance s from its middle, ∫ψ h of the size h of the
    /// elements below it, and ∫ψ of [`Pad::goes_on`].
    across: [f64; 4],
    /// Half the width of the whole pad, and [`Pad::thin`].
    half: f64,
    thin: f64,
    /// How many conditions of a pad hold means; the others hold first moments.
    held: usize,
    /// For the edge of a sheet in a solid: ∫ψ of the lengths and directions, and [`Hold::sunk_on`].
    sunk: Option<Sunk>,
    sunk_on: BTreeMap<usize, f64>,
    /// And ∫ψ over the part of the edge that the solid does not hold.
    beside: f64,
}

impl Sum {
    /// Half the width of the strip of a pad that is on the other part.
    fn half_on(&self) -> f64 {
        (3.0 * self.across[1] / self.size).sqrt()
    }

    /// Whether a good part of the pad is not on the other part, and its sheet not beside it.
    fn is_narrow(&self) -> bool {
        self.half_on() < NARROW * self.half && self.across[3] < 0.5 * self.size
    }

    /// The stiffness of a condition of a pad, against its mean movement or its turn. `u`: the stiffness of
    /// the joint per area; `e_solid`: Young's modulus of a solid below it. See "The give below a
    /// pad" in the module notes.
    fn pad_stiffness(&self, mean: bool, u: f64, e_solid: Option<f64>) -> f64 {
        let (whole, a) = (self.size, self.half_on());
        if a.is_nan() || a <= 1e-9 * self.half {
            return 0.0;
        }
        let h = self.across[2] / whole;
        let share = 1.0 - (2.0 * a / self.thin).min(1.0) * self.across[3] / whole;
        let give = e_solid.map_or(0.0, |e| share / (std::f64::consts::PI * PLANE * e));
        // The length below the hat is ∫ψ/2a. The condition is g = δ ∫ψ or g = θ ∫ψ s², and its energy
        // ½ k g² should be ½ K δ² or ½ K θ² per length.
        if mean {
            let soft = give * 2.0 * (1.0 + (h / a).powi(2)).sqrt().ln();
            1.0 / (whole / u + 2.0 * a * whole * soft)
        } else {
            let second = self.across[1];
            let soft = give * 4.0 * h * h / (a * a * (a * a + h * h));
            1.0 / (second / u + 2.0 * a * second * second / whole * soft)
        }
    }

    /// Takes the first moments of the opening of a pad, about the middle of the
    /// strip that is on the other part.
    fn centre(&mut self) {
        let middle = self.across[0] / self.size;
        self.across[1] = (self.across[1] - middle * self.across[0]).max(0.0);
        self.across[0] = 0.0;
        let (means, moments) = self.conditions.split_at_mut(self.held);
        for (to, from) in moments.iter_mut().zip(means) {
            for (to, from) in to.iter_mut().zip(from) {
                for (n, v) in from {
                    let to = to.entry(*n).or_default();
                    *to = add_scaled(*to, -middle, *v);
                }
            }
        }
    }
}

/// A beam or a pad whose elements are this many times as long as those of the other side gets more hats
/// than its nodes, one for every [`SPAN`] elements. A condition is a full matrix of all nodes below its
/// hat, so its size must not grow with a finer other side.
const MANY: f64 = 8.0;
const SPAN: f64 = 4.0;
/// The same for the edge of a sheet on another sheet or a solid, whose elements between two hats can move away from
/// it: with one hat for elements of 40 mm on others of 8 mm a wall on a held plate gave way by 15 % too much on a sheet
/// and 45 % on a solid. With one for every two elements that is 5 and 2 %; with one for each it is up to 7 %
/// too stiff.
const FINER: f64 = 2.0;
/// The same for faces, where the number of nodes grows with the square.
const MANY_ON_FACES: f64 = 3.0;
const SPAN_ON_FACES: f64 = 2.0;
/// No condition may have more nodes (with their turning nodes) than this. With the rules above none has
/// a third of it.
const MOST_NODES: usize = 1000;
/// How many hats of a joint of faces stay full matrices, each way (see [`SheetTie::divide`]).
const KEPT: usize = 3;
/// Up to this many hats all of them do.
const LEAST_HATS: usize = 100;
/// The mean turn below a beam is held by the hats if they have this share of the section's own
/// resistance against every turn.
const TURNS_BY_HATS: f64 = 0.5;
/// Where they do not, it is taken from this many elements.
const SAMPLE: usize = 24;

/// Elements of a sheet are equally near to a beam if the distances differ by less than this share of their size.
const SAME: f64 = 1e-11;

fn parts(own: f64, other: f64, many: f64, span: f64) -> usize {
    if own > many * other && other > 0.0 {
        (own / (span * other)).ceil() as usize
    } else {
        1
    }
}

/// The mean side of the triangle between the corners of a patch.
fn side(p: &Patch) -> f64 {
    let [a, b, c] = [p.at[0], p.at[1], p.at[2]];
    (norm(sub(a, b)) + norm(sub(b, c)) + norm(sub(c, a))) / 3.0
}

/// The two hats at the share t of an element between two nodes that is divided into `parts`.
fn on_line(ends: [usize; 2], element: usize, parts: usize, t: f64) -> [(Hat, f64); 2] {
    let x = t * parts as f64;
    let i = (x.floor() as usize).min(parts - 1);
    let part = x - i as f64;
    let name = |i: usize| match i {
        0 => [0, ends[0], 0],
        i if i == parts => [0, ends[1], 0],
        i => [1, element, i],
    };
    [(name(i), 1.0 - part), (name(i + 1), part)]
}

/// The three hats at (r, s) of a triangle that is divided into `parts`² smaller ones.
fn on_face(corners: [usize; 3], element: usize, parts: usize, [r, s]: [f64; 2]) -> [(Hat, f64); 3] {
    if parts == 1 {
        let hats = [1.0 - r - s, r, s];
        return std::array::from_fn(|k| ([0, corners[k], 0], hats[k]));
    }
    let n = parts as f64;
    let (a, b) = ((r * n).clamp(0.0, n), (s * n).clamp(0.0, n));
    let (i, j) = (a.floor(), b.floor());
    let (u, v) = (a - i, b - j);
    let name = |i: f64, j: f64| [1, element, i as usize * (parts + 2) + j as usize];
    if u + v <= 1.0 {
        [
            (name(i, j), 1.0 - u - v),
            (name(i + 1.0, j), u),
            (name(i, j + 1.0), v),
        ]
    } else {
        [
            (name(i + 1.0, j + 1.0), u + v - 1.0),
            (name(i + 1.0, j), 1.0 - v),
            (name(i, j + 1.0), 1.0 - u),
        ]
    }
}

/// The least share of the resistance `whole` against a turn that `part` has, over all axes: the smallest λ
/// with part x = λ whole x.
fn least_share(part: &[[f64; 3]; 3], whole: &[[f64; 3]; 3]) -> f64 {
    // whole = L Lᵀ, then the eigenvalues of L⁻¹ part L⁻ᵀ.
    let mut l = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..=i {
            let left = whole[i][j] - (0..j).map(|k| l[i][k] * l[j][k]).sum::<f64>();
            if i == j {
                if left.is_nan() || left <= 0.0 {
                    return 0.0;
                }
                l[i][i] = left.sqrt();
            } else {
                l[i][j] = left / l[j][j];
            }
        }
    }
    let solve = |b: Point| -> Point {
        let x = b[0] / l[0][0];
        let y = (b[1] - l[1][0] * x) / l[1][1];
        [x, y, (b[2] - l[2][0] * x - l[2][1] * y) / l[2][2]]
    };
    let half = [0, 1, 2].map(|c| solve([part[0][c], part[1][c], part[2][c]]));
    let a = [0, 1, 2].map(|r| solve([half[0][r], half[1][r], half[2][r]]));
    principal_stresses(&[a[0][0], a[1][1], a[2][2], a[0][1], a[1][2], a[0][2]])[2]
}

/// Σ w (r² − r rᵀ): the resistance of places with weights against turns about their middle.
fn turning(places: impl Iterator<Item = (f64, Point)>) -> [[f64; 3]; 3] {
    let mut j = [[0.0; 3]; 3];
    for (w, r) in places {
        for a in 0..3 {
            for b in 0..3 {
                let one = if a == b { dot(r, r) } else { 0.0 };
                j[a][b] += w * (one - r[a] * r[b]);
            }
        }
    }
    j
}

/// For every node of the equations the numbers for its three unknowns.
type Numbers = HashMap<usize, Point>;

impl Gather {
    /// Adds `weight` times a condition: per side its numbers for the nodes of an element.
    fn add(&mut self, hat: Hat, condition: usize, weight: f64, sides: [(&[usize], &[f64]); 2]) {
        let hat = self.hats.entry(hat).or_default();
        while hat.conditions.len() <= condition {
            hat.conditions.push(Default::default());
        }
        for (to, (nodes, row)) in hat.conditions[condition].iter_mut().zip(sides) {
            for (n, v) in nodes.iter().zip(row.chunks(3)) {
                let at = to.entry(*n).or_default();
                (0..3).for_each(|k| at[k] += weight * v[k]);
            }
        }
    }

    fn weigh(&mut self, hat: Hat, weight: f64, at: Point) {
        let hat = self.hats.entry(hat).or_default();
        hat.size += weight;
        hat.place = add_scaled(hat.place, weight, at);
    }

    /// What the edge of a sheet in a solid needs besides [`Gather::weigh`].
    fn weigh_sunk(&mut self, hat: Hat, weight: f64, (element, bend): (usize, f64), s: &Sunk) {
        let hat = self.hats.entry(hat).or_default();
        hat.sunk_on.insert(element, bend);
        let to = &mut hat.sunk;
        let old = to.unwrap_or_default();
        *to = Some(Sunk {
            short: old.short + weight * s.short,
            up: add_scaled(old.up, weight, s.up),
            normal: add_scaled(old.normal, weight, s.normal),
            arm: add_scaled(old.arm, weight, s.arm),
            arm_across: add_scaled(old.arm_across, weight, s.arm_across),
            out: add_scaled(old.out, weight, s.out),
            ..*s
        });
    }

    /// A part of the edge of a sheet that the solid does not hold.
    fn beside(&mut self, hat: Hat, weight: f64) {
        self.hats.entry(hat).or_default().beside += weight;
    }

    /// What a pad needs besides [`Gather::weigh`].
    fn weigh_pad(&mut self, hat: Hat, weight: f64, [s, h]: [f64; 2], pad: &Pad, held: usize) {
        let hat = self.hats.entry(hat).or_default();
        for (to, v) in hat.across.iter_mut().zip([s, s * s, h, pad.goes_on]) {
            *to += weight * v;
        }
        (hat.half, hat.thin, hat.held) = (pad.half, pad.thin, held);
    }

    /// The conditions, each with the stiffness that `k` gives for its hat's ∫ψ.
    fn holds(self, k: impl Fn(usize, f64) -> f64) -> Vec<Hold> {
        self.holds_by(|_, i, sum| k(i, sum.size))
    }

    /// The same with the hat and its sums.
    fn holds_by(self, k: impl Fn(&Hat, usize, &Sum) -> f64) -> Vec<Hold> {
        let mut out = Vec::new();
        for (name, hat) in self.hats {
            let whole = hat.size;
            if whole <= 0.0 {
                continue;
            }
            let stiff: Vec<f64> = (0..hat.conditions.len())
                .map(|i| k(&name, i, &hat))
                .collect();
            // Those that nothing was added to hold nothing.
            let (conditions, stiff): (Vec<_>, Vec<f64>) = (hat.conditions.into_iter().zip(stiff))
                .filter(|(c, _)| c.iter().any(|side| !side.is_empty()))
                .unzip();
            let all = |side: usize| -> BTreeSet<usize> {
                (conditions.iter())
                    .flat_map(|c| c[side].keys().copied())
                    .collect()
            };
            let (a, b) = (all(0), all(1));
            let nodes: Vec<usize> = a.iter().chain(&b).copied().collect();
            let rows: Vec<Vec<f64>> = (conditions.iter())
                .map(|c| {
                    let row = |side: &Numbers, nodes: &BTreeSet<usize>| -> Vec<f64> {
                        (nodes.iter())
                            .flat_map(|n| side.get(n).copied().unwrap_or_default())
                            .collect()
                    };
                    [row(&c[0], &a), row(&c[1], &b)].concat()
                })
                .collect();
            out.push(Hold {
                nodes,
                on_a: a.len(),
                rows,
                k: stiff,
                size: whole,
                at: hat.place.map(|v| v / whole),
                apart: false,
                sunk: hat.sunk.map(|s| {
                    let mean = |p: Point| p.map(|v| v / whole);
                    Sunk {
                        short: s.short / whole,
                        up: s.up.map(|v| v / (whole + hat.beside)),
                        normal: mean(s.normal),
                        arm: mean(s.arm),
                        arm_across: mean(s.arm_across),
                        out: mean(s.out),
                        ..s
                    }
                }),
                sunk_on: hat.sunk_on,
            });
        }
        out
    }
}

/// Σ a b with about twice the digits: the rounding of every product and sum is added up too (T. Ogita,
/// S. M. Rump, S. Oishi, "Accurate sum and dot product", SIAM J. Sci. Comput. 26, 2005, algorithm
/// Dot2; from memory, to be checked, and tested below). A joint is so stiff that the last digit of a
/// movement would be a force that shows.
fn sum_of_products(terms: &[(f64, f64)]) -> f64 {
    let (mut sum, mut rest) = (0.0_f64, 0.0_f64);
    for (a, b) in terms {
        let p = a * b;
        rest += a.mul_add(*b, -p);
        let next = sum + p;
        let part = next - sum;
        rest += (sum - (next - part)) + (p - part);
        sum = next;
    }
    sum + rest
}

/// The row of `direction` · (u + θ × arm).
fn along(m: &Motion, direction: Point, arm: Point) -> Vec<f64> {
    // d · (θ × r) = θ · (r × d)
    let turn = cross(arm, direction);
    (0..m.moves[0].len())
        .map(|i| {
            (0..3)
                .map(|c| direction[c] * m.moves[c][i] + turn[c] * m.turns[c][i])
                .sum()
        })
        .collect()
}

/// The row of `direction` · θ.
fn about(m: &Motion, direction: Point) -> Vec<f64> {
    (0..m.turns[0].len())
        .map(|i| (0..3).map(|c| direction[c] * m.turns[c][i]).sum())
        .collect()
}

fn less(mut row: Vec<f64>) -> Vec<f64> {
    row.iter_mut().for_each(|v| *v = -*v);
    row
}

/// The stretches of 0..1 over which `state` does not change, where it is something: found by halving
/// until the change lies in 1e-10. `state` is looked at in `looks` places first.
fn stretches<S: Copy + PartialEq>(
    looks: usize,
    mut state: impl FnMut(f64) -> Option<S>,
) -> Vec<(f64, f64, S)> {
    let mut out: Vec<(f64, f64, S)> = Vec::new();
    let mut take = |a: f64, b: f64, s: Option<S>| {
        let Some(s) = s else { return };
        match out
            .last_mut()
            .filter(|l| l.2 == s && (l.1 - a).abs() < 1e-9)
        {
            Some(last) => last.1 = b,
            None => out.push((a, b, s)),
        }
    };
    // Places a little inside, so that the ends do not lie on the borders of other elements.
    let place = |i: usize| (i as f64 / looks as f64).clamp(1e-7, 1.0 - 1e-7);
    let mut open: Vec<(f64, Option<S>, f64, Option<S>)> = Vec::new();
    let states: Vec<Option<S>> = (0..=looks).map(|i| state(place(i))).collect();
    for i in 0..looks {
        open.push((place(i), states[i], place(i + 1), states[i + 1]));
        while let Some((a, sa, b, sb)) = open.pop() {
            if sa == sb {
                take(a, b, sa);
                continue;
            }
            let m = 0.5 * (a + b);
            if b - a < 1e-10 {
                take(a, m, sa);
                take(m, b, sb);
                continue;
            }
            let sm = state(m);
            open.push((m, sm, b, sb));
            open.push((a, sa, m, sm));
        }
    }
    out.retain(|(a, b, _)| b - a > 1e-8);
    if let Some(first) = out.first_mut().filter(|s| s.0 <= 1e-7) {
        first.0 = 0.0;
    }
    if let Some(last) = out.last_mut().filter(|s| s.1 >= 1.0 - 1e-7) {
        last.1 = 1.0;
    }
    out
}

/// Gauss points in a stretch: the place and the weight.
fn points((a, b): (f64, f64)) -> impl Iterator<Item = (f64, f64)> {
    (GAUSS.into_iter()).map(move |(x, w)| (0.5 * (a + b) + 0.5 * (b - a) * x, w * (b - a)))
}

/// (r, s) at the share `t` of an edge of a triangle, and how it changes with t.
fn on_edge(edge: usize, t: f64) -> ([f64; 2], [f64; 2]) {
    match edge {
        0 => ([t, 0.0], [1.0, 0.0]),
        1 => ([1.0 - t, t], [-1.0, 1.0]),
        _ => ([0.0, 1.0 - t], [0.0, -1.0]),
    }
}

/// Points spread over the material of a cross-section, (y, z), with their area. They are not much
/// farther apart than `step`, the size of the elements: a force on a few points would move a finer
/// mesh more and more.
fn section_points(shape: &SectionShape, step: f64) -> Vec<([f64; 2], f64)> {
    use SectionShape::*;
    // Rectangles by their middle and sides, about the centre of the bounding box.
    let mut parts: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut out = Vec::new();
    match *shape {
        RoundBar { diameter } => ring(0.0, diameter / 2.0, step, &mut out),
        RoundTube { diameter, wall } => {
            ring(diameter / 2.0 - wall, diameter / 2.0, step, &mut out);
        }
        Rectangle { height, width } => parts.push(([0.0; 2], [height, width])),
        RectangularTube {
            height,
            width,
            wall,
        } => {
            for s in [-0.5, 0.5] {
                parts.push(([s * (height - wall), 0.0], [wall, width]));
                parts.push(([0.0, s * (width - wall)], [height - 2.0 * wall, wall]));
            }
        }
        ISection {
            height,
            width,
            web,
            flange,
        } => {
            parts.push(([0.0; 2], [height - 2.0 * flange, web]));
            for s in [-0.5, 0.5] {
                parts.push(([s * (height - flange), 0.0], [flange, width]));
            }
        }
        Channel {
            height,
            width,
            web,
            flange,
        } => {
            parts.push(([0.0, 0.5 * (web - width)], [height - 2.0 * flange, web]));
            for s in [-0.5, 0.5] {
                parts.push(([s * (height - flange), 0.0], [flange, width]));
            }
        }
        Angle {
            height,
            width,
            thickness,
        } => {
            parts.push(([0.0, 0.5 * (thickness - width)], [height, thickness]));
            let rest = width - thickness;
            parts.push((
                [0.5 * (thickness - height), 0.5 * thickness],
                [thickness, rest],
            ));
        }
        TSection {
            height,
            width,
            web,
            flange,
        } => {
            parts.push(([0.5 * (height - flange), 0.0], [flange, width]));
            parts.push(([-0.5 * flange, 0.0], [height - flange, web]));
        }
    }
    for (middle, sides) in parts {
        // Two Gauss points each way in every piece.
        let long = step.min(sides[0].max(sides[1]) / 6.0);
        let count = sides.map(|s| pieces(s, long));
        let at = |k: usize, i: usize| -> [f64; 2] {
            let l = sides[k] / count[k] as f64;
            let c = middle[k] - 0.5 * sides[k] + (i as f64 + 0.5) * l;
            let g = 0.5 * l * 0.577_350_269_189_625_8;
            [c - g, c + g]
        };
        let area = sides[0] * sides[1] / (4 * count[0] * count[1]) as f64;
        for i in 0..count[0] {
            for j in 0..count[1] {
                for y in at(0, i) {
                    for z in at(1, j) {
                        out.push(([y, z], area));
                    }
                }
            }
        }
    }
    // About the centre of the area, where the beam's line goes.
    let whole: f64 = out.iter().map(|p| p.1).sum();
    let centre: [f64; 2] =
        std::array::from_fn(|k| out.iter().map(|p| p.0[k] * p.1).sum::<f64>() / whole);
    for p in &mut out {
        (0..2).for_each(|k| p.0[k] -= centre[k]);
    }
    out
}

/// How many pieces of a length `step` a side has; not more than a mesh would use.
fn pieces(side: f64, step: f64) -> usize {
    ((side / step).ceil() as usize).clamp(1, 64)
}

/// Points of a ring: rings with three radii each (Gauss points of r dr), at even angles.
fn ring(inner: f64, outer: f64, step: f64, out: &mut Vec<([f64; 2], f64)>) {
    let angles = 4 * pieces(outer * std::f64::consts::FRAC_PI_2, step.min(outer / 4.0));
    let rings = pieces(outer - inner, step);
    let radius = |i: usize| inner + (outer - inner) * i as f64 / rings as f64;
    for i in 0..rings {
        let (a, b) = (radius(i).powi(2), radius(i + 1).powi(2));
        for (x, w) in GAUSS {
            // Even in r²: the area between is π d(r²).
            let r = (0.5 * (a + b) + 0.5 * (b - a) * x).sqrt();
            for k in 0..angles {
                let (s, c) = (std::f64::consts::TAU * k as f64 / angles as f64).sin_cos();
                let area = std::f64::consts::PI * (b - a) * w / angles as f64;
                out.push(([r * c, r * s], area));
            }
        }
    }
}

impl SheetTie {
    /// Decides which hats get unknowns of their own ([`Opening`]) instead of a full matrix of the nodes
    /// below them. Without that a joint of two faces needs about seven times the memory, because the hats
    /// lie over each other in two directions; along a line they do no harm.
    ///
    /// The equations need the rest to be held without those unknowns. So a few hats, spread over
    /// every two pieces that the joint connects, stay as they were: up to [`KEPT`] each way. `of`: the
    /// piece of every node of the equations; `follows`: whether a node follows a rigid remote load.
    pub fn divide(&mut self, of: &[usize], follows: impl Fn(usize) -> bool) {
        if !self.on_faces || self.holds.len() <= LEAST_HATS {
            return;
        }
        // By the pieces they are on.
        let mut groups: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
        for (i, h) in self.holds.iter().enumerate() {
            let mut on: Vec<usize> = h.nodes.iter().map(|n| of[*n]).collect();
            on.sort_unstable();
            on.dedup();
            groups.entry(on).or_default().push(i);
        }
        for list in groups.into_values() {
            let places: Vec<Point> = list.iter().map(|i| self.holds[*i].at).collect();
            let Some((lo, hi)) = simplesim_core::run::bounds_of(&places) else {
                continue;
            };
            // The one nearest to the middle of every cell of the box round them.
            let mut kept: BTreeMap<[usize; 3], (f64, usize)> = BTreeMap::new();
            for (i, x) in list.iter().zip(&places) {
                let mut far = 0.0;
                let cell = [0, 1, 2].map(|k| {
                    let share = (x[k] - lo[k]) / (hi[k] - lo[k]).max(1e-9) * KEPT as f64;
                    let c = (share as usize).min(KEPT - 1);
                    far += (share - c as f64 - 0.5).powi(2);
                    c
                });
                let best = kept.entry(cell).or_insert((far, *i));
                if far < best.0 {
                    *best = (far, *i);
                }
            }
            let kept: BTreeSet<usize> = kept.into_values().map(|x| x.1).collect();
            for i in list {
                let h = &mut self.holds[i];
                h.apart = !kept.contains(&i) && !h.nodes.iter().any(|n| follows(*n));
            }
        }
    }

    /// The hats with unknowns of their own.
    pub fn openings(&self) -> impl Iterator<Item = Opening<'_>> {
        (self.holds.iter().filter(|h| h.apart)).map(|h| Opening {
            nodes: h.nodes.clone(),
            rows: &h.rows,
            k: &h.k,
            at: h.at,
        })
    }

    /// The nodes of every matrix that [`SheetTie::matrices`] gives.
    pub fn groups(&self) -> impl Iterator<Item = Vec<usize>> + '_ {
        (self.holds.iter().filter(|h| !h.apart)).map(|h| h.nodes.clone())
    }

    /// Hands `each` the matrices to add to K, without those of [`SheetTie::openings`].
    pub fn matrices(&self, each: TakeMatrix) -> Result<(), SolveError> {
        for h in self.holds.iter().filter(|h| !h.apart) {
            let n = 3 * h.nodes.len();
            let mut k = vec![0.0; n * n];
            for (row, stiff) in h.rows.iter().zip(&h.k) {
                for (i, a) in row.iter().enumerate().filter(|(_, a)| **a != 0.0) {
                    for (j, b) in row.iter().enumerate() {
                        k[i * n + j] += stiff * (a * b);
                    }
                }
            }
            each(&h.nodes, &k)?;
        }
        Ok(())
    }

    /// The pairs of pieces that the joint connects; `of`: the piece of every node of the equations.
    pub fn pieces(&self, of: &[usize]) -> BTreeSet<(usize, usize)> {
        let mut out = BTreeSet::new();
        for h in &self.holds {
            let (a, b) = h.nodes.split_at(h.on_a);
            for (a, b) in a
                .iter()
                .flat_map(|a| b.iter().map(move |b| (of[*a], of[*b])))
            {
                out.insert((a.min(b), a.max(b)));
            }
        }
        out
    }

    /// Adds what the joint needs at the nodes, K u, to `to`, for the movements `u` + `below`. Gives
    /// the force on side a and its moment about the centre.
    ///
    /// The rigid movement of one node is taken off first, as in [`Thin::state`]: it needs no force, and
    /// its rounding would.
    pub fn forces(&self, thin: &Thin, u: &[f64], below: &[f64], to: &mut [f64]) -> (Point, Point) {
        let turning = thin.points.len();
        let place = |n: usize| match n.checked_sub(turning) {
            Some(i) => thin.points[thin.turning[i]],
            None => thin.points[n],
        };
        let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
        for (h, loads) in self.holds.iter().zip(self.loads(thin, u, below)) {
            for (row, load) in h.rows.iter().zip(loads) {
                for (i, (n, r)) in h.nodes.iter().zip(row.chunks(3)).enumerate() {
                    let f: Point = std::array::from_fn(|k| load * r[k]);
                    (0..3).for_each(|k| to[3 * n + k] += f[k]);
                    if i >= h.on_a {
                        continue;
                    }
                    // On the side: the other way.
                    if *n >= turning {
                        moment = sub(moment, f);
                    } else {
                        force = sub(force, f);
                        moment = sub(moment, cross(sub(place(*n), self.centre), f));
                    }
                }
            }
        }
        (force, moment)
    }

    /// Adds what the conditions of this joint know of sheets that go only a little way into a solid, by the smooth sheet; see
    /// [`super::sunk`]. `loads`: see [`SheetTie::loads`]; `region`: for every element the first one of its smooth sheet. A hat on
    /// several of these is left out: they cross or fold there, and each stops the other one from bending.
    pub fn add_strips(
        &self,
        mesh: &FeMesh,
        loads: &[Vec<f64>],
        region: &[usize],
        sheets: &mut BTreeMap<usize, SunkEdge>,
    ) {
        let on = |p: &simplesim_core::run::MeshPart| {
            (self.solids.first()).is_some_and(|n| p.nodes.contains(n))
        };
        let solid = mesh.parts.iter().position(on);
        for (h, l) in self.holds.iter().zip(loads) {
            let mut sheet = h.sunk_on.keys().filter_map(|e| region.get(*e));
            let sheet = (sheet.next()).filter(|first| sheet.all(|r| r == *first));
            let (Some(s), Some(sheet), &[x, y, z, turn, _]) = (h.sunk, sheet, &l[..]) else {
                continue;
            };
            // Per length: the force on the sheet, and its moment about the place where that is held.
            let force = [x, y, z].map(|v| v * s.thick);
            let couple = cross(s.arm_across, s.out.map(|v| v * turn * s.thick));
            let about = cross(s.normal, s.up);
            let edge = sheets.entry(*sheet).or_default();
            edge.strips.push(Strip {
                at: h.at,
                up: s.up,
                long: h.size / s.thick,
                short: s.short,
                moment: -dot(about, add_scaled(cross(s.arm, force), 1.0, couple)),
                shear: dot(about, cross(s.up, force)),
                pull: dot(force, s.up),
                slide: dot(force, about),
                solid,
                on: h.sunk_on.clone(),
            });
            // The arm is square to the surface.
            let upright = dot(s.arm, s.up) / norm(s.arm).max(f64::MIN_POSITIVE);
            edge.leans |= s.short > 0.0 && upright < super::sunk::LEANS;
            edge.soft = s.soft;
        }
    }

    /// What every condition carries, K g: per hat and condition. For ⟦u⟧ that is the force per length or
    /// area that the joint passes on there.
    pub fn loads(&self, thin: &Thin, u: &[f64], below: &[f64]) -> Vec<Vec<f64>> {
        let turning = thin.points.len();
        let at = |v: &[f64], n: usize| match v.get(3 * n..3 * n + 3) {
            Some(v) => [v[0], v[1], v[2]],
            None => [0.0; 3],
        };
        let of = |h: &Hold| -> Vec<f64> {
            let Some(first) = h.nodes.iter().copied().find(|n| *n >= turning) else {
                return vec![0.0; h.rows.len()];
            };
            let from = thin.turning[first - turning];
            let turn = at(u, first);
            let state: Vec<Point> = (h.nodes.iter())
                .map(|&n| {
                    let m = if n >= turning { first } else { from };
                    let (x, y) = (at(u, n), at(u, m));
                    let (dx, dy) = (at(below, n), at(below, m));
                    std::array::from_fn(|k| {
                        let moved = [(x[k], 1.0), (y[k], -1.0), (dx[k], 1.0), (dy[k], -1.0)];
                        if n >= turning {
                            return sum_of_products(&moved);
                        }
                        // − θ × (p − q), with the places p and q in full.
                        let (p, q) = (thin.points[n], thin.points[from]);
                        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
                        let rigid = [
                            (-turn[i], p[j]),
                            (turn[i], q[j]),
                            (turn[j], p[i]),
                            (-turn[j], q[i]),
                        ];
                        sum_of_products(&[moved, rigid].concat())
                    })
                })
                .collect();
            (h.rows.iter().zip(&h.k))
                .map(|(row, stiff)| {
                    let open: f64 = (state.iter().zip(row.chunks(3)))
                        .map(|(v, r)| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
                        .sum();
                    stiff * open
                })
                .collect()
        };
        self.holds.iter().map(of).collect()
    }

    /// Where a sliding joint pulls on its sides: on more than the share `least` of its largest push,
    /// and more than `nothing` (MPa). `loads`: from [`SheetTie::loads`].
    ///
    /// Two sheets that touch pass on a force **along a line** at the border of their common area, and the
    /// hat there can have next to no area: the force over it is then any number (12 508 MPa where solids have
    /// 34). In reality it is spread over about half a thickness, which a sheet does not know. So the pull at
    /// a hat is the mean over the nearest hats that have the area [`SheetTie::spread`] together, force over
    /// area. The forces themselves are not changed.
    pub fn pulls(&self, loads: &[Vec<f64>], least: f64, nothing: f64) -> Option<JointPull> {
        if !self.sliding {
            return None;
        }
        let force = |i: usize| -loads[i].first().copied().unwrap_or(0.0) * self.holds[i].size;
        let reach = self.spread.sqrt().max(f64::MIN_POSITIVE);
        let places: Vec<(Point, Point)> = self.holds.iter().map(|h| (h.at, h.at)).collect();
        let grid = Grid::new(&places, reach);
        let all: f64 = self.holds.iter().map(|h| h.size).sum();
        let mean = |i: usize| -> f64 {
            let at = self.holds[i].at;
            let mut far = reach;
            loop {
                let mut near: Vec<(f64, usize)> = (grid.near(grown(&[at], far)).into_iter())
                    .map(|j| (norm(sub(self.holds[j].at, at)), j))
                    .filter(|(d, _)| *d <= far)
                    .collect();
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (mut sum, mut area) = (0.0, 0.0);
                for (_, j) in near {
                    (sum, area) = (sum + force(j), area + self.holds[j].size);
                    if area >= self.spread.min((1.0 - 1e-9) * all) {
                        return sum / area;
                    }
                }
                far *= 2.0;
                if !far.is_finite() {
                    return 0.0;
                }
            }
        };
        let pull: Vec<f64> = (0..self.holds.len().min(loads.len())).map(mean).collect();
        let largest = pull.iter().map(|v| v.abs()).fold(0.0, f64::max);
        let limit = (least * largest).max(nothing);
        let mut out: Option<JointPull> = None;
        for (h, &stress) in self.holds.iter().zip(&pull).filter(|(_, v)| **v > limit) {
            let to = out.get_or_insert(JointPull {
                area: 0.0,
                stress: 0.0,
                position: h.at,
            });
            to.area += h.size;
            if stress > to.stress {
                (to.stress, to.position) = (stress, h.at);
            }
        }
        out
    }

    /// For every condition its numbers for the rigid movements of the pieces it joins; see
    /// [`crate::rigid::Movements::condition`].
    pub fn conditions(&self) -> impl Iterator<Item = (&[usize], &[f64])> {
        (self.holds.iter()).flat_map(|h| h.rows.iter().map(|r| (h.nodes.as_slice(), r.as_slice())))
    }
}

impl Thin<'_> {
    /// The elements of shells on some faces (keys).
    fn elements_on(&self, faces: &[FaceId]) -> Vec<usize> {
        (self.mesh.shells.faces.iter())
            .filter(|f| faces.contains(&f.face))
            .flat_map(|f| f.elements.clone())
            .collect()
    }

    fn side(&self, project: &Project, joint: &Joint, t: &Target) -> Result<Side, SolveError> {
        let empty = || SolveError::EmptyTarget(joint.name.clone());
        let mesh = self.mesh;
        Ok(match t {
            Target::Faces { part, faces } => {
                let keys: Vec<FaceId> = (faces.iter())
                    .filter_map(|f| mesh.face_key(*part, *f))
                    .collect();
                if project.is_shell(*part) {
                    Side::Sheets(self.elements_on(&keys))
                } else {
                    let tris = keys.iter().filter_map(|k| mesh.face_tris.get(k));
                    Side::Solid(tris.flatten().copied().collect())
                }
            }
            Target::PartEdges { part, edges } => {
                let keys: Vec<_> = (edges.iter())
                    .filter_map(|e| mesh.edge_key(*part, *e))
                    .collect();
                let pieces = self.on_edges(&joint.name, &keys)?;
                Side::Edges(
                    pieces
                        .concat()
                        .into_iter()
                        .map(|(e, k, _)| (e, k))
                        .collect(),
                )
            }
            Target::Beams { frame, beams } => {
                Side::Beams(self.on_beams(*frame, beams, &joint.name)?.concat())
            }
            Target::BeamPoints { frame, points } => {
                let nodes = self.at_points(*frame, points, &joint.name)?;
                let ids: BTreeSet<BeamPointId> = points.iter().copied().collect();
                Side::Ends(ids.into_iter().zip(nodes).collect())
            }
            _ => return Err(empty()),
        })
    }

    /// The middles of elements of shells.
    fn sheets_as_ground(&self, elements: Vec<usize>) -> Ground {
        let mut out = Ground {
            patches: Patches::default(),
            elements: Vec::new(),
            pads: Vec::new(),
            corners: Vec::new(),
            room: Vec::new(),
        };
        let mut list = Vec::new();
        for e in elements {
            let middle = self.middle_of(e);
            let Some(patch) = middle.and_then(|m| Patch::new(&m.0)) else {
                continue;
            };
            list.push(patch);
            out.elements.push(e);
            out.room.push(self.room(e));
        }
        out.patches = Patches::new(list);
        out
    }

    /// How far an element can be from the surface it stands for: its rise with 3 nodes, h φ/8 for
    /// the angle φ between the normals of its corners, and what a parabola misses with 6.
    fn room(&self, e: usize) -> f64 {
        let normals = self.mesh.shells.normals_of(e);
        let nodes = self.mesh.shells.nodes_of(e);
        let mut out = 0.0_f64;
        for [a, b] in [[0, 1], [1, 2], [2, 0]] {
            let turn = norm(sub(normals[a], normals[b]));
            let h = norm(sub(self.mesh.nodes[nodes[a]], self.mesh.nodes[nodes[b]]));
            out = out.max(if nodes.len() == 6 {
                h * turn.powi(3) / 100.0
            } else {
                h * turn / 4.0
            });
        }
        out
    }

    fn solids_as_ground(
        &self,
        tris: &[[usize; 3]],
        tm: &crate::ties::TieMesh,
    ) -> Result<Ground, SolveError> {
        let mut list = Vec::new();
        let mut room = Vec::new();
        for t in tris {
            let nodes: Vec<Point> = (tri_nodes(t, tm.edges)?.iter())
                .map(|n| self.mesh.nodes[*n])
                .collect();
            let patch = Patch::new(&nodes);
            let patch = patch
                .ok_or_else(|| SolveError::Numerical("a face of a joint has no area.".into()))?;
            // As for joints of solids: the rise of a facet over 30° of a circle.
            let size = norm(sub(nodes[0], nodes[1])).max(norm(sub(nodes[1], nodes[2])));
            let flat = nodes.len() == 6 && {
                let m: Point = std::array::from_fn(|c| 0.5 * (nodes[0][c] + nodes[1][c]));
                norm(sub(m, nodes[3])) < 1e-9 * size
            };
            room.push(if flat { 0.0 } else { 0.02 * size });
            list.push(patch);
        }
        Ok(Ground {
            patches: Patches::new(list),
            elements: Vec::new(),
            pads: Vec::new(),
            corners: tris.to_vec(),
            room,
        })
    }

    /// The movement of a place on the ground, with its nodes in the equations.
    fn motion_on(
        &self,
        ground: &Ground,
        shells: &mut ShellCache,
        patch: usize,
        rs: [f64; 2],
        tm: &crate::ties::TieMesh,
    ) -> Result<(Vec<usize>, Motion), SolveError> {
        if let Some(e) = ground.elements.get(patch) {
            let Some(pad) = ground.pad(patch) else {
                return self.shell_motion(shells, *e, rs);
            };
            let t = between(&pad.along, rs);
            let (nodes, m) = self.shell_motion(shells, *e, on_edge(pad.edge, t).0)?;
            return Ok((nodes, carried(m, ground.patches.list[patch].point(rs).0)));
        }
        let nodes = tri_nodes(&ground.corners[patch], tm.edges)?;
        let (h, _) = tri_shape(nodes.len(), &[1.0 - rs[0] - rs[1], rs[0], rs[1]]);
        let mut moves: [Vec<f64>; 3] = std::array::from_fn(|_| vec![0.0; 3 * nodes.len()]);
        let turns = moves.clone();
        for (i, h) in h.iter().take(nodes.len()).enumerate() {
            (0..3).for_each(|c| moves[c][3 * i + c] = *h);
        }
        let (at, [a, b]) = ground.patches.list[patch].point(rs);
        Ok((
            nodes,
            Motion {
                at,
                normal: unit(cross(a, b)).unwrap_or_default(),
                moves,
                turns,
            },
        ))
    }

    fn shell_motion(
        &self,
        shells: &mut ShellCache,
        e: usize,
        rs: [f64; 2],
    ) -> Result<(Vec<usize>, Motion), SolveError> {
        use std::collections::hash_map::Entry;
        let part = (self.shells.iter().find(|s| s.elements.contains(&e)))
            .ok_or_else(|| SolveError::Numerical("a shell element is in no part.".into()))?;
        let shell = match shells.0.entry(e) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(self.element(part, e, false)?),
        };
        let motion = shell.motion(rs).map_err(|why| part.named(why))?;
        Ok((self.group(&self.mesh.shells.nodes_of(e)), motion))
    }

    /// Thickness and Young's modulus of an element.
    fn sheet_of(&self, e: usize) -> (f64, f64) {
        let t = self.thickness_of(e).unwrap_or(0.0);
        let of = self.shells.iter().find(|s| s.elements.contains(&e));
        (t, of.map_or(0.0, |s| s.material.youngs_modulus))
    }

    /// The nodes of beams at a joint, whose turns the joint holds.
    fn note_turns(&mut self, side: &Side) {
        match side {
            Side::Ends(ends) => ends.iter().for_each(|(_, n)| self.turns_tied[*n] = true),
            Side::Beams(rods) => {
                for r in rods {
                    self.rods[*r]
                        .nodes
                        .into_iter()
                        .for_each(|n| self.turns_tied[n] = true);
                }
            }
            _ => {}
        }
    }

    /// Whether this module calculates a joint.
    pub fn joins(&self, project: &Project, joint: &Joint) -> bool {
        self.has(project, &joint.a) || self.has(project, &joint.b)
    }

    /// Makes one joint. `limit`: the gap that counts as touching; `solid`: Young's modulus of a solid
    /// side; `others`: the joints of the study that hold.
    pub fn sheet_tie(
        &mut self,
        project: &Project,
        joint: &Joint,
        limit: f64,
        solid: impl Fn(PartId) -> f64,
        tm: &crate::ties::TieMesh,
        others: &mut Holding,
    ) -> Result<SheetTie, SolveError> {
        let a = self.side(project, joint, &joint.a)?;
        let b = self.side(project, joint, &joint.b)?;
        self.note_turns(&a);
        self.note_turns(&b);
        let e_solid = [&joint.a, &joint.b]
            .into_iter()
            .filter_map(|t| project.target_part(t))
            .filter(|p| !project.is_shell(*p))
            .map(solid)
            .next();
        // What the search measured: the sides are looked for no farther apart.
        let facts = joint.facts;
        let far = facts.and_then(|f| f.distance).unwrap_or(0.0) + limit;
        let maker = |joint, far, limit, others| Maker {
            thin: self,
            tm,
            joint,
            far,
            limit,
            e_solid,
            units: project.display_units,
            others,
        };
        let mut lines = Vec::new();
        if let (Side::Edges(_), Side::Solid(_)) | (Side::Solid(_), Side::Edges(_)) = (&a, &b) {
            let sheet = |j: &Joint| {
                let mut both = [&j.a, &j.b].into_iter();
                both.find(|t| matches!(t, Target::PartEdges { .. }))
                    .and_then(|t| project.target_part(t))
            };
            let same = |j: &Joint| j.kind == JointKind::Bonded && sheet(j) == sheet(joint);
            for (other, limit) in others
                .joints
                .iter()
                .filter(|x| x.0.id != joint.id && same(x.0))
            {
                if let Some(found) = others.ways_out.get(&other.id) {
                    lines.extend_from_slice(&found.0);
                    continue;
                }
                let mut found = Lines::default();
                let sides = (
                    self.side(project, other, &other.a)?,
                    self.side(project, other, &other.b)?,
                );
                if let (Side::Edges(edges), Side::Solid(tris))
                | (Side::Solid(tris), Side::Edges(edges)) = sides
                {
                    let far = other.facts.and_then(|f| f.distance).unwrap_or(0.0) + limit;
                    let ground = self.solids_as_ground(&tris, tm)?;
                    let maker = maker(other, far, *limit, Lines::default());
                    found = maker.ways_out(&edges, &ground)?;
                    lines.extend_from_slice(&found.0);
                }
                others.ways_out.insert(other.id, found);
            }
        }
        let maker = maker(joint, far, limit, Lines(lines));
        let mut tie = maker.make(&a, &b)?;
        match (&a, &b) {
            (Side::Edges(a), Side::Edges(b)) => self.meets.push(Meet {
                edges: [a.clone(), b.clone()],
                far,
            }),
            (Side::Edges(edges), Side::Sheets(on)) | (Side::Sheets(on), Side::Edges(edges)) => {
                self.stands.push(Stand {
                    edges: edges.clone(),
                    on: on.clone(),
                    joint: joint.name.clone(),
                });
            }
            _ => {}
        }
        for side in [&a, &b] {
            if let (Side::Edges(list), false) = (side, tie.corner) {
                tie.edges
                    .extend(list.iter().filter(|x| tie.shells.contains(&x.0)));
            }
        }
        let name = &joint.name;
        tie.notes.insert(
            0,
            match (&a, &b) {
                (Side::Edges(_), Side::Solid(_)) | (Side::Solid(_), Side::Edges(_)) => format!(
                    "Joint '{name}': the sheet passes its force and bending moment on to the solid \
                     spread over its thickness. The stress in the solid within about one thickness of \
                     the sheet is not right, and that in the sheet within one or two elements of \
                     the joint is less exact."
                ),
                (Side::Ends(_), _) | (_, Side::Ends(_)) => format!(
                    "Joint '{name}': the sheet is held below the cross-section of the beam as if that \
                     were rigid. The mesh is finer there. The stress in the sheet near the outline of \
                     the cross-section, up to about its size away, is not right."
                ),
                _ => format!(
                    "Joint '{name}': the middles of its two sides are joined by calculation, with \
                     their distance. The stress within one or two elements of the joint is less exact."
                ),
            },
        );
        let what = |h: f64, all: Option<f64>| all.is_some_and(|all| h < 0.9 * all);
        let largest = tie.holds.iter().map(|h| h.nodes.len()).max().unwrap_or(0);
        if largest > MOST_NODES {
            // The rules on the number of hats should not let this happen; it would take all memory.
            return Err(SolveError::NotSupported(format!(
                "Joint '{}': the elements on its two sides differ too much in size. Make those on the finer \
                 side larger, or those on the other side smaller.",
                joint.name
            )));
        }
        if tie.holds.is_empty() {
            return Err(SolveError::NotSupported(format!(
                "Joint '{}': the meshes of its two sides do not meet anywhere. Use a smaller \
                 element size, or type a larger gap for this joint.",
                joint.name
            )));
        }
        let (length, area) = (
            facts.and_then(|f| f.length),
            facts.map(|f| f.area).filter(|a| *a > 0.0),
        );
        for (joined, all, word) in [(tie.length, length, "length"), (tie.area, area, "area")] {
            if what(joined, all) {
                tie.notes.push(format!(
                    "Joint '{}': only {:.0} % of its {word} could be connected. Use smaller \
                     elements there, or a larger gap for this joint.",
                    joint.name,
                    100.0 * joined / all.unwrap_or(1.0)
                ));
            }
        }
        Ok(tie)
    }
}

/// Shell elements that were made already, without their stiffness.
#[derive(Default)]
struct ShellCache(HashMap<usize, crate::shell::Shell>);

impl Ground {
    /// Adds a pad of two triangles along each of these edges.
    fn add_pads(&mut self, list: Vec<BelowCorner>) {
        if list.is_empty() {
            return;
        }
        let mut patches = std::mem::take(&mut self.patches).list;
        for c in list {
            let Some(own) = self.elements.iter().position(|x| *x == c.element) else {
                continue;
            };
            let [a, b] = [c.edge, (c.edge + 1) % 3].map(|k| patches[own].at[k]);
            let [from, to] = c.reach;
            let at = |x: Point, s: f64| add_scaled(x, s, c.into);
            // From the middle of the whole pad, the same way for both sheets that share it.
            let way = if c.sides[0] < c.sides[1] { 1.0 } else { -1.0 };
            let s = |by: f64| way * (by - 0.5 * (to - c.behind));
            let (p, q) = (s(from), s(to));
            for (at, along, across) in [
                (
                    [at(a, from), at(b, from), at(b, to)],
                    [0.0, 1.0, 1.0],
                    [p, p, q],
                ),
                (
                    [at(a, from), at(b, to), at(a, to)],
                    [0.0, 1.0, 0.0],
                    [p, q, q],
                ),
            ] {
                let Some(patch) = Patch::new(&at) else {
                    continue;
                };
                patches.push(patch);
                self.elements.push(c.element);
                self.room.push(self.room[own]);
                self.pads.push(Pad {
                    edge: c.edge,
                    along,
                    across,
                    name: c.sides[0].min(c.sides[1]) * NAMES + c.sides[0].max(c.sides[1]),
                    half: 0.5 * (to + c.behind),
                    thin: c.thin,
                    goes_on: c.goes_on,
                });
            }
        }
        self.patches = Patches::new(patches);
    }
}

/// The share of a pad on one side of a fold.
struct BelowCorner {
    element: usize,
    edge: usize,
    /// From the fold into the sheet (unit).
    into: Point,
    /// From where to where the pad goes along `into`, and how far the whole pad goes the other way (mm).
    reach: [f64; 2],
    behind: f64,
    /// The numbers of the sheet behind the fold (0: there is none) and of this one.
    sides: [usize; 2],
    /// See [`Pad::thin`] and [`Pad::goes_on`].
    thin: f64,
    goes_on: f64,
    worse: Worse,
}

/// How much too far a sheet moves that stands on this one, by the shape of the corner.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Worse {
    Usual,
    /// About this (%) at a length of 13 thicknesses.
    By(u8),
    Most,
}

/// For a foot `ratio` times as thick as its upright, and the cosine of the angle between the legs.
/// Measured against solids (docs/BENCHMARKS.md, section 20): foot and upright of 5/3 +9.5 %, 6/3 +13.7 %, 8/3
/// +23.5 %; 60° +10.8 %, 45° +20.8 %, 30° +47.4 %.
fn worse(ratio: f64, cos: f64) -> Worse {
    let thick = match ratio {
        r if r <= 1.1 => Worse::Usual,
        r if r <= 1.7 => Worse::By(10),
        r if r <= 2.01 => Worse::By(15),
        r if r <= 2.7 => Worse::By(25),
        _ => Worse::Most,
    };
    let acute = match cos.clamp(-1.0, 1.0).acos().to_degrees() {
        a if a >= 85.0 => Worse::Usual,
        a if a >= 59.5 => Worse::By(10),
        a if a >= 44.5 => Worse::By(20),
        a if a >= 29.5 => Worse::By(50),
        _ => Worse::Most,
    };
    thick.max(acute)
}

/// Between values at the corners of a triangle.
fn between([a, b, c]: &[f64; 3], [r, s]: [f64; 2]) -> f64 {
    (1.0 - r - s) * a + r * b + s * c
}

fn flat_normal(p: &Patch) -> Option<Point> {
    unit(cross(sub(p.at[1], p.at[0]), sub(p.at[2], p.at[0])))
}

struct Maker<'m> {
    thin: &'m Thin<'m>,
    tm: &'m crate::ties::TieMesh<'m>,
    joint: &'m Joint,
    /// The largest distance of the two sides (mm), and of their materials.
    far: f64,
    limit: f64,
    e_solid: Option<f64>,
    units: DisplayUnits,
    /// Where other joints hold the same sheets in a solid.
    others: Lines,
}

/// The joints of a study that hold, for the joints of the same sheets.
pub(crate) struct Holding<'j> {
    /// Each with the gap that counts as touching.
    pub joints: Vec<(&'j Joint, f64)>,
    /// Where they let the sheet out of the solid, as far as it is found already.
    ways_out: BTreeMap<JointId, Lines>,
}

impl<'j> Holding<'j> {
    pub fn new(joints: Vec<(&'j Joint, f64)>) -> Self {
        Self {
            joints,
            ways_out: BTreeMap::new(),
        }
    }
}

/// Lines in space, in short pieces.
#[derive(Default)]
struct Lines(Vec<[Point; 2]>);

impl Lines {
    fn nearest(&self, x: Point) -> Option<Point> {
        let on = |[a, b]: &[Point; 2]| {
            let way = sub(*b, *a);
            let t = dot(sub(x, *a), way) / dot(way, way).max(f64::MIN_POSITIVE);
            add_scaled(*a, t.clamp(0.0, 1.0), way)
        };
        let far = |y: &Point| norm(sub(x, *y));
        (self.0.iter().map(on)).min_by(|y, z| far(y).total_cmp(&far(z)))
    }
}

/// Sums the middle of a joint.
#[derive(Default)]
struct Middle {
    size: f64,
    sum: Point,
}

impl Middle {
    fn add(&mut self, w: f64, x: Point) {
        self.size += w;
        self.sum = add_scaled(self.sum, w, x);
    }

    fn at(&self) -> Point {
        self.sum.map(|v| v / self.size.max(f64::MIN_POSITIVE))
    }
}

impl Maker<'_> {
    fn mesh(&self) -> &FeMesh {
        self.thin.mesh
    }

    fn tie(&self, holds: Vec<Hold>, middle: &Middle) -> SheetTie {
        SheetTie {
            holds,
            length: 0.0,
            area: 0.0,
            centre: middle.at(),
            shells: BTreeSet::new(),
            rods: BTreeSet::new(),
            solids: BTreeSet::new(),
            points: Vec::new(),
            reach: 0.0,
            sliding: false,
            on_faces: false,
            spread: 0.0,
            edges: Vec::new(),
            ending: Vec::new(),
            buried: BTreeSet::new(),
            corner: false,
            wide: BTreeSet::new(),
            notes: Vec::new(),
        }
    }

    fn make(&self, a: &Side, b: &Side) -> Result<SheetTie, SolveError> {
        use Side::*;
        match (a, b) {
            (Edges(p), Edges(q)) => {
                // See "Edge on an edge" in the module notes.
                let mean = |list: &[(usize, usize)]| {
                    let all: f64 = list.iter().map(|(e, k)| self.edge_length(*e, *k)).sum();
                    all / list.len().max(1) as f64
                };
                // The whole faces: the end of a wall can be farther from the rim than one element.
                let whole = |list: &[(usize, usize)]| {
                    let faces = &self.mesh().shells.faces;
                    let on = |f: &&ShellFaceMesh| list.iter().any(|x| f.elements.contains(&x.0));
                    let all = faces.iter().filter(on).flat_map(|f| f.elements.clone());
                    self.thin.sheets_as_ground(all.collect())
                };
                let (on_p, on_q) = (whole(p), whole(q));
                let ((from_p, near_p), (from_q, near_q)) =
                    (self.arms(p, &on_q)?, self.arms(q, &on_p)?);
                let thinnest = (p.iter().chain(q))
                    .map(|x| self.thin.sheet_of(x.0).0)
                    .fold(f64::INFINITY, f64::min);
                let second = if (from_p - from_q).abs() > AS_NEAR * thinnest {
                    from_q < from_p
                } else {
                    mean(q) < (1.0 - 1e-9) * mean(p)
                };
                let mut tie = if second {
                    self.edges_on_sheet(q, &on_p, true, Some(&on_q))?
                } else {
                    self.edges_on_sheet(p, &on_q, false, Some(&on_p))?
                };
                tie.corner = true;
                tie.edges = [near_p, near_q].concat();
                Ok(tie)
            }
            (Edges(p), Sheets(q)) => {
                self.edges_on_sheet(p, &self.thin.sheets_as_ground(q.clone()), false, None)
            }
            (Sheets(q), Edges(p)) => {
                self.edges_on_sheet(p, &self.thin.sheets_as_ground(q.clone()), true, None)
            }
            (Edges(p), Solid(q)) => self.edges_on_solid(p, q, false),
            (Solid(q), Edges(p)) => self.edges_on_solid(p, q, true),
            (Sheets(_) | Solid(_), Sheets(_) | Solid(_)) => self.faces(a, b),
            (Beams(p), Sheets(q)) => {
                self.beams_on_sheet(p, &self.thin.sheets_as_ground(q.clone()), false)
            }
            (Sheets(q), Beams(p)) => {
                self.beams_on_sheet(p, &self.thin.sheets_as_ground(q.clone()), true)
            }
            (Ends(p), Sheets(q)) => {
                self.ends_on_sheet(p, &self.thin.sheets_as_ground(q.clone()), false)
            }
            (Sheets(q), Ends(p)) => {
                self.ends_on_sheet(p, &self.thin.sheets_as_ground(q.clone()), true)
            }
            _ => Err(SolveError::NotSupported(format!(
                "Joint '{}' joins two things that cannot be joined.",
                self.joint.name
            ))),
        }
    }

    /// How far these edges are from the ground on average, where they are near enough to be joined (infinite if
    /// they are nowhere), and which of them are.
    fn arms(
        &self,
        edges: &[(usize, usize)],
        ground: &Ground,
    ) -> Result<(f64, Vec<(usize, usize)>), SolveError> {
        let (mut length, mut sum) = (0.0, 0.0);
        let mut near = Vec::new();
        for &(e, k) in edges {
            let own = self.own_patch(e)?;
            let reach = self.far + self.thin.room(e);
            for (t, w) in points((0.0, 1.0)) {
                let x = own.point(on_edge(k, t).0).0;
                let foot = (ground.patches).nearest(x, reach + largest(&ground.room));
                if let Some(foot) = foot.filter(|f| f.distance <= reach + ground.room[f.patch]) {
                    let w = w * self.edge_length(e, k);
                    length += w;
                    sum += w * foot.distance;
                    near.push((e, k));
                }
            }
        }
        near.dedup();
        let mean = if length > 0.0 {
            sum / length
        } else {
            f64::INFINITY
        };
        Ok((mean, near))
    }

    fn edge_length(&self, e: usize, k: usize) -> f64 {
        let n = self.mesh().shells.nodes_of(e);
        norm(sub(
            self.mesh().nodes[n[k]],
            self.mesh().nodes[n[(k + 1) % 3]],
        ))
    }

    /// Puts the two sides of a condition in the order of the joint: `swapped` when the side that
    /// comes first here is the joint's second one.
    fn add(
        gather: &mut Gather,
        (hat, condition, weight): (Hat, usize, f64),
        first: (&[usize], &[f64]),
        second: (&[usize], &[f64]),
        swapped: bool,
    ) {
        let sides = if swapped {
            [second, first]
        } else {
            [first, second]
        };
        gather.add(hat, condition, weight, sides);
    }

    /// Into how many parts the hats of an edge or beam of this length are divided.
    fn on_the_other(&self, own: f64, there: &[(f64, f64, usize)], ground: &Ground) -> usize {
        let sides: f64 = (there.iter())
            .map(|x| side(&ground.patches.list[x.2]))
            .sum();
        parts(own, sides / there.len().max(1) as f64, FINER, FINER)
    }

    /// Edges of sheets on the middles of other sheets.
    fn edges_on_sheet(
        &self,
        edges: &[(usize, usize)],
        ground: &Ground,
        swapped: bool,
        // At a corner of two edges: the whole faces of the edges.
        own_ground: Option<&Ground>,
    ) -> Result<SheetTie, SolveError> {
        let mut shells = ShellCache::default();
        let mut gather = Gather::default();
        let mut middle = Middle::default();
        let mut used = BTreeSet::new();
        let mut without_width = 0.0_f64;
        let mut wide = BTreeSet::new();
        let mut ending = Vec::new();
        let (mut e_min, mut t_min, mut h_min) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
        // At how many of the edges a corner is: one at the ends of the joint.
        let mut ends: HashMap<usize, usize> = HashMap::new();
        for &(e, k) in edges {
            let nodes = self.mesh().shells.nodes_of(e);
            for n in [nodes[k], nodes[(k + 1) % 3]] {
                *ends.entry(n).or_default() += 1;
            }
        }
        for &(e, k) in edges {
            let nodes = self.mesh().shells.nodes_of(e);
            let corners = [nodes[k], nodes[(k + 1) % 3]];
            let own = self.own_patch(e)?;
            let reach = self.far + self.thin.room(e);
            let find = |t: f64| {
                let x = own.point(on_edge(k, t).0).0;
                let foot = ground.patches.nearest(x, reach + largest(&ground.room))?;
                (foot.distance <= reach + ground.room[foot.patch]).then_some(foot.patch)
            };
            let there = stretches(16, find);
            let parts = self.on_the_other(self.edge_length(e, k), &there, ground);
            if !there.is_empty() {
                ending.push((e, k));
            }
            // See "At its ends" in the module notes.
            let last = nodes.len() == 6 && corners.iter().any(|n| ends.get(n) == Some(&1));
            let parts = if last { parts.max(2) } else { parts };
            for (from, to, patch) in there {
                for (t, w) in points((from, to)) {
                    let (rs, way) = on_edge(k, t);
                    let (first, m) = self.thin.shell_motion(&mut shells, e, rs)?;
                    let (_, [dr, ds]) = own.point(rs);
                    let run: Point = std::array::from_fn(|c| way[0] * dr[c] + way[1] * ds[c]);
                    let Some(tangent) = unit(run) else { continue };
                    let w = w * norm(run);
                    let (place, _, _) = ground.patches.list[patch].nearest(m.at);
                    let (second, o) =
                        self.thin
                            .motion_on(ground, &mut shells, patch, place, self.tm)?;
                    // See "The block at a corner" in the module notes.
                    let block = own_ground
                        .and_then(|own| self.beside_block((e, &m), own, (patch, &o), ground));
                    let (mut first, mut m) = (first, m);
                    let (mut second, mut o) = (second, o);
                    if let Some((of_own, foot)) = block {
                        wide.insert(e);
                        let on = if of_own {
                            own_ground.unwrap_or(ground)
                        } else {
                            ground
                        };
                        used.insert(on.elements[foot.patch]);
                        let there =
                            (self.thin).motion_on(on, &mut shells, foot.patch, foot.rs, self.tm)?;
                        if of_own {
                            (first, m) = there;
                        } else {
                            (second, o) = there;
                        }
                    }
                    // The one that is held at the side of the block, or the end of the sheet that ends here.
                    let c = if block.is_some_and(|b| !b.0) {
                        o.at
                    } else {
                        m.at
                    };
                    let (to_m, to_o) = (sub(c, m.at), sub(c, o.at));
                    let rows: Vec<[Vec<f64>; 2]> = (AXES.iter())
                        .map(|d| [along(&m, *d, to_m), less(along(&o, *d, to_o))])
                        .chain([[about(&m, tangent), less(about(&o, tangent))]])
                        .collect();
                    let hats = on_line(corners, 3 * e + k, parts, t);
                    for (name, hat) in hats {
                        gather.weigh(name, w * hat, m.at);
                        for (i, [p, q]) in rows.iter().enumerate() {
                            Self::add(
                                &mut gather,
                                (name, i, w * hat),
                                (&first, p),
                                (&second, q),
                                swapped,
                            );
                        }
                    }
                    // A web that is thicker than its base holds it over its own width too.
                    let ((web, _), (base, _)) = (
                        self.thin.sheet_of(e),
                        self.thin.sheet_of(ground.elements[patch]),
                    );
                    let size = [0, 1, 2]
                        .map(|k| self.edge_length(ground.elements[patch], k))
                        .iter()
                        .sum::<f64>()
                        / 3.0;
                    let across = unit(cross(o.normal, tangent)).unwrap_or_default();
                    let stands = own_ground.is_none() && dot(across, m.normal).abs() > 0.5;
                    if stands && web > THICKER * base && size > RESOLVES * web {
                        without_width = without_width.max(web);
                    } else if stands && web > THICKER * base {
                        wide.insert(e);
                        for (n, side) in [-0.5, 0.5].into_iter().enumerate() {
                            let c = add_scaled(o.at, side * web, across);
                            let foot = ground.patches.nearest(c, web);
                            // Not beside the base.
                            let Some(foot) = foot.filter(|f| f.distance < 0.2 * web) else {
                                continue;
                            };
                            let (second, o) = (self.thin).motion_on(
                                ground,
                                &mut shells,
                                foot.patch,
                                foot.rs,
                                self.tm,
                            )?;
                            let arm = sub(o.at, m.at);
                            for ([kind, id, sub], hat) in hats {
                                // Hats of their own, beside those of the line.
                                let name = [kind + 2 * (n + 1), id, sub];
                                gather.weigh(name, w * hat, o.at);
                                for (i, d) in AXES.iter().enumerate() {
                                    Self::add(
                                        &mut gather,
                                        (name, i, w * hat),
                                        (&first, &along(&m, *d, arm)),
                                        (&second, &less(along(&o, *d, [0.0; 3]))),
                                        swapped,
                                    );
                                }
                            }
                        }
                    }
                    middle.add(w, m.at);
                    let on = ground.elements[patch];
                    used.extend([e, on]);
                    for x in [e, on] {
                        let (t, young) = self.thin.sheet_of(x);
                        (e_min, t_min) = (e_min.min(young), t_min.min(t));
                    }
                }
                h_min = h_min.min(self.edge_length(e, k));
            }
        }
        let u = STIFF * e_min * t_min / h_min;
        let turn = STIFF * e_min * t_min.powi(3) / (12.0 * h_min);
        let holds = gather.holds(|i, whole| if i < 3 { u / whole } else { turn / whole });
        let mut out = self.tie(holds, &middle);
        out.length = middle.size;
        out.shells = used;
        out.wide = wide;
        out.ending = ending;
        if without_width > 0.0 {
            out.notes.push(format!(
                "Joint '{}': the sheet that stands on the other one is the thicker one, and the elements \
                 are too large to take its thickness into account. The movement near the joint is too \
                 large. Use elements of {} or smaller in the thinner sheet there.",
                self.joint.name,
                (self.units).value_text(Quantity::Length, without_width)
            ));
        }
        Ok(out)
    }

    /// Where the thinner of two sheets comes out of the block at their corner, if the other one is more than
    /// [`THICKER`] times as thick: whether that is the sheet of the edge, and the place. `m`: the end of
    /// element `e`; `o`: the place on the other sheet.
    fn beside_block(
        &self,
        (e, m): (usize, &Motion),
        own: &Ground,
        (patch, o): (usize, &Motion),
        ground: &Ground,
    ) -> Option<(bool, Foot)> {
        let (t, _) = self.thin.sheet_of(e);
        let (other, _) = self.thin.sheet_of(ground.elements[patch]);
        let of_own = other > t;
        let deep = in_block(t, other);
        if deep <= 0.0 {
            return None;
        }
        let (thin, on, thick) = if of_own { (m, own, o) } else { (o, ground, m) };
        // In the thinner sheet, square to the thicker one.
        let n = thick.normal;
        let across = unit(add_scaled(n, -dot(n, thin.normal), thin.normal))?;
        // Not where they go on into each other.
        let sine = dot(across, n);
        if sine.abs() < 0.5 {
            return None;
        }
        // To the side on which the sheet goes on.
        let at = |by: f64| add_scaled(thick.at, by / sine, across);
        let foot = |by: f64| on.patches.nearest(at(by), t.max(other));
        let far = |by: f64| foot(by).map_or(f64::INFINITY, |f| f.distance);
        let whole = t.max(other);
        let side = if far(whole) <= far(-whole) { 1.0 } else { -1.0 };
        let foot = foot(side * deep)?;
        (foot.distance < 0.2 * whole).then_some((of_own, foot))
    }

    fn own_patch(&self, e: usize) -> Result<Patch, SolveError> {
        let middle = self.thin.middle_of(e);
        (middle.and_then(|m| Patch::new(&m.0)))
            .ok_or_else(|| SolveError::Numerical("a shell element is on no face.".into()))
    }

    /// All elements of the faces that these edges are of.
    fn faces_of(&self, list: &[(usize, usize)]) -> Ground {
        let faces = &self.mesh().shells.faces;
        let on = |f: &&ShellFaceMesh| list.iter().any(|x| f.elements.contains(&x.0));
        let all = faces.iter().filter(on).flat_map(|f| f.elements.clone());
        self.thin.sheets_as_ground(all.collect())
    }

    /// The place of a sheet that is joined to a solid, for the share `t` of the edge `k` of element `e`: the middle of the
    /// sheet, its normal, and where on the sheet that is if it is not the edge. An edge inside the solid hangs below the
    /// place where the sheet comes out; see "Edge on a solid" in the module notes.
    fn comes_out(
        &self,
        (e, k): (usize, usize),
        t: f64,
        (own, normals): (&Patch, &Patch),
        whole: &Ground,
        ground: &Ground,
    ) -> Hole {
        let (rs, way) = on_edge(k, t);
        let (x, [dr, ds]) = own.point(rs);
        let n = unit(normals.point(rs).0).unwrap_or_default();
        let at_edge = Hole {
            at: x,
            normal: n,
            foot: None,
            short: 0.0,
            up: [0.0; 3],
        };
        let run: Point = std::array::from_fn(|c| way[0] * dr[c] + way[1] * ds[c]);
        let Some(into) = unit(cross(n, run)) else {
            return at_edge;
        };
        let inside = dot(into, sub(own.at[(k + 2) % 3], x)) > 0.0;
        let into = if inside { into } else { into.map(|v| -v) };
        // Down along the sheet to the face, twice for a face that is not flat.
        let mut depth = 0.0;
        for _ in 0..2 {
            let from = add_scaled(x, depth, into);
            let Some(foot) = ground
                .patches
                .nearest(from, self.far + largest(&ground.room))
            else {
                return at_edge;
            };
            let (_, [a, b]) = ground.patches.list[foot.patch].point(foot.rs);
            let normal = unit(cross(a, b)).unwrap_or_default();
            let slope = dot(normal, into);
            if slope < 0.5 {
                return at_edge;
            }
            depth += dot(sub(foot.at, from), normal) / slope;
        }
        // See "inside" at "Edge on a solid" in the module notes.
        let deep = depth.max(0.0);
        depth *= (depth / self.thin.sheet_of(e).0 - 0.5).clamp(0.0, 1.0);
        let at_edge = Hole {
            short: deep,
            up: into,
            ..at_edge
        };
        if depth <= 0.0 {
            return at_edge;
        }
        let near = whole.patches.nearest(add_scaled(x, depth, into), self.far);
        let Some(foot) = near else {
            return at_edge;
        };
        let normal = (self.thin.middle_of(whole.elements[foot.patch]))
            .and_then(|m| Patch::new(&m.1))
            .and_then(|p| unit(p.point(foot.rs).0));
        Hole {
            at: foot.at,
            normal: normal.unwrap_or(n),
            foot: Some(foot),
            short: deep - depth,
            up: into,
        }
    }

    /// Whether the sheet comes out through `ground` at a place of its edge, with at least a part of its thickness, or the
    /// edge is not below that at all. Else it is beside it, as where a wall goes on beyond the end of its block.
    fn is_there(&self, hole: &Hole, thick: f64, room: f64, ground: &Ground) -> bool {
        let out = add_scaled(hole.at, hole.short, hole.up);
        let most = largest(&ground.room);
        let Some(foot) = (ground.patches).nearest(out, self.far + room + most + thick) else {
            return false;
        };
        let (_, [a, b]) = ground.patches.list[foot.patch].point(foot.rs);
        let normal = unit(cross(a, b)).unwrap_or_default();
        let near = self.limit + room + ground.room[foot.patch];
        let off = sub(out, foot.at);
        let above = dot(off, normal);
        let below = hole.short > 0.0 || hole.foot.is_some() || above < -near;
        let off = add_scaled(off, -above, normal);
        let across = dot(off, hole.normal).clamp(-0.5 * thick, 0.5 * thick);
        !below || norm(add_scaled(off, -across, hole.normal)) <= near
    }

    /// The lines along which a sheet comes out through `ground`, for the edges that it is held at there.
    fn ways_out(&self, edges: &[(usize, usize)], ground: &Ground) -> Result<Lines, SolveError> {
        let whole = self.faces_of(edges);
        let mut out = Vec::new();
        for &(e, k) in edges {
            let own = self.own_patch(e)?;
            let Some(normals) = (self.thin.middle_of(e)).and_then(|m| Patch::new(&m.1)) else {
                continue;
            };
            let thick = self.thin.sheet_of(e).0;
            let at = |t: f64| self.comes_out((e, k), t, (&own, &normals), &whole, ground);
            let there = |hole: &Hole| {
                (hole.short > 0.0 || hole.foot.is_some())
                    && self.is_there(hole, thick, self.thin.room(e), ground)
            };
            for (from, to, ()) in stretches(16, |t| there(&at(t)).then_some(())) {
                let place = |i: usize| {
                    let hole = at(from + (to - from) * i as f64 / BURIED as f64);
                    add_scaled(hole.at, hole.short, hole.up)
                };
                out.extend((0..BURIED).map(|i| [place(i), place(i + 1)]));
            }
        }
        Ok(Lines(out))
    }

    /// Notes the elements of a sheet between its edge and the place where it comes out of a solid.
    fn buried(
        &self,
        own: &Patch,
        (k, t): (usize, f64),
        to: Point,
        whole: &Ground,
        list: &mut BTreeSet<usize>,
    ) {
        let from = own.point(on_edge(k, t).0).0;
        for i in 0..=BURIED {
            let x = add_scaled(from, i as f64 / BURIED as f64, sub(to, from));
            if let Some(foot) = whole.patches.nearest(x, self.far) {
                list.insert(whole.elements[foot.patch]);
            }
        }
    }

    /// Edges of sheets on faces of a solid.
    fn edges_on_solid(
        &self,
        edges: &[(usize, usize)],
        tris: &[[usize; 3]],
        swapped: bool,
    ) -> Result<SheetTie, SolveError> {
        let ground = self.thin.solids_as_ground(tris, self.tm)?;
        let mut shells = ShellCache::default();
        let mut gather = Gather::default();
        let mut middle = Middle::default();
        let mut out = self.tie(Vec::new(), &middle);
        let (mut e_min, mut t_min) = (self.e_solid.unwrap_or(f64::INFINITY), f64::INFINITY);
        let mut h_min = f64::INFINITY;
        let whole = self.faces_of(edges);
        let mine = if self.others.0.is_empty() {
            Lines::default()
        } else {
            self.ways_out(edges, &ground)?
        };
        for &(e, k) in edges {
            let nodes = self.mesh().shells.nodes_of(e);
            let corners = [nodes[k], nodes[(k + 1) % 3]];
            let own = self.own_patch(e)?;
            let (thick, young) = self.thin.sheet_of(e);
            let normals = self.thin.middle_of(e);
            let normals: Patch = (normals.and_then(|m| Patch::new(&m.1)))
                .ok_or_else(|| SolveError::Numerical("a shell element has no normals.".into()))?;
            let reach = self.far + self.thin.room(e);
            // How much the sheet turns along the edge per length, with the sign of the side.
            let ends = [0.0, 1.0].map(|t| {
                let rs = on_edge(k, t).0;
                (
                    own.point(rs).0,
                    unit(normals.point(rs).0).unwrap_or_default(),
                )
            });
            let run = sub(ends[1].0, ends[0].0);
            let bend = dot(sub(ends[1].1, ends[0].1), run) / dot(run, run).max(f64::MIN_POSITIVE);
            let soft = self.thin.softness_of(e);
            let draft = self.mesh().shells.tri_mid.is_empty();
            let out_at = |t: f64| self.comes_out((e, k), t, (&own, &normals), &whole, &ground);
            for (z, wz) in GAUSS {
                let z = 0.5 * thick * z;
                let place = |t: f64| {
                    let hole = out_at(t);
                    add_scaled(hole.at, z, hole.normal)
                };
                let find = |t: f64| {
                    let hole = out_at(t);
                    if !self.others.0.is_empty()
                        && !self.is_there(&hole, thick, self.thin.room(e), &ground)
                    {
                        // Held elsewhere: here, or on the line through which the sheet leaves the solid on this side.
                        let near = self.limit + self.thin.room(e) + 0.1 * thick;
                        let out = add_scaled(hole.at, hole.short, hole.up);
                        let held = |x: Point| {
                            let there = self.others.nearest(x);
                            there.is_some_and(|y| norm(sub(x, y)) <= near)
                        };
                        if held(out) || mine.nearest(out).is_some_and(held) {
                            return None;
                        }
                    }
                    // The strip can lean against the face.
                    let foot = (ground.patches)
                        .nearest(place(t), reach + z.abs() + largest(&ground.room))?;
                    (foot.distance <= reach + z.abs() + ground.room[foot.patch])
                        .then_some(foot.patch)
                };
                let there = stretches(16, find);
                let parts = if there.is_empty() {
                    1
                } else {
                    self.on_the_other(self.edge_length(e, k), &there, &ground)
                };
                let ends = std::iter::once(0.0).chain(there.iter().map(|x| x.1));
                let next = there.iter().map(|x| x.0).chain([1.0]);
                for (t, w) in ends.zip(next).filter(|x| x.0 < x.1).flat_map(points) {
                    let w = w * self.edge_length(e, k) * wz * thick;
                    for (name, hat) in on_line(corners, 3 * e + k, parts, t) {
                        gather.beside(name, w * hat);
                    }
                }
                for (from, to, patch) in there {
                    for (t, w) in points((from, to)) {
                        let (rs, way) = on_edge(k, t);
                        // Where the sheet comes out of the solid, if the edge is inside it.
                        let (first, m) = match out_at(t).foot {
                            None => self.thin.shell_motion(&mut shells, e, rs)?,
                            Some(foot) => {
                                self.buried(&own, (k, t), foot.at, &whole, &mut out.buried);
                                out.shells.insert(whole.elements[foot.patch]);
                                let at = whole.elements[foot.patch];
                                self.thin.shell_motion(&mut shells, at, foot.rs)?
                            }
                        };
                        let (_, [dr, ds]) = own.point(rs);
                        let run: Point = std::array::from_fn(|c| way[0] * dr[c] + way[1] * ds[c]);
                        let Some(tangent) = unit(run) else { continue };
                        let w = w * norm(run) * wz * thick;
                        let x = add_scaled(m.at, z, m.normal);
                        let (on, _, _) = ground.patches.list[patch].nearest(x);
                        let (second, o) =
                            (self.thin).motion_on(&ground, &mut shells, patch, on, self.tm)?;
                        // The solid has no turns, so the whole arm is the sheet's.
                        let arm = sub(o.at, m.at);
                        let out_of = cross(tangent, m.normal);
                        let nothing = [0.0; 3];
                        let rows: Vec<([Vec<f64>; 2], f64)> = (AXES.iter())
                            .map(|d| ([along(&m, *d, arm), less(along(&o, *d, nothing))], 1.0))
                            .chain(
                                [out_of, tangent]
                                    .map(|d| ([along(&m, d, arm), less(along(&o, d, nothing))], z)),
                            )
                            .collect();
                        let hole = out_at(t);
                        let own_sunk = soft.map(|soft| Sunk {
                            // See the text of `super::sunk` on draft elements.
                            short: if draft && hole.foot.is_some() {
                                0.0
                            } else {
                                hole.short
                            },
                            up: hole.up,
                            normal: m.normal,
                            arm,
                            arm_across: arm.map(|c| c * z),
                            out: out_of,
                            thick,
                            soft,
                        });
                        for (name, hat) in on_line(corners, 3 * e + k, parts, t) {
                            gather.weigh(name, w * hat, x);
                            if let Some(s) = &own_sunk {
                                gather.weigh_sunk(name, w * hat, (e, bend), s);
                            }
                            for (i, ([p, q], by)) in rows.iter().enumerate() {
                                Self::add(
                                    &mut gather,
                                    (name, i, w * hat * by),
                                    (&first, p),
                                    (&second, q),
                                    swapped,
                                );
                            }
                        }
                        middle.add(w / thick, x);
                        out.points.push(x);
                        out.reach = out.reach.max(thick);
                        out.shells.insert(e);
                        out.solids.extend(&second);
                    }
                    (e_min, t_min) = (e_min.min(young), t_min.min(thick));
                    h_min = h_min.min(self.edge_length(e, k));
                }
            }
        }
        // ∫ψ is an area here, the length times the thickness t. A movement δ makes g = δ ∫ψ, and its
        // energy should be ½ K δ² per length: k = K/(t ∫ψ). A turn ω makes g = ω t²/12 ∫ψ.
        let u = STIFF * e_min * (t_min / h_min).min(1.0);
        let turn = STIFF * e_min * t_min * t_min;
        let holds = gather.holds(|i, whole| {
            if i < 3 {
                u / (whole * t_min)
            } else {
                turn / (whole * t_min) * (12.0 / (t_min * t_min)).powi(2)
            }
        });
        out.holds = holds;
        out.length = middle.size;
        out.centre = middle.at();
        Ok(out)
    }

    /// The pads below the corners of the sheets of `ground`, on the side of `other`; and whether one
    /// of them goes on as a thicker one there, with a step.
    fn below_corners(&self, ground: &Ground, other: &Ground) -> (Vec<BelowCorner>, bool) {
        let (mut out, mut step) = (Vec::new(), false);
        if ground.elements.is_empty() {
            return (out, step);
        }
        let shells = &self.mesh().shells;
        let own: BTreeSet<usize> = ground.elements.iter().copied().collect();
        let mut at: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
        for (e, t) in shells.tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                at.entry([a.min(b), a.max(b)]).or_default().push((e, k));
            }
        }
        // The normal of a sheet at an edge, the way from the edge into the sheet, and the edge's middle.
        let look = |(e, k): (usize, usize)| -> Option<(Point, Point, Point)> {
            let (x, n) = self.thin.middle_of(e)?;
            let (i, j) = (k, (k + 1) % 3);
            let normal = unit(add_scaled(n[i], 1.0, n[j]))?;
            let tangent = unit(sub(x[j], x[i]))?;
            let half: Point = std::array::from_fn(|c| 0.5 * (x[i][c] + x[j][c]));
            let into = unit(cross(normal, tangent))?;
            let side = dot(into, sub(x[(k + 2) % 3], half));
            Some((normal, into.map(|v| v * side.signum()), half))
        };
        for (_, there) in at.iter().filter(|(_, l)| l.len() > 1) {
            for here in there.iter().filter(|(e, _)| own.contains(e)) {
                let Some((n, into, middle)) = look(*here) else {
                    continue;
                };
                let t = self.thin.sheet_of(here.0).0;
                // Not at a fold whose middles do not meet (`super::middles`, `kept`).
                let ends = [here.1, (here.1 + 1) % 3];
                let nodes = shells.tris[here.0];
                let meets = self.thin.middle_of(here.0).is_some_and(|(x, _)| {
                    let near = if self.thin.in_wedge(here.0) { 0.5 } else { 0.1 };
                    (ends.iter()).all(|k| norm(sub(x[*k], self.thin.points[nodes[*k]])) < near * t)
                });
                let near = other
                    .patches
                    .nearest(middle, self.far + t + largest(&other.room));
                let thicker = |x: &(usize, usize)| {
                    let own = self.thin.middle_of(here.0).map(|m| m.0[here.1]);
                    let apart = self.thin.middle_of(x.0).is_some_and(|(y, _)| {
                        let next = shells.tris[x.0].iter().position(|m| *m == nodes[here.1]);
                        next.zip(own)
                            .is_some_and(|(k, own)| norm(sub(y[k], own)) > 0.1 * t)
                    });
                    apart
                        && self.thin.sheet_of(x.0).0 > STEP * t
                        && look(*x).is_some_and(|(m, ..)| dot(m, n).abs() > 0.7)
                };
                step |= near.is_some() && there.iter().any(thicker);
                let Some(foot) = near.filter(|_| meets) else {
                    continue;
                };
                // To the side of the other part.
                let to = n.map(|v| v * dot(sub(foot.at, middle), n).signum());
                let others: Vec<_> = (there.iter().filter(|x| *x != here))
                    .filter_map(|x| Some((look(*x)?, self.thin.sheet_of(x.0).0)))
                    .collect();
                // How far the corner reaches into a sheet that leaves the fold this way.
                let reach = |into: Point| {
                    (others.iter())
                        .filter_map(|((_, w, _), other)| {
                            let (cos, sin) = (-dot(*w, into), -dot(*w, to));
                            let far = (0.5 * other - 0.5 * t * cos) / sin;
                            (sin > 0.1).then(|| far.clamp(0.0, 0.5 * (t + other)))
                        })
                        .fold(0.0, f64::max)
                };
                let far = reach(into);
                if far <= 1e-6 * t {
                    continue;
                }
                // Whether the sheet goes on behind the edge.
                let behind = (there.iter().filter(|x| *x != here)).find(|x| {
                    look(**x).is_some_and(|(m, w, _)| dot(m, n).abs() > 0.995 && dot(w, into) < 0.0)
                });
                let face = |e: usize| 1 + shells.faces.partition_point(|f| f.elements.end <= e);
                let (from, back, name) = match behind {
                    // The other half of the pad is that of the sheet there.
                    Some((e, _)) => (0.0, reach(into.map(|v| -v)), face(*e)),
                    None => (-far, far, 0),
                };
                let thin = others.iter().map(|x| x.1).fold(t, f64::min);
                // Places beside the pad, up to one thickness of this sheet.
                const LOOKS: usize = 16;
                let on = |k: usize| {
                    let by = far + (k as f64 + 0.5) / LOOKS as f64 * t;
                    let x = add_scaled(middle, by, into);
                    let near = |g: &Ground, reach: f64| {
                        let foot = g.patches.nearest(x, reach + largest(&g.room));
                        foot.is_some_and(|f| f.distance <= reach + g.room[f.patch])
                    };
                    near(ground, 0.1 * t) && near(other, self.far)
                };
                let goes_on = (0..LOOKS).filter(|k| on(*k)).count() as f64 / LOOKS as f64;
                // Those that stand up, not a sheet that goes on behind. A gentle fold between two
                // thicknesses is calculated as a wedge, and is not worse.
                let worse = (others.iter())
                    .filter(|((_, w, _), _)| dot(*w, to).abs() > 0.1)
                    .filter(|_| !self.thin.in_wedge(here.0))
                    .map(|((_, w, _), other)| worse(t / other, dot(*w, into)))
                    .fold(Worse::Usual, Worse::max);
                out.push(BelowCorner {
                    worse,
                    thin,
                    goes_on,
                    element: here.0,
                    edge: here.1,
                    into,
                    reach: [from, far],
                    behind: back,
                    sides: [name, face(here.0)],
                });
            }
        }
        (out, step)
    }

    /// Faces of sheets on faces of sheets or solids.
    fn faces(&self, a: &Side, b: &Side) -> Result<SheetTie, SolveError> {
        let ground = |s: &Side| -> Result<Ground, SolveError> {
            match s {
                Side::Sheets(list) => {
                    // The other sheet of a gentle fold can lie on the other part too (`super::wedges`).
                    let mut list = list.clone();
                    list.extend(self.thin.beside_in_wedges(&list));
                    Ok(self.thin.sheets_as_ground(list))
                }
                Side::Solid(tris) => self.thin.solids_as_ground(tris, self.tm),
                _ => Err(SolveError::EmptyTarget(self.joint.name.clone())),
            }
        };
        let (mut ga, mut gb) = (ground(a)?, ground(b)?);
        let ((on_a, step_a), (on_b, step_b)) =
            (self.below_corners(&ga, &gb), self.below_corners(&gb, &ga));
        let corners = !(on_a.is_empty() && on_b.is_empty());
        let worse = (on_a.iter().chain(&on_b).map(|c| c.worse)).fold(Worse::Usual, Worse::max);
        ga.add_pads(on_a);
        gb.add_pads(on_b);
        // The hats are those of the smaller elements, whichever side comes first.
        let mean = |g: &Ground| {
            // Without the pads below corners.
            let count = g.patches.list.len() - g.pads.len();
            let all: f64 = g.patches.list[..count].iter().map(flat_area).sum();
            all / count.max(1) as f64
        };
        let swapped = mean(&gb) < (1.0 - 1e-9) * mean(&ga);
        let (own, other) = if swapped { (&gb, &ga) } else { (&ga, &gb) };
        let sliding = self.joint.kind == JointKind::Sliding;
        let both_sheets = !own.elements.is_empty() && !other.elements.is_empty();
        let mut shells = ShellCache::default();
        let mut gather = Gather::default();
        let mut middle = Middle::default();
        let mut out = self.tie(Vec::new(), &middle);
        let (mut e_min, mut t_min) = (self.e_solid.unwrap_or(f64::INFINITY), f64::INFINITY);
        let mut h_min = f64::INFINITY;
        // The size of the elements that have only pads on the other side.
        let mut h_pads = f64::INFINITY;
        let deepest = (self.thin.wedges.thick.values())
            .flat_map(|x| x.1)
            .fold(0.0, f64::max);
        let reach = self.far + 0.5 * deepest + largest(&own.room) + largest(&other.room);
        let boxes: Vec<(Point, Point)> = (other.patches.list.iter())
            .map(|p| grown(&p.at, reach))
            .collect();
        let grid = Grid::new(&boxes, reach);
        let corner_of = |i: usize| -> [usize; 3] {
            match own.elements.get(i) {
                Some(e) => self.mesh().shells.tris[*e],
                None => own.corners[i],
            }
        };
        let (own_grid, other_grid) = (own.pad_grid(), other.pad_grid());
        for (i, patch) in own.patches.list.iter().enumerate() {
            let own_pads = own.pads_on(own_grid.as_ref(), i);
            let [p, q, r] = [patch.at[0], patch.at[1], patch.at[2]];
            let (e1, e2) = (sub(q, p), sub(r, p));
            let normal = cross(e1, e2);
            let nn = dot(normal, normal);
            let near = grown(&patch.at, 0.0);
            let mut there = grid.near(near);
            there.retain(|j| {
                let (lo, hi) = boxes[*j];
                (0..3).all(|k| lo[k] <= near.1[k] && hi[k] >= near.0[k])
            });
            let sides: f64 = there.iter().map(|j| side(&other.patches.list[*j])).sum();
            let other_side = sides / there.len().max(1) as f64;
            let parts = parts(side(patch), other_side, MANY_ON_FACES, SPAN_ON_FACES);
            for j in there {
                let over = &other.patches.list[j];
                let across = cross(sub(over.at[1], over.at[0]), sub(over.at[2], over.at[0]));
                let c = dot(normal, across) / (nn.sqrt() * norm(across));
                if c.is_nan() || c.abs() < 0.5 {
                    continue;
                }
                // Another triangle in (r, s) of this one, seen along its normal.
                let seen_here = |over: &Patch| {
                    [0, 1, 2].map(|k| {
                        let d = sub(over.at[k], p);
                        [
                            dot(cross(d, e2), normal) / nn,
                            dot(cross(e1, d), normal) / nn,
                        ]
                    })
                };
                let mut seen = seen_here(over);
                if c < 0.0 {
                    seen.reverse();
                }
                // Without the places on pads, which have patches of their own.
                let mut left = vec![clip(seen)];
                let other_pads = other.pads_on(other_grid.as_ref(), j);
                let pads = (own_pads.iter().map(|k| &own.patches.list[*k]))
                    .chain(other_pads.iter().map(|k| &other.patches.list[*k]));
                for pad in pads {
                    let less = seen_here(pad);
                    left = (left.into_iter())
                        .filter(|p| p.len() > 2)
                        .flat_map(|p| without(p, less))
                        .collect();
                }
                let pieces = left.iter().flat_map(|poly| {
                    (1..poly.len().saturating_sub(1)).map(|k| [poly[0], poly[k], poly[k + 1]])
                });
                for c in pieces {
                    let part = (c[1][0] - c[0][0]) * (c[2][1] - c[0][1])
                        - (c[1][1] - c[0][1]) * (c[2][0] - c[0][0]);
                    if part.is_nan() || part <= 1e-14 {
                        continue;
                    }
                    for (l, w) in crate::loads::tri_rule() {
                        let rs: [f64; 2] = std::array::from_fn(|i| {
                            l[0] * c[0][i] + l[1] * c[1][i] + l[2] * c[2][i]
                        });
                        let (first, m) = (self.thin).motion_on(own, &mut shells, i, rs, self.tm)?;
                        let (_, [dr, ds]) = patch.point(rs);
                        let w = w * part * norm(cross(dr, ds));
                        let (on, _, d) = over.nearest(m.at);
                        let mut far = self.far;
                        // In a wedge the thickness changes, so it is the gap of the materials that counts.
                        let deep = |g: &Ground, i: usize, rs: [f64; 2]| {
                            let e = *g.elements.get(i)?;
                            // A pad goes on as thick as the sheet is at the fold.
                            let at = |p: &Pad| on_edge(p.edge, between(&p.along, rs)).0;
                            Some((e, self.thin.half_at(e, g.pad(i).map_or(rs, at))?))
                        };
                        let halves = [deep(own, i, rs), deep(other, j, on)];
                        if halves.iter().flatten().any(|(e, _)| self.thin.in_wedge(*e)) {
                            far = halves.iter().flatten().map(|x| x.1).sum::<f64>() + self.limit;
                        }
                        if d > far + own.room[i] + other.room[j] {
                            continue;
                        }
                        let (second, o) =
                            (self.thin).motion_on(other, &mut shells, j, on, self.tm)?;
                        // Where the layers touch: by their thicknesses between the middles.
                        let thick = |g: &Ground, i: usize| {
                            g.elements.get(i).map_or(0.0, |e| self.thin.sheet_of(*e).0)
                        };
                        let (ta, tb) = (thick(own, i), thick(other, j));
                        let share = if ta + tb > 0.0 { ta / (ta + tb) } else { 0.5 };
                        let place = add_scaled(m.at, share, sub(o.at, m.at));
                        let arms = [sub(place, m.at), sub(place, o.at)];
                        let mut rows: Vec<[Vec<f64>; 2]> = Vec::new();
                        // From the own side to the other one, so that a push is above zero.
                        let towards = match dot(m.normal, sub(o.at, m.at)) < 0.0 {
                            true => m.normal.map(|v| -v),
                            false => m.normal,
                        };
                        let directions = if sliding {
                            vec![towards]
                        } else {
                            AXES.to_vec()
                        };
                        for d in &directions {
                            rows.push([along(&m, *d, arms[0]), less(along(&o, *d, arms[1]))]);
                        }
                        let directions = directions.len();
                        if both_sheets && !sliding {
                            for d in AXES {
                                // In the sheet only: about its normal there is nothing to hold.
                                let d = add_scaled(d, -dot(d, m.normal), m.normal);
                                rows.push([about(&m, d), less(about(&o, d))]);
                            }
                        }
                        // On a pad its own hats, whichever side it is on.
                        let pad = match (own.pad(i), other.pad(j)) {
                            (Some(pad), _) => {
                                let hats = pad.hats(own.elements[i], rs, self, other_side);
                                Some((hats, pad, side(over)))
                            }
                            (None, Some(pad)) => {
                                let hats = pad.hats(other.elements[j], on, self, side(patch));
                                Some((hats, pad, side(patch)))
                            }
                            _ => None,
                        };
                        let held = rows.len();
                        let hats = match pad {
                            Some(((hats, s), pad, h)) => {
                                // The turn of the pad: the first moment of the opening across it.
                                for i in 0..directions {
                                    let moment = |r: &Vec<f64>| r.iter().map(|v| s * v).collect();
                                    rows.push(rows[i].each_ref().map(moment));
                                }
                                for (name, hat) in &hats {
                                    gather.weigh_pad(*name, w * hat, [s, h], pad, held);
                                }
                                hats
                            }
                            None => on_face(corner_of(i), i, parts, rs).to_vec(),
                        };
                        for (name, hat) in hats {
                            gather.weigh(name, w * hat, place);
                            for (n, [x, y]) in rows.iter().enumerate() {
                                Self::add(
                                    &mut gather,
                                    (name, n, w * hat),
                                    (&first, x),
                                    (&second, y),
                                    swapped,
                                );
                            }
                        }
                        middle.add(w, place);
                        for (g, i, nodes) in [(own, i, &first), (other, j, &second)] {
                            match g.elements.get(i) {
                                Some(e) => {
                                    let (t, young) = self.thin.sheet_of(*e);
                                    (e_min, t_min) = (e_min.min(young), t_min.min(t));
                                    out.shells.insert(*e);
                                }
                                None => out.solids.extend(nodes.iter()),
                            }
                        }
                        match own.pad(i) {
                            None => h_min = h_min.min(flat_area(patch).sqrt()),
                            Some(_) => {
                                let of = own.elements.iter().position(|e| *e == own.elements[i]);
                                let size = of.map(|k| flat_area(&own.patches.list[k]).sqrt());
                                h_pads = h_pads.min(size.unwrap_or(f64::INFINITY));
                            }
                        }
                    }
                }
            }
        }
        // Only the corner of a sheet can be on the other part (the end of a block below an upright).
        let h_min = if h_min.is_finite() { h_min } else { h_pads };
        let u = STIFF * e_min * (t_min / (h_min * h_min)).min(1.0 / h_min);
        let turn = STIFF * e_min * t_min.powi(3) / (12.0 * h_min * h_min);
        let held = if sliding { 1 } else { 3 };
        let pads = (gather.hats.iter_mut()).filter(|(name, sum)| name[0] >= PADS && sum.size > 0.0);
        pads.for_each(|(_, sum)| sum.centre());
        let narrow = (gather.hats.iter())
            .filter(|(name, sum)| name[0] >= PADS && sum.size > 0.0)
            .any(|(_, sum)| sum.is_narrow());
        let e_solid = self.e_solid;
        out.holds = gather.holds_by(|name, i, sum| {
            if name[0] >= PADS && (i < held || i >= sum.held) {
                sum.pad_stiffness(i < held, u, e_solid)
            } else if i < held {
                u / sum.size
            } else {
                turn / sum.size
            }
        });
        out.area = middle.size;
        out.sliding = sliding;
        out.on_faces = true;
        if corners {
            // Measured against solids: docs/BENCHMARKS.md, section 20.
            let why = "because the sheet below is the thicker one or the angle between the two is below 90°.";
            let much = match worse {
                Worse::Usual => "Pushed across its bend it moves about 5 % too far if it is 10 times as long as it is \
                                 thick, more if it is shorter and less if it is longer."
                    .to_string(),
                Worse::By(percent) => format!(
                    "Pushed across its bend it moves {} too far if it is 13 times as long as it is thick, and more if \
                     it is shorter, {why}{}",
                    match percent {
                        10 => "about 10 %".to_string(),
                        _ => format!("up to about {percent} %"),
                    },
                    if percent > 10 { " Calculate the part as a solid if that matters." } else { "" }
                ),
                Worse::Most => format!(
                    "Pushed across its bend it moves much too far, by a quarter to a half or more, {why} Calculate the \
                     part as a solid."
                ),
            };
            out.notes.push(format!(
                "Joint '{}': a sheet has a corner on this joint. The part of it that stands up there does not \
                 move just as far as in a solid. {much} Pushed along its bend, or if the angle is well above \
                 90°, it can also move up to about 5 % too little.",
                self.joint.name
            ));
        }
        if narrow {
            out.notes.push(format!(
                "Joint '{}': only a narrow strip below the corner of a sheet is on the other part. How much \
                 the corner turns there is not exact: the movement can be up to a quarter too small. Use \
                 smaller elements there, or let the sheet lie on more of the other part.",
                self.joint.name
            ));
        }
        if step_a || step_b {
            out.notes.push(format!(
                "Joint '{}': a sheet on this joint goes on as a thicker one, with a step. The thin one bends and \
                 shears right beside the step in a way that sheets do not show, so the thicker one can move up to a \
                 fifth too little, and with elements larger than about twice the thickness also a fifth too much.",
                self.joint.name
            ));
        }
        out.spread = if t_min.is_finite() {
            0.5 * t_min * t_min
        } else {
            0.0
        };
        out.centre = middle.at();
        Ok(out)
    }

    /// For every patch the size of the elements at its corners: the mean of those that meet there. It goes on
    /// evenly from one element to the next, so it is the same whichever of two is taken on their common edge.
    fn sizes_at_corners(&self, ground: &Ground) -> Vec<[f64; 3]> {
        let corners = |patch: usize| self.mesh().shells.tris[ground.elements[patch]];
        let mut at: HashMap<usize, (f64, f64)> = HashMap::new();
        for (i, p) in ground.patches.list.iter().enumerate() {
            for n in corners(i) {
                let sum = at.entry(n).or_default();
                *sum = (sum.0 + side(p), sum.1 + 1.0);
            }
        }
        let size = |n: usize| at.get(&n).map_or(0.0, |(sum, count)| sum / count);
        (0..ground.patches.list.len())
            .map(|i| corners(i).map(size))
            .collect()
    }

    /// Beams along the middles of sheets.
    fn beams_on_sheet(
        &self,
        rods: &[usize],
        ground: &Ground,
        swapped: bool,
    ) -> Result<SheetTie, SolveError> {
        let mut shells = ShellCache::default();
        let mut gather = Gather::default();
        let mut middle = Middle::default();
        let mut used = BTreeSet::new();
        let (mut e_min, mut t_min, mut h_min) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
        // The elements of the sheet below each element of the beams, and its length in hats.
        let per_side = if self.mesh().shells.tri_mid.is_empty() {
            1.0
        } else {
            2.0
        };
        let sizes = self.sizes_at_corners(ground);
        let mut below = Vec::with_capacity(rods.len());
        let mut elements = Vec::with_capacity(rods.len());
        for &r in rods {
            let rod = &self.thin.rods[r];
            if rod.hinges != [false; 2] {
                return Err(SolveError::NotSupported(format!(
                    "Joint '{}': beam {} has a hinge at an end and lies along the shell. Take out \
                     the hinge, or switch the joint off.",
                    self.joint.name, rod.id.0
                )));
            }
            let ends = rod.nodes.map(|n| self.mesh().nodes[n]);
            let at = |t: f64| add_scaled(ends[0], t, sub(ends[1], ends[0]));
            let find = |t: f64| {
                let mut foot = (ground.patches).nearest(at(t), self.far + largest(&ground.room))?;
                // Below a beam on a fold, or on a round sheet of flat elements, the nearest place can be on the
                // edge of two of them, over a length. The last digit must not say which: the turns differ.
                let same = foot.distance + SAME * side(&ground.patches.list[foot.patch]);
                while let Some(first) = (ground.patches).nearest_of(at(t), same, |p| p < foot.patch)
                {
                    foot = first;
                }
                (foot.distance <= self.far + ground.room[foot.patch]).then_some(foot.patch)
            };
            let there = stretches(16, find);
            // Counted with the elements at each place, so that a hat suits those that it lies on.
            let mut hats = 0.0;
            let mut on: Vec<(f64, f64)> = Vec::new();
            for &(from, to, patch) in &there {
                for (t, w) in points((from, to)) {
                    let ([r, s], _, _) = ground.patches.list[patch].nearest(at(t));
                    let size = between(&sizes[patch], [r, s]);
                    hats += w * rod.beam.length * per_side / (APART * size);
                }
                match on.last_mut().filter(|l| from - l.1 < 1e-8) {
                    Some(last) => last.1 = to,
                    None => on.push((from, to)),
                }
            }
            elements.push(hats::Element {
                nodes: rod.nodes,
                length: rod.beam.length,
                on,
                hats,
            });
            below.push(there);
        }
        let layout = hats::layout(&elements, &self.mesh().nodes);
        // One with a rest of the run that is shorter than a hat is as stiff as a whole one.
        for s in &layout.segments {
            h_min = h_min.min(s.length / s.hats.min(1.0));
        }
        for piece in &layout.pieces {
            let rod = &self.thin.rods[rods[piece.element]];
            let ends = rod.nodes.map(|n| self.mesh().nodes[n]);
            let nodes = self.thin.group(&rod.nodes);
            let segment = &layout.segments[piece.segment];
            // How many elements of the sheet it is long.
            let sides = segment.hats * APART / per_side;
            let parts = parts(sides, 1.0, MANY, SPAN);
            for &(from, to, patch) in &below[piece.element] {
                let (from, to) = (from.max(piece.from), to.min(piece.to));
                if from >= to {
                    continue;
                }
                for (t, w) in points((from, to)) {
                    let m = rod.beam.motion(ends, t);
                    let w = w * rod.beam.length;
                    let (place, _, _) = ground.patches.list[patch].nearest(m.at);
                    let (second, o) =
                        (self.thin).motion_on(ground, &mut shells, patch, place, self.tm)?;
                    // On the middle of the sheet, so that the arm is the beam's.
                    let arm = sub(o.at, m.at);
                    let moves = AXES.map(|d| [along(&m, d, arm), less(along(&o, d, [0.0; 3]))]);
                    let turn_about = |d: Point| [about(&m, d), less(about(&o, d))];
                    // Along the line, not along the element: the beams of a line may be drawn
                    // against each other.
                    let way = if layout.against[piece.element] {
                        m.normal.map(|v| -v)
                    } else {
                        m.normal
                    };
                    let turn = turn_about(way);
                    let share = (t - piece.from) / (piece.to - piece.from);
                    let t = piece.at[0] + share * (piece.at[1] - piece.at[0]);
                    for (name, hat) in on_line(segment.ends, piece.segment, parts, t) {
                        gather.weigh(name, w * hat, o.at);
                        let mut add = |i: usize, w: f64, [p, q]: &[Vec<f64>; 2]| {
                            let hat = (name, i, w);
                            Self::add(&mut gather, hat, (&nodes, p), (&second, q), swapped);
                        };
                        (moves.iter().enumerate()).for_each(|(i, row)| add(i, w * hat, row));
                        if name[0] != 0 || !layout.shared.contains(&name[1]) {
                            add(3, w * hat, &turn);
                            continue;
                        }
                        // Where lines meet each has its own direction, and either sign of it would do. So
                        // the turn is held as the vector (⟦θ⟧·a) a, which is the same for both.
                        for (c, part) in way.iter().enumerate().filter(|(_, v)| v.abs() > 1e-6) {
                            add(3 + c, w * hat * part, &turn);
                        }
                    }
                    middle.add(w, o.at);
                    let on = ground.elements[patch];
                    used.insert(on);
                    let (t, young) = self.thin.sheet_of(on);
                    (e_min, t_min) = (e_min.min(young), t_min.min(t));
                }
            }
        }
        let u = STIFF * e_min * t_min / h_min;
        let turn = STIFF * e_min * t_min.powi(3) / (12.0 * h_min);
        let holds = gather.holds(|i, whole| if i < 3 { u / whole } else { turn / whole });
        let mut out = self.tie(holds, &middle);
        out.length = middle.size;
        out.rods = rods.iter().copied().collect();
        out.shells = used;
        Ok(out)
    }

    /// The mean movement and the mean turn of places on a sheet, with their weights, held at the end of a
    /// beam; `own`: its nodes.
    fn mean_hold(
        &self,
        places: &[&(f64, Vec<usize>, Motion)],
        own: [usize; 2],
        end: Point,
        (u, thick): (f64, f64),
        swapped: bool,
    ) -> Result<Vec<Hold>, SolveError> {
        let on: f64 = places.iter().map(|p| p.0).sum();
        let mut centre = [0.0; 3];
        for (w, _, m) in places {
            centre = add_scaled(centre, w / on, m.at);
        }
        let j = turning(places.iter().map(|(w, _, m)| (w / on, sub(m.at, centre))));
        let inverse = crate::orthotropic::invert(&j)
            .ok_or_else(|| SolveError::Numerical("a beam end on a sheet has no size.".into()))?;
        let mut gather = Gather::default();
        gather.weigh([0; 3], 1.0, centre);
        let arm = sub(centre, end);
        for (c, d) in AXES.iter().enumerate() {
            // u + θ × arm, and θ, of the beam.
            let t = cross(arm, *d);
            let move_ = [d[0], d[1], d[2], t[0], t[1], t[2]];
            let turn = [0.0, 0.0, 0.0, d[0], d[1], d[2]];
            let nothing: (&[usize], &[f64]) = (&[], &[]);
            let name = [0; 3];
            Self::add(
                &mut gather,
                (name, c, 1.0),
                (&own, &move_),
                nothing,
                swapped,
            );
            Self::add(
                &mut gather,
                (name, 3 + c, 1.0),
                (&own, &turn),
                nothing,
                swapped,
            );
            for (w, nodes, m) in places {
                let r = sub(m.at, centre);
                let row = along(m, *d, [0.0; 3]);
                Self::add(
                    &mut gather,
                    (name, c, -w / on),
                    nothing,
                    (nodes, &row),
                    swapped,
                );
                // d · J⁻¹ (r × u) = u · ((J⁻¹ d) × r)
                let way = cross(inverse[c], r);
                let row = along(m, way, [0.0; 3]);
                Self::add(
                    &mut gather,
                    (name, 3 + c, -w / on),
                    nothing,
                    (nodes, &row),
                    swapped,
                );
            }
        }
        // A turn on an arm of the section.
        let spread = (j[0][0] + j[1][1] + j[2][2]) / 2.0;
        let turn = u * spread.max(thick * thick);
        Ok(gather.holds(|i, _| if i < 3 { u } else { turn }))
    }

    /// The ends of beams on the middles of sheets.
    fn ends_on_sheet(
        &self,
        ends: &[(BeamPointId, usize)],
        ground: &Ground,
        swapped: bool,
    ) -> Result<SheetTie, SolveError> {
        let mut shells = ShellCache::default();
        let mut middle = Middle::default();
        let mut out = self.tie(Vec::new(), &middle);
        for (id, node) in ends {
            let end = self.mesh().nodes[*node];
            // The places on the sheet below the material of every section that ends here.
            let mut places: Vec<(f64, usize, [f64; 2])> = Vec::new();
            // For each its rod and its place in the section.
            let mut on_section: Vec<(usize, [f64; 2])> = Vec::new();
            let mut rods = 0;
            let mut wide = 0.0_f64;
            let mut whole = 0.0;
            for frame in &self.thin.frames {
                for i in frame.rods.clone() {
                    let r = &self.thin.rods[i];
                    if !r.nodes.contains(node) {
                        continue;
                    }
                    // The other pieces of the beam that are near too.
                    let near = 3.0 * frame.sections[r.section].reach();
                    out.rods.extend(frame.rods.clone().filter(|k| {
                        let o = &self.thin.rods[*k];
                        let far = |n: usize| norm(sub(self.mesh().nodes[n], end));
                        o.id == r.id && o.nodes.into_iter().any(|n| far(n) <= near)
                    }));
                    let shape = &frame.sections[r.section].section.shape;
                    let [x, y, z] = r.beam.axes;
                    let size = frame.sections[r.section].reach();
                    let normal = ground.patches.nearest(end, self.far + size).map(|f| {
                        let (_, [a, b]) = ground.patches.list[f.patch].point(f.rs);
                        unit(cross(a, b)).unwrap_or(x)
                    });
                    let Some(normal) = normal else { continue };
                    // Along the beam, or straight down for one that runs flat.
                    let way = if dot(x, normal).abs() > 0.5 {
                        x
                    } else {
                        normal
                    };
                    rods += 1;
                    wide = wide.max(2.0 * size);
                    let reach = 2.0 * (self.far + size);
                    // The shortest side of an element there.
                    let step = (ground.elements.iter().zip(&ground.patches.list))
                        .filter(|(_, p)| {
                            let (lo, hi) = grown(&p.at, size);
                            (0..3).all(|k| lo[k] <= end[k] + self.far && end[k] - self.far <= hi[k])
                        })
                        .flat_map(|(e, _)| [0, 1, 2].map(|k| self.edge_length(*e, k)))
                        .fold(size, f64::min);
                    for ([py, pz], area) in section_points(shape, step) {
                        whole += area;
                        let p = add_scaled(add_scaled(end, py, y), pz, z);
                        // The nearest crossing on either side.
                        let hit = [1.0, -1.0].map(|s| {
                            let d = way.map(|c| s * c);
                            ground.patches.first_crossing(p, d, reach)
                        });
                        let best = match hit {
                            [Some(a), Some(b)] => {
                                Some(if a.0 <= b.0 { (a, 1.0) } else { (b, -1.0) })
                            }
                            [Some(a), None] => Some((a, 1.0)),
                            [None, Some(b)] => Some((b, -1.0)),
                            [None, None] => None,
                        };
                        if let Some(((far, patch), s)) = best {
                            let x = add_scaled(p, s * far, way);
                            let rs = ground.patches.list[patch].nearest(x).0;
                            places.push((area, patch, rs));
                            on_section.push((rods, [py, pz]));
                        }
                    }
                }
            }
            let on: f64 = places.iter().map(|p| p.0).sum();
            if whole.is_nan() || whole <= 0.0 || on < LEAST_ON * whole {
                return Err(SolveError::NotSupported(format!(
                    "Joint '{}': the cross-section at point {} of the beams is not on the sheet. \
                     Move the point, or take the joint out.",
                    self.joint.name, id.0
                )));
            }
            if on < MOSTLY_ON * whole {
                out.notes.push(format!(
                    "Joint '{}': only {:.0} % of the cross-section at point {} is on the sheet; the \
                     rest hangs over an edge or a hole. All its force goes into what is there.",
                    self.joint.name,
                    100.0 * on / whole,
                    id.0
                ));
            }
            // The mean movement and turn of these places.
            let mut found = Vec::with_capacity(places.len());
            let mut hit = BTreeSet::new();
            let mut of = Vec::new();
            let mut centre = [0.0; 3];
            for (area, patch, rs) in places {
                let e = ground.elements[patch];
                let (nodes, m) = self.thin.shell_motion(&mut shells, e, rs)?;
                centre = add_scaled(centre, area / on, m.at);
                out.shells.insert(e);
                hit.insert(e);
                of.push(e);
                found.push((area / on, nodes, m));
            }
            let j = turning(found.iter().map(|(w, _, m)| (*w, sub(m.at, centre))));
            let own = [*node, self.thin.turn(*node)];
            let (mut e_min, mut t_max) = (f64::INFINITY, 0.0_f64);
            for (patch, _) in ground.elements.iter().enumerate() {
                let (t, young) = self.thin.sheet_of(ground.elements[patch]);
                (e_min, t_max) = (e_min.min(young), t_max.max(t));
            }
            // Against the sheet: E t for a movement.
            let u = STIFF * e_min * t_max;
            // How far apart the hats are, by the elements there.
            let edges = (hit.iter()).flat_map(|e| [0, 1, 2].map(|k| self.edge_length(*e, k)));
            let mean = edges.sum::<f64>() / (3 * hit.len()).max(1) as f64;
            let pitch = PITCH * mean;
            let mut g = Gather::default();
            let cells = (wide / pitch).ceil() as usize + 3;
            for ((w, nodes, m), (rod, at)) in found.iter().zip(&on_section) {
                let arm = sub(m.at, end);
                let [a, b] = at.map(|v| v / pitch + 0.5 * cells as f64);
                let (i, j) = (a.floor(), b.floor());
                for (di, wi) in [(0, 1.0 - (a - i)), (1, a - i)] {
                    for (dj, wj) in [(0, 1.0 - (b - j)), (1, b - j)] {
                        let hat = [*rod, i as usize + di, j as usize + dj];
                        let w = w * wi * wj;
                        g.weigh(hat, w, m.at);
                        for (c, d) in AXES.iter().enumerate() {
                            let t = cross(arm, *d);
                            let row = [d[0], d[1], d[2], t[0], t[1], t[2]];
                            let nothing: (&[usize], &[f64]) = (&[], &[]);
                            Self::add(&mut g, (hat, c, w), (&own, &row), nothing, swapped);
                            let row = along(m, *d, [0.0; 3]);
                            Self::add(&mut g, (hat, c, -w), nothing, (nodes, &row), swapped);
                        }
                    }
                }
            }
            let hats = g.holds(|_, whole| u / whole);
            let held = turning(hats.iter().map(|h| (h.size, sub(h.at, centre))));
            out.holds.extend(hats);
            if least_share(&held, &j) < TURNS_BY_HATS {
                // Few hats: the mean movement and turn, from all elements or a sample of them.
                let step = hit.len().div_ceil(SAMPLE).max(1);
                let some: BTreeSet<usize> = hit.iter().copied().step_by(step).collect();
                let sample = found.iter().zip(&of).filter(|(_, e)| some.contains(e));
                let sample: Vec<&(f64, Vec<usize>, Motion)> = sample.map(|x| x.0).collect();
                let mean = self.mean_hold(&sample, own, end, (u, t_max), swapped)?;
                out.holds.extend(mean);
            }
            if self.mesh().shells.tri_mid.is_empty() {
                out.notes.push(format!(
                    "Joint '{}': with draft elements the movement at the end of the beam can be more than \
                     10 % off. Use high-quality elements.",
                    self.joint.name
                ));
            }
            if mean > wide / LEAST_ACROSS {
                out.notes.push(format!(
                    "Joint '{}': the elements of the sheet are too large for the cross-section at \
                     point {} of the beams, so the movement there can be far off. Use elements smaller \
                     than {} there.",
                    self.joint.name,
                    id.0,
                    (self.units).value_text(Quantity::Length, wide / LEAST_ACROSS)
                ));
            }
            // The outline of the section and about one size of it round that.
            for s in &self.thin.shells {
                if !hit.iter().any(|e| s.elements.contains(e)) {
                    continue;
                }
                for e in s.elements.clone() {
                    let nodes = self.mesh().shells.nodes_of(e);
                    if (nodes.iter())
                        .any(|n| norm(sub(self.mesh().nodes[*n], centre)) <= 1.5 * wide)
                    {
                        out.shells.insert(e);
                    }
                }
            }
            middle.add(1.0, centre);
        }
        out.centre = middle.at();
        Ok(out)
    }
}

fn largest(list: &[f64]) -> f64 {
    list.iter().copied().fold(0.0, f64::max)
}

fn flat_area(p: &Patch) -> f64 {
    0.5 * norm(cross(sub(p.at[1], p.at[0]), sub(p.at[2], p.at[0])))
}

fn grown(at: &[Point], by: f64) -> (Point, Point) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in at {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k] - by);
            hi[k] = hi[k].max(p[k] + by);
        }
    }
    (lo, hi)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::section_values::SectionValues;

    /// The points of a cross-section have its area, its centre and its second moments, on the same
    /// axes and the same side as the beam's.
    #[test]
    fn points_of_sections_are_the_section() {
        use SectionShape::*;
        let shapes = [
            RoundBar { diameter: 20.0 },
            RoundTube {
                diameter: 20.0,
                wall: 2.0,
            },
            Rectangle {
                height: 30.0,
                width: 6.0,
            },
            RectangularTube {
                height: 40.0,
                width: 20.0,
                wall: 2.0,
            },
            ISection {
                height: 40.0,
                width: 30.0,
                web: 3.0,
                flange: 4.0,
            },
            Channel {
                height: 40.0,
                width: 20.0,
                web: 3.0,
                flange: 4.0,
            },
            Angle {
                height: 40.0,
                width: 25.0,
                thickness: 3.0,
            },
            TSection {
                height: 40.0,
                width: 30.0,
                web: 3.0,
                flange: 4.0,
            },
        ];
        for shape in shapes {
            let v = SectionValues::new(&shape, 0.3).unwrap();
            for step in [100.0, 1.3] {
                let list = section_points(&shape, step);
                let sum =
                    |f: &dyn Fn([f64; 2]) -> f64| list.iter().map(|(p, a)| a * f(*p)).sum::<f64>();
                let close = |what: &str, got: f64, want: f64, scale: f64| {
                    assert!(
                        (got - want).abs() < 1e-9 * scale,
                        "{shape:?} {what}: {got} {want}"
                    );
                };
                let i = v.second_moment_y + v.second_moment_z;
                close("area", sum(&|_| 1.0), v.area, v.area);
                close("centre", sum(&|p| p[0]).hypot(sum(&|p| p[1])), 0.0, v.area);
                close("I_y", sum(&|p| p[1] * p[1]), v.second_moment_y, i);
                close("I_z", sum(&|p| p[0] * p[0]), v.second_moment_z, i);
                close("I_yz", sum(&|p| p[0] * p[1]), v.product, i);
                // Which side is heavier: the outline goes as far as the points, and no farther.
                for k in 0..2 {
                    let reach = |sign: f64, at: &mut dyn Iterator<Item = f64>| {
                        at.map(|x| sign * x).fold(0.0, f64::max)
                    };
                    for sign in [1.0, -1.0] {
                        let outline = v.outline(&shape);
                        let real = reach(sign, &mut outline.iter().flatten().map(|p| p.at[k]));
                        let ours = reach(sign, &mut list.iter().map(|p| p.0[k]));
                        assert!(
                            ours <= real && ours > 0.75 * real,
                            "{shape:?}: {ours} of {real}"
                        );
                    }
                }
            }
        }
    }

    /// The hats of a divided element add up to 1 and to any straight line, also from one side of a
    /// smaller piece to the other.
    #[test]
    fn hats_add_up() {
        for parts in [1, 2, 5] {
            for i in 0..=40 {
                let t = f64::from(i) / 40.0;
                let at = |hat: Hat| match hat {
                    [0, 7, 0] => 0.0,
                    [0, 8, 0] => 1.0,
                    [1, 3, k] => k as f64 / parts as f64,
                    other => panic!("{other:?}"),
                };
                let hats = on_line([7, 8], 3, parts, t);
                assert!((hats.iter().map(|h| h.1).sum::<f64>() - 1.0).abs() < 1e-14);
                assert!((hats.iter().map(|h| h.1 * at(h.0)).sum::<f64>() - t).abs() < 1e-14);
                for j in 0..=(40 - i) {
                    let rs = [t, f64::from(j) / 40.0];
                    let at = |hat: Hat| match hat {
                        [0, k, 0] => [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]][k - 7],
                        [_, _, k] => {
                            [k / (parts + 2), k % (parts + 2)].map(|v| v as f64 / parts as f64)
                        }
                    };
                    let hats = on_face([7, 8, 9], 3, parts, rs);
                    assert!((hats.iter().map(|h| h.1).sum::<f64>() - 1.0).abs() < 1e-13);
                    for (k, want) in rs.into_iter().enumerate() {
                        let got: f64 = hats.iter().map(|h| h.1 * at(h.0)[k]).sum();
                        assert!((got - want).abs() < 1e-13, "{parts} {rs:?}: {got}");
                    }
                }
            }
        }
    }

    /// What is left of a triangle beside another one, and what both have in common, are the triangle.
    #[test]
    fn a_triangle_without_another_one() {
        let area = |p: &[[f64; 2]]| -> f64 {
            let next = |i: usize| p[(i + 1) % p.len()];
            (p.iter().enumerate())
                .map(|(i, a)| 0.5 * (a[0] * next(i)[1] - next(i)[0] * a[1]))
                .sum()
        };
        let whole = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        for less in [
            // Across it, inside it, round it, beside it, sharing an edge from outside, turned round.
            [[-0.2, 0.1], [2.0, 0.2], [-0.2, 0.4]],
            [[0.1, 0.1], [0.4, 0.1], [0.1, 0.4]],
            [[-1.0, -1.0], [5.0, -1.0], [-1.0, 5.0]],
            [[2.0, 2.0], [3.0, 2.0], [2.0, 3.0]],
            [[0.0, 0.0], [1.0, 0.0], [0.5, -1.0]],
            [[0.1, 0.4], [0.4, 0.1], [0.1, 0.1]],
        ] {
            let common = {
                let mut less = less;
                if area(&less) < 0.0 {
                    less.reverse();
                }
                area(&clip(less))
            };
            let left: f64 = without(whole.clone(), less).iter().map(|p| area(p)).sum();
            assert!(
                (left + common - 0.5).abs() < 1e-14,
                "{less:?}: {left} {common}"
            );
        }
    }

    /// Four hats at the corners of a square against the square itself; and a thin strip whose hats lie on
    /// its line resist no turn about it.
    #[test]
    fn the_share_of_the_turns() {
        let at = |x: f64, y: f64| (0.25, [x, y, 0.0]);
        let square =
            turning([at(1.0, 1.0), at(-1.0, 1.0), at(1.0, -1.0), at(-1.0, -1.0)].into_iter());
        let small =
            turning([at(0.5, 1.0), at(-0.5, 1.0), at(0.5, -1.0), at(-0.5, -1.0)].into_iter());
        assert!((least_share(&square, &square) - 1.0).abs() < 1e-14);
        assert!((least_share(&small, &square) - 0.25).abs() < 1e-14);
        let line = turning([at(0.0, 1.0), at(0.0, -1.0)].into_iter());
        assert!(least_share(&line, &square).abs() < 1e-14);
        assert!(least_share(&square, &line) < TURNS_BY_HATS);
    }

    #[test]
    fn sums_keep_the_digits_that_cancel() {
        let terms = [
            (1e8, 1e8),
            (1.0, 3.0),
            (-1e16, 1.0),
            (0.1, 1e10),
            (-1e9, 1.0),
        ];
        // The number written 0.1 is 0.1 + 5.55e-18.
        let want = 3.0 + 5.551_115_123_125_783e-18 * 1e10;
        let got = sum_of_products(&terms);
        assert!((got - want).abs() < 1e-15, "{got} {want}");
        assert_ne!(terms.iter().map(|(a, b)| a * b).sum::<f64>(), want);
    }

    #[test]
    fn stretches_end_where_the_state_changes() {
        let state = |t: f64| match t {
            t if t < 0.3 => Some(1),
            t if t < 0.31 => None,
            t if t < 0.77 => Some(2),
            _ => Some(3),
        };
        let got = stretches(16, state);
        let want = [(0.0, 0.3, 1), (0.31, 0.77, 2), (0.77, 1.0, 3)];
        assert_eq!(got.len(), 3, "{got:?}");
        for (g, w) in got.iter().zip(want) {
            assert!((g.0 - w.0).abs() < 1e-9 && (g.1 - w.1).abs() < 1e-9 && g.2 == w.2);
        }
        assert_eq!(stretches(16, |_| Some(0)), [(0.0, 1.0, 0)]);
    }
}
