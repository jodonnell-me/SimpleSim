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
//! The force of a pressure is the pressure times the area of the **drawn** surface (owner decision
//! 2026-12-24). On a curved sheet the pushed side has another area if it is not the drawn one.
//! [`Thin::pushed_area`] says by how much, and [`Thin::drawn_surfaces`] tells the user.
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
use crate::coupling::cross;
use crate::solve::SolveError;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::run::Point;
use simplesim_core::shell::SurfacePosition;
use simplesim_core::thin_results::DrawnSurface;
use std::collections::BTreeMap;

/// The stress along the normal (MPa, a push below zero) at the top and bottom of each node of an element.
pub(super) type Across = [[f64; 2]; 6];

/// What a load gives an element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Push {
    pub element: usize,
    pub at: Across,
    /// It is a force per area, so its whole force goes with the area.
    pub per_area: bool,
}

/// Below this difference (as a share) the force of a pressure is right.
const RIGHT: f64 = 0.01;
/// Curved sheets with less than this share of the pushed area do not count: small roundings.
const LITTLE: f64 = 0.1;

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
    /// The push on element `e` of a load whose normal part (MPa, along the normal) is `along` for
    /// a point on the CAD face and the normal there.
    pub(super) fn push(
        &self,
        e: usize,
        per_area: bool,
        along: impl Fn(Point, Point) -> Result<f64, SolveError>,
    ) -> Push {
        let shells = &self.mesh.shells;
        let corners = shells.tris[e].map(|n| self.mesh.nodes[n]);
        let centre: Point =
            std::array::from_fn(|k| corners.iter().map(|x| x[k]).sum::<f64>() / 3.0);
        let mut at = [[0.0; 2]; 6];
        for ((to, n), normal) in (at.iter_mut())
            .zip(shells.nodes_of(e))
            .zip(shells.normals_of(e))
        {
            // The load itself takes an equation at points inside the elements. It may have no value just
            // on a node, such as 1/r in the centre: then that in the middle of the element.
            let value = along(self.mesh.nodes[n], normal)
                .ok()
                .filter(|v| v.is_finite())
                .or_else(|| along(centre, normal).ok().filter(|v| v.is_finite()))
                .unwrap_or(0.0);
            *to = if value < 0.0 {
                [value, 0.0]
            } else {
                [0.0, -value]
            };
        }
        Push {
            element: e,
            at,
            per_area,
        }
    }

    /// The area of the side of an element that is pushed (its top or its bottom) over that of the drawn
    /// surface: 1 for a flat sheet, and where the drawn surface is that side. This is the factor on a
    /// pressure that would act on the real surface.
    ///
    /// The pushed side is the drawn one moved by δ along its normals n. The triangle between the corners
    /// x + δ n has the area of the real side, with the same small error of a flat triangle on a curved
    /// surface as the drawn one; for a surface with the mean curvature H and the Gaussian curvature K
    /// the ratio is 1 + 2 H δ + K δ² (parallel surfaces; M. P. do Carmo, *Differential Geometry of
    /// Curves and Surfaces*, section 3-5 — to be checked). A side that is folded over has none.
    pub(super) fn pushed_area(&self, e: usize, top: bool) -> f64 {
        let shells = &self.mesh.shells;
        let Some(face) = shells.face_of(e) else {
            return 1.0;
        };
        let side = if top {
            SurfacePosition::Top
        } else {
            SurfacePosition::Bottom
        };
        // From the drawn surface to the middle, and on to the side.
        let t = face.thickness;
        let by = face.position.middle_offset(t) - side.middle_offset(t);
        let x = shells.tris[e].map(|n| self.mesh.nodes[n]);
        let normals = shells.normals_of(e);
        let area = |by: f64| {
            let [p, q, r] = [0, 1, 2].map(|k| add_scaled(x[k], by, normals[k]));
            cross(sub(q, p), sub(r, p))
        };
        let drawn = area(0.0);
        (dot(area(by), drawn) / dot(drawn, drawn)).max(0.0)
    }

    /// Where a pressure acts on curved sheets of a part whose drawn surface is not the pushed side: how much
    /// more or less its force is than on the real surface. One entry for each of the two, a
    /// mean over the sheets where it is.
    pub(super) fn drawn_surfaces(&self, part: &super::ShellPart) -> Vec<DrawnSurface> {
        // The force on the drawn and on the real surface where it is more, and where it is less.
        let mut sums = [[0.0; 2]; 2];
        let mut all = 0.0;
        let own = |p: &&Push| p.per_area && part.elements.contains(&p.element);
        for p in self.pushes.iter().filter(own) {
            let x = self.mesh.shells.tris[p.element].map(|n| self.mesh.nodes[n]);
            let area = 0.5 * norm(cross(sub(x[1], x[0]), sub(x[2], x[0])));
            for (side, top) in [(0, true), (1, false)] {
                let value = p.at[..3].iter().map(|v| v[side].abs()).sum::<f64>() / 3.0;
                if value == 0.0 {
                    continue;
                }
                let (drawn, share) = (value * area, self.pushed_area(p.element, top));
                all += drawn;
                if (share - 1.0).abs() > RIGHT {
                    let to = &mut sums[usize::from(share > 1.0)];
                    to[0] += drawn;
                    to[1] += drawn * share;
                }
            }
        }
        (sums.into_iter())
            .filter(|[drawn, _]| *drawn > LITTLE * all)
            .map(|[drawn, real]| {
                let share = drawn / real.max(f64::MIN_POSITIVE) - 1.0;
                let (much, high) = if share > 0.0 {
                    ("more", "high")
                } else {
                    ("less", "low")
                };
                DrawnSurface {
                    part: part.id,
                    share,
                    text: format!(
                        "Part '{}': a pressure acts on a curved sheet, and the drawn surface is not the side that \
                         it pushes on. The force is the pressure times the area of the drawn surface. That is \
                         about {:.0} % {much} than on the real surface, so the movement and the stress are too \
                         {high}. Draw or pick the pushed side of the sheet for the exact force.",
                        part.name,
                        100.0 * share.abs()
                    ),
                }
            })
            .collect()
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
