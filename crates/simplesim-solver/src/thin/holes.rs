//! Connectors on sheets (issue #368): how springs, pins and bolts hold a sheet. The connectors
//! themselves are in [`crate::connectors`], the forces per area in [`crate::patches`].
//!
//! # Where the forces act
//! What is calculated of a sheet is its middle, but a connector is on the real sheet:
//! * the **head or nut of a bolt** on the ring between the hole and the outside of the head, on the
//!   outside of the sheet, half its thickness from the middle. The bolt goes from there to the other
//!   outside, so its length is the grip through the real thicknesses;
//! * a **pin** on the wall of the hole, over the whole thickness, square to the wall as on solids (it
//!   presses on one side and pulls on the other, as contact is not calculated). The
//!   part of the push that is even over the thickness is a force on the edge of the sheet, the part
//!   that grows with the distance from the middle a moment. Both are integrated from the same field;
//! * a **spring** on the CAD face that was picked, like a load.
//!
//! A force t dA at the place x acts on the movement u + θ × (x − m) of the sheet, with m the place
//! in the middle of the sheet. So the nodes get the forces N t dA and the moments N (x − m) × t dA:
//! force and moment pass with the right arms, whatever the mesh.
//!
//! The ring and the wall are integrated over the elements as they are. What the facets of a coarse
//! hole take away or add is made up for by the scale of the fields, which gives each of the six
//! forces and moments exactly.
//!
//! # What is left out
//! In a solid the place where the head presses also moves a little against the middle of the plate, as
//! the material between them is squeezed and tilted. A sheet cannot show that. Adding it as a layer
//! of half the thickness under the ring, (t/2)/(E A) along the bolt, (t/2)/(E I) against tilting and
//! (t/2)/(G A) across, made the results worse, not better (up to +7 % instead of −1.9 to +3.4 % for the
//! slip of lap joints against solids; docs/BENCHMARKS.md, section 20): the ring is not much wider than the sheet is thick, so the stress
//! spreads below it, and the shear is in the model of the sheet already. So nothing is added.

use super::Thin;
use crate::connectors::Helper;
use crate::element2d::TRI_EDGES;
use crate::free_parts::hold_points_3d;
use crate::patches::{Axes, Patch, Shape, SheetSpot, spots};
use crate::shell::Shell;
use crate::solve::SolveError;
use crate::surface::{add_scaled, dot, norm, sub};
use simplesim_core::assembly::GAP_LIMIT_MIN;
use simplesim_core::run::Point;
use simplesim_core::{Project, Target};
use std::collections::HashMap;

/// Largest sine of the angle between the axis of a hole and the normal of its sheet.
const SQUARE: f64 = 2e-3;
/// The points of Gauss's rule with three points on 0..1, and their weights.
const ALONG: [(f64, f64); 3] = [
    (0.112_701_665_379_258_3, 5.0 / 18.0),
    (0.5, 8.0 / 18.0),
    (0.887_298_334_620_741_7, 5.0 / 18.0),
];
/// The rule with two points over the thickness, from the middle in thicknesses: 1/(2√3).
const THROUGH: f64 = 0.288_675_134_594_812_9;

/// A round hole in a flat sheet.
pub(crate) struct SheetHole {
    /// The place on the axis of the hole in the middle of the sheet.
    pub middle: Point,
    pub thickness: f64,
    /// Along the hole, square to the sheet, to either side.
    pub axis: Point,
    /// The ends of the elements' edges along it.
    pub around: Vec<[Point; 2]>,
    /// The elements along it and which of their edges.
    rim: Vec<(usize, usize)>,
}

/// A ring under a head or nut, and the corners of the elements it is on.
type RingPlace = (Patch, Vec<[usize; 3]>);

/// The sheets of a study as connectors see them.
pub(crate) struct Grips<'t> {
    thin: &'t Thin<'t>,
    made: HashMap<usize, Shell>,
}

impl<'t> Grips<'t> {
    pub fn new(thin: &'t Thin<'t>) -> Self {
        Self {
            thin,
            made: HashMap::new(),
        }
    }

    /// Whether the target is on a sheet.
    pub fn on_sheet(&self, project: &Project, t: &Target) -> bool {
        !self.thin.is_empty() && self.thin.has(project, t)
    }

    fn patch(
        &mut self,
        list: &[SheetSpot],
        point: Point,
        axes: &Axes,
        shape: Shape,
    ) -> Result<Option<Patch>, SolveError> {
        let (thin, made) = (self.thin, &mut self.made);
        for s in list {
            if let std::collections::hash_map::Entry::Vacant(new) = made.entry(s.element) {
                let part = (thin.shells.iter()).find(|p| p.elements.contains(&s.element));
                let part = part.ok_or_else(|| {
                    SolveError::Numerical("a shell element is in no part.".into())
                })?;
                new.insert(thin.element(part, s.element, false)?);
            }
        }
        let motion = |e: usize, at: [f64; 2]| {
            let motion = made.get(&e).map(|s| s.motion(at));
            let motion = motion.and_then(Result::ok);
            let motion = motion.ok_or_else(|| {
                SolveError::Numerical("a shell element at a connector has no shape.".into())
            })?;
            Ok((thin.group(&thin.mesh.shells.nodes_of(e)), motion))
        };
        Patch::on_sheets(list, motion, thin.mesh.nodes.len(), point, axes, shape)
    }

    /// The middles of an element at its nodes, its unit normal in the middle and its thickness.
    fn element(&self, e: usize) -> Option<(Vec<Point>, Point, f64)> {
        let shells = &self.thin.mesh.shells;
        let middles = shells.middle_of(e, &self.thin.mesh.nodes)?;
        let sum = (shells.normals_of(e).iter()).fold([0.0; 3], |s, n| add_scaled(s, 1.0, *n));
        let normal = crate::surface::unit(sum)?;
        Some((middles, normal, shells.face_of(e)?.thickness))
    }

    /// The hole that round edges of a sheet are, or why they are none.
    pub fn hole(&self, project: &Project, name: &str, t: &Target) -> Result<SheetHole, SolveError> {
        let no = |why: &str| SolveError::NotSupported(format!("Connector '{name}': {why}."));
        let Target::PartEdges { part, edges } = t else {
            return Err(no("pick the round edge of the hole in the sheet"));
        };
        let (_, circle) = simplesim_core::bolt_holes::circle_of(project, t)
            .ok_or_else(|| no("a picked edge is not round"))?;
        let (centre, axis) = (circle.centre.to_array(), circle.normal.to_array());
        let keys: Vec<_> = (edges.iter())
            .filter_map(|e| self.thin.mesh.edge_key(*part, *e))
            .collect();
        let pieces = self.thin.on_edges(name, &keys)?.concat();
        let mut found: Option<(Point, f64)> = None;
        let (mut rim, mut around) = (Vec::new(), Vec::new());
        for (e, k, _) in pieces {
            let missing = || SolveError::Numerical("a shell element is on no face.".into());
            let (x, n, t) = self.element(e).ok_or_else(missing)?;
            if norm(crate::coupling::cross(n, axis)) > SQUARE {
                return Err(no(
                    "the sheet is not flat round the picked edge, or not square to the hole. \
                     Calculate the part as a solid",
                ));
            }
            let from_axis = |x: Point| {
                let d = sub(x, centre);
                norm(add_scaled(d, -dot(d, axis), axis))
            };
            let at = |a: Point, b: Point| std::array::from_fn(|k| 0.5 * (a[k] + b[k]));
            let (a, b) = (x[k], x[(k + 1) % 3]);
            if from_axis(x[(k + 2) % 3]) <= from_axis(at(a, b)) {
                return Err(no(
                    "the picked round edge is the outside of a sheet, not the edge of a hole",
                ));
            }
            let middle = add_scaled(centre, dot(sub(a, centre), axis), axis);
            match found {
                None => found = Some((middle, t)),
                Some((m, known)) => {
                    if norm(sub(m, middle)) > GAP_LIMIT_MIN || (t - known).abs() > GAP_LIMIT_MIN {
                        return Err(no(
                            "the sheets round the hole have different thicknesses. Give them one \
                             thickness, or calculate the part as a solid",
                        ));
                    }
                }
            }
            rim.push((e, k));
            around.push([a, b]);
        }
        let (middle, thickness) = found.ok_or_else(|| SolveError::EmptyTarget(name.into()))?;
        Ok(SheetHole {
            middle,
            thickness,
            axis,
            around,
            rim,
        })
    }

    /// The wall of a hole, for a pin; `point`: the place on the line of the pin that the forces and
    /// moments are about.
    pub fn wall(
        &mut self,
        hole: &SheetHole,
        point: Point,
        axes: &Axes,
    ) -> Result<Option<Patch>, SolveError> {
        const CORNERS: [[f64; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let mut list = Vec::new();
        for (e, k) in &hole.rim {
            let Some((x, n, t)) = self.element(*e) else {
                continue;
            };
            let [i, j] = TRI_EDGES[*k];
            let half: Point = std::array::from_fn(|c| 0.5 * (x[i][c] + x[j][c]));
            // How far the edge is from its chord in the middle.
            let rise = x.get(3 + k).map_or([0.0; 3], |m| sub(*m, half));
            for (s, w) in ALONG {
                let at = std::array::from_fn(|c| (1.0 - s) * CORNERS[i][c] + s * CORNERS[j][c]);
                let on: Point = std::array::from_fn(|c| {
                    (1.0 - s) * x[i][c] + s * x[j][c] + 4.0 * s * (1.0 - s) * rise[c]
                });
                let along: Point =
                    std::array::from_fn(|c| x[j][c] - x[i][c] + 4.0 * (1.0 - 2.0 * s) * rise[c]);
                for side in [-THROUGH, THROUGH] {
                    list.push(SheetSpot {
                        x: add_scaled(on, side * t, n),
                        area: 0.5 * w * t * norm(along),
                        element: *e,
                        at,
                    });
                }
            }
        }
        self.patch(&list, point, axes, Shape::Wall)
    }

    /// The ring under a head or nut with this radius, on the side of the sheet that `out` points to;
    /// `point`: the end of the bolt there. Two holes on one bolt may be up to the gap limit off its
    /// line, so the sheet is looked for square to its own hole and not to the bolt.
    /// Also the corners of the elements there, for [`crate::patches::ring_share`].
    pub fn ring(
        &mut self,
        project: &Project,
        t: &Target,
        hole: &SheetHole,
        (out, radius): (Point, f64),
        point: Point,
        axes: &Axes,
    ) -> Result<Option<RingPlace>, SolveError> {
        let out = match dot(hole.axis, out) < 0.0 {
            true => hole.axis.map(|v| -v),
            false => hole.axis,
        };
        let top = add_scaled(hole.middle, 0.5 * hole.thickness, out);
        let part = project.target_part(t);
        let (mut list, mut tris) = (Vec::new(), Vec::new());
        let own = self.thin.shells.iter().filter(|s| Some(s.id) == part);
        for e in own.flat_map(|s| s.elements.clone()) {
            let Some((x, n, t)) = self.element(e) else {
                continue;
            };
            let flat = 1.0 - dot(n, out).abs() < SQUARE * SQUARE;
            let x: Vec<Point> = x.iter().map(|x| add_scaled(*x, 0.5 * t, out)).collect();
            if !flat || dot(sub(x[0], top), out).abs() > GAP_LIMIT_MIN {
                continue;
            }
            let from = list.len();
            for (l, x, area) in spots(&x, Some((top, axes[2], radius))) {
                list.push(SheetSpot {
                    x,
                    area,
                    element: e,
                    at: [l[1], l[2]],
                });
            }
            if list.len() > from {
                tris.push(self.thin.mesh.shells.tris[e]);
            }
        }
        let patch = self.patch(&list, point, axes, Shape::Ring(radius))?;
        Ok(patch.map(|patch| (patch, tris)))
    }

    /// Whole faces, for a spring.
    pub fn faces(
        &mut self,
        project: &Project,
        t: &Target,
        point: Point,
        axes: &Axes,
    ) -> Result<Option<Patch>, SolveError> {
        let mesh = self.thin.mesh;
        let part = project.target_part(t);
        let keys: Vec<_> = (project.target_faces(t).iter())
            .filter_map(|f| mesh.face_key(part?, f.id))
            .collect();
        let mut list = Vec::new();
        for f in mesh.shells.faces.iter().filter(|f| keys.contains(&f.face)) {
            for e in f.elements.clone() {
                let x: Vec<Point> = (mesh.shells.nodes_of(e).iter())
                    .map(|n| mesh.nodes[*n])
                    .collect();
                for (l, x, area) in spots(&x, None) {
                    list.push(SheetSpot {
                        x,
                        area,
                        element: e,
                        at: [l[1], l[2]],
                    });
                }
            }
        }
        self.patch(&list, point, axes, Shape::Whole)
    }
}

impl Thin<'_> {
    /// Springs that hold a piece that only connectors hold, as for solids; `of`: the piece of every
    /// node. They are taken away again. Pieces of beams need none: a joint with a sheet holds them.
    pub fn helpers(&self, piece: usize, of: &[usize]) -> Result<Vec<Helper>, SolveError> {
        let shells = &self.mesh.shells;
        let own: Vec<usize> = (shells.parts.iter())
            .flat_map(|p| p.nodes.clone())
            .filter(|n| of[*n] == piece)
            .collect();
        let Some(first) = own.first() else {
            return Ok(Vec::new());
        };
        let of_part = (shells.parts.iter()).position(|p| p.nodes.contains(first));
        let part = of_part.and_then(|i| self.shells.get(i));
        // The stiffness of a sheet of its thickness against a pull: large enough beside its bending.
        let thickness = (shells.faces.iter())
            .filter(|f| part.is_some_and(|p| p.elements.contains(&f.elements.start)))
            .map(|f| f.thickness)
            .fold(0.0, f64::max);
        let stiffness = part.map_or(0.0, |p| p.material.youngs_modulus) * thickness;
        let count = own.len() as f64;
        let centre =
            std::array::from_fn(|k| own.iter().map(|n| self.points[*n][k]).sum::<f64>() / count);
        let holds = hold_points_3d(&self.points, own.into_iter(), centre)?;
        Ok((holds.into_iter())
            .map(|(node, dir)| Helper {
                node,
                dir,
                stiffness,
            })
            .collect())
    }

    /// The nodes of a sheet that the faces of a target are on, each followed by its turning node, for
    /// a rigid link.
    pub fn stiff_nodes(
        &self,
        project: &Project,
        t: &Target,
        name: &str,
    ) -> Result<Vec<usize>, SolveError> {
        let part = project.target_part(t);
        let keys: Vec<_> = (project.target_faces(t).iter())
            .filter_map(|f| self.mesh.face_key(part?, f.id))
            .collect();
        let nodes = self.nodes_on(&keys, name)?;
        if nodes.iter().any(|n| self.turns_held[*n]) {
            return Err(SolveError::NotSupported(format!(
                "Rigid link '{name}' is on points of a sheet that a fixture stops from turning. Pick \
                 faces that do not touch the fixture."
            )));
        }
        Ok(self.group(&nodes))
    }
}

/// The elements of sheets with a marked node, for the areas that are not reliable.
pub(crate) fn sheets_at(
    mesh: &simplesim_core::run::FeMesh,
    marked: impl Iterator<Item = usize>,
) -> Vec<usize> {
    let mut is = vec![false; mesh.nodes.len()];
    marked
        .filter(|n| *n < mesh.nodes.len())
        .for_each(|n| is[n] = true);
    (0..mesh.shells.tris.len())
        .filter(|e| mesh.shells.nodes_of(*e).iter().any(|n| is[*n]))
        .collect()
}
