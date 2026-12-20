//! Tests of the ghost preview (issue #193).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use simplesim_core::{
    Command, Dimension, ElementOrder, Face, FaceId, FaceKind, FixtureKind, ForceDirection,
    ForceDistribution, FreeParts, LoadId, LoadKind, MeshSettings, MeshSize, PartId, Project,
    Session, SolverSettings, StepFile, StudyId, SuggestedChange, Target, Vec3,
};

use super::*;
use crate::settings::UiSettings;

fn face(id: u32, centroid: Vec3, normal: Vec3) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid,
        normal: Some(normal),
        axis: None,
        radius: None,
        fingerprint: format!("plane {id}"),
    }
}

fn target(f: u32) -> Target {
    Target::Faces {
        part: PartId(1),
        faces: vec![FaceId(f)],
    }
}

fn force(n: f64) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(0.0, 0.0, -n),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

/// A session with a box part (faces 1, 2, 6), the study "S" with a load "Push" of 500 N
/// and a fixture "Base".
fn session() -> (Session, StudyId, LoadId) {
    let faces = vec![
        face(1, Vec3::new(0.0, 10.0, 15.0), Vec3::new(-1.0, 0.0, 0.0)),
        face(2, Vec3::new(10.0, 10.0, 15.0), Vec3::new(1.0, 0.0, 0.0)),
        face(6, Vec3::new(5.0, 10.0, 30.0), Vec3::new(0.0, 0.0, 1.0)),
    ];
    let mut s = Session::new(Project::new("t"));
    s.apply(Command::AddPart {
        name: "Box".into(),
        step: StepFile::new("box.step", b"x".to_vec()),
        faces,
        edges: Vec::new(),
    })
    .unwrap();
    s.apply(Command::NewStudy {
        name: "S".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    })
    .unwrap();
    let study = s.project().studies[0].id;
    s.apply(Command::AddFixture {
        study,
        name: "Base".into(),
        target: target(1),
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    let load = s
        .apply(Command::AddLoad {
            study,
            name: "Push".into(),
            target: target(6),
            kind: force(500.0),
        })
        .unwrap();
    (s, study, LoadId(load.created[0]))
}

fn after(s: &Session, commands: Vec<Command>) -> Project {
    let mut copy = Session::new(s.project().clone());
    for c in commands {
        copy.apply(c).unwrap();
    }
    copy.project().clone()
}

#[test]
fn a_project_compared_with_itself_has_an_empty_diff() {
    let (s, study, _) = session();
    assert!(ghost_diff(s.project(), s.project(), study).is_empty());
}

#[test]
fn an_added_fixture_is_listed_and_nothing_else() {
    let (s, study, _) = session();
    let p = after(
        &s,
        vec![Command::AddFixture {
            study,
            name: "Side".into(),
            target: target(2),
            kind: FixtureKind::Roller,
        }],
    );
    let d = ghost_diff(s.project(), &p, study);
    assert_eq!(d.added_fixtures.len(), 1);
    assert!(d.changed_fixtures.is_empty() && d.removed_fixtures.is_empty());
    assert!(d.added_loads.is_empty() && d.changed_loads.is_empty() && d.lines.is_empty());
}

#[test]
fn a_changed_force_gives_old_and_new_values_with_units() {
    let (s, study, load) = session();
    let p = after(
        &s,
        vec![Command::UpdateLoad {
            id: load,
            name: "Push".into(),
            target: target(6),
            kind: force(750.0),
        }],
    );
    let d = ghost_diff(s.project(), &p, study);
    assert_eq!(d.changed_loads, vec![load]);
    assert_eq!(d.load_labels, vec![(load, format!("500 N {ARROW} 750 N"))]);
    assert!(d.added_loads.is_empty() && d.removed_loads.is_empty());
}

#[test]
fn a_change_of_target_only_has_no_label() {
    let (s, study, load) = session();
    let p = after(
        &s,
        vec![Command::UpdateLoad {
            id: load,
            name: "Push".into(),
            target: target(2),
            kind: force(500.0),
        }],
    );
    let d = ghost_diff(s.project(), &p, study);
    assert_eq!(d.changed_loads, vec![load]);
    assert!(d.load_labels.is_empty());
}

#[test]
fn a_removed_load_and_a_removed_fixture_are_listed() {
    let (s, study, load) = session();
    let fixture = s.project().fixture_cells[0].fixtures[0].id;
    let p = after(
        &s,
        vec![
            Command::Delete { id: load.0 },
            Command::Delete { id: fixture.0 },
        ],
    );
    let d = ghost_diff(s.project(), &p, study);
    assert_eq!(d.removed_loads, vec![load]);
    assert_eq!(d.removed_fixtures, vec![fixture]);
    assert!(d.added_loads.is_empty() && d.added_fixtures.is_empty());
}

#[test]
fn a_material_change_has_a_text_line_and_no_symbols() {
    let (s, study, _) = session();
    let mats = simplesim_core::materials::builtin_materials();
    let (steel, alu) = (&mats[0].1, &mats[1].1);
    let with_steel = after(
        &s,
        vec![
            Command::AddMaterial {
                material: steel.clone(),
            },
            Command::AddMaterial {
                material: alu.clone(),
            },
        ],
    );
    let (a, b) = (with_steel.materials[0].id, with_steel.materials[1].id);
    let mut base = Session::new(with_steel);
    base.apply(Command::SetStudyMaterial {
        study,
        material: Some(a),
    })
    .unwrap();
    let p = after(
        &base,
        vec![Command::SetStudyMaterial {
            study,
            material: Some(b),
        }],
    );
    let d = ghost_diff(base.project(), &p, study);
    assert_eq!(
        d.lines,
        vec![format!(
            "Suggestion: material {} {ARROW} {}",
            steel.name, alu.name
        )]
    );
    assert!(d.added_fixtures.is_empty() && d.changed_loads.is_empty());
}

#[test]
fn a_mesh_change_says_what_changes() {
    let (s, study, _) = session();
    let p = after(
        &s,
        vec![Command::SetMeshSettings {
            study,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                size: MeshSize::Value { size: 2.0 },
                ..MeshSettings::default()
            },
        }],
    );
    let d = ghost_diff(s.project(), &p, study);
    assert_eq!(d.lines.len(), 1);
    assert!(
        d.lines[0].starts_with("Suggestion: mesh settings ("),
        "{:?}",
        d.lines
    );
    assert!(
        d.lines[0].contains(&format!("size automatic {ARROW} 2 mm")),
        "{:?}",
        d.lines
    );
    assert!(
        d.lines[0].contains("high-quality elements"),
        "{:?}",
        d.lines
    );
}

#[test]
fn a_solver_change_has_a_line() {
    let (s, study, _) = session();
    let p = after(
        &s,
        vec![Command::SetSolverSettings {
            study,
            settings: SolverSettings {
                free_parts: FreeParts::SoftSprings,
            },
        }],
    );
    let d = ghost_diff(s.project(), &p, study);
    assert_eq!(d.lines.len(), 1);
    assert!(d.lines[0].contains("add soft springs"), "{:?}", d.lines);
}

#[test]
fn a_run_has_a_line_with_the_last_time_when_known() {
    assert_eq!(
        run_line("Bracket", Some(Duration::from_millis(3700))),
        "Suggestion: run study 'Bracket' (about 4 s)"
    );
    assert_eq!(run_line("Bracket", None), "Suggestion: run study 'Bracket'");
}

fn display() -> PartDisplay {
    PartDisplay::new(Arc::new(crate::view3d::scene::test_data::box_display()))
}

#[test]
fn ghost_symbols_are_light_and_removed_ones_grey() {
    let (s, study, load) = session();
    let fixture = s.project().fixture_cells[0].fixtures[0].id;
    let p = after(
        &s,
        vec![
            Command::UpdateLoad {
                id: load,
                name: "Push".into(),
                target: target(6),
                kind: force(750.0),
            },
            Command::Delete { id: fixture.0 },
            Command::AddFixture {
                study,
                name: "Side".into(),
                target: target(2),
                kind: FixtureKind::Fixed,
            },
        ],
    );
    let d = ghost_diff(s.project(), &p, study);
    let disp = display();
    let syms = ghost_symbols(&d, s.project(), &p, study, PartId(1), &disp);
    // The changed load (with its label), the added fixture and the removed fixture.
    assert_eq!(syms.len(), 3, "{syms:#?}");
    assert!(syms.iter().all(|x| x.ghost.is_some()));
    assert_eq!(
        syms.iter()
            .filter(|x| x.ghost == Some(GhostKind::Removed))
            .count(),
        1
    );
    let labelled: Vec<_> = syms.iter().filter_map(|x| x.label.clone()).collect();
    assert_eq!(labelled, vec![format!("500 N {ARROW} 750 N")]);
    // Ghost triangles are clearly lighter than the real ones.
    let real = crate::view3d::symbols::symbol_vertices(
        &syms
            .iter()
            .cloned()
            .map(|mut x| {
                x.ghost = None;
                x
            })
            .collect::<Vec<_>>(),
        10.0,
    );
    let ghost = crate::view3d::symbols::symbol_vertices(&syms, 10.0);
    assert_eq!(real.len(), ghost.len());
    let lum = |v: &[crate::view3d::scene::Vertex]| {
        v.iter()
            .map(|v| v.tint[0] + v.tint[1] + v.tint[2])
            .sum::<f32>()
            / v.len() as f32
    };
    assert!(
        lum(&ghost) > lum(&real) + 0.5,
        "{} {}",
        lum(&ghost),
        lum(&real)
    );
}

fn app_with(s: &Session, study: StudyId) -> crate::app::SimpleSimApp {
    let _ = study;
    let mut app = crate::app::SimpleSimApp::with_settings(UiSettings::default());
    app.doc = crate::document::Document::from_recovered(s.project().clone());
    app
}

#[test]
fn selecting_a_suggestion_changes_neither_project_nor_view() {
    let (s, study, load) = session();
    let mut app = app_with(&s, study);
    let project = app.doc.project().clone();
    app.right_tab = RightTab::Agent;
    let id = app
        .agent
        .assistant
        .propose(
            &project,
            None,
            "Because.".into(),
            SuggestedChange::Commands(vec![Command::UpdateLoad {
                id: load,
                name: "Push".into(),
                target: target(6),
                kind: force(750.0),
            }]),
            "claude".into(),
        )
        .unwrap();
    let before = (
        format!("{:?}", app.view.camera),
        app.view.section_on,
        app.view.show_deformed,
        app.view.iso_open,
        app.doc.session().undo_len(),
    );
    app.agent.selected = Some(id);
    app.refresh_ghost();
    assert_eq!(app.doc.project(), &project);
    assert_eq!(
        before,
        (
            format!("{:?}", app.view.camera),
            app.view.section_on,
            app.view.show_deformed,
            app.view.iso_open,
            app.doc.session().undo_len(),
        )
    );
    let (preview, diff) = app.agent.ghost.diff_and_preview().unwrap();
    assert_eq!(diff.changed_loads, vec![load]);
    assert_ne!(preview, &project);
    assert!(app.agent.assistant.get(id).is_some(), "still pending");
}

#[test]
fn the_ghost_shows_only_with_the_agent_tab_open_and_a_selection() {
    let (s, study, _) = session();
    let mut app = app_with(&s, study);
    let project = app.doc.project().clone();
    let id = app
        .agent
        .assistant
        .propose(
            &project,
            None,
            "Because.".into(),
            SuggestedChange::Run { study },
            "claude".into(),
        )
        .unwrap();
    app.agent.selected = Some(id);
    app.right_tab = RightTab::Results;
    app.refresh_ghost();
    assert!(app.agent.ghost.lines().is_empty());
    app.right_tab = RightTab::Agent;
    app.refresh_ghost();
    assert_eq!(app.agent.ghost.lines(), ["Suggestion: run study 'S'"]);
    assert!(
        app.agent.ghost.diff_and_preview().is_none(),
        "a run has no 3D ghost"
    );
    app.agent.selected = None;
    app.refresh_ghost();
    assert!(app.agent.ghost.lines().is_empty());
}

#[test]
fn the_ghost_follows_the_project() {
    let (s, study, load) = session();
    let mut app = app_with(&s, study);
    app.right_tab = RightTab::Agent;
    let project = app.doc.project().clone();
    let id = app
        .agent
        .assistant
        .propose(
            &project,
            None,
            "Because.".into(),
            SuggestedChange::Commands(vec![Command::UpdateLoad {
                id: load,
                name: "Push".into(),
                target: target(6),
                kind: force(750.0),
            }]),
            "claude".into(),
        )
        .unwrap();
    app.agent.selected = Some(id);
    app.refresh_ghost();
    assert_eq!(
        app.agent
            .ghost
            .diff_and_preview()
            .unwrap()
            .1
            .load_labels
            .len(),
        1
    );
    // The user changes the same load to 750 N: the suggestion changes nothing now.
    app.doc
        .apply(Command::UpdateLoad {
            id: load,
            name: "Push".into(),
            target: target(6),
            kind: force(750.0),
        })
        .unwrap();
    app.refresh_ghost();
    assert!(app.agent.ghost.diff_and_preview().unwrap().1.is_empty());
}
