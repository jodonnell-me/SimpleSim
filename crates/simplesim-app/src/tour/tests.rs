//! Tests of the tour files, the engine and the placement of the box.
#![allow(clippy::unwrap_used)]

use egui::{Context, Event, Id, Key, Modifiers, Pos2, RawInput, Rect, vec2};

use super::view::place;
use super::*;
use crate::settings::UiSettings;

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))
}

fn examples_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

fn new_app() -> SimpleSimApp {
    SimpleSimApp::with_settings(UiSettings::default())
}

fn run_frame(ctx: &Context, app: &mut SimpleSimApp, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(screen()),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        let ctx = ui.ctx().clone();
        crate::tour::frame(app, &ctx);
    });
    output.textures_delta.clear();
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn every_tour_file_parses_and_is_named_after_its_example() {
    assert!(!sources().is_empty());
    for (stem, text) in sources() {
        let tour = parse(text).unwrap_or_else(|e| panic!("{stem}.json: {e}"));
        assert_eq!(&tour.id, stem, "the file name must be the example id");
    }
    assert_eq!(all().len(), sources().len());
}

#[test]
fn every_step_points_at_a_known_target() {
    for tour in all() {
        for (i, step) in tour.steps.iter().enumerate() {
            if let Some(id) = step.target {
                let known =
                    id == VIEWPORT || id == RIGHT_PANEL || crate::ui_help::info(id).is_some();
                assert!(known, "{} step {}: \"{id}\"", tour.id, i + 1);
            }
        }
    }
}

#[test]
fn an_unknown_target_is_refused_in_plain_english() {
    let json = r#"{"id":"x","title":"X","summary":"s",
        "steps":[{"target":"no.such.button","text":"Hello."}]}"#;
    let error = parse(json).unwrap_err();
    assert!(error.contains("no.such.button"), "{error}");
    assert!(error.contains("Step 1"), "{error}");
    assert!(parse(r#"{"id":"x","title":"X","summary":"s","steps":[]}"#).is_err());
    assert!(parse("not json").is_err());
}

#[test]
fn every_example_in_the_manifest_has_a_tour_and_every_tour_an_example() {
    let list = simplesim_core::examples::load_manifest(&examples_dir()).unwrap();
    assert!(!list.is_empty());
    for example in &list {
        assert!(
            find(&example.id).is_some(),
            "the example \"{}\" has no tour: add tours/{}.json",
            example.id,
            example.id
        );
    }
    for tour in all() {
        assert!(
            list.iter().any(|e| e.id == tour.id),
            "the tour \"{}\" has no example",
            tour.id
        );
    }
}

#[test]
fn every_tour_has_5_to_9_steps_with_short_plain_text() {
    for tour in all() {
        assert!(
            (5..=9).contains(&tour.steps.len()),
            "{} has {} steps",
            tour.id,
            tour.steps.len()
        );
        assert!(!tour.title.is_empty() && !tour.summary.is_empty());
        for step in &tour.steps {
            assert!(!step.text.trim().is_empty());
            for sentence in step.text.split(['.', '?', '!']) {
                let words = sentence.split_whitespace().count();
                assert!(
                    words <= 25,
                    "{}: \"{}\" has {words} words",
                    tour.id,
                    sentence
                );
            }
            let lower = step.text.to_lowercase();
            for banned in ["opus", "sonnet", "haiku", "gpt"] {
                assert!(!lower.contains(banned), "{}: {banned}", tour.id);
            }
        }
    }
}

#[test]
fn next_back_and_close_stay_inside_the_tour() {
    let mut state = TourState::default();
    assert!(!state.is_running());
    assert!(!state.go_next() && !state.go_back(), "nothing runs yet");
    assert!(!state.start("no-such-example"));
    assert!(state.start("bracket"));
    let count = find("bracket").unwrap().steps.len();
    assert_eq!(state.current().unwrap().1, 0);
    assert!(!state.go_back(), "Back on step 1 does nothing");
    assert_eq!(state.current().unwrap().1, 0);
    for expected in 1..count {
        assert!(state.go_next());
        assert_eq!(state.current().unwrap().1, expected);
    }
    assert!(!state.go_next(), "Next on the last step ends the tour");
    assert!(!state.is_running());

    assert!(state.start("bracket"));
    assert!(state.go_next() && state.go_next());
    assert!(state.go_back());
    assert_eq!(state.current().unwrap().1, 1);
    state.close();
    assert!(state.current().is_none());
    assert!(state.start("bracket"), "a tour can start again at step 1");
    assert_eq!(state.current().unwrap().1, 0);
}

#[test]
fn start_for_example_starts_at_step_1_and_knows_missing_tours() {
    let mut app = new_app();
    assert!(!start_for_example(&mut app, "no-such-example"));
    assert!(!app.tour.is_running());
    for tour in all() {
        assert!(start_for_example(&mut app, &tour.id));
        let (running, step) = app.tour.current().unwrap();
        assert_eq!((running.id.as_str(), step), (tour.id.as_str(), 0));
    }
}

#[test]
fn a_missing_anchor_shows_the_box_in_the_middle() {
    let size = vec2(320.0, 150.0);
    let middle = place(screen(), None, size);
    assert_eq!(middle.rect.center(), screen().center());
    assert!(middle.arrow.is_none());
    // A target that was drawn far outside the window counts as missing.
    let away = Rect::from_min_size(Pos2::new(5000.0, 5000.0), vec2(40.0, 20.0));
    assert_eq!(place(screen(), Some(away), size), middle);
}

#[test]
fn the_box_is_drawn_in_the_middle_with_a_note_when_the_button_is_not_shown() {
    let ctx = Context::default();
    let mut app = new_app();
    // The first frames draw no toolbar, so no button has an anchor.
    assert!(start_for_example(&mut app, "bracket"));
    for _ in 0..3 {
        run_frame(&ctx, &mut app, vec![]);
    }
    let rect = ctx
        .memory(|m| m.area_rect(Id::NULL.with("tour box")))
        .unwrap();
    assert!(
        (rect.center() - screen().center()).length() < 2.0,
        "{rect:?}"
    );
}

#[test]
fn the_box_goes_below_a_button_or_above_it_and_stays_on_screen() {
    let size = vec2(320.0, 150.0);
    let button = Rect::from_min_size(Pos2::new(300.0, 60.0), vec2(80.0, 30.0));
    let below = place(screen(), Some(button), size);
    assert!(below.rect.min.y > button.max.y);
    let (from, to) = below.arrow.unwrap();
    assert!(from.y > to.y - 1.0 || from.y < to.y, "{from:?} {to:?}");
    assert_eq!(to.y, button.max.y, "the arrow ends at the button");
    assert_eq!(from.y, below.rect.min.y, "the arrow starts at the box");

    let low = Rect::from_min_size(Pos2::new(300.0, 740.0), vec2(80.0, 30.0));
    let above = place(screen(), Some(low), size);
    assert!(above.rect.max.y < low.min.y);

    for x in [0.0, 600.0, 1150.0] {
        let edge = Rect::from_min_size(Pos2::new(x, 100.0), vec2(50.0, 30.0));
        let placed = place(screen(), Some(edge), size);
        assert!(
            screen().contains_rect(placed.rect),
            "{x}: {:?}",
            placed.rect
        );
    }
}

#[test]
fn a_tall_panel_gets_the_box_beside_it_and_the_view_gets_it_inside() {
    let size = vec2(320.0, 150.0);
    let panel = Rect::from_min_max(Pos2::new(900.0, 100.0), Pos2::new(1200.0, 780.0));
    let beside = place(screen(), Some(panel), size);
    assert!(beside.rect.max.x <= panel.min.x);
    assert!(beside.arrow.is_some());

    let view = Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(1200.0, 780.0));
    let inside = place(screen(), Some(view), size);
    assert!(view.contains_rect(inside.rect));
    assert!(inside.arrow.is_none());
}

#[test]
fn a_whole_tour_changes_nothing_in_the_project() {
    let ctx = Context::default();
    let mut app = new_app();
    let before = serde_json::to_string(app.doc.project()).unwrap();
    let camera = format!("{:?}", app.view.camera.rot);
    assert!(start_for_example(&mut app, "bracket"));
    let count = find("bracket").unwrap().steps.len();
    for _ in 0..count {
        run_frame(&ctx, &mut app, vec![]);
        app.tour.go_next();
    }
    run_frame(&ctx, &mut app, vec![]);
    assert!(!app.tour.is_running());
    assert_eq!(serde_json::to_string(app.doc.project()).unwrap(), before);
    assert!(!app.doc.is_modified());
    assert_eq!(format!("{:?}", app.view.camera.rot), camera);
}

#[test]
fn the_keys_work_only_while_the_box_has_the_pointer_or_the_focus() {
    let ctx = Context::default();
    let mut app = new_app();
    assert!(start_for_example(&mut app, "bracket"));
    run_frame(&ctx, &mut app, vec![]);
    run_frame(&ctx, &mut app, vec![]);
    // The pointer is away and no button has the focus: the keys are not taken.
    app.tour.keys_live = false;
    run_frame(&ctx, &mut app, vec![key(Key::ArrowRight), key(Key::Escape)]);
    assert_eq!(app.tour.current().unwrap().1, 0);
    assert!(app.tour.is_running());
    app.tour.keys_live = true;
    let before = app.tour.current().unwrap().1;
    run_frame(&ctx, &mut app, vec![key(Key::ArrowRight)]);
    assert_eq!(app.tour.current().unwrap().1, before + 1);
    app.tour.keys_live = true;
    run_frame(&ctx, &mut app, vec![key(Key::ArrowLeft)]);
    assert_eq!(app.tour.current().unwrap().1, before);
    app.tour.keys_live = true;
    run_frame(&ctx, &mut app, vec![key(Key::Escape)]);
    assert!(!app.tour.is_running());
}
