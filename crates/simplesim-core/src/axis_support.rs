//! A warning for axisymmetric studies saved by versions before 0.9.3: an "Axial" movement
//! typed in the window was stored as a movement in Y, a direction out of the plane of the
//! shape, so a value of 0 held nothing. The editor shows this when the support is opened;
//! this says it on every run too, because results must never change or fail silently.

use crate::model::{Dimension, FixtureKind, Project, Study, Target};

/// One plain sentence per support of an axisymmetric `study` that was meant to hold the
/// part along the axis and does not. Switched-off supports are skipped.
pub fn unheld_axis_warnings(project: &Project, study: &Study) -> Vec<String> {
    if study.dimension != Dimension::Axisymmetric {
        return Vec::new();
    }
    let Some(section) = study.section.and_then(|id| project.section(id)) else {
        return Vec::new();
    };
    let (u, v) = (section.axes.u.to_array(), section.axes.v.to_array());
    // The global axis along v (the symmetry axis), and whether global axis k is square to
    // the plane of the shape.
    let Some(axial) = (0..3).find(|k| v[*k].abs() > 1.0 - 1e-6) else {
        return Vec::new();
    };
    let out_of_plane = |k: usize| u[k].abs() < 1e-6 && v[k].abs() < 1e-6;
    let Some(cell) = project.fixture_cell(study.fixture_cell) else {
        return Vec::new();
    };
    cell.fixtures
        .iter()
        .filter(|f| !f.suppressed)
        .filter(|f| matches!(f.target, Target::Edges { .. } | Target::EdgeGroup { .. }))
        .filter(|f| {
            let FixtureKind::Displacement {
                x,
                y,
                z,
                system: None,
            } = &f.kind
            else {
                return false;
            };
            let stored = [x, y, z];
            stored[axial].is_none() && (0..3).any(|k| stored[k].is_some() && out_of_plane(k))
        })
        .map(|f| {
            format!(
                "Support '{}' does not hold the part along the axis. Open it and tick Axial \
                 again.",
                f.name
            )
        })
        .collect()
}
