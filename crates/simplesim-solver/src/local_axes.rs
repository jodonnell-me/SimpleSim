//! Local coordinate systems in supports and loads, and the cylindrical fixture (3D).
//!
//! **Local systems.** A force given along a local system's axes is turned into world
//! components, F = Fx' x + Fy' y + Fz' z (x, y, z the system's unit axes in world
//! components); a set movement along a local axis e is the condition e · u = g at each
//! node, which the nodal coordinate transformation of `constraints` imposes exactly in
//! any direction (Cook, Malkus, Plesha & Witt, *Concepts and Applications of Finite
//! Element Analysis*, 4th ed., sec. 9.4 on skewed supports — section number to be
//! checked).
//!
//! **Cylindrical fixture.** On every node p of its round faces, with â the unit axis
//! direction, o a point on the axis, d = p − o, r⃗ = d − (d·â) â the offset from the axis,
//! r = |r⃗|, r̂ = r⃗ / r (radial) and t̂ = â × r̂ (tangential, right-handed about â), each
//! direction is held by one condition n · u = g, or left free:
//! - radial: r̂ · u = g (g = 0 when Fixed, the given movement in mm when Given);
//! - round the axis: t̂ · u = g, with g = 0 when Fixed and, when Given an angle θ
//!   (degrees), g = θ_rad · r: the arc each node moves through when the face turns
//!   rigidly by θ about the axis, in the **small-displacement linear form** u = θ â × d
//!   (the first-order term of the rotation; its radial part is zero, so it agrees with a
//!   held or free radial direction). For large angles a real turn would also move the
//!   nodes inwards by r (1 − cos θ); a linear static study leaves that out, as it does
//!   for every movement.
//! - along the axis: â · u = g (0 when Fixed, the given movement in mm when Given).
//!
//! The conditions go through the same nodal coordinate transformation as the hinge
//! (`hinge`), so they are exact in every skewed direction. Signs follow the axis
//! direction of the first picked face (`simplesim_core::coords::round_faces_axis`, the
//! rule the editor shows): a positive radial movement is outwards, a positive turn is
//! counter-clockwise seen looking against â (right-hand rule about â), a positive axial
//! movement is along â. A node on the axis itself (r = 0; not possible on a cylinder
//! face of non-zero radius) gets only the axial condition.

use crate::SolveError;
use crate::constraints::{Constraints, NodeFrame};
use crate::solve::dot3;
use simplesim_core::coords::{self, Frame};
use simplesim_core::run::Point;
use simplesim_core::{CoordinateSystem, CsId, Face, FaceId, Movement};

/// The frame of `system` from the solve's coordinate systems (the world axes for
/// `None`), refusing in plain words a system that does not exist or has bad axes.
pub(crate) fn system_frame(
    systems: &[CoordinateSystem],
    system: Option<CsId>,
    who: &str,
) -> Result<Frame, SolveError> {
    let Some(id) = system else {
        return Ok(Frame::GLOBAL);
    };
    let cs = systems.iter().find(|c| c.id == id).ok_or_else(|| {
        SolveError::NotSupported(format!(
            "'{who}' uses a coordinate system that no longer exists. Pick another one."
        ))
    })?;
    if let Some(why) = cs.frame.problems().into_iter().next() {
        return Err(SolveError::NotSupported(format!(
            "'{who}' uses coordinate system '{}', but {why}.",
            cs.name
        )));
    }
    Ok(cs.frame)
}

/// The unit axes x, y, z of `frame` as world arrays.
pub(crate) fn frame_axes(frame: &Frame) -> [Point; 3] {
    [frame.x.to_array(), frame.y.to_array(), frame.z.to_array()]
}

/// A vector given along `frame`'s axes, in world components.
pub(crate) fn to_world(frame: &Frame, v: Point) -> Point {
    let [x, y, z] = frame_axes(frame);
    std::array::from_fn(|i| v[0] * x[i] + v[1] * y[i] + v[2] * z[i])
}

/// The axis of a cylindrical fixture: a point on it and its unit direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CylAxis {
    /// A point on the axis (mm).
    pub origin: Point,
    /// Unit direction.
    pub direction: Point,
}

impl CylAxis {
    /// The unit radial direction at `p` and its distance from the axis, or `None` on the
    /// axis.
    fn radial(&self, p: Point) -> Option<(Point, f64)> {
        let d: Point = std::array::from_fn(|k| p[k] - self.origin[k]);
        let a = dot3(d, self.direction);
        let off: Point = std::array::from_fn(|k| d[k] - a * self.direction[k]);
        let r = dot3(off, off).sqrt();
        (r > 0.0 && r.is_finite()).then(|| (off.map(|v| v / r), r))
    }

    /// The unit tangential direction â × r̂ for the unit radial direction `rhat`.
    fn tangential(&self, rhat: Point) -> Point {
        let a = self.direction;
        [
            a[1] * rhat[2] - a[2] * rhat[1],
            a[2] * rhat[0] - a[0] * rhat[2],
            a[0] * rhat[1] - a[1] * rhat[0],
        ]
    }
}

/// The one axis of the round faces `faces` of the cylindrical fixture `name`, by the
/// shared rule of `simplesim_core::coords::round_faces_axis` (`size` the part size, mm).
pub(crate) fn cylinder_axis(
    name: &str,
    faces: &[FaceId],
    part_faces: &[Face],
    size: f64,
) -> Result<CylAxis, SolveError> {
    let mut picked = Vec::with_capacity(faces.len());
    for id in faces {
        let face = part_faces.iter().find(|f| f.id == *id).ok_or_else(|| {
            SolveError::NotSupported(format!(
                "Cylindrical fixture '{name}' is on face {}, which the part does not have. \
                 Pick its faces again.",
                id.0
            ))
        })?;
        picked.push(face);
    }
    let axis = coords::round_faces_axis(&picked, size)
        .map_err(|why| SolveError::NotSupported(format!("Cylindrical fixture '{name}': {why}")))?;
    Ok(CylAxis {
        origin: axis.origin.to_array(),
        direction: axis.direction.to_array(),
    })
}

/// The radial, round-the-axis and axial movements of a cylindrical fixture.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CylMovements {
    pub radial: Movement,
    pub tangential: Movement,
    pub axial: Movement,
}

/// Checks the given values are numbers.
fn given_value(m: Movement, name: &str) -> Result<Option<f64>, SolveError> {
    match m {
        Movement::Free => Ok(None),
        Movement::Fixed => Ok(Some(0.0)),
        Movement::Given { value } if value.is_finite() => Ok(Some(value)),
        Movement::Given { .. } => Err(SolveError::NotSupported(format!(
            "Cylindrical fixture '{name}': a given movement is not a number."
        ))),
    }
}

/// Adds the cylindrical fixture's conditions at `nodes` (see the module documentation).
pub(crate) fn add_cylindrical(
    cons: &mut Constraints,
    positions: &[Point],
    nodes: &[usize],
    axis: &CylAxis,
    m: CylMovements,
    name: &str,
    owner: usize,
) -> Result<(), SolveError> {
    let radial = given_value(m.radial, name)?;
    let turn_deg = given_value(m.tangential, name)?;
    let axial = given_value(m.axial, name)?;
    for &node in nodes {
        let p = *positions
            .get(node)
            .ok_or_else(|| SolveError::Numerical("bad cylindrical fixture node".into()))?;
        if let Some((rhat, r)) = axis.radial(p) {
            if let Some(g) = radial {
                cons.add(node, rhat, g, Some(owner))?;
            }
            if let Some(deg) = turn_deg {
                // Arc of the small-displacement rigid turn: θ r along t̂.
                cons.add(
                    node,
                    axis.tangential(rhat),
                    deg.to_radians() * r,
                    Some(owner),
                )?;
            }
        }
        if let Some(g) = axial {
            cons.add(node, axis.direction, g, Some(owner))?;
        }
    }
    Ok(())
}

impl CylAxis {
    /// A cylindrical fixture's reaction from its forces at points (mm, N): [Σ r̂·F (N),
    /// moment about the axis Σ (d × F)·â (N·mm), Σ â·F (N)].
    pub fn reaction(&self, forces: impl Iterator<Item = (Point, Point)>) -> [f64; 3] {
        let mut out = [0.0; 3];
        for (p, force) in forces {
            if let Some((rhat, dist)) = self.radial(p) {
                out[0] += dot3(rhat, force);
                out[1] += dist * dot3(self.tangential(rhat), force);
            }
            out[2] += dot3(self.direction, force);
        }
        out
    }
}

/// The reaction of fixture `owner` in its cylindrical directions: [Σ r̂·F (N), moment
/// about the axis Σ (d × F)·â (N·mm), Σ â·F (N)], from the constrained directions it owns
/// (as `solve::reactions` shares them out). `internal` holds K u (springs included).
pub(crate) fn cylindrical_reaction(
    frames: &[Option<NodeFrame>],
    internal: &[f64],
    f: &[f64],
    positions: &[Point],
    axis: &CylAxis,
    owner: usize,
) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (node, fr) in frames.iter().enumerate() {
        let Some(fr) = fr else { continue };
        let r: Point = std::array::from_fn(|k| internal[3 * node + k] - f[3 * node + k]);
        let mut force = [0.0; 3];
        for kk in fr.n_free..3 {
            if fr.owner[kk] == Some(owner) {
                let c = dot3(fr.t[kk], r);
                for i in 0..3 {
                    force[i] += c * fr.t[kk][i];
                }
            }
        }
        if force == [0.0; 3] {
            continue;
        }
        let p = positions[node];
        if let Some((rhat, dist)) = axis.radial(p) {
            out[0] += dot3(rhat, force);
            out[1] += dist * dot3(axis.tangential(rhat), force);
        }
        out[2] += dot3(axis.direction, force);
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn free() -> CylMovements {
        CylMovements {
            radial: Movement::Free,
            tangential: Movement::Free,
            axial: Movement::Free,
        }
    }

    /// The displacement the frame of `node` gives when every free unknown is zero:
    /// u = Σ g_k t_k over the constrained columns.
    fn held(c: Constraints, node: usize) -> (usize, Point) {
        let fr = c.into_frames()[node].clone().unwrap();
        let u = std::array::from_fn(|i| (fr.n_free..3).map(|k| fr.g[k] * fr.t[k][i]).sum());
        (fr.n_free, u)
    }

    /// An axis along (1, 1, 1)/√3 through (1, 0, 0): a node's conditions match the
    /// directions worked out by hand, in a skewed frame.
    #[test]
    fn skewed_axis_given_movements() {
        let s3 = 3.0_f64.sqrt();
        let axis = CylAxis {
            origin: [1.0, 0.0, 0.0],
            direction: [1.0 / s3, 1.0 / s3, 1.0 / s3],
        };
        // A point 2 mm from the axis, square to it: o + 2 r̂ with r̂ = (1, −1, 0)/√2.
        let s2 = 2.0_f64.sqrt();
        let rhat = [1.0 / s2, -1.0 / s2, 0.0];
        let p = [1.0 + 2.0 * rhat[0], 2.0 * rhat[1], 0.0];
        let m = CylMovements {
            radial: Movement::Given { value: 0.01 },
            tangential: Movement::Given { value: 0.5 },
            axial: Movement::Given { value: -0.02 },
        };
        let mut c = Constraints::new(1);
        add_cylindrical(&mut c, &[p], &[0], &axis, m, "Seat", 0).unwrap();
        let (n_free, u) = held(c, 0);
        assert_eq!(n_free, 0);
        let that = axis.tangential(rhat);
        let theta = 0.5_f64.to_radians();
        let want: Point = std::array::from_fn(|i| {
            0.01 * rhat[i] + theta * 2.0 * that[i] - 0.02 * axis.direction[i]
        });
        for i in 0..3 {
            assert!((u[i] - want[i]).abs() < 1e-15, "{u:?} vs {want:?}");
        }
        // t̂ is a unit vector square to â and r̂ (right-handed: â × r̂).
        assert!((dot3(that, that) - 1.0).abs() < 1e-15);
        assert!(dot3(that, rhat).abs() < 1e-15 && dot3(that, axis.direction).abs() < 1e-15);
    }

    /// The tangential condition is the linear rigid turn u = θ â × d: at (0, 5, 3) about
    /// global Z, 2° gives u = θ (−5, 0, 0).
    #[test]
    fn turn_is_the_linear_rigid_rotation() {
        let axis = CylAxis {
            origin: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
        };
        let m = CylMovements {
            tangential: Movement::Given { value: 2.0 },
            ..free()
        };
        let mut c = Constraints::new(1);
        add_cylindrical(&mut c, &[[0.0, 5.0, 3.0]], &[0], &axis, m, "Turn", 0).unwrap();
        let (n_free, u) = held(c, 0);
        assert_eq!(n_free, 2);
        let th = 2.0_f64.to_radians();
        assert!((u[0] + 5.0 * th).abs() < 1e-15 && u[1].abs() < 1e-15 && u[2].abs() < 1e-15);
    }

    #[test]
    fn free_holds_nothing_and_nan_is_refused() {
        let axis = CylAxis {
            origin: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
        };
        let mut c = Constraints::new(1);
        add_cylindrical(&mut c, &[[1.0, 0.0, 0.0]], &[0], &axis, free(), "F", 0).unwrap();
        assert!(c.into_frames()[0].is_none());
        let m = CylMovements {
            axial: Movement::Given { value: f64::NAN },
            ..free()
        };
        let mut c = Constraints::new(1);
        let e = add_cylindrical(&mut c, &[[1.0, 0.0, 0.0]], &[0], &axis, m, "F", 0).unwrap_err();
        assert!(e.to_string().contains("not a number"), "{e}");
    }

    #[test]
    fn local_vectors_turn_into_world() {
        let g = coords::axes_from_angles([0.0, 0.0, 90.0]);
        let f = Frame {
            x: g[0],
            y: g[1],
            z: g[2],
            ..Frame::GLOBAL
        };
        // Local x is world Y, local y is world −X.
        let w = to_world(&f, [3.0, 4.0, 5.0]);
        assert!((w[0] + 4.0).abs() < 1e-12 && (w[1] - 3.0).abs() < 1e-12);
        assert!((w[2] - 5.0).abs() < 1e-12);
        assert!(system_frame(&[], Some(CsId(3)), "Pull").is_err());
        assert_eq!(system_frame(&[], None, "Pull").unwrap(), Frame::GLOBAL);
    }
}
