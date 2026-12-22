//! Which directions the two value boxes of a 2D edge editor stand for, along the global
//! axes or along a local coordinate system (`docs/UI.md`, "0.9.2 — owner decisions",
//! part 3; issue #332).
//!
//! Loads and movements are stored with X, Y and Z values, along the global axes or a
//! system's. A 2D study has two directions, so each box fills one of those three:
//!
//! - along a **system**, the two axes of the system that lie in the plane of the shape
//!   (the third must be square to it; a system that is tilted out of the plane is
//!   refused);
//! - along the **global axes**, the global axis that each in-plane direction of the shape
//!   (u right on screen, v up) lies along, with its sign.

use simplesim_core::{CsId, Dimension, Project, Section, Vec3};

use super::edges::direction_labels;
use super::fixture_kinds::tidy;

/// Two unit vectors this close (dot product) count as parallel.
const PARALLEL: f64 = 1.0 - 1e-6;

/// For each of the two boxes: which of the stored X, Y, Z values (0, 1, 2) it fills, and
/// the sign (+1 or -1) between what is typed and what is stored.
pub type Boxes = [(usize, f64); 2];

/// The boxes of a movement along the global axes or along `system`, or the plain reason
/// there are none.
pub fn boxes(project: &Project, section: &Section, system: Option<CsId>) -> Result<Boxes, String> {
    let (u, v) = (section.axes.u, section.axes.v);
    let Some(id) = system else {
        let along = |d: Vec3| {
            let c = d.normalized().unwrap_or(d).to_array();
            (0..3)
                .find(|k| c[*k].abs() >= PARALLEL)
                .map(|k| (k, c[k].signum()))
        };
        return match (along(u), along(v)) {
            (Some(a), Some(b)) => Ok([a, b]),
            _ => Err(
                "This 2D shape is tilted against the global X, Y and Z axes. Make a \
                 coordinate system along it (Advanced mode) and pick it here."
                    .into(),
            ),
        };
    };
    let system = project
        .coordinate_system(id)
        .ok_or("That coordinate system no longer exists. Pick another one.")?;
    let normal = u.cross(v);
    let normal = normal.normalized().unwrap_or(normal);
    let axes = [system.frame.x, system.frame.y, system.frame.z];
    let square = (0..3).find(|k| axes[*k].dot(normal).abs() >= PARALLEL);
    match square {
        Some(0) => Ok([(1, 1.0), (2, 1.0)]),
        Some(1) => Ok([(0, 1.0), (2, 1.0)]),
        Some(_) => Ok([(0, 1.0), (1, 1.0)]),
        None => Err(format!(
            "Coordinate system '{}' is tilted out of the plane of the 2D shape. Pick the global \
             axes, or a system with one axis square to the shape.",
            system.name
        )),
    }
}

/// The labels of the two boxes.
pub fn labels(
    project: &Project,
    dimension: &Dimension,
    section: &Section,
    system: Option<CsId>,
) -> [String; 2] {
    let Some(cs) = system.and_then(|id| project.coordinate_system(id)) else {
        return direction_labels(dimension, section);
    };
    let Ok(boxes) = boxes(project, section, system) else {
        return ["First direction".to_owned(), "Second direction".to_owned()];
    };
    let axes = [cs.frame.x, cs.frame.y, cs.frame.z];
    boxes.map(|(k, _)| {
        let d = axes[k];
        // The way it points on screen, as an angle from "right" (u), counter-clockwise.
        let angle = d
            .dot(section.axes.v)
            .atan2(d.dot(section.axes.u))
            .to_degrees();
        let angle = (angle * 10.0).round() / 10.0 + 0.0;
        format!("{} of {} ({}°)", ["X", "Y", "Z"][k], cs.name, tidy(angle))
    })
}

/// What the angles in [`labels`] mean.
pub const ANGLE_NOTE: &str = "Angles are measured from right on screen, counter-clockwise.";

/// The typed box values as the stored vector (X, Y, Z of the system or the global axes).
pub fn stored(boxes: Boxes, typed: [f64; 2]) -> Vec3 {
    let mut out = [0.0; 3];
    for ((k, sign), value) in boxes.into_iter().zip(typed) {
        out[k] = sign * value + 0.0;
    }
    Vec3::new(out[0], out[1], out[2])
}

/// The stored vector as the two box values.
pub fn shown(boxes: Boxes, stored: Vec3) -> [f64; 2] {
    let c = stored.to_array();
    boxes.map(|(k, sign)| sign * c[k] + 0.0)
}

#[cfg(test)]
mod tests;
