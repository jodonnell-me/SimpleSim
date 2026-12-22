//! A warning for 2D studies saved by versions before 0.9.3. The window then stored the two
//! boxes of a set movement as X and Y whatever way the shape lay, so on a shape that is not
//! in the XY plane one of them could be a direction out of the plane: a value of 0 then held
//! nothing. The editor shows this when the support is opened; this says it on every run too,
//! because results must never change or fail silently.

use crate::model::{Dimension, FixtureKind, Project, Study, Target};

/// Two directions closer than this (a component of a unit vector) are not parallel.
const TOLERANCE: f64 = 1e-6;

/// One plain sentence per support of a 2D `study` that has a movement saved out of the
/// plane of the shape and leaves a direction free that it may have been meant to hold: the
/// axis in an axisymmetric study, right or up on screen in a plane study. Shapes in the XY
/// plane of a plane study were saved correctly and give none. Switched-off supports are
/// skipped.
pub fn unheld_axis_warnings(project: &Project, study: &Study) -> Vec<String> {
    if !study.dimension.is_2d() {
        return Vec::new();
    }
    let axisymmetric = study.dimension == Dimension::Axisymmetric;
    let Some(section) = study.section.and_then(|id| project.section(id)) else {
        return Vec::new();
    };
    let (u, v) = (section.axes.u.to_array(), section.axes.v.to_array());
    if !axisymmetric && u[2].abs() < TOLERANCE && v[2].abs() < TOLERANCE {
        return Vec::new();
    }
    // Is global axis k square to the plane of the shape?
    let out_of_plane = |k: usize| u[k].abs() < TOLERANCE && v[k].abs() < TOLERANCE;
    let Some(cell) = project.fixture_cell(study.fixture_cell) else {
        return Vec::new();
    };
    cell.fixtures
        .iter()
        .filter(|f| !f.suppressed)
        .filter(|f| matches!(f.target, Target::Edges { .. } | Target::EdgeGroup { .. }))
        .filter_map(|f| {
            let FixtureKind::Displacement {
                x,
                y,
                z,
                system: None,
            } = &f.kind
            else {
                return None;
            };
            let stored = [x, y, z];
            if !(0..3).any(|k| stored[k].is_some() && out_of_plane(k)) {
                return None;
            }
            // Does a stored value hold anything along the in-plane direction `d`?
            let held = |d: [f64; 3]| (0..3).any(|k| stored[k].is_some() && d[k].abs() >= TOLERANCE);
            if axisymmetric {
                return (!held(v)).then(|| {
                    format!(
                        "Support '{}' does not hold the part along the axis. Open it and tick \
                         Axial again.",
                        f.name
                    )
                });
            }
            let free = match (held(u), held(v)) {
                (true, true) => return None,
                (false, true) => "right on screen",
                (true, false) => "up on screen",
                (false, false) => "both directions on screen",
            };
            Some(format!(
                "Check support '{}': it has a movement saved out of the plane of the 2D shape, \
                 which holds nothing, and it leaves {free} free. Open it and tick the \
                 directions it must hold.",
                f.name
            ))
        })
        .collect()
}
