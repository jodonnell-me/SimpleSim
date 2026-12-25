//! Shell elements for thin and moderately thick sheets: a curved triangle with six nodes
//! (high quality) and a flat one with three nodes (draft).
//!
//! Units: mm, N, MPa, rad. Every node has three movements and three turns (small, as
//! vectors by the right-hand rule), in this order: ux, uy, uz, rx, ry, rz, all in global
//! axes. The six-node triangle has its corners first, then the nodes on the edges
//! [`TRI_EDGES`] (0-1, 1-2, 2-0), as the 2D elements have.
//!
//! # Normal, top and bottom
//! The **normal** n points to the side from which the corners run anticlockwise. The
//! **top** of the sheet is the side n points to, the **bottom** is the other one. Turning
//! the order of the corners round swaps top and bottom.
//!
//! # What the caller supplies
//! * **Nodes** on a surface that is the middle, the top or the bottom of the sheet
//!   ([`Place`]).
//! * **A direction per element and node**: the line through the thickness there, on the side
//!   of n. The thickness is measured along it. It belongs to the element, not to the node:
//!   two elements that share a node share its movements and turns, whatever their directions.
//!   - Where the sheet is smooth, the elements round a node need the **same** direction: the
//!     normal of the CAD surface, or the mean normal of these elements. (With opposite
//!     corner orders: the same line with opposite signs.)
//!   - At a fold, a T-joint or a change to another sheet, every side keeps **its own** one.
//!
//!   [`directions`] makes them from a mesh if there is nothing better.
//! * One **thickness** per element. Elements that meet may have different ones.
//!
//! # The model
//! Reissner-Mindlin: a straight line through the thickness stays straight and keeps its
//! length, but need not stay square to the surface; the stress across the thickness is zero.
//! With V the direction at a node, ζ from −1 (bottom) to 1 (top) and h the shape functions,
//!
//! ```text
//!   x(r, s, ζ) = Σ hₖ (xₖ + ζ t/2 Vₖ)        u(r, s, ζ) = Σ hₖ (uₖ + θₖ × ζ t/2 Vₖ)
//! ```
//!
//! on the middle surface. The strains are those of this 3D field (the "degenerated solid"
//! of S. Ahmad, B. M. Irons and O. C. Zienkiewicz, 1970, and "continuum mechanics based"
//! shell of K. J. Bathe, *Finite Element Procedures*, sec. 5.4 — to be checked), so
//! 1 + z/R in thick curved sheets is there. In covariant components, with g_a = ∂x/∂a,
//!
//! ```text
//!   2 ε_ab = g_a · ∂u/∂b + g_b · ∂u/∂a
//! ```
//!
//! which is exactly zero for u = c + θ × x: rigid-body movements cost nothing, on any curved
//! element and with any directions.
//!
//! Transverse shear has the factor κ = 5/6 of a homogeneous sheet: the parabola
//! τ = 1.5 (Q/t)(1 − ζ²) has the energy Q²/(2 κ G t) with κ = 1/∫(1.5 (1 − ζ²))² dζ/2 = 5/6.
//!
//! # Against locking
//! The strains above, taken as they are, make thin elements far too stiff. Both elements use
//! the "mixed interpolation of tensorial components" (MITC): covariant strains are taken at
//! some points only and interpolated from there. Both also have one bubble, 27 L₀L₁L₂, in the
//! turns, whose two unknowns are eliminated inside the element. The formulas were written
//! from the ideas of the papers, not copied; the papers are **to be checked**.
//!
//! **Three nodes: MITC3+** (Y. Lee, P. S. Lee and K. J. Bathe, *Computers & Structures* 138,
//! 2014). The transverse shear is taken at six points inside, see [`Shell::tie_shear_3`]. The
//! membrane part is the constant-strain triangle, which is stiff when a sheet bends in its
//! own plane.
//!
//! **Six nodes: the shear of the plate element MITC7** (K. J. Bathe, F. Brezzi and S. W. Cho,
//! *Computers & Structures* 32, 1989) **with in-plane strains by Regge interpolation of degree
//! 1** (M. Neunteufel and J. Schöberl, "Avoiding membrane locking with Regge interpolation",
//! *Computer Methods in Applied Mechanics and Engineering* 373, 2021).
//! * Shear: γ_rζ and γ_sζ from the 8 functions of [`shear_space`]. They match the strain at
//!   the two Gauss points of every edge (along the edge) and in the mean over the element.
//! * In-plane: the strain along each edge direction is linear in r, s, see [`interpolate`]. It
//!   matches the strain at the two Gauss points of that edge; three more numbers are left
//!   to match the mean over the element. This stops membrane locking. (The element MITC6 of
//!   P. S. Lee and K. J. Bathe, *Computers & Structures* 82, 2004, has the same edge points,
//!   but three points inside instead of the means. On a pinched half ball it was 14 % too
//!   stiff at R/t = 1000 on a mesh where the means gave 1 %, and 50 % at 10 000.)
//! * The means are those of the **real** strains ε₁₁, ε₂₂, 2ε₁₂, 2ε₁₃, 2ε₂₃ in axes that follow
//!   the sheet, not of the covariant ones. So an even stress does the same work on the
//!   strains of the element as on the plain ones. On flat elements with straight sides that
//!   is no difference. On others it is what lets even stresses be in balance with their loads,
//!   as in a flat sheet with a round hole or a tube with pressure inside.
//! * An even strain has covariant components that are not linear in r, s on such elements. So
//!   the mean strain is added as it is, and its own interpolation taken off. It is zero
//!   whenever the interpolated strain is, so it brings no locking.
//!
//! The last two points were worked out here and are not from a paper. With them the
//! membrane patch test holds on elements with curved sides too.
//!
//! # The turn about the normal
//! The model has no stiffness for the turn of a node about V. On a flat sheet that makes the
//! matrix singular. Each node of each element therefore gets a weak spring between the turn
//! of the node about n and the turn of the sheet itself,
//!
//! ```text
//!   ψ = ½ n · Σ gᵃ × ∂u/∂a,        k = 10⁻³ C₁₁ t³/12 / (number of nodes)
//! ```
//!
//! For a rigid-body turn θ both are n·θ, so it gives no force. Its size goes with the bending
//! stiffness, not with the much larger membrane stiffness, so it cannot be large against
//! anything it is connected to at a fold.
//!
//! # Thin curved sheets
//! A tank under pressure carries it as a pull N in the sheet. The surface through the nodes
//! is not quite the true one: between them it runs a little inside, by up to θ⁴R/512 with six
//! nodes and θ²R/8 with three, for an element over the angle θ. N then acts off the true surface
//! by that much, which bends a thin sheet, and more so where long and short elements meet. The
//! test `the_shape_between_the_nodes_bends_a_tube` shows this from the nodes alone. A tube
//! that is free to go out of round has little against it: with six nodes, 23° in an element and
//! R/t = 1000 it moved by 3 times the right amount, though the stress was within 2 %.
//!
//! **Six nodes** make up for it: [`Shell::lift_middles`] moves the nodes on the edges out by
//! θ⁴R/640, which it finds from the height of the edge above its chord and the angle between
//! the directions at its ends. (Not from a paper.) On Gmsh's meshes, R/t from 10 to 1000, the
//! largest errors of the von Mises stress at the top and bottom (mean at each node) and of the
//! movement are, with [`Shell::turn`]
//! * up to about 40° (4 elements in 90°): 1.4 % and 4.5 %, on tubes 0.02 % and 1.6 %;
//! * up to about 15° (8 elements in 90°): 0.3 % and 0.4 %, on tubes 0.01 % and 0.04 %.
//!
//! **What the caller has to see to:** all elements of the same sheet at a node must have the same
//! direction, near the normal. The means that [`directions`] gives are as good as the exact
//! normals. Directions off by 0.001 or 0.01, each on its own, never made a tube or ball worse
//! than it is without the lift, but the movement of a tube with R/t = 1000 was then wrong by
//! 7 % and 60 % with 4 elements in 90°, and by 0.4 % and 4 % with 8. (Without the lift it is
//! 220 % and 23 %, whatever the directions.)
//!
//! **Other shapes.** The lift takes the edge for a part of a circle or a screw line. Where the
//! curvature changes along it (ellipses, the ends of tanks) it is only partly right, and
//! on a saddle or a cone other errors are larger. It made no difference of note there with 8
//! elements in 90°: from 10.8 to 8.4 % on a pipe bend with R/t = 1000 (tube of radius 50 and
//! t = 0.1), nothing on ellipses and tank ends. On cones with free ends and only 4 elements
//! in 90° the movement got worse, from 26 to 36 % at 100/t = 100; with 8 it is 1.3 and 1.0 %.
//!
//! **Thin cones with free ends need a fine mesh.** At 100/t = 1000 the movement is about 65 % off
//! with 8 elements in 90° when both ends are free, and 5 to 11 % when an end is held round. With 16
//! elements it is 1 to 3.4 %.
//!
//! Neighbours lift a node they share by the same amount if it lies on a smooth sheet. At a fold,
//! or where thicknesses change with the nodes on the top or bottom, they do not, and the pull
//! goes over with a small offset. At the rim of a flat lid and at a step from t = 2 to 1 at
//! R = 100, that changed movements and moments by up to 0.05 % with 4 elements in 90°, far less
//! than the mesh itself does.
//!
//! The nodes on the edges must be **halfway between the corners**, as Gmsh puts them. Off by 1 % of
//! the edge's length, they cost 0.6 % in stress at R/t = 100 and 4.5 % at 1000 (8 elements in
//! 90°), and the lift does not help.
//!
//! So the size depends on the radius only, not on the thickness. (Close to a fixed edge the
//! sheet bends over a length of some √(Rt), which needs small elements for its own sake.)
//!
//! **Three nodes** cannot be helped so. On the same tubes the error of the stress is some 0.5 to
//! 0.8 times [`Shell::rise`], L²/8Rt, and with a rise of 0.03, L = 0.5 √(Rt), 95 % of the nodes
//! are within 3 %; the movement of thin tubes is still far off then. A tank with R = 500,
//! t = 1 and a length of 1500 needs some 90 000 of them, and 1100 with six nodes and 8 in 90°.
//!
//! # Limits
//! * Three nodes: a sheet that bends in its own plane needs many elements over its width.
//! * The transverse shear force of thin sheets is less exact than the moments, and smoothed; see
//!   the next part.
//! * Uniform thickness in an element, one material through the thickness, small movements.
//! * A moment about the normal put **directly on a node** of a flat sheet meets only the weak
//!   spring: the node then turns a lot, though the sheet does not. [`Shell::edge_load`]
//!   puts such moments on the sheet itself.
//!
//! # The shear force is smoothed
//! [`NodeResult::shear`], and with it the transverse shear stress in [`NodeResult::middle`]
//! (1.5 Q/t), are **not** the plain values of the element at the node. They are drawn towards the
//! mean Q over the element,
//!
//! ```text
//!   Q(node) = mean + w (plain value − mean),      w = 1 / (1 + 0.1 A/t²)
//! ```
//!
//! with A the area of the element. (Not from a paper; see [`Shell::shear_forces`].) In wide thin
//! elements the slope of Q over the element is mostly noise. The solution, the end forces and
//! all other results are not touched. On clamped round plates with even pressure, 4 and 8
//! elements in 90° (six nodes):
//!
//! | diameter/t | least w | one value changes by up to (of the largest Q) | error of the node means, plain → smoothed |
//! |---|---|---|---|
//! | 10 | 0.96, 0.99 | 0.5 %, 0.1 % | 0.5 → 0.5 %, 0.1 → 0.1 % |
//! | 30 | 0.75, 0.92 | 3.5 %, 0.6 % | 1.2 → 1.2 %, 0.2 → 0.2 % |
//! | 100 | 0.21, 0.51 | 21 %, 5 % | 3.8 → 3.5 %, 0.9 → 0.9 % |
//! | 1000 | 0.00, 0.01 | 61 %, 56 % | 6.2 → 5.4 %, 3.4 → 2.1 % |
//!
//! So a jump of Q inside one thin element, as beside a point force, is shown too flat; the size
//! of the elements has to follow it. In thin sheets this stress is small against bending.

pub(crate) mod estimate;

use crate::coupling::cross;
use crate::element2d::{TRI_EDGES, shape_2d, tri_rule_degree4};
use crate::orthotropic::invert;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::run::Point;
#[cfg(test)]
use std::collections::HashMap;
use std::sync::LazyLock;

/// Unknowns of a node.
const PER_NODE: usize = 6;
/// Largest number of unknowns, with the two of the bubble.
const MAX: usize = 6 * PER_NODE + 2;
/// Transverse shear correction factor κ; see the module notes.
const SHEAR_FACTOR: f64 = 5.0 / 6.0;
/// The numbers of the formulation; the tests change them to show what they do.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tuning {
    /// Size of the spring for the turn about the normal, against the bending stiffness.
    /// The tests show that the results do not depend on it over many powers of ten.
    pub drilling: f64,
    /// Whether the bubble may move. Always, but for the patch test of shear.
    pub bubble: bool,
    /// Whether [`Shell::lift_middles`] is used. Always, but to show what it is for.
    pub lift: bool,
}

impl Tuning {
    /// What [`Shell::new`] uses.
    pub const STANDARD: Self = Self {
        drilling: 1e-3,
        bubble: true,
        lift: true,
    };
}

/// 1/√3: the Gauss points of degree 3 on −1..1.
const GAUSS: f64 = 0.577_350_269_189_625_8;
/// √(3/5): the outer Gauss points of degree 5 on −1..1.
const FAR: f64 = 0.774_596_669_241_483_4;
/// Gauss points on an edge 0..1.
const EDGE_1: f64 = 0.5 * (1.0 - GAUSS);
const EDGE_2: f64 = 0.5 * (1.0 + GAUSS);
/// The smallest cosine between a given direction and the normal of the element.
const MIN_COSINE: f64 = 0.2;
/// Middle of the element.
const CENTRE: [f64; 2] = [1.0 / 3.0; 2];
/// (r, s) of the nodes.
const NODES: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [0.5, 0.0],
    [0.5, 0.5],
    [0.0, 0.5],
];
/// Pairs of axes of the stresses: xx, yy, zz, xy, yz, zx.
const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (2, 0)];

/// One number per unknown: how a strain (or the like) follows from them.
type Row = [f64; MAX];
/// ε_rr, ε_ss, 2ε_rs, 2ε_sζ, 2ε_rζ.
type Strains = [Row; 5];

/// Why a shell element cannot be calculated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ShellError {
    /// Not three or six nodes, or not as many directions as nodes.
    #[error("internal error: a shell element needs 3 or 6 nodes and a direction at each.")]
    Nodes,
    /// A position or direction is not a number.
    #[error("The position of a point of the shell is not a usable number.")]
    Position,
    /// Thickness not above zero.
    #[error("The thickness of the shell must be a number above zero.")]
    Thickness,
    /// Young's modulus or Poisson's ratio out of range.
    #[error(
        "The shell's material needs a Young's modulus above zero and a Poisson's ratio above -1 \
         and at most 0.5."
    )]
    Material,
    /// No area, folded over itself, or curved more than its thickness allows.
    #[error(
        "An element of the shell has no area or is folded over \u{2014} try a finer mesh, or \
         check that the thickness is not larger than the shell's radius."
    )]
    Shape,
    /// A direction lies almost in the surface or points to the bottom side.
    #[error("internal error: a direction through the shell's thickness is not along its normal.")]
    Direction,
}

/// Which surface of the sheet the nodes are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(test)]
pub(crate) enum Place {
    /// The middle.
    Middle,
    /// The top; the sheet lies below it.
    Top,
    /// The bottom; the sheet lies above it.
    Bottom,
}

/// Where in the thickness a load acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// On the top.
    Top,
    /// On the middle surface.
    Middle,
    /// On the bottom.
    Bottom,
}

impl Side {
    fn zeta(self) -> f64 {
        match self {
            Self::Top => 1.0,
            Self::Middle => 0.0,
            Self::Bottom => -1.0,
        }
    }
}

/// The stiffness of the material (MPa) in axes 1, 2 in the sheet and 3 across it, with
/// σ₃₃ = 0 already worked in.
///
/// **Orthotropic materials would go here**: the two matrices can hold them as they are, but
/// [`Shell::cartesian`] must then turn axis 1 to the material's direction. For now it goes
/// along r, which makes no difference for an isotropic material.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Elasticity {
    /// σ₁₁, σ₂₂, σ₁₂ from ε₁₁, ε₂₂, 2ε₁₂.
    in_plane: [[f64; 3]; 3],
    /// σ₂₃, σ₁₃ from 2ε₂₃, 2ε₁₃, without the factor κ.
    across: [[f64; 2]; 2],
}

impl Elasticity {
    /// Plane stress: E/(1−ν²) [[1, ν], [ν, 1]] and G = E/(2(1+ν)). It follows from Hooke's law
    /// with σ₃₃ = 0.
    pub fn isotropic(youngs_modulus: f64, poissons_ratio: f64) -> Result<Self, ShellError> {
        let (e, nu) = (youngs_modulus, poissons_ratio);
        if !(e > 0.0 && e.is_finite() && nu > -1.0 && nu <= 0.5) {
            return Err(ShellError::Material);
        }
        let c = e / (1.0 - nu * nu);
        let g = e / (2.0 * (1.0 + nu));
        Ok(Self {
            in_plane: [[c, c * nu, 0.0], [c * nu, c, 0.0], [0.0, 0.0, g]],
            across: [[g, 0.0], [0.0, g]],
        })
    }
}

/// Stresses and forces at one node of an element.
///
/// All stresses are full tensors in global axes, in the order xx, yy, zz, xy, yz, zx (the
/// shear values once, not doubled), so they can be averaged over elements that lie in the
/// same sheet, whatever their corner order (but then swap top and bottom, and the signs of
/// `moment` and `shear`, of elements with the opposite normal).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NodeResult {
    /// The normal n, towards the top.
    pub normal: Point,
    /// Stress at the top (MPa). The transverse shear stress is zero there.
    pub top: [f64; 6],
    /// Stress in the middle. The transverse shear stress is 1.5 times its mean there, as in
    /// a homogeneous sheet (a parabola through the thickness); that mean is Q/t with the
    /// smoothed `shear` below.
    pub middle: [f64; 6],
    /// Stress at the bottom. The transverse shear stress is zero there.
    pub bottom: [f64; 6],
    /// Membrane force per length N = ∫ σ dz (N/mm), without the transverse shear. A strip of
    /// 1 mm cut square to the unit vector a carries a·N·a along a. A pull is above zero.
    pub membrane: [f64; 6],
    /// Bending moment per length M = ∫ σ z dz (N·mm/mm), z = 0 in the middle and above zero
    /// towards the top: a·M·a above zero pulls the **top** along a and pushes the bottom.
    pub moment: [f64; 6],
    /// Transverse shear force per length Q = ∫ σ·n dz (N/mm), a vector in the sheet: on a cut
    /// with the outward direction a, the force along n is a·Q per mm. Drawn towards its mean over
    /// the element, see "The shear force is smoothed" in the module notes.
    pub shear: Point,
}

/// The shape functions at (r, s): values and derivatives by r and s.
struct Shape {
    h: [f64; 6],
    dh: [[f64; 2]; 6],
    /// The bubble and its derivatives.
    bubble: f64,
    dbubble: [f64; 2],
}

/// A shell element.
#[derive(Debug, Clone)]
pub(crate) struct Shell {
    /// 3 or 6.
    n: usize,
    /// Nodes moved to the middle surface; those on edges also by [`Shell::lift_middles`].
    x: [Point; 6],
    /// Unit directions through the thickness.
    v: [Point; 6],
    /// Thickness (mm).
    t: f64,
    /// From each given node to `x` (mm).
    arm: [Point; 6],
    elasticity: Elasticity,
    /// The two directions of the bubble's movement at the top.
    bubble_axes: [Point; 2],
    /// Stiffness for the unknowns on the middle surface, by rows, the bubble eliminated.
    k: Vec<f64>,
    /// The bubble's two unknowns per unknown of the nodes.
    follow: [Row; 2],
}

/// How a place of an element moves with its nodes: per direction x, y, z one number for each of their
/// unknowns.
#[derive(Debug, Clone)]
pub(crate) struct Motion {
    /// Where it is.
    pub at: Point,
    /// The unit normal of the sheet, or the direction of the beam.
    pub normal: Point,
    /// The movement.
    pub moves: [Vec<f64>; 3],
    /// The turn (rad).
    pub turns: [Vec<f64>; 3],
}

impl Shell {
    /// The element on `nodes` with the unit or other-length `directions` at them; see the
    /// module notes for both.
    #[cfg(test)]
    pub fn new(
        nodes: &[Point],
        directions: &[Point],
        thickness: f64,
        place: Place,
        elasticity: &Elasticity,
    ) -> Result<Self, ShellError> {
        Self::tuned(
            nodes,
            directions,
            thickness,
            place,
            elasticity,
            &Tuning::STANDARD,
        )
    }

    /// As [`Shell::new`], with other numbers than the standard ones.
    #[cfg(test)]
    pub fn tuned(
        nodes: &[Point],
        directions: &[Point],
        thickness: f64,
        place: Place,
        elasticity: &Elasticity,
        tuning: &Tuning,
    ) -> Result<Self, ShellError> {
        if nodes.len() > 6 || directions.len() != nodes.len() {
            return Err(ShellError::Nodes);
        }
        let offset = match place {
            Place::Middle => 0.0,
            Place::Top => -thickness / 2.0,
            Place::Bottom => thickness / 2.0,
        };
        let mut middles = [[0.0; 3]; 6];
        for ((m, x), v) in middles.iter_mut().zip(nodes).zip(directions) {
            *m = add_scaled(*x, offset, unit(*v).ok_or(ShellError::Direction)?);
        }
        let middles = &middles[..nodes.len()];
        let mut shell =
            Self::shape_only(nodes, middles, directions, thickness, elasticity, tuning)?;
        shell.integrate(tuning)?;
        Ok(shell)
    }

    /// The element whose middle goes through `middles` and that is held stiffly by the `nodes`,
    /// one for each, anywhere near them. That is what a study needs where sheets meet in a fold:
    /// the middle of each is somewhere else.
    pub fn held_by(
        nodes: &[Point],
        middles: &[Point],
        directions: &[Point],
        thickness: f64,
        elasticity: &Elasticity,
    ) -> Result<Self, ShellError> {
        let mut shell = Self::for_loads(nodes, middles, directions, thickness, elasticity)?;
        shell.integrate(&Tuning::STANDARD)?;
        Ok(shell)
    }

    /// The same without its stiffness, for its loads, areas and volume only: much faster.
    pub fn for_loads(
        nodes: &[Point],
        middles: &[Point],
        directions: &[Point],
        thickness: f64,
        elasticity: &Elasticity,
    ) -> Result<Self, ShellError> {
        let standard = &Tuning::STANDARD;
        Self::shape_only(nodes, middles, directions, thickness, elasticity, standard)
    }

    fn shape_only(
        nodes: &[Point],
        middles: &[Point],
        directions: &[Point],
        thickness: f64,
        elasticity: &Elasticity,
        tuning: &Tuning,
    ) -> Result<Self, ShellError> {
        let n = nodes.len();
        if !(n == 3 || n == 6) || directions.len() != n || middles.len() != n {
            return Err(ShellError::Nodes);
        }
        if !(thickness > 0.0 && thickness.is_finite()) {
            return Err(ShellError::Thickness);
        }
        let numbers = nodes.iter().chain(directions).chain(middles).flatten();
        if !numbers.into_iter().all(|c| c.is_finite()) {
            return Err(ShellError::Position);
        }
        let mut x = [[0.0; 3]; 6];
        let mut v = [[0.0; 3]; 6];
        let mut arm = [[0.0; 3]; 6];
        for i in 0..n {
            v[i] = unit(directions[i]).ok_or(ShellError::Direction)?;
            x[i] = middles[i];
            arm[i] = sub(middles[i], nodes[i]);
        }
        let mut shell = Self {
            n,
            x,
            v,
            t: thickness,
            arm,
            elasticity: *elasticity,
            bubble_axes: [[0.0; 3]; 2],
            k: Vec::new(),
            follow: [[0.0; MAX]; 2],
        };
        if n == 6 && tuning.lift {
            shell.lift_middles();
        }
        for i in 0..n {
            let normal = shell.normal(NODES[i]).ok_or(ShellError::Shape)?;
            if dot(normal, v[i]) < MIN_COSINE {
                return Err(ShellError::Direction);
            }
        }
        let normal = shell.normal(CENTRE).ok_or(ShellError::Shape)?;
        let first = unit(shell.base(&shape(n, CENTRE), 0.0)[0]).ok_or(ShellError::Shape)?;
        shell.bubble_axes = [first, cross(normal, first)];
        Ok(shell)
    }

    /// Moves the nodes on the edges out along their directions, so that the element lies at the
    /// height of the true surface in the mean; see "Thin curved sheets" in the module notes.
    ///
    /// Let an edge span a small angle θ of a circle of radius R. The parabola through its three
    /// nodes runs R (a²φ² − φ⁴)/8 inside the circle, with φ from the middle and a = θ/2, in the
    /// mean R θ⁴/960. A middle that moves by m moves the mean by 2m/3, so m = R θ⁴/640. The
    /// middle rises s = R θ²/8 above the chord, and the directions at the ends differ by θ, so
    ///
    /// ```text
    ///   m = s |V_b − V_a|² / 80
    /// ```
    ///
    /// This is so on slanting edges of a tube too, where θ is the angle round the tube. Both
    /// s and the difference are large against their errors: directions that are off by ε change m
    /// by some 2ε/θ of itself, and where the edge is straight there is no lift at all. (The slopes
    /// of the element against the directions at its nodes give m too, for any smooth curve,
    /// but there they change it by some 20 ε/θ³ of itself: worse than no lift from ε = 0.001 on.)
    ///
    /// Left out is how the curvature κ changes along the edge; in a plane with that it would be
    /// (κ³ + κ''/3) L⁴/640.
    fn lift_middles(&mut self) {
        for (e, [a, b]) in TRI_EDGES.into_iter().enumerate() {
            let (va, vb) = (self.v[a], self.v[b]);
            let (m, a, b) = (3 + e, self.x[a], self.x[b]);
            let above = std::array::from_fn(|c| self.x[m][c] - 0.5 * (a[c] + b[c]));
            // Along the direction only: a curve in the plane of a sheet is no rise.
            let rise = dot(above, self.v[m]);
            let turn = sub(vb, va);
            let lift = rise * dot(turn, turn) / 80.0;
            self.arm[m] = add_scaled(self.arm[m], lift, self.v[m]);
            self.x[m] = add_scaled(self.x[m], lift, self.v[m]);
        }
    }

    /// Unknowns of the nodes.
    fn unknowns(&self) -> usize {
        PER_NODE * self.n
    }

    // ------------------------------------------------------------------ fitness of the mesh

    /// The largest angle, in degrees, between the directions at the two ends of an edge: how
    /// much of a curve one element spans. See "Thin curved sheets" in the module notes for
    /// how large it may be with six nodes.
    #[cfg(test)]
    pub fn turn(&self) -> f64 {
        let angle = |[a, b]: [usize; 2]| {
            let (a, b) = (self.v[a], self.v[b]);
            norm(cross(a, b)).atan2(dot(a, b)).to_degrees()
        };
        TRI_EDGES.map(angle).into_iter().fold(0.0, f64::max)
    }

    /// With three nodes: how far the true surface rises above the flat element at the middle of
    /// an edge, in thicknesses (the largest of the three edges). On a circle that is L²/8Rt.
    /// See "Thin curved sheets" in the module notes for how large it may be. Zero with six
    /// nodes, which are on the true surface there.
    #[cfg(test)]
    pub fn rise(&self) -> f64 {
        if self.n != 3 {
            return 0.0;
        }
        // The directions are square to the surface: its slopes at the ends of the edge are
        // ∓(x_b − x_a)·V, and the parabola with these slopes is (their difference) L/8 high.
        let height = |[a, b]: [usize; 2]| {
            (dot(sub(self.x[b], self.x[a]), sub(self.v[b], self.v[a])) / 8.0).abs()
        };
        TRI_EDGES.map(height).into_iter().fold(0.0, f64::max) / self.t
    }

    // ------------------------------------------------------------------ geometry

    /// g_r, g_s and g_ζ at a point.
    fn base(&self, p: &Shape, zeta: f64) -> [Point; 3] {
        let half = self.t / 2.0;
        let mut g = [[0.0; 3]; 3];
        for i in 0..self.n {
            for c in 0..3 {
                let there = self.x[i][c] + zeta * half * self.v[i][c];
                g[0][c] += p.dh[i][0] * there;
                g[1][c] += p.dh[i][1] * there;
                g[2][c] += p.h[i] * half * self.v[i][c];
            }
        }
        g
    }

    /// The unit normal of the middle surface.
    fn normal(&self, at: [f64; 2]) -> Option<Point> {
        let g = self.base(&shape(self.n, at), 0.0);
        let area = cross(g[0], g[1]);
        // Against the lengths of the sides: a sliver has a normal, a line has none.
        (norm(area) > 1e-12 * (dot(g[0], g[0]) + dot(g[1], g[1]))).then_some(())?;
        unit(area)
    }

    /// The point (r, s, ζ).
    fn position(&self, p: &Shape, zeta: f64) -> Point {
        let z = zeta * self.t / 2.0;
        let on = |c: usize| (0..self.n).map(move |i| p.h[i] * (self.x[i][c] + z * self.v[i][c]));
        std::array::from_fn(|c| on(c).sum())
    }

    // ------------------------------------------------------------------ strains

    /// The covariant strains of the module notes, and the base vectors.
    fn plain_strains(&self, at: [f64; 2], zeta: f64) -> (Strains, [Point; 3]) {
        let p = shape(self.n, at);
        let half = self.t / 2.0;
        let z = zeta * half;
        let g = self.base(&p, zeta);
        let mut out = [[0.0; MAX]; 5];
        // For a movement w along the vector m: ∂/∂r, ∂/∂s, ∂/∂ζ of w are d; then 2ε_ab is
        // d_a m·g_b + d_b m·g_a.
        let fill = |out: &mut Strains, col: usize, d: [f64; 3], m: [f64; 3]| {
            out[0][col] = d[0] * m[0];
            out[1][col] = d[1] * m[1];
            out[2][col] = d[0] * m[1] + d[1] * m[0];
            out[3][col] = d[1] * m[2] + d[2] * m[1];
            out[4][col] = d[0] * m[2] + d[2] * m[0];
        };
        for i in 0..self.n {
            let [dr, ds] = p.dh[i];
            // (θ × V)·g = θ·(V × g).
            let turned = g.map(|b| cross(self.v[i], b));
            for c in 0..3 {
                let col = PER_NODE * i + c;
                fill(&mut out, col, [dr, ds, 0.0], g.map(|b| b[c]));
                let d = [z * dr, z * ds, half * p.h[i]];
                fill(&mut out, col + 3, d, turned.map(|b| b[c]));
            }
        }
        for (b, axis) in self.bubble_axes.iter().enumerate() {
            let d = [z * p.dbubble[0], z * p.dbubble[1], half * p.bubble];
            fill(&mut out, self.unknowns() + b, d, g.map(|v| dot(*axis, v)));
        }
        (out, g)
    }

    /// Takes the strains at the points of the interpolations, at one height ζ.
    fn tie(&self, zeta: f64) -> Result<Tied, ShellError> {
        let mut tied = Tied {
            along: [[[0.0; MAX]; 3]; 3],
            even_along: [[[0.0; 3]; 3]; 3],
            even: [[0.0; MAX]; 3],
            shear: [[0.0; MAX]; 8],
        };
        if self.n == 3 {
            self.tie_shear_3(zeta, &mut tied);
        } else {
            self.tie_6(zeta, &mut tied)?;
        }
        Ok(tied)
    }

    /// MITC3+: with the points A (1/6, 2/3), B (2/3, 1/6), C (1/6, 1/6) and D, E, F at the
    /// distance `NEAR` from the centre, towards the middles of the sides from it,
    ///
    /// ```text
    ///   γ_r = ⅔ (γ_r − ½ γ_s)(B) + ⅓ (γ_r + γ_s)(C) + ⅓ c (3s − 1)
    ///   γ_s = ⅔ (γ_s − ½ γ_r)(A) + ⅓ (γ_r + γ_s)(C) + ⅓ c (1 − 3r)
    ///   c = γ_r(F) − γ_r(D) − γ_s(F) + γ_s(E)
    /// ```
    ///
    /// A constant (γ_r, γ_s) comes out unchanged and has c = 0.
    fn tie_shear_3(&self, zeta: f64, tied: &mut Tied) {
        const A: f64 = 1.0 / 6.0;
        const B: f64 = 2.0 / 3.0;
        const NEAR: f64 = 1e-4;
        const T: f64 = 1.0 / 3.0;
        let at = |r: f64, s: f64| {
            let (e, _) = self.plain_strains([r, s], zeta);
            [e[4], e[3]]
        };
        let (a, b, c) = (at(A, B), at(B, A), at(A, A));
        let d = at(T + NEAR, T - 2.0 * NEAR);
        let e = at(T - 2.0 * NEAR, T + NEAR);
        let f = at(T + NEAR, T + NEAR);
        for j in 0..MAX {
            let mean = (c[0][j] + c[1][j]) / 3.0;
            let swirl = (f[0][j] - d[0][j] - f[1][j] + e[1][j]) / 3.0;
            // In the terms of `shear_space`: 1, r, s of γ_r, then of γ_s.
            tied.shear[0][j] = B * (b[0][j] - 0.5 * b[1][j]) + mean - swirl;
            tied.shear[2][j] = 3.0 * swirl;
            tied.shear[3][j] = B * (a[1][j] - 0.5 * a[0][j]) + mean + swirl;
            tied.shear[4][j] = -3.0 * swirl;
        }
    }

    /// The six-node element; see the module notes, [`interpolate`] and [`shear_space`].
    fn tie_6(&self, zeta: f64, tied: &mut Tied) -> Result<(), ShellError> {
        // From the edges alone, with nothing for the inside.
        let mut taken = [[0.0; MAX]; 6];
        for (e, points) in TIES.iter().enumerate() {
            for (k, &at) in points.iter().enumerate() {
                let (b, g) = self.plain_strains(at, zeta);
                let even = even_strains(&self.sheet_parts(&g)?);
                for q in 0..3 {
                    tied.even_along[e][k][q] = along_edge(e, [even[0][q], even[1][q], even[2][q]]);
                }
                for j in 0..MAX {
                    tied.along[e][k][j] = along_edge(e, [b[0][j], b[1][j], b[2][j]]);
                    taken[2 * e + k][j] = shear_along_edge(e, b[4][j], b[3][j]);
                }
            }
        }
        for (i, from) in SHEAR_FROM_TIES.iter().enumerate() {
            for j in 0..MAX {
                tied.shear[i][j] = (0..6).map(|k| from[k] * taken[k][j]).sum();
            }
        }
        // What the means of ε₁₁, ε₂₂, 2ε₁₂ and of 2ε₁₃, 2ε₂₃ still miss, and what one unit of
        // each function for the inside adds to them.
        let mut mean = [[0.0; MAX]; 3];
        let mut miss = [[0.0; MAX]; 3];
        let mut even_miss = [[0.0; 3]; 3];
        let mut adds = [[0.0; 3]; 3];
        let mut shear_miss = [[0.0; MAX]; 2];
        let mut shear_adds = [[0.0; 2]; 2];
        let mut size = 0.0;
        for (l, w) in tri_rule_degree4() {
            let at = [l[1], l[2]];
            let (b, g) = self.plain_strains(at, zeta);
            let parts = self.sheet_parts(&g)?;
            let even = even_strains(&parts);
            let from = invert(&even).ok_or(ShellError::Shape)?;
            let w = w * dot(cross(g[0], g[1]), g[2]);
            size += w;
            let have = interpolate(&tied.along, at);
            let have_even = interpolate(&tied.even_along, at);
            let inside = [l[2], l[0], l[1]];
            for q in 0..3 {
                for i in 0..3 {
                    let w = w * from[q][i];
                    for j in 0..MAX {
                        mean[q][j] += w * b[i][j];
                        miss[q][j] += w * (b[i][j] - have[i][j]);
                    }
                    for j in 0..3 {
                        even_miss[q][j] += w * (even[i][j] - have_even[i][j]);
                        adds[q][j] += w * inside[j] * EDGE_SHARES[i][j];
                    }
                }
            }
            let from = invert(&parts).ok_or(ShellError::Shape)?;
            let space = shear_space(at);
            for q in 0..2 {
                // Row 4 of the strains is that along r, row 3 that along s.
                for i in 0..2 {
                    let w = w * from[q][i];
                    for j in 0..MAX {
                        let have: f64 = (0..8).map(|k| space[i][k] * tied.shear[k][j]).sum();
                        shear_miss[q][j] += w * (b[4 - i][j] - have);
                    }
                    for j in 0..2 {
                        let one = |k: usize| space[i][k] * SHEAR_FROM_TIES[k][6 + j];
                        shear_adds[q][j] += w * (0..8).map(one).sum::<f64>();
                    }
                }
            }
        }
        let adds = invert(&adds).ok_or(ShellError::Shape)?;
        for e in 0..3 {
            for q in 0..3 {
                for j in 0..MAX {
                    tied.along[e][2][j] += adds[e][q] * miss[q][j];
                }
                for j in 0..3 {
                    tied.even_along[e][2][j] += adds[e][q] * even_miss[q][j];
                }
            }
        }
        tied.even = mean.map(|row| row.map(|v| v / size));
        let shear_adds = invert(&shear_adds).ok_or(ShellError::Shape)?;
        for j in 0..MAX {
            for i in 0..2 {
                let amount: f64 = (0..2).map(|q| shear_adds[i][q] * shear_miss[q][j]).sum();
                for k in 0..8 {
                    tied.shear[k][j] += SHEAR_FROM_TIES[k][6 + i] * amount;
                }
            }
        }
        Ok(())
    }

    /// The parts of g_r and g_s (rows) along the axes 1 and 2 (columns) of the sheet. These
    /// axes follow the sheet: those in the middle of the element, turned the shortest way
    /// from the normal there to the one here.
    fn sheet_parts(&self, g: &[Point; 3]) -> Result<[[f64; 2]; 2], ShellError> {
        let [e1, e2] = self.bubble_axes;
        let n0 = cross(e1, e2);
        let n = unit(cross(g[0], g[1])).ok_or(ShellError::Shape)?;
        let (axis, cosine) = (cross(n0, n), dot(n0, n));
        if cosine < -0.9 {
            return Err(ShellError::Shape);
        }
        // Rodrigues' formula for the turn from n₀ to n, with (1 − cos)/sin² = 1/(1 + cos).
        let turn = |v: Point| -> Point {
            let (w, along) = (cross(axis, v), dot(axis, v) / (1.0 + cosine));
            std::array::from_fn(|c| cosine * v[c] + w[c] + along * axis[c])
        };
        let axes = [turn(e1), turn(e2)];
        Ok([g[0], g[1]].map(|v| axes.map(|e| dot(v, e))))
    }

    /// The covariant strains the element works with, and the base vectors.
    fn strains(
        &self,
        at: [f64; 2],
        zeta: f64,
        tied: &Tied,
    ) -> Result<(Strains, [Point; 3]), ShellError> {
        let (mut b, g) = self.plain_strains(at, zeta);
        let nodal = self.unknowns();
        if self.n == 6 {
            let interpolated = interpolate(&tied.along, at);
            let less = interpolate(&tied.even_along, at);
            let even = even_strains(&self.sheet_parts(&g)?);
            // Not the bubble: it does nothing along the edges.
            for i in 0..3 {
                for j in 0..nodal {
                    b[i][j] = interpolated[i][j]
                        + (0..3)
                            .map(|q| (even[i][q] - less[i][q]) * tied.even[q][j])
                            .sum::<f64>();
                }
            }
        }
        let space = shear_space(at);
        for j in 0..nodal + 2 {
            b[4][j] = (0..8).map(|i| space[0][i] * tied.shear[i][j]).sum();
            b[3][j] = (0..8).map(|i| space[1][i] * tied.shear[i][j]).sum();
        }
        Ok((b, g))
    }

    /// The strains ε₁₁, ε₂₂, 2ε₁₂, 2ε₂₃, 2ε₁₃ in axes 1 (along g_r), 2 and 3 (square to the
    /// surface at this height), with these axes and the volume per dr ds dζ.
    ///
    /// ε = Σ ε_ab gᵃ ⊗ gᵇ with gᵃ·g_b = δ_ab, so ε₁₂ = Σ ε_ab (gᵃ·e₁)(gᵇ·e₂).
    fn cartesian(
        &self,
        covariant: &Strains,
        g: &[Point; 3],
    ) -> Result<(Strains, [Point; 3], f64), ShellError> {
        let area = cross(g[0], g[1]);
        let volume = dot(area, g[2]);
        let (Some(e1), Some(e3)) = (unit(g[0]), unit(area)) else {
            return Err(ShellError::Shape);
        };
        if volume.is_nan() || volume <= 0.0 {
            return Err(ShellError::Shape);
        }
        let axes = [e1, cross(e3, e1), e3];
        let dual = [
            cross(g[1], g[2]).map(|c| c / volume),
            cross(g[2], g[0]).map(|c| c / volume),
            area.map(|c| c / volume),
        ];
        let c = axes.map(|e| dual.map(|d| dot(e, d)));
        let mut out = [[0.0; MAX]; 5];
        for (row, (l, m)) in out.iter_mut().zip([(0, 0), (1, 1), (0, 1), (1, 2), (0, 2)]) {
            let twice = if l == m { 1.0 } else { 2.0 };
            for (from, (a, b)) in covariant
                .iter()
                .zip([(0, 0), (1, 1), (0, 1), (1, 2), (0, 2)])
            {
                let factor = if a == b {
                    c[l][a] * c[m][b]
                } else {
                    0.5 * (c[l][a] * c[m][b] + c[l][b] * c[m][a])
                };
                for j in 0..self.unknowns() + 2 {
                    row[j] += twice * factor * from[j];
                }
            }
        }
        Ok((out, axes, volume))
    }

    // ------------------------------------------------------------------ stiffness

    /// Works out `k` and `follow`.
    fn integrate(&mut self, tuning: &Tuning) -> Result<(), ShellError> {
        let nodal = self.unknowns();
        let nd = nodal + 2;
        let mut k = vec![0.0; nd * nd];
        let (c, g) = (self.elasticity.in_plane, self.elasticity.across);
        // Three points through the thickness: two would give the bending stiffness of a sheet
        // with 1 + z/R only to 0.27 (t/2R)², 0.7 % at R = 3t.
        for (zeta, wz) in [(-FAR, 5.0 / 9.0), (0.0, 8.0 / 9.0), (FAR, 5.0 / 9.0)] {
            let tied = self.tie(zeta)?;
            for (l, w) in tri_rule_degree4() {
                let (b, base) = self.strains([l[1], l[2]], zeta, &tied)?;
                let (b, _, volume) = self.cartesian(&b, &base)?;
                let w = w * wz * volume;
                for i in 0..nd {
                    // w × (elasticity × strains) of unknown i.
                    let mut s = [0.0; 5];
                    for a in 0..3 {
                        s[a] = w * (0..3).map(|q| c[a][q] * b[q][i]).sum::<f64>();
                    }
                    for a in 0..2 {
                        let sum: f64 = (0..2).map(|q| g[a][q] * b[3 + q][i]).sum();
                        s[3 + a] = w * SHEAR_FACTOR * sum;
                    }
                    for j in 0..=i {
                        k[i * nd + j] += (0..5).map(|a| s[a] * b[a][j]).sum::<f64>();
                    }
                }
            }
        }
        let spring = tuning.drilling * c[0][0] * self.t.powi(3) / 12.0 / self.n as f64;
        for i in 0..self.n {
            let (mut row, normal) = self.sheet_turn(NODES[i])?;
            for a in 0..3 {
                row[PER_NODE * i + 3 + a] -= normal[a];
            }
            for a in 0..nodal {
                for b in 0..=a {
                    k[a * nd + b] += spring * (row[a] * row[b]);
                }
            }
        }
        // The bubble carries no load: K_bb b + K_bu u = 0.
        let own = [
            [k[nodal * nd + nodal], k[(nodal + 1) * nd + nodal]],
            [k[(nodal + 1) * nd + nodal], k[(nodal + 1) * nd + nodal + 1]],
        ];
        let inverse = invert(&own).ok_or(ShellError::Shape)?;
        for b in 0..if tuning.bubble { 2 } else { 0 } {
            for j in 0..nodal {
                self.follow[b][j] = -(0..2)
                    .map(|q| inverse[b][q] * k[(nodal + q) * nd + j])
                    .sum::<f64>();
            }
        }
        self.k = vec![0.0; nodal * nodal];
        for i in 0..nodal {
            for j in 0..=i {
                let less: f64 = (0..2)
                    .map(|b| k[(nodal + b) * nd + i] * self.follow[b][j])
                    .sum();
                let value = k[i * nd + j] + less;
                self.k[i * nodal + j] = value;
                self.k[j * nodal + i] = value;
            }
        }
        if self.k.iter().all(|v| v.is_finite()) {
            Ok(())
        } else {
            Err(ShellError::Shape)
        }
    }

    /// ψ of the module notes, the turn of the middle surface about its normal, and the normal.
    fn sheet_turn(&self, at: [f64; 2]) -> Result<(Row, Point), ShellError> {
        let p = shape(self.n, at);
        let g = self.base(&p, 0.0);
        let area = cross(g[0], g[1]);
        let normal = unit(area).ok_or(ShellError::Shape)?;
        let size = norm(area);
        // gᵃ in the surface: g_s × n / size and n × g_r / size. And n·(gᵃ × w) = w·(n × gᵃ).
        let across = [
            cross(normal, cross(g[1], normal)).map(|c| c / size),
            cross(normal, cross(normal, g[0])).map(|c| c / size),
        ];
        let mut row = [0.0; MAX];
        for i in 0..self.n {
            for c in 0..3 {
                row[PER_NODE * i + c] =
                    0.5 * (p.dh[i][0] * across[0][c] + p.dh[i][1] * across[1][c]);
            }
        }
        Ok((row, normal))
    }

    /// How a place on the middle surface moves and turns with the nodes. The turn about the normal
    /// is that of the sheet itself (ψ of the module notes) and not of the nodes, whose own turn about
    /// it only a weak spring holds.
    pub fn motion(&self, at: [f64; 2]) -> Result<Motion, ShellError> {
        let p = shape(self.n, at);
        let (turn, normal) = self.sheet_turn(at)?;
        let count = self.unknowns();
        let mut moves: [Vec<f64>; 3] = std::array::from_fn(|_| vec![0.0; count]);
        let mut turns = moves.clone();
        for c in 0..3 {
            for i in 0..self.n {
                moves[c][PER_NODE * i + c] = p.h[i];
                for k in 0..3 {
                    // θ − n (n·θ)
                    let own = f64::from(u8::from(c == k)) - normal[c] * normal[k];
                    turns[c][PER_NODE * i + 3 + k] = p.h[i] * own;
                    turns[c][PER_NODE * i + k] = normal[c] * turn[PER_NODE * i + k];
                }
            }
        }
        // From the middle to the nodes, as for loads: both are the transpose of the same matrix.
        for row in moves.iter_mut().chain(&mut turns) {
            self.loads_to_nodes(row);
        }
        Ok(Motion {
            at: self.position(&p, 0.0),
            normal,
            moves,
            turns,
        })
    }

    /// The stiffness in global axes, by rows, symmetric; the order of the unknowns is that of
    /// the module notes (N/mm, N, N·mm).
    pub fn stiffness(&self) -> Vec<f64> {
        let n = self.unknowns();
        let mut k = self.k.clone();
        if self.arm != [[0.0; 3]; 6] {
            // u(middle) = T u(nodes); K = Tᵀ K T, columns then rows.
            for i in 0..n {
                self.loads_to_nodes(&mut k[i * n..(i + 1) * n]);
            }
            for j in 0..n {
                let mut column: Vec<f64> = (0..n).map(|i| k[i * n + j]).collect();
                self.loads_to_nodes(&mut column);
                for i in 0..n {
                    k[i * n + j] = column[i];
                }
            }
            // The two passes round differently above and below the diagonal.
            for i in 0..n {
                for j in 0..i {
                    let mean = 0.5 * (k[i * n + j] + k[j * n + i]);
                    k[i * n + j] = mean;
                    k[j * n + i] = mean;
                }
            }
        }
        k
    }

    /// The forces and moments K u on the nodes that hold the element in this state. Summed
    /// over the elements, less the loads, they are the reactions.
    pub fn end_forces(&self, movements: &[f64]) -> Vec<f64> {
        let n = self.unknowns();
        let u = self.to_middle(movements);
        let mut f: Vec<f64> = (0..n)
            .map(|i| (0..n).map(|j| self.k[i * n + j] * u[j]).sum())
            .collect();
        self.loads_to_nodes(&mut f);
        f
    }

    /// Movements of the nodes → movements of the middle surface: u + θ × arm.
    fn to_middle(&self, movements: &[f64]) -> Row {
        let mut u = [0.0; MAX];
        u[..self.unknowns()].copy_from_slice(&movements[..self.unknowns()]);
        for i in 0..self.n {
            let at = PER_NODE * i;
            let turn = cross([u[at + 3], u[at + 4], u[at + 5]], self.arm[i]);
            for c in 0..3 {
                u[at + c] += turn[c];
            }
        }
        u
    }

    /// Forces on the middle surface → on the nodes: the moment gains arm × f.
    fn loads_to_nodes(&self, f: &mut [f64]) {
        for i in 0..self.n {
            let at = PER_NODE * i;
            let moment = cross(self.arm[i], [f[at], f[at + 1], f[at + 2]]);
            for c in 0..3 {
                f[at + 3 + c] += moment[c];
            }
        }
    }

    // ------------------------------------------------------------------ loads
    // All of them are consistent: they do the work of the load in the movement
    // u = Σ hₖ (uₖ + θₖ × ζ t/2 Vₖ). So their force and moment about any point are exactly
    // those of the load. The bubble gets none of it.

    /// Adds the force `f` at a point of the element.
    fn add_force(&self, out: &mut [f64], p: &Shape, zeta: f64, f: Point) {
        for i in 0..self.n {
            let moment = cross(self.v[i], f);
            for c in 0..3 {
                out[PER_NODE * i + c] += p.h[i] * f[c];
                out[PER_NODE * i + 3 + c] += p.h[i] * zeta * self.t / 2.0 * moment[c];
            }
        }
    }

    /// ∫ f dA over one side, with f from the point and the unit normal there.
    #[cfg(test)]
    fn over_side(&self, side: Side, f: impl Fn(Point, Point) -> Point) -> Vec<f64> {
        let mut out = vec![0.0; self.unknowns()];
        let rule = tri_rule_degree4();
        // `f` cannot fail, so this cannot either.
        let _ = self.each_on_side(side, rule, |p, zeta, x, normal, area| {
            self.add_force(&mut out, p, zeta, f(x, normal).map(|c| c * area));
            Ok::<_, ShellError>(())
        });
        self.loads_to_nodes(&mut out);
        out
    }

    /// The points of a rule on one side: the shape there, the height ζ, the point, the unit
    /// normal and the area that the point stands for.
    fn each_on_side<E>(
        &self,
        side: Side,
        rule: &[([f64; 3], f64)],
        mut each: impl FnMut(&Shape, f64, Point, Point, f64) -> Result<(), E>,
    ) -> Result<(), E> {
        let zeta = side.zeta();
        for (l, w) in rule {
            let p = shape(self.n, [l[1], l[2]]);
            let g = self.base(&p, zeta);
            let area = cross(g[0], g[1]);
            let size = norm(area);
            if size > 0.0 {
                let normal = area.map(|c| c / size);
                each(&p, zeta, self.position(&p, zeta), normal, w * size)?;
            }
        }
        Ok(())
    }

    /// The nodal loads of a force per area (MPa, global axes) from the point and the unit
    /// normal on one side, with a rule of the caller's; stops at the first error.
    pub fn side_load<E>(
        &self,
        side: Side,
        rule: &[([f64; 3], f64)],
        force: impl Fn(Point, Point) -> Result<Point, E>,
    ) -> Result<Vec<f64>, E> {
        let mut out = vec![0.0; self.unknowns()];
        self.each_on_side(side, rule, |p, zeta, x, normal, area| {
            let f = force(x, normal)?;
            self.add_force(&mut out, p, zeta, f.map(|c| c * area));
            Ok(())
        })?;
        self.loads_to_nodes(&mut out);
        Ok(out)
    }

    /// The nodal loads of a force per area that pushes on the real sides of the sheet, by a rule of the caller's.
    /// `force` gives it (MPa, global axes) from the point and the unit normal; the picked surface is `drawn`.
    ///
    /// Its part along the normal there says which side is pushed: the top when it is below zero, else the
    /// bottom. `real(v, w)` makes the value on that side of the value v on the picked surface and the value
    /// w at the place on the side; both are along the normal.
    ///
    /// Without a `way` it is a pressure and acts on that side, along the normal of the side. With one, its unit
    /// direction d, the whole force keeps that direction: the share |n·d| of it acts on the area of the side and at
    /// its place, the rest on the picked surface. So it grows by 1 + (area of the side/picked area − 1) |n·d|.
    /// Where the picked surface is the pushed side, all is the same as with [`Shell::side_load`], to the last bit.
    ///
    /// The area on the side is the vector ∂x/∂r × ∂x/∂s, with its sign. In a bend that is tighter than the
    /// sheet is thick the side would be folded over (the program refuses such sheets); what is folded back then
    /// takes off what the sheets beside it have too much.
    ///
    /// Also returns, for the top and the bottom, the sizes of the force per area summed over the picked surface
    /// only and as they act.
    pub fn pushed_load<E>(
        &self,
        drawn: Side,
        rule: &[([f64; 3], f64)],
        way: Option<Point>,
        force: impl Fn(Point, Point) -> Result<Point, E>,
        real: impl Fn(f64, Result<f64, E>) -> f64,
    ) -> Result<(Vec<f64>, [[f64; 2]; 2]), E> {
        let mut out = vec![0.0; self.unknowns()];
        let mut areas = [[0.0; 2]; 2];
        self.each_on_side(drawn, rule, |p, zeta, x, normal, area| {
            let whole = force(x, normal)?;
            let along = dot(whole, normal);
            let below = along > 0.0;
            let side = if below { Side::Bottom } else { Side::Top };
            let sums = &mut areas[usize::from(below)];
            let size = way.map_or(along.abs(), |_| norm(whole));
            sums[0] += size * area;
            if side == drawn || along == 0.0 {
                sums[1] += size * area;
                self.add_force(&mut out, p, zeta, whole.map(|c| c * area));
                return Ok(());
            }
            // From the picked surface to the side the area grows by the same share for every weight.
            let (here, there) = (self.base(p, zeta), self.base(p, side.zeta()));
            let weight = area / norm(cross(here[0], here[1]));
            let pushed = cross(there[0], there[1]).map(|c| weight * c);
            let on_side = dot(pushed, normal);
            sums[1] += along.abs() * on_side;
            let at = self.position(p, side.zeta());
            let value = real(along, force(at, normal).map(|t| dot(t, normal)));
            let Some(way) = way else {
                self.add_force(&mut out, p, side.zeta(), pushed.map(|c| value * c));
                return Ok(());
            };
            // The value is q (n·d), so its size times d with the sign of n·d is q |n·d| d.
            let square = dot(way, normal);
            let there = value * square.signum() * on_side;
            self.add_force(&mut out, p, side.zeta(), way.map(|c| there * c));
            let rest = 1.0 - square.abs();
            sums[1] += size * rest * area;
            self.add_force(&mut out, p, zeta, whole.map(|c| rest * area * c));
            Ok(())
        })?;
        self.loads_to_nodes(&mut out);
        Ok((out, areas))
    }

    /// The nodal loads of the share of [`Shell::pushed_load`] that acts on `side` (the top or the bottom), and its size
    /// ∫ v dA. A weight of the rule may be below zero: so what is covered can be taken off.
    pub fn square_load<E>(
        &self,
        [drawn, side]: [Side; 2],
        rule: &[([f64; 3], f64)],
        way: Option<Point>,
        force: impl Fn(Point, Point) -> Result<Point, E>,
        real: impl Fn(f64, Result<f64, E>) -> f64,
    ) -> Result<(Vec<f64>, f64), E> {
        let mut out = vec![0.0; self.unknowns()];
        let mut size = 0.0;
        self.each_on_side(drawn, rule, |p, zeta, x, normal, area| {
            let along = dot(force(x, normal)?, normal);
            if along == 0.0 || (along > 0.0) != (side == Side::Bottom) {
                return Ok(());
            }
            let (pushed, value) = if side == drawn {
                (normal.map(|c| area * c), along)
            } else {
                let (here, there) = (self.base(p, zeta), self.base(p, side.zeta()));
                let weight = area / norm(cross(here[0], here[1]));
                let at = self.position(p, side.zeta());
                (
                    cross(there[0], there[1]).map(|c| weight * c),
                    real(along, force(at, normal).map(|t| dot(t, normal))),
                )
            };
            let on_side = dot(pushed, normal);
            size += along.abs() * on_side;
            let push = match way {
                None => pushed.map(|c| value * c),
                Some(way) => {
                    let there = value * dot(way, normal).signum() * on_side;
                    way.map(|c| there * c)
                }
            };
            self.add_force(&mut out, p, side.zeta(), push);
            Ok(())
        })?;
        self.loads_to_nodes(&mut out);
        Ok((out, size))
    }

    /// Where the nodes are on one side.
    pub fn nodes_on(&self, side: Side) -> Vec<Point> {
        let up = side.zeta() * self.t / 2.0;
        (0..self.n)
            .map(|i| add_scaled(self.x[i], up, self.v[i]))
            .collect()
    }

    /// ∫ f dA over one side.
    pub fn over_area(&self, side: Side, f: impl Fn(Point) -> f64) -> f64 {
        let mut out = 0.0;
        let _ = self.each_on_side(side, tri_rule_degree4(), |_, _, x, _, area| {
            out += area * f(x);
            Ok::<_, ShellError>(())
        });
        out
    }

    /// ∫ f dV.
    pub fn over_volume(&self, f: impl Fn(Point) -> f64) -> f64 {
        let mut out = 0.0;
        for zeta in [-GAUSS, GAUSS] {
            for (l, w) in tri_rule_degree4() {
                let p = shape(self.n, [l[1], l[2]]);
                let g = self.base(&p, zeta);
                out += w * dot(cross(g[0], g[1]), g[2]) * f(self.position(&p, zeta));
            }
        }
        out
    }

    /// ∫ f ds along edge `edge` of [`TRI_EDGES`], in the middle of the sheet.
    pub fn over_edge(&self, edge: usize, f: impl Fn(Point) -> f64) -> f64 {
        edge_points(edge)
            .map(|(at, along, w)| {
                let p = shape(self.n, at);
                let g = self.base(&p, 0.0);
                w * norm(edge_tangent(&g, along)) * f(self.position(&p, 0.0))
            })
            .into_iter()
            .sum()
    }

    /// The nodal loads of a pressure (MPa) at each point of one side. **Above zero it pushes
    /// against the normal n**, from the top towards the bottom, whichever side it acts on; a
    /// pressure inside a tube whose normals point outwards is below zero. The side matters
    /// for curved sheets, whose top and bottom have different areas.
    #[cfg(test)]
    pub fn pressure(&self, side: Side, pressure: impl Fn(Point) -> f64) -> Vec<f64> {
        self.over_side(side, |x, normal| {
            let p = pressure(x);
            normal.map(|c| -p * c)
        })
    }

    /// The nodal loads of a force per area (MPa, global axes) at each point of one side.
    #[cfg(test)]
    pub fn surface_force(&self, side: Side, force: impl Fn(Point) -> Point) -> Vec<f64> {
        self.over_side(side, |x, _| force(x))
    }

    /// The nodal loads of a force per volume (N/mm³, global axes) at each point.
    pub fn body_force(&self, force: impl Fn(Point) -> Point) -> Vec<f64> {
        let mut out = vec![0.0; self.unknowns()];
        for zeta in [-GAUSS, GAUSS] {
            for (l, w) in tri_rule_degree4() {
                let p = shape(self.n, [l[1], l[2]]);
                let g = self.base(&p, zeta);
                let volume = dot(cross(g[0], g[1]), g[2]);
                let f = force(self.position(&p, zeta));
                self.add_force(&mut out, &p, zeta, f.map(|c| c * w * volume));
            }
        }
        self.loads_to_nodes(&mut out);
        out
    }

    /// The nodal loads of a force (N/mm) and a moment (N·mm/mm), global axes, per length of
    /// edge `edge` of [`TRI_EDGES`], at each point of it. Both act on the **middle surface**,
    /// and the length is measured there.
    ///
    /// The part of the moment about the normal turns the sheet in its plane (ψ of the module
    /// notes), not the nodes.
    pub fn edge_load(
        &self,
        edge: usize,
        force: impl Fn(Point) -> Point,
        moment: impl Fn(Point) -> Point,
    ) -> Result<Vec<f64>, ShellError> {
        if edge > 2 {
            return Err(ShellError::Nodes);
        }
        let mut out = vec![0.0; self.unknowns()];
        for (at, along, w) in edge_points(edge) {
            let p = shape(self.n, at);
            let g = self.base(&p, 0.0);
            let w = w * norm(edge_tangent(&g, along));
            let x = self.position(&p, 0.0);
            self.add_force(&mut out, &p, 0.0, force(x).map(|c| c * w));
            let m = moment(x).map(|c| c * w);
            let (turn, normal) = self.sheet_turn(at)?;
            let about = dot(m, normal);
            let rest = add_scaled(m, -about, normal);
            for i in 0..self.n {
                for c in 0..3 {
                    out[PER_NODE * i + c] += about * turn[PER_NODE * i + c];
                    out[PER_NODE * i + 3 + c] += p.h[i] * rest[c];
                }
            }
        }
        self.loads_to_nodes(&mut out);
        Ok(out)
    }

    // ------------------------------------------------------------------ results

    /// Stresses and forces at every node, from the movements of the nodes.
    pub fn results(&self, movements: &[f64]) -> Result<Vec<NodeResult>, ShellError> {
        let mut u = self.to_middle(movements);
        let nodal = self.unknowns();
        for b in 0..2 {
            u[nodal + b] = (0..nodal).map(|j| self.follow[b][j] * u[j]).sum();
        }
        let tied = [self.tie(-1.0)?, self.tie(0.0)?, self.tie(1.0)?];
        let shear = self.shear_forces(&u, &tied[1])?;
        (0..self.n)
            .map(|i| self.node_result(i, &u, &tied, shear[i]))
            .collect()
    }

    /// Q at every node.
    ///
    /// In elements that are wide against their thickness the slope of the shear strain over
    /// the element is mostly noise, while its mean is good: Q is a small difference of large
    /// numbers there. So Q is the mean plus a share of the rest, 1 at first and falling with
    /// the area A of the element, 1/(1 + 0.1 A/t²). (Not from a paper: 0.1 was the best of
    /// 0, 0.01, 0.1, 1 and ∞ on round plates with diameters of 10 to 10 000 thicknesses.) It
    /// changes the values shown, not the solution.
    fn shear_forces(&self, u: &Row, tied: &Tied) -> Result<[Point; 6], ShellError> {
        let g = self.elasticity.across;
        let mut out = [[0.0; 3]; 6];
        let mut normals = [[0.0; 3]; 6];
        for i in 0..self.n {
            let (e, axes) = self.strain_values(NODES[i], 0.0, u, tied)?;
            let q: [f64; 2] = std::array::from_fn(|a| {
                let sum: f64 = (0..2).map(|q| g[a][q] * e[3 + q]).sum();
                SHEAR_FACTOR * self.t * sum
            });
            out[i] = std::array::from_fn(|c| q[1] * axes[0][c] + q[0] * axes[1][c]);
            normals[i] = axes[2];
        }
        // The mean of a parabola is that of the middles of the edges, of a line that of the
        // corners.
        let from = self.n - 3;
        let mean: Point =
            std::array::from_fn(|c| (0..3).map(|i| out[from + i][c]).sum::<f64>() / 3.0);
        let base = self.base(&shape(self.n, CENTRE), 0.0);
        let area = norm(cross(base[0], base[1])) / 2.0;
        let share = 1.0 / (1.0 + 0.1 * area / (self.t * self.t));
        for i in 0..self.n {
            let q: Point = std::array::from_fn(|c| mean[c] + share * (out[i][c] - mean[c]));
            // On a curved element the mean is not quite in the sheet everywhere.
            out[i] = add_scaled(q, -dot(q, normals[i]), normals[i]);
        }
        Ok(out)
    }

    /// The five strains of [`Shell::cartesian`] in the state `u`, and their axes.
    fn strain_values(
        &self,
        at: [f64; 2],
        zeta: f64,
        u: &Row,
        tied: &Tied,
    ) -> Result<([f64; 5], [Point; 3]), ShellError> {
        let (b, base) = self.strains(at, zeta, tied)?;
        let (b, axes, _) = self.cartesian(&b, &base)?;
        let value = |row: Row| (0..self.unknowns() + 2).map(|j| row[j] * u[j]).sum();
        Ok((b.map(value), axes))
    }

    fn node_result(
        &self,
        node: usize,
        u: &Row,
        tied: &[Tied; 3],
        shear: Point,
    ) -> Result<NodeResult, ShellError> {
        let c = self.elasticity.in_plane;
        let mut levels = [[0.0; 6]; 3];
        let mut normal = [0.0; 3];
        for (level, zeta) in [-1.0, 0.0, 1.0].into_iter().enumerate() {
            let (e, axes) = self.strain_values(NODES[node], zeta, u, &tied[level])?;
            let s: [f64; 3] = std::array::from_fn(|a| (0..3).map(|q| c[a][q] * e[q]).sum());
            for (value, (i, j)) in levels[level].iter_mut().zip(PAIRS) {
                *value = s[0] * axes[0][i] * axes[0][j]
                    + s[1] * axes[1][i] * axes[1][j]
                    + s[2] * (axes[0][i] * axes[1][j] + axes[1][i] * axes[0][j]);
            }
            if level == 1 {
                normal = axes[2];
            }
        }
        // Simpson's rule: exact for stresses up to a parabola through the thickness.
        let [bottom, mut middle, top] = levels;
        let t = self.t;
        let membrane = std::array::from_fn(|i| t / 6.0 * (top[i] + 4.0 * middle[i] + bottom[i]));
        let moment = std::array::from_fn(|i| t * t / 12.0 * (top[i] - bottom[i]));
        for (value, (i, j)) in middle.iter_mut().zip(PAIRS) {
            *value += 1.5 / t * (shear[i] * normal[j] + shear[j] * normal[i]);
        }
        Ok(NodeResult {
            normal,
            top,
            middle,
            bottom,
            membrane,
            moment,
            shear,
        })
    }
}

/// Three Gauss points on an edge of [`TRI_EDGES`], exact to degree 5: (r, s), its change from one
/// end of the edge to the other, and the weight.
fn edge_points(edge: usize) -> [([f64; 2], [f64; 2], f64); 3] {
    let [a, b] = TRI_EDGES[edge % 3];
    let along: [f64; 2] = std::array::from_fn(|c| NODES[b][c] - NODES[a][c]);
    let far = 0.5 * FAR;
    [
        (0.5 - far, 5.0 / 18.0),
        (0.5, 8.0 / 18.0),
        (0.5 + far, 5.0 / 18.0),
    ]
    .map(|(place, w)| {
        (
            std::array::from_fn(|c| NODES[a][c] + place * along[c]),
            along,
            w,
        )
    })
}

fn edge_tangent(g: &[Point; 3], along: [f64; 2]) -> Point {
    std::array::from_fn(|c| g[0][c] * along[0] + g[1][c] * along[1])
}

/// What the interpolations of one height ζ hold.
struct Tied {
    /// The `values` of [`interpolate`] for every unknown (six nodes only).
    along: [[Row; 3]; 3],
    /// The same for the covariant strains of [`even_strains`].
    even_along: [[[f64; 3]; 3]; 3],
    /// The mean over the element of ε₁₁, ε₂₂, 2ε₁₂.
    even: [Row; 3],
    /// The factors of the functions of [`shear_space`].
    shear: [Row; 8],
}

/// The two Gauss points of every edge, from its first corner on.
const TIES: [[[f64; 2]; 2]; 3] = [
    [[EDGE_1, 0.0], [EDGE_2, 0.0]],
    [[EDGE_2, EDGE_1], [EDGE_1, EDGE_2]],
    [[0.0, EDGE_2], [0.0, EDGE_1]],
];

/// ε along an edge direction (dr, ds) = (1, 0), (−1, 1), (0, −1) from ε_rr, ε_ss, 2ε_rs.
fn along_edge(edge: usize, e: [f64; 3]) -> f64 {
    match edge {
        0 => e[0],
        1 => e[0] + e[1] - e[2],
        _ => e[1],
    }
}

/// The transverse shear along an edge direction from γ_r and γ_s.
fn shear_along_edge(edge: usize, r: f64, s: f64) -> f64 {
    match edge {
        0 => r,
        1 => s - r,
        _ => -s,
    }
}

/// The covariant strains ε_rr, ε_ss, 2ε_rs (rows) of an even strain ε₁₁, ε₂₂, 2ε₁₂ (columns)
/// of the sheet, from [`Shell::sheet_parts`].
fn even_strains(&[[r1, r2], [s1, s2]]: &[[f64; 2]; 2]) -> [[f64; 3]; 3] {
    [
        [r1 * r1, r2 * r2, r1 * r2],
        [s1 * s1, s2 * s2, s1 * s2],
        [2.0 * r1 * s1, 2.0 * r2 * s2, r1 * s2 + r2 * s1],
    ]
}

/// ε_rr, ε_ss, 2ε_rs (rows) from the strains along the three edges (columns): the inverse of
/// [`along_edge`].
const EDGE_SHARES: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, -1.0, 1.0]];

/// ε_rr, ε_ss, 2ε_rs. The strain along each edge direction is linear in r and s: the first two
/// `values` of its edge are those at the points of [`TIES`], the third is what it grows by
/// from the edge to the opposite corner.
fn interpolate<const N: usize>(values: &[[[f64; N]; 3]; 3], [r, s]: [f64; 2]) -> [[f64; N]; 3] {
    // Along the edge from its first corner, and the area coordinate that is 0 on it.
    let places = [(r, s), (s, 1.0 - r - s), (1.0 - r - s, r)];
    let along: [[f64; N]; 3] = std::array::from_fn(|e| {
        let (x, l) = places[e];
        let (first, second) = ((EDGE_2 - x) / GAUSS, (x - EDGE_1) / GAUSS);
        std::array::from_fn(|j| {
            first * values[e][0][j] + second * values[e][1][j] + l * values[e][2][j]
        })
    });
    EDGE_SHARES.map(|share| std::array::from_fn(|j| (0..3).map(|e| share[e] * along[e][j]).sum()))
}

/// The 8 functions for (γ_r, γ_s): all linear ones, s (r, s) in γ_r with −r (r, s) in γ_s.
/// The last two are along no edge direction on that edge, so the shear along an edge is
/// linear, and two points on it settle it for both elements that share it.
fn shear_space([r, s]: [f64; 2]) -> [[f64; 8]; 2] {
    [
        [1.0, r, s, 0.0, 0.0, 0.0, r * s, s * s],
        [0.0, 0.0, 0.0, 1.0, r, s, -r * r, -r * s],
    ]
}

/// The factors of [`shear_space`] from the 8 values taken: two on every edge, then the means
/// of γ_r and γ_s.
static SHEAR_FROM_TIES: LazyLock<[[f64; 8]; 8]> = LazyLock::new(|| {
    let mut m = [[0.0; 8]; 8];
    for (e, points) in TIES.iter().enumerate() {
        for k in 0..2 {
            let space = shear_space(points[k]);
            m[2 * e + k] = std::array::from_fn(|i| shear_along_edge(e, space[0][i], space[1][i]));
        }
    }
    for (l, w) in tri_rule_degree4() {
        let space = shear_space([l[1], l[2]]);
        for i in 0..8 {
            m[6][i] += 2.0 * w * space[0][i];
            m[7][i] += 2.0 * w * space[1][i];
        }
    }
    // These numbers are fixed and the matrix can be inverted (a test checks it).
    invert(&m).unwrap_or([[f64::NAN; 8]; 8])
});

fn shape(n: usize, [r, s]: [f64; 2]) -> Shape {
    let (h, dh) = shape_2d(n, &[1.0 - r - s, r, s]);
    Shape {
        h,
        dh,
        bubble: 27.0 * r * s * (1.0 - r - s),
        dbubble: [
            27.0 * s * (1.0 - 2.0 * r - s),
            27.0 * r * (1.0 - r - 2.0 * s),
        ],
    }
}

/// Directions per element and node for a mesh of sheets, from the elements alone (nodes on
/// curved surfaces: the mean of the elements' own normals). Elements with 3 or 6 nodes.
///
/// Round every node, two elements belong to the same smooth piece if they share an edge at
/// that node, no third element has this edge, and their normals at the node differ by at
/// most `fold_degrees` (or by as much from opposite, if their corner orders are opposite).
/// Their direction is the mean of the normals, by area, with the sign of each element. All
/// other elements keep their own: at folds and at T-joints.
///
/// The angle has to tell a fold from the steps between flat elements on a curved sheet (a
/// circle of 24 straight pieces has 15° steps). Where the CAD shape is known, its normals and
/// its smooth edges say more than this can.
#[cfg(test)]
pub(crate) fn directions(
    positions: &[Point],
    elements: &[Vec<usize>],
    fold_degrees: f64,
) -> Result<Vec<Vec<Point>>, ShellError> {
    // The elements at every edge (by its end corners), and whether they run along it from the
    // lower to the higher node number.
    let mut edges: HashMap<(usize, usize), Vec<(usize, bool)>> = HashMap::new();
    let mut own: Vec<Vec<Point>> = Vec::with_capacity(elements.len());
    let mut size = Vec::with_capacity(elements.len());
    for (e, nodes) in elements.iter().enumerate() {
        let n = nodes.len();
        if n != 3 && n != 6 {
            return Err(ShellError::Nodes);
        }
        let mut x = [[0.0; 3]; 6];
        for (to, &i) in x.iter_mut().zip(nodes) {
            *to = *positions.get(i).ok_or(ShellError::Nodes)?;
        }
        let area = |at: [f64; 2]| {
            let (_, dh) = shape_2d(n, &[1.0 - at[0] - at[1], at[0], at[1]]);
            let along = |d: usize| -> Point {
                std::array::from_fn(|c| (0..n).map(|i| dh[i][d] * x[i][c]).sum())
            };
            cross(along(0), along(1))
        };
        let normals = NODES[..n].iter().map(|&at| unit(area(at)));
        own.push(normals.collect::<Option<_>>().ok_or(ShellError::Shape)?);
        size.push(norm(area(CENTRE)));
        for [a, b] in TRI_EDGES {
            let (a, b) = (nodes[a], nodes[b]);
            edges
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((e, a < b));
        }
    }
    // The places (element, local node) round every node.
    let mut round: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for (e, nodes) in elements.iter().enumerate() {
        for (i, &node) in nodes.iter().enumerate() {
            round.entry(node).or_default().push((e, i));
        }
    }
    let least = fold_degrees.to_radians().cos();
    let mut out = own.clone();
    for places in round.values() {
        let mut done = vec![false; places.len()];
        for start in 0..places.len() {
            if done[start] {
                continue;
            }
            // The smooth piece from `start` on, with the sign of every element against it.
            done[start] = true;
            let mut piece = vec![(start, 1.0)];
            let mut next = 0;
            while next < piece.len() {
                let (at, sign) = piece[next];
                next += 1;
                let (e, i) = places[at];
                for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                    if i != a && i != b && i != 3 + k {
                        continue;
                    }
                    let (a, b) = (elements[e][a], elements[e][b]);
                    let Some([one, two]) = edges
                        .get(&(a.min(b), a.max(b)))
                        .and_then(|l| <&[_; 2]>::try_from(l.as_slice()).ok())
                    else {
                        continue;
                    };
                    let other = if one.0 == e { two.0 } else { one.0 };
                    let Some(to) = places.iter().position(|p| p.0 == other) else {
                        continue;
                    };
                    // Neighbours with the same normal run along their edge in opposite ways.
                    let turned = if one.1 == two.1 { -1.0 } else { 1.0 };
                    let (o, j) = places[to];
                    if !done[to] && turned * dot(own[e][i], own[o][j]) >= least {
                        done[to] = true;
                        piece.push((to, sign * turned));
                    }
                }
            }
            let mut mean = [0.0; 3];
            for &(at, sign) in &piece {
                let (e, i) = places[at];
                mean = add_scaled(mean, sign * size[e], own[e][i]);
            }
            let Some(mean) = unit(mean) else { continue };
            for (at, sign) in piece {
                let (e, i) = places[at];
                out[e][i] = mean.map(|c| sign * c);
            }
        }
    }
    Ok(out)
}
