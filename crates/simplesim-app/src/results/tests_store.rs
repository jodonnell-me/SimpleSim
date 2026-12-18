//! App-level tests: every study keeps its latest results and the panel follows the
//! active study.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use simplesim_core::run::study_inputs_hash;
use simplesim_core::{CellKind, Command, Dimension, ElementOrder, MeshSettings, StudyId};

use super::store::test_results;
use super::{Freshness, ResultsStore};
use crate::app::SimpleSimApp;
use crate::settings::UiSettings;
use crate::status::{UiStudyStatus, derived_status, study_cells};

fn app_with_two_studies() -> (SimpleSimApp, StudyId, StudyId) {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let first = app.doc.active_study().unwrap().id;
    let outcome = app
        .doc
        .apply(Command::NewStudy {
            name: "Second".into(),
            dimension: Dimension::Solid3d,
            part: None,
            section: None,
        })
        .unwrap();
    (app, first, StudyId(outcome.created[0]))
}

fn finish(app: &mut SimpleSimApp, study: StudyId, took: Duration) {
    finish_as(app, study, took, Dimension::Solid3d);
}

/// Stores results of the given kind (the study itself stays 3D: a 2D study needs a
/// section, which the store does not care about).
fn finish_as(app: &mut SimpleSimApp, study: StudyId, took: Duration, dimension: Dimension) {
    let hash = study_inputs_hash(app.doc.project(), study).unwrap();
    let mut results = test_results(study, &hash);
    std::sync::Arc::make_mut(&mut results).dimension = dimension;
    app.store.insert(study, results, took);
}

fn frame(app: &mut SimpleSimApp) {
    app.run_frame(&egui::Context::default());
}

fn status(app: &SimpleSimApp, study: StudyId) -> UiStudyStatus {
    let s = app.doc.project().study(study).unwrap();
    derived_status(app.doc.project(), s, &app.run, &app.store)
}

fn change_mesh(app: &mut SimpleSimApp, study: StudyId) {
    app.doc
        .apply(Command::SetMeshSettings {
            study,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                ..MeshSettings::default()
            },
        })
        .unwrap();
}

fn switching_studies_shows_each_ones_results(dimension: Dimension) {
    let (mut app, a, b) = app_with_two_studies();
    finish_as(&mut app, a, Duration::from_secs(1), dimension);
    finish_as(&mut app, b, Duration::from_secs(2), dimension);
    app.doc.set_active_study(a);
    frame(&mut app);
    assert_eq!(app.results.results().unwrap().study, a);
    assert_eq!(app.results.freshness(), Freshness::Current);
    app.doc.set_active_study(b);
    frame(&mut app);
    assert_eq!(app.results.results().unwrap().study, b);
    app.doc.set_active_study(a);
    frame(&mut app);
    assert_eq!(app.results.results().unwrap().study, a, "no run needed");
    assert_eq!(status(&app, a), UiStudyStatus::UpToDate);
    assert_eq!(status(&app, b), UiStudyStatus::UpToDate);
}

#[test]
fn switching_back_shows_the_earlier_results_3d() {
    switching_studies_shows_each_ones_results(Dimension::Solid3d);
}

#[test]
fn switching_back_shows_the_earlier_results_2d() {
    switching_studies_shows_each_ones_results(Dimension::PlaneStress { thickness: 1.0 });
}

#[test]
fn a_study_without_results_shows_none() {
    let (mut app, a, b) = app_with_two_studies();
    finish(&mut app, a, Duration::from_secs(1));
    app.doc.set_active_study(a);
    frame(&mut app);
    assert!(app.results.results().is_some());
    app.doc.set_active_study(b);
    frame(&mut app);
    assert!(app.results.results().is_none());
    assert_eq!(app.results.freshness(), Freshness::NoResults);
    assert_eq!(status(&app, b), UiStudyStatus::NeedsReRun);
    assert_eq!(status(&app, a), UiStudyStatus::UpToDate);
}

#[test]
fn an_edit_makes_only_that_study_out_of_date() {
    let (mut app, a, b) = app_with_two_studies();
    finish(&mut app, a, Duration::ZERO);
    finish(&mut app, b, Duration::ZERO);
    change_mesh(&mut app, a);
    assert_eq!(status(&app, a), UiStudyStatus::NeedsReRun);
    assert_eq!(status(&app, b), UiStudyStatus::UpToDate);
    app.doc.set_active_study(a);
    frame(&mut app);
    assert_eq!(app.results.freshness(), Freshness::OutOfDate);
    let cells = study_cells(
        app.doc.project(),
        app.doc.project().study(b).unwrap(),
        &app.run,
        &app.store,
    );
    assert_eq!(cells.last().unwrap().0, "Results");
}

#[test]
fn a_linked_cell_edit_makes_both_studies_out_of_date() {
    let (mut app, a, b) = app_with_two_studies();
    app.doc
        .apply(Command::LinkCell {
            from_study: a,
            to_study: b,
            cell: CellKind::Mesh,
        })
        .unwrap();
    finish(&mut app, a, Duration::ZERO);
    finish(&mut app, b, Duration::ZERO);
    change_mesh(&mut app, a);
    assert_eq!(status(&app, a), UiStudyStatus::NeedsReRun);
    assert_eq!(status(&app, b), UiStudyStatus::NeedsReRun);
}

#[test]
fn deleting_a_study_drops_its_results() {
    let (mut app, a, b) = app_with_two_studies();
    finish(&mut app, a, Duration::ZERO);
    finish(&mut app, b, Duration::ZERO);
    app.doc.apply(Command::Delete { id: b.0 }).unwrap();
    frame(&mut app);
    assert!(app.store.get(b).is_none());
    assert!(app.store.get(a).is_some());
}

#[test]
fn new_or_open_clears_the_store() {
    let (mut app, a, _) = app_with_two_studies();
    finish(&mut app, a, Duration::ZERO);
    app.forget_run();
    assert!(app.store.is_empty());
    assert!(app.results.results().is_none());
    let _ = ResultsStore::new();
}

#[test]
fn the_next_run_replaces_the_stored_time() {
    let (mut app, a, _) = app_with_two_studies();
    finish(&mut app, a, Duration::from_millis(400));
    assert_eq!(app.store.last_took(a), Some(Duration::from_millis(400)));
    finish(&mut app, a, Duration::from_millis(900));
    assert_eq!(app.store.last_took(a), Some(Duration::from_millis(900)));
}
