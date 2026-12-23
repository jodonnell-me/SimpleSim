//! The words about a fine model beside its results (the top of the Results tab) and in its
//! editor: what became of each load and fixture, the message that the full study ran first,
//! the switch to the full part, the comparison with its cut check ([`super::table`]) and
//! every note.

use egui::{CollapsingHeader, RichText, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::StudyId;
use simplesim_core::fine_results::{FineOutcome, ItemInArea};

use crate::app::SimpleSimApp;
use crate::editors::fine_model::FineModelEditor;
use crate::layout::attention_color;
use crate::results::plots::format_value;

use super::{table, view};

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

/// The top of the Results tab while a fine model's results, or the full run that drove it,
/// are shown. Returns false when they are not.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) -> bool {
    let Some(id) = app.results.fine_model() else {
        return false;
    };
    let project = app.doc.project();
    let Some((study, model)) = project.fine_model(id) else {
        return false;
    };
    let (study, model) = (study.id, model.clone());
    let mut run = false;
    let mut asked = table::Asked::default();
    let current = app.fine.current(project, id).is_some();
    let dark = app.settings.dark;
    ui.label(
        RichText::new(format!("Fine model: {}", model.name))
            .strong()
            .size(15.0),
    );
    view::switch(app, ui);
    if let Some(note) = view::full_part_note(app) {
        // The draft study's run is warned about: it is not what its results are.
        let draft = note == view::HIGH_QUALITY_RUN;
        ui.label(if draft {
            RichText::new(note).color(attention_color(dark))
        } else {
            RichText::new(note).weak()
        });
    }
    if current {
        if let Some(stored) = app.fine.results(id) {
            if let Some(message) = &stored.message {
                ui.label(RichText::new(message).color(attention_color(dark)));
            }
            asked = table::show(app, ui, stored, &model);
            // The notes about single loads and fixtures are in the list below, and those
            // about the cut are above.
            let mut said: Vec<String> =
                (stored.outcome.items.iter().filter_map(|i| i.note.clone())).collect();
            said.extend(stored.outcome.numbers.near_cut_note());
            said.extend(stored.outcome.cut_check.reference_note());
            for note in &stored.outcome.notes {
                if !said.contains(note) {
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
    if run {
        super::run(app, id);
    }
    if asked.larger {
        super::larger::open(app, id);
    }
    if asked.side_by_side {
        super::side::open(app, id);
    }
    true
}
