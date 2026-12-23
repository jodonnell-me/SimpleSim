//! How the split editors are opened and closed: from the work tree and the part's
//! right-click menu, from a load or fixture editor ("Split this face…", which keeps that
//! editor and brings it back), deleting a split, and the work done every frame.

use std::collections::BTreeSet;
use std::time::Duration;

use egui::{Align2, Context, Id, RichText, Ui, vec2};
use egui_phosphor::regular as icons;
use simplesim_core::{
    Command, DividedPart, EdgeId, FaceId, Part, PartId, Project, SectionId, SplitId,
};

use super::section::BgJob;
use super::{Editor, SplitLineEditor, SplitPointEditor, apply_and_report};
use crate::app::SimpleSimApp;

/// The name of the work tree folder.
pub const FOLDER: &str = "Split lines";

/// A calculation that follows the editor's entries: asked for with a key, run on another
/// thread one at a time, kept until the key changes.
pub struct Preview<K, T> {
    job: Option<(K, BgJob<Result<T, String>>)>,
    done: Option<(K, Result<T, String>)>,
}

impl<K, T> Default for Preview<K, T> {
    fn default() -> Self {
        Self {
            job: None,
            done: None,
        }
    }
}

impl<K: Clone + PartialEq, T: Send + 'static> Preview<K, T> {
    /// Collects a finished answer and starts work for `wanted` when it is not held and
    /// nothing is running. True while a job runs.
    pub fn sync<F>(&mut self, wanted: Option<K>, make: impl FnOnce(&K) -> F) -> bool
    where
        F: FnOnce() -> Result<T, String> + Send + 'static,
    {
        if let Some((key, job)) = self.job.take() {
            match job.poll() {
                Ok(Some(answer)) => self.done = Some((key, answer)),
                Ok(None) => self.job = Some((key, job)),
                Err(()) => {
                    self.done = Some((key, Err("Working out the split stopped.".into())));
                }
            }
        }
        if self.job.is_none()
            && let Some(key) = wanted
            && self.get(&key).is_none()
        {
            match BgJob::start("split-preview", make(&key)) {
                Some(job) => self.job = Some((key, job)),
                None => {
                    self.done = Some((key, Err("Could not start working out the split.".into())));
                }
            }
        }
        self.job.is_some()
    }

    /// The answer for this key, if it is ready.
    pub fn get(&self, key: &K) -> Option<&Result<T, String>> {
        self.done.as_ref().filter(|d| d.0 == *key).map(|d| &d.1)
    }

    /// True while a job runs.
    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }
}

/// Whether another split than `except` (on any part or 2D shape) has this name.
pub fn part_name_taken(project: &Project, except: Option<SplitId>, name: &str) -> bool {
    let lines = project.parts.iter().flat_map(|p| &p.split_lines);
    let points = project.sections.iter().flat_map(|s| &s.split_points);
    lines
        .map(|l| (l.id, &l.name))
        .chain(points.map(|p| (p.id, &p.name)))
        .any(|(id, n)| Some(id) != except && n == name)
}

/// Where the active study can be split: the part of a 3D study, or the 2D shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    /// Faces of a part.
    Part(PartId),
    /// Edges of a 2D shape.
    Section(SectionId),
}

/// What the active study splits, if it has a part (3D) or a shape (2D).
pub fn target(app: &SimpleSimApp) -> Option<Where> {
    let study = app.doc.active_study()?;
    if study.dimension.is_2d() {
        study.section.map(Where::Section)
    } else {
        study.part.map(Where::Part)
    }
}

/// Opens the editor for a new split with these faces or edges already picked.
pub fn open_new(app: &mut SimpleSimApp, faces: &BTreeSet<FaceId>, edge: Option<EdgeId>) {
    let project = app.doc.project();
    let editor = match target(app) {
        Some(Where::Part(part)) => {
            Editor::SplitLine(Box::new(SplitLineEditor::new(project, part, faces)))
        }
        Some(Where::Section(section)) => {
            Editor::SplitPoint(Box::new(SplitPointEditor::new(project, section, edge)))
        }
        None => {
            app.error = Some("Import a part first.".into());
            return;
        }
    };
    open(app, editor);
}

fn open(app: &mut SimpleSimApp, editor: Editor) {
    super::section::close_panel(app);
    crate::measure::close(app);
    app.setup.editor = Some(editor);
    app.setup.idle_selection.clear();
}

/// Opens the editor of an existing split. False when `id` is not a split.
pub fn edit_item(app: &mut SimpleSimApp, id: u64) -> bool {
    let id = SplitId(id);
    let project = app.doc.project();
    let editor = SplitLineEditor::edit(project, id)
        .map(|e| Editor::SplitLine(Box::new(e)))
        .or_else(|| SplitPointEditor::edit(project, id).map(|e| Editor::SplitPoint(Box::new(e))));
    match editor {
        Some(e) => {
            open(app, e);
            true
        }
        None => false,
    }
}

/// The name of a split, if `id` is one.
pub fn name_of(project: &Project, id: u64) -> Option<String> {
    let id = SplitId(id);
    project
        .split_line(id)
        .map(|(_, l)| l.name.clone())
        .or_else(|| project.split_point(id).map(|(_, p)| p.name.clone()))
}

/// The faces of the split line `id`'s pieces (for the work tree's flash).
pub fn faces_of(project: &Project, id: u64) -> BTreeSet<FaceId> {
    let Some((part, line)) = project.split_line(SplitId(id)) else {
        return BTreeSet::new();
    };
    line.kind
        .faces()
        .into_iter()
        .flat_map(|f| part.pieces_of(f).unwrap_or_else(|| vec![f]))
        .collect()
}

/// The right-click menu of a split in the work tree. False when `id` is not a split.
pub fn tree_menu(app: &mut SimpleSimApp, ui: &mut Ui, id: u64) -> bool {
    let Some(name) = name_of(app.doc.project(), id) else {
        return false;
    };
    if ui.button("Edit").clicked() {
        ui.close();
        edit_item(app, id);
    } else if ui.button("Rename").clicked() {
        ui.close();
        app.setup.rename = Some(super::face_group::RenameDialog { id, name });
    } else if ui.button("Delete").clicked() {
        ui.close();
        delete(app, SplitId(id));
    }
    true
}

/// The entry of the Part row's right-click menu.
pub fn part_menu(app: &mut SimpleSimApp, ui: &mut Ui) {
    let two_d = app.doc.active_study().is_some_and(|s| s.dimension.is_2d());
    let label = if two_d {
        "Split an edge…"
    } else {
        "Split a face…"
    };
    let button = ui.add_enabled(target(app).is_some(), egui::Button::new(label));
    let button = crate::ui_help::meta(ui, button, crate::ui_help::more::ids::TREE_SPLIT_PART)
        .on_disabled_hover_text(if two_d {
            "Pick the 2D shape first"
        } else {
            "Import a part first"
        });
    if button.clicked() {
        ui.close();
        open_new(app, &BTreeSet::new(), None);
    }
}

/// The faces or edge picked in the open editor that a split can start from.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Split these faces.
    Faces(BTreeSet<FaceId>),
    /// Split this edge.
    Edge(EdgeId),
}

fn request_id() -> Id {
    Id::unique("split_request")
}

/// The "Split this face…" (or "edge") button under the picks of a load or fixture editor.
pub fn button(ui: &mut Ui, request: Option<Request>) {
    let Some(request) = request else {
        return;
    };
    let text = match &request {
        Request::Faces(f) if f.len() == 1 => "Split this face…",
        Request::Faces(_) => "Split these faces…",
        Request::Edge(_) => "Split this edge…",
    };
    let button = ui.button(text);
    if crate::ui_help::meta(ui, button, crate::ui_help::more::ids::EDITOR_SPLIT_THIS).clicked() {
        ui.data_mut(|d| d.insert_temp(request_id(), request));
    }
}

/// The request made this frame, if any.
pub fn take_request(ctx: &Context) -> Option<Request> {
    ctx.data_mut(|d| {
        let request = d.get_temp::<Request>(request_id());
        d.remove::<Request>(request_id());
        request
    })
}

/// Puts the open load or fixture editor aside and opens a split editor for `request`.
pub fn start_from_editor(app: &mut SimpleSimApp, editor: Editor, request: Request) {
    let (faces, edge) = match request {
        Request::Faces(f) => (f, None),
        Request::Edge(e) => (BTreeSet::new(), Some(e)),
    };
    open_new(app, &faces, edge);
    if matches!(
        app.setup.editor,
        Some(Editor::SplitLine(_) | Editor::SplitPoint(_))
    ) {
        app.setup.suspended = Some(Box::new(editor));
    } else {
        app.setup.editor = Some(editor);
    }
}

/// After a split editor closed: brings the load or fixture editor back. `applied` is the
/// project before the split and the commands of its OK (`None` after Cancel). The faces
/// and edges the editor had picked follow the split by the rule the items in the project
/// follow (`DividedPart::follow_faces`): a pick becomes the pieces inside it.
pub fn resume(app: &mut SimpleSimApp, applied: Option<(Project, Vec<Command>)>) {
    let Some(mut editor) = app.setup.suspended.take().map(|b| *b) else {
        return;
    };
    let mut changed = false;
    let mut lost = false;
    let section = app.doc.active_study().and_then(|s| s.section);
    for command in applied.iter().flat_map(|(_, commands)| commands) {
        let Some((before, _)) = &applied else {
            continue;
        };
        match command {
            Command::AddSplitLine { part, divided, .. } => {
                if let Some(old) = before.part(*part) {
                    follow_part(&mut editor, old, divided, &mut changed, &mut lost);
                }
            }
            Command::UpdateSplitLine { id, divided, .. } => {
                if let Some((old, _)) = before.split_line(*id) {
                    follow_part(&mut editor, old, divided, &mut changed, &mut lost);
                }
            }
            Command::AddSplitPoint { divided, .. } | Command::UpdateSplitPoint { divided, .. } => {
                let changed_section = match command {
                    Command::AddSplitPoint { section, .. } => Some(*section),
                    Command::UpdateSplitPoint { id, .. } => {
                        before.split_point(*id).map(|(s, _)| s.id)
                    }
                    _ => None,
                };
                // Only when the shape that was split is the one the editor works on.
                if let Editor::Edge(e) = &mut editor
                    && changed_section == section
                    && let Some(old) = section.and_then(|s| before.section(s))
                    && let Some(picks) = e.picks_mut()
                {
                    follow(picks, &mut changed, &mut lost, |ids| {
                        divided.follow_edges(old, ids)
                    });
                }
            }
            _ => {}
        }
    }
    if lost {
        app.status_note = "What was picked no longer matches the pieces. Pick it again.".into();
    } else if changed {
        app.status_note =
            "The pieces of what you had picked are picked. Click a piece to take it off the list."
                .into();
    }
    app.setup.editor = Some(editor);
}

/// Moves the faces and CAD edges picked in `editor` onto the pieces of `divided`.
fn follow_part(
    editor: &mut Editor,
    old: &Part,
    divided: &DividedPart,
    changed: &mut bool,
    lost: &mut bool,
) {
    if editor.part() != Some(old.id) {
        return;
    }
    if let Some(picks) = editor.picks_mut() {
        follow(picks, changed, lost, |ids| divided.follow_faces(old, ids));
    }
    if let Some(picks) = editor.edge_picks_mut() {
        follow(picks, changed, lost, |ids| divided.follow_edges(old, ids));
    }
}

/// Replaces `picks` by where `to` says they go; no picks when nothing covers them.
fn follow<T: Copy + Ord>(
    picks: &mut BTreeSet<T>,
    changed: &mut bool,
    lost: &mut bool,
    to: impl Fn(&[T]) -> Option<Vec<T>>,
) {
    if picks.is_empty() {
        return;
    }
    let old: Vec<T> = picks.iter().copied().collect();
    match to(&old) {
        Some(new) => {
            let new: BTreeSet<T> = new.into_iter().collect();
            *changed |= new != *picks;
            *picks = new;
        }
        None => {
            picks.clear();
            *lost = true;
        }
    }
}

/// Deleting a split: the pieces that stay are worked out on another thread (Gmsh).
pub struct Deleting {
    job: Option<BgJob<Result<Command, String>>>,
    /// Waiting for the user's answer: the command and what will need faces.
    ask: Option<(Command, Vec<String>)>,
}

/// Starts deleting a split.
pub fn delete(app: &mut SimpleSimApp, id: SplitId) {
    if app.setup.split_delete.is_some() {
        app.status_note = "Wait for the current change to finish".into();
        return;
    }
    let project = app.doc.project().clone();
    let is_point = project.split_point(id).is_some();
    let job = BgJob::start("split-delete", move || {
        let command = if is_point {
            simplesim_mesh::split::delete_point(&project, id)
        } else {
            simplesim_mesh::split::delete_line(&project, id)
        };
        command.map_err(|e| e.to_string())
    });
    match job {
        Some(job) => {
            app.status_note = "Deleting the split…".into();
            app.setup.split_delete = Some(Deleting {
                job: Some(job),
                ask: None,
            });
        }
        None => app.error = Some("Could not start deleting the split.".into()),
    }
}

/// A finished delete: applied, or kept to ask first when something would need faces.
fn delete_frame(app: &mut SimpleSimApp, ctx: &Context) {
    let Some(mut deleting) = app.setup.split_delete.take() else {
        return;
    };
    if let Some(job) = deleting.job.take() {
        match job.poll() {
            Ok(Some(Ok(command))) => {
                let lines = simplesim_core::split::plan(app.doc.project(), &command)
                    .map(|p| p.lines)
                    .unwrap_or_default();
                if lines.is_empty() {
                    apply_and_report(app, command);
                    return;
                }
                deleting.ask = Some((command, lines));
            }
            Ok(Some(Err(message))) => {
                app.error = Some(message);
                return;
            }
            Err(()) => {
                app.error = Some("Deleting the split stopped unexpectedly.".into());
                return;
            }
            Ok(None) => {
                deleting.job = Some(job);
                ctx.request_repaint_after(Duration::from_millis(100));
                app.setup.split_delete = Some(deleting);
                return;
            }
        }
    }
    let Some((command, lines)) = deleting.ask.take() else {
        return;
    };
    let mut answer = None;
    egui::Window::new("Delete the split?")
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            for line in &lines {
                ui.label(RichText::new(line));
            }
            ui.horizontal(|ui| {
                if ui.button(format!("{} Delete", icons::CHECK)).clicked() {
                    answer = Some(true);
                }
                if ui.button(format!("{} Cancel", icons::X)).clicked() {
                    answer = Some(false);
                }
            });
        });
    match answer {
        Some(true) => apply_and_report(app, command),
        Some(false) => {}
        None => {
            deleting.ask = Some((command, lines));
            app.setup.split_delete = Some(deleting);
        }
    }
}

/// The work done every frame: previews, picking in the 3D view and a delete in progress.
pub fn frame(app: &mut SimpleSimApp, ctx: &Context) {
    delete_frame(app, ctx);
    // An editor that was put aside is dropped when the split editor is gone another way.
    // For example by a toolbar command, which discards any open editor.
    if !matches!(
        app.setup.editor,
        Some(Editor::SplitLine(_) | Editor::SplitPoint(_) | Editor::CrossSection(_))
    ) {
        app.setup.suspended = None;
    }
    let radius = app
        .setup
        .editor
        .as_ref()
        .and_then(Editor::part)
        .and_then(|id| match app.parts.get(id) {
            Some(crate::view3d::PartState::Ready(p)) => Some(p.radius),
            _ => None,
        })
        .unwrap_or(1.0);
    let project = app.doc.project();
    let busy = match app.setup.editor.as_mut() {
        Some(Editor::SplitLine(e)) => {
            app.view.selected_faces = e.shown_faces(project);
            e.sync(project);
            app.view.measure = e.picking_overlay(project, radius);
            e.is_loading()
        }
        Some(Editor::SplitPoint(e)) => {
            e.sync(project);
            e.is_loading()
        }
        _ => false,
    };
    if busy {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests;
