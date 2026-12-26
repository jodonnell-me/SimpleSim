//! What the 3D view shows when a study has several parts (0.9.4): the scene of
//! [`crate::view3d::assembly`] built from the project, the part drawings and the view
//! settings. A study with one part has no scene and is drawn as before.

use std::sync::Arc;

use simplesim_core::{Command, Material, PartId, Project, Study, StudyId};

use crate::app::SimpleSimApp;
use crate::editors::Editor;
use crate::view3d::assembly::explode_offsets;
use crate::view3d::symbols::{Symbol, symbols_for};
use crate::view3d::{AssemblyScene, PartDisplay, PartState, ScenePart, shown_part};

/// The parts of the active study that are in the project, when there are several (a 3D
/// study); empty otherwise.
pub fn assembly_parts(project: &Project, study: Option<&Study>) -> Vec<PartId> {
    let Some(study) = study.filter(|s| s.is_assembly() && !s.dimension.is_2d()) else {
        return Vec::new();
    };
    study
        .parts()
        .into_iter()
        .filter(|id| project.part(*id).is_some())
        .collect()
}

/// Sets the parts of a study, as one undo step.
pub fn set_study_parts(app: &mut SimpleSimApp, study: StudyId, parts: Vec<PartId>) {
    let command = Command::SetStudyParts { study, parts };
    match crate::part_edits::apply(&mut app.doc, vec![command]) {
        Ok(done) => {
            app.setup.close_editor();
            app.status_note = done
                .into_iter()
                .next()
                .map(|o| o.description)
                .unwrap_or_default();
        }
        Err(e) => app.error = Some(e.to_string()),
    }
}

/// The drawing of `part` at the place typed in the open Move part editor.
pub fn preview_of(app: &SimpleSimApp, part: PartId) -> Option<Arc<PartDisplay>> {
    match app.setup.editor.as_ref() {
        Some(Editor::MovePart(m)) if m.part == part => m.preview().cloned(),
        _ => None,
    }
}

/// Says why the joints of a study could not be found.
pub fn show_problems(app: &mut SimpleSimApp, problems: &[String]) {
    if !problems.is_empty() {
        app.error = Some(problems.join(" "));
    }
}

/// What the view shows for an assembly.
pub struct Shown {
    /// The parts to draw.
    pub scene: AssemblyScene,
    /// A note for the middle of the view (`true`: a problem).
    pub message: Option<(String, bool)>,
}

/// The scene of the active study now, or `None` when it has one part.
pub fn shown(app: &SimpleSimApp) -> Option<Shown> {
    // The bodies of a file being imported, before they are parts.
    if let Some(choice) = &app.setup.choose_bodies {
        return Some(Shown {
            scene: choice.scene(),
            message: None,
        });
    }
    let project = app.doc.project();
    let mut all = assembly_parts(project, app.doc.active_study());
    // A study with a shell or beams is drawn as a scene too, also with one part.
    if crate::thin_scene::in_use(app) {
        if all.is_empty() {
            all = (app
                .doc
                .active_study()
                .map(Study::parts)
                .unwrap_or_default()
                .into_iter())
            .filter(|id| project.part(*id).is_some())
            .collect();
        }
        all.extend(
            (crate::thin_scene::frames(app).iter()).map(|f| crate::thin_scene::frame_part(f.id)),
        );
    }
    if all.is_empty() && !crate::thin_scene::in_use(app) {
        return None;
    }
    let mut ready = Vec::new();
    let mut message = None;
    for id in &all {
        let typed = preview_of(app, *id);
        let thin = app.thin.get(*id).map(|d| PartState::Ready(Arc::clone(d)));
        match typed
            .map(PartState::Ready)
            .or(thin)
            .as_ref()
            .or_else(|| app.parts.get(*id))
        {
            Some(PartState::Ready(display)) => ready.push((*id, Arc::clone(display))),
            Some(PartState::Failed(why)) => message = Some((why.clone(), true)),
            _ => message = Some(("Reading the parts…".to_string(), false)),
        }
    }
    let boxes: Vec<_> = ready
        .iter()
        .map(|(_, d)| d.bounding_box().unwrap_or_default())
        .collect();
    // The Measure tool's edges and corners are drawn at the parts' own places.
    let amount = if app.view.measure.is_some() {
        0.0
    } else {
        app.view.parts_view.explode
    };
    let offsets = explode_offsets(&boxes, amount);
    let view = &app.view.parts_view;
    let parts: Vec<ScenePart> = ready
        .into_iter()
        .zip(offsets)
        .filter(|((id, _), _)| !view.hidden.contains(id))
        .map(|((id, display), offset)| ScenePart {
            id,
            display,
            offset,
            see_through: view.see_through.contains(&id),
        })
        .collect();
    if parts.is_empty() && !all.is_empty() && message.is_none() {
        message = Some((
            "All parts are hidden. Right-click a part in the work tree and choose Show all."
                .to_string(),
            false,
        ));
    }
    Some(Shown {
        scene: AssemblyScene { parts, all },
        message,
    })
}

/// The fixture and load symbols of the shown parts, moved with them.
pub fn symbols(project: &Project, study: &Study, scene: &AssemblyScene) -> Vec<Symbol> {
    let mut out = Vec::new();
    for part in &scene.parts {
        let frame = simplesim_core::FrameId(part.id.0);
        let mut own = if project.part(part.id).is_some() {
            symbols_for(project, study, part.id, &part.display)
        } else {
            crate::view3d::symbols::frame_symbols(project, study, frame)
        };
        for symbol in &mut own {
            symbol.anchor += part.offset;
        }
        out.append(&mut own);
    }
    out
}

/// A material dragged from the Materials tab and dropped on a part in the 3D view.
pub fn drop_material(
    app: &mut SimpleSimApp,
    ui: &mut egui::Ui,
    response: &egui::Response,
    area: egui::Rect,
) {
    let Some(material) = response.dnd_release_payload::<Material>() else {
        return;
    };
    let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    let at = (pointer - area.center()) / (area.size() * 0.5);
    let aspect = (area.width() / area.height().max(1.0)).max(1e-3);
    let (origin, dir) = app.view.camera.ray(glam::Vec2::new(at.x, -at.y), aspect);
    let plane = app.view.section_plane();
    let part = match &app.view.assembly {
        Some(scene) => scene
            .pick(origin, dir, plane.as_ref(), None, &Default::default())
            .map(|hit| hit.0),
        None => shown_part(app.doc.project(), app.doc.active_study()).filter(|id| {
            matches!(app.parts.get(*id), Some(PartState::Ready(d))
                if d.pick_filtered(origin, dir, plane.as_ref(), &Default::default()).is_some())
        }),
    };
    if let Some(part) = part {
        crate::part_material::assign_in_app(app, part, Some(&material));
    }
}

/// The first part of each loose piece of the active study (not joined, connected or
/// held), when the run would be stopped by it.
pub fn loose_parts(app: &SimpleSimApp) -> Vec<PartId> {
    let project = app.doc.project();
    let Some(study) = app.doc.active_study() else {
        return Vec::new();
    };
    if assembly_parts(project, Some(study)).is_empty() {
        return Vec::new();
    }
    simplesim_core::assembly::loose_parts(project, study.id)
        .iter()
        .flatten()
        .copied()
        .collect()
}

/// In the message box of a stopped run: a "Select 'Lid'" button for each loose part the
/// message names. True when one was clicked.
pub fn loose_buttons(app: &mut SimpleSimApp, ui: &mut egui::Ui, message: &str) -> bool {
    let mut clicked = None;
    for part in loose_parts(app) {
        let Some(name) = app.doc.project().part(part).map(|p| p.name.clone()) else {
            continue;
        };
        if message.contains(&format!("'{name}' is not held"))
            && ui.button(format!("Select '{name}'")).clicked()
        {
            clicked = Some(part);
        }
    }
    if let Some(part) = clicked {
        select_next(app, &[part]);
    }
    clicked.is_some()
}

/// Selects the next of `parts` (the first when none of them is selected) and shows it.
pub fn select_next(app: &mut SimpleSimApp, parts: &[PartId]) {
    let next = parts
        .iter()
        .position(|p| app.view.lit_part == Some(*p))
        .map_or(0, |i| (i + 1) % parts.len());
    if let Some(part) = parts.get(next) {
        app.view.lit_part = Some(*part);
        app.view.parts_view.hidden.remove(part);
    }
}
