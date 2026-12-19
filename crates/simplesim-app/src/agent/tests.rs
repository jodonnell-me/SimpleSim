//! Tests of the assistant glue (issue #189): Apply / Reject / Apply all / log Undo through
//! the window's undo history, and suggested runs.
#![allow(clippy::unwrap_used)]

use simplesim_core::{
    Applied, Command, Dimension, Face, FaceId, FaceKind, FixtureKind, LogKind, PartId, Project,
    Session, StepFile, StudyId, SuggestedChange, SuggestionId, Target, Vec3,
};

use crate::app::SimpleSimApp;
use crate::document::Document;
use crate::settings::UiSettings;
use crate::testing::WaitForGmsh;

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

/// An app whose project has a part (id 1, faces 1–3) and the study "Bracket".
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

fn suggest(app: &mut SimpleSimApp, change: SuggestedChange) -> SuggestionId {
    let project = app.doc.project().clone();
    app.agent
        .assistant
        .propose(
            &project,
            None,
            "Because.".into(),
            change,
            "claude-code".into(),
        )
        .unwrap()
}

#[test]
fn apply_is_one_undo_step_that_ctrl_z_reverses() {
    let (mut app, study) = app();
    let before = app.doc.project().clone();
    let id = suggest(
        &mut app,
        SuggestedChange::Commands(vec![fixture(study, "Base", 1), fixture(study, "Top", 2)]),
    );
    // Nothing changed before Apply.
    assert_eq!(app.doc.project(), &before);
    assert!(!app.doc.can_undo());

    let applied = app.apply_suggestion(id).unwrap();
    assert!(matches!(applied, Applied::Changed { .. }));
    assert_eq!(
        app.status_note,
        "Applied: Add fixture 'Base': fixed, on 1 face; Add fixture 'Top': fixed, on 1 face"
    );
    assert_eq!(app.doc.session().undo_len(), 1);
    assert_eq!(
        app.doc.undo_description(),
        Some("Add fixture 'Base': fixed, on 1 face; Add fixture 'Top': fixed, on 1 face")
    );
    let after = app.doc.project().clone();
    assert_ne!(after, before);

    // The normal undo (Ctrl+Z) reverses the whole suggestion.
    app.undo();
    assert_eq!(app.doc.project(), &before);
    app.redo();
    assert_eq!(app.doc.project(), &after);
}

#[test]
fn reject_changes_nothing() {
    let (mut app, study) = app();
    let before = app.doc.project().clone();
    let id = suggest(
        &mut app,
        SuggestedChange::Commands(vec![fixture(study, "Base", 1)]),
    );
    app.agent.selected = Some(id);
    assert!(app.reject_suggestion(id));
    assert_eq!(app.doc.project(), &before);
    assert_eq!(app.doc.session().undo_len(), 0);
    assert_eq!(app.agent.selected, None);
    assert_eq!(app.agent.assistant.log()[0].kind, LogKind::Rejected);
    assert_eq!(
        app.status_note,
        "Rejected: Add fixture 'Base': fixed, on 1 face"
    );
    assert!(!app.reject_suggestion(id));
}

#[test]
fn a_suggested_run_starts_only_after_apply() {
    let _idle = WaitForGmsh;
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let study = app.doc.project().studies[0].id;
    let id = suggest(&mut app, SuggestedChange::Run { study });
    assert!(!app.run.is_running(), "no run before Apply");
    let before = app.doc.project().clone();
    let applied = app.apply_suggestion(id).unwrap();
    assert_eq!(applied, Applied::RunRequested { study });
    assert_eq!(app.run.running_study(), Some(study));
    assert_eq!(app.doc.project(), &before, "a run changes no setting");
    assert!(!app.doc.can_undo());
    assert_eq!(app.agent.assistant.log()[0].kind, LogKind::RunStarted);
    app.run.cancel();
}

#[test]
fn a_suggested_run_waits_while_another_run_is_going() {
    let _idle = WaitForGmsh;
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.doc
        .apply(Command::NewStudy {
            name: "Second".into(),
            dimension: Dimension::Solid3d,
            part: None,
            section: None,
        })
        .unwrap();
    let first = app.doc.project().studies[0].id;
    let second = app.doc.project().studies[1].id;
    app.doc.set_active_study(first);
    app.start_run();
    assert_eq!(app.run.running_study(), Some(first));

    let id = suggest(&mut app, SuggestedChange::Run { study: second });
    app.apply_suggestion(id).unwrap();
    // Still the first run; the second waits in the queue and is the active study.
    assert_eq!(app.run.running_study(), Some(first));
    assert!(app.auto.queue.contains(second));
    assert_eq!(app.doc.active_study().map(|s| s.id), Some(second));
    assert!(app.status_note.starts_with("Queued: Run study 'Second'"));
    assert!(app.error.is_none());
    app.run.cancel();
}

#[test]
fn a_stale_suggestion_leaves_the_project_and_reports_why() {
    let (mut app, study) = app();
    let id = suggest(
        &mut app,
        SuggestedChange::Commands(vec![fixture(study, "Base", 1)]),
    );
    app.doc
        .apply(Command::NewStudy {
            name: "Other".into(),
            dimension: Dimension::Solid3d,
            part: Some(PartId(1)),
            section: None,
        })
        .unwrap();
    app.doc.apply(Command::Delete { id: study.0 }).unwrap();
    let before = app.doc.project().clone();
    let len = app.doc.session().undo_len();
    assert!(app.apply_suggestion(id).is_err());
    assert_eq!(app.doc.project(), &before);
    assert_eq!(app.doc.session().undo_len(), len);
    assert!(app.agent.assistant.pending().is_empty());
    assert!(
        app.status_note
            .starts_with("Could not apply: Add fixture 'Base': fixed, on 1 face."),
        "{}",
        app.status_note
    );
}

#[test]
fn apply_all_makes_a_step_each_and_starts_the_run_in_turn() {
    let _idle = WaitForGmsh;
    let (mut app, study) = app();
    suggest(
        &mut app,
        SuggestedChange::Commands(vec![fixture(study, "A", 1)]),
    );
    suggest(&mut app, SuggestedChange::Run { study });
    suggest(
        &mut app,
        SuggestedChange::Commands(vec![fixture(study, "B", 2)]),
    );
    let results = app.apply_all_suggestions();
    assert_eq!(results.len(), 3);
    assert!(results.iter().all(|(_, r)| r.is_ok()));
    assert_eq!(app.doc.session().undo_len(), 2);
    assert_eq!(app.run.running_study(), Some(study));
    assert_eq!(app.status_note, "Applied 3 suggestions");
    let kinds: Vec<&str> = app
        .agent
        .assistant
        .log()
        .iter()
        .map(|e| e.outcome())
        .collect();
    assert_eq!(kinds, vec!["applied", "run_started", "applied"]);
    app.run.cancel();
}

#[test]
fn log_undo_works_only_while_the_change_is_the_newest_step() {
    let (mut app, study) = app();
    let before = app.doc.project().clone();
    let id = suggest(
        &mut app,
        SuggestedChange::Commands(vec![fixture(study, "Base", 1)]),
    );
    app.apply_suggestion(id).unwrap();
    let applied = app.doc.project().clone();

    // A later user change: the log's Undo refuses and changes nothing.
    app.doc.apply(fixture(study, "Mine", 2)).unwrap();
    let later = app.doc.project().clone();
    assert!(app.undo_log_entry(0).is_err());
    assert_eq!(app.doc.project(), &later);
    assert_eq!(app.doc.session().undo_len(), 2);

    // Once the user's change is undone, the log's Undo reverses the suggestion.
    app.undo();
    assert_eq!(app.doc.project(), &applied);
    assert_eq!(
        app.undo_log_entry(0).unwrap(),
        "Add fixture 'Base': fixed, on 1 face"
    );
    assert_eq!(app.doc.project(), &before);
    assert_eq!(
        app.status_note,
        "Undid: Add fixture 'Base': fixed, on 1 face"
    );
    // Not twice.
    assert!(app.undo_log_entry(0).is_err());
    assert_eq!(app.doc.project(), &before);
}

#[test]
fn a_new_project_drops_suggestions_and_questions() {
    let (mut app, study) = app();
    let id = suggest(
        &mut app,
        SuggestedChange::Commands(vec![fixture(study, "Base", 1)]),
    );
    app.agent.selected = Some(id);
    app.agent
        .assistant
        .ask("Fixture".into(), "details".into(), serde_json::Value::Null);
    // Saved (not modified), so New does not ask first.
    let path =
        std::env::temp_dir().join(format!("simplesim-agent-{}-new.ssim", std::process::id()));
    app.doc.save_to(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    app.request_new();
    assert!(app.agent.assistant.pending().is_empty());
    assert!(app.agent.assistant.questions().is_empty());
    assert_eq!(app.agent.selected, None);
    assert_eq!(
        app.agent.assistant.log()[0].kind,
        LogKind::Dropped("a new project was started".into())
    );
}

#[test]
fn opening_a_project_drops_suggestions() {
    let (mut app, study) = app();
    let path =
        std::env::temp_dir().join(format!("simplesim-agent-{}-open.ssim", std::process::id()));
    app.doc.save_to(&path).unwrap();
    suggest(
        &mut app,
        SuggestedChange::Commands(vec![fixture(study, "Base", 1)]),
    );
    app.open_path(&path);
    let _ = std::fs::remove_file(&path);
    assert!(app.agent.assistant.pending().is_empty());
    assert_eq!(
        app.agent.assistant.log()[0].kind,
        LogKind::Dropped("another project was opened".into())
    );
}
