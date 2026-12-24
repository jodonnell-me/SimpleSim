//! The work tree: Part, Material, Fixtures, External loads, Mesh, Results, Face groups and
//! Diagrams. Always a translucent overlay on the viewport; the arrow at the top folds it
//! to a narrow strip at the left edge.

use egui::{Area, Color32, Context, Frame, Id, Order, Pos2, ScrollArea, Sense, Ui};
use egui_phosphor::regular as icons;

use crate::app::SimpleSimApp;
use crate::editors;
use crate::layout::{parts_tree, tree_clicks};
use crate::status::{TreeRow, tree_rows};

/// Height kept free under the study manager for the status bar (points).
const STATUS_BAR: f32 = 30.0;
/// Width of the overlay (points).
const OVERLAY_WIDTH: f32 = 230.0;
/// Width of the overlay when folded to a strip (points).
pub const FOLDED_WIDTH: f32 = 18.0;

/// Width of the overlay's content for the fold state.
pub fn overlay_width(folded: bool) -> f32 {
    if folded { FOLDED_WIDTH } else { OVERLAY_WIDTH }
}

/// Is the overlay a narrow strip now? (Folded, and no editor or the measure box needs room.)
fn is_folded(app: &SimpleSimApp) -> bool {
    app.work_tree_folded && !crate::measure::is_open(app) && !editors::is_open(app)
}

/// Gap between the viewport's left edge and the overlay (points).
pub const LEFT_GAP: f32 = 8.0;

/// How far the overlay reaches from the viewport's left edge (points), as drawn now:
/// the gap, the frame and the content width. The axis triad sits right of this.
pub fn right_inset(app: &SimpleSimApp) -> f32 {
    let folded = is_folded(app);
    let margin = if folded { 1.0 } else { 8.0 };
    LEFT_GAP + overlay_width(folded) + 2.0 * margin
}

/// Draws the work tree as an overlay whose top-left corner is at `anchor`.
pub fn overlay(app: &mut SimpleSimApp, ctx: &Context, anchor: Pos2) {
    let fill = translucent(ctx.global_style().visuals.panel_fill);
    // Stop above the study manager (and the status bar under it) so the two never overlap.
    let max_height =
        (ctx.content_rect().bottom() - app.settings.study_height - STATUS_BAR - anchor.y)
            .max(120.0);
    // A folded tree is a strip, unless an editor or the measure box needs the room.
    let folded = is_folded(app);
    // `Id::unique` hashes its text, so this id is the same every frame.
    Area::new(Id::unique("work_tree_overlay"))
        .fixed_pos(anchor)
        .order(Order::Middle)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(fill)
                .corner_radius(0)
                .inner_margin(if folded { 1 } else { 8 })
                .show(ui, |ui| {
                    ui.set_width(overlay_width(folded));
                    ui.set_max_height(max_height);
                    if folded {
                        let r = ui
                            .add_sized(
                                egui::vec2(FOLDED_WIDTH, 24.0),
                                egui::Button::new(icons::CARET_RIGHT).frame(false),
                            )
                            .on_hover_text(fold_hint(app, true));
                        if r.clicked() {
                            app.toggle_work_tree();
                        }
                    } else {
                        contents(app, ui);
                    }
                });
        });
}

/// Hover text of the fold arrow, with the current key.
fn fold_hint(app: &SimpleSimApp, folded: bool) -> String {
    let what = if folded {
        "Show the tree"
    } else {
        "Fold the tree"
    };
    match app
        .settings
        .bindings
        .label_for(crate::keys::ActionId::FoldWorkTree)
    {
        Some(key) => format!("{what} ({key})"),
        None => what.to_owned(),
    }
}

/// The tree itself: title and fold arrow, then one entry per row. While a set-up editor is open it
/// replaces the tree (`docs/UI.md`, "Editing an item swaps the tree for its editor").
fn contents(app: &mut SimpleSimApp, ui: &mut Ui) {
    if crate::measure::is_open(app) {
        crate::measure::show(app, ui);
        return;
    }
    // The beams editor keeps OK and Cancel in sight and scrolls below them, down to the
    // study manager or the status bar.
    if matches!(app.setup.editor, Some(editors::Editor::Beams(_))) {
        let room = (ui.ctx().content_rect().bottom()
            - app.settings.study_height
            - STATUS_BAR
            - ui.cursor().top()
            - 8.0)
            .max(120.0);
        ui.set_min_height(room);
        ui.set_max_height(room);
        editors::show(app, ui);
        return;
    }
    if editors::is_open(app) {
        // Keep the same height as the tree. A shorter editor would shrink the overlay, and
        // the tree would come back cut short.
        let mut full = (ui.ctx().content_rect().height() - 170.0).max(120.0);
        // The fine model editor ends where the tree ends and scrolls: its words would
        // otherwise lie over the study manager's.
        if matches!(app.setup.editor, Some(editors::Editor::FineModel(_))) {
            full = full.min(ui.available_height());
        }
        ui.set_min_height(full);
        // A tall editor in a low window scrolls, so that nothing is cut off.
        egui::ScrollArea::vertical()
            .id_salt("editor_overlay_scroll")
            .max_height(ui.available_height())
            .auto_shrink([false, true])
            .show(ui, |ui| editors::show(app, ui));
        return;
    }
    ui.horizontal(|ui| {
        ui.strong("Work tree");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = ui
                .add(egui::Button::new(icons::CARET_LEFT).frame(false))
                .on_hover_text(fold_hint(app, false));
            if r.clicked() {
                app.toggle_work_tree();
            }
        });
    });
    ui.separator();
    let dark = app.settings.dark;
    let mut rows = tree_rows(
        app.doc.project(),
        app.doc.active_study(),
        &app.run,
        &app.store,
    );
    // Coordinate systems are an Advanced mode feature: Simple mode never lists them.
    if app.settings.mode == crate::settings::UiMode::Advanced {
        // Before "Diagrams and probes", the last row.
        let at = rows.len().saturating_sub(1);
        rows.insert(at, crate::status::coordinate_systems_row(app.doc.project()));
    }
    let shown = ScrollArea::vertical()
        .id_salt("work_tree_rows")
        .max_height(f32::INFINITY)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for row in &rows {
                if row.title == parts_tree::FOLDER {
                    parts_tree::draw(app, ui, row, dark);
                } else {
                    draw_row(app, ui, row, dark);
                }
                if row.title == "Part" {
                    crate::layout::thin_tree::shell_line(app, ui);
                }
                if row.title == "Part" || row.title == parts_tree::FOLDER {
                    crate::layout::thin_tree::draw(app, ui);
                }
                if row.title == "Results" {
                    crate::fine::tree::draw(app, ui);
                }
            }
        });
    ui.ctx()
        .data_mut(|d| d.insert_temp(rows_view_id(), shown.inner_rect));
}

/// Where the window keeps the part of the screen that shows the tree's rows.
fn rows_view_id() -> egui::Id {
    egui::Id::NULL.with("work tree rows view")
}

/// The part of the screen that showed the tree's rows in the last pass. A row outside it is
/// scrolled away.
#[cfg(test)]
pub(crate) fn rows_view(ctx: &Context) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp(rows_view_id()))
}

fn draw_row(app: &mut SimpleSimApp, ui: &mut Ui, row: &TreeRow, dark: bool) {
    let (mark, colour) = crate::layout::health_mark(row.health, dark);
    if row.children.is_empty() {
        let response = ui
            .horizontal(|ui| {
                ui.colored_label(colour, mark);
                ui.label(row.title);
            })
            .response;
        let now = ui.input(|i| i.time);
        // The whole row is the right-click target (its own id: the row's scope id is taken).
        let row_rect = egui::Rect::from_min_max(
            response.rect.min,
            egui::pos2(ui.max_rect().right(), response.rect.max.y),
        );
        let response = ui.interact(
            row_rect,
            egui::Id::unique(format!("tree_row_{}", row.title)),
            Sense::click(),
        );
        if response.clicked() {
            tree_clicks::click_row(app, row.title, now);
        }
        if response.double_clicked() {
            tree_clicks::open_row(app, row.title);
        }
        // Right-click: "Replace with a newer STEP file…" on the Part row, and
        // "Ask AI about this" on the rows that have something to ask about.
        response.context_menu(|ui| {
            crate::layout::parts_tree::folder_menu(app, ui, row.title);
            if row.title == editors::coord_system::FOLDER
                && ui.button("New coordinate system").clicked()
            {
                ui.close();
                editors::open_coord_system(app);
            }
            if row.title == "Part" {
                if let Some(part) = app.doc.active_study().and_then(|s| s.part) {
                    crate::layout::thin_tree::shell_menu(app, ui, part);
                }
                parts_tree::part_row_menu(app, ui);
                crate::reimport::part_menu(app, ui);
                editors::splits::part_menu(app, ui);
            }
            if row.title == "Results" || row.title == "Mesh" {
                add_fine_entry(app, ui);
            }
            if row.title == "Results" {
                if let Some(subject) = app.results_subject() {
                    app.ask_ai_entry(ui, subject);
                }
            } else if let Some(subject) = row_subject(row.title) {
                app.ask_ai_entry(ui, subject);
            }
        });
        crate::ui_help::meta_text(ui, response, row_id(row.title), Some(&row.summary));
        return;
    }
    ui.horizontal(|ui| {
        ui.colored_label(colour, mark);
        let header = egui::CollapsingHeader::new(row.title)
            .id_salt(row.title)
            .default_open(true)
            .show(ui, |ui| {
                for child in &row.children {
                    let now = ui.input(|i| i.time);
                    let response = ui
                        .horizontal(|ui| {
                            if let Some(icon) = child.icon {
                                ui.label(icon);
                            }
                            ui.add(egui::Label::new(&child.name).sense(Sense::click()))
                        })
                        .inner
                        .on_hover_text(&child.summary);
                    if let Some(id) = child.id {
                        if response.clicked() {
                            tree_clicks::click_item(app, id, now);
                        }
                        if response.double_clicked() {
                            editors::edit_item(app, id);
                        }
                        response.context_menu(|ui| editors::tree_menu(app, ui, id));
                    }
                }
            });
        let header_response = header.header_response.interact(Sense::click());
        if header_response.double_clicked() {
            // The two clicks of a double-click fold and unfold; one more makes it a single
            // fold or unfold.
            let id = ui.make_persistent_id(row.title);
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                true,
            );
            state.toggle(ui);
            state.store(ui.ctx());
        }
        header_response.context_menu(|ui| {
            crate::layout::parts_tree::folder_menu(app, ui, row.title);
            if row.title == editors::splits::FOLDER && ui.button("New split").clicked() {
                ui.close();
                editors::splits::open_new(app, &Default::default(), None);
            }
            if row.title == editors::coord_system::FOLDER
                && ui.button("New coordinate system").clicked()
            {
                ui.close();
                editors::open_coord_system(app);
            }
            if let Some(subject) = row_subject(row.title) {
                app.ask_ai_entry(ui, subject);
            }
        });
        crate::ui_help::meta_text(ui, header_response, row_id(row.title), Some(&row.summary));
    });
}

/// "Add fine model…" for the active study, grey with the reason when it cannot have one.
fn add_fine_entry(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(study) = app.doc.active_study() else {
        return;
    };
    let (id, why) = (study.id, crate::fine::refusal(app.doc.project(), study));
    let button = ui.add_enabled(why.is_none(), egui::Button::new("Add fine model…"));
    let button = match why {
        Some(why) => button.on_disabled_hover_text(why),
        None => button,
    };
    if button.clicked() {
        ui.close();
        crate::fine::add(app, id);
    }
}

/// The [`crate::ui_help`] id of the row called `title`.
fn row_id(title: &str) -> crate::ui_help::UiId {
    crate::ui_help::tree_row_id(title).unwrap_or(crate::ui_help::ids::TREE_PART)
}

/// What "Ask AI about this" asks about on a tree row without items of its own.
fn row_subject(title: &str) -> Option<simplesim_core::AskSubject> {
    use simplesim_core::AskSubject;
    match title {
        "Part" => Some(AskSubject::Part),
        "Material" => Some(AskSubject::Material),
        "Fixtures" => Some(AskSubject::Fixtures),
        "External loads" => Some(AskSubject::Loads),
        "Mesh" => Some(AskSubject::Mesh),
        _ => None,
    }
}

/// The panel colour with some transparency, so the viewport shows through.
fn translucent(c: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 215)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simplesim_core::AskSubject;

    #[test]
    fn folding_shrinks_the_overlay_to_the_strip() {
        assert_eq!(overlay_width(false), OVERLAY_WIDTH);
        assert_eq!(overlay_width(true), FOLDED_WIDTH);
    }

    #[test]
    fn rows_map_to_what_ask_ai_asks_about() {
        assert_eq!(row_subject("Part"), Some(AskSubject::Part));
        assert_eq!(row_subject("Material"), Some(AskSubject::Material));
        assert_eq!(row_subject("Fixtures"), Some(AskSubject::Fixtures));
        assert_eq!(row_subject("External loads"), Some(AskSubject::Loads));
        assert_eq!(row_subject("Mesh"), Some(AskSubject::Mesh));
        // Results is built from the shown plot (not here); the rest has nothing to ask.
        for title in ["Results", "Face groups", "Diagrams and probes", "2D shape"] {
            assert_eq!(row_subject(title), None, "{title}");
        }
    }
}
