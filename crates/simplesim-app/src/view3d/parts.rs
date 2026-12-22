//! Display meshes of the project's parts, made on a background thread.
//!
//! The project file stores each part's STEP file, not its drawing. When a part appears
//! (a project is opened, or a part is added or restored by undo) its STEP bytes are read
//! again with `simplesim_mesh::split::import_part`, so divided faces are drawn and picked
//! as their pieces, and the resulting display mesh is kept here, beside the document,
//! never inside the project.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use simplesim_core::run::DisplayMesh;
use simplesim_core::split::PartDivision;
use simplesim_core::{Part, PartId, Project, Study};

use super::scene::PartDisplay;

/// Where a part's display mesh is.
#[derive(Debug, Clone)]
pub enum PartState {
    /// Still being read from the CAD file.
    Loading,
    /// Ready to draw.
    Ready(Arc<PartDisplay>),
    /// The CAD file could not be read; the text says why, in plain English.
    Failed(String),
}

/// What a part's drawing depends on: its CAD file, which body of it the part is, where it
/// was moved to, and how split lines divide its faces.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnFrom {
    sha256: String,
    body: Option<u32>,
    placement: Option<simplesim_core::Placement>,
    division: Option<Arc<PartDivision>>,
}

impl DrawnFrom {
    /// The state of `part` now.
    pub fn of(part: &Part) -> Self {
        Self {
            sha256: part.step.sha256.clone(),
            body: part.body.as_ref().map(|b| b.index),
            placement: part.placement,
            division: part.division.clone(),
        }
    }

    /// True while the drawing still fits `part`.
    pub fn fits(&self, part: &Part) -> bool {
        let same_division = match (&self.division, &part.division) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (a, b) => a.is_none() && b.is_none(),
        };
        self.sha256 == part.step.sha256
            && self.body == part.body.as_ref().map(|b| b.index)
            && self.placement == part.placement
            && same_division
    }
}

struct Entry {
    from: DrawnFrom,
    state: PartState,
}

type Finished = (PartId, DrawnFrom, Result<Arc<DisplayMesh>, String>);

/// The display meshes of all parts of the open project.
pub struct PartDisplays {
    entries: HashMap<PartId, Entry>,
    tx: Sender<Finished>,
    rx: Receiver<Finished>,
}

impl Default for PartDisplays {
    fn default() -> Self {
        Self::new()
    }
}

/// The part the 3D view shows for `study`: its part, or else the project's first part.
pub fn shown_part(project: &Project, study: Option<&Study>) -> Option<PartId> {
    study
        .and_then(|s| s.part)
        .filter(|p| project.part(*p).is_some())
        .or_else(|| project.parts.first().map(|p| p.id))
}

impl PartDisplays {
    /// An empty set.
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            entries: HashMap::new(),
            tx,
            rx,
        }
    }

    /// Starts reading every part that has no display mesh yet (or whose file or split
    /// lines changed) and
    /// forgets parts that are gone. Call every frame; it only does work when needed.
    /// `ctx` is woken when a part finishes.
    pub fn sync(&mut self, project: &Project, ctx: &egui::Context) {
        self.entries
            .retain(|id, _| project.parts.iter().any(|p| p.id == *id));
        for part in &project.parts {
            let current = self
                .entries
                .get(&part.id)
                .is_some_and(|e| e.from.fits(part));
            if current {
                continue;
            }
            let state = if part.step.bytes.is_empty() {
                PartState::Failed(format!(
                    "Part '{}' has no CAD data, so it cannot be shown. Add the STEP file again.",
                    part.name
                ))
            } else {
                let tx = self.tx.clone();
                let ctx = ctx.clone();
                let (id, from, copy) = (part.id, DrawnFrom::of(part), part.clone());
                let spawned = std::thread::Builder::new()
                    .name("part-display".into())
                    .spawn(move || {
                        let result = simplesim_mesh::split::import_part(&copy)
                            .map(|p| Arc::new(p.display))
                            .map_err(|e| {
                                format!("The part could not be read for the 3D view. {e}")
                            });
                        let _ = tx.send((id, from, result));
                        ctx.request_repaint();
                    });
                match spawned {
                    Ok(_) => PartState::Loading,
                    Err(e) => PartState::Failed(format!("Could not start reading the part: {e}")),
                }
            };
            self.entries.insert(
                part.id,
                Entry {
                    from: DrawnFrom::of(part),
                    state,
                },
            );
        }
    }

    /// Takes finished background work. Returns true if anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok((id, from, result)) = self.rx.try_recv() {
            if let Some(entry) = self.entries.get_mut(&id) {
                // Ignore an answer for a file or split that has since been replaced.
                if entry.from == from {
                    entry.state = match result {
                        Ok(mesh) => PartState::Ready(Arc::new(PartDisplay::new(mesh))),
                        Err(message) => PartState::Failed(message),
                    };
                    changed = true;
                }
            }
        }
        changed
    }

    /// The state of a part, if it is known.
    pub fn get(&self, id: PartId) -> Option<&PartState> {
        self.entries.get(&id).map(|e| &e.state)
    }

    /// True while any part is still being read.
    pub fn is_loading(&self) -> bool {
        self.entries
            .values()
            .any(|e| matches!(e.state, PartState::Loading))
    }

    /// Records an already-made display mesh for a part (used by the screenshot command and
    /// tests, where the mesh came from the same import).
    pub fn insert_ready(&mut self, project: &Project, id: PartId, mesh: Arc<DisplayMesh>) {
        if let Some(part) = project.part(id) {
            self.entries.insert(
                id,
                Entry {
                    from: DrawnFrom::of(part),
                    state: PartState::Ready(Arc::new(PartDisplay::new(mesh))),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::{Command, Session, StepFile};

    fn project_with_part(bytes: Vec<u8>) -> (Project, PartId) {
        let mut s = Session::new(Project::new("t"));
        let created = s
            .apply(Command::AddPart {
                name: "P".into(),
                step: StepFile::new("p.step", bytes),
                faces: vec![],
                edges: Vec::new(),
            })
            .unwrap();
        (s.project().clone(), PartId(created.created[0]))
    }

    #[test]
    fn a_part_without_cad_data_fails_in_plain_english() {
        let (project, id) = project_with_part(Vec::new());
        let mut parts = PartDisplays::new();
        parts.sync(&project, &egui::Context::default());
        match parts.get(id) {
            Some(PartState::Failed(m)) => assert!(m.contains("Add the STEP file again")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn ready_parts_are_kept_until_the_part_goes_away() {
        let (project, id) = project_with_part(b"x".to_vec());
        let mut parts = PartDisplays::new();
        parts.insert_ready(&project, id, Arc::new(DisplayMesh::default()));
        parts.sync(&project, &egui::Context::default());
        assert!(matches!(parts.get(id), Some(PartState::Ready(_))));
        parts.sync(&Project::new("empty"), &egui::Context::default());
        assert!(parts.get(id).is_none());
    }

    #[test]
    fn shown_part_prefers_the_study_part_then_the_first_part() {
        let (project, id) = project_with_part(b"x".to_vec());
        assert_eq!(shown_part(&project, None), Some(id));
        assert_eq!(shown_part(&Project::new("e"), None), None);
    }
}
