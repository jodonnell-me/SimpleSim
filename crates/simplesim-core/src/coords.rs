//! Local coordinate systems (file format 7) and the geometry helpers that turn picks
//! into axes: the frame of a coordinate system from how it was made, the axis of a
//! round face or edge, and the spin axis of a centrifugal load.
//!
//! A [`CoordinateSystem`] stores both how it was made ([`CsDefinition`]) and the
//! resolved [`Frame`] (origin and three unit axes in global coordinates), so the solver
//! and the results need no geometry. The commands work the frame out with [`resolve`].
//!
//! Conventions (all lengths mm, Z-up world):
//! - A frame's axes are unit vectors, at right angles and right-handed (x × y = z).
//! - Local coordinates of a point p: (p − origin)·x, (p − origin)·y, (p − origin)·z.
//! - Cylindrical form about the frame's Z axis: radial = the unit vector from the axis
//!   to the point (square to Z), axial = z, hoop = axial × radial (counter-clockwise
//!   seen from +Z, the usual right-handed θ direction).
//! - Typed angles (a, b, c) in degrees turn the global axes about global X by a, then
//!   about global Y by b, then about global Z by c: R = Rz(c)·Ry(b)·Rx(a), and the
//!   columns of R are the local x, y and z axes. The single-axis matrices are the
//!   standard right-handed rotations, e.g. Rz(c) = [[cos c, −sin c, 0], [sin c, cos c,
//!   0], [0, 0, 1]] (Craig, *Introduction to Robotics*, 3rd ed., §2.8, "X-Y-Z fixed
//!   angles"; reference to be checked). The tests check the known answers: (0, 0, 90)
//!   turns x onto global Y; (90, 0, 0) turns y onto global Z.

use crate::expr::Vars;
use crate::geom::{Axis, Vec3};
use crate::ids::{CsId, FaceId, PartEdgeId, PartId};
use crate::model::{Face, FaceKind, PartAxis, PartEdge, Project, SpinAxis};
use serde::{Deserialize, Serialize};

/// Two directions count as the same when the sine of the angle between them is below
/// this; two axes count as one line when their offset is below this fraction of the part
/// size. The same value as the hinge's check in the solver (CAD face axes of one hole
/// agree to rounding).
pub const SAME_AXIS: f64 = 1e-6;

/// How far a stored frame's axes may be from unit length, square and right-handed.
pub const FRAME_TOLERANCE: f64 = 1e-6;

/// An origin and three unit axes (global coordinates, mm), at right angles and
/// right-handed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// Origin (mm).
    pub origin: Vec3,
    /// Local x axis (unit).
    pub x: Vec3,
    /// Local y axis (unit).
    pub y: Vec3,
    /// Local z axis (unit).
    pub z: Vec3,
}

impl Default for Frame {
    /// The global axes at the global origin.
    fn default() -> Self {
        Self::GLOBAL
    }
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn scale(a: Vec3, s: f64) -> Vec3 {
    Vec3::new(a.x * s, a.y * s, a.z * s)
}

impl Frame {
    /// The global axes at the global origin.
    pub const GLOBAL: Frame = Frame {
        origin: Vec3::new(0.0, 0.0, 0.0),
        x: Vec3::new(1.0, 0.0, 0.0),
        y: Vec3::new(0.0, 1.0, 0.0),
        z: Vec3::new(0.0, 0.0, 1.0),
    };

    /// A frame with its x axis along `x_dir` and its y axis in the plane of `x_dir`
    /// and `xy_dir`, on the side of `xy_dir` (Gram–Schmidt). Refused in plain English
    /// when a direction is zero or the two are parallel.
    pub fn from_directions(origin: Vec3, x_dir: Vec3, xy_dir: Vec3) -> Result<Frame, String> {
        let x = x_dir.normalized().ok_or_else(|| {
            "The X direction has no length: the point on X must differ from the origin.".to_string()
        })?;
        let xy = xy_dir
            .normalized()
            .ok_or_else(|| "The point in the XY plane must differ from the origin.".to_string())?;
        let z = x.cross(xy);
        if z.length() <= SAME_AXIS {
            return Err(
                "The three points are on one line, so they do not set a plane. Pick a point \
                 in the XY plane that is off the X axis."
                    .into(),
            );
        }
        let z = z
            .normalized()
            .ok_or("The three points do not set a plane.")?;
        let y = z.cross(x);
        Ok(Frame { origin, x, y, z })
    }

    /// Local coordinates (mm) of the global point `p`.
    pub fn to_local(&self, p: Vec3) -> Vec3 {
        let d = p.minus(self.origin);
        Vec3::new(d.dot(self.x), d.dot(self.y), d.dot(self.z))
    }

    /// The global point (mm) at local coordinates `local`.
    pub fn to_global(&self, local: Vec3) -> Vec3 {
        add(self.origin, self.vector_to_global(local))
    }

    /// A vector given in local components, in global components.
    pub fn vector_to_global(&self, v: Vec3) -> Vec3 {
        add(
            add(scale(self.x, v.x), scale(self.y, v.y)),
            scale(self.z, v.z),
        )
    }

    /// A global vector in local components.
    pub fn vector_to_local(&self, v: Vec3) -> Vec3 {
        Vec3::new(v.dot(self.x), v.dot(self.y), v.dot(self.z))
    }

    /// The equation variables of the global point `p`: its local x, y, z and r (the
    /// distance from the local Z axis).
    pub fn vars_at(&self, p: Vec3) -> Vars {
        let l = self.to_local(p);
        Vars::at(l.x, l.y, l.z)
    }

    /// The cylindrical directions (radial, hoop, axial) at the global point `p`, about
    /// the frame's Z axis (see the module documentation). `None` on the axis itself,
    /// where radial and hoop have no direction.
    pub fn cylindrical_at(&self, p: Vec3) -> Option<[Vec3; 3]> {
        let d = p.minus(self.origin);
        let off = d.minus(scale(self.z, d.dot(self.z)));
        let radial = off.normalized()?;
        let hoop = self.z.cross(radial);
        Some([radial, hoop, self.z])
    }

    /// The Z axis of the frame as a line.
    pub fn z_axis(&self) -> Axis {
        Axis {
            origin: self.origin,
            direction: self.z,
        }
    }

    /// Plain-English problems with the axes: not unit, not square, not right-handed, or
    /// not finite numbers. Empty when the frame is fine.
    pub fn problems(&self) -> Vec<String> {
        let all = [self.origin, self.x, self.y, self.z];
        if all
            .iter()
            .any(|v| v.to_array().iter().any(|c| !c.is_finite()))
        {
            return vec!["its origin and axes must be numbers".into()];
        }
        let mut out = Vec::new();
        let unit = |v: Vec3| (v.length() - 1.0).abs() <= FRAME_TOLERANCE;
        if !unit(self.x) || !unit(self.y) || !unit(self.z) {
            out.push("its axes must each be 1 long".into());
            return out;
        }
        if self.x.dot(self.y).abs() > FRAME_TOLERANCE
            || self.y.dot(self.z).abs() > FRAME_TOLERANCE
            || self.z.dot(self.x).abs() > FRAME_TOLERANCE
        {
            out.push("its axes must be at right angles".into());
        } else if self.x.cross(self.y).minus(self.z).length() > FRAME_TOLERANCE {
            out.push("its axes must be right-handed (X × Y = Z)".into());
        }
        out
    }
}

/// How a local coordinate system was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CsDefinition {
    /// Three points: the origin, a point on the X axis and a point in the XY plane (on
    /// the +Y side) (mm, global).
    ThreePoints {
        /// Origin (mm).
        origin: Vec3,
        /// A point on the +X axis (mm).
        x_point: Vec3,
        /// A point in the XY plane on the +Y side (mm).
        xy_point: Vec3,
    },
    /// A face and a CAD edge of a 3D part. Z is the normal of a flat face, or the axis
    /// of a round face (cylinder or cone). X runs along the edge (from its start to its
    /// end, or from its start to its middle for a closed edge), made square to Z.
    /// Origin: the edge's start for a flat face; the point of the round face's axis
    /// nearest to the edge's start for a round face (so `r` measures from that axis).
    FaceEdge {
        /// The part.
        part: PartId,
        /// The face.
        face: FaceId,
        /// The CAD edge.
        edge: PartEdgeId,
    },
    /// A typed origin and three angles (see the module documentation for the order).
    Typed {
        /// Origin (mm).
        origin: Vec3,
        /// Turns about global X, then Y, then Z (degrees).
        angles_deg: [f64; 3],
    },
}

/// A local coordinate system: a user's own X, Y, Z axes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoordinateSystem {
    /// Id.
    pub id: CsId,
    /// Name.
    pub name: String,
    /// How it was made.
    pub definition: CsDefinition,
    /// The resolved origin and axes (global), worked out by [`resolve`].
    pub frame: Frame,
}

/// The axes R = Rz(c)·Ry(b)·Rx(a) of typed angles (a, b, c) in degrees, as the columns
/// (local x, y, z). See the module documentation.
pub fn axes_from_angles(angles_deg: [f64; 3]) -> [Vec3; 3] {
    let [a, b, c] = angles_deg.map(f64::to_radians);
    let (sa, ca) = a.sin_cos();
    let (sb, cb) = b.sin_cos();
    let (sc, cc) = c.sin_cos();
    // Rz(c)·Ry(b)·Rx(a), multiplied out.
    let r = [
        [cc * cb, cc * sb * sa - sc * ca, cc * sb * ca + sc * sa],
        [sc * cb, sc * sb * sa + cc * ca, sc * sb * ca - cc * sa],
        [-sb, cb * sa, cb * ca],
    ];
    let col = |j: usize| Vec3::new(r[0][j], r[1][j], r[2][j]);
    [col(0), col(1), col(2)]
}

/// Works out the frame of a coordinate system from its definition. Refused in plain
/// English for points on one line, a face that is neither flat nor round, an edge along
/// the face's normal or axis, or a face or edge the part does not have.
pub fn resolve(project: &Project, def: &CsDefinition) -> Result<Frame, String> {
    match def {
        CsDefinition::ThreePoints {
            origin,
            x_point,
            xy_point,
        } => Frame::from_directions(*origin, x_point.minus(*origin), xy_point.minus(*origin)),
        CsDefinition::Typed { origin, angles_deg } => {
            if angles_deg.iter().any(|a| !a.is_finite())
                || origin.to_array().iter().any(|c| !c.is_finite())
            {
                return Err("The origin and the three angles must be numbers.".into());
            }
            let [x, y, z] = axes_from_angles(*angles_deg);
            Ok(Frame {
                origin: *origin,
                x,
                y,
                z,
            })
        }
        CsDefinition::FaceEdge { part, face, edge } => {
            let p = project
                .part(*part)
                .ok_or_else(|| format!("There is no part with id {part}."))?;
            let f = p
                .faces
                .iter()
                .find(|f| f.id == *face)
                .ok_or_else(|| format!("Part '{}' has no face {}.", p.name, face.0))?;
            let e = p
                .edge(*edge)
                .ok_or_else(|| format!("Part '{}' has no edge {}.", p.name, edge.0))?;
            face_edge_frame(f, e)
        }
    }
}

/// The frame of [`CsDefinition::FaceEdge`] for face `f` and edge `e`.
pub fn face_edge_frame(f: &Face, e: &PartEdge) -> Result<Frame, String> {
    let (z, origin) = match f.kind {
        FaceKind::Plane => {
            let n = f
                .normal
                .and_then(Vec3::normalized)
                .ok_or("The flat face has no known normal.")?;
            (n, e.start)
        }
        FaceKind::Cylinder | FaceKind::Cone => {
            let axis = face_axis(f)?;
            let d = e.start.minus(axis.origin);
            let on_axis = add(axis.origin, scale(axis.direction, d.dot(axis.direction)));
            (axis.direction, on_axis)
        }
        _ => {
            return Err(
                "Pick a flat face (its normal is Z) or a round face (its axis is Z).".into(),
            );
        }
    };
    let mut along = e.end.minus(e.start);
    if along.length() <= SAME_AXIS * e.length.max(1.0) {
        along = e.midpoint.minus(e.start);
    }
    let x = along.minus(scale(z, along.dot(z)));
    if x.length() <= SAME_AXIS * along.length().max(1e-12) || x.normalized().is_none() {
        return Err(
            "The edge runs along the face's normal or axis, so it cannot set X. Pick an edge \
             that runs across it."
                .into(),
        );
    }
    let x = x.normalized().ok_or("The edge cannot set X.")?;
    let y = z.cross(x);
    Ok(Frame { origin, x, y, z })
}

/// The frame a load, fixture or result refers to: the global axes for `None`, the
/// coordinate system's frame otherwise (`None` when it does not exist).
pub fn frame_of(project: &Project, system: Option<CsId>) -> Option<Frame> {
    match system {
        None => Some(Frame::GLOBAL),
        Some(id) => project.coordinate_system(id).map(|c| c.frame),
    }
}

/// The axis of a round face (cylinder or cone), with a unit direction.
pub fn face_axis(f: &Face) -> Result<Axis, String> {
    let not_round = || "Pick a round face (a cylinder or cone).".to_string();
    if !matches!(f.kind, FaceKind::Cylinder | FaceKind::Cone) {
        return Err(not_round());
    }
    let axis = f.axis.ok_or_else(not_round)?;
    let direction = axis.direction.normalized().ok_or_else(not_round)?;
    Ok(Axis {
        origin: axis.origin,
        direction,
    })
}

/// The axis of a round CAD edge (an arc or a full circle), through its centre square to
/// its plane, with a unit direction. Uses the circle the CAD reader stored
/// ([`PartEdge::circle`]); an edge from an older file without it falls back on the
/// circle through its start, middle and end (only possible for an arc that is not a
/// full circle).
pub fn edge_axis(e: &PartEdge) -> Result<Axis, String> {
    if let Some(c) = &e.circle
        && let Some(direction) = c.normal.normalized()
    {
        return Ok(Axis {
            origin: c.centre,
            direction,
        });
    }
    if e.kind != crate::model::EdgeKind::Arc {
        return Err("Pick a round edge (an arc or a circle).".into());
    }
    circle_through(e.start, e.midpoint, e.end).ok_or_else(|| {
        "The centre of this round edge is not known (the part was read by an older \
         SimpleSim). Replace the part's CAD file to read it again, or pick a round face."
            .to_string()
    })
}

/// The axis of the circle through three points (centre, unit normal a→b→c), or `None`
/// when they are (nearly) on one line or two are the same.
///
/// Circumcentre in 3D: with u = b − a, v = c − a, w = u × v,
/// centre = a + (|u|² (v × w) + |v|² (w × u)) / (2 |w|²)
/// (Wikipedia, "Circumcircle", section "Higher dimensions"; formula to be checked — the
/// test checks it on a known circle).
pub fn circle_through(a: Vec3, b: Vec3, c: Vec3) -> Option<Axis> {
    let u = b.minus(a);
    let v = c.minus(a);
    let w = u.cross(v);
    let w2 = w.dot(w);
    let size = u.length().max(v.length());
    let area = w2.sqrt();
    if area.is_nan() || area <= SAME_AXIS * size * size {
        return None;
    }
    let num = add(scale(v.cross(w), u.dot(u)), scale(w.cross(u), v.dot(v)));
    let centre = add(a, scale(num, 1.0 / (2.0 * w2)));
    Some(Axis {
        origin: centre,
        direction: w.normalized()?,
    })
}

/// The one axis shared by round faces `faces` (cylinders, as for the hinge and the
/// cylindrical fixture), with a unit direction. `size` is the part size (mm), for the
/// [`SAME_AXIS`] tolerance. Refused in plain English for no faces, a face that is not
/// a cylinder, or faces on different axes.
pub fn round_faces_axis(faces: &[&Face], size: f64) -> Result<Axis, String> {
    let mut found: Option<Axis> = None;
    for f in faces {
        if f.kind != FaceKind::Cylinder {
            return Err("It needs round faces (cylinders); a picked face is not round.".into());
        }
        let this = face_axis(f)?;
        match &found {
            None => found = Some(this),
            Some(first) if same_line(first, &this, size) => {}
            Some(_) => {
                return Err("Its round faces are not on one axis. Use one for each axis.".into());
            }
        }
    }
    found.ok_or_else(|| "It needs round faces (cylinders); none is picked.".to_string())
}

/// True when two lines with unit directions are the same line (either direction),
/// within [`SAME_AXIS`] (offset as a fraction of `size`).
pub fn same_line(a: &Axis, b: &Axis, size: f64) -> bool {
    let c = a.direction.dot(b.direction);
    let sin2 = (1.0 - c * c).max(0.0);
    let d = b.origin.minus(a.origin);
    let off = d.minus(scale(a.direction, d.dot(a.direction)));
    sin2 <= SAME_AXIS * SAME_AXIS && off.length() <= SAME_AXIS * size.max(1.0)
}

/// The axis a centrifugal load spins about, with a unit direction: the axis of a round
/// face or edge, a global axis through the origin, the Z axis of a coordinate system,
/// or a typed line.
pub fn spin_axis(project: &Project, axis: &SpinAxis) -> Result<Axis, String> {
    match axis {
        SpinAxis::Face { part, face } => {
            let p = project
                .part(*part)
                .ok_or_else(|| format!("There is no part with id {part}."))?;
            let f = p
                .faces
                .iter()
                .find(|f| f.id == *face)
                .ok_or_else(|| format!("Part '{}' has no face {}.", p.name, face.0))?;
            face_axis(f)
        }
        SpinAxis::Edge { part, edge } => {
            let p = project
                .part(*part)
                .ok_or_else(|| format!("There is no part with id {part}."))?;
            let e = p
                .edge(*edge)
                .ok_or_else(|| format!("Part '{}' has no edge {}.", p.name, edge.0))?;
            edge_axis(e)
        }
        SpinAxis::Global { axis } => Ok(Axis {
            origin: Vec3::new(0.0, 0.0, 0.0),
            direction: axis.unit(),
        }),
        SpinAxis::System { system } => project
            .coordinate_system(*system)
            .map(|c| c.frame.z_axis())
            .ok_or_else(|| format!("There is no coordinate system with id {system}.")),
        SpinAxis::Line { axis } => {
            let direction = axis
                .direction
                .normalized()
                .ok_or("The spin axis needs a direction (it is zero).")?;
            if axis.origin.to_array().iter().any(|c| !c.is_finite()) {
                return Err("The spin axis point must be numbers.".into());
            }
            Ok(Axis {
                origin: axis.origin,
                direction,
            })
        }
    }
}

/// Plain-English name of a global axis choice, e.g. "global Z".
pub fn global_axis_label(axis: PartAxis) -> String {
    format!("global {}", axis.label())
}

/// Angular speed (rad/s) of a speed in revolutions per minute: ω = rpm · 2π / 60.
pub fn rpm_to_rad_per_s(rpm: f64) -> f64 {
    rpm * std::f64::consts::TAU / 60.0
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.minus(b).length() < 1e-12
    }

    #[test]
    fn typed_angles_turn_the_axes_as_documented() {
        let [x, y, z] = axes_from_angles([0.0, 0.0, 90.0]);
        assert!(close(x, Vec3::new(0.0, 1.0, 0.0)));
        assert!(close(y, Vec3::new(-1.0, 0.0, 0.0)));
        assert!(close(z, Vec3::new(0.0, 0.0, 1.0)));
        let [x, y, z] = axes_from_angles([90.0, 0.0, 0.0]);
        assert!(close(x, Vec3::new(1.0, 0.0, 0.0)));
        assert!(close(y, Vec3::new(0.0, 0.0, 1.0)));
        assert!(close(z, Vec3::new(0.0, -1.0, 0.0)));
        let [x, _, z] = axes_from_angles([0.0, 90.0, 0.0]);
        assert!(close(x, Vec3::new(0.0, 0.0, -1.0)));
        assert!(close(z, Vec3::new(1.0, 0.0, 0.0)));
        // X first, then Z: (90, 0, 90) puts y on global Z and x on global Y.
        let [x, y, _] = axes_from_angles([90.0, 0.0, 90.0]);
        assert!(close(x, Vec3::new(0.0, 1.0, 0.0)));
        assert!(close(y, Vec3::new(0.0, 0.0, 1.0)));
        // Any angles give a proper frame.
        let [x, y, z] = axes_from_angles([17.0, -33.0, 128.0]);
        let f = Frame {
            origin: Vec3::default(),
            x,
            y,
            z,
        };
        assert!(f.problems().is_empty());
    }

    #[test]
    fn three_points_make_a_right_handed_frame() {
        let f = Frame::from_directions(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(5.0, 3.0, 0.0),
        )
        .unwrap();
        assert!(close(f.x, Vec3::new(1.0, 0.0, 0.0)));
        assert!(close(f.y, Vec3::new(0.0, 1.0, 0.0)));
        assert!(close(f.z, Vec3::new(0.0, 0.0, 1.0)));
        assert!(f.problems().is_empty());
        let p = Vec3::new(4.0, -1.0, 7.0);
        assert!(close(f.to_global(f.to_local(p)), p));
        assert!(close(f.to_local(p), Vec3::new(3.0, -3.0, 4.0)));
        let v = f.vars_at(Vec3::new(4.0, 6.0, 3.0));
        assert_eq!((v.x, v.y, v.z, v.r), (3.0, 4.0, 0.0, 5.0));
        let e = Frame::from_directions(
            Vec3::default(),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(2.0, 2.0, 2.0),
        )
        .unwrap_err();
        assert!(e.contains("on one line"), "{e}");
        assert!(
            Frame::from_directions(Vec3::default(), Vec3::default(), Vec3::new(0.0, 1.0, 0.0))
                .unwrap_err()
                .contains("no length")
        );
    }

    #[test]
    fn cylindrical_directions_about_z() {
        let f = Frame::GLOBAL;
        let [r, h, a] = f.cylindrical_at(Vec3::new(0.0, 5.0, 2.0)).unwrap();
        assert!(close(r, Vec3::new(0.0, 1.0, 0.0)));
        assert!(close(h, Vec3::new(-1.0, 0.0, 0.0)));
        assert!(close(a, Vec3::new(0.0, 0.0, 1.0)));
        assert!(f.cylindrical_at(Vec3::new(0.0, 0.0, 9.0)).is_none());
    }

    #[test]
    fn frame_problems_are_plain() {
        let mut f = Frame::GLOBAL;
        f.z = Vec3::new(0.0, 0.0, -1.0);
        assert_eq!(f.problems(), ["its axes must be right-handed (X × Y = Z)"]);
        f.z = Vec3::new(0.0, 0.0, 2.0);
        assert_eq!(f.problems(), ["its axes must each be 1 long"]);
        f.z = Vec3::new(0.0, 0.6, 0.8);
        assert_eq!(f.problems(), ["its axes must be at right angles"]);
    }

    #[test]
    fn circle_through_three_points_of_a_known_circle() {
        // Circle of radius 5 about (1, 2, 3) in a plane square to (0, 0, 1).
        let c = Vec3::new(1.0, 2.0, 3.0);
        let at = |t: f64| Vec3::new(1.0 + 5.0 * t.cos(), 2.0 + 5.0 * t.sin(), 3.0);
        let ax = circle_through(at(0.1), at(1.2), at(2.9)).unwrap();
        assert!(ax.origin.minus(c).length() < 1e-12);
        assert!(close(ax.direction, Vec3::new(0.0, 0.0, 1.0)));
        assert!(circle_through(at(0.0), at(0.0), at(1.0)).is_none());
        assert!(
            circle_through(
                Vec3::default(),
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(2.0, 2.0, 0.0)
            )
            .is_none()
        );
    }

    #[test]
    fn rpm_in_rad_per_s() {
        assert!((rpm_to_rad_per_s(60.0) - std::f64::consts::TAU).abs() < 1e-15);
        assert!((rpm_to_rad_per_s(3000.0) - 314.159_265_358_979_3).abs() < 1e-9);
    }
}
