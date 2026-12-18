//! Set-ups this version stores but cannot solve yet. Each one is refused with a plain
//! message before any work starts, never ignored (CLAUDE.md rule 6): a remote load with
//! a flexible connection. (Orthotropic materials are solved since #158; soft springs
//! and inertia relief for parts without enough fixtures since #157: see `free_parts`.)

use simplesim_core::{Load, LoadKind, RemoteConnection};

/// The refusal for inputs [`crate::solve`] is given directly: an (unsuppressed) flexible
/// remote load. `None` when everything can be solved here.
pub(crate) fn input_refusal(loads: &[Load]) -> Option<String> {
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
