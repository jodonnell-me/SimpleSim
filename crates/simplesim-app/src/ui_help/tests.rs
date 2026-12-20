//! Tests of the tooltip table, the anchors and F1.
#![allow(clippy::unwrap_used)]

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

use super::*;
use crate::app::SimpleSimApp;
use crate::layout::toolbar::{self, Entry};
use crate::settings::{UiMode, UiSettings};

/// Every action of the toolbar (buttons and menu items), and every toolbar menu label.
fn toolbar_actions() -> Vec<Action> {
    let mut out = Vec::new();
    for group in toolbar::groups() {
        for row in group.rows {
            for entry in row {
                match entry {
                    Entry::Button(b) => out.extend(b.action),
                    Entry::Menu { items, .. } => out.extend(items.iter().filter_map(|i| i.action)),
                }
            }
        }
    }
    out
}

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 900.0))
}

/// Runs one frame of `body` with the pointer at `pointer` and the extra `events`.
fn frame(
    ctx: &Context,
    pointer: Option<Pos2>,
    events: Vec<Event>,
    mut body: impl FnMut(&mut egui::Ui),
) {
    let mut all = events;
    if let Some(p) = pointer {
        all.insert(0, Event::PointerMoved(p));
    }
    let input = RawInput {
        screen_rect: Some(screen()),
        events: all,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| body(ui));
    out.textures_delta.clear();
}

#[test]
fn every_id_has_a_tooltip_and_every_help_page_exists() {
    assert!(TABLE.len() > 100);
    assert!(more::TABLE.len() > 40);
    for entry in all() {
        assert!(!entry.id.is_empty());
        assert!(
            !entry.tooltip.trim().is_empty(),
            "{} has no tooltip",
            entry.id
        );
        assert!(!entry.tooltip.contains(LEARN_MORE), "{}", entry.id);
        assert!(entry.tooltip.len() <= 130, "{} is too long", entry.id);
        if let Some(page) = entry.help_page {
            assert!(
                crate::help::page_exists(page),
                "{}: no page {page}",
                entry.id
            );
        }
    }
    let mut ids: Vec<&str> = all().map(|e| e.id).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), before, "an id is in the table twice");
}

#[test]
fn every_toolbar_action_has_a_table_entry() {
    let actions = toolbar_actions();
    assert!(actions.len() > 40);
    for action in actions {
        let id = action_id(action);
        assert!(info(id).is_some(), "{action:?} ({id}) has no tooltip");
    }
    // Run, Stop and the other actions that are not in the toolbar menus too.
    for action in [
        Action::Run,
        Action::Stop,
        Action::RunAllStale,
        Action::ToggleSection,
        Action::Compare,
    ] {
        assert!(info(action_id(action)).is_some(), "{action:?}");
    }
}

#[test]
fn every_toolbar_menu_and_every_plot_has_its_own_entry() {
    for group in toolbar::groups() {
        for row in group.rows {
            for entry in row {
                if let Entry::Menu { label, .. } = entry {
                    let id = toolbar::menu_id(label).unwrap_or_else(|| panic!("{label}"));
                    assert!(info(id).is_some(), "{label}");
                }
            }
        }
    }
    let mut seen = Vec::new();
    for plot in Plot::ALL {
        let id = plot_id(plot);
        assert!(info(id).is_some(), "{plot:?}");
        assert_eq!(action_id(Action::Plot2d(plot)), id);
        assert!(!seen.contains(&id), "{id} is used by two plots");
        seen.push(id);
    }
    // Two different commands never share an id (the anchors would clash).
    let ids: Vec<UiId> = toolbar_actions().into_iter().map(action_id).collect();
    for (i, id) in ids.iter().enumerate() {
        assert!(!ids[i + 1..].contains(id), "{id} is used twice");
    }
}

#[test]
fn tree_rows_have_ids_in_the_table() {
    for title in [
        "Part",
        "Material",
        "Fixtures",
        "External loads",
        "Mesh",
        "Results",
        "Face groups",
        "Edge groups",
        "Diagrams and probes",
        "2D shape",
    ] {
        let id = tree_row_id(title).unwrap();
        assert!(info(id).is_some(), "{title}");
    }
    assert_eq!(tree_row_id("Nothing"), None);
}

#[test]
fn a_tooltip_ends_with_learn_more_only_when_there_is_a_page() {
    let run = tooltip_text(action_id(Action::Run), None, true).unwrap();
    assert!(run.ends_with(LEARN_MORE), "{run}");
    assert!(run.starts_with("Run: solve"), "{run}");
    let undo = tooltip_text(ids::QA_UNDO, Some("Undo: Add force (Ctrl+Z)"), true).unwrap();
    assert_eq!(undo, "Undo: Add force (Ctrl+Z)");
    // A caller's own text replaces the table's, the page link stays.
    let own = tooltip_text(ids::HU_SYMBOLS, Some("Symbols: now"), true).unwrap();
    assert_eq!(own, format!("Symbols: now\n{LEARN_MORE}"));
}

#[test]
fn with_tooltips_off_there_is_no_tooltip() {
    for entry in all() {
        assert_eq!(tooltip_text(entry.id, None, false), None, "{}", entry.id);
        assert!(tooltip_text(entry.id, None, true).is_some(), "{}", entry.id);
    }
    assert_eq!(tooltip_text("not.an.id", None, true), None);
}

#[test]
fn the_tooltips_switch_is_on_by_default_and_old_settings_have_it_on() {
    assert!(UiSettings::default().show_tooltips);
    let old = r#"{"dark":false,"mode":"Simple","tree_style":"Overlay","tree_open":true,
        "tree_width":260.0,"right_width":320.0,"study_height":240.0}"#;
    let s: UiSettings = serde_json::from_str(old).unwrap();
    assert!(s.show_tooltips);
    let off = UiSettings {
        show_tooltips: false,
        ..UiSettings::default()
    };
    let back: UiSettings = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
    assert!(!back.show_tooltips);
}

/// Three frames, so the layout settles.
fn draw_toolbar(app: &mut SimpleSimApp, ctx: &Context, pointer: Option<Pos2>) {
    for _ in 0..3 {
        frame(ctx, pointer, Vec::new(), |ui| toolbar::show(app, ui));
    }
}

#[test]
fn a_frame_registers_an_anchor_for_every_toolbar_button() {
    let mut app = SimpleSimApp::with_settings(UiSettings {
        mode: UiMode::Advanced,
        ..UiSettings::default()
    });
    let ctx = Context::default();
    draw_toolbar(&mut app, &ctx, None);
    let mut ids_seen = Vec::new();
    for group in toolbar::groups() {
        for row in group.rows {
            for entry in row {
                let id = match entry {
                    Entry::Button(b) => action_id(b.action.unwrap()),
                    Entry::Menu { label, .. } => toolbar::menu_id(label).unwrap(),
                };
                let rect = anchor(&ctx, id).unwrap_or_else(|| panic!("no anchor for {id}"));
                assert!(rect.width() > 5.0 && rect.height() > 5.0, "{id}: {rect:?}");
                assert!(screen().contains_rect(rect), "{id}: {rect:?}");
                ids_seen.push(id);
            }
        }
    }
    // Run's arrow too, and an id that was never drawn has no anchor.
    assert!(anchor(&ctx, ids::RUN_MENU).is_some());
    assert!(anchor(&ctx, ids::TAB_AGENT).is_none());
    assert!(ids_seen.contains(&"action.run"));
}

#[test]
fn anchors_are_cleared_every_frame() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = Context::default();
    draw_toolbar(&mut app, &ctx, None);
    assert!(anchor(&ctx, "action.run").is_some());
    // A frame that draws no toolbar leaves no anchor behind.
    frame(&ctx, None, Vec::new(), |ui| {
        // What the window does first in every frame.
        set_tooltips(ui.ctx(), true);
        ui.label("nothing here");
    });
    assert!(anchor(&ctx, "action.run").is_none());
}

#[test]
fn f1_over_run_opens_the_run_page_and_elsewhere_getting_started() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = Context::default();
    draw_toolbar(&mut app, &ctx, None);
    let run = anchor(&ctx, "action.run").unwrap();
    draw_toolbar(&mut app, &ctx, Some(run.center()));
    assert_eq!(hovered_help_page(&ctx), Some("run"));

    let f1 = || Event::Key {
        key: egui::Key::F1,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    frame(&ctx, Some(run.center()), vec![f1()], |ui| {
        app.shortcuts(ui.ctx());
        toolbar::show(&mut app, ui);
    });
    assert!(app.help.is_open());
    assert_eq!(app.help.page(), "run");

    // The pointer over empty space: Getting started.
    app.help.close();
    let empty = Pos2::new(700.0, 700.0);
    draw_toolbar(&mut app, &ctx, Some(empty));
    frame(&ctx, Some(empty), vec![f1()], |ui| {
        app.shortcuts(ui.ctx());
        toolbar::show(&mut app, ui);
    });
    assert!(app.help.is_open());
    assert_eq!(app.help.page(), "getting-started");
}

#[test]
fn f1_still_works_with_tooltips_off() {
    let mut app = SimpleSimApp::with_settings(UiSettings {
        show_tooltips: false,
        ..UiSettings::default()
    });
    let ctx = Context::default();
    set_tooltips(&ctx, false);
    draw_toolbar(&mut app, &ctx, None);
    let mesh = anchor(&ctx, "action.mesh").unwrap();
    draw_toolbar(&mut app, &ctx, Some(mesh.center()));
    assert_eq!(hovered_help_page(&ctx), Some("mesh"));
}

/// A frame with the pointer resting on a button shows a tooltip when they are on and not
/// when they are off.
#[test]
fn the_tooltip_layer_is_used_only_when_tooltips_are_on() {
    let mut shown = Vec::new();
    for on in [true, false] {
        let mut app = SimpleSimApp::with_settings(UiSettings {
            show_tooltips: on,
            ..UiSettings::default()
        });
        let ctx = Context::default();
        set_tooltips(&ctx, on);
        ctx.all_styles_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        draw_toolbar(&mut app, &ctx, None);
        let mesh = anchor(&ctx, "action.mesh").unwrap();
        // Rest the pointer for a while: tooltips wait a moment.
        for i in 0..12 {
            let input = RawInput {
                screen_rect: Some(screen()),
                time: Some(1.0 + f64::from(i) * 0.2),
                events: vec![Event::PointerMoved(mesh.center())],
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| toolbar::show(&mut app, ui));
            out.textures_delta.clear();
        }
        shown.push(ctx.memory(|m| {
            m.areas()
                .visible_layer_ids()
                .iter()
                .any(|l| l.order == egui::Order::Tooltip)
        }));
    }
    assert_eq!(shown, [true, false]);
}

#[test]
fn the_quick_access_row_and_the_panels_register_their_anchors() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = Context::default();
    for _ in 0..3 {
        frame(&ctx, None, Vec::new(), |ui| {
            crate::layout::quick_access::show(&mut app, ui);
        });
    }
    for id in [
        ids::QA_HOME,
        ids::QA_NEW,
        ids::QA_OPEN,
        ids::QA_SAVE,
        ids::QA_EXPORT,
        ids::QA_REPORT,
        ids::QA_UNDO,
        ids::QA_REDO,
        ids::QA_SETTINGS,
        ids::QA_HELP,
        ids::QA_SEARCH,
        ids::QA_DARK,
        ids::QA_SIMPLE,
        ids::QA_ADVANCED,
    ] {
        assert!(anchor(&ctx, id).is_some(), "{id}");
    }

    for _ in 0..3 {
        frame(&ctx, None, Vec::new(), |ui| {
            crate::layout::right_panel::show(&mut app, ui);
        });
    }
    for tab in crate::app::RightTab::ALL {
        let id = crate::layout::right_panel::tab_id(tab);
        assert!(anchor(&ctx, id).is_some(), "{id}");
    }

    app.right_tab = crate::app::RightTab::Agent;
    for _ in 0..3 {
        frame(&ctx, None, Vec::new(), |ui| {
            crate::layout::right_panel::show(&mut app, ui);
        });
    }
    assert!(anchor(&ctx, ids::AGENT_STATUS).is_some());

    for _ in 0..3 {
        frame(&ctx, None, Vec::new(), |ui| {
            crate::layout::study_manager::show(&mut app, ui);
        });
    }
    assert!(anchor(&ctx, ids::STUDY_MANAGER).is_some());
}

#[test]
fn the_work_tree_rows_and_the_heads_up_buttons_register_their_anchors() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = Context::default();
    for _ in 0..3 {
        frame(&ctx, None, Vec::new(), |ui| {
            crate::layout::work_tree::overlay(&mut app, ui.ctx(), egui::pos2(10.0, 10.0));
        });
    }
    for id in [
        ids::TREE_PART,
        ids::TREE_MATERIAL,
        ids::TREE_FIXTURES,
        ids::TREE_LOADS,
        ids::TREE_MESH,
        ids::TREE_RESULTS,
    ] {
        assert!(anchor(&ctx, id).is_some(), "{id}");
    }
    for _ in 0..3 {
        frame(&ctx, None, Vec::new(), |ui| {
            crate::layout::viewport::show(&mut app, ui);
        });
    }
    for id in [
        ids::HU_SYMBOLS,
        ids::HU_DEFORMED,
        ids::HU_ANIMATE,
        ids::HU_FIT,
        ids::HU_MAXMIN,
        ids::HU_ISO,
        ids::HU_ISOMETRIC,
        ids::HU_SCALE,
        ids::HU_SECTION,
        ids::HU_STYLE,
        ids::HU_VIEW_CUBE,
        ids::HU_TRANSPARENCY,
    ] {
        assert!(anchor(&ctx, id).is_some(), "{id}");
    }
}

#[test]
fn the_gear_opens_the_settings_window_with_the_tooltips_switch() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = Context::default();
    let run_frame = |app: &mut SimpleSimApp, pointer: Option<Pos2>, events: Vec<Event>| {
        frame(&ctx, pointer, events, |ui| {
            crate::layout::quick_access::show(app, ui);
            crate::layout::settings_window::show(app, ui.ctx());
        });
    };
    for _ in 0..3 {
        run_frame(&mut app, None, Vec::new());
    }
    assert!(!app.settings_open);
    let gear = anchor(&ctx, ids::QA_SETTINGS).unwrap().center();
    run_frame(&mut app, Some(gear), Vec::new());
    let click = |pressed| Event::PointerButton {
        pos: gear,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    run_frame(&mut app, Some(gear), vec![click(true)]);
    run_frame(&mut app, Some(gear), vec![click(false)]);
    assert!(app.settings_open);
    // The window is drawn and its switch changes the setting.
    run_frame(&mut app, Some(gear), Vec::new());
    assert!(app.settings.show_tooltips);
    app.settings.show_tooltips = false;
    run_frame(&mut app, None, Vec::new());
    assert!(!app.settings.show_tooltips);
}
