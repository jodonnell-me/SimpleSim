//! The words about a fine model beside its results (the top of the Results tab) and in its
//! editor: what became of each load and fixture, the message that the full study ran first,
//! the cut check and every note. The switch to the full part, the comparison table and the
//! coloured cut face (issue #358) belong in [`show`].

use egui::{CollapsingHeader, RichText, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::fine_results::{CutCheck, FineOutcome, ItemInArea};
use simplesim_core::{FineModel, Quantity, StudyId};

use crate::app::SimpleSimApp;
use crate::editors::fine_model::FineModelEditor;
use crate::layout::attention_color;
use crate::results::plots::format_value;

/// What "what became of it" reads as.
pub fn what_text(what: ItemInArea) -> String {
    match what {
        ItemInArea::Whole => "all of it".into(),
        ItemInArea::PartInArea => "the part in the area".into(),
        ItemInArea::Scaled(share) => {
            format!(
                "scaled to {} % (same force per area)",
                format_value(share * 100.0)
            )
        }
        ItemInArea::Outside => "outside the area".into(),
    }
}

/// The loads and fixtures of the full study with a lock each. With `outcome`, what became of
/// each in the area; without, only their names.
pub fn items(app: &SimpleSimApp, ui: &mut Ui, study: StudyId, outcome: Option<&FineOutcome>) {
    let lock = |ui: &mut Ui, text: String| {
        ui.add(egui::Label::new(format!("{} {text}", icons::LOCK)).wrap());
    };
    match outcome {
        Some(outcome) => {
            for item in &outcome.items {
                let text = format!("{}: {}", item.name, what_text(item.what));
                lock(ui, text);
                if let Some(note) = &item.note {
                    ui.label(RichText::new(note).weak().small());
                }
            }
        }
        None => {
            let project = app.doc.project();
            let Some(study) = project.study(study) else {
                return;
            };
            let fixtures = project.fixture_cell(study.fixture_cell);
            for f in fixtures.iter().flat_map(|c| &c.fixtures) {
                if !f.suppressed {
                    lock(ui, f.name.clone());
                }
            }
            let loads = project.load_cell(study.load_cell);
            for l in loads.iter().flat_map(|c| &c.loads) {
                if !l.suppressed {
                    lock(ui, l.name.clone());
                }
            }
            ui.label(
                RichText::new("Run the fine model to see how much of each is in the area.")
                    .weak()
                    .small(),
            );
        }
    }
    ui.label(RichText::new("Change them in the full study.").weak());
}

/// The list under the editor's entries.
pub(crate) fn editor_items(app: &SimpleSimApp, editor: &FineModelEditor, ui: &mut Ui) {
    let project = app.doc.project();
    let known = editor
        .edit
        .filter(|_| editor.unchanged_area(project))
        .and_then(|id| app.fine.current(project, id));
    ui.add_space(6.0);
    CollapsingHeader::new("Loads and fixtures in the area")
        .id_salt("fine_editor_items")
        .default_open(known.is_some())
        .show(ui, |ui| {
            items(app, ui, editor.study, known.map(|k| &*k.outcome));
        });
}

/// The cut check in words: the difference and the limit, the warning and what goes with it.
fn cut_check(app: &SimpleSimApp, ui: &mut Ui, check: &CutCheck, model: &FineModel) {
    let dark = app.settings.dark;
    let limit = format_value(model.cut_limit * 100.0);
    ui.label(format!(
        "Difference at the cut: {} % (limit {limit} %)",
        CutCheck::difference_text(check.difference, model)
    ))
    .on_hover_text(
        "How much the stress on the cut faces differs between the full study and the fine \
         model: 95 % of each cut face stays within it. A check, not a proof.",
    );
    if let Some(warning) = check.warning(model) {
        ui.label(RichText::new(warning).color(attention_color(dark)).strong());
    }
    let largest = check
        .faces
        .iter()
        .map(|f| f.largest.value)
        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
    if let Some(largest) = largest {
        ui.label(
            RichText::new(format!(
                "Largest difference at one point: {} %",
                format_value(largest * 100.0)
            ))
            .weak(),
        );
    }
    if check.reference_stress < check.highest_stress {
        let units = app.doc.project().display_units;
        let unit = units.unit_label(Quantity::Stress);
        let text = |v| format_value(units.to_display(Quantity::Stress, v));
        ui.label(
            RichText::new(format!(
                "Highest stress in the fine model: {} {unit}; the differences are compared \
                 with {} {unit}.",
                text(check.highest_stress),
                text(check.reference_stress)
            ))
            .weak(),
        );
    }
    if let Some(note) = check.reference_note() {
        ui.label(RichText::new(note).weak());
    }
}

/// The top of the Results tab while a fine model's results are shown. Returns false when
/// they are not.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) -> bool {
    let Some(id) = app.results.fine_model() else {
        return false;
    };
    let project = app.doc.project();
    let Some((study, model)) = project.fine_model(id) else {
        return false;
    };
    let (study, model) = (study.id, model.clone());
    let mut back = false;
    let mut run = false;
    let current = app.fine.current(project, id).is_some();
    let dark = app.settings.dark;
    ui.label(
        RichText::new(format!("Fine model: {}", model.name))
            .strong()
            .size(15.0),
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("The fine area only.").weak());
        back = ui.button("Show the full study").clicked();
    });
    if current {
        if let Some(stored) = app.fine.results(id) {
            if let Some(message) = &stored.message {
                ui.label(RichText::new(message).color(attention_color(dark)));
            }
            cut_check(app, ui, &stored.outcome.cut_check, &model);
            if let Some(note) = stored.outcome.numbers.near_cut_note() {
                ui.label(RichText::new(note).color(attention_color(dark)));
            }
            // The notes about single loads and fixtures are in the list below.
            let items_say: Vec<&String> =
                (stored.outcome.items.iter().filter_map(|i| i.note.as_ref())).collect();
            for note in &stored.outcome.notes {
                if !items_say.contains(&note) {
                    ui.label(RichText::new(note).weak());
                }
            }
            CollapsingHeader::new("Loads and fixtures in the area")
                .id_salt("fine_results_items")
                .default_open(true)
                .show(ui, |ui| items(app, ui, study, Some(&stored.outcome)));
        }
    } else {
        ui.label(
            RichText::new(super::OUT_OF_DATE)
                .color(attention_color(dark))
                .strong(),
        );
        ui.label(RichText::new("The plots are hidden until it is run again.").weak());
        run = ui
            .add_enabled(!app.run.is_running(), egui::Button::new("Run fine model"))
            .clicked();
    }
    ui.separator();
    if back {
        super::close_results(app);
    }
    if run {
        super::run(app, id);
    }
    true
}
