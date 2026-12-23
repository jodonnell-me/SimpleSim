//! A part's own material (0.9.4): by right-click on the part, or a material dropped on it.
//! One undo step each.

use simplesim_core::{Command, CommandError, Material, PartId, StudyId};

use crate::app::SimpleSimApp;
use crate::document::Document;
use crate::layout::materials_tab;

/// Gives `part` of `study` the material, or (`None`) the study's again. A material that is
/// not in the project yet is added first. In a study with one part, that part's material is
/// the study's, so the study's is set.
pub fn assign(
    doc: &mut Document,
    study: StudyId,
    part: PartId,
    material: Option<&Material>,
) -> Result<(), CommandError> {
    let several = doc.project().study(study).is_some_and(|s| s.is_assembly());
    let Some(material) = material else {
        if !several {
            return Ok(());
        }
        let has_own = doc
            .project()
            .study(study)
            .and_then(|s| doc.project().material_cell(s.material_cell))
            .is_some_and(|c| c.own.iter().any(|o| o.part == part));
        if has_own {
            doc.apply(Command::SetPartMaterial {
                study,
                part,
                material: None,
                orientation: None,
            })?;
        }
        return Ok(());
    };
    if !several {
        return materials_tab::assign_material(doc, study, material).map(drop);
    }
    let name = doc
        .project()
        .part(part)
        .map(|p| p.name.clone())
        .unwrap_or_default();
    doc.apply_group(
        format!("Give '{name}' the material '{}'", material.name),
        |g| {
            let id = materials_tab::project_material(g, material)?.0;
            let same = g
                .project()
                .study(study)
                .and_then(|s| g.project().material_cell(s.material_cell))
                .is_some_and(|c| c.own.iter().any(|o| o.part == part && o.material == id));
            if !same {
                g.apply(Command::SetPartMaterial {
                    study,
                    part,
                    material: Some(id),
                    orientation: None,
                })?;
            }
            Ok(())
        },
    )
}

/// [`assign`] in the active study, with the note or message in the window.
pub fn assign_in_app(app: &mut SimpleSimApp, part: PartId, material: Option<&Material>) {
    let Some(study) = app.doc.active_study().map(|s| s.id) else {
        return;
    };
    let part_name = app
        .doc
        .project()
        .part(part)
        .map(|p| p.name.clone())
        .unwrap_or_default();
    match assign(&mut app.doc, study, part, material) {
        Ok(()) => {
            app.status_note = match material {
                Some(m) => format!("'{part_name}' is now {}", m.name),
                None => format!("'{part_name}' uses the study's material"),
            };
        }
        Err(e) => app.error = Some(e.to_string()),
    }
}

/// Gives one frame of beams of `study` the material, or (`None`) the study's again, as one
/// undo step. Returns the line for the status bar.
pub fn assign_frame(
    doc: &mut Document,
    study: StudyId,
    frame: simplesim_core::FrameId,
    material: Option<&Material>,
) -> Result<String, CommandError> {
    let name = (doc.project().frame(frame)).map_or_else(String::new, |f| f.name.clone());
    let text = match material {
        Some(m) => format!("Give '{name}' the material '{}'", m.name),
        None => format!("Give '{name}' the study's material"),
    };
    doc.apply_group(text.clone(), |g| {
        let id = match material {
            Some(m) => Some(materials_tab::project_material(g, m)?.0),
            None => None,
        };
        g.apply(Command::SetFrameMaterial {
            study,
            frame,
            material: id,
        })?;
        Ok(())
    })?;
    Ok(text)
}
