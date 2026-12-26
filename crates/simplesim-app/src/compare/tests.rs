//! Compare at the app level: ticks, the shared scale reaching every pane, the plot list,
//! the probe across panes and the toolbar switch.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use simplesim_core::run::{FeMesh, RunResults, study_inputs_hash};
use simplesim_core::{Command, Dimension, Project, StudyId};

use super::*;
use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::settings::UiSettings;
use crate::view3d::scene::test_data::two_tets;
use crate::view3d::surface2d::tests::two_tris;

/// An app with `n` studies (the first one is the new project's own).
fn app_with_studies(n: usize) -> (SimpleSimApp, Vec<StudyId>) {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let mut ids = vec![app.doc.active_study().unwrap().id];
    for k in 1..n {
        let outcome = app
            .doc
            .apply(Command::NewStudy {
                name: format!("Study {}", k + 1),
                dimension: Dimension::Solid3d,
                part: None,
                section: None,
            })
            .unwrap();
        ids.push(StudyId(outcome.created[0]));
    }
    (app, ids)
}

/// Up-to-date results of `study` on `mesh`, von Mises = `scale` × (z + 1) at each node.
fn results_on(project: &Project, study: StudyId, mesh: &Arc<FeMesh>, scale: f64) -> RunResults {
    let n = mesh.nodes.len();
    RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        strain: Vec::new(),
        reactions: Vec::new(),
        dimension: if mesh.is_2d() {
            Dimension::Axisymmetric
        } else {
            Dimension::Solid3d
        },
        study,
        inputs_hash: study_inputs_hash(project, study).unwrap(),
        mesh: Arc::clone(mesh),
        displacement: vec![[0.0, 0.0, 0.001 * scale]; n],
        stress: vec![[0.0; 6]; n],
        von_mises: mesh.nodes.iter().map(|p| scale * (p[2] + 1.0)).collect(),
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: Default::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    }
}

fn store_result(app: &mut SimpleSimApp, study: StudyId, mesh: &Arc<FeMesh>, scale: f64) {
    let r = results_on(app.doc.project(), study, mesh, scale);
    app.store.insert(study, Arc::new(r), Duration::from_secs(1));
}

#[test]
fn compare_opens_with_the_active_study_and_the_next_with_results() {
    let (mut app, ids) = app_with_studies(3);
    // No results anywhere: the active study and the next one.
    assert_eq!(
        default_ticks(app.doc.project(), &app.store, Some(ids[0])),
        vec![ids[0], ids[1]]
    );
    // Only the third study has results: it is the one ticked.
    let mesh = Arc::new(two_tets());
    store_result(&mut app, ids[2], &mesh, 1.0);
    assert_eq!(
        default_ticks(app.doc.project(), &app.store, Some(ids[0])),
        vec![ids[0], ids[2]]
    );
    // From the last study the search goes round to the first.
    store_result(&mut app, ids[0], &mesh, 1.0);
    assert_eq!(
        default_ticks(app.doc.project(), &app.store, Some(ids[2])),
        vec![ids[0], ids[2]]
    );
}

#[test]
fn two_to_four_studies_may_be_ticked() {
    let (app, ids) = app_with_studies(5);
    let project = app.doc.project();
    let mut ticked = vec![ids[0], ids[1]];
    assert_eq!(toggle_tick(project, &mut ticked, ids[0]), Err(AT_LEAST_TWO));
    toggle_tick(project, &mut ticked, ids[3]).unwrap();
    toggle_tick(project, &mut ticked, ids[2]).unwrap();
    assert_eq!(
        ticked,
        vec![ids[0], ids[1], ids[2], ids[3]],
        "in study order"
    );
    assert_eq!(toggle_tick(project, &mut ticked, ids[4]), Err(AT_MOST_FOUR));
    assert_eq!(ticked.len(), 4, "the fifth is refused");
    toggle_tick(project, &mut ticked, ids[1]).unwrap();
    assert_eq!(ticked, vec![ids[0], ids[2], ids[3]]);

    let mut state = CompareState::default();
    state.enter(
        project,
        &app.store,
        Some(ids[0]),
        (Plot::VonMises, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    state.toggle(project, ids[0]);
    assert_eq!(state.note.as_deref(), Some(AT_LEAST_TWO));
    assert_eq!(state.ticked(), &[ids[0], ids[1]]);
}

#[test]
fn every_pane_is_drawn_with_the_one_shared_range() {
    let (mut app, ids) = app_with_studies(2);
    let mesh = Arc::new(two_tets());
    // Same mesh, the second study twice as stressed.
    store_result(&mut app, ids[0], &mesh, 1.0);
    store_result(&mut app, ids[1], &mesh, 2.0);
    let mut state = CompareState::default();
    state.enter(
        app.doc.project(),
        &app.store,
        Some(ids[0]),
        (Plot::VonMises, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    state.sync(app.doc.project(), &app.store, &PaneSettings::default());
    let own: Vec<[f64; 2]> = state
        .panes
        .iter()
        .map(|p| p.data.as_ref().unwrap().range)
        .collect();
    assert_ne!(own[0], own[1], "the panes' own ranges differ");
    let shared = state.shared_range.unwrap();
    assert_eq!(shared, [own[0][0].min(own[1][0]), own[0][1].max(own[1][1])]);
    for pane in &state.panes {
        assert_eq!(pane.view.results().unwrap().range, shared, "never per pane");
    }
    // Another plot: the shared range follows it in every pane.
    state.set_plot(Plot::Displacement);
    state.sync(app.doc.project(), &app.store, &PaneSettings::default());
    let shared = state.shared_range.unwrap();
    assert!((shared[1] - 0.002).abs() < 1e-12, "{shared:?}");
    for pane in &state.panes {
        assert_eq!(pane.view.results().unwrap().range, shared);
    }
    // One deformed-shape scale for all: the smaller of the two suggested scales.
    let s = |k| {
        plots::rounded_scale(plots::suggested_scale(
            &app.store.get(ids[k]).unwrap().results,
        ))
    };
    assert_eq!(state.deform_scale, s(0).min(s(1)));
    assert!(
        state
            .panes
            .iter()
            .all(|p| p.view.deform_scale == state.deform_scale)
    );
}

#[test]
fn a_study_without_up_to_date_results_has_an_empty_pane() {
    let (mut app, ids) = app_with_studies(2);
    let mesh = Arc::new(two_tets());
    store_result(&mut app, ids[0], &mesh, 1.0);
    // Study 2 ran, then changed: its results are out of date.
    store_result(&mut app, ids[1], &mesh, 2.0);
    app.doc
        .apply(Command::SetMeshSettings {
            study: ids[1],
            settings: simplesim_core::MeshSettings {
                element: simplesim_core::ElementOrder::Quadratic,
                ..Default::default()
            },
        })
        .unwrap();
    let mut state = CompareState::default();
    state.enter(
        app.doc.project(),
        &app.store,
        Some(ids[0]),
        (Plot::VonMises, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    state.sync(app.doc.project(), &app.store, &PaneSettings::default());
    assert!(state.panes[0].results.is_some());
    assert!(state.panes[1].results.is_none() && !state.panes[1].view.showing_results());
    // The shared range comes from the panes that have results only.
    assert_eq!(
        state.shared_range,
        state.panes[0].data.as_ref().map(|d| d.range)
    );
}

#[test]
fn the_plot_list_and_the_opening_plot_suit_every_ticked_study() {
    let (app, ids) = app_with_studies(2);
    // The second study made axisymmetric directly (a real one also needs its 2D shape).
    let mut project = app.doc.project().clone();
    project.studies[1].dimension = Dimension::Axisymmetric;
    let mut state = CompareState::default();
    state.enter(
        &project,
        &app.store,
        Some(ids[1]),
        (Plot::HoopStress, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    assert_eq!(state.ticked(), &[ids[0], ids[1]]);
    let plots = state.plots(&project, &app.store, FosCriterion::VonMises);
    assert!(
        !plots.contains(&Plot::HoopStress),
        "3D + axisymmetric: no hoop stress"
    );
    assert!(plots.contains(&Plot::VonMises) && plots.contains(&Plot::FactorOfSafety));
    assert_eq!(
        state.plot(),
        Plot::VonMises,
        "hoop stress falls back to von Mises"
    );
    // Two axisymmetric studies do get hoop stress.
    project.studies[0].dimension = Dimension::Axisymmetric;
    state.set_plot(Plot::HoopStress);
    state.sync(&project, &app.store, &PaneSettings::default());
    assert_eq!(state.plot(), Plot::HoopStress);
    // Ticking a 3D study again: hoop stress no longer applies, von Mises is shown.
    project.studies[0].dimension = Dimension::Solid3d;
    state.sync(&project, &app.store, &PaneSettings::default());
    assert_eq!(state.plot(), Plot::VonMises);
    project.studies[0].dimension = Dimension::Axisymmetric;
    assert!(
        state
            .plots(&project, &app.store, FosCriterion::VonMises)
            .contains(&Plot::HoopStress)
    );
}

#[test]
fn the_probe_reads_the_same_node_in_panes_on_the_same_mesh() {
    let (mut app, ids) = app_with_studies(2);
    let mesh = Arc::new(two_tets());
    store_result(&mut app, ids[0], &mesh, 1.0);
    store_result(&mut app, ids[1], &mesh, 2.0);
    let mut state = CompareState::default();
    state.enter(
        app.doc.project(),
        &app.store,
        Some(ids[0]),
        (Plot::VonMises, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    state.sync(app.doc.project(), &app.store, &PaneSettings::default());
    let node = 3;
    let hit = mesh.nodes[node].map(|c| c + 0.01);
    state.probe_click(ids[1], node, hit, None);
    let probe = state.probe().unwrap();
    assert_eq!(
        probe.point, mesh.nodes[node],
        "read at the clicked node's place"
    );
    let expected = |scale: f64| scale * (mesh.nodes[node][2] + 1.0);
    match &probe.readings[..] {
        [
            (
                a,
                Reading::Value {
                    node: na,
                    value: va,
                    ..
                },
            ),
            (
                b,
                Reading::Value {
                    node: nb,
                    value: vb,
                    distance,
                    ..
                },
            ),
        ] => {
            assert_eq!((*a, *b), (ids[0], ids[1]));
            assert_eq!((*na, *nb), (node, node));
            assert_eq!((*va, *vb), (expected(1.0), expected(2.0)));
            assert_eq!(*distance, 0.0);
        }
        other => panic!("{other:?}"),
    }
    let line = state.probe_line().unwrap();
    assert!(
        line.starts_with("1: ") && line.contains(" \u{b7} 2: "),
        "{line}"
    );
    // A new plot clears the probe (its values were of the old plot).
    state.set_plot(Plot::Displacement);
    assert!(state.probe().is_none());
}

#[test]
fn a_2d_pane_stays_flat_unless_spun_into_3d() {
    let (mut app, ids) = app_with_studies(2);
    let tets = Arc::new(two_tets());
    let tris = Arc::new(two_tris());
    store_result(&mut app, ids[0], &tets, 1.0);
    store_result(&mut app, ids[1], &tris, 1.0);
    let mut state = CompareState::default();
    state.enter(
        app.doc.project(),
        &app.store,
        Some(ids[0]),
        (Plot::VonMises, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    state.sync(app.doc.project(), &app.store, &PaneSettings::default());
    let flat = &state.panes[1];
    assert!(flat.is_flat() && flat.view.flat, "2D: face-on, no orbit");
    assert!(flat.face_on().is_some());
    assert!(!state.panes[0].is_flat());
    // Spun into 3D, the 2D pane uses the shared 3D camera.
    let spun = PaneSettings {
        spin: Spin::Full,
        ..PaneSettings::default()
    };
    state.sync(app.doc.project(), &app.store, &spun);
    assert!(!state.panes[1].is_flat() && !state.panes[1].view.flat);
    // The cameras are fitted: both panes have bounds, the flat camera is the pane's own.
    state.sync(app.doc.project(), &app.store, &PaneSettings::default());
    state.fit_cameras(&[1.0, 1.0]);
    assert!(state.cameras.shared_fitted);
    assert!(state.cameras.has_flat(ids[1]));
}

#[test]
fn the_toolbar_switch_needs_two_studies_and_leaves_again() {
    let (mut app, _) = app_with_studies(1);
    app.pending_action = Some(Action::Compare);
    app.handle_pending_action();
    assert!(!app.compare.is_on());
    assert!(
        app.status_note.contains("needs two studies"),
        "{}",
        app.status_note
    );

    let (mut app, ids) = app_with_studies(2);
    let undo = app.doc.undo_description().map(str::to_owned);
    app.pending_action = Some(Action::Compare);
    app.handle_pending_action();
    assert!(app.compare.is_on());
    assert_eq!(app.compare.ticked(), &[ids[0], ids[1]]);
    app.pending_action = Some(Action::Compare);
    app.handle_pending_action();
    assert!(!app.compare.is_on());
    assert!(app.compare.panes.is_empty(), "the panes are freed");
    // Compare changes nothing in the project: no undo step.
    assert_eq!(app.doc.undo_description().map(str::to_owned), undo);
}

#[test]
fn one_step_moves_every_pane_to_the_same_next_plot_and_back() {
    let (mut app, ids) = app_with_studies(2);
    let mesh = Arc::new(two_tets());
    store_result(&mut app, ids[0], &mesh, 1.0);
    store_result(&mut app, ids[1], &mesh, 2.0);
    app.compare.enter(
        app.doc.project(),
        &app.store,
        Some(ids[0]),
        (Plot::VonMises, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    assert!(app.compare.is_on());
    let before = app.compare.plot();
    crate::results::plot_buttons::step_plot(&mut app, true);
    let next = app.compare.plot();
    assert_ne!(next, before, "the arrow key / button steps Compare's plot");
    app.compare
        .sync(app.doc.project(), &app.store, &PaneSettings::default());
    assert_eq!(app.compare.panes.len(), 2, "both panes follow the one plot");
    crate::results::plot_buttons::step_plot(&mut app, false);
    assert_eq!(app.compare.plot(), before, "the left button goes back");
}
