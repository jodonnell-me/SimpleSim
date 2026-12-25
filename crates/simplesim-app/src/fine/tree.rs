//! The "Fine models" folder of the work tree, below the active study's rows. It is there
//! only while the study has a fine model.

use egui::{Button, Color32, RichText, Sense, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::FineModelId;

use crate::app::SimpleSimApp;
use crate::editors::face_group::RenameDialog;
use crate::layout::study_drag::Mark;
use crate::layout::study_manager::mark_look;
use crate::status::{UiStudyStatus, ui_status_text};

/// The title of the folder.
pub const FOLDER: &str = "Fine models";

/// The mark a status has in the study manager.
fn mark(status: UiStudyStatus) -> Mark {
    match status {
        UiStudyStatus::UpToDate => Mark::Ready,
        UiStudyStatus::NeedsReRun => Mark::ReRun,
        UiStudyStatus::Running => Mark::Running,
        UiStudyStatus::Failed => Mark::Failed,
    }
}

/// The words of a status; a fine model's results are named as a study's are.
fn status_text(status: UiStudyStatus) -> &'static str {
    ui_status_text(status)
}

/// The mark, its colour and the words on hover of a status. An up to date fine model
/// whose cut check fails (`warning`) has a warning sign, not a tick.
fn look(
    status: UiStudyStatus,
    warning: Option<&str>,
    dark: bool,
) -> (&'static str, Color32, String) {
    match warning {
        Some(why) if status == UiStudyStatus::UpToDate => (
            icons::WARNING,
            crate::layout::attention_color(dark),
            format!("{}. {why}", status_text(status)),
        ),
        _ => {
            let (symbol, colour) = mark_look(mark(status), dark);
            (symbol, colour, status_text(status).to_string())
        }
    }
}

/// What is asked of one item, applied after drawing.
enum Ask {
    Open,
    Run,
    Edit,
    Rename,
    Delete,
}

/// Draws the folder.
pub fn draw(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(study) = app.doc.active_study() else {
        return;
    };
    if study.fine_models.is_empty() {
        return;
    }
    let study_id = study.id;
    let items: Vec<(FineModelId, String)> = (study.fine_models.iter())
        .map(|f| (f.id, f.name.clone()))
        .collect();
    let dark = app.settings.dark;
    let worst_first = [
        UiStudyStatus::Failed,
        UiStudyStatus::Running,
        UiStudyStatus::NeedsReRun,
    ];
    let folder = worst_first
        .into_iter()
        .find(|s| items.iter().any(|(id, _)| super::status(app, *id) == *s))
        .unwrap_or(UiStudyStatus::UpToDate);
    // The folder warns when a fine model in it does.
    let warning = (items.iter())
        .find_map(|(id, name)| super::cut_warning(app, *id).map(|why| format!("{name}: {why}")));
    let mut ask: Option<(FineModelId, Ask)> = None;
    let mut add = false;
    let drawn = ui.horizontal(|ui| {
        let (symbol, colour, words) = look(folder, warning.as_deref(), dark);
        ui.colored_label(colour, symbol).on_hover_text(words);
        let header = egui::CollapsingHeader::new(FOLDER)
            .id_salt(FOLDER)
            .default_open(true)
            .show(ui, |ui| {
                for (id, name) in &items {
                    if let Some(a) = item(app, ui, *id, name, dark) {
                        ask = Some((*id, a));
                    }
                }
            });
        header
            .header_response
            .interact(Sense::click())
            .context_menu(|ui| {
                if ui.button("Add fine model…").clicked() {
                    add = true;
                    ui.close();
                }
            });
    });
    // The tour of the fine model example points here.
    crate::ui_help::scroll_if_wanted(
        ui.ctx(),
        &drawn.response,
        crate::ui_help::ids::TREE_FINE_MODELS,
    );
    crate::ui_help::register(
        ui.ctx(),
        crate::ui_help::ids::TREE_FINE_MODELS,
        drawn.response.rect,
    );
    if add {
        super::add(app, study_id);
    }
    match ask {
        None => {}
        Some((id, Ask::Open)) => super::open_results(app, id),
        Some((id, Ask::Run)) => super::run(app, id),
        Some((id, Ask::Edit)) => super::edit(app, id),
        Some((id, Ask::Rename)) => {
            if let Some((_, f)) = app.doc.project().fine_model(id) {
                app.setup.rename = Some(RenameDialog {
                    id: id.0,
                    name: f.name.clone(),
                });
            }
        }
        Some((id, Ask::Delete)) => super::delete(app, id),
    }
}

/// One fine model: its mark, name and Run button. The status is in words on hover, as the
/// summaries of the tree's other items are.
fn item(app: &SimpleSimApp, ui: &mut Ui, id: FineModelId, name: &str, dark: bool) -> Option<Ask> {
    let status = super::status(app, id);
    let warning = super::cut_warning(app, id);
    let can_run = !app.run.is_running();
    let mut ask = None;
    ui.horizontal(|ui| {
        let (symbol, colour, words) = look(status, warning.as_deref(), dark);
        ui.colored_label(colour, symbol).on_hover_text(&words);
        let run = ui
            .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let run = ui
                    .add_enabled(can_run, Button::new(format!("{} Run", icons::PLAY)).small())
                    .on_disabled_hover_text("A run is already going.")
                    .on_hover_text("Run this fine model");
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let text = RichText::new(name);
                    let text = if app.fine.viewing == Some(id) {
                        text.strong()
                    } else {
                        text
                    };
                    let label = ui
                        .add(egui::Label::new(text).truncate().sense(Sense::click()))
                        .on_hover_text(&words);
                    if label.clicked() {
                        ask = Some(Ask::Open);
                    }
                    if label.double_clicked() {
                        ask = Some(Ask::Edit);
                    }
                    label.context_menu(|ui| {
                        let have = app.fine.results(id).is_some();
                        let mut entry = |ui: &mut Ui, on: bool, text: &str, what: Ask| {
                            if ui.add_enabled(on, Button::new(text)).clicked() {
                                ask = Some(what);
                                ui.close();
                            }
                        };
                        entry(ui, have, "Show results", Ask::Open);
                        entry(ui, can_run, "Run", Ask::Run);
                        entry(ui, true, "Edit", Ask::Edit);
                        entry(ui, true, "Rename", Ask::Rename);
                        entry(ui, true, "Delete", Ask::Delete);
                    });
                });
                run
            })
            .inner;
        if run.clicked() {
            ask = Some(Ask::Run);
        }
    });
    ask
}
