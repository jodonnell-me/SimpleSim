//! Where a part stands: a rigid motion (turn, then move) from its place in the CAD file to
//! its place in the project (file format version 10, `docs/DATA_MODEL.md`, "Assemblies").
//!
//! ```text
//! x_world = R · x_file + offset,   R = Rz(c) · Ry(b) · Rx(a)
//! ```
//!
//! with the typed angles (a, b, c) in degrees: turns about the global X, then Y, then Z axis
//! through the origin, the same order as a typed coordinate system ([`crate::coords`]).
//! Everything the project stores about a part ([`crate::Part::faces`], `edges`) is in world
//! position; the embedded CAD file never changes, and [`crate::Part::file_geometry`] keeps
//! the facts as they are in the file, so moving a part many times adds no rounding.
//!
//! The sine and cosine of a whole number of quarter turns are exact here, so a part turned
//! by 90 degrees keeps faces that are exactly flat along an axis.

use crate::coords::Frame;
use crate::geom::{Axis, Vec3};
use crate::model::{EdgeCircle, Face, PartEdge};
use crate::run::DisplayMesh;
use serde::{Deserialize, Serialize};

/// A rigid motion: a turn about the origin, then a move.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Placement {
    /// The move, after the turn (mm).
    pub offset: Vec3,
    /// Turns about global X, then Y, then Z (degrees).
    pub angles_deg: [f64; 3],
}

/// Sine and cosine of an angle in degrees, exact for whole quarter turns.
fn sin_cos_deg(a: f64) -> (f64, f64) {
    let quarter = a / 90.0;
    if quarter == quarter.round() {
        return match quarter.rem_euclid(4.0) as i32 {
            0 => (0.0, 1.0),
            1 => (1.0, 0.0),
            2 => (0.0, -1.0),
            _ => (-1.0, 0.0),
        };
    }
    a.to_radians().sin_cos()
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn mul(r: &[[f64; 3]; 3], v: Vec3) -> Vec3 {
    let v = v.to_array();
    let row = |i: usize| r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2];
    Vec3::new(row(0), row(1), row(2))
}

fn mat_mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

/// The matrix whose columns are the given directions.
fn columns(x: Vec3, y: Vec3, z: Vec3) -> [[f64; 3]; 3] {
    let (x, y, z) = (x.to_array(), y.to_array(), z.to_array());
    std::array::from_fn(|i| [x[i], y[i], z[i]])
}

impl Placement {
    /// A move without a turn.
    pub fn moved(offset: Vec3) -> Self {
        Self {
            offset,
            angles_deg: [0.0; 3],
        }
    }

    /// True when the part stays where it is in the CAD file.
    pub fn is_identity(&self) -> bool {
        self.offset.to_array() == [0.0; 3] && self.rotation() == Self::default().rotation()
    }

    /// Why the values cannot be used, in plain English.
    pub fn problem(&self) -> Option<String> {
        let all = self.offset.to_array().into_iter().chain(self.angles_deg);
        (!all.into_iter().all(f64::is_finite))
            .then(|| "The move and the angles must be numbers.".to_string())
    }

    /// The turn as a matrix R (rows).
    pub fn rotation(&self) -> [[f64; 3]; 3] {
        let [a, b, c] = self.angles_deg;
        let ((sa, ca), (sb, cb), (sc, cc)) = (sin_cos_deg(a), sin_cos_deg(b), sin_cos_deg(c));
        // Rz(c)·Ry(b)·Rx(a), multiplied out (as `coords::axes_from_angles`).
        [
            [cc * cb, cc * sb * sa - sc * ca, cc * sb * ca + sc * sa],
            [sc * cb, sc * sb * sa + cc * ca, sc * sb * ca - cc * sa],
            [-sb, cb * sa, cb * ca],
        ]
    }

    /// The motion with turn matrix `r` (a proper rotation) and move `offset`.
    ///
    /// The angles follow from the matrix written out in [`Self::rotation`]: b from
    /// r₃₁ = −sin b, then a = atan2(r₃₂, r₃₃) and c = atan2(r₂₁, r₁₁). When cos b = 0 only
    /// a ∓ c is known; c is set to 0 (derived here from that matrix; the tests turn back
    /// and forth). Angles within 1e-9 degrees of a whole number are that number.
    pub fn from_rotation(r: &[[f64; 3]; 3], offset: Vec3) -> Self {
        let cos_b = r[0][0].hypot(r[1][0]);
        let b = (-r[2][0]).atan2(cos_b);
        let (a, c) = if cos_b > 1e-9 {
            (r[2][1].atan2(r[2][2]), r[1][0].atan2(r[0][0]))
        } else {
            // c = 0: the middle column is (sin b · sin a, cos a, 0).
            ((r[0][1] * b.signum()).atan2(r[1][1]), 0.0)
        };
        let clean = |x: f64| {
            let d = x.to_degrees();
            let whole = d.round();
            // `+ 0.0` turns -0 into 0.
            (if (d - whole).abs() < 1e-9 { whole } else { d }) + 0.0
        };
        Self {
            offset,
            angles_deg: [clean(a), clean(b), clean(c)],
        }
    }

    /// The place of a point.
    pub fn point(&self, p: Vec3) -> Vec3 {
        add(mul(&self.rotation(), p), self.offset)
    }

    /// The way a direction points after the turn.
    pub fn direction(&self, d: Vec3) -> Vec3 {
        mul(&self.rotation(), d)
    }

    /// This motion followed by `next`, as one motion.
    pub fn then(&self, next: &Self) -> Self {
        let r = mat_mul(&next.rotation(), &self.rotation());
        Self::from_rotation(&r, next.point(self.offset))
    }

    /// The motion back.
    pub fn inverse(&self) -> Self {
        let r = self.rotation();
        let t: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| r[j][i]));
        let o = mul(&t, self.offset);
        Self::from_rotation(&t, Vec3::new(-o.x, -o.y, -o.z))
    }

    /// Turns by `angles_deg` (about X, then Y, then Z) about `centre`, then moves by
    /// `offset`: for an editor that turns a part about its own middle.
    pub fn about(centre: Vec3, angles_deg: [f64; 3], offset: Vec3) -> Self {
        let turn = Self {
            offset: Vec3::default(),
            angles_deg,
        };
        let c = turn.point(centre);
        Self {
            offset: add(centre.minus(c), offset),
            angles_deg,
        }
    }

    /// The turn as (unit axis, angle in radians, 0 to π), `None` when there is no turn.
    ///
    /// From the matrix: cos θ = (tr R − 1) / 2 and 2 sin θ · u = (r₃₂ − r₂₃, r₁₃ − r₃₁,
    /// r₂₁ − r₁₂) (Wikipedia, "Rotation matrix", section "Conversion from rotation matrix to
    /// axis–angle"; to be checked: the test rebuilds the matrix). Near θ = π the axis comes
    /// from the largest column of R + I instead, which is parallel to it.
    pub fn axis_angle(&self) -> Option<(Vec3, f64)> {
        let r = self.rotation();
        let v = Vec3::new(r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]);
        let (sin2, cos2) = (v.length(), r[0][0] + r[1][1] + r[2][2] - 1.0);
        if sin2 == 0.0 && cos2 > 0.0 {
            return None;
        }
        let angle = sin2.atan2(cos2);
        if cos2 > -1.9 {
            return v.normalized().map(|u| (u, angle));
        }
        let column = |j: usize| {
            let e = |i: usize| r[i][j] + if i == j { 1.0 } else { 0.0 };
            Vec3::new(e(0), e(1), e(2))
        };
        let best = (0..3)
            .map(column)
            .max_by(|a, b| a.length().total_cmp(&b.length()))?;
        let u = best.normalized()?;
        let u = if u.dot(v) < 0.0 {
            Vec3::new(-u.x, -u.y, -u.z)
        } else {
            u
        };
        Some((u, angle))
    }

    /// The motion that puts flat face `moving` against flat face `fixed` (both as they are
    /// now): the outward normals point against each other and the faces' centres meet. With
    /// `same_way` the normals point the same way instead (the faces are flush). `gap` keeps
    /// the moved face that far in front of the fixed one (mm; 0 = touching).
    ///
    /// The turn is the smallest one that does it, about the two normals' common
    /// perpendicular; for faces that must turn right round, about a direction square to the
    /// normal chosen along the global axis least along it. Apply it after the part's own
    /// placement: `part.placement.then(&motion)`.
    pub fn face_to_face(
        moving: &Face,
        fixed: &Face,
        same_way: bool,
        gap: f64,
    ) -> Result<Self, String> {
        let normal = |f: &Face| {
            (f.kind == crate::model::FaceKind::Plane)
                .then_some(f.normal)
                .flatten()
                .and_then(Vec3::normalized)
                .ok_or("Pick two flat faces.")
        };
        let from = normal(moving)?;
        let out = normal(fixed)?;
        if !gap.is_finite() {
            return Err("The gap must be a number.".into());
        }
        let s = if same_way { 1.0 } else { -1.0 };
        let to = Vec3::new(s * out.x, s * out.y, s * out.z);
        let r = turn_between(from, to);
        let c = mul(&r, moving.centroid);
        let target = add(
            fixed.centroid,
            Vec3::new(gap * out.x, gap * out.y, gap * out.z),
        );
        Ok(Self::from_rotation(&r, target.minus(c)))
    }

    /// The motion that brings the axis of round face `moving` onto the axis of round face
    /// `fixed` (a pin into its hole) by the smallest turn and move. Along the axis the part
    /// stays where the turn leaves it.
    pub fn axis_to_axis(moving: &Face, fixed: &Face) -> Result<Self, String> {
        let a = crate::coords::face_axis(moving)?;
        let b = crate::coords::face_axis(fixed)?;
        let to = if a.direction.dot(b.direction) < 0.0 {
            Vec3::new(-b.direction.x, -b.direction.y, -b.direction.z)
        } else {
            b.direction
        };
        // Turn about the face's own centre, so the part does not swing away.
        let r = turn_between(a.direction, to);
        let c = moving.centroid;
        let turned = |p: Vec3| add(mul(&r, p.minus(c)), c);
        let d = b.origin.minus(turned(a.origin));
        let along = d.dot(b.direction);
        let shift = d.minus(Vec3::new(
            along * b.direction.x,
            along * b.direction.y,
            along * b.direction.z,
        ));
        Ok(Self::from_rotation(&r, add(c.minus(mul(&r, c)), shift)))
    }

    /// A face of the CAD file at its place. Area, radius and fingerprint do not change.
    pub fn face(&self, f: &Face) -> Face {
        Face {
            centroid: self.point(f.centroid),
            normal: f.normal.map(|n| self.direction(n)),
            axis: f.axis.map(|a| self.axis(&a)),
            ..f.clone()
        }
    }

    /// An axis at its place.
    pub fn axis(&self, a: &Axis) -> Axis {
        Axis {
            origin: self.point(a.origin),
            direction: self.direction(a.direction),
        }
    }

    /// A CAD edge of the file at its place. Length and fingerprint do not change.
    pub fn edge(&self, e: &PartEdge) -> PartEdge {
        PartEdge {
            start: self.point(e.start),
            end: self.point(e.end),
            midpoint: self.point(e.midpoint),
            circle: e.circle.map(|c| EdgeCircle {
                centre: self.point(c.centre),
                normal: self.direction(c.normal),
                radius: c.radius,
            }),
            ..e.clone()
        }
    }

    /// A drawing of the part at its place in the CAD file, moved to its own.
    pub fn display(&self, d: &DisplayMesh) -> DisplayMesh {
        let v = |p: &[f64; 3]| Vec3::new(p[0], p[1], p[2]);
        let point = |p: &[f64; 3]| self.point(v(p)).to_array();
        DisplayMesh {
            positions: d.positions.iter().map(point).collect(),
            normals: (d.normals.iter())
                .map(|n| self.direction(v(n)).to_array())
                .collect(),
            triangles: d.triangles.clone(),
            triangle_faces: d.triangle_faces.clone(),
            edges: (d.edges.iter())
                .map(|line| line.iter().map(point).collect())
                .collect(),
        }
    }

    /// The placement of a part (now at `self`) after its face `moving` is put against
    /// `fixed`, a face of another part (both as stored in the project, so where they are
    /// now). Two flat faces meet as in [`Placement::face_to_face`]; two round ones share
    /// their axis as in [`Placement::axis_to_axis`] (`same_way` and `gap` are not used).
    pub fn put_face_on(
        &self,
        moving: &Face,
        fixed: &Face,
        same_way: bool,
        gap: f64,
    ) -> Result<Self, String> {
        use crate::model::FaceKind::Plane;
        let motion = match (moving.kind == Plane, fixed.kind == Plane) {
            (true, true) => Self::face_to_face(moving, fixed, same_way, gap)?,
            (false, false) => Self::axis_to_axis(moving, fixed)?,
            _ => return Err("Pick two flat faces, or two round ones.".into()),
        };
        Ok(self.then(&motion))
    }

    /// The axes of the CAD file at their place.
    pub fn frame(&self) -> Frame {
        let unit = |x, y, z| self.direction(Vec3::new(x, y, z));
        Frame {
            origin: self.offset,
            x: unit(1.0, 0.0, 0.0),
            y: unit(0.0, 1.0, 0.0),
            z: unit(0.0, 0.0, 1.0),
        }
    }
}

/// The smallest turn (as a matrix) that points unit direction `from` along unit `to`.
///
/// Built from two right-handed frames that share the turning axis w ∥ from × to:
/// R = [to, w, to × w] · [from, w, from × w]ᵀ, which maps from → to and w → w. For opposite
/// directions w is any direction square to `from`; for equal ones there is no turn.
fn turn_between(from: Vec3, to: Vec3) -> [[f64; 3]; 3] {
    let w = from.cross(to);
    let w = if w.length() > 1e-12 {
        w
    } else if from.dot(to) > 0.0 {
        return Placement::default().rotation();
    } else {
        let f = from.to_array().map(f64::abs);
        let least = if f[0] <= f[1] && f[0] <= f[2] {
            Vec3::new(1.0, 0.0, 0.0)
        } else if f[1] <= f[2] {
            Vec3::new(0.0, 1.0, 0.0)
        } else {
            Vec3::new(0.0, 0.0, 1.0)
        };
        from.cross(least)
    };
    let Some(w) = w.normalized() else {
        return Placement::default().rotation();
    };
    let a = columns(to, w, to.cross(w));
    let b = columns(from, w, from.cross(w));
    let bt: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| b[j][i]));
    mat_mul(&a, &bt)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::ids::FaceId;
    use crate::model::FaceKind;

    fn near(a: Vec3, b: Vec3) {
        assert!(a.minus(b).length() < 1e-9, "{a:?} is not {b:?}");
    }

    fn flat(c: [f64; 3], n: [f64; 3]) -> Face {
        Face {
            id: FaceId(1),
            kind: FaceKind::Plane,
            area: 1.0,
            centroid: Vec3::new(c[0], c[1], c[2]),
            normal: Some(Vec3::new(n[0], n[1], n[2])),
            axis: None,
            radius: None,
            fingerprint: "f".into(),
        }
    }

    #[test]
    fn quarter_turns_are_exact_and_in_the_documented_order() {
        let p = Placement {
            offset: Vec3::new(1.0, 2.0, 3.0),
            angles_deg: [90.0, 0.0, 90.0],
        };
        // About X: (0, 1, 0) → (0, 0, 1); about Z it stays.
        assert_eq!(
            p.direction(Vec3::new(0.0, 1.0, 0.0)),
            Vec3::new(0.0, 0.0, 1.0)
        );
        // (1, 0, 0) stays about X, then → (0, 1, 0) about Z.
        assert_eq!(
            p.point(Vec3::new(10.0, 0.0, 0.0)),
            Vec3::new(1.0, 12.0, 3.0)
        );
        let axes = crate::coords::axes_from_angles([20.0, -35.0, 110.0]);
        let q = Placement {
            offset: Vec3::default(),
            angles_deg: [20.0, -35.0, 110.0],
        };
        near(q.direction(Vec3::new(1.0, 0.0, 0.0)), axes[0]);
        near(q.direction(Vec3::new(0.0, 0.0, 1.0)), axes[2]);
    }

    #[test]
    fn motions_combine_and_undo() {
        let cases = [
            [20.0, -35.0, 110.0],
            [-170.0, 89.0, 5.0],
            [30.0, 90.0, 0.0],
            [30.0, -90.0, 40.0],
            [180.0, 0.0, 0.0],
            [0.0, 180.0, 0.0],
        ];
        let x = Vec3::new(3.0, -7.0, 11.0);
        for a in cases {
            for b in cases {
                let p = Placement {
                    offset: Vec3::new(5.0, 6.0, -7.0),
                    angles_deg: a,
                };
                let q = Placement {
                    offset: Vec3::new(-1.0, 0.5, 2.0),
                    angles_deg: b,
                };
                near(p.then(&q).point(x), q.point(p.point(x)));
                near(p.inverse().point(p.point(x)), x);
            }
        }
        assert!(Placement::default().is_identity());
        assert!(!Placement::moved(x).is_identity());
        let c = Vec3::new(10.0, 0.0, 0.0);
        let turned = Placement::about(c, [0.0, 0.0, 90.0], Vec3::default());
        near(turned.point(c), c);
    }

    #[test]
    fn axis_and_angle_give_the_same_turn() {
        for a in [
            [10.0, 0.0, 0.0],
            [20.0, -35.0, 110.0],
            [180.0, 0.0, 0.0],
            [0.0, 180.0, 0.0],
            [90.0, 90.0, 0.0],
            [179.999, 0.0, 0.0],
            [180.0, 0.0, 90.0],
        ] {
            let p = Placement {
                offset: Vec3::default(),
                angles_deg: a,
            };
            let (u, t) = p.axis_angle().unwrap();
            // Rodrigues: x cos t + (u × x) sin t + u (u·x)(1 − cos t).
            let x = Vec3::new(3.0, -7.0, 11.0);
            let (s, c) = t.sin_cos();
            let (w, k) = (u.cross(x), u.dot(x) * (1.0 - c));
            near(
                Vec3::new(
                    x.x * c + w.x * s + u.x * k,
                    x.y * c + w.y * s + u.y * k,
                    x.z * c + w.z * s + u.z * k,
                ),
                p.point(x),
            );
        }
        assert!(Placement::default().axis_angle().is_none());
    }

    #[test]
    fn a_face_is_put_against_another() {
        let fixed = flat([10.0, 20.0, 30.0], [0.0, 0.0, 1.0]);
        for n in [
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [0.6, 0.0, 0.8],
        ] {
            let moving = flat([1.0, 2.0, 3.0], n);
            let m = Placement::face_to_face(&moving, &fixed, false, 0.0).unwrap();
            let now = m.face(&moving);
            near(now.centroid, fixed.centroid);
            near(now.normal.unwrap(), Vec3::new(0.0, 0.0, -1.0));
            let m = Placement::face_to_face(&moving, &fixed, true, 2.0).unwrap();
            let now = m.face(&moving);
            near(now.centroid, Vec3::new(10.0, 20.0, 32.0));
            near(now.normal.unwrap(), Vec3::new(0.0, 0.0, 1.0));
        }
        // Already facing it: only a move, exactly.
        let moving = flat([1.0, 2.0, 3.0], [0.0, 0.0, -1.0]);
        let m = Placement::face_to_face(&moving, &fixed, false, 0.0).unwrap();
        assert_eq!(m, Placement::moved(Vec3::new(9.0, 18.0, 27.0)));
        let mut round = moving.clone();
        round.kind = FaceKind::Sphere;
        assert_eq!(
            Placement::face_to_face(&round, &fixed, false, 0.0).unwrap_err(),
            "Pick two flat faces."
        );
    }

    #[test]
    fn a_pin_is_put_on_the_axis_of_a_hole() {
        let round = |o: [f64; 3], d: [f64; 3], c: [f64; 3]| Face {
            kind: FaceKind::Cylinder,
            normal: None,
            axis: Some(Axis {
                origin: Vec3::new(o[0], o[1], o[2]),
                direction: Vec3::new(d[0], d[1], d[2]),
            }),
            ..flat(c, [0.0, 0.0, 1.0])
        };
        let pin = round([1.0, 1.0, 0.0], [1.0, 0.0, 0.0], [6.0, 1.0, 0.0]);
        let hole = round([50.0, 40.0, 7.0], [0.0, 0.0, -1.0], [50.0, 40.0, 5.0]);
        let m = Placement::axis_to_axis(&pin, &hole).unwrap();
        let now = m.face(&pin).axis.unwrap();
        near(
            now.direction.cross(Vec3::new(0.0, 0.0, 1.0)),
            Vec3::default(),
        );
        let off = now.origin.minus(Vec3::new(50.0, 40.0, 0.0));
        assert!(off.x.abs() < 1e-9 && off.y.abs() < 1e-9);
    }
}
