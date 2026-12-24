//! What the 3D view draws for shells and beams (0.9.6). A study with a shell or with beams is
//! drawn as a scene of several "parts": sheets with their thickness, and every frame of beams
//! as one more part whose "faces" are its beams and points (see [`crate::view3d::thin`]).
//! A frame's stand-in part id is its own id: parts and frames never share a number.

use std::collections::BTreeMap;
use std::sync::Arc;

use simplesim_core::cross_section::SectionShape;
use simplesim_core::{BeamFrame, FrameId, PartId, Project, Shell, Study};

use crate::app::SimpleSimApp;
use crate::editors::Editor;
use crate::view3d::thin::{frame_display, sheet_display};
use crate::view3d::{PartDisplay, PartState};

/// The stand-in part id of a frame.
pub fn frame_part(frame: FrameId) -> PartId {
    PartId(frame.0)
}

#[derive(PartialEq)]
enum Made {
    Sheet(usize, Shell),
    Frame(Box<BeamFrame>, Vec<Option<SectionShape>>, bool),
}

/// The drawings made so far, kept until what they are made from changes.
#[derive(Default)]
pub struct ThinCache {
    entries: BTreeMap<PartId, (Made, Arc<PartDisplay>)>,
}

impl ThinCache {
    /// The drawing of a sheet or a frame, when there is one.
    pub fn get(&self, id: PartId) -> Option<&Arc<PartDisplay>> {
        self.entries.get(&id).map(|(_, d)| d)
    }
}

/// The frames the view shows, as they are drawn: those of the active study, with the one
/// being edited as it is in the editor.
pub fn frames(app: &SimpleSimApp) -> Vec<BeamFrame> {
    let project = app.doc.project();
    let study = app.doc.active_study();
    if study.is_some_and(|s| s.dimension.is_2d()) {
        return Vec::new();
    }
    // A project without a study can have beams being drawn.
    let id = study.map(|s| s.id);
    let draft = match &app.setup.editor {
        Some(Editor::Beams(e)) if e.study == id => Some(&e.draft),
        _ => None,
    };
    // While a cross-section is made, the drawing waits behind it.
    let draft = draft.or(match app.setup.suspended.as_deref() {
        Some(Editor::Beams(e)) if e.study == id => Some(&e.draft),
        _ => None,
    });
    let mut out: Vec<BeamFrame> = (study.map(Study::frames).unwrap_or_default().iter())
        .filter_map(|id| project.frame(*id))
        .map(|f| match draft {
            Some(d) if d.id == f.id => d.clone(),
            _ => f.clone(),
        })
        .collect();
    if let Some(d) = draft
        && !out.iter().any(|f| f.id == d.id)
    {
        out.push(d.clone());
    }
    out
}

/// True when the study has a shell or beams (also beams being drawn).
pub fn in_use(app: &SimpleSimApp) -> bool {
    let project = app.doc.project();
    let Some(study) = app.doc.active_study() else {
        return matches!(app.setup.editor, Some(Editor::Beams(_)));
    };
    if study.dimension.is_2d() {
        return false;
    }
    has_shell(project, study)
        || !study.frames().is_empty()
        || matches!(app.setup.editor, Some(Editor::Beams(_)))
}

/// True when a part of the study is calculated as a shell.
pub fn has_shell(project: &Project, study: &Study) -> bool {
    study.parts().iter().any(|p| project.is_shell(*p))
}

/// True while the CAD shape of a shell part must be shown instead of the sheet: faces or
/// edges of it are being picked.
fn picks_on_cad(app: &SimpleSimApp, part: PartId) -> bool {
    match &app.setup.editor {
        Some(Editor::Shell(e)) => e.part == part,
        Some(e) => e.edge_picks().is_some() && e.part() == Some(part),
        None => app.view.measure.is_some(),
    }
}

/// Brings the drawings up to date. Call every frame, before the view is drawn.
pub fn sync(app: &mut SimpleSimApp) {
    let mut wanted: BTreeMap<PartId, Made> = BTreeMap::new();
    let project = app.doc.project();
    let study = app.doc.active_study().filter(|s| !s.dimension.is_2d());
    let mut cad: BTreeMap<PartId, Arc<PartDisplay>> = BTreeMap::new();
    for id in study.map(Study::parts).unwrap_or_default() {
        let Some(shell) = project.part(id).and_then(|p| p.shell.as_ref()) else {
            continue;
        };
        if picks_on_cad(app, id) {
            continue;
        }
        if let Some(PartState::Ready(d)) = app.parts.get(id) {
            wanted.insert(
                id,
                Made::Sheet(Arc::as_ptr(&d.mesh) as usize, shell.clone()),
            );
            cad.insert(id, Arc::clone(d));
        }
    }
    // Points are marked while they can be picked.
    let markers = app
        .setup
        .editor
        .as_ref()
        .is_some_and(|e| matches!(e, Editor::Beams(_)) || e.frame_picks().is_some());
    for frame in frames(app) {
        let shapes = (frame.beams.iter())
            .map(|b| {
                b.section
                    .and_then(|s| project.cross_section(s))
                    .map(|s| s.shape)
            })
            .collect();
        wanted.insert(
            frame_part(frame.id),
            Made::Frame(Box::new(frame), shapes, markers),
        );
    }
    let mut old = std::mem::take(&mut app.thin.entries);
    for (id, key) in wanted {
        let display = match old.remove(&id) {
            Some((k, d)) if k == key => d,
            _ => {
                let mesh = match &key {
                    Made::Sheet(_, shell) => match cad.get(&id) {
                        Some(d) => sheet_display(shell, &d.mesh),
                        None => continue,
                    },
                    Made::Frame(frame, _, markers) => {
                        frame_display(app.doc.project(), frame, *markers)
                    }
                };
                Arc::new(PartDisplay::new(Arc::new(mesh)))
            }
        };
        app.thin.entries.insert(id, (key, display));
    }
}
