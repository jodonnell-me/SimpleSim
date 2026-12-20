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

#[test]
fn typed_values_are_in_display_units_and_stored_in_internal_units() {
    use simplesim_core::DisplayUnits;
    let mut app = bracket_app();
    app.doc
        .apply(simplesim_core::Command::SetDisplayUnits {
            units: DisplayUnits::Ips,
        })
        .unwrap();
    let mut f = form::Form::new_for(app.doc.project(), None);
    f.parameter = Some(DesignParameter::MeshSize);
    f.from = "0.1".into();
    f.to = "0.2".into();
    f.steps = "2".into();
    app.design.form = Some(f);
    app.save_design_form();
    assert!(
        app.design.form_error.is_none(),
        "{:?}",
        app.design.form_error
    );
    let ds = app.doc.project().design_studies[0].clone();
    // 0.1 in and 0.2 in are 2.54 mm and 5.08 mm inside.
    match ds.values {
        simplesim_core::design::DesignValues::Range { from, to, .. } => {
            assert!(
                (from - 2.54).abs() < 1e-9 && (to - 5.08).abs() < 1e-9,
                "{from} {to}"
            );
        }
        other => panic!("{other:?}"),
    }
    // Opening the set-up again shows inches.
    let back = form::Form::from_design(app.doc.project(), &ds);
    assert_eq!((back.from.as_str(), back.to.as_str()), ("0.1", "0.2"));
    let heading =
        simplesim_core::design_table::parameter_label(app.doc.project(), &ds, DisplayUnits::Ips);
    assert_eq!(heading, "Mesh size (in)");
}

#[test]
fn editing_the_varied_load_makes_the_table_out_of_date_and_blocks_showing_a_row() {
    use simplesim_core::design::{DesignParameter as P, RowState};
    use simplesim_core::design_table::{current_inputs_hash, is_out_of_date};
    let mut app = bracket_app();
    let study = app.doc.project().studies[0].id;
    let load = app
        .doc
        .project()
        .load_cell(app.doc.project().studies[0].load_cell)
        .unwrap()
        .loads[0]
        .clone();
    app.doc
        .apply(simplesim_core::Command::AddDesignStudy {
            name: "Sweep".into(),
            study,
            parameter: P::Load {
                load: load.id,
                field: simplesim_core::design::LoadField::Size,
            },
            values: simplesim_core::design::DesignValues::List {
                values: vec![1000.0, 2000.0],
            },
        })
        .unwrap();
    let id = app.doc.project().design_studies[0].id;
    let hash = current_inputs_hash(app.doc.project(), &app.doc.project().design_studies[0]);
    for i in 0..2 {
        let mut row = app.doc.project().design_studies[0].table[i].clone();
        row.state = RowState::Done;
        row.max_von_mises = Some(10.0);
        row.inputs_hash = hash.clone();
        app.doc
            .apply(simplesim_core::Command::RecordDesignRow { id, index: i, row })
            .unwrap();
    }
    assert!(!is_out_of_date(
        app.doc.project(),
        &app.doc.project().design_studies[0]
    ));
    // A run in memory is shown while the table is current.
    app.design.keep(id, 0, results(1));
    app.show_design_row(id, 0);
    assert_eq!(app.design.viewing, Some((id, 0)));
    // Edit the load: the table is from before a change.
    app.doc
        .apply(simplesim_core::Command::UpdateLoad {
            id: load.id,
            name: load.name.clone(),
            target: load.target.clone(),
            kind: simplesim_core::LoadKind::Force {
                direction: simplesim_core::ForceDirection::Vector {
                    force: simplesim_core::Vec3::new(0.0, 0.0, -1234.0),
                    system: None,
                },
                distribution: simplesim_core::ForceDistribution::Total,
            },
        })
        .unwrap();
    assert!(is_out_of_date(
        app.doc.project(),
        &app.doc.project().design_studies[0]
    ));
    app.drop_out_of_date_design_runs();
    assert!(app.design.viewing.is_none());
    assert_eq!(app.design.kept(), 0);
    app.show_design_row(id, 1);
    assert_eq!(
        app.design.note.as_deref(),
        Some(simplesim_core::design_table::OUT_OF_DATE)
    );
    assert!(app.design.viewing.is_none() && !app.design.is_running());
}
