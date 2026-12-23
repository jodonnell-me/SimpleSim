//! Tests of the Results tab's "Components in a coordinate system" plot in the results panel:
//! choosing it, the labels, following a changed or deleted system, and Simple mode.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use simplesim_core::coords::CsDefinition;
use simplesim_core::report::{Component, ComponentQuantity, ResultComponent};
use simplesim_core::run::{FeMesh, RunResults, SolveChecks};
use simplesim_core::{Command, CsId, Dimension, StudyId, Vec3};

use super::{Plot, ResultsPanel};
use crate::document::Document;
use crate::settings::UiMode;
use crate::view3d::{ColorMap, ViewState};

fn results(dimension: Dimension) -> RunResults {
    RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        study: StudyId(1),
        dimension,
        inputs_hash: String::new(),
        mesh: Arc::new(FeMesh {
            nodes: vec![[2.0, 0.0, 0.0], [0.0, 3.0, 0.0]],
            ..Default::default()
        }),
        displacement: vec![[0.1, 0.2, 0.0]; 2],
        stress: vec![[10.0, 20.0, 0.0, 0.0, 0.0, 0.0]; 2],
        strain: vec![[0.0; 6]; 2],
        reactions: vec![],
        von_mises: vec![1.0; 2],
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: SolveChecks::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    }
}

fn panel(dimension: Dimension) -> (ResultsPanel, ViewState) {
    let mut view = ViewState::new();
    let mut panel = ResultsPanel::new();
    panel.set_results(results(dimension), &mut view);
    (panel, view)
}

fn doc_with_system() -> (Document, CsId) {
    let mut doc = Document::new();
    doc.apply(Command::AddCoordinateSystem {
        name: "Bore".into(),
        definition: CsDefinition::Typed {
            origin: Vec3::new(0.0, 0.0, 0.0),
            angles_deg: [0.0; 3],
        },
    })
    .unwrap();
    let id = doc.project().coordinate_systems[0].id;
    (doc, id)
}

fn hoop(system: Option<CsId>) -> ResultComponent {
    ResultComponent {
        quantity: ComponentQuantity::Stress,
        component: Component::Hoop,
        system,
    }
}

#[test]
fn the_component_plot_needs_a_choice_and_then_shows_its_values_and_names() {
    let (doc, id) = doc_with_system();
    let (mut panel, _view) = panel(Dimension::Solid3d);
    assert!(!panel.is_available(Plot::Component));
    assert!(
        panel
            .unavailable_reason(Plot::Component)
            .unwrap()
            .contains("Choose a component")
    );
    panel.show_component(doc.project(), hoop(Some(id))).unwrap();
    assert_eq!(panel.plots().current(), Plot::Component);
    assert!(panel.is_available(Plot::Component));
    assert_eq!(panel.plot_name(), "Hoop stress (in 'Bore')");
    assert_eq!(panel.legend_title(), "Hoop stress (in 'Bore') (MPa)");
    // Node on X: hoop is global Y (sigma_yy = 20); node on Y: hoop is -X (sigma_xx = 10).
    let data = panel.current_plot_data().unwrap();
    assert!((data.values[0] - 20.0).abs() < 1e-9 && (data.values[1] - 10.0).abs() < 1e-9);
    assert_eq!((data.min, data.max), (10.0, 20.0));
    assert_eq!(panel.value_text(12.5), "12.5 MPa");
    // The choice is kept for the next run.
    assert_eq!(panel.component_draft(doc.project()), hoop(Some(id)));
}

#[test]
fn a_displacement_component_is_in_millimetres_and_shear_is_refused() {
    let (doc, _) = doc_with_system();
    let (mut panel, _view) = panel(Dimension::Solid3d);
    let ux = ResultComponent {
        quantity: ComponentQuantity::Displacement,
        component: Component::X,
        system: None,
    };
    panel.show_component(doc.project(), ux).unwrap();
    assert_eq!(panel.legend_title(), "Displacement along X (mm)");
    let shear = ResultComponent {
        component: Component::Xy,
        ..ux
    };
    let message = panel.show_component(doc.project(), shear).unwrap_err();
    assert!(message.contains("no shear component"), "{message}");
}

#[test]
fn axisymmetric_results_have_their_own_plots_and_refuse_the_component() {
    let (doc, id) = doc_with_system();
    let (mut panel, _view) = panel(Dimension::Axisymmetric);
    let message = panel
        .show_component(doc.project(), hoop(Some(id)))
        .unwrap_err();
    assert!(message.contains("axisymmetric"), "{message}");
    assert!(!panel.available_plots().contains(&Plot::Component));
    assert_ne!(panel.plots().current(), Plot::Component);
}

#[test]
fn a_changed_system_is_followed_and_a_deleted_one_ends_the_plot() {
    let (mut doc, id) = doc_with_system();
    let (mut panel, mut view) = panel(Dimension::Solid3d);
    panel.show_component(doc.project(), hoop(Some(id))).unwrap();
    let before = panel.component().unwrap().frame;
    doc.apply(Command::UpdateCoordinateSystem {
        id,
        definition: CsDefinition::Typed {
            origin: Vec3::new(1.0, 0.0, 0.0),
            angles_deg: [0.0, 0.0, 90.0],
        },
    })
    .unwrap();
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    let after = panel.component().unwrap().frame;
    assert_ne!(before, after);
    assert!((after.origin.x - 1.0).abs() < 1e-12);
    assert_eq!(panel.plots().current(), Plot::Component);
    // Delete the system: the plot goes back to von Mises.
    doc.apply(Command::Delete { id: id.0 }).unwrap();
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    assert!(panel.component().is_none());
    assert_eq!(panel.plots().current(), Plot::VonMises);
}

#[test]
fn simple_mode_never_lists_the_component_plot() {
    assert!(Plot::Component.is_advanced());
    let all = Plot::ALL.to_vec();
    assert!(!crate::simple_mode::visible_plots(UiMode::Simple, &all).contains(&Plot::Component));
    assert!(crate::simple_mode::visible_plots(UiMode::Advanced, &all).contains(&Plot::Component));
}

#[test]
fn the_component_plot_is_in_the_cycle_only_while_ticked() {
    let (doc, id) = doc_with_system();
    let (mut panel, _view) = panel(Dimension::Solid3d);
    assert!(!panel.plots().is_ticked(Plot::Component));
    panel.show_component(doc.project(), hoop(Some(id))).unwrap();
    assert!(panel.plots().is_ticked(Plot::Component));
    panel.plots_mut().set_ticked(Plot::Component, false);
    assert_ne!(panel.plots().current(), Plot::Component);
}

#[test]
fn the_plot_menu_entry_shows_the_component_the_results_tab_would() {
    let (doc, id) = doc_with_system();
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = doc;
    let action = crate::actions::Action::Plot2d(Plot::Component);
    app.run_action(action);
    assert_eq!(app.status_note, "Run the study first.");
    let mut view = ViewState::new();
    app.results
        .set_results(results(Dimension::Solid3d), &mut view);
    app.run_action(action);
    assert_eq!(app.results.plots().current(), Plot::Component);
    assert_eq!(
        app.results.component_draft(app.doc.project()),
        hoop(Some(id))
    );
}

/// An assembly whose parts have different yield strengths has none for the whole model, but
/// the factor of safety plot must be offered: every part has its own.
#[test]
fn factor_of_safety_is_offered_when_the_parts_have_different_strengths() {
    use simplesim_core::assembly_results::{AssemblyResults, PartResult};
    use simplesim_core::{PartId, stress::Strengths};
    let part = |i: usize, yield_strength| PartResult {
        part: PartId(i as u64 + 1),
        name: String::new(),
        material: String::new(),
        strengths: Strengths {
            yield_strength,
            ..Default::default()
        },
        mass: 0.0,
        volume: 0.0,
        nodes: i..i + 1,
        elements: 0..0,
        highest_stress: None,
        highest_stress_elsewhere: None,
        lowest_factor_of_safety: None,
        lowest_factor_of_safety_elsewhere: None,
        largest_displacement: None,
        error_percent: None,
    };
    for (second, offered) in [(Some(300.0), true), (None, false)] {
        let mut r = results(Dimension::Solid3d);
        r.yield_strength = None;
        r.assembly = Some(Box::new(AssemblyResults {
            parts: vec![part(0, Some(400.0)), part(1, second)],
            ..Default::default()
        }));
        let mut panel = ResultsPanel::new();
        panel.set_results(r, &mut ViewState::new());
        assert_eq!(panel.is_available(Plot::FactorOfSafety), offered);
        assert_eq!(
            panel.available_plots().contains(&Plot::FactorOfSafety),
            offered
        );
    }
}
