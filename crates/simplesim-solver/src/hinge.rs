//! Hinge supports (3D only): round faces that may turn about their own axis.
//!
//! On every node of the hinge's cylinder faces the movement towards or away from the axis
//! (radial) and along the axis (axial) is held at zero; the movement round the axis
//! (tangential) stays free. Each node gets two constraints n · u = 0, with n the unit
//! radial direction (the node's offset from the axis, perpendicular to it) and the axis
//! direction, through the nodal coordinate transformation of `constraints` (Cook,
//! Malkus, Plesha & Witt, *Concepts and Applications of Finite Element Analysis*, 4th ed.,
//! sec. 9.4 — section number to be checked). This is the "fixed hinge" of commercial
//! solvers: the face keeps its shape and place across and along the axis but can turn.
//! The axis comes from the CAD face (`Face::axis`), not from the mesh, so it is exact.

use crate::SolveError;
use crate::constraints::Constraints;
use simplesim_core::run::Point;
use simplesim_core::{Face, FaceId, FaceKind};

/// Two directions count as the same when the sine of the angle between them is below
/// this; two axes count as one line when their offset is below this fraction of the part
/// size (CAD face axes of one hole agree to rounding).
const SAME_AXIS: f64 = 1e-6;

/// A hinge axis: a point on it and its unit direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HingeAxis {
    /// A point on the axis (mm).
    pub origin: Point,
    /// Unit direction.
    pub direction: Point,
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl HingeAxis {
    /// The part of `p − origin` perpendicular to the axis.
    fn radial(&self, p: Point) -> Point {
        let d = sub(p, self.origin);
        let a = dot(d, self.direction);
        std::array::from_fn(|k| d[k] - a * self.direction[k])
    }

    /// Whether `other` is the same line (within [`SAME_AXIS`] of `size`).
    fn same_line(&self, other: &HingeAxis, size: f64) -> bool {
        let c = dot(self.direction, other.direction);
        let sin2 = (1.0 - c * c).max(0.0);
        let off = self.radial(other.origin);
        sin2 <= SAME_AXIS * SAME_AXIS && dot(off, off).sqrt() <= SAME_AXIS * size.max(1.0)
    }
}

/// The one axis of a hinge's faces. Refuses a face that is not a cylinder (or has no
/// axis) and faces on different axes. `size` is the part size (mm), for the tolerance.
pub(crate) fn hinge_axis(
    name: &str,
    faces: &[FaceId],
    part_faces: &[Face],
    size: f64,
) -> Result<HingeAxis, SolveError> {
    let not_round = || {
        SolveError::NotSupported(format!(
            "A hinge needs round faces (cylinders). '{name}' has a face that is not round."
        ))
    };
    let mut found: Option<HingeAxis> = None;
    for id in faces {
        let face = part_faces
            .iter()
            .find(|f| f.id == *id)
            .ok_or_else(not_round)?;
        if face.kind != FaceKind::Cylinder {
            return Err(not_round());
        }
        let axis = face.axis.as_ref().ok_or_else(not_round)?;
        let d = [axis.direction.x, axis.direction.y, axis.direction.z];
        let len = dot(d, d).sqrt();
        if !(len > 0.0 && len.is_finite()) {
            return Err(not_round());
        }
        let this = HingeAxis {
            origin: [axis.origin.x, axis.origin.y, axis.origin.z],
            direction: d.map(|v| v / len),
        };
        match &found {
            None => found = Some(this),
            Some(first) if first.same_line(&this, size) => {}
            Some(_) => {
                return Err(SolveError::NotSupported(format!(
                    "The round faces of hinge '{name}' are not on one axis. Use one hinge \
                     for each axis."
                )));
            }
        }
    }
    found.ok_or_else(not_round)
}

/// Adds the hinge constraints (radial and axial movement zero) at `nodes`.
pub(crate) fn add_hinge(
    cons: &mut Constraints,
    positions: &[Point],
    nodes: &[usize],
    axis: &HingeAxis,
    owner: usize,
) -> Result<(), SolveError> {
    for &node in nodes {
        let p = positions
            .get(node)
            .ok_or_else(|| SolveError::Numerical("bad hinge node".into()))?;
        let r = axis.radial(*p);
        let len = dot(r, r).sqrt();
        if len > 0.0 && len.is_finite() {
            cons.add(node, r.map(|v| v / len), 0.0, Some(owner))?;
        }
        cons.add(node, axis.direction, 0.0, Some(owner))?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use simplesim_core::{Axis, Vec3};

    fn face(id: u32, kind: FaceKind, origin: [f64; 3], dir: [f64; 3]) -> Face {
        Face {
            id: FaceId(id),
            kind,
            area: 1.0,
            centroid: Vec3::default(),
            normal: None,
            axis: Some(Axis {
                origin: Vec3::new(origin[0], origin[1], origin[2]),
                direction: Vec3::new(dir[0], dir[1], dir[2]),
            }),
            radius: Some(1.0),
            fingerprint: String::new(),
        }
    }

    #[test]
    fn axes_are_checked() {
        let faces = [
            face(1, FaceKind::Cylinder, [0.0, 0.0, 0.0], [0.0, 0.0, 2.0]),
            face(2, FaceKind::Cylinder, [0.0, 0.0, 50.0], [0.0, 0.0, -1.0]),
            face(3, FaceKind::Cylinder, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            face(4, FaceKind::Plane, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ];
        // Two halves of one hole (one axis given the other way round): accepted.
        let a = hinge_axis("Pin", &[FaceId(1), FaceId(2)], &faces, 100.0).unwrap();
        assert_eq!(a.direction, [0.0, 0.0, 1.0]);
        let e = hinge_axis("Pin", &[FaceId(1), FaceId(3)], &faces, 100.0).unwrap_err();
        assert!(e.to_string().contains("not on one axis"), "{e}");
        let e = hinge_axis("Pin", &[FaceId(4)], &faces, 100.0).unwrap_err();
        assert!(
            e.to_string()
                .starts_with("A hinge needs round faces (cylinders).")
        );
        // A face the part does not have.
        assert!(hinge_axis("Pin", &[FaceId(9)], &faces, 100.0).is_err());
    }

    /// A node at (3, 4, 7) on a Z hinge: held along (0.6, 0.8, 0) and Z, free along
    /// (−0.8, 0.6, 0).
    #[test]
    fn radial_and_axial_are_held() {
        let axis = HingeAxis {
            origin: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
        };
        let mut c = Constraints::new(1);
        add_hinge(&mut c, &[[3.0, 4.0, 7.0]], &[0], &axis, 0).unwrap();
        let fr = c.into_frames()[0].clone().unwrap();
        assert_eq!(fr.n_free, 1);
        let t = fr.t[0];
        assert!((t[0].abs() - 0.8).abs() < 1e-12 && (t[1].abs() - 0.6).abs() < 1e-12);
        assert!(t[2].abs() < 1e-12);
    }
}
