//! What a beam needs to know about its cross-section, and the stress in it.
//!
//! Axes and signs are those of [`crate::beam`]: y and z are the section's axes, (0, 0) is the
//! centre of its area (as in [`SectionShape::outline`]), and [`Forces`] act there.
//!
//! # What is assumed
//! * The corners are sharp, inside and outside ([`simplesim_core::cross_section`]).
//! * One isotropic, linear elastic material. ν counts for the shear stress and the shear
//!   deformation, and for nothing else here.
//! * Free warping (Saint-Venant): the section may bulge along the beam. See the limits below.
//! * The outline keeps its shape: no local buckling or flattening of thin walls.
//!
//! # Method
//! Area and second moments are exact sums over rectangles, or closed forms for round
//! sections. The torsion constant, the shear centre, the shear flexibility and the shear
//! stress are closed forms for round sections ([`Round`]); for all others they come from the
//! exact two-dimensional problems, solved with finite elements ([`crate::section_solution`]).
//! Thin-wall formulas are not used. A test measures them: for a channel 100 × 50 mm with walls
//! of 8 mm the torsion constant is 0.9 % and the place of the shear centre 0.6 mm off, with
//! walls of 30 mm 6 % and 9 mm. With walls of a tenth of the height the torsion constant is
//! 2 % to 4 % too high for an I, T or L, and 7 % too low for a rectangular tube.
//!
//! # Shear centre
//! With τ_V the stress of a shear force and G θ' t that of a twist, balance alone gives
//! ∫ τ_V·t dA = ∫ s ω dA + T_V, with T_V the torque of τ_V about the centre of the area (s, ω
//! and t as in [`crate::section_solution`]; Green's theorem with τ·n = 0). So bending with
//! shear and twist do no work on each other exactly if the force goes through the point with
//! T_V = −∫ s ω dA. That is the shear centre used here. It does not depend on ν, and it is the
//! same point as the centre of twist (E. Trefftz's definition, 1935 — to be checked). The
//! other definition, no mean twist under the force, depends on ν a little.
//!
//! # Shear flexibility
//! ∫ τ_i·τ_j dA for unit shear forces i, j = y, z through the shear centre: the energy per mm
//! is ½ Σ f_ij V_i V_j / G. The shear areas are 1/f_yy and 1/f_zz, and f_yz couples the two
//! directions in a section without an axis of symmetry along y or z. This is the exact energy,
//! so it includes ν. For a flat strip bent about its weak axis that makes the "shear area"
//! very small: it is the energy of the strip's twisting as its sideways curvature changes
//! along the beam.
//!
//! # Limit: ends that cannot warp
//! At an end that is held so that the section cannot warp, an open thin section twists less
//! than calculated here, and gets stress along the beam that is not calculated here. With the
//! warping constant C_w the twist of a beam held at one end and twisted at the other is
//! T L/(G J) (1 − tanh(L/λ)/(L/λ)), λ = √(E C_w/(G J)) ([`SectionValues::warping_length`],
//! from G J θ' − E C_w θ''' = T with θ = θ' = 0 at the held end and θ'' = 0 at the other). For
//! a channel 100 × 50 × 6 × 8.5 mm of steel λ is 228 mm: only 27 % of the calculated twist is
//! left for L = 250 mm, 77 % for 1 m and 92 % for 3 m (a test has the numbers). Held at both
//! ends it is less again, as if each half were a beam of its own. Channels and I sections
//! have a λ of a few times their height. Bars, tubes, angles and T sections have one below
//! their height, so their twist is right but for very short beams.
//!
//! **The stress along the beam that is left out matters for every section but round ones.**
//! At a fully held end it is σ_w = T λ ω/C_w, with T the torque about the shear centre and ω
//! the warping function about it (from σ = E ω θ'' and θ'' = T/(G J λ) at the held end of a
//! long beam). Against the shear stress of the same torque, `highest_shear`, it is up to 2.9
//! times for an angle 60 × 40 × 5, 2.6 for a T 80 × 60 × 6 × 10, 2.5 for a flat bar 60 × 5 and
//! 2.0 for the channel (a test has the numbers). It fades within a few λ from the held end.
//! The same happens without a held end where the torque changes suddenly along the member, as
//! at a side load in the middle of a channel: each side holds the warping of the other.
//! In the channel, 700 mm long and with a side load at the end through the centre of its
//! area, bending gives 8.5 MPa at the held end and σ_w up to 11.5 MPa more. A load through the
//! shear centre does not bring it.
//!
//! [`SectionValues::held_warping_stress`] estimates it. It was compared with three-dimensional
//! solid models of cantilevers under a torque (finite elements of degree 3, the two channels
//! with thinner walls also of degree 4; run outside this repository on 2026-12-23). Highest
//! stress along the beam there against the estimate, at a distance from the held face, whose
//! sharp edge has endless stress in theory:
//!
//! ```text
//!   channel 100 × 50 × 6 × 8.5      3 mm: +7 %     6 mm: +4 %    12 mm:  −1 %
//!   I 100 × 60 × 5 × 8            2.5 mm: +12 %    4 mm: +7 %    12 mm:  −2 %
//!   channel 200 × 75 × 2 × 2        1 mm: +32 %    2 mm: +17 %    4 mm:  +6 %
//!   flat bar 60 × 5               2.5 mm: −17 %    5 mm: −31 %
//!   angle 60 × 40 × 5             2.5 mm: −15 %    5 mm: −22 %
//!   T 80 × 60 × 6 × 10              3 mm: −34 %    5 mm: −37 %
//!   channel 100 × 50, walls 30      8 mm: −33 %   15 mm: −42 %
//! ```
//!
//! \+ means that the solid model is higher (the estimate is too low); − means that the estimate is
//! too high (the safe side).
//!
//! (The estimate for the thin channel is with its length, 2.5 m.) **So for channels and I
//! sections it can be too low** close to a held end, by 5 % to 20 % from one wall thickness on,
//! because the walls cannot contract sideways there either. It is also too low
//! * right at the edge of a held face and at other sharp notches, where the stress is endless;
//! * where other beams or a load force a warping on the end, instead of only holding it: a
//!   beam joined to a flange only, or a pull along the beam at a flange tip;
//! * where the torque along the straight member is higher than the one given.
//!
//! # Stress at inside corners
//! In the exact theory the shear stress in a sharp inside corner is endless. A real corner has
//! a rounding that the section does not know, so no number for the corner itself can be right.
//! **The shear stress closer to an inside corner than [`CORNER_SHARE`] of the shortest side
//! that meets there (usually the thinner wall) is left out**: the corner gets the shear stress
//! at that distance instead, with its own stress along the beam, which has no such peak.
//! For a torque on an open section with even walls that gives 1.05 (channel, angle) to 1.17
//! (I, T) times T t/J, the value away from the corners. A real corner has more: for an
//! angle 60 × 40 × 5 with a rounding of 5 mm or 2.5 mm the highest is 1.5 times T t/J, with
//! 1.25 mm 1.7 times, with 0.5 mm 2.2 times (calculated with the program sectionproperties
//! 3.10.2; T and J are those with the rounding). For the same torque the 5 mm rounding has
//! 1.34 times the reported stress. [`inside_corner_factor`] gives this factor for any rounding.
//! [`SectionValues::corner_wall`] says when this applies, so that the results can tell.
//!
//! # Where the stress is worked out
//! σ along the beam is linear over the section, so its extremes are at outside corners, which
//! are all points. The shear stress is smooth away from inside corners. It is largest on the
//! outline or inside (in a solid round bar the shear stress of a shear force is largest at the
//! middle), so the points cover the whole section, not only the outline: a grid through every
//! wall, closer together near corners and ends. Between two points the stress can only be
//! higher by what a smooth curve rises between them: in a test against a grid almost three
//! times as fine, under many mixes of forces, never by 0.5 %. For round sections the highest
//! place is searched for with the closed form.

use crate::beam::{BeamError, Forces, GeneralSection, Material};
use crate::section_solution::{Cells, InsideCorner, Solution};
use simplesim_core::cross_section::SectionShape;
use std::f64::consts::{PI, TAU};

/// The shear stress is left out closer to an inside corner than this share of the shortest
/// side there; see the module notes.
pub(crate) const CORNER_SHARE: f64 = 0.5;
/// Stress points across the shortest side of a rectangle of the section, less one.
const POINTS: usize = 14;
/// Ways into the material round an inside corner, evenly spaced over its 270°.
const CORNER_WAYS: usize = 13;
/// The torsion constant worked out in two ways may differ by this share. They are the same
/// but for round-off, which grows when walls are very thin for the size of the section.
const ROUND_OFF: f64 = 1e-4;
/// The shortest wall, step or gap against the largest distance of a corner from the centre:
/// below this, round-off counts.
const THINNEST: f64 = 2e-4;
/// The shortest step or gap at an inside corner against the thinner wall there. A smaller one
/// is a notch, whose stress has nothing to do with that of a beam.
const SMALLEST_STEP: f64 = 0.02;
/// Second moments that differ by less than this share are the same: it is round-off.
const SAME_MOMENT: f64 = 1e-9;

/// Why a section has no values.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub(crate) enum SectionError {
    /// The sizes do not make a section ([`SectionShape::problem`]).
    #[error("The cross-section cannot be used: {0}.")]
    Shape(&'static str),
    /// Poisson's ratio outside (−1, 0.5].
    #[error("{0}")]
    Material(BeamError),
    /// Sizes too far apart for the numbers of a computer.
    #[error("The cross-section cannot be calculated \u{2014} its sizes are too far apart.")]
    Unsolvable,
}

/// The values of a cross-section; see the module notes.
#[derive(Debug, Clone)]
pub(crate) struct SectionValues {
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
    /// (y, z) of the shear centre, from the centre of the area (mm).
    pub shear_centre: [f64; 2],
    /// [f_yy, f_yz, f_zz] (1/mm²).
    pub shear_flexibility: [f64; 3],
    /// C_w (mm⁶), about the shear centre; 0 for round sections, which do not warp.
    pub warping_constant: f64,
    /// The largest size of the warping function ω about the shear centre, with a mean of zero
    /// (mm²), over the whole section and not only the middle of the walls; 0 for round ones.
    pub largest_warping: f64,
    /// The thinnest wall at an inside corner (mm): the rounding that
    /// [`SectionValues::highest_with_corners`] reckons with. `None` without inside corners.
    pub corner_wall: Option<f64>,
    field: Field,
}

/// The directions in which ∫ y' z' dA is zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Principal {
    /// The angle (rad) from y towards z, in (−π/2, π/2], of the direction y' in which the area
    /// is spread the most: bending in the plane of x and y' is the stiffest. 0 if all
    /// directions are the same.
    pub angle: f64,
    /// ∫ y'² dA, the largest (mm⁴).
    pub largest: f64,
    /// ∫ z'² dA, the smallest (mm⁴).
    pub smallest: f64,
}

/// The stress at a point of a section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stress {
    /// (y, z) (mm).
    pub at: [f64; 2],
    /// σ along the beam, a pull above zero (MPa).
    pub along: f64,
    /// τ_xy and τ_xz: on the face that looks towards the second end, along y and z (MPa).
    pub shear: [f64; 2],
}

impl Stress {
    /// The size of the shear stress.
    pub fn shear_size(&self) -> f64 {
        self.shear[0].hypot(self.shear[1])
    }

    /// σ_vM = √(σ² + 3 τ²): the other stresses are zero in beam theory.
    pub fn von_mises(&self) -> f64 {
        self.along.hypot(3.0_f64.sqrt() * self.shear_size())
    }
}

#[derive(Debug, Clone)]
enum Field {
    Round(Round),
    /// The stress points of the module notes.
    Points(Vec<StressPoint>),
}

/// The shear stress at a point for unit forces.
#[derive(Debug, Clone, Copy)]
struct StressPoint {
    at: [f64; 2],
    /// For V_y and V_z of 1 N through the shear centre.
    per_shear: [[f64; 2]; 2],
    /// For a torque of 1 N·mm about the shear centre.
    per_torque: [f64; 2],
    /// ω about the shear centre at `at` (mm²).
    warping: f64,
    /// Whether this is an inside corner itself.
    corner: bool,
}

/// The highest von Mises stress with the peak in inside corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Highest {
    /// The stress; in an inside corner the shear stress has the peak already.
    pub stress: Stress,
    /// Whether it is in an inside corner.
    pub in_corner: bool,
}

/// A point of the outline: its place, and the stress along the beam and the shear stress for one
/// unit of each force, in the order of [`Forces::list`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OutlinePoint {
    pub at: [f64; 2],
    pub along: [f64; 6],
    pub shear: [[f64; 6]; 2],
}

/// Points round a circle in [`SectionValues::outline`].
const ROUND_POINTS: usize = 48;

/// A solid or hollow circle: the problems of [`crate::section_solution`] in closed form.
///
/// ω = 0, so J = π (b⁴ − a⁴)/2 and τ = T r/J. For V_y, with k = V_y/I and y = r cos φ,
/// try ψ = −k r³ cos φ/8 + (A r + B/r) cos φ + C r³ cos 3φ. The first term gives ∇²ψ = −k y.
/// The extra part (ν̄ k z²/2, 0) has the radial part ν̄ k r² (cos φ − cos 3φ)/8. No stress
/// on the outline at r = a and b then needs C = ν̄ k/24 and A − B/r² = m r² at both, so
///
/// ```text
///   m = k (3 − ν̄)/8    n = k (1 − 3 ν̄)/8    A = m (a² + b²)    B = m a² b²
///   τ_r = (A − B/r² − m r²) cos φ      τ_φ = −(A + B/r² − n r²) sin φ
/// ```
///
/// (cos 3φ and sin 3φ drop out). ∫ τ² dA = π ∫ (P² + Q²) r dr with the two brackets.
#[derive(Debug, Clone, Copy)]
struct Round {
    inner: f64,
    outer: f64,
    /// A, B, m and n for V = 1 N.
    shear: [f64; 4],
    /// 1/J.
    twist: f64,
}

impl Round {
    fn new(inner: f64, outer: f64, nu_bar: f64) -> Self {
        let (a2, b2) = (inner * inner, outer * outer);
        let fourth = (b2 - a2) * (b2 + a2);
        let k = 4.0 / (PI * fourth);
        let m = k * (3.0 - nu_bar) / 8.0;
        let n = k * (1.0 - 3.0 * nu_bar) / 8.0;
        Self {
            inner,
            outer,
            shear: [m * (a2 + b2), m * a2 * b2, m, n],
            twist: 2.0 / (PI * fourth),
        }
    }

    fn flexibility(&self) -> f64 {
        let [a, b, m, n] = self.shear;
        // ∫ (P² + Q²) r dr; the logarithms of P² and Q² cancel. B²/r² by hand at r = 0.
        let whole = |r2: f64| {
            let b2_by_r2 = if b == 0.0 { 0.0 } else { b * b / r2 };
            a * a * r2 + (m * m + n * n) * r2.powi(3) / 6.0 - b2_by_r2 - a * (m + n) * r2 * r2 / 2.0
                + (m - n) * b * r2
        };
        PI * (whole(self.outer * self.outer) - whole(self.inner * self.inner))
    }

    fn at(&self, r: f64, angle: f64) -> StressPoint {
        let [a, b, m, n] = self.shear;
        let (s, c) = angle.sin_cos();
        let over = if b == 0.0 { 0.0 } else { b / (r * r) };
        let radial = a - over - m * r * r;
        let round = -(a + over - n * r * r);
        // V_y, then V_z: the same turned by 90°, with cos φ → sin φ and −sin φ → cos φ.
        let turned = |tr: f64, tp: f64| [tr * c - tp * s, tr * s + tp * c];
        StressPoint {
            at: [r * c, r * s],
            per_shear: [
                turned(radial * c, round * s),
                turned(radial * s, -round * c),
            ],
            per_torque: [-r * s * self.twist, r * c * self.twist],
            warping: 0.0,
            corner: false,
        }
    }
}

impl SectionValues {
    /// The values of `shape` in a material with this Poisson's ratio. Usually takes a few
    /// hundredths of a second, and up to about 0.2 s with small steps or gaps (release build; no
    /// time if it is round), so work them out once per section and material, not per beam.
    pub fn new(shape: &SectionShape, poissons_ratio: f64) -> Result<Self, SectionError> {
        if let Some(problem) = shape.problem() {
            return Err(SectionError::Shape(problem));
        }
        if let Err(error) = Material::isotropic(1.0, poissons_ratio) {
            return Err(SectionError::Material(error));
        }
        let nu_bar = poissons_ratio / (1.0 + poissons_ratio);
        match *shape {
            SectionShape::RoundBar { diameter } => Self::round(0.0, diameter / 2.0, nu_bar),
            SectionShape::RoundTube { diameter, wall } => {
                Self::round(diameter / 2.0 - wall, diameter / 2.0, nu_bar)
            }
            _ => Self::of_rectangles(shape, nu_bar, POINTS, CORNER_SHARE),
        }
    }

    fn round(a: f64, b: f64, nu_bar: f64) -> Result<Self, SectionError> {
        let ring = (b - a) * (b + a);
        let second = PI / 4.0 * ring * (b * b + a * a);
        let round = Round::new(a, b, nu_bar);
        let f = round.flexibility();
        Self {
            area: PI * ring,
            second_moment_y: second,
            second_moment_z: second,
            product: 0.0,
            torsion_constant: 2.0 * second,
            shear_centre: [0.0; 2],
            shear_flexibility: [f, 0.0, f],
            warping_constant: 0.0,
            largest_warping: 0.0,
            corner_wall: None,
            field: Field::Round(round),
        }
        .checked()
    }

    /// `points` and `cut_off`: see [`POINTS`] and [`CORNER_SHARE`].
    pub(crate) fn of_rectangles(
        shape: &SectionShape,
        nu_bar: f64,
        points: usize,
        cut_off: f64,
    ) -> Result<Self, SectionError> {
        let outline = shape.outline(3);
        // Everything is worked out with sizes of about 1 and scaled back at the end.
        let size = (outline.outer.as_flattened().iter()).fold(0.0_f64, |m, c| m.max(c.abs()));
        let small = |l: &[[f64; 2]]| -> Vec<[f64; 2]> {
            l.iter().map(|p| [p[0] / size, p[1] / size]).collect()
        };
        let loops: Vec<_> = [Some(&outline.outer), outline.inner.as_ref()]
            .into_iter()
            .flatten()
            .map(|l| small(l))
            .collect();
        let cells = Cells::new(&loops.iter().map(Vec::as_slice).collect::<Vec<_>>());

        let [mut area, mut i_y, mut i_z, mut product] = [0.0; 4];
        let [y, z] = &cells.lines;
        for (i, y) in y.windows(2).enumerate() {
            for (j, z) in z.windows(2).enumerate() {
                if !cells.is_filled(i as isize, j as isize) {
                    continue;
                }
                let ((h, w), (cy, cz)) = (
                    (y[1] - y[0], z[1] - z[0]),
                    ((y[0] + y[1]) / 2.0, (z[0] + z[1]) / 2.0),
                );
                area += h * w;
                i_y += h * w * (cz * cz + w * w / 12.0);
                i_z += h * w * (cy * cy + h * h / 12.0);
                product += h * w * cy * cz;
            }
        }

        if cells.shortest() < THINNEST {
            return Err(SectionError::Shape(
                "a wall, step or gap is too thin for the size of the section",
            ));
        }
        let corners = cells.inside_corners();
        if (corners.iter()).any(|c| c.step < SMALLEST_STEP * c.wall) {
            return Err(SectionError::Shape(
                "a step or gap is far smaller than the walls beside it \u{2014} leave it out or \
                 make it larger",
            ));
        }

        let solution = Solution::new(&cells).ok_or(SectionError::Unsolvable)?;
        // k_y and k_z for unit forces: V_y = k_y I_z + k_z I_yz, V_z = k_y I_yz + k_z I_y.
        let det = i_y * i_z - product * product;
        let k = [[i_y / det, -product / det], [-product / det, i_z / det]];
        let shear = |per_k: [[f64; 2]; 2], v: usize| -> [f64; 2] {
            std::array::from_fn(|c| k[v][0] * per_k[0][c] + k[v][1] * per_k[1][c])
        };

        let (mut torsion, mut second_way) = (0.0, 0.0);
        let mut mean = 0.0;
        let mut force = [[0.0; 2]; 2];
        // ∫ s ω and the torque about (0, 0), per unit force.
        let (mut s_warping, mut torque) = ([0.0; 2], [0.0; 2]);
        solution.integrate(|[y, z], w, here| {
            let t = here.torsion();
            torsion += w * (t[0] * t[0] + t[1] * t[1]);
            second_way += w * (y * t[1] - z * t[0]);
            mean += w * here.warping / area;
            let per_k = here.shear(nu_bar);
            for v in 0..2 {
                let tau = shear(per_k, v);
                s_warping[v] += w * (k[v][0] * y + k[v][1] * z) * here.warping;
                torque[v] += w * (y * tau[1] - z * tau[0]);
                (0..2).for_each(|c| force[v][c] += w * tau[c]);
            }
        });
        // ∫ |t|² is the torque of t: the rest, ∫ t·∇ω, is zero by the equation for ω. And the
        // shear stress must add up to the unit forces.
        let unbalanced = (0..4)
            .map(|i| (force[i / 2][i % 2] - f64::from(i / 2 == i % 2)).abs())
            .fold((second_way / torsion - 1.0).abs(), f64::max);
        if unbalanced.is_nan() || unbalanced > ROUND_OFF {
            return Err(SectionError::Unsolvable);
        }
        // The torque e_y V_z − e_z V_y of a force through the shear centre is −∫ s ω.
        let centre = [-s_warping[1], s_warping[0]];
        // The twist that brings each force there.
        let twist = [0, 1].map(|v| (-s_warping[v] - torque[v]) / torsion);
        let unit = |here: &crate::section_solution::Local| {
            let (t, per_k) = (here.torsion(), here.shear(nu_bar));
            let per_shear = [0, 1].map(|v| {
                let tau = shear(per_k, v);
                [tau[0] + twist[v] * t[0], tau[1] + twist[v] * t[1]]
            });
            (per_shear, t.map(|t| t / torsion))
        };
        // The warping of a turn about the shear centre.
        let about = |here: &crate::section_solution::Local, [y, z]: [f64; 2]| {
            here.warping - mean - centre[1] * y + centre[0] * z
        };
        let (mut flexibility, mut warping) = ([0.0; 3], 0.0);
        solution.integrate(|[y, z], w, here| {
            let ([a, b], _) = unit(here);
            flexibility[0] += w * (a[0] * a[0] + a[1] * a[1]);
            flexibility[1] += w * (a[0] * b[0] + a[1] * b[1]);
            flexibility[2] += w * (b[0] * b[0] + b[1] * b[1]);
            warping += w * about(here, [y, z]).powi(2);
        });

        let mut field = Vec::new();
        let mut largest_warping = 0.0_f64;
        for (at, from) in stress_places(&cells, &corners, points, cut_off) {
            let here = solution.at(from).ok_or(SectionError::Unsolvable)?;
            let (per_shear, per_torque) = unit(&here);
            let there = if at == from {
                Some(here)
            } else {
                solution.at(at)
            };
            let warping = about(&there.ok_or(SectionError::Unsolvable)?, at) * size * size;
            largest_warping = largest_warping.max(warping.abs());
            field.push(StressPoint {
                at: at.map(|c| c * size),
                per_shear: per_shear.map(|t| t.map(|t| t / (size * size))),
                per_torque: per_torque.map(|t| t / size.powi(3)),
                warping,
                corner: corners.iter().any(|c| c.at == at),
            });
        }
        Self {
            area: area * size * size,
            second_moment_y: i_y * size.powi(4),
            second_moment_z: i_z * size.powi(4),
            product: product * size.powi(4),
            torsion_constant: torsion * size.powi(4),
            shear_centre: centre.map(|c| c * size),
            shear_flexibility: flexibility.map(|f| f / (size * size)),
            warping_constant: warping * size.powi(6),
            largest_warping,
            corner_wall: (corners.iter().map(|c| c.wall * size)).reduce(f64::min),
            field: Field::Points(field),
        }
        .checked()
    }

    fn checked(self) -> Result<Self, SectionError> {
        let [f_yy, f_yz, f_zz] = self.shear_flexibility;
        let above_zero = [
            self.area,
            self.second_moment_y,
            self.second_moment_z,
            self.second_moment_y - self.product / self.second_moment_z * self.product,
            self.torsion_constant,
            f_yy,
            f_zz,
        ];
        let others = [f_yz, self.warping_constant, self.largest_warping];
        let [y, z] = self.shear_centre;
        let usable = above_zero.iter().all(|v| *v > 0.0 && v.is_finite())
            && others.iter().chain([&y, &z]).all(|v| v.is_finite());
        usable.then_some(self).ok_or(SectionError::Unsolvable)
    }

    /// The principal axes: with y' at the angle α from y, ∫ y' z' dA = 0 gives
    /// tan 2α = 2 I_yz/(I_z − I_y), and the two moments are the mean ± the radius of
    /// Mohr's circle. If they are the same but for round-off, no direction is special.
    pub fn principal(&self) -> Principal {
        let (half, mean) = (
            (self.second_moment_z - self.second_moment_y) / 2.0,
            (self.second_moment_z + self.second_moment_y) / 2.0,
        );
        let radius = half.hypot(self.product);
        if radius <= SAME_MOMENT * mean {
            return Principal {
                angle: 0.0,
                largest: mean,
                smallest: mean,
            };
        }
        Principal {
            angle: self.product.atan2(half) / 2.0,
            largest: mean + radius,
            // Without the cancellation of mean − radius.
            smallest: (self.second_moment_y * self.second_moment_z - self.product * self.product)
                / (mean + radius),
        }
    }

    /// The torque about the shear centre, which is the one that twists the beam and gives the
    /// shear stress of a torque: T − (e_y V_z − e_z V_y).
    pub fn torque_at_shear_centre(&self, forces: &Forces) -> f64 {
        let [y, z] = self.shear_centre;
        forces.torque - (y * forces.shear_z - z * forces.shear_y)
    }

    /// λ = √(E C_w / (G J)) (mm): see "ends that cannot warp" in the module notes. A beam much
    /// longer than this hardly notices whether its ends can warp.
    pub fn warping_length(&self, material: &Material) -> f64 {
        (material.youngs_modulus / material.shear_modulus * self.warping_constant
            / self.torsion_constant)
            .sqrt()
    }

    /// An estimate of the stress along the beam that a held end adds by its warping, which is
    /// not in any other value here (MPa, at the worst place of the section; it is a pull at
    /// some places and a push at others). 0 for round sections. The module notes say where it
    /// comes from, how good it is, and where it can be too low.
    ///
    /// `torque` is the largest torque about the shear centre
    /// ([`SectionValues::torque_at_shear_centre`], with any sign) along the whole straight
    /// member, `length` the length of that member (mm), or `None` if it is not known. It must
    /// not be the length of one beam of several in a line, which would give far too little.
    ///
    /// For a member held at one end and free to warp at the other the length brings the factor
    /// tanh(L/λ). No other way of holding the ends, and no torque that changes along the member
    /// but stays below `torque`, gives more: with u = θ', λ² u'' − u = −T/(G J) makes
    /// u' at the held end an integral of T times a function above zero, whose integral is
    /// λ tanh(L/λ) for that member and λ tanh(L/2λ) if both ends are held.
    pub fn held_warping_stress(
        &self,
        torque: f64,
        material: &Material,
        length: Option<f64>,
    ) -> f64 {
        if self.warping_constant == 0.0 {
            return 0.0;
        }
        let warping_length = self.warping_length(material);
        let share = length.map_or(1.0, |l| (l / warping_length).tanh());
        torque.abs() * warping_length * self.largest_warping / self.warping_constant * share
    }

    /// σ along the beam at (y, z), which need not be in the section (MPa).
    ///
    /// Plane sections: σ = N/A + a z − b y, with ∫ z σ dA = M_y and −∫ y σ dA = M_z, that is
    /// a I_y − b I_yz = M_y and b I_z − a I_yz = M_z.
    pub fn stress_along(&self, forces: &Forces, [y, z]: [f64; 2]) -> f64 {
        let (i_y, i_z, i_yz) = (self.second_moment_y, self.second_moment_z, self.product);
        let a = (forces.moment_y + i_yz / i_z * forces.moment_z) / (i_y - i_yz / i_z * i_yz);
        let b = (forces.moment_z + i_yz / i_y * forces.moment_y) / (i_z - i_yz / i_y * i_yz);
        forces.axial / self.area + a * z - b * y
    }

    fn stress(&self, forces: &Forces, point: &StressPoint) -> Stress {
        let torque = self.torque_at_shear_centre(forces);
        let ([v_y, v_z], t) = (&point.per_shear, &point.per_torque);
        Stress {
            at: point.at,
            along: self.stress_along(forces, point.at),
            shear: std::array::from_fn(|c| {
                forces.shear_y * v_y[c] + forces.shear_z * v_z[c] + torque * t[c]
            }),
        }
    }

    /// The stress at all stress points of the module notes. An inside corner is there several
    /// times, with the shear stress on the ways into the material around it.
    #[cfg(test)]
    pub fn stresses(&self, forces: &Forces) -> Vec<Stress> {
        match &self.field {
            Field::Points(points) => points.iter().map(|p| self.stress(forces, p)).collect(),
            Field::Round(round) => {
                let at = |i: i32, j: i32| {
                    let r = round.inner + (round.outer - round.inner) * f64::from(i) / 8.0;
                    self.stress(forces, &round.at(r, TAU * f64::from(j) / 72.0))
                };
                (0..=8)
                    .flat_map(|i| (0..72).map(move |j| at(i, j)))
                    .collect()
            }
        }
    }

    /// (τ_xy, τ_xz) at a place of a round section.
    #[cfg(test)]
    pub fn round_stress(&self, forces: &Forces, r: f64, angle: f64) -> [f64; 2] {
        match &self.field {
            Field::Round(round) => self.stress(forces, &round.at(r, angle)).shear,
            Field::Points(_) => [f64::NAN; 2],
        }
    }

    /// The stress where `size` of it is highest, with the stress `held` of held warping and the
    /// shear stress in inside corners times `peak`; and whether that is in one.
    fn highest(
        &self,
        forces: &Forces,
        held: f64,
        peak: f64,
        size: fn(&Stress) -> f64,
    ) -> (Stress, bool) {
        let mut best = Stress {
            at: [0.0; 2],
            along: 0.0,
            shear: [0.0; 2],
        };
        let mut in_corner = false;
        let mut found = f64::NEG_INFINITY;
        let mut offer = |s: Stress, corner: bool| {
            let value = size(&s);
            let better = value > found;
            if better {
                (best, found, in_corner) = (s, value, corner);
            }
            better
        };
        match &self.field {
            Field::Points(points) => {
                for p in points {
                    let mut s = self.stress(forces, p);
                    if held > 0.0 {
                        let more = held * (p.warping / self.largest_warping).abs();
                        s.along += more.copysign(s.along);
                    }
                    if p.corner {
                        s.shear = s.shear.map(|t| peak * t);
                    }
                    offer(s, p.corner);
                }
            }
            Field::Round(round) => {
                // A grid, then ever smaller steps from its best place.
                let wall = round.outer - round.inner;
                let mut place = (round.outer, 0.0);
                for i in 0..=8 {
                    let r = round.inner + wall * f64::from(i) / 8.0;
                    for j in 0..72 {
                        let angle = TAU * f64::from(j) / 72.0;
                        if offer(self.stress(forces, &round.at(r, angle)), false) {
                            place = (r, angle);
                        }
                    }
                }
                let (mut dr, mut da) = (wall / 16.0, TAU / 144.0);
                for _ in 0..30 {
                    let from = place;
                    for (i, j) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                        let r = (from.0 + i * dr).clamp(round.inner, round.outer);
                        let angle = from.1 + j * da;
                        if offer(self.stress(forces, &round.at(r, angle)), false) {
                            place = (r, angle);
                        }
                    }
                    if place == from {
                        (dr, da) = (dr / 2.0, da / 2.0);
                    }
                }
            }
        }
        (best, in_corner)
    }

    /// Where the von Mises stress is highest; inside corners as in the module notes, without
    /// the peak of a rounding.
    #[cfg(test)]
    pub fn highest_von_mises(&self, forces: &Forces) -> Stress {
        self.highest(forces, 0.0, 1.0, Stress::von_mises).0
    }

    /// The highest von Mises stress that the results show (owner decision 2026-12-23): the
    /// shear stress in inside corners is times [`inside_corner_factor`] for a rounding as large
    /// as the thinner wall. The stress along the beam does not change. `held`: the stress of
    /// held warping to count with it, as in [`SectionValues::highest_with_held_warping`], or 0.
    pub fn highest_with_corners(&self, forces: &Forces, held: f64) -> Highest {
        // A factor for these sizes always exists.
        let peak = inside_corner_factor(1.0, 1.0).unwrap_or(1.6);
        let (stress, in_corner) = self.highest(forces, held, peak, Stress::von_mises);
        Highest { stress, in_corner }
    }

    /// The outline of the section as closed loops, for the picture of a beam: every stress point
    /// on it. Inside corners have the peak of [`SectionValues::highest_with_corners`], from the way
    /// into the material with the highest stress under a torque.
    pub fn outline(&self, shape: &SectionShape) -> Vec<Vec<OutlinePoint>> {
        let shown = |p: &StressPoint, peak: f64| {
            let mut out = OutlinePoint {
                at: p.at,
                along: [0.0; 6],
                shear: [[0.0; 6]; 2],
            };
            for i in 0..6 {
                let mut one = [0.0; 6];
                one[i] = 1.0;
                let [axial, shear_y, shear_z, torque, moment_y, moment_z] = one;
                let one = Forces {
                    axial,
                    shear_y,
                    shear_z,
                    torque,
                    moment_y,
                    moment_z,
                };
                let s = self.stress(&one, p);
                out.along[i] = s.along;
                (0..2).for_each(|c| out.shear[c][i] = peak * s.shear[c]);
            }
            out
        };
        match &self.field {
            Field::Round(round) => {
                let ring = |r: f64, way: f64| -> Vec<OutlinePoint> {
                    (0..ROUND_POINTS)
                        .map(|i| way * TAU * i as f64 / ROUND_POINTS as f64)
                        .map(|a| shown(&round.at(r, a), 1.0))
                        .collect()
                };
                let mut out = vec![ring(round.outer, 1.0)];
                if round.inner > 0.0 {
                    out.push(ring(round.inner, -1.0));
                }
                out
            }
            Field::Points(points) => {
                let peak = inside_corner_factor(1.0, 1.0).unwrap_or(1.6);
                let outline = shape.outline(3);
                let size = |p: &StressPoint| p.per_torque[0].hypot(p.per_torque[1]);
                let side = |a: [f64; 2], b: [f64; 2]| {
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let l = d[0].hypot(d[1]);
                    // (how far along, the point), for the points on this side without its end.
                    let mut on: Vec<(f64, &StressPoint)> = (points.iter())
                        .filter_map(|p| {
                            let r = [p.at[0] - a[0], p.at[1] - a[1]];
                            let along = (r[0] * d[0] + r[1] * d[1]) / (l * l);
                            let off = (r[0] * d[1] - r[1] * d[0]).abs() / (l * l);
                            (off < 1e-9 && (-1e-9..1.0 - 1e-9).contains(&along))
                                .then_some((along, p))
                        })
                        .collect();
                    on.sort_by(|p, q| p.0.total_cmp(&q.0).then(size(q.1).total_cmp(&size(p.1))));
                    on.dedup_by(|p, q| p.0 - q.0 < 1e-9);
                    on
                };
                [Some(&outline.outer), outline.inner.as_ref()]
                    .into_iter()
                    .flatten()
                    .map(|l| {
                        (0..l.len())
                            .flat_map(|i| side(l[i], l[(i + 1) % l.len()]))
                            .map(|(_, p)| shown(p, if p.corner { peak } else { 1.0 }))
                            .collect()
                    })
                    .collect()
            }
        }
    }

    /// A ceiling for the von Mises stress with held warping: the highest √((|σ| + σ_w)² + 3τ²),
    /// with `held` from [`SectionValues::held_warping_stress`]. All three are taken at the same
    /// place: σ_w there is `held` times |ω| against its largest value. It is a ceiling because
    /// σ_w counts as if it had the sign of σ everywhere, and τ as if the held end took no
    /// torque from it. It is as good as `held` is: see the module notes. σ_w is in `along`.
    #[cfg(test)]
    pub fn highest_with_held_warping(&self, forces: &Forces, held: f64) -> Stress {
        self.highest(forces, held, 1.0, Stress::von_mises).0
    }

    /// Where the shear stress is highest; inside corners as in the module notes.
    #[cfg(test)]
    pub fn highest_shear(&self, forces: &Forces) -> Stress {
        self.highest(forces, 0.0, 1.0, Stress::shear_size).0
    }

    /// What the beam element needs.
    pub fn for_beam(&self) -> GeneralSection {
        GeneralSection {
            area: self.area,
            second_moment_y: self.second_moment_y,
            second_moment_z: self.second_moment_z,
            product: self.product,
            torsion_constant: self.torsion_constant,
            shear_flexibility: self.shear_flexibility,
            shear_centre: self.shear_centre,
        }
    }
}

/// How many times the reported shear stress at an inside corner the real one can be, for a
/// corner with this `rounding` between walls of which the thinner has this thickness (`wall`).
/// `None` outside 0.05 ≤ rounding/wall ≤ 1, where nothing was compared.
///
/// The larger of 1.6 and 1.13 (wall/rounding)^(1/3). The power is that of the stress at a sharp
/// corner (module notes of [`crate::section_solution`]); the two numbers are chosen so that no
/// comparison is above them. Compared were an angle, a channel, a T, an I and rectangular tubes,
/// with a torque, V_y or V_z alone, at rounding/wall = 0.05, 0.1, 0.25, 0.5 and 1. The highest
/// shear stress at the rounding, against the one reported at that corner of the sharp section
/// for the same force, was at most 3.02, 2.39, 1.77, 1.52 and 1.55 (calculated with the
/// program sectionproperties 3.10.2, ν = 0.3, on 2026-12-23; walls of the same or of twice the
/// thickness).
///
/// It is for the shear stress only. For a von Mises stress it is a ceiling, because the stress
/// along the beam has no such peak. The other effect of a rounding, a higher torsion constant,
/// is in the ratio already.
pub(crate) fn inside_corner_factor(rounding: f64, wall: f64) -> Option<f64> {
    let share = rounding / wall;
    (0.05..=1.0)
        .contains(&share)
        .then(|| (1.13 / share.cbrt()).max(1.6))
}

/// The stress points: where each is, and where its shear stress is taken from. The two differ
/// at inside corners only.
///
/// Within the cut-off distance only the corner itself is a point, [`CORNER_WAYS`] times: with
/// the shear stress at that distance along both walls and in between. The places at that
/// distance are points too. No place left out can have more by the rule of the module notes:
/// with the shear stress the same all the way to the corner and σ linear, √(σ² + 3τ²) is
/// highest at one end of the way.
fn stress_places(
    cells: &Cells,
    corners: &[InsideCorner],
    points: usize,
    cut_off: f64,
) -> Vec<([f64; 2], [f64; 2])> {
    let shortest = (cells.lines.iter())
        .flat_map(|l| l.windows(2).map(|w| w[1] - w[0]))
        .fold(f64::INFINITY, f64::min);
    // Per axis: the place and the cells it touches.
    let places = [0, 1].map(|k| {
        let mut out: Vec<(f64, [isize; 2])> = Vec::new();
        for (i, side) in cells.lines[k].windows(2).enumerate() {
            let (i, length) = (i as isize, side[1] - side[0]);
            if i == 0 {
                out.push((side[0], [0, 0]));
            }
            // Even steps, and near both ends smaller ones that grow away from them.
            let mut inside: Vec<f64> = (1..points)
                .map(|n| side[0] + length * n as f64 / points as f64)
                .collect();
            let mut step = 2.0 * shortest / points as f64;
            while step < length / points as f64 {
                inside.extend([side[0] + step, side[1] - step]);
                step *= 1.0 + 5.0 / points as f64;
            }
            inside.sort_by(f64::total_cmp);
            out.extend(inside.into_iter().map(|c| (c, [i, i])));
            let next = (i + 2 < cells.lines[k].len() as isize).then_some(i + 1);
            out.push((side[1], [i, next.unwrap_or(i)]));
        }
        out
    });
    let mut out = Vec::new();
    for (y, i) in &places[0] {
        for (z, j) in &places[1] {
            let touches = |a: usize, b: usize| cells.is_filled(i[a], j[b]);
            let too_close = corners.iter().any(|c| {
                let distance = (y - c.at[0]).hypot(z - c.at[1]);
                distance < cut_off * c.shortest * (1.0 - 1e-9)
            });
            if (touches(0, 0) || touches(0, 1) || touches(1, 0) || touches(1, 1)) && !too_close {
                out.push(([*y, *z], [*y, *z]));
            }
        }
    }
    for c in corners {
        let r = cut_off * c.shortest;
        for way in 0..CORNER_WAYS {
            // From one wall beside the empty quarter round through the material to the other.
            let turn = 1.5 * PI * way as f64 / (CORNER_WAYS - 1) as f64;
            let from = [
                c.at[0] + r * turn.cos() * c.empty[0],
                c.at[1] - r * turn.sin() * c.empty[1],
            ];
            out.extend([(c.at, from), (from, from)]);
        }
    }
    out
}
