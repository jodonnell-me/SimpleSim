#![allow(clippy::unwrap_used)]

use egui::{Event, Key, Modifiers};
use glam::Vec2;

use super::*;
use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::settings::{UiMode, UiSettings};
use crate::view3d::{Camera, StandardView};

fn key(k: Key) -> Combo {
    Combo::Key(KeyCombo::plain(k))
}

fn ctrl(k: Key) -> Combo {
    Combo::Key(KeyCombo::ctrl(k))
}

#[test]
fn the_defaults_have_no_conflicts() {
    let b = Bindings::default();
    let mut seen: Vec<(Combo, ActionId)> = Vec::new();
    for &action in b.actions() {
        for combo in b.slots(action).into_iter().flatten() {
            if let Some((_, other)) = seen.iter().find(|(c, _)| *c == combo) {
                panic!("{combo:?} is used by {other:?} and {action:?}");
            }
            seen.push((combo, action));
            assert_eq!(b.check(action, combo), Ok(()), "{action:?}");
        }
    }
}

#[test]
fn the_defaults_are_todays_keys_plus_t_m_and_the_new_ones() {
    let b = Bindings::default();
    let label = |a| b.label_for(a);
    assert_eq!(label(ActionId::New).as_deref(), Some("Ctrl+N"));
    assert_eq!(label(ActionId::Open).as_deref(), Some("Ctrl+O"));
    assert_eq!(label(ActionId::Save).as_deref(), Some("Ctrl+S"));
    assert_eq!(label(ActionId::Undo).as_deref(), Some("Ctrl+Z"));
    assert_eq!(label(ActionId::Redo).as_deref(), Some("Ctrl+Y"));
    assert_eq!(label(ActionId::Help).as_deref(), Some("F1"));
    assert_eq!(label(ActionId::Fit).as_deref(), Some("F"));
    assert_eq!(label(ActionId::ViewCube).as_deref(), Some("Space"));
    assert_eq!(label(ActionId::ShortcutBox).as_deref(), Some("S"));
    assert_eq!(
        b.get(ActionId::ShortcutBox, Slot::Second),
        Some(Combo::Key(KeyCombo::shift(Key::S)))
    );
    assert_eq!(label(ActionId::NextPlot).as_deref(), Some("Right arrow"));
    assert_eq!(label(ActionId::PreviousPlot).as_deref(), Some("Left arrow"));
    assert_eq!(label(ActionId::FoldWorkTree).as_deref(), Some("T"));
    assert_eq!(label(ActionId::FoldStudyManager).as_deref(), Some("M"));
    assert_eq!(label(ActionId::Tool(Action::Run)).as_deref(), Some("F5"));
    assert_eq!(
        label(ActionId::Tool(Action::Measure)).as_deref(),
        Some("Ctrl+M")
    );
    assert_eq!(
        label(ActionId::Tool(Action::AddFixed)).as_deref(),
        Some("Ctrl+Shift+F")
    );
    assert_eq!(
        label(ActionId::Tool(Action::AddForce)).as_deref(),
        Some("Ctrl+Shift+L")
    );
    assert_eq!(
        label(ActionId::Tool(Action::Mesh)).as_deref(),
        Some("Ctrl+Shift+M")
    );
    for (i, view) in StandardView::SHORTCUT_ORDER.into_iter().enumerate() {
        assert_eq!(
            label(ActionId::View(view)),
            Some(format!("Ctrl+{}", i + 1)),
            "{view:?}"
        );
    }
    assert_eq!(label(ActionId::Rotate).as_deref(), Some("Right drag"));
    assert_eq!(label(ActionId::Pan).as_deref(), Some("Ctrl+Middle drag"));
    assert_eq!(label(ActionId::ZoomDrag), None);
    assert_eq!(label(ActionId::SelectAdd).as_deref(), Some("Ctrl+click"));
    assert_eq!(label(ActionId::Tool(Action::AddHinge)), None);
}

#[test]
fn a_taken_combination_is_refused_with_a_plain_message_and_the_old_key_stays() {
    let mut b = Bindings::default();
    let before = b.clone();
    let err = b
        .assign(ActionId::Undo, Slot::Main, ctrl(Key::M))
        .unwrap_err();
    assert_eq!(
        err,
        "Ctrl+M is already used by 'Measure'. Change that one first."
    );
    assert_eq!(b, before, "nothing changed");
    assert_eq!(b.label_for(ActionId::Undo).as_deref(), Some("Ctrl+Z"));

    // Moving Measure off Ctrl+M first frees it.
    b.clear(ActionId::Tool(Action::Measure), Slot::Main);
    b.assign(ActionId::Undo, Slot::Second, ctrl(Key::M))
        .unwrap();
    assert_eq!(
        b.action_for_key(KeyCombo::ctrl(Key::M)),
        Some(ActionId::Undo)
    );
    assert_eq!(
        b.label_for(ActionId::Undo).as_deref(),
        Some("Ctrl+Z"),
        "main first"
    );

    // Mouse drags conflict the same way.
    let err = b
        .assign(
            ActionId::ZoomDrag,
            Slot::Main,
            Combo::Mouse(MouseCombo::plain(MouseButton::Right)),
        )
        .unwrap_err();
    assert_eq!(
        err,
        "Right drag is already used by 'Rotate the view'. Change that one first."
    );
}

#[test]
fn alt_esc_enter_and_tab_are_refused() {
    let alt = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    assert_eq!(
        KeyCombo::from_egui(Key::K, alt),
        Err(ALT_REFUSED.to_owned())
    );
    assert_eq!(
        MouseCombo::from_egui(MouseButton::Left, alt),
        Err(ALT_REFUSED.to_owned())
    );
    for k in [Key::Escape, Key::Enter, Key::Tab] {
        assert_eq!(
            KeyCombo::from_egui(k, Modifiers::NONE),
            Err(FIXED_REFUSED.to_owned())
        );
        let mut b = Bindings::default();
        assert_eq!(
            b.assign(ActionId::Fit, Slot::Second, key(k)),
            Err(FIXED_REFUSED.to_owned())
        );
        assert_eq!(KeyCombo::parse(&KeyCombo::plain(k).stored()), None);
    }
    assert_eq!(
        KeyCombo::from_egui(Key::K, Modifiers::COMMAND | Modifiers::SHIFT),
        Ok(KeyCombo::ctrl_shift(Key::K))
    );
}

#[test]
fn keys_and_mouse_buttons_only_go_on_their_own_kind_of_action() {
    let mut b = Bindings::default();
    assert!(
        b.assign(
            ActionId::Fit,
            Slot::Second,
            Combo::Mouse(MouseCombo::plain(MouseButton::Left))
        )
        .is_err()
    );
    assert!(
        b.assign(ActionId::Rotate, Slot::Second, key(Key::R))
            .is_err()
    );
    // A plain click picks; adding to the selection needs Ctrl or Shift on the left button.
    assert!(
        b.assign(
            ActionId::SelectAdd,
            Slot::Main,
            Combo::Mouse(MouseCombo::plain(MouseButton::Left))
        )
        .is_err()
    );
    b.assign(
        ActionId::SelectAdd,
        Slot::Main,
        Combo::Mouse(MouseCombo {
            button: MouseButton::Left,
            mods: Mods::Shift,
        }),
    )
    .unwrap();
    assert_eq!(
        b.label_for(ActionId::SelectAdd).as_deref(),
        Some("Shift+click")
    );
    // Rotate on plain left-drag is allowed (a click still picks).
    b.assign(
        ActionId::Rotate,
        Slot::Main,
        Combo::Mouse(MouseCombo::plain(MouseButton::Left)),
    )
    .unwrap();
}

#[test]
fn reset_one_and_reset_all() {
    let mut b = Bindings::default();
    b.clear(ActionId::Undo, Slot::Main);
    b.assign(ActionId::Redo, Slot::Second, ctrl(Key::Z))
        .unwrap();
    // Undo's default is taken by Redo now: refused, nothing changes.
    let err = b.reset(ActionId::Undo).unwrap_err();
    assert_eq!(
        err,
        "Ctrl+Z is already used by 'Redo'. Change that one first."
    );
    b.reset(ActionId::Redo).unwrap();
    b.reset(ActionId::Undo).unwrap();
    assert!(b.is_default());

    b.assign(ActionId::Fit, Slot::Second, key(Key::G)).unwrap();
    b.set_extras(MouseExtras {
        reverse_wheel: true,
        ..MouseExtras::default()
    });
    assert!(!b.is_default());
    b.reset_all();
    assert_eq!(b, Bindings::simplesim());
}

#[test]
fn every_toolbar_command_has_an_action_and_names_are_unique() {
    let all = ActionId::ordered();
    for c in crate::shortcut_box::commands() {
        if let Some(a) = c.action {
            assert!(all.contains(&ActionId::from_action(a)), "{a:?}");
        }
    }
    for p in crate::results::Plot::ALL {
        assert!(all.contains(&ActionId::Plot(p)));
    }
    for (i, a) in all.iter().enumerate() {
        assert_eq!(ActionId::from_name(a.name()), Some(*a));
        assert!(
            all[..i].iter().all(|b| b.name() != a.name() && b != a),
            "{a:?}"
        );
    }
    // Mouse first, then the most-used keys.
    assert_eq!(all[0], ActionId::Rotate);
    assert_eq!(all[3], ActionId::SelectAdd);
    assert_eq!(all[4], ActionId::Undo);
    assert!(all.iter().skip(4).all(|a| a.kind() == ActionKind::Key));
}

#[test]
fn every_key_name_round_trips() {
    for &k in Key::ALL {
        if is_fixed_key(k) {
            continue;
        }
        for combo in [
            KeyCombo::plain(k),
            KeyCombo::ctrl(k),
            KeyCombo::ctrl_shift(k),
        ] {
            assert_eq!(KeyCombo::parse(&combo.stored()), Some(combo), "{k:?}");
        }
    }
    for b in MouseButton::ALL {
        let m = MouseCombo::ctrl(b);
        assert_eq!(MouseCombo::parse(&m.stored()), Some(m));
    }
}

#[test]
fn bindings_round_trip_and_old_settings_load_with_the_defaults() {
    let mut b = Bindings::default();
    b.clear(ActionId::Tool(Action::Measure), Slot::Main);
    b.assign(ActionId::Undo, Slot::Second, ctrl(Key::M))
        .unwrap();
    b.assign(
        ActionId::ZoomDrag,
        Slot::Main,
        Combo::Mouse(MouseCombo {
            button: MouseButton::Middle,
            mods: Mods::Shift,
        }),
    )
    .unwrap();
    b.set_extras(MouseExtras {
        reverse_wheel: true,
        zoom_at_cursor: false,
        rotate_speed: 2.0,
        pan_speed: 0.5,
        zoom_speed: 1.25,
    });
    let s = UiSettings {
        bindings: b.clone(),
        ..UiSettings::default()
    };
    let text = serde_json::to_string(&s).unwrap();
    let back: UiSettings = serde_json::from_str(&text).unwrap();
    assert_eq!(back.bindings, b);

    // A 0.9.0 settings file has no bindings at all.
    let old = r#"{"dark":true,"mode":"Simple","tree_style":"Overlay","tree_open":true,
        "tree_width":260.0,"right_width":320.0,"study_height":170.0}"#;
    let s: UiSettings = serde_json::from_str(old).unwrap();
    assert!(s.bindings.is_default());
    assert!(s.dark);
}

#[test]
fn bad_stored_bindings_are_skipped_and_defaults_that_clash_are_dropped() {
    // Unknown action, unreadable key, Alt (not a binding), a fixed key, a speed out of range
    // and a changed action that took a default of another one.
    let text = r#"{"changed":{
        "no.such.action":["T",""],
        "view.fit":["Alt+F","Banana"],
        "app.save":["Enter",""],
        "app.undo":["T",""]},
        "extras":{"rotate_speed":9.0,"zoom_speed":-1.0}}"#;
    let b: Bindings = serde_json::from_str(text).unwrap();
    assert_eq!(b.label_for(ActionId::Undo).as_deref(), Some("T"));
    assert_eq!(
        b.label_for(ActionId::FoldWorkTree),
        None,
        "the default T clashed"
    );
    assert_eq!(b.label_for(ActionId::Fit), None);
    assert_eq!(b.label_for(ActionId::Save), None);
    assert_eq!(b.extras().rotate_speed, 2.0);
    assert_eq!(b.extras().zoom_speed, 0.5);
    assert_eq!(b.label_for(ActionId::Redo).as_deref(), Some("Ctrl+Y"));
}

/// One frame of `app.shortcuts` with these events.
fn frame(ctx: &egui::Context, app: &mut SimpleSimApp, events: Vec<Event>) {
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        let ctx = ui.ctx().clone();
        app.shortcuts(&ctx);
    });
    output.textures_delta.clear();
}

fn press(k: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn t_and_m_fold_the_work_tree_and_the_study_manager() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![press(Key::T, Modifiers::NONE)]);
    assert!(app.work_tree_folded);
    frame(&ctx, &mut app, vec![press(Key::M, Modifiers::NONE)]);
    assert!(app.study_manager_folded);
    frame(&ctx, &mut app, vec![press(Key::T, Modifiers::NONE)]);
    assert!(!app.work_tree_folded);
    // Shift+T is another combination: nothing happens.
    frame(&ctx, &mut app, vec![press(Key::T, Modifiers::SHIFT)]);
    assert!(!app.work_tree_folded);
    // Ctrl+M is Measure, not the study manager.
    frame(&ctx, &mut app, vec![press(Key::M, Modifiers::COMMAND)]);
    assert!(app.study_manager_folded);
    assert_eq!(app.pending_action, Some(Action::Measure));
}

#[test]
fn t_and_m_are_ignored_while_typing_in_a_text_box() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = egui::Context::default();
    let mut text = String::new();
    let mut run = |events: Vec<Event>, app: &mut SimpleSimApp| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let edit = ui.text_edit_singleline(&mut text);
            edit.request_focus();
            let ctx = ui.ctx().clone();
            app.shortcuts(&ctx);
        });
        output.textures_delta.clear();
    };
    // The first frame gives the text box the focus.
    run(vec![], &mut app);
    run(
        vec![
            press(Key::T, Modifiers::NONE),
            press(Key::M, Modifiers::NONE),
        ],
        &mut app,
    );
    assert!(!app.work_tree_folded);
    assert!(!app.study_manager_folded);
    // Ctrl+Z still undoes while typing, as it always has.
    app.doc
        .apply(simplesim_core::Command::SetProjectName {
            name: "Changed".into(),
        })
        .unwrap();
    run(vec![press(Key::Z, Modifiers::COMMAND)], &mut app);
    assert_eq!(app.doc.project().name, "Untitled");
}

#[test]
fn an_advanced_action_key_does_nothing_in_simple_mode() {
    let mut settings = UiSettings::default();
    settings
        .bindings
        .assign(ActionId::Tool(Action::AddHinge), Slot::Main, key(Key::H))
        .unwrap();
    let mut app = SimpleSimApp::with_settings(settings);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![press(Key::H, Modifiers::NONE)]);
    assert_eq!(app.pending_action, None, "Simple mode");
    app.settings.mode = UiMode::Advanced;
    frame(&ctx, &mut app, vec![press(Key::H, Modifiers::NONE)]);
    assert_eq!(app.pending_action, Some(Action::AddHinge));
}

#[test]
fn a_rebound_key_moves_the_action() {
    let mut settings = UiSettings::default();
    settings.bindings.clear(ActionId::ViewCube, Slot::Main);
    settings
        .bindings
        .assign(ActionId::ViewCube, Slot::Main, key(Key::Q))
        .unwrap();
    let mut app = SimpleSimApp::with_settings(settings);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![press(Key::Space, Modifiers::NONE)]);
    assert!(!app.view_cube.is_open(), "Space is free now");
    frame(&ctx, &mut app, vec![press(Key::Q, Modifiers::NONE)]);
    assert!(app.view_cube.is_open());
}

#[test]
fn the_view_keys_turn_the_view() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.start.open = false;
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, vec![press(Key::Num5, Modifiers::COMMAND)]);
    let mut top = Camera::default();
    top.set_view(StandardView::Top);
    assert!((app.view.camera.back() - top.back()).length() < 1e-5);
}

fn controls(extras: MouseExtras) -> CameraControls {
    let mut b = Bindings::default();
    b.set_extras(extras);
    b.camera_controls()
}

#[test]
fn reverse_wheel_and_speed_factors_change_the_camera_moves() {
    let normal = controls(MouseExtras::default());
    // The factor SimpleSim always used: exp(-scroll * 0.0015).
    assert!((normal.wheel_zoom_factor(100.0) - (-0.15_f32).exp()).abs() < 1e-6);
    assert!(normal.wheel_zoom_factor(100.0) < 1.0, "wheel away zooms in");
    let reversed = controls(MouseExtras {
        reverse_wheel: true,
        ..MouseExtras::default()
    });
    assert!(
        reversed.wheel_zoom_factor(100.0) > 1.0,
        "reversed zooms out"
    );
    assert!(
        (reversed.wheel_zoom_factor(100.0) * normal.wheel_zoom_factor(100.0) - 1.0).abs() < 1e-6
    );

    let fast = controls(MouseExtras {
        rotate_speed: 2.0,
        pan_speed: 0.5,
        zoom_speed: 2.0,
        ..MouseExtras::default()
    });
    let d = Vec2::new(10.0, -4.0);
    assert_eq!(normal.rotate_delta(d), d);
    assert_eq!(fast.rotate_delta(d), d * 2.0);
    assert_eq!(fast.pan_delta(d), d * 0.5);
    let z1 = normal.wheel_zoom_factor(100.0).ln();
    let z2 = fast.wheel_zoom_factor(100.0).ln();
    assert!((z2 - 2.0 * z1).abs() < 1e-6);
    assert!((fast.pinch_zoom_factor(1.1) - normal.pinch_zoom_factor(1.1).powi(2)).abs() < 1e-6);

    // On the camera: twice the speed turns twice as far.
    let mut a = Camera::default();
    let mut b = Camera::default();
    a.orbit(normal.rotate_delta(d));
    b.orbit(fast.rotate_delta(d * 0.5));
    assert!((a.back() - b.back()).length() < 1e-5);
}

#[test]
fn zoom_at_cursor_off_zooms_about_the_middle() {
    let at_cursor = controls(MouseExtras::default());
    let middle = controls(MouseExtras {
        zoom_at_cursor: false,
        ..MouseExtras::default()
    });
    let cursor = Vec2::new(0.6, -0.3);
    assert_eq!(at_cursor.zoom_anchor(cursor), cursor);
    assert_eq!(middle.zoom_anchor(cursor), Vec2::ZERO);

    let mut cam = Camera::default();
    cam.fit(glam::Vec3::ZERO, 10.0, 1.0);
    let before = cam.target;
    cam.zoom(0.5, middle.zoom_anchor(cursor), 1.0);
    assert!(
        (cam.target - before).length() < 1e-5,
        "the middle stays put"
    );
    let mut cam2 = Camera::default();
    cam2.fit(glam::Vec3::ZERO, 10.0, 1.0);
    cam2.zoom(0.5, at_cursor.zoom_anchor(cursor), 1.0);
    assert!((cam2.target - before).length() > 1e-3, "towards the cursor");
}

#[test]
fn drags_follow_the_table_exactly() {
    let c = CameraControls::default();
    let none = Modifiers::NONE;
    assert_eq!(
        c.drag_action(MouseButton::Right, none),
        Some(DragAction::Rotate)
    );
    assert_eq!(
        c.drag_action(MouseButton::Middle, none),
        Some(DragAction::Rotate)
    );
    assert_eq!(
        c.drag_action(MouseButton::Middle, Modifiers::COMMAND),
        Some(DragAction::Pan)
    );
    assert_eq!(c.drag_action(MouseButton::Left, none), None);
    assert!(c.adds_to_selection(Modifiers::COMMAND));
    assert!(c.adds_to_selection(Modifiers::CTRL));
    assert!(!c.adds_to_selection(none));
}

#[test]
fn tooltips_name_the_current_key() {
    use crate::ui_help::with_current_key;
    assert_eq!(
        with_current_key(
            "Undo the last change (Ctrl+Z).",
            Some("Ctrl+Z"),
            Some("Ctrl+U")
        ),
        "Undo the last change (Ctrl+U)."
    );
    assert_eq!(
        with_current_key("Undo the last change (Ctrl+Z).", Some("Ctrl+Z"), None),
        "Undo the last change."
    );
    assert_eq!(
        with_current_key("Open the Measure tool.", None, Some("Ctrl+M")),
        "Open the Measure tool (Ctrl+M)."
    );
    assert_eq!(
        with_current_key("Run the active study (F5).", Some("F5"), Some("F5")),
        "Run the active study (F5)."
    );
    assert_eq!(with_current_key("Hinge", None, None), "Hinge");
    assert_eq!(
        crate::ui_help::key_action(crate::ui_help::ids::QA_UNDO),
        Some(ActionId::Undo)
    );
    assert_eq!(
        crate::ui_help::key_action("action.measure"),
        Some(ActionId::Tool(Action::Measure))
    );
}
