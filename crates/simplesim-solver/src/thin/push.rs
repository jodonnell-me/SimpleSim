//! The stress of a pressure through the thickness of a sheet (0.9.6).
//!
//! Shell theory takes the stress across a sheet as zero, as it is small against that of bending in a
//! thin one. It is not zero: where a force per area t acts on a body, its stress is σ·n = t, so under a
//! pressure p the stress along the normal is −p (the balance of forces on a surface; S. P.
//! Timoshenko, J. N. Goodier, *Theory of Elasticity*, "Boundary conditions" — edition and section to
//! be checked). In a round tube ten times as wide as its wall that is a tenth of the highest stress
//! (docs/BENCHMARKS.md, section 19).
//!
//! So the stress σₙ n nᵀ is added to the stresses that are shown: at the pushed side σₙ is the normal
//! part of the force per area, at the other side 0 or its own, and linear in between, so the middle has
//! the mean. The movements, forces and moments of the sheet do not change, and neither does the
//! error estimate, which is made of the stresses in the sheet only (`estimate`).
//!
//! # Which side
//! **The one that is pushed from.** A positive pressure on a face pushes against its normal, so from the
//! top; a negative one pushes along the normal, so from the bottom. A sheet has one face for both
//! sides, so that is how a pressure on the far side is given: inside a tube whose face looks outwards,
//! for example. Read as suction it would give the same movement, but a pull on the top. A real
//! vacuum is at most 0.1 MPa. Two loads can push from both sides; each counts on its own side.
//!
//! # Which loads
//! All that the calculation spreads over a face as a force per area: pressure and force per area, by a number
//! or an equation, and a force or torque on faces. Of those with a direction the normal part
//! counts. So a force of p·A square to a face gives the same as the pressure p, as on a solid. Not
//! counted are bearing and remote loads, which are forces on nodes, and what fixtures, joints, bolts and
//! other sheets press on the sheet.
//!
//! # Which area
//! That of the real side that is pushed, with the thickness of the sheet (owner decision 2026-12-24), for a
//! pressure and in part for a force per area with a direction: see [`super::sides`]. A force in N stays what was
//! typed. [`Thin::pushed_sides`] tells the user when the area differs from the drawn one by more than 1 %. An
//! element that other sheets cover as a whole has no push at all, one that they cover in part has all of it.
//!
//! # A support on the same face
//! It takes the push there directly, and nothing of it goes into the sheet, as on a solid: fixtures that
//! hold the face along e₁, e₂ … (square to each other, from all of them together) leave the share
//! 1 − Σ (n·eᵢ)² of it, and an elastic support of stiffness k
//! takes off k u·n. What the support itself presses on the sheet is not counted beyond that.
//!
//! # At the edge of the loaded area
//! A node there has the mean over the elements round it on the same smooth sheet, as every stress
//! has, so about half of the pressure. At a fold each sheet has its own value, so nothing is lost there.

use super::Thin;
use super::sides::{Areas, Traction, on_real_side};
use crate::coupling::cross;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::run::Point;
use std::collections::BTreeMap;

/// The stress along the normal (MPa, a push below zero) at the top and bottom of each node of an element.
pub(super) type Across = [[f64; 2]; 6];

/// What a load gives an element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Push {
    pub element: usize,
    pub at: Across,
    /// For a force per area on a bent sheet: how much of it acts on the drawn and on the real side.
    pub areas: Areas,
    /// That force has a direction of its own.
    pub directed: bool,
    /// ∫ v dA of its size v along the normal, on the drawn surface.
    pub drawn: f64,
    /// How much of that does not count, as other sheets stand there.
    pub below: f64,
}

/// What a support on a face does with a push on the same face.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Takes {
    /// Holds or moves the face along these unit directions, square to each other.
    Along(Vec<Point>),
    /// Holds or moves it along its normal.
    All,
    /// Springs of this stiffness along the normal (N/mm³).
    Springs(f64),
}

impl Thin<'_> {
    /// The push on element `e` of a load with this force per area. `real`: it acts on the real side, not on the
    /// drawn surface, and whether it has a direction of its own.
    /// `areas` and `below`: see [`Thin::real_side_load`].
    pub(super) fn push(
        &self,
        e: usize,
        (areas, below): (Areas, f64),
        real: Option<bool>,
        force: Traction,
    ) -> Push {
        let shells = &self.mesh.shells;
        let along = |x: Point, n: Point| force(x, n).map(|t| dot(t, n));
        let centre = self.middle_of_corners(e);
        let mut at = [[0.0; 2]; 6];
        for ((to, n), normal) in (at.iter_mut())
            .zip(shells.nodes_of(e))
            .zip(shells.normals_of(e))
        {
            // The load itself takes an equation at points inside the elements. It may have no value just
            // on a node, such as 1/r in the centre: then that in the middle of the element.
            let x = self.mesh.nodes[n];
            let mut value = along(x, normal)
                .ok()
                .filter(|v| v.is_finite())
                .or_else(|| along(centre, normal).ok().filter(|v| v.is_finite()))
                .unwrap_or(0.0);
            if real.is_some() {
                let there = self.to_pushed_side(e, x, normal, value);
                value = on_real_side(value, along(there, normal));
            }
            *to = if value < 0.0 {
                [value, 0.0]
            } else {
                [0.0, -value]
            };
        }
        let [a, b, c] = shells.tris[e].map(|n| self.mesh.nodes[n]);
        let area = 0.5 * norm(cross(sub(b, a), sub(c, a)));
        let mean = at[..3].as_flattened().iter().map(|v| v.abs()).sum::<f64>() / 3.0;
        for side in (0..2).filter(|side| real.is_some() && self.is_closed(e, *side)) {
            // Nothing pushes there.
            at.iter_mut().for_each(|v| v[side] = 0.0);
        }
        Push {
            element: e,
            at,
            areas,
            directed: real == Some(true),
            drawn: mean * area,
            below,
        }
    }

    /// The pushes of all loads on every element that has any, less what supports on the same faces take.
    /// `u`: the movements of all nodes.
    pub(super) fn pushes(&self, u: &[f64]) -> BTreeMap<usize, Across> {
        let shells = &self.mesh.shells;
        let mut out: BTreeMap<usize, Across> = BTreeMap::new();
        for p in &self.pushes {
            let to = out.entry(p.element).or_insert([[0.0; 2]; 6]);
            for (a, b) in to.as_flattened_mut().iter_mut().zip(p.at.as_flattened()) {
                *a += b;
            }
        }
        // The directions that all fixtures on an element hold together, square to each other.
        let mut held: BTreeMap<usize, Vec<Point>> = BTreeMap::new();
        for (elements, takes) in &self.face_supports {
            let Takes::Along(directions) = takes else {
                continue;
            };
            for e in elements.iter().filter(|e| out.contains_key(e)) {
                let own = held.entry(*e).or_default();
                if own.is_empty() {
                    own.clone_from(directions);
                    continue;
                }
                for d in directions {
                    let rest = (own.iter()).fold(*d, |r, b| add_scaled(r, -dot(*d, *b), *b));
                    if norm(rest) > 1e-6 {
                        own.extend(unit(rest));
                    }
                }
            }
        }
        for (e, directions) in &held {
            let Some(at) = out.get_mut(e) else { continue };
            for (v, normal) in at.iter_mut().zip(shells.normals_of(*e)) {
                let held: f64 = directions.iter().map(|d| dot(*d, normal).powi(2)).sum();
                // The rest of 1 − 1 is round-off.
                let left = Some(1.0 - held).filter(|x| *x > 1e-9).unwrap_or(0.0);
                *v = v.map(|x| x * left);
            }
        }
        for (elements, takes) in &self.face_supports {
            for &e in elements {
                let Some(at) = out.get_mut(&e) else { continue };
                for ((v, n), normal) in (at.iter_mut())
                    .zip(shells.nodes_of(e))
                    .zip(shells.normals_of(e))
                {
                    match takes {
                        Takes::All => *v = [0.0; 2],
                        Takes::Along(_) => {}
                        Takes::Springs(k) => {
                            // They push against the movement: at the top when it goes up, at the bottom
                            // when it goes down. That takes from a push at the other side.
                            let back = -k * dot([u[3 * n], u[3 * n + 1], u[3 * n + 2]], normal);
                            *v = [
                                (v[0] + back.max(0.0)).min(0.0),
                                (v[1] + (-back).max(0.0)).min(0.0),
                            ];
                        }
                    }
                }
            }
        }
        out
    }
}

/// Adds the stress `along` a unit normal n to a stress: σ + σₙ n nᵀ.
pub(super) fn add_across(stress: &mut [f64; 6], along: f64, n: Point) {
    // Without a push a result stays the same to the last bit.
    if along == 0.0 {
        return;
    }
    let [x, y, z] = n;
    let direct = add_scaled(
        [stress[0], stress[1], stress[2]],
        along,
        [x * x, y * y, z * z],
    );
    let shear = add_scaled(
        [stress[3], stress[4], stress[5]],
        along,
        [x * y, y * z, z * x],
    );
    *stress = [
        direct[0], direct[1], direct[2], shear[0], shear[1], shear[2],
    ];
}
