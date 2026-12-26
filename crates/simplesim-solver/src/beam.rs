//! A straight beam between two nodes, with shear deformation (Timoshenko).
//!
//! Units: mm, N, MPa, rad. Every node has three movements and three turns (small, as
//! vectors by the right-hand rule), in this order: ux, uy, uz, rx, ry, rz.
//!
//! # Local axes
//! * **x** runs along the beam, from its first end to its second.
//! * **y** is the section's first axis: the given direction, made square to x.
//! * **z** = x × y is the section's second axis.
//!
//! So the axes are right-handed. `second_moment_y` = ∫ z² dA is about y and resists bending
//! in the x-z plane; `second_moment_z` = ∫ y² dA is about z and resists bending in the x-y
//! plane. `shear_area_y` is for shear forces along y, `shear_area_z` for those along z.
//!
//! # Signs of the forces inside
//! [`Forces`] are what the part of the beam beyond a cut (towards the second end) puts on the
//! part before it, along the local axes; moments by the right-hand rule about them. This is
//! the convention of `simplesim_core::section_forces`, and it is the same at both ends:
//! at the second end they are the force and moment on the beam there, at the first end those
//! on the beam there times −1. A pull is above zero. They act at the centre of the area, the
//! torque too. With a line load q along the local axes,
//! the balance of a short piece dx (dF + q dx = 0, dM + x × F dx = 0) gives
//!
//! ```text
//!   N' = −q_x    V_y' = −q_y    V_z' = −q_z    T' = 0    M_y' = V_z    M_z' = −V_y
//! ```
//!
//! and M = ∫ r × (σ x) dA with r = (0, y, z) gives the stress along the beam
//! σ = N/A + M_y z / I_y − M_z y / I_z: M_y above zero pulls the side z > 0, M_z above zero
//! pushes the side y > 0. That is for principal axes; [`crate::section_values`] has the stress
//! for any section.
//!
//! # Stiffness
//! Beam theory with shear: M = E I θ' and V = G A_s (slope − θ), where A_s = κA. In the x-y
//! plane, with v along y and θ about z, take away the straight line between the ends:
//! φ₁ = θ₁ − (v₂ − v₁)/L and φ₂ = θ₂ − (v₂ − v₁)/L. Moments M₁ and M₂ on the ends, with
//! a = (M₂ − M₁)/2 and s = (M₁ + M₂)/2, give M(x) = a + s (2x/L − 1) and V = −2s/L inside.
//! The energy of these forces is
//!
//! ```text
//!   ∫ M²/2EI + V²/2GA_s dx = L a²/2EI + L s² (1 + Φ)/6EI,    Φ = 12 E I / (G A_s L²)
//! ```
//!
//! and their work is M₁φ₁ + M₂φ₂ = a (φ₂ − φ₁) + s (φ₁ + φ₂). By Castigliano's theorem
//!
//! ```text
//!   a = (E I / L) (φ₂ − φ₁)        s = 3 E I / (L (1 + Φ)) (φ₁ + φ₂)
//! ```
//!
//! In the x-z plane a turn about y moves the beam towards −z, so φᵢ = θᵢ + (w₂ − w₁)/L there
//! and all else is the same. Stretch and twist are N = (E A / L)(u₂ − u₁) and
//! T = (G J / L)(θ₂ − θ₁). The beam is thus six springs that do not affect each other:
//! K = Σ k g gᵀ, with g the row that gives the spring's movement from the 12 end movements.
//! That is symmetric, and no rigid-body movement stretches any of the springs.
//!
//! Written out, K has the known terms 12EI/(L³(1+Φ)), 6EI/(L²(1+Φ)), (4+Φ)EI/(L(1+Φ)) and
//! (2−Φ)EI/(L(1+Φ)) (J. S. Przemieniecki, *Theory of Matrix Structural Analysis*, chapter 5 —
//! to be checked). The derivation above does not rely on it.
//!
//! The forces inside are those of the exact solution for forces at the ends, so one element
//! is exact for them: slender beams do not lock, and the shear part is right for stocky ones.
//!
//! # Any section
//! The nodes are at the centre of the area ([`GeneralSection`], [`Beam::general`]). Two things
//! are added to the above.
//!
//! **Axes that are not principal** (I_yz = ∫ y z dA not zero). With σ = E (ε + θ_y' z − θ_z' y),
//! M_y = ∫ z σ dA and M_z = −∫ y σ dA, the two directions of bending are one problem:
//! M = B θ' for the vectors M = (M_y, M_z) and θ, with
//!
//! ```text
//!   B = E [  I_y  −I_yz ]     S = [  f_zz  −f_yz ]
//!         [ −I_yz   I_z ]         [ −f_yz   f_yy ]
//! ```
//!
//! and the energy of the shear forces (V_y, V_z) = (2/L)(−s_z, s_y) is ½ Σ f_ij V_i V_j/G per
//! mm. With a, s, φ₁ and φ₂ now vectors, the same steps as above give
//!
//! ```text
//!   a = (1/L) B (φ₂ − φ₁)        s = (L/3 B⁻¹ + 4/(G L) S)⁻¹ (φ₁ + φ₂)
//! ```
//!
//! A symmetric 2 × 2 matrix [p q; q r] is two springs again:
//! p (g_y + q/p g_z)² + (r − q²/p) g_z². With q = 0 they are the springs from before.
//!
//! **A shear centre (e_y, e_z) away from the centre of the area.** Shear and twist do no work
//! on each other about the shear centre ([`crate::section_values`]), so
//! T − (e_y V_z − e_z V_y) = G J θ_x', and the slopes in φ are those of the line between the
//! shear centres at the ends, which move by v − e_z θ_x and w + e_y θ_x. That puts the twist
//! θ_x₂ − θ_x₁ in the rows of φ. A side load on the nodes of a channel thus also twists it.
//!
//! # Hinges
//! A hinge at an end passes on no M_y and M_z: M is zero there, and the node's turns about y
//! and z are not those of the beam's end. It passes on the forces and the torque. With a hinge
//! at the first end M(x) = m x/L with m = M₂, so V = (−m_z, m_y)/L, the energy is
//! ½ mᵀ (L/3 B⁻¹ + S/(G L)) m, the work mᵀ φ₂, and m = (L/3 B⁻¹ + S/(G L))⁻¹ φ₂. The same goes
//! for a hinge at the second end with −M₁ and φ₁. With two hinges only stretch and twist are left.
//!
//! **What the caller must do.** At a point where every beam end is a hinge, turns that no
//! fixture holds can be turns that nothing resists: the beams there resist only their own
//! twist. The matrix is then singular although nothing is wrong with the frame. For all such
//! points together, also those where a fixture holds some of the three turns but not all:
//! 1. take the block of the assembled stiffness for those of their turns that no fixture
//!    holds (up to three per point);
//! 2. find the turns that this block does not resist: factorise it by Cholesky, always taking
//!    next the turn whose pivot is the largest **against the largest diagonal term of its own
//!    point** in the block before; the turns left when that is below 10⁻¹² are resisted by
//!    nothing. Not against the largest term of the model: a thin rod would then count as
//!    free beside a big beam, and be held although it passes on a twist;
//! 3. hold exactly those turns at zero. That changes no force and no movement: the block is
//!    part of a matrix without negative energy, so a turn that needs no force within the
//!    block needs none anywhere;
//! 4. a moment on such a point that a held turn takes up (its reaction is not zero) is an
//!    error for the user: the point can turn freely under it.
//!
//! Do not hold all turns of such points: a hinge passes on twist, so that would add a support.
//! A matrix that is still singular then means a frame that can really move, such as two beams
//! in one line with hinges at the point between them.
//!
//! # Limits
//! * Straight, one section all along, small movements.
//! * The twist is Saint-Venant's, without the extra stiffness of ends that cannot warp: open
//!   thin sections held at an end twist less than calculated here. The numbers are in
//!   [`crate::section_values`].

use crate::coupling::cross;
use crate::surface::{add_scaled, dot, norm, sub};
use simplesim_core::run::Point;

/// Movements or forces of both ends: (x, y, z, about x, about y, about z) of the first, then
/// of the second.
pub(crate) type Ends = [f64; 12];

/// Ends closer together than this share of their largest coordinate are at the same place:
/// round-off would decide the direction.
const SAME_PLACE: f64 = 1e-9;
/// The smallest sine of the angle between the beam and the direction of its section.
const PARALLEL: f64 = 1e-6;

/// Why a beam cannot be calculated.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub(crate) enum BeamError {
    /// A size of the section or a stiffness of the material. Holds its name.
    #[error("The beam's {0} must be a number above zero.")]
    Property(&'static str),
    /// Poisson's ratio outside (−1, 0.5].
    #[error("Poisson's ratio of the beam's material must be above -1 and at most 0.5.")]
    PoissonRatio,
    /// An end is not at a usable place.
    #[error("The position of an end of the beam is not a usable number.")]
    Position,
    /// Both ends are at the same place.
    #[error("The beam has no length \u{2014} its two ends are at the same place.")]
    NoLength,
    /// The direction of the section is zero or not a number.
    #[error("The direction of the beam's section is not set.")]
    NoDirection,
    /// The direction of the section is along the beam.
    #[error(
        "The direction of the beam's section points along the beam \u{2014} pick one across it."
    )]
    DirectionAlongBeam,
    /// Every value is allowed, but together they are too large or too small for f64.
    #[error(
        "The beam's sizes and material together give a stiffness that is too large or too small."
    )]
    OutOfRange,
}

/// The cross-section; see the module notes for the axes.
#[derive(Debug, Clone, Copy)]
#[cfg(test)]
pub(crate) struct Section {
    /// A (mm²).
    pub area: f64,
    /// I_y = ∫ z² dA (mm⁴).
    pub second_moment_y: f64,
    /// I_z = ∫ y² dA (mm⁴).
    pub second_moment_z: f64,
    /// J (mm⁴), Saint-Venant's: only for a round section the sum of the two above.
    pub torsion_constant: f64,
    /// κ_y A (mm²), for shear forces along y.
    pub shear_area_y: f64,
    /// κ_z A (mm²), for shear forces along z.
    pub shear_area_z: f64,
}

#[cfg(test)]
impl Section {
    /// The same section in the general form.
    fn general(&self) -> GeneralSection {
        GeneralSection {
            area: self.area,
            second_moment_y: self.second_moment_y,
            second_moment_z: self.second_moment_z,
            product: 0.0,
            torsion_constant: self.torsion_constant,
            shear_flexibility: [1.0 / self.shear_area_y, 0.0, 1.0 / self.shear_area_z],
            shear_centre: [0.0; 2],
        }
    }
}

/// Any cross-section: its axes need not be principal, nor its shear centre at the centre of
/// the area, where the nodes are. [`crate::section_values`] makes it from sizes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GeneralSection {
    /// A (mm²).
    pub area: f64,
    /// I_y = ∫ z² dA (mm⁴).
    pub second_moment_y: f64,
    /// I_z = ∫ y² dA (mm⁴).
    pub second_moment_z: f64,
    /// I_yz = ∫ y z dA (mm⁴), with this sign.
    pub product: f64,
    /// J (mm⁴), Saint-Venant's.
    pub torsion_constant: f64,
    /// [f_yy, f_yz, f_zz] (1/mm²): the shear energy per mm is ½ Σ f_ij V_i V_j / G for
    /// forces through the shear centre. Without f_yz these are 1/A_s.
    pub shear_flexibility: [f64; 3],
    /// (e_y, e_z) from the centre of the area to the shear centre (mm).
    pub shear_centre: [f64; 2],
}

/// The material (MPa).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Material {
    /// E.
    pub youngs_modulus: f64,
    /// G.
    pub shear_modulus: f64,
}

impl Material {
    /// G = E / (2 (1 + ν)), the relation of isotropic elasticity.
    pub fn isotropic(youngs_modulus: f64, poissons_ratio: f64) -> Result<Self, BeamError> {
        if !(poissons_ratio > -1.0 && poissons_ratio <= 0.5) {
            return Err(BeamError::PoissonRatio);
        }
        Ok(Self {
            youngs_modulus,
            shear_modulus: youngs_modulus / (2.0 * (1.0 + poissons_ratio)),
        })
    }
}

/// The forces inside the beam at one place; see the module notes for the signs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Forces {
    /// N, a pull above zero (N).
    pub axial: f64,
    /// V_y (N).
    pub shear_y: f64,
    /// V_z (N).
    pub shear_z: f64,
    /// T, about x (N·mm).
    pub torque: f64,
    /// M_y, about y (N·mm).
    pub moment_y: f64,
    /// M_z, about z (N·mm).
    pub moment_z: f64,
}

/// A beam element.
#[derive(Debug, Clone)]
pub(crate) struct Beam {
    /// L (mm).
    pub length: f64,
    /// The local x, y and z as unit vectors in global axes.
    pub axes: [Point; 3],
    /// The springs of the module notes: stiffness, and movement per local end movement. Six,
    /// and two less for each hinge.
    springs: Vec<(f64, Ends)>,
    /// For one hinge: what the moment at the other end is under a line load.
    propped: Option<Propped>,
}

/// The moment at the stiff end of a beam with one hinge, under a uniform line load.
#[derive(Debug, Clone)]
struct Propped {
    /// φ about y and z at the stiff end per local end movement.
    rows: [Ends; 2],
    /// The moments (M_y, M_z) that hold the stiff end still, per (q_z, −q_y).
    moment: [[f64; 2]; 2],
}

/// The largest and the smallest value of a force along a beam.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Extremes {
    /// The smallest value (N or N·mm).
    pub smallest: f64,
    /// Where it is, from the first end (mm); the first place if there are several.
    pub smallest_at: f64,
    /// The largest value (N or N·mm).
    pub largest: f64,
    /// Where it is, from the first end (mm); the first place if there are several.
    pub largest_at: f64,
}

impl Forces {
    /// In the order of the fields.
    pub fn list(&self) -> [f64; 6] {
        [
            self.axial,
            self.shear_y,
            self.shear_z,
            self.torque,
            self.moment_y,
            self.moment_z,
        ]
    }
}

impl Beam {
    /// The beam from `ends[0]` to `ends[1]`. `first_axis` says where the section's first axis
    /// (local y) points; only its part square to the beam counts, and its length does not.
    /// For a section with principal axes y and z and the shear centre at the centre.
    #[cfg(test)]
    pub fn new(
        ends: [Point; 2],
        first_axis: Point,
        section: &Section,
        material: &Material,
    ) -> Result<Self, BeamError> {
        for (value, name) in [
            (section.area, "area"),
            (section.second_moment_y, "second moment of area about y"),
            (section.second_moment_z, "second moment of area about z"),
            (section.torsion_constant, "torsion constant"),
            (section.shear_area_y, "shear area along y"),
            (section.shear_area_z, "shear area along z"),
        ] {
            if !(value > 0.0 && value.is_finite()) {
                return Err(BeamError::Property(name));
            }
        }
        Self::general(
            ends,
            first_axis,
            &section.general(),
            material,
            [false, false],
        )
    }

    /// The same for any section. `hinges` says which ends are hinges; the module notes say
    /// what a caller must do for points where all beams have one.
    pub fn general(
        ends: [Point; 2],
        first_axis: Point,
        section: &GeneralSection,
        material: &Material,
        hinges: [bool; 2],
    ) -> Result<Self, BeamError> {
        let [f_yy, f_yz, f_zz] = section.shear_flexibility;
        for (value, name) in [
            (section.area, "area"),
            (section.second_moment_y, "second moment of area about y"),
            (section.second_moment_z, "second moment of area about z"),
            (section.torsion_constant, "torsion constant"),
            (f_yy, "shear flexibility along y"),
            (f_zz, "shear flexibility along z"),
            (material.youngs_modulus, "Young's modulus"),
            (material.shear_modulus, "shear modulus"),
        ] {
            if !(value > 0.0 && value.is_finite()) {
                return Err(BeamError::Property(name));
            }
        }
        let [e_y, e_z] = section.shear_centre;
        if ![section.product, f_yz, e_y, e_z]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err(BeamError::OutOfRange);
        }
        let (length, axes) = local_axes(ends, first_axis)?;
        let (springs, propped) = springs(length, section, material, hinges);
        // A turn of the line between the ends counts by 2/L in both the row and the force.
        let turn = 2.0 / length;
        // Not above zero if the product of inertia is larger than any section can have.
        let usable = |k: f64| k > 0.0 && k.is_normal();
        if !(springs.iter()).all(|(k, _)| usable(*k) && usable(k * (turn * turn))) {
            return Err(BeamError::OutOfRange);
        }
        Ok(Self {
            length,
            axes,
            springs,
            propped,
        })
    }

    /// The stiffness in global axes, by rows (N/mm, N, N·mm).
    pub fn stiffness(&self) -> [Ends; 12] {
        let mut out = [[0.0; 12]; 12];
        for (k, row) in &self.springs {
            let g = self.to_global(row);
            for i in 0..12 {
                for j in 0..12 {
                    // g g first: the matrix is then symmetric to the last digit.
                    out[i][j] += k * (g[i] * g[j]);
                }
            }
        }
        out
    }

    /// How the place at the share `t` of the length, on the line through the centre, moves and turns
    /// with the ends, for a beam without hinges:
    ///
    /// ```text
    ///   θ = (1 − t) θ₁ + t θ₂
    ///   u = (1 − t) u₁ + t u₂ + L/2 t (1 − t) (θ₁ − θ₂) × x
    /// ```
    ///
    /// With an even curvature θ is linear, and u' = θ × x + γ with an even γ from shear gives this u:
    /// so even bending and even shear are exact, together with every rigid movement. What is left out
    /// is the change of the curvature within one element.
    pub fn motion(&self, ends: [Point; 2], t: f64) -> crate::shell::Motion {
        let mut moves: [Vec<f64>; 3] = std::array::from_fn(|_| vec![0.0; 12]);
        let mut turns = moves.clone();
        let x = self.axes[0];
        let bow = self.length / 2.0 * t * (1.0 - t);
        for (end, share, sign) in [(0, 1.0 - t, 1.0), (1, t, -1.0)] {
            for c in 0..3 {
                moves[c][6 * end + c] = share;
                turns[c][6 * end + 3 + c] = share;
                // θ × x for a unit turn about each axis.
                let mut e = [0.0; 3];
                e[c] = 1.0;
                let way = cross(e, x);
                for k in 0..3 {
                    moves[k][6 * end + 3 + c] = sign * bow * way[k];
                }
            }
        }
        crate::shell::Motion {
            at: std::array::from_fn(|c| (1.0 - t) * ends[0][c] + t * ends[1][c]),
            normal: x,
            moves,
            turns,
        }
    }

    /// The nodal forces and moments, in global axes, that stand for a uniform line load `q`
    /// (N per mm of the beam's length, global axes, on the line of centroids). Finite only
    /// for a finite `q`.
    ///
    /// They are the forces that hold both ends still, times −1. Held ends take q L/2 each.
    /// Across the beam, along y, V_y = q (L/2 − x) and M_z = C − q x (L − x)/2 (module notes);
    /// the ends do not turn against each other if ∫ M_z dx = 0, so C = q L²/12.
    ///
    /// **Shear deformation does not change them:** it adds ∫ V dx / (G A_s) to the movement of
    /// one end against the other, which is zero for this V, and nothing to the turns. That
    /// is so for a uniform load only. It does move the points between the ends, by q L²/8GA_s
    /// in the middle, which shows when there is a node.
    ///
    /// **Any section:** V is zero on average, so the shear centre's place adds no twist of
    /// one end against the other, and the above holds. In between the beam does twist, because
    /// the load is on the line of centroids: T is zero, T − (e_y V_z − e_z V_y) is not.
    ///
    /// **Hinges:** with two, only q L/2 each is left (M = q x (L − x)/2). With one, the
    /// turn φ of the other end under that M is L³/24 B⁻¹ (q_z, −q_y) (by virtual work with
    /// M = m x/L, for which the shear force of the load does no work), and the moment of the
    /// module notes that turns it back is added.
    pub fn line_load(&self, q: Point) -> Ends {
        self.to_global(&self.line_load_local(q))
    }

    fn line_load_local(&self, q: Point) -> Ends {
        let l = self.length;
        let half = self.axes.map(|a| dot(a, q) * l / 2.0);
        if let Some(Propped { rows, moment }) = &self.propped {
            let q = [half[2] * 2.0 / l, -half[1] * 2.0 / l];
            let m = moment.map(|row| row[0] * q[0] + row[1] * q[1]);
            return std::array::from_fn(|i| {
                let ends = if i % 6 < 3 { half[i % 6] } else { 0.0 };
                ends - m[0] * rows[0][i] - m[1] * rows[1][i]
            });
        }
        let stiff = self.springs.len() == 6;
        let sixth = if stiff { l / 6.0 } else { 0.0 };
        let (my, mz) = (-half[2] * sixth, half[1] * sixth);
        [
            half[0], half[1], half[2], 0.0, my, mz, //
            half[0], half[1], half[2], 0.0, -my, -mz,
        ]
    }

    /// The forces inside the beam at its first and second end, from its end movements in
    /// global axes and the uniform line load `q` on it (as in [`Beam::line_load`]; zero if
    /// there is none).
    pub fn end_forces(&self, movements: &Ends, q: Point) -> [Forces; 2] {
        // On the beam: K u and the forces that hold the ends still under the load.
        let mut on_ends = self.line_load_local(q).map(|f| -f);
        for (k, row) in &self.springs {
            let g = self.to_global(row);
            let force = k * (0..12).map(|i| g[i] * movements[i]).sum::<f64>();
            for i in 0..12 {
                on_ends[i] += force * row[i];
            }
        }
        [(0, -1.0), (6, 1.0)].map(|(at, sign)| Forces {
            axial: sign * on_ends[at],
            shear_y: sign * on_ends[at + 1],
            shear_z: sign * on_ends[at + 2],
            torque: sign * on_ends[at + 3],
            moment_y: sign * on_ends[at + 4],
            moment_z: sign * on_ends[at + 5],
        })
    }

    /// The forces inside at `x` mm from the first end, from those at the first end (from
    /// [`Beam::end_forces`]) and the uniform line load `q` (global axes): the balance of the
    /// module notes, integrated.
    pub fn forces_at(&self, start: &Forces, q: Point, x: f64) -> Forces {
        let [q_x, q_y, q_z] = self.axes.map(|a| dot(a, q));
        let half = x * x / 2.0;
        Forces {
            axial: start.axial - q_x * x,
            shear_y: start.shear_y - q_y * x,
            shear_z: start.shear_z - q_z * x,
            torque: start.torque,
            moment_y: start.moment_y + start.shear_z * x - q_z * half,
            moment_z: start.moment_z - start.shear_y * x + q_y * half,
        }
    }

    /// The extremes of each force along the beam, in the order of [`Forces::list`]. They are at
    /// the ends, and for the moments also where the shear force is zero.
    ///
    /// The highest stress need not be at any of these places when several forces act together:
    /// look at places in between too.
    pub fn extremes(&self, start: &Forces, q: Point) -> [Extremes; 6] {
        let first = start.list();
        let mut out = first.map(|v| Extremes {
            smallest: v,
            smallest_at: 0.0,
            largest: v,
            largest_at: 0.0,
        });
        let zero = |shear: f64, q: f64| {
            let x = shear / q;
            (x > 0.0 && x < self.length).then_some(x)
        };
        let inside = [
            zero(start.shear_y, dot(self.axes[1], q)),
            zero(start.shear_z, dot(self.axes[2], q)),
        ];
        for x in inside.into_iter().flatten().chain([self.length]) {
            let here = self.forces_at(start, q, x).list();
            for (e, v) in out.iter_mut().zip(here) {
                if v < e.smallest {
                    (e.smallest, e.smallest_at) = (v, x);
                }
                if v > e.largest {
                    (e.largest, e.largest_at) = (v, x);
                }
            }
        }
        out
    }

    /// Each of the four vectors of `local` in global axes.
    fn to_global(&self, local: &Ends) -> Ends {
        std::array::from_fn(|i| {
            let (block, c) = (i / 3 * 3, i % 3);
            (0..3).map(|a| local[block + a] * self.axes[a][c]).sum()
        })
    }
}

/// The length and the local axes; see the module notes.
fn local_axes(ends: [Point; 2], first_axis: Point) -> Result<(f64, [Point; 3]), BeamError> {
    let along = sub(ends[1], ends[0]);
    let length = norm(along);
    let largest = |v: &[f64]| v.iter().fold(0.0_f64, |m, c| m.max(c.abs()));
    if !(ends.as_flattened().iter().all(|c| c.is_finite()) && length.is_finite()) {
        return Err(BeamError::Position);
    }
    if length <= SAME_PLACE * largest(ends.as_flattened()) || length == 0.0 {
        return Err(BeamError::NoLength);
    }
    let x = along.map(|c| c / length);

    let size = largest(&first_axis);
    if !(size > 0.0 && first_axis.iter().all(|c| c.is_finite())) {
        return Err(BeamError::NoDirection);
    }
    // To a like size first, so that no square overflows or vanishes.
    let d = first_axis.map(|c| c / size);
    let across = add_scaled(d, -dot(d, x), x);
    let sine = norm(across) / norm(d);
    if sine < PARALLEL {
        return Err(BeamError::DirectionAlongBeam);
    }
    // Twice, or y would not be square to x for a direction close to the beam's.
    let across = add_scaled(across, -dot(across, x), x);
    let across_length = norm(across);
    let y = across.map(|c| c / across_length);
    Ok((length, [x, y, cross(x, y)]))
}

/// A symmetric 2 × 2 matrix [p q; q r] as (p, q, r).
type Pair = [f64; 3];

/// The inverse of a symmetric 2 × 2 matrix. Exactly 1/p and 1/r if q is zero.
fn inverse([p, q, r]: Pair) -> Pair {
    let first = 1.0 / (p - q / r * q);
    [first, -q / r * first, 1.0 / (r - q / p * q)]
}

/// The springs of the module notes, in local axes.
fn springs(
    l: f64,
    s: &GeneralSection,
    m: &Material,
    hinges: [bool; 2],
) -> (Vec<(f64, Ends)>, Option<Propped>) {
    let (e, g) = (m.youngs_modulus, m.shear_modulus);
    let [e_y, e_z] = s.shear_centre;
    let [f_yy, f_yz, f_zz] = s.shear_flexibility;
    let bending = [
        e * s.second_moment_y,
        -(e * s.product),
        e * s.second_moment_z,
    ];
    let bend_flexibility = inverse(bending);
    let shear_flexibility = [f_zz, -f_yz, f_yy];
    // The stiffness of the moments against φ: L/3 B⁻¹ and `share`/(G L) S, inverted.
    let with_shear = |share: f64| -> Pair {
        inverse(std::array::from_fn(|i| {
            l / 3.0 * bend_flexibility[i] + share / (g * l) * shear_flexibility[i]
        }))
    };
    // k (g_y, g_z) as two springs.
    let pair = |[p, q, r]: Pair, [y, z]: [Ends; 2]| {
        let both = std::array::from_fn(|i| y[i] + q / p * z[i]);
        [(p, both), (r - q / p * q, z)]
    };
    let c = 1.0 / l;
    // The part of φ from the slope of the line between the shear centres, about y and z.
    // Per row: ux, uy, uz, rx, ry, rz of the first end, then of the second.
    #[rustfmt::skip]
    let slopes: [Ends; 2] = [
        [0.0, 0.0, -c, -c * e_y, 0.0, 0.0, 0.0, 0.0, c, c * e_y, 0.0, 0.0],
        [0.0, c, 0.0, -c * e_z, 0.0, 0.0, 0.0, -c, 0.0, c * e_z, 0.0, 0.0],
    ];
    // `slope` times that, with the turns of the ends times `first` and `second`.
    let rows = |slope: f64, first: f64, second: f64| -> [Ends; 2] {
        [0, 1].map(|axis| {
            let mut row = slopes[axis].map(|v| slope * v);
            (row[4 + axis], row[10 + axis]) = (first, second);
            row
        })
    };
    let (mut stretch, mut twist) = ([0.0; 12], [0.0; 12]);
    (stretch[0], stretch[6]) = (-1.0, 1.0);
    (twist[3], twist[9]) = (-1.0, 1.0);
    let mut out = vec![
        (e * s.area / l, stretch),
        (g * s.torsion_constant / l, twist),
    ];
    match hinges {
        [false, false] => {
            // φ₂ − φ₁: the same moment all along. Then φ₁ + φ₂: with shear.
            out.extend(pair(bending.map(|b| b / l), rows(0.0, -1.0, 1.0)));
            out.extend(pair(with_shear(4.0), rows(2.0, 1.0, 1.0)));
            (out, None)
        }
        [true, true] => (out, None),
        [at_first, _] => {
            // φ of the end that is not a hinge.
            let (rows, sign) = if at_first {
                (rows(1.0, 0.0, 1.0), -1.0)
            } else {
                (rows(1.0, 1.0, 0.0), 1.0)
            };
            let k = with_shear(1.0);
            out.extend(pair(k, rows));
            let by_load = sign * l.powi(3) / 24.0;
            let (k, b) = (full(k), full(bend_flexibility));
            let moment =
                [0, 1].map(|i| [0, 1].map(|j| by_load * (k[i][0] * b[0][j] + k[i][1] * b[1][j])));
            (out, Some(Propped { rows, moment }))
        }
    }
}

fn full([p, q, r]: Pair) -> [[f64; 2]; 2] {
    [[p, q], [q, r]]
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    //! The expected values are beam theory, by hand: M = E I θ', V = G A_s (slope − θ) and
    //! statics, integrated along each beam. No value is from a book.

    use super::*;
    use crate::checks::jacobi_eigen;
    use crate::connectors::small_solve;

    const E: f64 = 210_000.0;
    const NU: f64 = 0.3;
    /// Of the general beam (mm).
    const L: f64 = 400.0;
    const NO_LOAD: Point = [0.0; 3];
    /// Beam and first axis: along the global axes, then general ones.
    const DIRECTIONS: [(Point, Point); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
        ([1.0, 2.0, 3.0], [0.0, 0.0, 1.0]),
        ([-3.0, 1.0, -2.0], [1.0, 1.0, 0.0]),
        ([0.2, -5.0, 0.7], [-4.0, 1.0, 9.0]),
        ([-1.0, -1.0, 0.1], [-1.0, -0.8, 0.1]),
    ];

    fn steel() -> Material {
        Material::isotropic(E, NU).unwrap()
    }

    /// A rectangle b (along y) by h (along z). κ = 5/6 here and J = 0.2 h b³ are just numbers
    /// for the tests, which take them as given.
    fn rectangle(b: f64, h: f64) -> Section {
        Section {
            area: b * h,
            second_moment_y: b * h.powi(3) / 12.0,
            second_moment_z: h * b.powi(3) / 12.0,
            torsion_constant: 0.2 * h * b.powi(3),
            shear_area_y: 5.0 / 6.0 * b * h,
            // Not the same as along y, so that a mix-up shows.
            shear_area_z: 0.7 * b * h,
        }
    }

    /// Keeps the largest error of a group of tests; `cargo test -- --nocapture` shows it.
    struct Worst(&'static str, f64, f64);

    impl Worst {
        /// `error` against `scale`, which must be at most the limit.
        fn check(&mut self, error: f64, scale: f64, what: &str) {
            // Terms that are all exactly zero (beams along a global axis) have no scale.
            let relative = if error == 0.0 {
                0.0
            } else {
                error.abs() / scale
            };
            assert!(
                relative <= self.2,
                "{}, {what}: {relative:e} > {:e}",
                self.0,
                self.2
            );
            self.1 = self.1.max(relative);
        }

        /// Three movements and three turns (times `length`, to compare them with the
        /// movements), against the largest of the six.
        fn moved(&mut self, got: [f64; 6], want: [f64; 6], length: f64, what: &str) {
            let scale = |i: usize| if i < 3 { 1.0 } else { length };
            let largest = (0..6).fold(0.0_f64, |m, i| m.max((want[i] * scale(i)).abs()));
            for i in 0..6 {
                let error = (got[i] - want[i]) * scale(i);
                self.check(error, largest, &format!("{what}: {got:?}, not {want:?}"));
            }
        }

        /// The same for forces (times `length`, to compare them with the moments).
        fn carried(&mut self, got: &Forces, want: [f64; 6], length: f64, what: &str) {
            self.moved(
                list(got).map(|f| f * length),
                want.map(|f| f * length),
                1.0 / length,
                what,
            );
        }
    }

    impl Drop for Worst {
        fn drop(&mut self) {
            println!(
                "largest error, {}: {:.1e} (limit {:.1e})",
                self.0, self.1, self.2
            );
        }
    }

    /// Beams between nodes; node i to node i + 1.
    struct Line {
        beams: Vec<Beam>,
    }

    impl Line {
        /// `count` equal beams from a point away from the origin, `length` in all.
        fn new(dir: (Point, Point), length: f64, count: usize, section: &Section) -> Self {
            let step = length / count as f64 / norm(dir.0);
            let node = |i: usize| add_scaled([30.0, -70.0, 110.0], step * i as f64, dir.0);
            let beams = (0..count)
                .map(|i| Beam::new([node(i), node(i + 1)], dir.1, section, &steel()).unwrap())
                .collect();
            Self { beams }
        }

        fn axes(&self) -> [Point; 3] {
            self.beams[0].axes
        }

        /// The movements for forces at the nodes (`forces`, global) and a line load on all
        /// beams, with the unknowns `held` at zero.
        fn solve(&self, held: &[usize], forces: &[f64], q: Point) -> Vec<f64> {
            let n = 6 * (self.beams.len() + 1);
            let mut k = vec![0.0; n * n];
            let mut f = forces.to_vec();
            assert_eq!(f.len(), n);
            for (e, beam) in self.beams.iter().enumerate() {
                let (ke, fe) = (beam.stiffness(), beam.line_load(q));
                for i in 0..12 {
                    f[6 * e + i] += fe[i];
                    for j in 0..12 {
                        k[(6 * e + i) * n + 6 * e + j] += ke[i][j];
                    }
                }
            }
            let free: Vec<usize> = (0..n).filter(|i| !held.contains(i)).collect();
            let mut a: Vec<f64> = (free.iter())
                .flat_map(|i| free.iter().map(|j| k[i * n + j]).collect::<Vec<_>>())
                .collect();
            let mut x: Vec<f64> = free.iter().map(|i| f[*i]).collect();
            small_solve(&mut a, free.len(), &mut x, 1).unwrap();
            let mut u = vec![0.0; n];
            for (i, v) in free.iter().zip(x) {
                u[*i] = v;
            }
            u
        }

        /// The forces inside at both ends of every beam.
        fn forces(&self, u: &[f64], q: Point) -> Vec<[Forces; 2]> {
            (self.beams.iter().enumerate())
                .map(|(e, b)| b.end_forces(&u[6 * e..6 * e + 12].try_into().unwrap(), q))
                .collect()
        }

        /// Movements (3) and turns (3) of a node along the local axes.
        fn local(&self, u: &[f64], node: usize) -> [f64; 6] {
            let axes = self.axes();
            std::array::from_fn(|i| {
                let at = 6 * node + i / 3 * 3;
                dot(axes[i % 3], [u[at], u[at + 1], u[at + 2]])
            })
        }

        /// Local forces and moments at a node as global forces at all nodes.
        fn load(&self, node: usize, local: [f64; 6]) -> Vec<f64> {
            let mut f = vec![0.0; 6 * (self.beams.len() + 1)];
            for i in 0..6 {
                for c in 0..3 {
                    f[6 * node + i / 3 * 3 + c] += local[i] * self.axes()[i % 3][c];
                }
            }
            f
        }
    }

    fn vector(axes: &[Point; 3], local: Point) -> Point {
        std::array::from_fn(|c| (0..3).map(|a| local[a] * axes[a][c]).sum())
    }

    fn list(f: &Forces) -> [f64; 6] {
        [
            f.axial, f.shear_y, f.shear_z, f.torque, f.moment_y, f.moment_z,
        ]
    }

    fn clamp(node: usize) -> Vec<usize> {
        (6 * node..6 * node + 6).collect()
    }

    /// The movement of the free end of a cantilever for `p` there, all local.
    /// Along y: M(x) = F (L − x), so u = F L³/3EI + F L/GA_s and θ_z = F L²/2EI; a moment M
    /// there: u = M L²/2EI, θ = M L/EI. Along z the turn is about −y.
    fn tip(s: &Section, l: f64, p: [f64; 6]) -> [f64; 6] {
        let g = E / 2.6;
        let bend = |i: f64, area: f64, f: f64, m: f64| {
            (
                f * (l.powi(3) / (3.0 * E * i) + l / (g * area)) + m * l * l / (2.0 * E * i),
                f * l * l / (2.0 * E * i) + m * l / (E * i),
            )
        };
        let (v, turn_z) = bend(s.second_moment_z, s.shear_area_y, p[1], p[5]);
        let (w, turn_minus_y) = bend(s.second_moment_y, s.shear_area_z, p[2], -p[4]);
        [
            p[0] * l / (E * s.area),
            v,
            w,
            p[3] * l / (g * s.torsion_constant),
            -turn_minus_y,
            turn_z,
        ]
    }

    #[test]
    fn local_axes_follow_the_stated_rule() {
        let s = rectangle(12.0, 30.0);
        // Along X with the first axis up: z = x × y = X × Z = −Y.
        let b = Beam::new([[0.0; 3], [5.0, 0.0, 0.0]], [3.0, 0.0, 2.0], &s, &steel()).unwrap();
        assert_eq!(b.length, 5.0);
        assert_eq!(b.axes, [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]);
        let mut worst = Worst("local axes", 0.0, 1e-15);
        let nearly = ([1.0, 2.0, 3.0], [1.0, 2.0, 3.000_1]);
        for dir in DIRECTIONS.into_iter().chain([nearly]) {
            let axes = Line::new(dir, L, 1, &s).axes();
            for i in 0..3 {
                for j in 0..3 {
                    let want = f64::from(i == j);
                    worst.check(dot(axes[i], axes[j]) - want, 1.0, "square");
                }
            }
            worst.check(
                dot(cross(axes[0], axes[1]), axes[2]) - 1.0,
                1.0,
                "right-handed",
            );
            worst.check(dot(axes[0], dir.0) / norm(dir.0) - 1.0, 1.0, "x");
            assert!(dot(axes[1], dir.1) > 0.0);
            worst.check(dot(axes[2], dir.1) / norm(dir.1), 1.0, "y");
        }
        // The size of the direction does not count.
        for size in [1e-300, 1e300] {
            let far = add_scaled([0.0; 3], size, [0.0, 1.0, 0.0]);
            let (_, axes) = local_axes([[0.0; 3], [5.0, 0.0, 0.0]], far).unwrap();
            assert_eq!(axes[1], [0.0, 1.0, 0.0]);
        }
    }

    #[test]
    fn cantilever_with_forces_at_the_tip() {
        let s = rectangle(12.0, 30.0);
        let mut worst = Worst("cantilever, tip forces, stretch and twist", 0.0, 1e-9);
        for dir in DIRECTIONS {
            for count in [1, 2, 7] {
                let line = Line::new(dir, L, count, &s);
                // Along x, y, z and a torque, then a moment about y and z; one at a time.
                let one = [2e4, 100.0, 100.0, 3e4, 5e4, 5e4];
                for (i, size) in one.into_iter().enumerate() {
                    let mut p = [0.0; 6];
                    p[i] = size;
                    let u = line.solve(&clamp(0), &line.load(count, p), NO_LOAD);
                    let what = format!("{dir:?}, {count} beams, load {i}");
                    worst.moved(line.local(&u, count), tip(&s, L, p), L, &what);
                }
            }
        }
    }

    /// The stiffness of the second end with the first held is the inverse of the movements
    /// for unit forces there. This is how the bar of a bolt is made (`connectors`), so it is
    /// a second way to the same matrix, for all its terms at once.
    #[test]
    fn stiffness_is_the_inverse_of_the_flexibility() {
        let s = rectangle(12.0, 30.0);
        let mut worst = Worst("stiffness times flexibility", 0.0, 1e-13);
        for l in [3.0, L, 9e3] {
            let k = Line::new(DIRECTIONS[0], l, 1, &s).beams[0].stiffness();
            for j in 0..6 {
                let mut p = [0.0; 6];
                p[j] = 1.0;
                let u = tip(&s, l, p);
                for i in 0..6 {
                    // Global Z is local z here, and x and y are the same too.
                    let terms = std::array::from_fn::<f64, 6, _>(|m| k[6 + i][6 + m] * u[m]);
                    let size = terms.iter().fold(1.0_f64, |m, t| m.max(t.abs()));
                    worst.check(terms.iter().sum::<f64>() - p[i], size, "K F = 1");
                }
            }
        }
    }

    #[test]
    fn beam_fixed_at_both_ends() {
        let s = rectangle(12.0, 30.0);
        let g = E / 2.6;
        let (f, q) = (900.0, 4.0);
        let mut moves = Worst("fixed at both ends, movement", 0.0, 1e-9);
        let mut loads = Worst("fixed at both ends, forces and reactions", 0.0, 1e-9);
        for dir in DIRECTIONS {
            for count in [2, 6] {
                let line = Line::new(dir, L, count, &s);
                let (mid, last) = (count / 2, count - 1);
                let held = [clamp(0), clamp(count)].concat();
                for (axis, i, area) in [
                    (1, s.second_moment_z, s.shear_area_y),
                    (2, s.second_moment_y, s.shear_area_z),
                ] {
                    let what = format!("{dir:?}, {count} beams, along {axis}");
                    let along = |v: f64| {
                        let mut p = [0.0; 6];
                        p[axis] = v;
                        p
                    };
                    // V along the axis; M' = −V in the x-y plane, +V in the x-z plane.
                    let inside = |v: f64, m: f64| {
                        let mut p = along(v);
                        p[6 - axis] = if axis == 1 { m } else { -m };
                        p
                    };

                    // Force in the middle: u = F L³/192EI + F L/4GA_s; M = F L/8 at the ends
                    // and −F L/8 in the middle; F/2 at each end.
                    let u = line.solve(&held, &line.load(mid, along(f)), NO_LOAD);
                    let want = f * L.powi(3) / (192.0 * E * i) + f * L / (4.0 * g * area);
                    moves.moved(line.local(&u, mid), along(want), L, &what);
                    let forces = line.forces(&u, NO_LOAD);
                    let m = f * L / 8.0;
                    loads.carried(&forces[0][0], inside(f / 2.0, m), L, &what);
                    loads.carried(&forces[mid - 1][1], inside(f / 2.0, -m), L, &what);
                    loads.carried(&forces[mid][0], inside(-f / 2.0, -m), L, &what);
                    loads.carried(&forces[last][1], inside(-f / 2.0, m), L, &what);

                    // Uniform load: u = q L⁴/384EI + q L²/8GA_s; M = q L²/12 at the ends and
                    // q L²/12 − q L²/8 = −q L²/24 in the middle; q L/2 at each end.
                    let load = line.axes()[axis].map(|c| q * c);
                    let u = line.solve(&held, &line.load(0, [0.0; 6]), load);
                    let want = q * L.powi(4) / (384.0 * E * i) + q * L * L / (8.0 * g * area);
                    moves.moved(line.local(&u, mid), along(want), L, &what);
                    let forces = line.forces(&u, load);
                    let m = q * L * L / 12.0;
                    loads.carried(&forces[0][0], inside(q * L / 2.0, m), L, &what);
                    loads.carried(&forces[mid - 1][1], inside(0.0, -m / 2.0), L, &what);
                    loads.carried(&forces[last][1], inside(-q * L / 2.0, m), L, &what);
                }
                // One beam, held at both ends: only the fixed-end forces are left.
                let one = &Line::new(dir, L, 1, &s).beams[0];
                let load = vector(&one.axes, [0.0, q, 0.0]);
                let [start, end] = one.end_forces(&[0.0; 12], load);
                let m = q * L * L / 12.0;
                let v = q * L / 2.0;
                loads.carried(&start, [0.0, v, 0.0, 0.0, 0.0, m], L, "one beam");
                loads.carried(&end, [0.0, -v, 0.0, 0.0, 0.0, m], L, "one beam");
            }
        }
    }

    /// Held at the first end, the second end only carried: the reaction there depends on the
    /// shear part of both the beam and the load. The free end would move q L⁴/8EI + q L²/2GA_s
    /// and a force R moves it back R (L³/3EI + L/GA_s).
    #[test]
    fn propped_cantilever_with_a_uniform_load() {
        let s = rectangle(240.0, 150.0);
        let g = E / 2.6;
        let q = 60.0;
        let mut worst = Worst("propped cantilever, reaction and moment", 0.0, 1e-9);
        for (count, dir) in [(1, DIRECTIONS[0]), (5, DIRECTIONS[0]), (4, DIRECTIONS[1])] {
            let line = Line::new(dir, L, count, &s);
            // The movement of the last node along local y, which is a global axis here.
            let axis = (0..3).find(|c| line.axes()[1][*c].abs() == 1.0).unwrap();
            let held = [clamp(0), vec![6 * count + axis]].concat();
            let load = line.axes()[1].map(|c| q * c);
            let u = line.solve(&held, &line.load(0, [0.0; 6]), load);
            let forces = line.forces(&u, load);
            let (ei, ga) = (E * s.second_moment_z, g * s.shear_area_y);
            let r = (q * L.powi(4) / (8.0 * ei) + q * L * L / (2.0 * ga))
                / (L.powi(3) / (3.0 * ei) + L / ga);
            // The shear part is not small here: 3qL/8 without it.
            assert!(r > 1.05 * 3.0 * q * L / 8.0);
            let start = [0.0, q * L - r, 0.0, 0.0, 0.0, q * L * L / 2.0 - r * L];
            worst.carried(&forces[0][0], start, L, "held end");
            let end = [0.0, -r, 0.0, 0.0, 0.0, 0.0];
            worst.carried(&forces[count - 1][1], end, L, "carried end");
        }
    }

    /// A tip force and moment and a line load, all in general directions. By statics, with
    /// a = L − x: N = P_x + q_x a, V = P + q a, T = T₀, M = M₀ + (a x) × P + (a²/2 x) × q.
    #[test]
    fn forces_along_a_cantilever_follow_statics() {
        let s = rectangle(12.0, 30.0);
        let g = E / 2.6;
        let p = [700.0, -40.0, 90.0, 5e3, -8e3, 6e3];
        let q = [3.0, 0.7, -1.1];
        let mut worst = Worst("forces along a cantilever", 0.0, 1e-9);
        let mut moves = Worst("cantilever, tip and line load, movement", 0.0, 1e-9);
        for dir in DIRECTIONS {
            for count in [1, 5] {
                let line = Line::new(dir, L, count, &s);
                let load = vector(&line.axes(), q);
                let u = line.solve(&clamp(0), &line.load(count, p), load);
                for (e, both) in line.forces(&u, load).iter().enumerate() {
                    for (end, got) in both.iter().enumerate() {
                        let a = L * (count - e - end) as f64 / count as f64;
                        let half = a * a / 2.0;
                        let want = [
                            p[0] + q[0] * a,
                            p[1] + q[1] * a,
                            p[2] + q[2] * a,
                            p[3],
                            p[4] - p[2] * a - q[2] * half,
                            p[5] + p[1] * a + q[1] * half,
                        ];
                        worst.carried(got, want, L, &format!("{dir:?}, beam {e}, end {end}"));
                    }
                }
                // The line load adds q L²/2EA, q L⁴/8EI + q L²/2GA_s and q L³/6EI.
                let mut want = tip(&s, L, p);
                let (iy, iz) = (E * s.second_moment_y, E * s.second_moment_z);
                want[0] += q[0] * L * L / (2.0 * E * s.area);
                want[1] += q[1] * (L.powi(4) / (8.0 * iz) + L * L / (2.0 * g * s.shear_area_y));
                want[2] += q[2] * (L.powi(4) / (8.0 * iy) + L * L / (2.0 * g * s.shear_area_z));
                want[4] -= q[2] * L.powi(3) / (6.0 * iy);
                want[5] += q[1] * L.powi(3) / (6.0 * iz);
                moves.moved(line.local(&u, count), want, L, &format!("{dir:?}, {count}"));
            }
        }
    }

    /// Any end movements at all, with a line load.
    #[test]
    fn every_beam_is_in_balance() {
        let u = [
            0.3, -0.7, 0.2, 0.01, 0.03, -0.02, -0.4, 0.5, 0.9, -0.02, 0.01, 0.04,
        ];
        let q = [5.0, -8.0, 3.0];
        let mut worst = Worst("balance of one beam", 0.0, 1e-13);
        let mut nodal = Worst("end forces against K u − f", 0.0, 1e-13);
        for dir in DIRECTIONS {
            let line = Line::new(dir, L, 1, &rectangle(12.0, 30.0));
            let beam = &line.beams[0];
            let [start, end] = beam.end_forces(&u, q).map(|f| list(&f));
            let part = |f: &[f64; 6], at: usize| vector(&beam.axes, [f[at], f[at + 1], f[at + 2]]);
            let (f1, m1, f2, m2) = (
                part(&start, 0),
                part(&start, 3),
                part(&end, 0),
                part(&end, 3),
            );
            let span = beam.axes[0].map(|c| c * L);
            let (force, turning) = (cross(span, f2), cross(span, q.map(|c| c * L / 2.0)));
            let (f_scale, m_scale) = (norm(f1) + norm(f2), norm(m1) + norm(m2) + norm(force));
            for c in 0..3 {
                worst.check(f2[c] - f1[c] + q[c] * L, f_scale, "force");
                let moment = m2[c] - m1[c] + force[c] + turning[c];
                worst.check(moment, m_scale, "moment");
            }
            // The same forces the equations see.
            let (k, f) = (beam.stiffness(), beam.line_load(q));
            let want = [f1.map(|v| -v), m1.map(|v| -v), f2, m2].concat();
            for i in 0..12 {
                let terms = std::array::from_fn::<f64, 12, _>(|j| k[i][j] * u[j]);
                let size: f64 = terms.iter().map(|t| t.abs()).sum();
                nodal.check(terms.iter().sum::<f64>() - f[i] - want[i], size, "K u − f");
            }
        }
    }

    #[test]
    fn rigid_body_movements_need_no_force() {
        let mut worst = Worst("rigid body: force, moment and energy", 0.0, 1e-14);
        for dir in DIRECTIONS {
            for length in [20.0, L, 3e4] {
                let line = Line::new(dir, length, 1, &rectangle(12.0, 30.0));
                let k = line.beams[0].stiffness();
                let first = [30.0, -70.0, 110.0];
                let nodes = [first, add_scaled(first, length, line.axes()[0])];
                for motion in 0..6 {
                    let mut way = [0.0; 3];
                    way[motion % 3] = 1.0;
                    // Turns are about the origin, which is not on the beam.
                    let r: Vec<f64> = (nodes.iter())
                        .flat_map(|p| match motion {
                            0..3 => [way, [0.0; 3]].concat(),
                            _ => [cross(way, *p), way].concat(),
                        })
                        .collect();
                    let (mut energy, mut size) = (0.0, 0.0);
                    for i in 0..12 {
                        let row = || (0..12).map(|j| k[i][j] * r[j]);
                        let all: f64 = row().map(f64::abs).sum();
                        worst.check(row().sum(), all, "force");
                        energy += r[i] * row().sum::<f64>();
                        size += r[i].abs() * all;
                    }
                    worst.check(energy, size, "energy");
                }
            }
        }
    }

    #[test]
    fn stiffness_is_symmetric_with_six_free_movements() {
        let mut free = Worst("six zero values of K, against its largest", 0.0, 1e-14);
        for dir in DIRECTIONS {
            for length in [20.0, L] {
                let beam = &Line::new(dir, length, 1, &rectangle(12.0, 30.0)).beams[0];
                let mut k = beam.stiffness();
                for i in 0..12 {
                    for j in 0..12 {
                        assert_eq!(k[i][j], k[j][i]);
                    }
                }
                // Turns in units of 1/L, so that all terms are N/mm.
                let size = |i: usize| if i % 6 < 3 { 1.0 } else { length };
                for i in 0..12 {
                    for j in 0..12 {
                        k[i][j] /= size(i) * size(j);
                    }
                }
                let mut values = jacobi_eigen(k).0;
                values.sort_by(f64::total_cmp);
                for v in &values[..6] {
                    free.check(*v, values[11], "zero value");
                }
                assert!(values[6] > 1e-6 * values[11], "{values:?}");
            }
        }
    }

    #[test]
    fn slender_beam_does_not_lock() {
        let h = 10.0;
        let l = 1e4 * h;
        let s = rectangle(h, h);
        let mut slender = Worst("L/h = 1e4, against bending only", 0.0, 1.5e-8);
        let mut exact = Worst("L/h = 1e4, with shear", 0.0, 1e-9);
        // Along the global axes: in other directions the stretch, 1e8 times stiffer than the
        // bending, shares terms of K with it, and round-off alone gives about 1e-8.
        for dir in &DIRECTIONS[..2] {
            for count in [1, 4, 10] {
                let line = Line::new(*dir, l, count, &s);
                let p = [0.0, 1.0, 1.0, 0.0, 0.0, 0.0];
                let u = line.local(&line.solve(&clamp(0), &line.load(count, p), NO_LOAD), count);
                let bending = l.powi(3) / (3.0 * E * s.second_moment_y);
                // The shear part is 3EI/(G A_s L²) = 0.65 h²/(κ L²) of it: 0.93e-8 for κ = 0.7.
                slender.check(u[1] - bending, bending, "y");
                slender.check(u[2] - bending, bending, "z");
                exact.moved(u, tip(&s, l, p), l, "with shear");
            }
        }
    }

    #[test]
    fn stocky_beam_is_ruled_by_shear() {
        let h = 1000.0;
        let l = 0.01 * h;
        let s = rectangle(h, h);
        let mut stocky = Worst("L/h = 0.01, against shear only", 0.0, 2e-4);
        let mut exact = Worst("L/h = 0.01, with bending", 0.0, 1e-9);
        for dir in DIRECTIONS {
            for count in [1, 3] {
                let line = Line::new(dir, l, count, &s);
                let p = [0.0, 1e6, 1e6, 0.0, 0.0, 0.0];
                let u = line.local(&line.solve(&clamp(0), &line.load(count, p), NO_LOAD), count);
                // The bending part is κ L²/(0.65 h²) of it: 1.3e-4 for κ = 5/6.
                for (axis, area) in [(1, s.shear_area_y), (2, s.shear_area_z)] {
                    let shear = 1e6 * l / (E / 2.6 * area);
                    stocky.check(u[axis] - shear, shear, "shear");
                }
                exact.moved(u, tip(&s, l, p), l, "with bending");
            }
        }
    }

    /// Three beams round two corners, held at one end, with a force, a moment and line loads:
    /// turned in space, the movements turn with it and the forces inside stay the same.
    #[test]
    fn turning_everything_turns_the_answer() {
        let solve = |turn: &dyn Fn(Point) -> Point| {
            let nodes = [
                [0.0, 0.0, 0.0],
                [300.0, 0.0, 0.0],
                [300.0, 250.0, 40.0],
                [100.0, 250.0, 340.0],
            ];
            let beams = (0..3)
                .map(|i| {
                    let ends = [turn(nodes[i]), turn(nodes[i + 1])];
                    let first = turn([0.1, -0.3, 0.8]);
                    Beam::new(ends, first, &rectangle(12.0, 30.0), &steel()).unwrap()
                })
                .collect();
            let line = Line { beams };
            let mut f = vec![0.0; 24];
            f[18..21].copy_from_slice(&turn([50.0, -80.0, 30.0]));
            f[21..24].copy_from_slice(&turn([4e3, 7e3, -5e3]));
            let q = turn([0.2, 0.5, -0.9]);
            let u = line.solve(&clamp(0), &f, q);
            let forces = line.forces(&u, q);
            (u, forces)
        };
        // Turns about x, y and z, one after the other.
        let turn = |p: Point| {
            let (mut p, angles) = (p, [0.7_f64, -1.9, 2.6]);
            for (c, angle) in angles.into_iter().enumerate() {
                let (a, b) = ((c + 1) % 3, (c + 2) % 3);
                let (sin, cos) = angle.sin_cos();
                (p[a], p[b]) = (cos * p[a] - sin * p[b], sin * p[a] + cos * p[b]);
            }
            p
        };
        let (u, forces) = solve(&|p| p);
        let (turned, turned_forces) = solve(&turn);
        let mut worst = Worst("turned in space", 0.0, 1e-9);
        for node in 1..4 {
            let at = |u: &[f64], i: usize| -> Point { u[i..i + 3].try_into().unwrap() };
            let six = |a: Point, b: Point| [a[0], a[1], a[2], b[0], b[1], b[2]];
            let want = six(turn(at(&u, 6 * node)), turn(at(&u, 6 * node + 3)));
            let got = six(at(&turned, 6 * node), at(&turned, 6 * node + 3));
            worst.moved(got, want, 300.0, "movement");
        }
        for (a, b) in forces
            .as_flattened()
            .iter()
            .zip(turned_forces.as_flattened())
        {
            worst.carried(b, list(a), 300.0, "forces");
        }
    }

    #[test]
    fn unusable_input_is_refused() {
        type Value = fn(&mut Section) -> &mut f64;
        let good = rectangle(12.0, 30.0);
        let ends = [[0.0; 3], [100.0, 0.0, 0.0]];
        let up = [0.0, 0.0, 1.0];
        let error = |ends, first, s: &Section, m: &Material| Beam::new(ends, first, s, m).err();
        assert_eq!(error(ends, up, &good, &steel()), None);

        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let sections: [(&str, Value); 6] = [
                ("area", |s| &mut s.area),
                ("second moment of area about y", |s| &mut s.second_moment_y),
                ("second moment of area about z", |s| &mut s.second_moment_z),
                ("torsion constant", |s| &mut s.torsion_constant),
                ("shear area along y", |s| &mut s.shear_area_y),
                ("shear area along z", |s| &mut s.shear_area_z),
            ];
            for (name, value) in sections {
                let mut s = good;
                *value(&mut s) = bad;
                let got = error(ends, up, &s, &steel());
                assert_eq!(got, Some(BeamError::Property(name)));
            }
            let mut m = steel();
            m.youngs_modulus = bad;
            let got = error(ends, up, &good, &m);
            assert_eq!(got, Some(BeamError::Property("Young's modulus")));
            let mut m = steel();
            m.shear_modulus = bad;
            let got = error(ends, up, &good, &m);
            assert_eq!(got, Some(BeamError::Property("shear modulus")));
        }
        for nu in [-1.0, 0.51, f64::NAN, f64::INFINITY] {
            let got = Material::isotropic(E, nu).err();
            assert_eq!(got, Some(BeamError::PoissonRatio));
        }

        for bad in [f64::NAN, f64::INFINITY, 1e200] {
            let got = error([[0.0; 3], [0.0, bad, 0.0]], up, &good, &steel());
            assert_eq!(got, Some(BeamError::Position));
        }
        for same in [[[0.0; 3]; 2], [[1e3; 3], [1e3, 1e3, 1e3 + 1e-9]]] {
            let got = error(same, up, &good, &steel());
            assert_eq!(got, Some(BeamError::NoLength));
        }
        for bad in [[0.0; 3], [0.0, f64::NAN, 1.0], [f64::INFINITY, 0.0, 0.0]] {
            let got = error(ends, bad, &good, &steel());
            assert_eq!(got, Some(BeamError::NoDirection));
        }
        for along in [[2.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [1.0, 1e-7, 0.0]] {
            let got = error(ends, along, &good, &steel());
            assert_eq!(got, Some(BeamError::DirectionAlongBeam));
        }
        // Not only along a global axis, where the part across it is exactly zero.
        let slanted = [[0.0; 3], [100.0, 200.0, 300.0]];
        let got = error(slanted, [0.1, 0.2, 0.3], &good, &steel());
        assert_eq!(got, Some(BeamError::DirectionAlongBeam));

        for size in [1e-320, 1e305] {
            let s = Section { area: size, ..good };
            let m = steel();
            assert_eq!(error(ends, up, &s, &m), Some(BeamError::OutOfRange));
        }
        assert_eq!(
            BeamError::Property("area").to_string(),
            "The beam's area must be a number above zero."
        );
    }
}
