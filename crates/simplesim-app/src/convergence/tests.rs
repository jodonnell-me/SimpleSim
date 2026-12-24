#![allow(clippy::unwrap_used)]
use std::sync::Arc;

use simplesim_core::adaptive::{
    AdaptiveOutcome, AdaptivePass, AdaptiveStop, SharpCorner, SharpEvidence, SharpKind,
};
use simplesim_core::run::{FeMesh, RunResults};
use simplesim_core::{AdaptiveSettings, DisplayUnits, StudyId};

use super::*;

fn pass(n: u32, elements: usize, max: f64, elsewhere: f64) -> AdaptivePass {
    AdaptivePass {
        pass: n,
        nodes: elements * 2,
        elements,
        equations: elements * 6,
        error_percent: 12.0 / f64::from(n),
        error_percent_all: 12.0 / f64::from(n),
        left_out_percent: 0.0,
        max_von_mises: max,
        max_von_mises_at: [0.0; 3],
        max_von_mises_elsewhere: elsewhere,
        max_von_mises_elsewhere_at: [0.0; 3],
        peak_error_percent: 7.0,
        max_displacement: 0.5,
        seconds: 1.0,
    }
}

fn outcome(sharp: bool) -> AdaptiveOutcome {
    let corner = SharpCorner {
        kind: SharpKind::InsideCorner,
        evidence: SharpEvidence::Passes { rate: 0.4 },
        position: [4.0, 0.0, 0.0],
        pieces: vec![[[4.0, 0.0, 0.0], [0.0, 4.0, 0.0]]],
        radius: 0.5,
        part_edges: Vec::new(),
        edges: Vec::new(),
    };
    let elsewhere = if sharp { 80.0 } else { 120.0 };
    AdaptiveOutcome {
        settings: AdaptiveSettings::default(),
        passes: vec![pass(1, 100, 90.0, 90.0), pass(2, 400, 120.0, elsewhere)],
        stop: AdaptiveStop::PassLimit,
        sharp_corners: if sharp { vec![corner] } else { Vec::new() },
        left_out: Vec::new(),
        left_out_areas: Vec::new(),
        held_by_min_size: None,
        beams_left_out: 0,
    }
}

fn results(adaptive: Option<AdaptiveOutcome>) -> RunResults {
    let mesh = FeMesh {
        nodes: vec![
            [0.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [0.0, 0.0, 4.0],
        ],
        tets: vec![[0, 1, 2, 3]],
        ..Default::default()
    };
    RunResults {
        adaptive: adaptive.map(Box::new),
        error_estimate: None,
        strain: Vec::new(),
        reactions: Vec::new(),
        dimension: simplesim_core::Dimension::Solid3d,
        study: StudyId(1),
        inputs_hash: String::new(),
        mesh: Arc::new(mesh),
        displacement: vec![[0.0; 3]; 4],
        stress: vec![],
        von_mises: vec![1.0, 2.0, 3.0, 4.0],
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: Default::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
        assembly: None,
        thin: None,
    }
}

/// Every text drawn by `draw`, one per line.
fn texts(app: &mut SimpleSimApp, draw: impl Fn(&mut SimpleSimApp, &mut Ui)) -> String {
    let ctx = Context::default();
    let mut out = String::new();
    for pass in 0..2 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| draw(app, ui));
        if pass == 1 {
            for clipped in &output.shapes {
                if let egui::epaint::Shape::Text(t) = &clipped.shape {
                    out.push_str(t.galley.text());
                    out.push('\n');
                }
            }
        }
        output.textures_delta.clear();
    }
    out
}

fn app(mode: UiMode, adaptive: Option<AdaptiveOutcome>) -> SimpleSimApp {
    let mut app = SimpleSimApp::with_settings(Default::default());
    app.settings.mode = mode;
    app.results.set_results(results(adaptive), &mut app.view);
    app
}

#[test]
fn an_unreliable_maximum_is_said_with_every_message_in_both_modes() {
    for mode in [UiMode::Simple, UiMode::Advanced] {
        let mut app = app(mode, Some(outcome(true)));
        let text = texts(&mut app, |a, ui| messages(a, ui));
        assert!(text.contains(UNRELIABLE), "{text}");
        assert!(text.contains("Stopped at the limit of 2 passes."), "{text}");
        assert!(text.contains("does not settle"), "{text}");
        assert!(
            text.contains("The estimated error at the highest stress"),
            "{text}"
        );
    }
    let mut fine = app(UiMode::Simple, Some(outcome(false)));
    assert!(!texts(&mut fine, |a, ui| messages(a, ui)).contains("not reliable"));
    let mut plain = app(UiMode::Simple, None);
    assert_eq!(texts(&mut plain, |a, ui| messages(a, ui)), "");
}

#[test]
fn the_group_is_in_advanced_mode_only() {
    let mut simple = app(UiMode::Simple, Some(outcome(false)));
    assert!(!texts(&mut simple, group).contains(TITLE));
    let mut advanced = app(UiMode::Advanced, Some(outcome(false)));
    assert!(texts(&mut advanced, group).contains(TITLE));
    let table = texts(&mut advanced, |a, ui| contents(a, ui, 200.0));
    for part in ["Pass\n", "400", "Number of elements", "Max von Mises (MPa)"] {
        assert!(table.contains(part), "{part}: {table}");
    }
}

#[test]
fn the_graph_values_axis_and_target() {
    let o = outcome(true);
    let units = DisplayUnits::MmNMpa;
    assert_eq!(
        graph::points(Value::MaxVonMises, false, &o, units),
        vec![(1.0, 90.0), (2.0, 120.0)]
    );
    assert_eq!(
        graph::points(Value::Error, true, &o, units),
        vec![(100.0, 12.0), (400.0, 6.0)]
    );
    assert_eq!(graph::target(Value::Error, &o), Some(5.0));
    assert_eq!(graph::target(Value::MaxDisplacement, &o), None);
    assert!(graph::title(Value::MaxVonMises, &o, units).ends_with(UNRELIABLE_MARK));
    assert!(!graph::title(Value::MaxDisplacement, &o, units).contains(UNRELIABLE_MARK));
}

#[test]
fn stress_plots_are_marked_and_displacement_is_not() {
    assert!(follows_stress(Plot::VonMises, None) && follows_stress(Plot::FactorOfSafety, None));
    assert!(!follows_stress(Plot::Displacement, None));
    assert!(!follows_stress(Plot::MeshQuality, None));
    use simplesim_core::report::ComponentQuantity::{Displacement, Stress};
    assert!(follows_stress(Plot::Component, Some(Stress)));
    assert!(!follows_stress(Plot::Component, Some(Displacement)));
}

#[test]
fn the_smallest_value_of_a_signed_stress_at_a_sharp_corner_is_marked() {
    use crate::results::maxmin::{find, mark_unreliable};
    let r = results(Some(outcome(true)));
    // Node 1 is on the corner line, node 3 is 4 mm away.
    assert!(at_sharp_corner(&r, 1) && !at_sharp_corner(&r, 3));
    let pins = |plot, at_corner| {
        let mut pins = find(&[-5.0, 1.0, 2.0, 3.0], plot).unwrap();
        mark_unreliable(&mut pins, plot, true, at_corner);
        let marked = |t: &str| t.ends_with(UNRELIABLE_MARK);
        (marked(&pins.max.text), marked(&pins.min.text))
    };
    assert_eq!(pins(Plot::PrincipalP3, true), (true, true));
    assert_eq!(pins(Plot::PrincipalP3, false), (true, false));
    assert_eq!(pins(Plot::VonMises, true), (true, false));
    assert_eq!(pins(Plot::FactorOfSafety, false), (false, true));
}

#[test]
fn the_report_never_prints_an_unreliable_maximum_without_saying_so() {
    let document = crate::document::Document::new();
    let project = document.project();
    let study = project.studies[0].id;
    let build = |r: &RunResults| {
        let document = simplesim_report::build(&simplesim_report::ReportInput {
            project,
            study,
            results: Some(r),
            pictures: Default::default(),
            logo: None,
            date: String::new(),
            criterion: Default::default(),
            results_stale: false,
            advanced: false,
        })
        .unwrap();
        simplesim_report::layout::layout(&document)
            .iter()
            .map(|p| p.text())
            .collect::<Vec<_>>()
            .join(" ")
            .replace('\n', " ")
    };
    let bad = build(&results(Some(outcome(true))));
    for part in [
        "Convergence",
        "not reliable: sharp corner",
        "(not reliable)",
        "Stopped at the limit of 2 passes.",
        "Target 5 %",
    ] {
        assert!(bad.contains(part), "{part}: {bad}");
    }
    let fine = build(&results(Some(outcome(false))));
    assert!(fine.contains("Convergence") && !fine.contains("not reliable"));
    assert!(!build(&results(None)).contains("Convergence"));
}

#[test]
fn the_mesh_editor_turns_adaptive_meshing_on_in_one_undo_step() {
    use crate::editors::MeshEditor;
    let mut app = SimpleSimApp::with_settings(Default::default());
    let study = app.doc.active_study().unwrap().clone();
    let mut editor = MeshEditor::new(app.doc.project(), &study);
    let mut element = editor.element;
    editor.adaptive.set_on(true, &mut element);
    editor.element = element;
    let command = editor.command(app.doc.project(), &study).unwrap().unwrap();
    app.doc.apply(command).unwrap();
    let settings = |app: &SimpleSimApp| {
        let project = app.doc.project();
        project.mesh_cell(study.mesh_cell).unwrap().settings.clone()
    };
    assert_eq!(settings(&app).adaptive, Some(AdaptiveSettings::default()));
    assert_eq!(
        settings(&app).element,
        simplesim_core::ElementOrder::Quadratic
    );
    app.doc.undo();
    assert_eq!(settings(&app).adaptive, None);
    assert!(!app.doc.can_undo());
}

#[test]
fn hot_spots_and_ask_ai_say_when_the_stress_is_not_reliable() {
    let mut sharp = app(UiMode::Advanced, Some(outcome(true)));
    // Results that match the study as it is now.
    let project = sharp.doc.project();
    let study = sharp.doc.active_study().unwrap().id;
    let mut current = results(Some(outcome(true)));
    current.study = study;
    current.inputs_hash = simplesim_core::run::study_inputs_hash(project, study).unwrap();
    sharp.results.set_results(current, &mut sharp.view);
    let project = sharp.doc.project().clone();
    let color_map = sharp.settings.color_map;
    sharp
        .results
        .sync(&project, &mut sharp.view, color_map, false);
    assert_eq!(shown_warning(&sharp), Some(UNRELIABLE));
    let Some(simplesim_core::assistant_ask::AskSubject::Results { warning, .. }) =
        sharp.results_subject()
    else {
        panic!("a results subject");
    };
    assert_eq!(warning.as_deref(), Some(UNRELIABLE));
    let smooth = app(UiMode::Advanced, Some(outcome(false)));
    assert_eq!(shown_warning(&smooth), None);
}
