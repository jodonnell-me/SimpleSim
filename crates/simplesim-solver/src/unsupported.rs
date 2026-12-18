//! Set-ups this version stores but cannot solve yet. Each one is refused with a plain
//! message before any work starts, never ignored (CLAUDE.md rule 6): an orthotropic
//! material, a "parts without enough fixtures" setting other than "stop", and a remote
//! load with a flexible connection.

use simplesim_core::{FreeParts, Load, LoadKind, Material, Project, RemoteConnection, StudyId};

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

/// The refusal for a study's solver settings: soft springs and inertia relief for parts
/// without enough fixtures cannot be solved yet. `None` when the study does not exist or
/// its settings can be solved.
pub(crate) fn settings_refusal(project: &Project, study: StudyId) -> Option<String> {
    let s = project.study(study)?;
    let what = match s.solver_settings.free_parts {
        FreeParts::Stop => return None,
        FreeParts::SoftSprings => "Soft springs",
        FreeParts::InertiaRelief => "Inertia relief",
    };
    Some(format!(
        "\"Parts without enough fixtures: {what}\" cannot be solved in this version. Set it \
         back to \"Stop\" and add fixtures that hold the part."
    ))
}
