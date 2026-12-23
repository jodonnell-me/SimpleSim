//! Faces picked on several parts, for the joint and connector editors, and the small pieces
//! those editors share.

use std::collections::BTreeSet;

use egui::{RichText, Ui};
use simplesim_core::session::Group;
use simplesim_core::{CommandError, FaceId, PartId, Project, Session, Target};

use super::face_label;

/// The faces picked, part by part, in the order the parts were picked.
pub type Picks = Vec<(PartId, BTreeSet<FaceId>)>;

/// Why a click on a third part is not taken.
pub const TWO_PARTS: &str =
    "Pick faces of two parts only. Remove the faces of one part to choose another.";

/// A click on a face: adds it (to its part's side, or a new side), or removes it.
pub fn click(picks: &mut Picks, part: PartId, face: FaceId, most: usize) -> Result<(), String> {
    match picks.iter().position(|(p, _)| *p == part) {
        Some(i) => {
            let faces = &mut picks[i].1;
            if !faces.remove(&face) {
                faces.insert(face);
            }
            if faces.is_empty() {
                picks.remove(i);
            }
            Ok(())
        }
        None if picks.len() < most => {
            picks.push((part, BTreeSet::from([face])));
            Ok(())
        }
        None => Err(TWO_PARTS.into()),
    }
}

/// The side of a face target (a face group as its faces).
pub fn of_target(project: &Project, target: &Target) -> Option<(PartId, BTreeSet<FaceId>)> {
    let part = project.target_part(target)?;
    let faces = project.target_faces(target).iter().map(|f| f.id).collect();
    Some((part, faces))
}

/// The target of a side. `keep` is what was stored: it is kept when it covers the same
/// faces, so that a face group stays a face group.
pub fn target_of(
    project: &Project,
    side: &(PartId, BTreeSet<FaceId>),
    keep: Option<&Target>,
) -> Target {
    match keep.filter(|t| of_target(project, t).as_ref() == Some(side)) {
        Some(kept) => kept.clone(),
        None => Target::Faces {
            part: side.0,
            faces: side.1.iter().copied().collect(),
        },
    }
}

/// The name of a part.
pub fn part_name(project: &Project, id: PartId) -> String {
    project
        .part(id)
        .map_or_else(String::new, |p| p.name.clone())
}

/// One side's faces with a × on each, under `title`. `hint` is shown while it is empty.
pub fn side_box(
    project: &Project,
    ui: &mut Ui,
    title: &str,
    hint: &str,
    side: Option<&mut (PartId, BTreeSet<FaceId>)>,
) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).strong());
    let Some((part, faces)) = side else {
        ui.label(RichText::new(hint).weak());
        return;
    };
    ui.label(part_name(project, *part));
    let mut remove = None;
    for id in faces.iter() {
        let kind = (project.part(*part)).and_then(|p| p.find_face(*id).map(|f| f.kind));
        ui.horizontal(|ui| {
            ui.label(face_label(*id, kind));
            if ui.small_button("×").clicked() {
                remove = Some(*id);
            }
        });
    }
    if let Some(id) = remove {
        faces.remove(&id);
    }
}

/// Runs `edit` on a copy of the project and gives the commands it made, or why it was
/// refused. New ids come out the same when the commands are applied to the project.
pub fn plan(
    project: &Project,
    edit: impl FnOnce(&mut Group) -> Result<(), CommandError>,
) -> Result<Vec<simplesim_core::Command>, String> {
    let mut session = Session::new(project.clone());
    session
        .apply_group("trial", edit)
        .map_err(|e| e.to_string())?;
    Ok(session.history().cloned().collect())
}
