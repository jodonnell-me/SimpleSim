//! Tests of the Agent tab (issue #192): the pure text, and the click handlers on a window
//! without a display.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use simplesim_core::{
    Command, Dimension, Face, FaceId, FaceKind, FixtureKind, LogKind, PartId, Project, Session,
    StepFile, StudyId, SuggestedChange, SuggestionId, Target, Vec3,
};

use super::*;
use crate::agent::ClientInfo;
use crate::agent::status::{AgentStatus, TOAST_SECONDS, toast_expired, toast_text};
use crate::app::{RightTab, SimpleSimApp};
use crate::document::Document;
use crate::settings::UiSettings;

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(id as f64, 0.0, 0.0),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane-{id}"),
    }
}

fn app() -> (SimpleSimApp, StudyId) {
    let mut s = Session::new(Project::new("Test"));
    s.apply(Command::AddPart {
        name: "Bracket part".into(),
        step: StepFile::new("bracket.step", b"STEP DATA".to_vec()),
        faces: vec![face(1), face(2), face(3)],
        edges: Vec::new(),
    })
    .unwrap();
    s.apply(Command::NewStudy {
        name: "Bracket".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    })
    .unwrap();
    let study = s.project().studies[0].id;
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.doc = Document::from_recovered(s.project().clone());
    (app, study)
}

fn fixture(study: StudyId, name: &str, f: u32) -> Command {
    Command::AddFixture {
        study,
        name: name.into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(f)],
        },
        kind: FixtureKind::Fixed,
    }
}

fn suggest(app: &mut SimpleSimApp, name: &str, f: u32, study: StudyId) -> SuggestionId {
    let project = app.doc.project().clone();
    app.agent
        .assistant
        .propose(
            &project,
            None,
            "Because.".into(),
            SuggestedChange::Commands(vec![fixture(study, name, f)]),
            "claude-code".into(),
        )
        .unwrap()
}

fn ctx() -> egui::Context {
    egui::Context::default()
}

fn fixture_count(app: &SimpleSimApp) -> usize {
    app.doc
        .project()
        .fixture_cells
        .iter()
        .map(|c| c.fixtures.len())
        .sum()
}

#[test]
fn connect_lines_escape_backslashes_and_keep_spaces() {
    let exe = r"C:\Program Files\SimpleSim\simplesim-bridge.exe";
    let (desktop, code) = connect_lines_for(exe);
    assert_eq!(
        code,
        r#"claude mcp add simplesim -- "C:\Program Files\SimpleSim\simplesim-bridge.exe""#
    );
    // The block is pretty-printed, valid JSON, and gives the path back.
    assert!(desktop.lines().count() > 1);
    assert!(desktop.contains(r#""command": "C:\\Program Files\\SimpleSim\\simplesim-bridge.exe""#));
    let v: serde_json::Value = serde_json::from_str(&desktop).unwrap();
    assert_eq!(v["mcpServers"]["simplesim"]["command"], exe);
}

#[test]
fn connect_lines_use_the_bridge_next_to_the_program() {
    let exe = Path::new("/opt/my apps/SimpleSim/simplesim");
    let path = bridge_path(exe);
    assert!(path.ends_with(bridge_name()), "{path}");
    assert!(path.contains("my apps"), "{path}");
    assert!(!path.contains("simplesim/simplesim"), "{path}");
    let (desktop, code) = connect_lines(exe);
    let v: serde_json::Value = serde_json::from_str(&desktop).unwrap();
    assert_eq!(v["mcpServers"]["simplesim"]["command"], path.as_str());
    assert!(code.starts_with("claude mcp add simplesim -- \"") && code.ends_with('"'));
}

#[test]
fn badge_text_counts_and_caps() {
    assert_eq!(badge_text(0), "");
    assert_eq!(badge_text(3), "3");
    assert_eq!(badge_text(9), "9");
    assert_eq!(badge_text(10), "9+");
}

#[test]
fn log_lines_say_what_happened() {
    let (mut app, study) = app();
    let a = suggest(&mut app, "Base", 1, study);
    let b = suggest(&mut app, "Top", 2, study);
    app.apply_suggestion(a).unwrap();
    app.reject_suggestion(b);
    let log = app.agent.assistant.log();
    assert_eq!(
        log_line(&log[0]),
        "Applied: Add fixture 'Base': fixed, on 1 face"
    );
    assert_eq!(
        log_line(&log[1]),
        "Rejected: Add fixture 'Top': fixed, on 1 face"
    );
    let mut entry = log[0].clone();
    entry.summary = "Run study 'Bracket'".into();
    entry.kind = LogKind::RunStarted;
    assert_eq!(log_line(&entry), "Run started: Run study 'Bracket'");
    entry.kind = LogKind::Failed("Face 9 does not exist.".into());
    assert_eq!(
        log_line(&entry),
        "Could not apply: Run study 'Bracket' (Face 9 does not exist)"
    );
    entry.kind = LogKind::Withdrawn;
    assert_eq!(log_line(&entry), "Withdrawn by Claude: Run study 'Bracket'");
    entry.kind = LogKind::Dropped("another project was opened".into());
    assert_eq!(
        log_line(&entry),
        "Dropped: Run study 'Bracket' (another project was opened)"
    );
}

#[test]
fn question_line_shows_read_state_and_age() {
    let now = SystemTime::now();
    let then = now - Duration::from_secs(150);
    assert_eq!(
        question_line(then, true, now),
        "asked 2 min ago · Claude has read it"
    );
    assert_eq!(
        question_line(now, false, now),
        "asked just now · not read yet"
    );
}

#[test]
fn status_follows_the_connected_clients() {
    let (mut app, _) = app();
    assert_eq!(app.agent.status(), AgentStatus::NotConnected);
    assert_eq!(app.agent.status().text(), "No AI connected");
    let client = |n: &str| ClientInfo {
        name: n.into(),
        connected_at: SystemTime::now(),
    };
    app.agent.clients = vec![client("claude-ai")];
    assert_eq!(app.agent.status().text(), "Claude connected");
    assert!(app.agent.status().is_connected());
    app.agent.clients.push(client("claude-code"));
    assert_eq!(app.agent.status().text(), "Claude connected (2)");
    app.agent.clients.clear();
    app.agent.connection = crate::agent::server::Connection::OtherWindow;
    assert_eq!(
        app.agent.status().text(),
        "Another SimpleSim window is connected to the AI"
    );
    assert!(!app.agent.status().is_connected());
    app.agent.connection =
        crate::agent::server::Connection::Failed("The AI connection could not start: x".into());
    assert_eq!(
        app.agent.status().text(),
        "The AI connection could not start: x"
    );
    assert!(!app.agent.status().is_connected());
}

#[test]
fn apply_one_leaves_the_other_pending() {
    let (mut app, study) = app();
    let a = suggest(&mut app, "Base", 1, study);
    let b = suggest(&mut app, "Top", 2, study);
    let steps = app.doc.session().undo_len();
    perform(&mut app, &ctx(), TabAction::Apply(a));
    assert_eq!(fixture_count(&app), 1);
    assert_eq!(app.doc.session().undo_len(), steps + 1);
    assert_eq!(
        app.agent
            .assistant
            .pending()
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        vec![b]
    );
}

#[test]
fn reject_removes_without_changing_the_project() {
    let (mut app, study) = app();
    let a = suggest(&mut app, "Base", 1, study);
    let _b = suggest(&mut app, "Top", 2, study);
    let before = app.doc.project().clone();
    perform(&mut app, &ctx(), TabAction::Reject(a));
    assert_eq!(app.doc.project(), &before);
    assert_eq!(app.agent.assistant.pending().len(), 1);
    assert_eq!(app.agent.assistant.log()[0].kind, LogKind::Rejected);
}

#[test]
fn apply_all_makes_one_undo_step_each() {
    let (mut app, study) = app();
    let steps = app.doc.session().undo_len();
    suggest(&mut app, "Base", 1, study);
    suggest(&mut app, "Top", 2, study);
    perform(&mut app, &ctx(), TabAction::ApplyAll);
    assert_eq!(fixture_count(&app), 2);
    assert_eq!(app.doc.session().undo_len(), steps + 2);
    assert!(app.agent.assistant.pending().is_empty());
    app.undo();
    assert_eq!(fixture_count(&app), 1);
}

#[test]
fn log_undo_works_only_for_the_newest_step() {
    let (mut app, study) = app();
    let a = suggest(&mut app, "Base", 1, study);
    let b = suggest(&mut app, "Top", 2, study);
    perform(&mut app, &ctx(), TabAction::Apply(a));
    perform(&mut app, &ctx(), TabAction::Apply(b));
    let log = app.agent.assistant.log().to_vec();
    let session = app.doc.session();
    assert!(!simplesim_core::Assistant::can_undo(&log[0], session));
    assert!(simplesim_core::Assistant::can_undo(&log[1], session));
    // The older entry's Undo does nothing.
    perform(&mut app, &ctx(), TabAction::UndoEntry(0));
    assert_eq!(fixture_count(&app), 2);
    // The newest undoes exactly its change; then the older one becomes possible.
    perform(&mut app, &ctx(), TabAction::UndoEntry(1));
    assert_eq!(fixture_count(&app), 1);
    assert!(simplesim_core::Assistant::can_undo(
        &app.agent.assistant.log()[0],
        app.doc.session()
    ));
    perform(&mut app, &ctx(), TabAction::UndoEntry(0));
    assert_eq!(fixture_count(&app), 0);
}

#[test]
fn select_and_first_suggestion_selected_automatically() {
    let (mut app, study) = app();
    let a = suggest(&mut app, "Base", 1, study);
    let b = suggest(&mut app, "Top", 2, study);
    assert_eq!(app.agent.selected, None);
    app.agent_frame(&ctx());
    assert_eq!(app.agent.selected, Some(a));
    perform(&mut app, &ctx(), TabAction::Select(b));
    app.agent_frame(&ctx());
    assert_eq!(app.agent.selected, Some(b), "a chosen card stays chosen");
    perform(&mut app, &ctx(), TabAction::Reject(b));
    app.agent_frame(&ctx());
    assert_eq!(app.agent.selected, Some(a));
}

#[test]
fn remove_deletes_a_question() {
    let (mut app, _) = app();
    let q = app.agent.assistant.ask(
        "Fixture 'Base'".into(),
        "details".into(),
        serde_json::Value::Null,
    );
    perform(&mut app, &ctx(), TabAction::RemoveQuestion(q));
    assert!(app.agent.assistant.questions().is_empty());
}

#[test]
fn copy_puts_the_text_on_the_clipboard_and_says_copied() {
    let (mut app, _) = app();
    let c = ctx();
    let mut out = c.run_ui(egui::RawInput::default(), |_| {
        perform(&mut app, &c, TabAction::Copy("claude mcp add x".into()));
    });
    out.textures_delta.clear();
    assert_eq!(app.status_note, "Copied");
    assert!(
        out.platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "claude mcp add x"))
    );
}

#[test]
fn opening_the_tab_clears_the_badge() {
    let (mut app, study) = app();
    suggest(&mut app, "Base", 1, study);
    suggest(&mut app, "Top", 2, study);
    assert_eq!(app.agent.assistant.unseen_count(), 2);
    app.right_tab = RightTab::Agent;
    app.agent_frame(&ctx());
    assert_eq!(app.agent.assistant.unseen_count(), 0);
    // Still pending: only the badge is cleared.
    assert_eq!(app.agent.assistant.pending().len(), 2);
}

#[test]
fn a_new_suggestion_raises_a_toast_but_keeps_the_tab() {
    let (mut app, study) = app();
    app.right_tab = RightTab::Results;
    app.agent_frame(&ctx());
    assert!(app.agent.toast.is_none());
    suggest(&mut app, "Base", 1, study);
    app.agent_frame(&ctx());
    assert_eq!(
        app.agent.toast.as_ref().unwrap().text,
        "Claude suggests 1 change"
    );
    assert_eq!(app.right_tab, RightTab::Results, "nothing pops open");
    suggest(&mut app, "Top", 2, study);
    app.agent_frame(&ctx());
    assert_eq!(
        app.agent.toast.as_ref().unwrap().text,
        "Claude suggests 2 changes"
    );
    assert_eq!(app.right_tab, RightTab::Results);
}

#[test]
fn the_toast_goes_after_six_seconds_and_with_the_tab_open() {
    let (mut app, study) = app();
    suggest(&mut app, "Base", 1, study);
    let t0 = Instant::now();
    assert!(app.agent.note_arrivals(false, t0));
    assert!(
        app.agent
            .note_arrivals(false, t0 + Duration::from_secs(TOAST_SECONDS - 1))
    );
    assert!(
        !app.agent
            .note_arrivals(false, t0 + Duration::from_secs(TOAST_SECONDS))
    );
    // The same suggestion does not raise it again.
    assert!(
        !app.agent
            .note_arrivals(false, t0 + Duration::from_secs(TOAST_SECONDS + 1))
    );
    assert!(toast_expired(t0, t0 + Duration::from_secs(6)));
    assert!(!toast_expired(t0, t0 + Duration::from_secs(5)));
    assert_eq!(toast_text(3), "Claude suggests 3 changes");
    // Opening the tab removes a toast that is up.
    suggest(&mut app, "Top", 2, study);
    assert!(app.agent.note_arrivals(false, t0));
    assert!(!app.agent.note_arrivals(true, t0));
    assert!(app.agent.toast.is_none());
}

#[test]
fn the_tab_draws_in_every_state_and_tab_bar_shows_the_badge() {
    let (mut app, study) = app();
    let c = ctx();
    crate::layout::square_corners(&c);
    let frame = |app: &mut SimpleSimApp| {
        let mut out = c.run_ui(egui::RawInput::default(), |ui| {
            crate::layout::right_panel::show(app, ui)
        });
        out.textures_delta.clear();
        out
    };
    app.right_tab = RightTab::Agent;
    frame(&mut app); // not connected: how-to panel, empty lists
    app.agent.clients.push(ClientInfo {
        name: "claude-ai".into(),
        connected_at: SystemTime::now(),
    });
    let a = suggest(&mut app, "Base", 1, study);
    suggest(&mut app, "Top", 2, study);
    app.agent.assistant.ask(
        "Fixture 'Base'".into(),
        String::new(),
        serde_json::Value::Null,
    );
    app.agent.selected = Some(a);
    let out = frame(&mut app);
    // Painted shapes include the cards' text.
    let text: String = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::epaint::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("|");
    assert!(text.contains("Suggestions (2)"), "{text}");
    assert!(text.contains("Apply all"), "{text}");
    assert!(text.contains("Claude connected"), "{text}");
    assert!(!text.contains("How to connect"), "{text}");
    assert!(text.contains("q1  Fixture 'Base'"), "{text}");
    perform(&mut app, &c, TabAction::Apply(a));
    let out = frame(&mut app);
    let text: String = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::epaint::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("|");
    assert!(text.contains("Suggestions (1)"), "{text}");
    assert!(
        !text.contains("Apply all"),
        "one suggestion: no Apply all: {text}"
    );
    assert!(text.contains("Log (1)"), "{text}");
    assert!(
        text.contains("Applied: Add fixture 'Base': fixed, on 1 face"),
        "{text}"
    );
    // With another tab open the badge shows the unseen number on the tab bar.
    app.right_tab = RightTab::Results;
    app.agent.assistant.mark_seen();
    let quiet = frame(&mut app);
    let circles = |o: &egui::FullOutput| {
        o.shapes
            .iter()
            .filter(|s| matches!(s.shape, egui::epaint::Shape::Circle(_)))
            .count()
    };
    assert_eq!(circles(&quiet), 0, "nothing unseen: no badge");
    suggest(&mut app, "Side", 3, study);
    let badge = frame(&mut app);
    assert_eq!(circles(&badge), 1, "one unseen suggestion: a badge");
}

#[test]
fn the_arrow_in_summaries_is_drawn_with_the_icon_font() {
    assert_eq!(glyphs("500 N → 750 N"), format!("500 N {ARROW} 750 N"));
    assert_eq!(glyphs("no arrow"), "no arrow");
}

/// Clicks once at `at` with real pointer events (press in one frame, release in the next), as
/// a mouse does, while the tab is drawn.
fn click_tab(app: &mut SimpleSimApp, c: &egui::Context, at: egui::Pos2) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 900.0));
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [
        vec![egui::Event::PointerMoved(at)],
        vec![button(true)],
        vec![button(false)],
        vec![],
    ] {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut out = c.run_ui(input, |ui| super::show(app, ui));
        out.textures_delta.clear();
    }
}

#[test]
fn a_real_click_on_a_card_selects_it() {
    let (mut app, study) = app();
    let a = suggest(&mut app, "Base", 1, study);
    let b = suggest(&mut app, "Top", 2, study);
    let c = egui::Context::default();
    app.agent_frame(&c);
    assert_eq!(app.agent.selected, Some(a));
    // Click down the middle of the tab (away from Apply / Reject on the left and Apply all on
    // the right)
    // until a card is hit: the second card must become the chosen one.
    let mut chosen = false;
    for y in (0..900).step_by(8) {
        click_tab(&mut app, &c, egui::pos2(250.0, y as f32));
        if app.agent.selected == Some(b) {
            chosen = true;
            break;
        }
    }
    assert!(chosen, "no click on the second card chose it");
    assert_eq!(
        app.agent.assistant.pending().len(),
        2,
        "a click on a card applies nothing"
    );
    assert_eq!(fixture_count(&app), 0);
}

#[test]
fn the_status_line_draws_the_arrow_with_the_icon_font() {
    let text = super::glyphs("Rejected: Mesh: high-quality elements → draft elements");
    assert!(!text.contains('→'), "the text font has no arrow: {text}");
    assert!(text.contains(egui_phosphor::regular::ARROW_RIGHT));
}
