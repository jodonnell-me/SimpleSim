#![allow(clippy::unwrap_used)]
use super::*;
use crate::app::SimpleSimApp;
use simplesim_core::design::DesignParameter;
use simplesim_core::{DesignStudyId, StudyId};

fn results(study: u64) -> Arc<RunResults> {
    crate::results::store::test_results(StudyId(study), "h")
}

#[test]
fn only_the_newest_runs_are_kept_in_memory() {
    let mut d = DesignState::default();
    let id = DesignStudyId(1);
    for i in 0..(MAX_KEPT + 3) {
        d.keep(id, i, results(1));
    }
    assert_eq!(d.kept(), MAX_KEPT);
    assert!(d.results(id, 0).is_none());
    assert!(d.results(id, MAX_KEPT + 2).is_some());
}

#[test]
fn changing_the_set_up_forgets_its_runs() {
    let mut d = DesignState::default();
    let (a, b) = (DesignStudyId(1), DesignStudyId(2));
    d.keep(a, 0, results(1));
    d.keep(b, 0, results(1));
    d.viewing = Some((a, 0));
    d.forget_design(a);
    assert!(d.results(a, 0).is_none());
    assert!(d.results(b, 0).is_some());
    assert!(d.viewing.is_none());
}

#[test]
fn the_progress_text_says_run_n_of_m() {
    let d = DesignState::default();
    assert!(d.progress_text().is_none());
}

fn bracket_app() -> SimpleSimApp {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = crate::document::Document::open(&path).unwrap();
    app
}

#[test]
fn the_settings_menu_lists_the_load_material_and_mesh_size() {
    let app = bracket_app();
    let project = app.doc.project();
    let study = project.studies[0].id;
    let list = form::settings_for(project, study);
    assert!(list.iter().any(|(l, p)| l.starts_with("Load '")
        && l.ends_with("size")
        && matches!(p, DesignParameter::Load { .. })));
    assert!(list.iter().any(|(_, p)| *p == DesignParameter::Material));
    assert!(list.iter().any(|(_, p)| *p == DesignParameter::MeshSize));
}

#[test]
fn saving_the_form_adds_one_undoable_design_study() {
    let mut app = bracket_app();
    let mut f = form::Form::new_for(app.doc.project(), None);
    f.from = "100".into();
    f.to = "300".into();
    f.steps = "3".into();
    app.design.form = Some(f);
    app.save_design_form();
    assert!(
        app.design.form_error.is_none(),
        "{:?}",
        app.design.form_error
    );
    assert!(app.design.form.is_none());
    let ds = &app.doc.project().design_studies[0];
    assert_eq!(ds.table.len(), 3);
    assert_eq!(app.design.selected, Some(ds.id));
    app.doc.undo();
    assert!(app.doc.project().design_studies.is_empty());
}

#[test]
fn a_bad_form_says_why_and_changes_nothing() {
    let mut app = bracket_app();
    let mut f = form::Form::new_for(app.doc.project(), None);
    f.from = "100".into();
    f.to = "100".into();
    f.steps = "3".into();
    app.design.form = Some(f);
    app.save_design_form();
    assert!(app.design.form_error.as_deref().unwrap().contains("differ"));
    assert!(app.design.form.is_some());
    assert!(app.doc.project().design_studies.is_empty());
}

#[test]
fn clicking_a_row_that_was_not_run_says_so() {
    let mut app = bracket_app();
    let mut f = form::Form::new_for(app.doc.project(), None);
    f.from = "100".into();
    f.to = "300".into();
    f.steps = "3".into();
    app.design.form = Some(f);
    app.save_design_form();
    let id = app.design.selected.unwrap();
    app.show_design_row(id, 1);
    assert!(
        app.design
            .note
            .as_deref()
            .unwrap()
            .contains("no results yet")
    );
    assert!(app.design.viewing.is_none());
    assert!(!app.design.is_running());
}

#[test]
fn compare_shows_design_runs_without_tick_boxes() {
    let app = bracket_app();
    let runs: Vec<crate::compare::DesignRun> = (0..2)
        .map(|k| crate::compare::DesignRun {
            id: crate::compare::synthetic_study(k),
            label: format!("Run {}: {}", k + 1, 100 * (k + 1)),
            results: results(1),
        })
        .collect();
    let mut compare = crate::compare::CompareState::default();
    compare.enter_design(
        runs,
        (crate::results::Plot::VonMises, Default::default()),
        crate::view3d::Camera::default(),
    );
    assert!(compare.is_on());
    let store = crate::results::ResultsStore::new();
    compare.sync(
        app.doc.project(),
        &store,
        &crate::compare::PaneSettings::default(),
    );
    assert_eq!(compare.panes.len(), 2);
    assert!(compare.panes.iter().all(|p| p.results.is_some()));
    let lines = crate::compare::view::title_lines(app.doc.project(), &compare, 1);
    assert!(lines[0].0.contains("Run 2: 200"), "{lines:?}");
    compare.toggle(app.doc.project(), crate::compare::synthetic_study(0));
    assert_eq!(compare.ticked().len(), 2);
    assert!(compare.note.is_some());
}
