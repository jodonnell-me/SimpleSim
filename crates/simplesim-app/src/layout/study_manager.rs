//! The study manager along the bottom: one column per study with six cells (Geometry,
//! Material, Mesh, Fixtures, Loads, Results). Drag a cell onto the same cell of another
//! study to link it, Ctrl+drag to copy it. What the cells say and what a drop does lives in
//! `study_drag.rs`; this file draws and passes the gestures on.

use egui::{
    Align2, Area, Color32, DragAndDrop, FontId, Frame, Id, Order, Pos2, Rect, Sense, Stroke, Ui,
    Vec2,
};
use egui_phosphor::regular as icon;
use simplesim_core::{CellKind, Project, StudyId};

use crate::app::SimpleSimApp;
use crate::layout::study_drag::{
    self, CellDrag, CellModel, ColumnModel, Mark, Verdict, columns, judge,
};
use crate::settings::STUDY_ZOOM_RANGE;

/// Below this zoom a study shows as a compact block: its name and status only.
pub const COMPACT_BELOW: f32 = 0.6;

/// What the user did this frame; applied after drawing so nothing changes mid-draw.
#[derive(Default)]
struct Gestures {
    activate: Option<StudyId>,
    open: Option<(StudyId, Option<CellKind>)>,
    drop: Option<(CellDrag, StudyId, CellKind, bool)>,
    unlink: Option<(StudyId, CellKind)>,
    duplicate: Option<StudyId>,
    rename: Option<StudyId>,
    renamed: Option<(StudyId, String)>,
    delete: Option<StudyId>,
    /// "Add fine model" from a study's menu.
    add_fine: Option<StudyId>,
    /// Why the cell under the pointer cannot take the dragged cell.
    reason: Option<String>,
    /// What releasing here would do, for the label that follows the pointer.
    would: Option<String>,
    /// Where each linkable cell was drawn, for the link arrows (`study_links`).
    rects: Vec<(StudyId, CellKind, Rect)>,
}

/// Sizes of one column at a zoom (points).
struct Sizes {
    compact: bool,
    scale: f32,
}

impl Sizes {
    fn new(zoom: f32) -> Self {
        let compact = zoom < COMPACT_BELOW;
        Self {
            compact,
            scale: if compact { zoom.max(0.75) } else { zoom },
        }
    }
    fn width(&self) -> f32 {
        (if self.compact { 130.0 } else { 210.0 }) * self.scale
    }
    fn header(&self) -> f32 {
        40.0 * self.scale
    }
    fn row(&self) -> f32 {
        20.0 * self.scale
    }
    fn pad(&self) -> f32 {
        6.0 * self.scale
    }
    fn height(&self, cells: usize) -> f32 {
        let rows = if self.compact { 0 } else { cells };
        self.pad() * 2.0 + self.header() + self.row() * rows as f32
    }
    fn body(&self) -> FontId {
        FontId::proportional(13.0 * self.scale)
    }
    fn small(&self) -> FontId {
        FontId::proportional(12.0 * self.scale)
    }
}

/// The colour and picture of a mark.
pub fn mark_look(mark: Mark, dark: bool) -> (&'static str, Color32) {
    let pick = |d: (u8, u8, u8), l: (u8, u8, u8)| {
        let c = if dark { d } else { l };
        Color32::from_rgb(c.0, c.1, c.2)
    };
    match mark {
        Mark::Ready => (icon::CHECK_CIRCLE, super::ready_color(dark)),
        Mark::Attention => (icon::WARNING, super::attention_color(dark)),
        Mark::ReRun => (icon::ARROWS_CLOCKWISE, pick((240, 180, 80), (180, 110, 0))),
        Mark::NotRun => (icon::MINUS, pick((160, 160, 160), (120, 120, 120))),
        Mark::Running => (icon::CIRCLE_NOTCH, pick((110, 170, 255), (20, 100, 220))),
        Mark::Failed => (icon::X_CIRCLE, pick((240, 110, 110), (190, 40, 40))),
    }
}

/// Draws the manager: a title row with the zoom slider, then the columns in an area that
/// scrolls sideways. Also shows the rename box and the delete question.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    if app.study_manager_folded {
        super::study_fold::folded_bar(app, ui);
        return;
    }
    let panel = ui.max_rect();
    // Ctrl + wheel over the manager changes the zoom.
    if ui.rect_contains_pointer(panel) {
        let delta = ui.input(|i| i.zoom_delta());
        if (delta - 1.0).abs() > f32::EPSILON {
            set_zoom(app, app.settings.study_zoom * delta);
        }
    }
    // A little room above the title row, so the tops of the letters are not cut by the
    // panel's edge.
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        super::study_fold::fold_button(app, ui);
        let title = ui.add(
            egui::Label::new(egui::RichText::new("Studies").strong()).sense(egui::Sense::hover()),
        );
        crate::ui_help::meta(ui, title, crate::ui_help::ids::STUDY_MANAGER);
        ui.label(
            egui::RichText::new("Drag a cell onto another study to link it. Hold Ctrl to copy.")
                .small()
                .weak(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut percent = app.settings.study_zoom * 100.0;
            let slider = egui::Slider::new(
                &mut percent,
                STUDY_ZOOM_RANGE.0 * 100.0..=STUDY_ZOOM_RANGE.1 * 100.0,
            )
            .suffix(" %")
            .fixed_decimals(0);
            if ui
                .add_sized([140.0, 18.0], slider)
                .on_hover_text("Zoom (or hold Ctrl and turn the mouse wheel). Small zoom shows compact blocks.")
                .changed()
            {
                set_zoom(app, percent / 100.0);
            }
            ui.label("Zoom");
        });
    });

    // The whole manager is the anchor (after the title row, whose own rect it replaces).
    crate::ui_help::register(ui.ctx(), crate::ui_help::ids::STUDY_MANAGER, panel);
    let cols = columns(app);
    if cols.is_empty() {
        ui.label("No studies yet.");
        return;
    }
    let sizes = Sizes::new(app.settings.study_zoom);
    let active = app.doc.active_study().map(|s| s.id);
    let dark = app.settings.dark;
    let payload = DragAndDrop::payload::<CellDrag>(ui.ctx()).map(|p| *p);
    let copy = ui.input(|i| i.modifiers.command);
    let mut rename = app.studies.rename.take();
    let mut gestures = Gestures::default();

    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // The link arrows go behind the columns: a place in the paint order now, the
            // shapes once the cells have been laid out (`study_links::arrow_curve`).
            let arrows = ui.painter().add(egui::Shape::Noop);
            ui.horizontal_top(|ui| {
                for col in &cols {
                    draw_column(
                        ui,
                        app.doc.project(),
                        col,
                        &sizes,
                        active == Some(col.id),
                        dark,
                        payload,
                        copy,
                        &mut rename,
                        &mut gestures,
                    );
                    ui.add_space(if sizes.compact {
                        6.0
                    } else {
                        super::study_links::COLUMN_GAP * sizes.scale - ui.spacing().item_spacing.x
                    });
                }
            });
            // A picture only: the arrows take no clicks.
            ui.painter().set(
                arrows,
                egui::Shape::Vec(super::study_links::shapes(
                    &app.doc.project().links,
                    &gestures.rects,
                    sizes.pad(),
                    sizes.row(),
                    sizes.scale,
                    dark,
                )),
            );
        });
    if let Some(p) = payload {
        drag_label(ui.ctx(), app.doc.project(), p, copy, &gestures);
    }
    app.studies.rename = rename;
    apply(app, gestures);
    delete_window(app, ui.ctx());
}

fn set_zoom(app: &mut SimpleSimApp, zoom: f32) {
    app.settings.study_zoom = zoom.clamp(STUDY_ZOOM_RANGE.0, STUDY_ZOOM_RANGE.1);
}

#[allow(clippy::too_many_arguments)]
fn draw_column(
    ui: &mut Ui,
    project: &Project,
    col: &ColumnModel,
    sizes: &Sizes,
    is_active: bool,
    dark: bool,
    payload: Option<CellDrag>,
    copy: bool,
    rename: &mut Option<(StudyId, String)>,
    g: &mut Gestures,
) {
    let (rect, background) = ui.allocate_exact_size(
        Vec2::new(sizes.width(), sizes.height(col.cells.len())),
        Sense::click(),
    );
    if background.clicked() {
        g.activate = Some(col.id);
    }
    background.context_menu(|ui| add_fine_entry(ui, project, col.id, g));
    let (fill, border) = if is_active {
        (
            if dark {
                Color32::from_rgb(28, 58, 36)
            } else {
                Color32::from_rgb(214, 238, 214)
            },
            Stroke::new(2.0, Color32::from_rgb(46, 139, 87)),
        )
    } else {
        // Opaque, so link arrows behind the column never show over its text.
        (ui.visuals().panel_fill, Stroke::new(1.0, Color32::GRAY))
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, 0.0, fill, border, egui::StrokeKind::Inside);
    let text = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    let pad = sizes.pad();
    let inner = rect.shrink(pad);

    // Header: name, then kind and status.
    let name_rect = Rect::from_min_size(inner.min, Vec2::new(inner.width(), sizes.header() * 0.5));
    let name = ui.interact(
        name_rect,
        Id::unique(("study name", col.id.0)),
        Sense::click(),
    );
    if name.clicked() {
        g.activate = Some(col.id);
    }
    name.context_menu(|ui| {
        if ui.button("Rename").clicked() {
            g.rename = Some(col.id);
            ui.close();
        }
        if ui.button("Duplicate study").clicked() {
            g.duplicate = Some(col.id);
            ui.close();
        }
        if ui.button("Delete").clicked() {
            g.delete = Some(col.id);
            ui.close();
        }
        add_fine_entry(ui, project, col.id, g);
    });
    let editing = rename.as_ref().is_some_and(|(id, _)| *id == col.id);
    if editing {
        if let Some((_, buffer)) = rename.as_mut() {
            let edit = ui.put(
                name_rect,
                egui::TextEdit::singleline(buffer).font(sizes.body()),
            );
            if !edit.has_focus() && !edit.lost_focus() {
                edit.request_focus();
            }
            if edit.lost_focus() {
                let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape));
                if let Some((id, name)) = rename.take()
                    && !cancelled
                {
                    g.renamed = Some((id, name));
                }
            }
        }
    } else {
        painter.text(
            name_rect.left_center(),
            Align2::LEFT_CENTER,
            &col.name,
            FontId::proportional(14.0 * sizes.scale),
            text,
        );
    }
    let line2 = Rect::from_min_size(
        inner.min + Vec2::new(0.0, sizes.header() * 0.5),
        Vec2::new(inner.width(), sizes.header() * 0.5),
    );
    if sizes.compact {
        painter.text(
            line2.left_center(),
            Align2::LEFT_CENTER,
            col.status,
            sizes.small(),
            weak,
        );
    } else {
        painter.text(
            line2.left_center(),
            Align2::LEFT_CENTER,
            format!("{}  -  {}", col.tag, col.status),
            sizes.small(),
            weak,
        );
    }
    name.on_hover_text(format!("{} ({})\nRight-click for more", col.name, col.tag));
    if sizes.compact {
        return;
    }

    // The six cells.
    let mut y = inner.min.y + sizes.header();
    for (index, cell) in col.cells.iter().enumerate() {
        let cell_rect = Rect::from_min_size(
            Pos2::new(inner.min.x, y),
            Vec2::new(inner.width(), sizes.row()),
        );
        y += sizes.row();
        draw_cell(
            ui, project, col, index, cell, cell_rect, sizes, dark, payload, copy, g,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cell(
    ui: &mut Ui,
    project: &Project,
    col: &ColumnModel,
    index: usize,
    cell: &CellModel,
    rect: Rect,
    sizes: &Sizes,
    dark: bool,
    payload: Option<CellDrag>,
    copy: bool,
    g: &mut Gestures,
) {
    let sense = if cell.kind.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let response = ui.interact(rect, Id::unique(("study cell", col.id.0, index)), sense);
    if let Some(kind) = cell.kind {
        response.dnd_set_drag_payload(CellDrag {
            study: col.id,
            cell: kind,
        });
    }

    // While a cell is dragged: highlight the cells that take it, grey the others.
    let mut fade = 1.0;
    let mut tint = None;
    let mut outline = None;
    if let (Some(p), Some(kind)) = (payload, cell.kind) {
        let over = response.contains_pointer();
        match judge(project, p, col.id, kind, copy) {
            Verdict::Link | Verdict::Copy if p.cell == kind => {
                let verb = if copy { "copy" } else { "link" };
                tint = Some(Color32::from_rgba_unmultiplied(
                    70,
                    140,
                    230,
                    if over { 90 } else { 40 },
                ));
                if over {
                    outline = Some(Color32::from_rgb(40, 100, 200));
                    g.would = Some(format!(
                        "Drop to {verb} {} to {}",
                        cell.title.to_lowercase(),
                        col.name
                    ));
                }
            }
            Verdict::Refused(reason) => {
                fade = 0.4;
                tint = Some(Color32::from_rgba_unmultiplied(120, 120, 120, 50));
                if over {
                    g.reason = Some(reason);
                }
            }
            _ => {
                if col.id == p.study && kind == p.cell {
                    outline = Some(Color32::from_rgb(40, 100, 200));
                } else {
                    fade = 0.55;
                }
            }
        }
        if response.dnd_release_payload::<CellDrag>().is_some() {
            g.drop = Some((p, col.id, kind, copy));
        }
    } else if payload.is_some() {
        fade = 0.55;
    }

    let painter = ui.painter_at(rect);
    if let Some(t) = tint {
        painter.rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), 0.0, t);
    }
    if let Some(strength) = crate::layout::tree_clicks::cell_flash(ui.ctx(), col.id, cell.kind) {
        painter.rect_filled(
            rect.shrink2(Vec2::new(0.0, 1.0)),
            0.0,
            crate::layout::tree_clicks::flash_colour(strength),
        );
    }
    if let Some(kind) = cell.kind {
        g.rects.push((col.id, kind, rect));
        // A linked cell gets an edge in its link's colour.
        if let Some(c) = super::study_links::cell_edge(project, col.id, kind, dark) {
            painter.rect_stroke(
                rect.shrink2(Vec2::new(0.0, 1.0)),
                0.0,
                Stroke::new(
                    super::study_links::WIDTH * sizes.scale,
                    c.gamma_multiply(fade),
                ),
                egui::StrokeKind::Inside,
            );
        }
    }
    if let Some(c) = outline {
        painter.rect_stroke(
            rect.shrink2(Vec2::new(0.0, 1.0)),
            0.0,
            Stroke::new(1.5, c),
            egui::StrokeKind::Inside,
        );
    }
    let (symbol, colour) = mark_look(cell.mark, dark);
    let text = ui.visuals().text_color();
    let fade_colour = |c: Color32| c.gamma_multiply(fade);
    let mid = rect.left_center();
    painter.text(
        mid + Vec2::new(2.0, 0.0),
        Align2::LEFT_CENTER,
        symbol,
        sizes.body(),
        fade_colour(colour),
    );
    let title_x = mid.x + 20.0 * sizes.scale;
    let title = painter.text(
        Pos2::new(title_x, mid.y),
        Align2::LEFT_CENTER,
        cell.title,
        sizes.body(),
        fade_colour(text),
    );
    let summary_x = title_x + 62.0 * sizes.scale;
    let clip = Rect::from_min_max(Pos2::new(summary_x, rect.min.y), rect.max);
    ui.painter_at(clip.intersect(rect)).text(
        Pos2::new(summary_x, mid.y),
        Align2::LEFT_CENTER,
        &cell.summary,
        sizes.small(),
        fade_colour(text.gamma_multiply(0.8)),
    );
    let _ = title;

    // Clicks and menus.
    if cell.kind.is_none() {
        response.context_menu(|ui| add_fine_entry(ui, project, col.id, g));
    }
    if response.clicked() {
        g.activate = Some(col.id);
        if cell.kind.is_none() {
            g.open = Some((col.id, None));
        }
    }
    if response.double_clicked() {
        g.open = Some((col.id, cell.kind));
    }
    if let Some(kind) = cell.kind {
        response.context_menu(|ui| {
            let blocked = cell.unlink_blocked;
            let button = ui.add_enabled(blocked.is_none(), egui::Button::new("Unlink"));
            let button = match blocked {
                Some(reason) => button.on_disabled_hover_text(reason),
                None => button,
            };
            if button.clicked() {
                g.unlink = Some((col.id, kind));
                ui.close();
            }
        });
    }
    if payload.is_none() {
        response.on_hover_text(&cell.hover);
    }
}

/// "Add fine model…" in a study's menu, grey with the reason when it cannot have one.
fn add_fine_entry(ui: &mut Ui, project: &Project, study: StudyId, g: &mut Gestures) {
    let Some(s) = project.study(study) else {
        return;
    };
    let why = crate::fine::refusal(project, s);
    let button = ui.add_enabled(why.is_none(), egui::Button::new("Add fine model…"));
    let button = match why {
        Some(why) => button.on_disabled_hover_text(why),
        None => button,
    };
    if button.clicked() {
        g.add_fine = Some(study);
        ui.close();
    }
}

/// The small label that follows the pointer while a cell is dragged. Over a greyed cell it
/// gives the reason.
fn drag_label(ctx: &egui::Context, project: &Project, payload: CellDrag, copy: bool, g: &Gestures) {
    let Some(pos) = ctx.pointer_latest_pos() else {
        return;
    };
    let name = project
        .study(payload.study)
        .map_or("", |s| s.name.as_str())
        .to_owned();
    let cell = format!("{:?}", payload.cell);
    let (text, bad) = match (&g.reason, &g.would) {
        (Some(reason), _) => (reason.clone(), true),
        (None, Some(would)) => (would.clone(), false),
        _ => (
            format!(
                "{cell} of {name}. Drop on the same cell of another study{}",
                if copy { " (copy)" } else { " (Ctrl: copy)" }
            ),
            false,
        ),
    };
    Area::new(Id::unique("study drag label"))
        .order(Order::Tooltip)
        .fixed_pos(pos + Vec2::new(14.0, 14.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(320.0);
                let mut text = egui::RichText::new(text);
                if bad {
                    text = text.color(Color32::from_rgb(190, 40, 40));
                }
                ui.label(text);
            });
        });
}

/// Applies what the user did this frame: one command each.
fn apply(app: &mut SimpleSimApp, g: Gestures) {
    if let Some(id) = g.activate {
        app.doc.set_active_study(id);
    }
    if let Some((payload, to, cell, copy)) = g.drop {
        study_drag::drop_cell(app, payload, to, cell, copy);
    }
    if let Some((study, cell)) = g.unlink {
        study_drag::unlink(app, study, cell);
    }
    if let Some(study) = g.duplicate {
        study_drag::duplicate(app, study);
    }
    if let Some(study) = g.rename {
        let name = app
            .doc
            .project()
            .study(study)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        app.studies.rename = Some((study, name));
    }
    if let Some((id, name)) = g.renamed {
        study_drag::rename(app, id, &name);
    }
    if let Some(study) = g.delete {
        study_drag::request_delete(app, study);
    }
    if let Some(study) = g.add_fine {
        crate::fine::add(app, study);
    }
    if let Some((study, cell)) = g.open {
        study_drag::open_cell(app, study, cell);
    }
}

/// "Delete study 'X'? Its results are lost." with Delete and Cancel.
fn delete_window(app: &mut SimpleSimApp, ctx: &egui::Context) {
    let Some(study) = app.studies.delete else {
        return;
    };
    if app.doc.project().study(study).is_none() {
        app.studies.delete = None;
        return;
    }
    let question = study_drag::delete_question(app.doc.project(), study);
    let mut answer = None;
    egui::Window::new("Delete study?")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(question);
            ui.horizontal(|ui| {
                if ui.button("Delete").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
    match answer {
        Some(true) => {
            study_drag::confirm_delete(app);
        }
        Some(false) => app.studies.delete = None,
        None => {}
    }
}
