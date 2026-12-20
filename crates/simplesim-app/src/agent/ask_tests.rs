//! Tests of "Ask AI about this" in the window (issue #194).
#![allow(clippy::unwrap_used)]

use simplesim_core::{
    AskSubject, Command, Dimension, Face, FaceId, FaceKind, FixtureKind, ForceDirection,
    ForceDistribution, LoadKind, PartId, Project, Session, StepFile, Target, Vec3,
};

use crate::app::SimpleSimApp;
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

/// An app with part bracket.step (faces 1-3), study "Bracket", fixture 'Base' on face 1
/// and load 'Push' (750 N in -Z) on face 2.
fn app() -> SimpleSimApp {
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
    s.apply(Command::AddFixture {
        study,
        name: "Base".into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(1)],
        },
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    s.apply(Command::AddLoad {
        study,
        name: "Push".into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(2)],
        },
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, 0.0, -750.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.doc = Document::from_recovered(s.project().clone());
    app
}

/// Runs one frame with `body` and returns the text the frame put on the clipboard.
fn frame(ctx: &egui::Context, body: impl FnOnce(&egui::Context)) -> Vec<String> {
    let mut body = Some(body);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        if let Some(body) = body.take() {
            body(ui.ctx());
        }
    });
    out.textures_delta.clear();
    out.platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

fn load_subject(app: &SimpleSimApp) -> AskSubject {
    let id = app.doc.project().load_cells[0].loads[0].id;
    AskSubject::Load(id)
}

#[test]
fn asking_adds_numbered_questions_copies_the_text_and_shows_the_toast() {
    let mut app = app();
    let ctx = egui::Context::default();
    let before = app.doc.project().clone();
    let undo_before = app.doc.session().undo_len();
    let load = load_subject(&app);

    let copied = frame(&ctx, |ctx| assert!(app.ask_ai(ctx, load.clone())));
    assert_eq!(copied.len(), 1);
    assert!(
        copied[0].starts_with(
            "Can you check load 'Push' (750 N in -Z) in my SimpleSim study 'Bracket'?"
        )
    );
    assert!(copied[0].ends_with(
        "SimpleSim is connected: read item 'q1' in Questions for the AI for the details."
    ));
    let toast = app.agent.toast.clone().unwrap();
    assert_eq!(
        toast.text.lines().next(),
        Some("Copied \u{2014} paste it into Claude")
    );
    assert_eq!(
        toast.text.lines().nth(1),
        Some("Also added to Questions for the AI")
    );

    let copied = frame(&ctx, |ctx| assert!(app.ask_ai(ctx, AskSubject::Mesh)));
    assert!(copied[0].contains("read item 'q2'"));
    let q: Vec<String> = app
        .agent
        .assistant
        .questions()
        .iter()
        .map(|q| q.id.to_string())
        .collect();
    assert_eq!(q, ["q1", "q2"]);
    assert!(app.agent.assistant.questions()[0].title.contains("Push"));
    assert_eq!(
        app.agent.assistant.questions()[0].data["subject"]["kind"],
        "load"
    );

    // Asking is not an edit: same project, same undo history.
    assert_eq!(app.doc.project(), &before);
    assert_eq!(app.doc.session().undo_len(), undo_before);
}

#[test]
fn without_a_study_or_an_item_nothing_happens() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = egui::Context::default();
    let copied = frame(&ctx, |ctx| assert!(!app.ask_ai(ctx, AskSubject::Part)));
    assert!(copied.is_empty());
    assert!(app.agent.toast.is_none());
    assert!(app.agent.assistant.questions().is_empty());
    assert!(!app.can_ask_ai(&AskSubject::Mesh));

    // With a study, an item that does not exist still asks nothing.
    let mut app = self::app();
    let copied = frame(&ctx, |ctx| {
        assert!(!app.ask_ai(ctx, AskSubject::Load(simplesim_core::LoadId(9999))));
    });
    assert!(copied.is_empty());
    assert!(app.agent.assistant.questions().is_empty());
    assert!(app.can_ask_ai(&AskSubject::Fixtures));
}

#[test]
fn the_face_menu_offers_the_fixtures_and_loads_on_that_face() {
    let app = app();
    let on = |f: u32| -> Vec<String> {
        app.face_ask_choices(FaceId(f))
            .into_iter()
            .map(|(label, _)| label)
            .collect()
    };
    assert_eq!(on(1), ["Fixture 'Base'"]);
    assert_eq!(on(2), ["Load 'Push'"]);
    assert!(on(3).is_empty());
}

#[test]
fn the_toast_shows_and_goes_away() {
    let mut app = app();
    let ctx = egui::Context::default();
    frame(&ctx, |ctx| {
        app.ask_ai(ctx, AskSubject::Part);
    });
    let now = std::time::Instant::now();
    assert!(app.agent.note_arrivals(false, now), "a new toast stays");
    let later = now + std::time::Duration::from_secs(60);
    assert!(
        !app.agent.note_arrivals(false, later),
        "an old toast is dropped"
    );
    assert!(app.agent.toast.is_none());
}

#[test]
fn the_copied_toast_also_shows_with_the_agent_tab_open() {
    let mut app = app();
    let ctx = egui::Context::default();
    frame(&ctx, |ctx| {
        app.ask_ai(ctx, AskSubject::Part);
    });
    let now = std::time::Instant::now();
    assert!(
        app.agent.note_arrivals(true, now),
        "the Copied note stays while the Agent tab is open"
    );
    assert!(
        app.agent
            .toast
            .as_ref()
            .is_some_and(|t| t.text.starts_with(crate::agent::ask::TOAST_TITLE))
    );
    let later = now + std::time::Duration::from_secs(60);
    assert!(!app.agent.note_arrivals(true, later), "and still goes away");
}
