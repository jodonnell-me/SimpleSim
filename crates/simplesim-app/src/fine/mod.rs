//! Fine models in the window (0.9.5, `docs/UI.md`, "0.9.5 — owner decisions 2026-12-23"):
//! the results of each fine model, running one, opening its results and the ways to start
//! one ("Look closer here", "Add fine model").
//!
//! The editor is [`crate::editors::fine_model`], the work tree folder [`tree`], the box in
//! the 3D view [`box_view`] and the part of the Results tab [`panel`].
//!
//! # What is kept, and for how long
//! * The results of each fine model, in memory, by [`FineModelId`]. They are current while
//!   their fingerprint is that of the fine model (`fine_model::results_are_current`).
//! * A full run at high quality of a study that is set to draft. It is **not** the study's
//!   result: it lies beside the study, is given to later fine models of the study and is
//!   dropped when it is out of date.
//! * A full run with the study's own settings goes into the [`crate::results::ResultsStore`]
//!   as the study's results.
//!
//! Nothing here starts a run by itself.

pub mod box_view;
pub mod crop;
pub mod larger;
pub mod panel;
pub mod side;
pub mod table;
#[cfg(test)]
mod tests;
pub mod tree;
pub mod view;
#[cfg(test)]
mod view_tests;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use simplesim_core::fine_model::{self, suggest_box_around_faces, suggest_box_around_point};
use simplesim_core::fine_results::FineOutcome;
use simplesim_core::run::{Point, RunResults, bounds_of, study_inputs_hash};
use simplesim_core::{Command, FaceId, FineBox, FineModelId, PartId, Project, Study, StudyId};
use simplesim_solver::{FineStudyRun, FullRunKind, RunError};

use crate::app::{RightTab, SimpleSimApp};
use crate::editors::{self, Editor};
use crate::status::UiStudyStatus;
use crate::view3d::PartState;

/// Shown over the results of a fine model when something it depends on changed.
pub const OUT_OF_DATE: &str = "Out of date \u{2013} run the fine model to update";
/// The line about a draft full study, before a run.
pub const DRAFT_NOTE: &str = "The full study is set to draft quality. A run of it at high \
     quality is made first, for this fine model only.";
/// The words on every "Look closer here" entry.
pub const LOOK_CLOSER: &str = "Look closer here";

/// The latest results of one fine model.
#[derive(Debug, Clone)]
pub struct StoredFine {
    /// The fields on the fine mesh. `study` is the full study.
    pub results: Arc<RunResults>,
    /// What became of the loads and fixtures, the cut check, the table and the notes.
    pub outcome: Arc<FineOutcome>,
    /// The run of the full study that drove it (for the comparison).
    pub full: Option<Arc<RunResults>>,
    /// Whose that run is.
    pub full_run: FullRunKind,
    /// `RunResults::inputs_hash` of that run.
    pub full_inputs_hash: String,
    /// The sentence that the full study ran first; `None` when it did not.
    pub message: Option<String>,
}

/// A high-quality run of a draft study, beside the study.
#[derive(Debug)]
struct HighRun {
    results: Arc<RunResults>,
    /// The study's own fingerprint when the run was last found current.
    checked: Option<String>,
}

/// What the window keeps about fine models (not saved in the project).
#[derive(Debug, Default)]
pub struct FineState {
    runs: HashMap<FineModelId, StoredFine>,
    high: HashMap<StudyId, HighRun>,
    failed: HashSet<FineModelId>,
    /// The fine model whose results are on screen.
    pub viewing: Option<FineModelId>,
    /// The switch is on "Full part": the full run that drove it is shown, not the fine area.
    pub full_part: bool,
    /// Fit the whole part once it is drawn again ("Make the area larger").
    fit_part: bool,
    /// What was on screen when the camera was last looked after ([`view::after_sync`]).
    view_key: view::ViewKey,
}

impl FineState {
    /// The latest results of a fine model (they may be out of date).
    pub fn results(&self, id: FineModelId) -> Option<&StoredFine> {
        self.runs.get(&id)
    }

    /// The results of a fine model when they are those of the model as it is now.
    pub fn current(&self, project: &Project, id: FineModelId) -> Option<&StoredFine> {
        self.results(id)
            .filter(|r| fine_model::results_are_current(project, id, &r.results))
    }

    /// The high-quality run kept beside a draft study.
    pub fn high_quality(&self, study: StudyId) -> Option<&Arc<RunResults>> {
        self.high.get(&study).map(|h| &h.results)
    }

    /// Whether the last run of this fine model failed.
    pub fn has_failed(&self, id: FineModelId) -> bool {
        self.failed.contains(&id)
    }

    /// Forgets everything (another project was opened or started).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Drops what belongs to deleted fine models and studies, and high-quality runs that
    /// are out of date.
    pub fn prune(&mut self, project: &Project) {
        self.runs.retain(|id, _| project.fine_model(*id).is_some());
        self.failed.retain(|id| project.fine_model(*id).is_some());
        self.high.retain(|study, high| {
            let Some(own) = study_inputs_hash(project, *study) else {
                return false;
            };
            if high.checked.as_ref() == Some(&own) {
                return true;
            }
            let wanted = fine_model::at_high_quality(project, *study)
                .and_then(|p| study_inputs_hash(&p, *study));
            let current = wanted.as_ref() == Some(&high.results.inputs_hash);
            high.checked = current.then_some(own);
            current
        });
        if self
            .viewing
            .is_some_and(|id| project.fine_model(id).is_none())
        {
            self.viewing = None;
        }
    }
}

/// What of a fine model is on screen.
pub(crate) struct Shown {
    pub model: FineModelId,
    /// The fine model's results, or the full run that drove it ("Full part").
    pub results: Arc<RunResults>,
    /// With the full run: the fingerprint of the fine model's run.
    pub full: Option<String>,
    /// The full run, whose size of movement sets the scale of the deformed shape.
    pub scale_from: Option<Arc<RunResults>>,
}

/// The fine model on screen and what of it. A model of another study than the active one
/// stops being shown.
pub(crate) fn shown(
    state: &mut FineState,
    project: &Project,
    active: Option<StudyId>,
) -> Option<Shown> {
    state.prune(project);
    let id = state.viewing?;
    if project.fine_model(id).map(|(s, _)| s.id) != active {
        state.viewing = None;
        return None;
    }
    let full_part = state.full_part;
    let stored = state.results(id)?;
    let (results, full) = match &stored.full {
        Some(full) if full_part => (Arc::clone(full), Some(stored.results.inputs_hash.clone())),
        _ => (Arc::clone(&stored.results), None),
    };
    Some(Shown {
        model: id,
        results,
        full,
        scale_from: stored.full.clone(),
    })
}

/// Why this study cannot have a new fine model, in plain English; `None` when it can.
pub fn refusal(project: &Project, study: &Study) -> Option<String> {
    fine_model::refusal(project, study).or_else(|| {
        study.part.is_none().then(|| {
            format!(
                "Study '{}' has no part yet. Choose its part first.",
                study.name
            )
        })
    })
}

/// The status of a fine model, in the words used for studies.
pub fn status(app: &SimpleSimApp, id: FineModelId) -> UiStudyStatus {
    if app.run.running_fine() == Some(id) {
        UiStudyStatus::Running
    } else if app.fine.has_failed(id) {
        UiStudyStatus::Failed
    } else if app.fine.current(app.doc.project(), id).is_some() {
        UiStudyStatus::UpToDate
    } else {
        UiStudyStatus::NeedsReRun
    }
}

/// The warning of a fine model whose current results fail the cut check.
pub fn cut_warning(app: &SimpleSimApp, id: FineModelId) -> Option<String> {
    let project = app.doc.project();
    let (_, model) = project.fine_model(id)?;
    app.fine
        .current(project, id)?
        .outcome
        .cut_check
        .warning(model)
}

/// The finished runs of a study that a fine model may use.
fn full_runs(app: &SimpleSimApp, study: StudyId) -> Vec<Arc<RunResults>> {
    let own = app.store.get(study).map(|r| Arc::clone(&r.results));
    own.into_iter()
        .chain(app.fine.high_quality(study).cloned())
        .collect()
}

/// Whether a run of this fine model has to run the full study first.
pub fn needs_full_run(app: &SimpleSimApp, id: FineModelId) -> bool {
    let project = app.doc.project();
    let Some(study) = project.fine_model(id).map(|(s, _)| s.id) else {
        return false;
    };
    let wanted = if fine_model::full_study_is_draft(project, study) {
        fine_model::at_high_quality(project, study).and_then(|p| study_inputs_hash(&p, study))
    } else {
        study_inputs_hash(project, study)
    };
    !full_runs(app, study)
        .iter()
        .any(|r| Some(&r.inputs_hash) == wanted.as_ref())
}

/// Runs a fine model, its full study first when that has no current results.
pub fn run(app: &mut SimpleSimApp, id: FineModelId) {
    let Some((study, _)) = app.doc.project().fine_model(id) else {
        return;
    };
    let study = study.id;
    if app.design.is_running() {
        app.error = Some(crate::design::BUSY.into());
        return;
    }
    let first = needs_full_run(app, id);
    let full = full_runs(app, study);
    match app.run.start_fine(app.doc.project(), id, full) {
        Ok(()) => {
            app.fine.failed.remove(&id);
            app.status_note = if first {
                "Running the full study first, then the fine model".into()
            } else {
                "Running the fine model".into()
            };
        }
        Err(message) => app.error = Some(message),
    }
}

/// Takes what a run of a fine model gave.
pub(crate) fn finished(app: &mut SimpleSimApp, model: FineModelId, run: FineStudyRun) {
    let message = run.message;
    // A full run that finished is kept, also when the fine model then did not.
    if let Some(new) = run.new_full
        && app.doc.project().study(new.results.study).is_some()
    {
        let study = new.results.study;
        let seconds = new.results.mesh_seconds + new.results.solve_seconds;
        let took = Duration::try_from_secs_f64(seconds).unwrap_or_default();
        let results = Arc::new(new.results);
        match new.kind {
            FullRunKind::Own => {
                app.store.insert(study, results, took);
                app.recovery.request_write();
            }
            FullRunKind::HighQuality => {
                app.fine.high.insert(
                    study,
                    HighRun {
                        results,
                        checked: None,
                    },
                );
            }
        }
    }
    match run.result {
        Ok(done) => {
            let Some(study) = app.doc.project().fine_model(model).map(|(s, _)| s.id) else {
                app.status_note = "The fine model was deleted while it ran.".into();
                return;
            };
            let full = full_runs(app, study)
                .into_iter()
                .find(|r| r.inputs_hash == done.full_inputs_hash);
            app.status_note = message
                .clone()
                .unwrap_or_else(|| "Fine model run finished".into());
            app.fine.runs.insert(
                model,
                StoredFine {
                    results: Arc::new(done.results),
                    outcome: Arc::new(done.outcome),
                    full,
                    full_run: done.full_run,
                    full_inputs_hash: done.full_inputs_hash,
                    message,
                },
            );
            if app.doc.active_study().is_some_and(|s| s.id == study) {
                open_results(app, model);
            }
        }
        Err(RunError::Cancelled) => {
            app.status_note = "Run cancelled".into();
        }
        Err(e) => {
            if app.doc.project().fine_model(model).is_some() {
                app.fine.failed.insert(model);
            }
            app.status_note = message.unwrap_or_else(|| "The run failed".into());
            app.error = Some(e.to_string());
        }
    }
}

/// Shows the results of a fine model (on its fine mesh).
pub fn open_results(app: &mut SimpleSimApp, id: FineModelId) {
    let Some((study, model)) = app.doc.project().fine_model(id) else {
        return;
    };
    if app.fine.results(id).is_none() {
        app.status_note = format!("'{}' has no results yet. Press Run.", model.name);
        return;
    }
    let study = study.id;
    app.doc.set_active_study(study);
    app.design.viewing = None;
    app.compare.leave();
    app.fine.viewing = Some(id);
    app.fine.full_part = false;
    app.right_tab = RightTab::Results;
}

/// Goes back to the results of the full study.
pub fn close_results(app: &mut SimpleSimApp) {
    app.fine.viewing = None;
}

/// The lowest and highest corner of the active study's part (mm).
pub(crate) fn part_bounds(app: &SimpleSimApp) -> Option<(Point, Point)> {
    let part = app.doc.active_study()?.part?;
    match app.parts.get(part) {
        Some(PartState::Ready(display)) => display.mesh.bounds(),
        _ => None,
    }
}

/// The lowest and highest corner of each of these faces (mm).
fn face_bounds(app: &SimpleSimApp, part: PartId, faces: &[FaceId]) -> Vec<(Point, Point)> {
    let Some(PartState::Ready(display)) = app.parts.get(part) else {
        return Vec::new();
    };
    let mesh = &display.mesh;
    faces
        .iter()
        .filter_map(|face| {
            let points: Vec<Point> = (mesh.triangles.iter())
                .zip(&mesh.triangle_faces)
                .filter(|(_, f)| *f == face)
                .flat_map(|(t, _)| t.iter())
                .filter_map(|i| mesh.positions.get(*i as usize).copied())
                .collect();
            bounds_of(&points)
        })
        .collect()
}

/// The active study, when it can have a new fine model; else the reason is put in the
/// status line.
fn able_study(app: &mut SimpleSimApp) -> Option<StudyId> {
    let study = app.doc.active_study()?;
    match refusal(app.doc.project(), study) {
        Some(why) => {
            app.status_note = why;
            None
        }
        None => Some(study.id),
    }
}

/// Opens the editor for a new fine model of the active study with this box.
fn open_new(app: &mut SimpleSimApp, area: Option<FineBox>) {
    let Some(study) = able_study(app) else {
        return;
    };
    let Some(area) = area else {
        app.status_note = "The part is still being read. Try again in a moment.".into();
        return;
    };
    let bounds = part_bounds(app);
    let Some(editor) =
        editors::fine_model::FineModelEditor::new(app.doc.project(), study, area, bounds)
    else {
        return;
    };
    editors::show_editor(app, Editor::FineModel(Box::new(editor)));
}

/// "Look closer here" on a point of the results (a hot spot).
pub fn look_closer_point(app: &mut SimpleSimApp, point: Point) {
    let area = part_bounds(app).and_then(|b| suggest_box_around_point(point, b));
    open_new(app, area);
}

/// The suggested box round faces of the active study's part.
fn box_round_faces(app: &SimpleSimApp, faces: &[FaceId]) -> Option<FineBox> {
    let part = app.doc.active_study()?.part?;
    suggest_box_around_faces(&face_bounds(app, part, faces), part_bounds(app)?)
}

/// "Look closer here" on faces of the active study's part.
pub fn look_closer_faces(app: &mut SimpleSimApp, faces: &[FaceId]) {
    let area = box_round_faces(app, faces);
    open_new(app, area);
}

/// "Look closer here" beside the hint that the mesh is too coarse near `faces`: round them,
/// or round the `worst` place when the box would cover the whole part (a large face).
pub fn look_closer_hint(app: &mut SimpleSimApp, faces: &[FaceId], worst: Option<Point>) {
    let bounds = part_bounds(app);
    let area = box_round_faces(app, faces)
        .filter(|a| bounds.is_none_or(|b| !a.covers(b)))
        .or_else(|| suggest_box_around_point(worst?, bounds?));
    open_new(app, area);
}

/// "Add fine model" by hand: a box round the selected faces, else round the middle of the
/// part.
pub fn add(app: &mut SimpleSimApp, study: StudyId) {
    app.doc.set_active_study(study);
    let part = app.doc.active_study().and_then(|s| s.part);
    let picked: Vec<FaceId> = (app.setup.idle_selection.iter().copied())
        .filter(|_| app.setup.idle_part == part)
        .collect();
    if picked.is_empty() {
        let area = part_bounds(app).and_then(|b| {
            let middle = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
            suggest_box_around_point(middle, b)
        });
        open_new(app, area);
    } else {
        look_closer_faces(app, &picked);
    }
}

/// Opens the editor of an existing fine model.
pub fn edit(app: &mut SimpleSimApp, id: FineModelId) {
    let Some(study) = app.doc.project().fine_model(id).map(|(s, _)| s.id) else {
        return;
    };
    app.doc.set_active_study(study);
    let bounds = part_bounds(app);
    if let Some(editor) = editors::fine_model::FineModelEditor::edit(app.doc.project(), id, bounds)
    {
        editors::show_editor(app, Editor::FineModel(Box::new(editor)));
    }
}

/// Deletes a fine model (one undo step).
pub fn delete(app: &mut SimpleSimApp, id: FineModelId) {
    editors::apply_and_report(app, Command::Delete { id: id.0 });
}
