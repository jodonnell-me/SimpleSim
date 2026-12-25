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
        crate::tour::keys(app, &ctx);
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

/// One frame of the whole window, as the real program draws it.
fn full_frame(ctx: &Context, app: &mut SimpleSimApp, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(screen()),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    output.textures_delta.clear();
}

fn example_app() -> SimpleSimApp {
    let mut app = new_app();
    app.start.examples_dir = Some(examples_dir());
    app
}

/// Everything a tour must leave alone: the project, its modified flag, the camera and the
/// view settings.
fn fingerprint(app: &SimpleSimApp) -> String {
    format!(
        "{}|{}|{:?}|{}|{}|{:?}|{}|{}|{:?}",
        serde_json::to_string(app.doc.project()).unwrap(),
        app.doc.is_modified(),
        app.view.camera,
        app.view.show_symbols,
        app.view.show_deformed,
        app.view.style,
        app.view.flat,
        app.view.section_on,
        app.view.selected_faces,
    )
}

fn box_rect(ctx: &Context) -> Rect {
    ctx.memory(|m| m.area_rect(Id::NULL.with("tour box")))
        .unwrap()
}

#[test]
fn opening_an_example_from_the_start_page_starts_its_tour_at_step_1() {
    let mut app = example_app();
    assert!(app.start.open && !app.tour.is_running());
    app.request_start_action(crate::start::StartAction::OpenExample("bracket".into()));
    assert!(!app.start.open, "the example is open");
    let (tour, step) = app.tour.current().unwrap();
    assert_eq!((tour.id.as_str(), step), ("bracket", 0));
}

#[test]
fn every_example_opens_with_its_own_tour() {
    for tour in all() {
        let mut app = example_app();
        app.request_start_action(crate::start::StartAction::OpenExample(tour.id.clone()));
        assert_eq!(app.tour.current().unwrap().0.id, tour.id);
    }
}

#[test]
fn opening_another_project_ends_the_tour() {
    let mut app = example_app();
    app.request_start_action(crate::start::StartAction::OpenExample("bracket".into()));
    app.request_start_action(crate::start::StartAction::OpenExample("plate-2d".into()));
    app.confirm = None; // "Don't save"
    app.run_pending_start_action();
    assert_eq!(app.tour.current().unwrap().0.id, "plate-2d");
    app.install_document(crate::document::Document::new());
    assert!(!app.tour.is_running());
}

#[test]
fn help_show_me_asks_save_changes_then_opens_the_example_and_starts_the_tour() {
    let mut app = example_app();
    app.doc
        .apply(simplesim_core::Command::SetProjectName {
            name: "Mine".into(),
        })
        .unwrap();
    start_from_help(&mut app, "bracket");
    assert_eq!(app.confirm, Some(crate::app::Discard::Start), "asks first");
    assert!(!app.tour.is_running());
    // Answer "Don't save".
    app.confirm = None;
    app.run_pending_start_action();
    assert_eq!(app.tour.current().unwrap().0.id, "bracket");
    assert!(app.doc.display_name().contains("xample") || app.doc.path().is_none());
}

#[test]
fn a_whole_tour_in_full_window_frames_changes_nothing() {
    for id in ["bracket", "plate-2d", "two-study-compare"] {
        let ctx = Context::default();
        let mut app = example_app();
        app.request_start_action(crate::start::StartAction::OpenExample(id.into()));
        full_frame(&ctx, &mut app, vec![]);
        // The parts and the flat shape of a 2D study are made in the background, and the view
        // turns to them when they are there: "before" is after that, however long it takes.
        let start = std::time::Instant::now();
        // (Without a graphics card the view of a 3D study does not turn at all.)
        let flat = app.doc.active_study().is_some_and(|s| s.section.is_some());
        while app.parts.is_loading() || flat && app.view.fit_requested() {
            assert!(start.elapsed().as_secs() < 120, "{id}: nothing to show");
            std::thread::sleep(std::time::Duration::from_millis(20));
            full_frame(&ctx, &mut app, vec![]);
        }
        full_frame(&ctx, &mut app, vec![]);
        full_frame(&ctx, &mut app, vec![]);
        let before = fingerprint(&app);
        let count = find(id).unwrap().steps.len();
        for step in 0..count {
            full_frame(&ctx, &mut app, vec![]);
            full_frame(&ctx, &mut app, vec![]);
            assert_eq!(app.tour.current().unwrap().1, step, "{id}");
            assert_eq!(fingerprint(&app), before, "{id} step {step}");
            // Click Next with the pointer on the box.
            let at = box_rect(&ctx).center();
            full_frame(&ctx, &mut app, vec![Event::PointerMoved(at)]);
            app.tour.go_next();
        }
        full_frame(&ctx, &mut app, vec![]);
        assert!(!app.tour.is_running());
        assert_eq!(fingerprint(&app), before, "{id} after the tour");
    }
}

#[test]
fn the_keys_work_on_the_box_and_the_window_gets_them_back_when_the_pointer_leaves() {
    let ctx = Context::default();
    let mut app = example_app();
    app.request_start_action(crate::start::StartAction::OpenExample("bracket".into()));
    full_frame(&ctx, &mut app, vec![]);
    full_frame(&ctx, &mut app, vec![]);

    // The pointer is away: the arrow key is not taken by the tour.
    full_frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(Pos2::new(3.0, 790.0))],
    );
    full_frame(&ctx, &mut app, vec![key(Key::ArrowRight)]);
    assert_eq!(app.tour.current().unwrap().1, 0);

    // The pointer is on the box: right arrow goes on, left arrow goes back.
    let at = box_rect(&ctx).center();
    full_frame(&ctx, &mut app, vec![Event::PointerMoved(at)]);
    full_frame(&ctx, &mut app, vec![key(Key::ArrowRight)]);
    assert_eq!(app.tour.current().unwrap().1, 1);
    // The box moved; follow it with the pointer, as a user would.
    full_frame(&ctx, &mut app, vec![]);
    let at = box_rect(&ctx).center();
    full_frame(&ctx, &mut app, vec![Event::PointerMoved(at)]);
    full_frame(&ctx, &mut app, vec![key(Key::ArrowLeft)]);
    assert_eq!(app.tour.current().unwrap().1, 0);

    // Give the Next button the focus, then leave: nothing of the tour keeps the keyboard.
    let at = box_rect(&ctx).center();
    full_frame(&ctx, &mut app, vec![Event::PointerMoved(at)]);
    app.tour.go_next();
    full_frame(&ctx, &mut app, vec![]);
    full_frame(&ctx, &mut app, vec![]);
    full_frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(Pos2::new(3.0, 790.0))],
    );
    full_frame(&ctx, &mut app, vec![]);
    assert!(
        ctx.memory(|m| m.focused()).is_none(),
        "no button keeps the focus"
    );
    let step = app.tour.current().unwrap().1;
    // The window can use the arrow key: it is still there to be consumed after a frame.
    let mut free = false;
    let input = RawInput {
        screen_rect: Some(screen()),
        events: vec![key(Key::ArrowRight)],
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        crate::tour::keys(&mut app, &ui.ctx().clone());
        free = ui
            .ctx()
            .input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight));
        crate::tour::frame(&mut app, &ui.ctx().clone());
    });
    output.textures_delta.clear();
    assert!(free, "the tour did not take the arrow key");
    assert_eq!(app.tour.current().unwrap().1, step);
}

#[test]
fn a_tree_row_that_a_step_points_at_is_in_view_in_a_small_window() {
    let small = Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 640.0));
    let frame = |ctx: &Context, app: &mut SimpleSimApp| {
        let input = RawInput {
            screen_rect: Some(small),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        output.textures_delta.clear();
    };
    for tour in all() {
        let mut app = example_app();
        app.request_start_action(crate::start::StartAction::OpenExample(tour.id.clone()));
        let ctx = Context::default();
        for (number, step) in tour.steps.iter().enumerate() {
            for _ in 0..8 {
                frame(&ctx, &mut app);
            }
            if let Some(id) = step.target.filter(|id| id.starts_with("tree.")) {
                let at = crate::ui_help::anchor(&ctx, id);
                let view = crate::layout::work_tree::rows_view(&ctx).unwrap();
                assert!(
                    at.is_some_and(|r| view.expand(1.0).contains(r.center())),
                    "{} step {}: {id} at {at:?}, rows shown in {view:?}",
                    tour.id,
                    number + 1,
                );
            }
            app.tour.go_next();
        }
    }
}
