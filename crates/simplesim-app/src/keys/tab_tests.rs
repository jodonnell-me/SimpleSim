#![allow(clippy::unwrap_used)]

use egui::{Event, Key, Modifiers};

use super::capture::{self, KeysTabState, capture_events, matches, rows};
use super::print;
use super::*;

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn capturing(action: ActionId, slot: Slot) -> KeysTabState {
    KeysTabState {
        capturing: Some((action, slot)),
        ..Default::default()
    }
}

#[test]
fn search_filters_rows_by_name_and_by_key() {
    let b = Bindings::default();
    assert_eq!(rows(&b, "").len(), ActionId::ordered().len());
    let found = rows(&b, "undo");
    assert!(found.contains(&ActionId::Undo));
    assert!(found.len() < 5);
    // By key: Ctrl+Z is Undo's key.
    assert!(rows(&b, "ctrl+z").contains(&ActionId::Undo));
    assert!(rows(&b, "no such command anywhere").is_empty());
    assert!(matches(&b, ActionId::Rotate, "  ROTATE "));
}

#[test]
fn capturing_a_free_key_binds_it_and_swallows_it() {
    let mut b = Bindings::default();
    let mut state = capturing(ActionId::Save, Slot::Second);
    let mut events = vec![
        press(Key::F9, Modifiers::NONE),
        Event::Text("x".into()),
        Event::PointerGone,
    ];
    capture_events(&mut b, &mut state, &mut events);
    assert_eq!(
        b.get(ActionId::Save, Slot::Second),
        Some(Combo::Key(KeyCombo::plain(Key::F9)))
    );
    assert_eq!(state.capturing, None);
    assert_eq!(state.message, None);
    // The key and its text are gone; other events stay.
    assert_eq!(events.len(), 1);
}

#[test]
fn a_taken_key_is_refused_with_the_message_and_the_old_key_stays() {
    let mut b = Bindings::default();
    let old = b.get(ActionId::Save, Slot::Main);
    let mut state = capturing(ActionId::Save, Slot::Main);
    let mut events = vec![press(Key::Z, Modifiers::CTRL)];
    capture_events(&mut b, &mut state, &mut events);
    assert_eq!(b.get(ActionId::Save, Slot::Main), old);
    let message = state.message.unwrap();
    assert!(message.contains("already used by 'Undo'"), "{message}");
    assert!(events.is_empty());
}

#[test]
fn alt_is_refused_and_esc_cancels_without_changing_anything() {
    let mut b = Bindings::default();
    let before = b.clone();
    let mut state = capturing(ActionId::Save, Slot::Main);
    capture_events(&mut b, &mut state, &mut vec![press(Key::Q, Modifiers::ALT)]);
    assert_eq!(state.message.as_deref(), Some(ALT_REFUSED));
    assert_eq!(b, before);

    let mut state = capturing(ActionId::Save, Slot::Main);
    let mut events = vec![press(Key::Escape, Modifiers::NONE)];
    capture_events(&mut b, &mut state, &mut events);
    assert_eq!(state, KeysTabState::default());
    assert!(events.is_empty());
    assert_eq!(b, before);
}

#[test]
fn nothing_happens_without_a_key_press_or_a_waiting_button() {
    let mut b = Bindings::default();
    let mut state = capturing(ActionId::Save, Slot::Main);
    let mut events = vec![Event::Text("a".into())];
    capture_events(&mut b, &mut state, &mut events);
    assert!(state.capturing.is_some());
    assert_eq!(events.len(), 1);
    let mut idle = KeysTabState::default();
    let mut keys = vec![press(Key::F9, Modifiers::NONE)];
    capture_events(&mut b, &mut idle, &mut keys);
    assert_eq!(keys.len(), 1);
}

#[test]
fn reset_one_and_reset_all() {
    let mut b = Bindings::default();
    b.assign(
        ActionId::Save,
        Slot::Main,
        Combo::Key(KeyCombo::plain(Key::F9)),
    )
    .unwrap();
    b.reset(ActionId::Save).unwrap();
    assert!(b.is_default());
    b.assign(
        ActionId::Save,
        Slot::Main,
        Combo::Key(KeyCombo::plain(Key::F9)),
    )
    .unwrap();
    let mut extras = b.extras();
    extras.reverse_wheel = true;
    b.set_extras(extras);
    b.reset_all();
    assert!(b.is_default());
}

#[test]
fn the_printed_page_lists_every_action_and_key_and_is_standalone() {
    let mut b = Bindings::default();
    b.assign(
        ActionId::Save,
        Slot::Second,
        Combo::Key(KeyCombo::plain(Key::F9)),
    )
    .unwrap();
    let page = print::html(&b);
    assert!(page.starts_with("<!DOCTYPE html>"));
    assert!(page.trim_end().ends_with("</html>"));
    for &action in ActionId::ordered() {
        let label = action.label();
        let escaped = label
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        assert!(page.contains(&escaped), "{label}");
        for combo in b.slots(action).into_iter().flatten() {
            let text = combo.label(action.kind());
            assert!(page.contains(&text), "{label}: {text}");
        }
    }
    assert!(page.contains("F9"));
    for (control, _) in FIXED_CONTROLS {
        assert!(page.contains(control), "{control}");
    }
    for forbidden in [
        "http:", "https:", "<script", "<link", "<img", "src=", "href=",
    ] {
        assert!(!page.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn the_page_is_written_to_a_file() {
    let path = std::env::temp_dir().join("SimpleSim-key-list-test.html");
    print::write(&Bindings::default(), &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("SimpleSim key list"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_waiting_key_button_is_dropped_when_the_tab_is_not_shown() {
    let ctx = egui::Context::default();
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    let before = app.settings.bindings.clone();
    // Window closed: the pending capture is cancelled and the key is not bound.
    capture::set_state(&ctx, capturing(ActionId::Save, Slot::Main));
    app.settings_open = false;
    let input = egui::RawInput {
        events: vec![press(Key::F9, Modifiers::NONE)],
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| capture::run(&mut app, ui.ctx()));
    out.textures_delta.clear();
    assert_eq!(capture::state(&ctx).capturing, None);
    assert_eq!(app.settings.bindings, before);
}

#[test]
fn the_page_lists_the_mouse_settings_before_the_keyboard() {
    let page = print::html(&Bindings::default());
    let settings = page.find("Mouse settings").unwrap();
    assert!(settings < page.find("<h2>Keyboard").unwrap());
    assert!(settings > page.find("<h2>Mouse</h2>").unwrap());
}
