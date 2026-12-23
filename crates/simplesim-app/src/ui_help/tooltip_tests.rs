//! Tests of the M9 tooltip entries (`more::TABLE`): real pointer hovers and F1 over the
//! editors, the Compare bar and the Results tab, and a scan that no old-style hover text
//! is left in the files the entries replaced.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use egui::{Context, Event, Modifiers, Pos2, RawInput, Rect, vec2};
use simplesim_core::run::{FeMesh, FixtureReaction, RunResults, SolveChecks};
use simplesim_core::{Dimension, Face, FaceId, FaceKind, Vec3};

use super::more::ids;
use super::*;
use crate::app::SimpleSimApp;
use crate::settings::UiSettings;

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 900.0))
}

/// A context whose tooltips show at once, as the existing hover test sets it up.
fn quick_context() -> Context {
    let ctx = Context::default();
    ctx.all_styles_mut(|s| {
        s.interaction.tooltip_delay = 0.0;
        s.interaction.show_tooltips_only_when_still = false;
    });
    ctx
}

fn texts(shape: &egui::Shape, out: &mut String) {
    match shape {
        egui::Shape::Text(t) => {
            out.push_str(t.galley.text());
            out.push('\n');
        }
        egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
        _ => {}
    }
}

/// One frame at time `time`, with the pointer at `pointer` and the extra `events`; the
/// text of everything drawn.
fn frame(
    ctx: &Context,
    time: f64,
    pointer: Option<Pos2>,
    events: Vec<Event>,
    body: &mut dyn FnMut(&mut egui::Ui),
) -> String {
    let mut all = events;
    if let Some(p) = pointer {
        all.insert(0, Event::PointerMoved(p));
    }
    let input = RawInput {
        screen_rect: Some(screen()),
        time: Some(time),
        events: all,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| body(ui));
    out.textures_delta.clear();
    let mut text = String::new();
    for clipped in &out.shapes {
        texts(&clipped.shape, &mut text);
    }
    text
}

/// Draws `body` until the layout settles, then rests the pointer on the anchor of `id` for
/// a while and returns the text drawn in the last frame (the tooltip, when there is one).
fn hover(ctx: &Context, id: UiId, body: &mut dyn FnMut(&mut egui::Ui)) -> String {
    for i in 0..3 {
        frame(ctx, f64::from(i) * 0.1, None, Vec::new(), body);
    }
    let at = anchor(ctx, id)
        .unwrap_or_else(|| panic!("{id} was not drawn"))
        .center();
    let mut text = String::new();
    for i in 0..12 {
        text = frame(ctx, 1.0 + f64::from(i) * 0.2, Some(at), Vec::new(), body);
    }
    text
}

fn f1() -> Event {
    Event::Key {
        key: egui::Key::F1,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn plane(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(0.0, 0.0, 0.0),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane {id}"),
    }
}

/// An app with the Force editor open on a valid entry, so its OK button is enabled.
fn app_with_force_editor() -> SimpleSimApp {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    crate::import::add_part(
        &mut app.doc,
        "bracket.step",
        b"x".to_vec(),
        vec![plane(1), plane(2)],
    )
    .unwrap();
    assert!(crate::editors::handle_action(
        &mut app,
        crate::actions::Action::AddForce
    ));
    let Some(crate::editors::Editor::Load(load)) = app.setup.editor.as_mut() else {
        panic!("the force editor did not open");
    };
    load.faces.insert(FaceId(1));
    load.value = "500".into();
    app
}

#[test]
fn hovering_ok_in_the_force_editor_shows_its_tooltip_and_f1_opens_the_loads_page() {
    let mut app = app_with_force_editor();
    let ctx = quick_context();
    let mut body = |ui: &mut egui::Ui| crate::editors::show(&mut app, ui);
    let shown = hover(&ctx, ids::EDITOR_OK_LOADS, &mut body);
    let expected = tooltip_text(ids::EDITOR_OK_LOADS, None, true).unwrap();
    for line in expected.lines() {
        assert!(shown.contains(line), "no '{line}' in:\n{shown}");
    }
    assert!(shown.contains(LEARN_MORE));
    assert_eq!(hovered_help_page(&ctx), Some("loads"));

    // F1 with the pointer still there opens the page.
    let at = anchor(&ctx, ids::EDITOR_OK_LOADS).unwrap().center();
    frame(&ctx, 5.0, Some(at), vec![f1()], &mut |ui| {
        app.shortcuts(ui.ctx());
        crate::editors::show(&mut app, ui);
    });
    assert!(app.help.is_open());
    assert_eq!(app.help.page(), "loads");
}

#[test]
fn ok_with_nothing_picked_is_greyed_and_says_why_not_the_table_text() {
    let mut app = app_with_force_editor();
    if let Some(crate::editors::Editor::Load(load)) = app.setup.editor.as_mut() {
        load.faces.clear();
    }
    let ctx = quick_context();
    let mut body = |ui: &mut egui::Ui| crate::editors::show(&mut app, ui);
    let shown = hover(&ctx, ids::EDITOR_OK_LOADS, &mut body);
    let table = tooltip_text(ids::EDITOR_OK_LOADS, None, true).unwrap();
    assert!(!shown.contains(table.lines().next().unwrap()), "{shown}");
}

fn bar_model() -> crate::compare::view::BarModel {
    crate::compare::view::BarModel {
        heading: None,
        studies: vec![
            (simplesim_core::StudyId(1), "Study 1".into(), true),
            (simplesim_core::StudyId(2), "Study 2".into(), true),
        ],
        plot: Plot::VonMises,
        plots: vec![Plot::VonMises, Plot::Displacement],
        scale: Some("Shared scale: 0 \u{2013} 210 MPa".into()),
        note: None,
        show_deformed: false,
        dark: false,
    }
}

#[test]
fn the_compare_bar_leave_button_shows_its_tooltip_and_f1_opens_the_compare_page() {
    let ctx = quick_context();
    let model = bar_model();
    let bar = Rect::from_min_size(Pos2::new(0.0, 100.0), vec2(1200.0, 32.0));
    let mut body = |ui: &mut egui::Ui| {
        crate::compare::view::bar_ui(ui, bar, &model);
    };
    let shown = hover(&ctx, ids::COMPARE_LEAVE, &mut body);
    assert!(
        shown.contains("Back to the single view (Esc, or Compare again)."),
        "{shown}"
    );
    assert!(shown.contains(LEARN_MORE));
    assert_eq!(hovered_help_page(&ctx), Some("compare"));
    // Each bar control has an entry with its own help page.
    for id in [
        ids::COMPARE_PLOT,
        ids::COMPARE_SCALE,
        ids::COMPARE_DEFORMED,
        ids::COMPARE_FIT,
    ] {
        assert!(anchor(&ctx, id).is_some(), "{id} not drawn");
    }
}

#[test]
fn with_tooltips_off_the_compare_bar_shows_nothing_but_f1_still_knows_the_page() {
    let ctx = quick_context();
    set_tooltips(&ctx, false);
    let model = bar_model();
    let bar = Rect::from_min_size(Pos2::new(0.0, 100.0), vec2(1200.0, 32.0));
    let mut body = |ui: &mut egui::Ui| {
        set_tooltips(ui.ctx(), false);
        crate::compare::view::bar_ui(ui, bar, &model);
    };
    let shown = hover(&ctx, ids::COMPARE_LEAVE, &mut body);
    assert!(!shown.contains("Back to the single view"), "{shown}");
    assert_eq!(hovered_help_page(&ctx), Some("compare"));
}

/// A run on one tet, enough for the Results tab to draw its buttons.
fn results() -> RunResults {
    RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        study: simplesim_core::StudyId(1),
        dimension: Dimension::Solid3d,
        inputs_hash: String::new(),
        mesh: Arc::new(FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [0.0, 10.0, 0.0],
                [0.0, 0.0, 10.0],
            ],
            tets: vec![[0, 1, 2, 3]],
            ..Default::default()
        }),
        displacement: vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]],
        stress: vec![[0.0; 6]; 4],
        strain: vec![[1.0e-4, 0.0, 0.0, 0.0, 0.0, 0.0]; 4],
        reactions: vec![FixtureReaction {
            fixture: simplesim_core::FixtureId(9),
            name: "Wall".into(),
            force: [0.0, 0.0, 500.0],
            moment: [0.0; 3],
            own: None,
        }],
        von_mises: vec![0.0, 10.0, 20.0, 30.0],
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0, 0.0, 500.0],
        applied_total: [0.0, 0.0, -500.0],
        checks: SolveChecks::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    }
}

#[test]
fn hovering_more_in_the_results_tab_shows_its_tooltip_and_f1_opens_the_results_page() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.results.set_results(results(), &mut app.view);
    app.results.refresh_hot_spots();
    let ctx = quick_context();
    crate::layout::results_extra::open_all_sections(&ctx);
    let mut body = |ui: &mut egui::Ui| crate::layout::results_extra::show(&mut app, ui);
    let shown = hover(&ctx, ids::RESULTS_MORE_SPOTS, &mut body);
    assert!(shown.contains("Show 5 more, up to 20."), "{shown}");
    assert!(shown.contains(LEARN_MORE));
    assert_eq!(hovered_help_page(&ctx), Some("results"));
    let at = anchor(&ctx, ids::RESULTS_MORE_SPOTS).unwrap().center();
    frame(&ctx, 5.0, Some(at), vec![f1()], &mut |ui| {
        app.shortcuts(ui.ctx());
        crate::layout::results_extra::show(&mut app, ui);
    });
    assert_eq!(app.help.page(), "results");
}

/// Hover texts left in the files the M9 entries replaced. Every one is a text that is data,
/// not a button's tooltip; the reason is given with each.
const ALLOWED: &[(&str, usize, &str)] = &[
    (
        "editors/orthotropic.rs",
        2,
        "each material property shows its own hint, which comes from the property table",
    ),
    (
        "diagram/graph.rs",
        2,
        "the graph's own note, and the read-out of the values under the pointer",
    ),
    (
        "layout/materials_tab.rs",
        1,
        "where a material's numbers come from (its own reference), not a button",
    ),
    (
        "layout/results_tab.rs",
        1,
        "the hint of each safety criterion in the choice list comes from the criterion",
    ),
];

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_hover_text_is_left_in_the_files_the_table_took_over() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    for dir in ["editors", "measure", "compare", "diagram"] {
        rust_files(&src.join(dir), &mut files);
    }
    for file in [
        "layout/materials_tab.rs",
        "layout/results_tab.rs",
        "layout/results_extra.rs",
    ] {
        files.push(src.join(file));
    }
    let mut seen_allowed = 0;
    for file in files {
        let name = file
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // Tests may use hover text freely; scan the code above the test module.
        if name.ends_with("tests.rs") || name.contains("_tests") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        let code = text.split("#[cfg(test)]").next().unwrap();
        let found = code.matches(".on_hover_text(").count() + code.matches(".on_hover_ui(").count();
        let allowed = ALLOWED
            .iter()
            .find(|(f, _, _)| *f == name)
            .map_or(0, |(_, n, _)| *n);
        seen_allowed += allowed;
        assert_eq!(
            found, allowed,
            "{name}: {found} on_hover_text calls, {allowed} allowed. Use ui_help::meta with an \
             entry in ui_help/more.rs, or add the file to ALLOWED with a reason."
        );
    }
    assert_eq!(seen_allowed, 6);
}
