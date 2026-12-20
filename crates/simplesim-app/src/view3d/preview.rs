//! The colour preview of a load by equation: while the Pressure or Force per area editor
//! is open on a formula, the picked faces (3D) or edges (2D) are coloured by the value
//! of the formula at each point, on the Viridis scale from the smallest to the largest
//! value. The editors set [`LoadPreview`] on the view each frame
//! ([`crate::editors::preview`]); it is never saved.

use std::collections::BTreeSet;

use simplesim_core::{CompiledMagnitude, EdgeId, FaceId, Vec3};

use crate::editors::magnitude::color_of;

/// What to colour, and by which formula.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadPreview {
    /// The picked faces (3D).
    pub faces: BTreeSet<FaceId>,
    /// The picked edges (2D).
    pub edges: BTreeSet<EdgeId>,
    /// The formula, with the axes its x, y, z and r are measured in.
    pub field: CompiledMagnitude,
    /// The smallest value on the picked places (MPa).
    pub min: f64,
    /// The largest value on the picked places (MPa).
    pub max: f64,
}

impl LoadPreview {
    /// The overlay colour (RGBA, replacing the part's colour) at a point (mm).
    pub fn tint_at(&self, pos: [f32; 3]) -> [f32; 4] {
        let [r, g, b] = self.rgb_at(pos);
        [r, g, b, 1.0]
    }

    /// The colour (RGB, 0 to 1) at a point (mm).
    pub fn rgb_at(&self, pos: [f32; 3]) -> [f32; 3] {
        let p = Vec3::new(f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2]));
        color_of(self.field.at(p), self.min, self.max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simplesim_core::{Magnitude, Project};

    #[test]
    fn colours_follow_the_formula_across_a_face() {
        let m = Magnitude::Equation {
            text: "z".into(),
            system: None,
        };
        let preview = LoadPreview {
            faces: BTreeSet::from([FaceId(1)]),
            edges: BTreeSet::new(),
            field: m
                .compile(&Project::new("t"))
                .unwrap_or(CompiledMagnitude::Value(0.0)),
            min: 0.0,
            max: 10.0,
        };
        let low = preview.tint_at([0.0, 0.0, 0.0]);
        let high = preview.tint_at([0.0, 0.0, 10.0]);
        assert_ne!(low, high);
        assert_eq!(low[3], 1.0);
        // Where the picked faces end the colours do not matter; a point in the middle is
        // between the two ends.
        assert_ne!(preview.tint_at([0.0, 0.0, 5.0]), low);
    }
}
