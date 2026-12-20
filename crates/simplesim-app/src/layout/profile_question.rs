//! The first-start question "Which program are you used to?" (issue #280). It is asked once
//! on a new install, and once for anyone updating from 0.9.0 (settings without the "asked"
//! flag). The answer picks the matching key profile; it can be changed any time in
//! Settings > Keys and mouse.

use egui::{Context, Ui};

use crate::app::SimpleSimApp;
use crate::keys::profiles;

/// The question.
pub const QUESTION: &str = "Which program are you used to?";
/// The line under the question.
pub const HINT: &str = "SimpleSim will use the same mouse and keys. You can change this \
later in Settings, under Keys and mouse.";

/// What each built-in profile says on its button, as (profile, line under it).
pub const CHOICES: [(&str, &str); 4] = [
    (
        profiles::SIMPLESIM,
        "SimpleSim's own keys (right or middle mouse button turns the view)",
    ),
    (
        profiles::SOLIDWORKS,
        "SolidWorks: middle button turns the view",
    ),
    (
        profiles::FUSION,
        "Fusion: Shift + middle button turns the view",
    ),
    (
        profiles::ANSYS,
        "Ansys Mechanical: middle button turns the view, number keys for views",
    ),
];

/// The buttons, one per profile. Returns the profile the user clicked this frame.
pub fn contents(ui: &mut Ui) -> Option<&'static str> {
    let mut chosen = None;
    ui.heading(QUESTION);
    ui.add_space(4.0);
    ui.label(egui::RichText::new(HINT).weak());
    ui.add_space(8.0);
    for (name, note) in CHOICES {
        ui.horizontal(|ui| {
            let button = egui::Button::new(name).min_size(egui::vec2(140.0, 0.0));
            if ui.add(button).clicked() {
                chosen = Some(name);
            }
            ui.label(egui::RichText::new(note).weak());
        });
    }
    chosen
}

/// Draws the question while `app.ask_profile` is set, and applies the answer.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.ask_profile {
        return;
    }
    let modal = egui::Modal::new(egui::Id::unique("simplesim_profile_question")).show(ctx, |ui| {
        ui.set_width(460.0);
        contents(ui)
    });
    if let Some(name) = modal.inner {
        app.settings
            .profiles
            .answer_first_start(name, &mut app.settings.bindings);
        app.ask_profile = false;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::settings::UiSettings;

    fn frame(ctx: &Context, app: &mut SimpleSimApp, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| show(app, ui.ctx()));
        output.textures_delta.clear();
    }

    #[test]
    fn it_is_not_asked_unless_the_real_start_sets_it() {
        // Tests and screenshots build the app with settings only: never asked.
        let app = SimpleSimApp::with_settings(UiSettings::default());
        assert!(!app.ask_profile);
        assert!(!app.settings.profiles.asked);
    }

    #[test]
    fn choosing_a_program_sets_the_profile_and_is_remembered() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.ask_profile = true;
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        assert!(app.ask_profile, "the question stays until it is answered");
        // Without changes made by hand, the answer can also be given through the same
        // call the button makes.
        let mut s = app.settings.clone();
        s.profiles
            .answer_first_start(profiles::FUSION, &mut s.bindings);
        assert!(s.profiles.asked);
        assert_eq!(s.bindings, profiles::built_in(profiles::FUSION).unwrap());
        // A settings file with the flag never asks again.
        let json = serde_json::to_string(&s).unwrap();
        let back: UiSettings = serde_json::from_str(&json).unwrap();
        assert!(back.profiles.asked);
    }

    #[test]
    fn there_is_one_button_per_built_in_profile() {
        let names: Vec<&str> = CHOICES.iter().map(|c| c.0).collect();
        assert_eq!(names, profiles::BUILT_IN);
    }
}
