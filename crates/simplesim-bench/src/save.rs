//! Saving a case as a `.ssim` project, so it can be opened (and run) in the app.

use crate::case::Case;
use crate::run::{SizeLabel, prepare};
use simplesim_core::{ElementOrder, MeshSettings};
use std::path::Path;

/// Builds `case` through commands and saves it to `path` with the given element order
/// and mesh size. Cases that need a bench-only support (`extra_constraints`) are refused,
/// because the saved project could not hold that support and would run differently.
pub fn save_case(
    case: &Case,
    path: &Path,
    order: ElementOrder,
    size: SizeLabel,
) -> Result<(), String> {
    if case.extra_constraints.is_some() {
        return Err(format!(
            "'{}' uses a bench-only support that a project cannot hold, so it is not saved.",
            case.name
        ));
    }
    let mut prep = prepare(case).map_err(|e| e.to_string())?;
    prep.set_mesh_settings(MeshSettings {
        element: order,
        size: size.mesh_size(case),
        min_size: None,
        curvature: None,
        controls: Vec::new(),
        adaptive: None,
        draft_shells: case.is_shell() && order == ElementOrder::Linear,
    })?;
    simplesim_core::file::save(prep.project(), path).map_err(|e| e.to_string())
}
