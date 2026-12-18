//! The study setting "Parts without enough fixtures" (`docs/UI.md`, "M6"). It sits in the
//! **Run ▾** menu and applies to the active study. The choices are Stop and say what is
//! missing (default), Soft springs, and Inertia relief. Each change is one undo step
//! (`SetSolverSettings`). When a run used one of the two opt-in choices, the status strip
//! says so after the run ([`strip_text`]).

use egui::Ui;
use simplesim_core::{Command, FreeParts, SolverSettings, Study};

use crate::app::SimpleSimApp;

/// The heading of the setting.
pub const HEADING: &str = "Parts without enough fixtures";

/// The three choices, in menu order.
pub const CHOICES: [FreeParts; 3] = [
    FreeParts::Stop,
    FreeParts::SoftSprings,
    FreeParts::InertiaRelief,
];

/// The menu text of a choice.
pub fn choice_label(choice: FreeParts) -> &'static str {
    match choice {
        FreeParts::Stop => "Stop and say what is missing",
        FreeParts::SoftSprings => "Add soft springs",
        FreeParts::InertiaRelief => "Balance with inertia (inertia relief)",
    }
}

/// The hover text of a choice, in plain English.
pub fn choice_hint(choice: FreeParts) -> &'static str {
    match choice {
        FreeParts::Stop => "The run stops and tells you which way the part can still move.",
        FreeParts::SoftSprings => {
            "Very soft springs hold the part still so the run can finish. Check the reaction \
             forces in the springs: they should be close to zero."
        }
        FreeParts::InertiaRelief => {
            "The loads are balanced by the part's own weight and motion, as for a part in \
             flight. Use it for a part with no fixtures at all."
        }
    }
}

/// What the status strip says after a run that used the choice, or `None` for Stop.
pub fn strip_text(choice: FreeParts) -> Option<&'static str> {
    match choice {
        FreeParts::Stop => None,
        FreeParts::SoftSprings => Some("Soft springs were used for parts without enough fixtures"),
        FreeParts::InertiaRelief => {
            Some("Inertia relief was used for parts without enough fixtures")
        }
    }
}

/// The command that sets the choice for `study`, keeping its other solver settings.
pub fn command(study: &Study, choice: FreeParts) -> Command {
    let mut settings: SolverSettings = study.solver_settings.clone();
    settings.free_parts = choice;
    Command::SetSolverSettings {
        study: study.id,
        settings,
    }
}

/// Draws the setting inside the Run ▾ menu.
pub fn menu(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(study) = app.doc.active_study().cloned() else {
        return;
    };
    ui.label(egui::RichText::new(HEADING).strong());
    for choice in CHOICES {
        let selected = study.solver_settings.free_parts == choice;
        if ui
            .radio(selected, choice_label(choice))
            .on_hover_text(choice_hint(choice))
            .clicked()
            && !selected
        {
            crate::editors::apply_and_report(app, command(&study, choice));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;

    #[test]
    fn the_default_is_stop_and_says_nothing_in_the_strip() {
        assert_eq!(FreeParts::default(), FreeParts::Stop);
        assert_eq!(strip_text(FreeParts::Stop), None);
        assert!(
            strip_text(FreeParts::SoftSprings)
                .unwrap()
                .contains("Soft springs")
        );
        assert!(
            strip_text(FreeParts::InertiaRelief)
                .unwrap()
                .contains("Inertia relief")
        );
    }

    #[test]
    fn choosing_a_setting_is_one_undo_step() {
        let mut doc = Document::new();
        crate::import::add_part(&mut doc, "b.step", b"x".to_vec(), Vec::new()).unwrap();
        let before = doc.project().clone();
        let study = doc.active_study().unwrap().clone();
        doc.apply(command(&study, FreeParts::SoftSprings)).unwrap();
        assert_eq!(
            doc.active_study().unwrap().solver_settings.free_parts,
            FreeParts::SoftSprings
        );
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }
}
