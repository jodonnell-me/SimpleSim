//! Basic geometry types. Lengths are in mm. The world is Z-up.

use serde::{Deserialize, Serialize};

/// A 3D vector or point. Units depend on use (mm for points, N for forces, ...).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec3 {
    /// X component.
    pub x: f64,
    /// Y component.
    pub y: f64,
    /// Z component (up).
    pub z: f64,
}

impl Vec3 {
    /// Builds a vector from its components.
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Dot product.
    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    /// Cross product `self × o`.
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    /// Length (Euclidean norm).
    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// `self − o`.
    pub fn minus(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    /// The vector scaled to length 1, or `None` if it is zero (or not finite).
    pub fn normalized(self) -> Option<Self> {
        let l = self.length();
        (l.is_finite() && l > 0.0).then(|| Self::new(self.x / l, self.y / l, self.z / l))
    }

    /// The components as an array `[x, y, z]`.
    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
}

/// The "up" direction of the world: +Z.
pub const UP: Vec3 = Vec3::new(0.0, 0.0, 1.0);

/// Standard gravity in mm/s², pointing down (-Z): 9.80665 m/s² (CGPM 1901).
pub const STANDARD_GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -9806.65);

/// A line in space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Axis {
    /// A point on the line (mm).
    pub origin: Vec3,
    /// Direction of the line (need not be unit length, must be non-zero).
    pub direction: Vec3,
}
