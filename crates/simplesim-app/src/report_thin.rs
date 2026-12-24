//! The report's set-up pictures of a study with shells or beams (0.9.6, issue #372): sheets
//! with their thickness and beams with their cross-section, as the window draws them.

use std::sync::Arc;

use simplesim_core::{FixtureId, LoadId, PartId, Project, Study};

use crate::parts_scene;
use crate::thin_scene::frame_part;
use crate::view3d::thin::{frame_display, sheet_display};
use crate::view3d::{AssemblyScene, PartDisplay, ScenePart, Symbol};

/// The parts and frames of the study as they are drawn.
pub(crate) fn parts(project: &Project, study: &Study) -> Vec<(PartId, Arc<PartDisplay>)> {
    let solids = (study.parts().into_iter()).filter_map(|id| {
        let part = project.part(id)?;
        let cad = simplesim_mesh::split::import_part(part).ok()?.display;
        let mesh = match &part.shell {
            Some(shell) => sheet_display(shell, &cad),
            None => cad,
        };
        Some((id, Arc::new(PartDisplay::new(Arc::new(mesh)))))
    });
    let frames = (study.frames().iter()).filter_map(|id| {
        let mesh = frame_display(project, project.frame(*id)?, false);
        Some((frame_part(*id), Arc::new(PartDisplay::new(Arc::new(mesh)))))
    });
    solids.chain(frames).collect()
}

/// The scene of [`parts`].
pub(crate) fn scene(parts: &[(PartId, Arc<PartDisplay>)]) -> AssemblyScene {
    AssemblyScene {
        parts: (parts.iter())
            .map(|(id, display)| ScenePart {
                id: *id,
                display: Arc::clone(display),
                offset: glam::Vec3::ZERO,
                see_through: false,
            })
            .collect(),
        all: parts.iter().map(|p| p.0).collect(),
    }
}

/// The symbols of the fixtures and loads that are asked for.
pub(crate) fn symbols(
    project: &Project,
    study: &Study,
    scene: &AssemblyScene,
    fixture: &dyn Fn(FixtureId) -> bool,
    load: &dyn Fn(LoadId) -> bool,
) -> Vec<Symbol> {
    // The others are switched off in a copy of the project.
    let mut only = project.clone();
    for cell in &mut only.fixture_cells {
        cell.fixtures.retain(|f| fixture(f.id));
    }
    for cell in &mut only.load_cells {
        cell.loads.retain(|l| load(l.id));
    }
    parts_scene::symbols(&only, study, scene)
}
