//! Set-ups this version stores but cannot solve yet. Each one is refused with a plain
//! message before any work starts, never ignored (CLAUDE.md rule 6): an orthotropic
//! material. (Flexible remote loads are solved since #153; soft springs and inertia
//! relief for parts without enough fixtures since #157: see `free_parts`.)

use simplesim_core::{Load, Material};

/// The refusal for inputs [`crate::solve`] is given directly: an orthotropic material.
/// `None` when everything can be solved here. (`loads` is kept for later refusals.)
pub(crate) fn input_refusal(material: &Material, loads: &[Load]) -> Option<String> {
    if material.orthotropic.is_some() {
        return Some(format!(
            "Material '{}' is orthotropic. Orthotropic materials cannot be solved in this \
             version.",
            material.name
        ));
    }
    let _ = loads;
    None
}
