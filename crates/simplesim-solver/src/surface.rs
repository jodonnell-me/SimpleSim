//! The exact shape of a CAD face as far as joints need it: its normal at a point and the
//! nearest point on it. A mesh of a round face is made of facets; two round faces that slide
//! on each other would lock if the facets decided which way is "square to the face".

use crate::orthotropic::invert;
use simplesim_core::run::Point;
use simplesim_core::{Face, FaceKind};

/// The surface a CAD face lies on (it goes on past the outline of the face).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Surface {
    /// A plane through a point.
    Plane { normal: Point, through: Point },
    /// A cylinder (slope 0) or cone about an axis: its radius is `radius` at `origin` and
    /// grows by `slope` per mm along `axis`.
    Round {
        origin: Point,
        axis: Point,
        radius: f64,
        slope: f64,
    },
    /// A ball.
    Ball { centre: Point, radius: f64 },
}

pub(crate) fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn add_scaled(a: Point, s: f64, b: Point) -> Point {
    [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2]]
}
pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}
/// `None` for a zero vector.
pub(crate) fn unit(a: Point) -> Option<Point> {
    let l = norm(a);
    (l > 0.0 && l.is_finite()).then(|| a.map(|v| v / l))
}

impl Surface {
    /// The surface of a face, from the CAD facts and, for what they do not say (the slope
    /// of a cone, the centre of a ball), from the mesh nodes on it, which lie on the exact
    /// surface. `None` for any other shape.
    pub fn of(face: &Face, nodes: &[Point]) -> Option<Self> {
        match face.kind {
            FaceKind::Plane => Some(Self::Plane {
                normal: unit(face.normal?.to_array())?,
                through: face.centroid.to_array(),
            }),
            FaceKind::Cylinder => {
                let a = face.axis?;
                Some(Self::Round {
                    origin: a.origin.to_array(),
                    axis: unit(a.direction.to_array())?,
                    radius: face.radius?,
                    slope: 0.0,
                })
            }
            FaceKind::Cone => {
                let a = face.axis?;
                let (origin, axis) = (a.origin.to_array(), unit(a.direction.to_array())?);
                // The straight line r = radius + slope z through the nodes (least squares).
                let n = nodes.len() as f64;
                let rz: Vec<(f64, f64)> = nodes
                    .iter()
                    .map(|p| {
                        let d = sub(*p, origin);
                        let z = dot(d, axis);
                        (norm(add_scaled(d, -z, axis)), z)
                    })
                    .collect();
                let (r0, z0) = rz.iter().fold((0.0, 0.0), |s, v| (s.0 + v.0, s.1 + v.1));
                let (r0, z0) = (r0 / n, z0 / n);
                let (mut rr, mut zz) = (0.0, 0.0);
                for (r, z) in &rz {
                    rr += (r - r0) * (z - z0);
                    zz += (z - z0) * (z - z0);
                }
                let slope = rr / zz;
                let out = Self::Round {
                    origin,
                    axis,
                    radius: r0 - slope * z0,
                    slope,
                };
                out.checked(nodes)
            }
            FaceKind::Sphere => {
                // |p|² = 2 c·p + (R² − |c|²), linear in c and the bracket (least squares,
                // about the mean of the nodes).
                let n = nodes.len().max(1) as f64;
                let mean: Point =
                    std::array::from_fn(|k| nodes.iter().map(|p| p[k]).sum::<f64>() / n);
                let mut a = [[0.0; 4]; 4];
                let mut b = [0.0; 4];
                for p in nodes {
                    let d = sub(*p, mean);
                    let row = [2.0 * d[0], 2.0 * d[1], 2.0 * d[2], 1.0];
                    for i in 0..4 {
                        b[i] += row[i] * dot(d, d);
                        for j in 0..4 {
                            a[i][j] += row[i] * row[j];
                        }
                    }
                }
                let inv = invert(&a)?;
                let s: [f64; 4] = std::array::from_fn(|i| (0..4).map(|j| inv[i][j] * b[j]).sum());
                let c = [s[0], s[1], s[2]];
                let radius = (s[3] + dot(c, c)).sqrt();
                let out = Self::Ball {
                    centre: add_scaled(mean, 1.0, c),
                    radius,
                };
                out.checked(nodes)
            }
            FaceKind::Other => None,
        }
    }

    /// Itself when the nodes really lie on it.
    fn checked(self, nodes: &[Point]) -> Option<Self> {
        let (lo, hi) = simplesim_core::run::bounds_of(nodes)?;
        let size = norm(sub(hi, lo));
        nodes
            .iter()
            .all(|p| {
                self.nearest(*p)
                    .is_some_and(|q| norm(sub(q, *p)) <= 1e-5 * size)
            })
            .then_some(self)
    }

    /// Direction across a cylinder or cone at `x`, and its distance from the axis.
    fn radial(origin: Point, axis: Point, x: Point) -> Option<(Point, f64, f64)> {
        let d = sub(x, origin);
        let z = dot(d, axis);
        let r = add_scaled(d, -z, axis);
        Some((unit(r)?, norm(r), z))
    }

    /// The unit normal of the surface at (the foot of) `x`; which way it points is not
    /// told. `None` on an axis or at a centre.
    pub fn normal(&self, x: Point) -> Option<Point> {
        match *self {
            Self::Plane { normal, .. } => Some(normal),
            Self::Round {
                origin,
                axis,
                slope,
                ..
            } => {
                let (r, _, _) = Self::radial(origin, axis, x)?;
                unit(add_scaled(r, -slope, axis))
            }
            Self::Ball { centre, .. } => unit(sub(x, centre)),
        }
    }

    /// The point of the surface nearest to `x`.
    pub fn nearest(&self, x: Point) -> Option<Point> {
        match *self {
            Self::Plane { normal, through } => {
                Some(add_scaled(x, -dot(sub(x, through), normal), normal))
            }
            Self::Round {
                origin,
                axis,
                radius,
                slope,
            } => {
                let (r, dist, z) = Self::radial(origin, axis, x)?;
                let n = unit(add_scaled(r, -slope, axis))?;
                let off = (dist - radius - slope * z) / (1.0 + slope * slope).sqrt();
                Some(add_scaled(x, -off, n))
            }
            Self::Ball { centre, radius } => {
                Some(add_scaled(centre, radius, unit(sub(x, centre))?))
            }
        }
    }
}
