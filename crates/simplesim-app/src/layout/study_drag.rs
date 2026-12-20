//! What the study manager shows and does, without any drawing: the cells of every study
//! with their text and marks, the rules for dropping one cell onto another, and the actions
//! of the menus (link, copy, unlink, duplicate, rename, delete, open the editor). The window
//! code in `study_manager.rs` only draws this and passes the user's gestures on.
//!
//! Every change to the project goes through a [`Command`] on `app.doc`, so each drop or menu
//! choice is one undo step (`CLAUDE.md`, hard rule 3).

use simplesim_core::cells::{cell_summary, link_check, shared_with};
use simplesim_core::{CellKind, Command, Dimension, Project, Study, StudyId};

use crate::app::{RightTab, SimpleSimApp};
use crate::editors;
use crate::status::{Health, UiStudyStatus, derived_status, study_cells, ui_status_text};

/// What is carried while a cell is dragged: the study it comes from and which cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellDrag {
    /// The study the cell belongs to.
    pub study: StudyId,
    /// Which cell.
    pub cell: CellKind,
}

/// The mark in front of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// ✓ ready (for Results: up to date).
    Ready,
    /// ⚠ needs attention.
    Attention,
    /// ↻ the results are out of date.
    ReRun,
    /// — no run yet.
    NotRun,
    /// A run is going now (blue).
    Running,
    /// The last run failed (red).
    Failed,
}

/// One cell of a study column, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct CellModel {
    /// Which cell, or `None` for the Results cell (it is not linked or copied).
    pub kind: Option<CellKind>,
    /// Title: "Geometry", "Material", ….
    pub title: &'static str,
    /// One-line text next to the title ("Steel AISI 1020", "3 s", "Needs re-run").
    pub summary: String,
    /// The mark.
    pub mark: Mark,
    /// Names of the other studies that share this cell (empty if not shared).
    pub shared_with: Vec<String>,
    /// Text for the hover box.
    pub hover: String,
    /// Why Unlink is greyed (the text shown on hover), or `None` when it can be used.
    pub unlink_blocked: Option<&'static str>,
}

/// One study column, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnModel {
    /// The study.
    pub id: StudyId,
    /// Its name.
    pub name: String,
    /// "3D", "2D plane stress", "2D plane strain" or "2D axisym.".
    pub tag: &'static str,
    /// "Results up to date", "Needs re-run", ….
    pub status: &'static str,
    /// The six cells in order: Geometry, Material, Mesh, Fixtures, Loads, Results.
    pub cells: Vec<CellModel>,
}

/// The kind tag of a study ("3D", "2D plane stress", "2D plane strain", "2D axisym.").
pub fn kind_tag(dimension: &Dimension) -> &'static str {
    match dimension {
        Dimension::Solid3d => "3D",
        Dimension::PlaneStress { .. } => "2D plane stress",
        Dimension::PlaneStrain => "2D plane strain",
        Dimension::Axisymmetric => "2D axisym.",
    }
}

/// "3 s" for a run that took 3 seconds; "under 1 s" for a very short run.
pub fn took_text(took: std::time::Duration) -> String {
    let secs = took.as_secs_f64();
    if secs < 1.0 {
        "under 1 s".to_owned()
    } else if secs < 10.0 {
        format!("{secs:.1} s")
    } else {
        format!("{:.0} s", secs)
    }
}

const CELLS: [(CellKind, &str); 5] = [
    (CellKind::Geometry, "Geometry"),
    (CellKind::Material, "Material"),
    (CellKind::Mesh, "Mesh"),
    (CellKind::Fixtures, "Fixtures"),
    (CellKind::Loads, "Loads"),
];

fn names_of(project: &Project, ids: &[StudyId]) -> Vec<String> {
    ids.iter()
        .filter_map(|id| project.study(*id).map(|s| s.name.clone()))
        .collect()
}

/// "Shared with Study 2" or "Shared with A and B" or "Shared with A, B and C".
pub fn shared_text(names: &[String]) -> String {
    match names {
        [] => "Not shared".to_owned(),
        [one] => format!("Shared with {one}"),
        [rest @ .., last] => format!("Shared with {} and {last}", rest.join(", ")),
    }
}

/// "Linked from A" or "Linked to B, C": the direction of this cell's recorded links.
fn link_text(project: &Project, study: StudyId, kind: CellKind) -> Option<String> {
    let mut from = Vec::new();
    let mut to = Vec::new();
    for l in project.links.iter().filter(|l| l.cell == kind) {
        if l.to == study {
            from.push(l.from);
        } else if l.from == study {
            to.push(l.to);
        }
    }
    let list = |ids: &[StudyId]| {
        let names = names_of(project, ids);
        match names.as_slice() {
            [] => None,
            [one] => Some(one.clone()),
            [rest @ .., last] => Some(format!("{} and {last}", rest.join(", "))),
        }
    };
    let parts: Vec<String> = [
        list(&from).map(|n| format!("Linked from {n}")),
        list(&to).map(|n| format!("Linked to {n}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(". "))
}

fn column(app: &SimpleSimApp, study: &Study) -> ColumnModel {
    let project = app.doc.project();
    let status = derived_status(project, study, &app.run, &app.store);
    let health = study_cells(project, study, &app.run, &app.store);
    let mut cells = Vec::new();
    for (kind, title) in CELLS {
        let others = names_of(project, &shared_with(project, study.id, kind));
        let attention = health
            .iter()
            .find(|(t, _)| *t == title)
            .is_some_and(|(_, h)| *h == Health::NeedsAttention);
        // A linked cell shows its link by a coloured edge and arrow (`study_links`), not
        // by a mark.
        let mark = if attention {
            Mark::Attention
        } else {
            Mark::Ready
        };
        let summary = cell_summary(project, study.id, kind);
        let mut hover = format!("{title}: {summary}");
        if !others.is_empty() {
            hover.push_str(&format!("\n{}", shared_text(&others)));
            if let Some(text) = link_text(project, study.id, kind) {
                hover.push_str(&format!("\n{text}"));
            }
        }
        cells.push(CellModel {
            kind: Some(kind),
            title,
            summary,
            mark,
            shared_with: others,
            hover,
            unlink_blocked: unlink_blocked(project, study.id, kind),
        });
    }
    cells.push(results_cell(app, study, status));
    ColumnModel {
        id: study.id,
        name: study.name.clone(),
        tag: kind_tag(&study.dimension),
        status: ui_status_text(status),
        cells,
    }
}

fn results_cell(app: &SimpleSimApp, study: &Study, status: UiStudyStatus) -> CellModel {
    let (mark, summary) = match status {
        UiStudyStatus::UpToDate => (
            Mark::Ready,
            app.store
                .last_took(study.id)
                .map_or_else(|| "Up to date".to_owned(), took_text),
        ),
        UiStudyStatus::NeedsReRun if app.store.get(study.id).is_some() => {
            (Mark::ReRun, "Needs re-run".to_owned())
        }
        UiStudyStatus::NeedsReRun => (Mark::NotRun, "Not run".to_owned()),
        UiStudyStatus::Running => {
            let percent = (app.run.progress().fraction * 100.0).clamp(0.0, 100.0);
            (Mark::Running, format!("Running {percent:.0} %"))
        }
        UiStudyStatus::Failed => (Mark::Failed, "Failed".to_owned()),
    };
    let hover = match mark {
        Mark::Ready => format!("Results are up to date (run took {summary}). Click to show them."),
        Mark::ReRun => "The study changed since its last run. Run it again.".to_owned(),
        Mark::NotRun => "This study has not been run yet.".to_owned(),
        Mark::Running => "Running now.".to_owned(),
        _ => "The last run failed. See the message in the progress strip.".to_owned(),
    };
    CellModel {
        kind: None,
        title: "Results",
        summary,
        mark,
        shared_with: Vec::new(),
        hover,
        unlink_blocked: Some("Not shared"),
    }
}

/// The columns of the study manager, in project order.
pub fn columns(app: &SimpleSimApp) -> Vec<ColumnModel> {
    app.doc
        .project()
        .studies
        .iter()
        .map(|s| column(app, s))
        .collect()
}

/// What a drop would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Link the cell (share it).
    Link,
    /// Copy the cell.
    Copy,
    /// Not allowed; the text says why (shown on hover).
    Refused(String),
    /// Not a drop target at all: another row, or the cell's own study.
    Ignored,
}

/// Text for a Ctrl+drag of Geometry (also what `CopyCell` itself answers).
pub const GEOMETRY_COPY_TEXT: &str =
    "A part is shared between studies, not copied. Use link instead.";

/// Decides what dropping `payload` on the `cell` of study `to` does. `copy` is true while
/// Ctrl is held. The reason of a refusal is the text of `link_check`.
pub fn judge(
    project: &Project,
    payload: CellDrag,
    to: StudyId,
    cell: CellKind,
    copy: bool,
) -> Verdict {
    if cell != payload.cell || to == payload.study {
        return Verdict::Ignored;
    }
    if let Err(reason) = link_check(project, payload.study, to, cell) {
        return Verdict::Refused(reason);
    }
    if copy {
        if cell == CellKind::Geometry {
            return Verdict::Refused(GEOMETRY_COPY_TEXT.to_owned());
        }
        return Verdict::Copy;
    }
    if shared_with(project, payload.study, cell).contains(&to) {
        return Verdict::Refused("These two studies already share this cell.".to_owned());
    }
    Verdict::Link
}

/// Drops `payload` on the `cell` of study `to`: one undo step. Returns true when the
/// project changed. A refused or ignored drop does nothing; a failed command shows its
/// plain-English reason.
pub fn drop_cell(
    app: &mut SimpleSimApp,
    payload: CellDrag,
    to: StudyId,
    cell: CellKind,
    copy: bool,
) -> bool {
    let verdict = judge(app.doc.project(), payload, to, cell, copy);
    let command = match verdict {
        Verdict::Link => Command::LinkCell {
            from_study: payload.study,
            to_study: to,
            cell,
        },
        Verdict::Copy => Command::CopyCell {
            from_study: payload.study,
            to_study: to,
            cell,
        },
        Verdict::Refused(_) | Verdict::Ignored => return false,
    };
    match app.doc.apply(command) {
        Ok(outcome) => {
            app.status_note = outcome.description;
            true
        }
        Err(e) => {
            app.error = Some(e.to_string());
            false
        }
    }
}

/// Gives the study its own copy of a shared cell (right-click → Unlink).
pub fn unlink(app: &mut SimpleSimApp, study: StudyId, cell: CellKind) -> bool {
    match app.doc.apply(Command::UnlinkCell { study, cell }) {
        Ok(outcome) => {
            app.status_note = outcome.description;
            true
        }
        Err(e) => {
            app.error = Some(e.to_string());
            false
        }
    }
}

/// Why Unlink is greyed for this cell, or `None` when it can be used.
pub fn unlink_blocked(project: &Project, study: StudyId, cell: CellKind) -> Option<&'static str> {
    if shared_with(project, study, cell).is_empty() {
        Some("Not shared")
    } else if cell == CellKind::Geometry {
        Some("A part is shared between studies; it cannot be unlinked.")
    } else {
        None
    }
}

/// Adds a copy of the study named "<name> (copy)" and makes it the active study.
pub fn duplicate(app: &mut SimpleSimApp, study: StudyId) -> bool {
    let Some(name) = app.doc.project().study(study).map(|s| s.name.clone()) else {
        return false;
    };
    match app.doc.apply(Command::DuplicateStudy {
        study,
        name: format!("{name} (copy)"),
    }) {
        Ok(outcome) => {
            if let Some(id) = outcome.created.first() {
                app.doc.set_active_study(StudyId(*id));
            }
            app.status_note = outcome.description;
            true
        }
        Err(e) => {
            app.error = Some(e.to_string());
            false
        }
    }
}

/// Renames a study. A blank name changes nothing.
pub fn rename(app: &mut SimpleSimApp, study: StudyId, name: &str) -> bool {
    let name = name.trim();
    let unchanged = app
        .doc
        .project()
        .study(study)
        .is_none_or(|s| s.name == name);
    if name.is_empty() || unchanged {
        return false;
    }
    match app.doc.apply(Command::Rename {
        id: study.0,
        name: name.to_owned(),
    }) {
        Ok(outcome) => {
            app.status_note = outcome.description;
            true
        }
        Err(e) => {
            app.error = Some(e.to_string());
            false
        }
    }
}

/// Asks to delete a study: the question is shown by the manager. Refused, with a plain
/// message, when it is the only study.
pub fn request_delete(app: &mut SimpleSimApp, study: StudyId) {
    if app.doc.project().studies.len() <= 1 {
        app.error = Some(
            "This is the only study, so it cannot be deleted. Add another study first.".into(),
        );
        return;
    }
    app.studies.delete = Some(study);
}

/// The question for the delete window.
pub fn delete_question(project: &Project, study: StudyId) -> String {
    let name = project.study(study).map_or("", |s| s.name.as_str());
    format!("Delete study '{name}'? Its results are lost.")
}

/// The user answered Delete.
pub fn confirm_delete(app: &mut SimpleSimApp) -> bool {
    let Some(study) = app.studies.delete.take() else {
        return false;
    };
    if app.doc.project().studies.len() <= 1 {
        return false;
    }
    match app.doc.apply(Command::Delete { id: study.0 }) {
        Ok(outcome) => {
            app.status_note = outcome.description;
            true
        }
        Err(e) => {
            app.error = Some(e.to_string());
            false
        }
    }
}

/// Makes the study active and opens the editor of one of its cells (double-click).
/// `cell` is `None` for the Results cell.
pub fn open_cell(app: &mut SimpleSimApp, study: StudyId, cell: Option<CellKind>) {
    app.doc.set_active_study(study);
    let Some(s) = app.doc.project().study(study).cloned() else {
        return;
    };
    match cell {
        None => app.right_tab = RightTab::Results,
        Some(CellKind::Material) => {
            app.right_tab = RightTab::Materials;
            app.status_note = "Pick a material, then click Assign".into();
        }
        Some(CellKind::Mesh) => {
            let _ = editors::handle_action(app, crate::actions::Action::Mesh);
        }
        Some(CellKind::Geometry) => match s.section {
            Some(section) => editors::edit_item(app, section.0),
            None => {
                app.settings.tree_open = true;
                app.status_note = "The part is shown in the 3D view".into();
            }
        },
        Some(kind @ (CellKind::Fixtures | CellKind::Loads)) => {
            app.settings.tree_open = true;
            let project = app.doc.project();
            let ids: Vec<u64> = if kind == CellKind::Fixtures {
                project
                    .fixture_cell(s.fixture_cell)
                    .map(|c| c.fixtures.iter().map(|f| f.id.0).collect())
                    .unwrap_or_default()
            } else {
                project
                    .load_cell(s.load_cell)
                    .map(|c| c.loads.iter().map(|l| l.id.0).collect())
                    .unwrap_or_default()
            };
            match ids.as_slice() {
                [one] => editors::edit_item(app, *one),
                [] => {
                    app.status_note = format!("No {} yet. Add one from the toolbar.", {
                        if kind == CellKind::Fixtures {
                            "fixtures"
                        } else {
                            "loads"
                        }
                    })
                }
                _ => {
                    app.status_note = "Double-click an item in the work tree to edit it".to_owned();
                }
            }
        }
    }
}

/// What the manager remembers between frames. Nothing here is part of the project.
#[derive(Debug, Default)]
pub struct ManagerState {
    /// A study name being edited: which study and the text so far.
    pub rename: Option<(StudyId, String)>,
    /// A study waiting for the "Delete study?" answer.
    pub delete: Option<StudyId>,
    /// The flash a work tree click started (faces in the 3D view and a cell here).
    pub flash: Option<crate::layout::tree_clicks::Flash>,
}

#[cfg(test)]
#[path = "study_drag_tests.rs"]
mod tests;
