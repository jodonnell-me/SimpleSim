//! Set-ups this version stores but cannot solve yet. Each one is refused with a plain
//! message before any work starts, never ignored (CLAUDE.md rule 6): an orthotropic
//! material and a remote load with a flexible connection. (Soft springs and inertia
//! relief for parts without enough fixtures are solved since #157: see `free_parts`.)

use simplesim_core::{Load, LoadKind, Material, RemoteConnection};

/// The refusal for inputs [`crate::solve`] is given directly: an orthotropic material or
/// an (unsuppressed) flexible remote load. `None` when everything can be solved here.
pub(crate) fn input_refusal(material: &Material, loads: &[Load]) -> Option<String> {
    if material.orthotropic.is_some() {
        return Some(format!(
            "Material '{}' is orthotropic. Orthotropic materials cannot be solved in this \
             version.",
            material.name
        ));
    }
    loads
        .iter()
        .filter(|l| !l.suppressed)
        .find(|l| {
            matches!(
                l.kind,
                LoadKind::Remote {
                    connection: RemoteConnection::Flexible,
                    ..
                }
            )
        })
        .map(|l| {
            format!(
                "'{}': a remote load with a flexible connection cannot be solved in this \
                 version. Use a rigid connection.",
                l.name
            )
        })
}
