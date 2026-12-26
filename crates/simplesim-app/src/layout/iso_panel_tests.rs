//! Tests of the Iso / clip panel for 2D studies: the Lines choice through real egui events,
//! and the lines of a real run read back through the mesh.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use egui::{Context, Event, Modifiers, Pos2, Rect, vec2};
use simplesim_core::run::{RunControl, RunResults, study_inputs_hash};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{Dimension, StudyId};

use super::*;
use crate::results::Plot;
use crate::settings::UiSettings;
use crate::view3d::ColorMap;
use crate::view3d::iso::IsoMode;

/// Plane-stress results on the two Tri6 elements of `surface2d`, with a different stress at
/// every node, set as the shown results of a fresh app.
fn app_with_2d_results() -> SimpleSimApp {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let study = app.doc.active_study().unwrap().id;
    let mesh = crate::view3d::surface2d::tests::two_tri6();
    let frame = mesh.plane.unwrap();
    let n = mesh.nodes.len();
    let stress: Vec<[f64; 6]> = (0..n)
        .map(|i| frame.stress_to_world([10.0 * i as f64, 0.0, 0.0, 0.0]))
        .collect();
    let results = RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        strain: Vec::new(),
        reactions: Vec::new(),
        dimension: Dimension::PlaneStress { thickness: 1.0 },
        study,
        inputs_hash: study_inputs_hash(app.doc.project(), study).unwrap(),
        displacement: vec![[0.0; 3]; n],
        von_mises: stress.iter().map(simplesim_core::run::von_mises).collect(),
        stress,
        mesh: Arc::new(mesh),
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: Default::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    };
    app.results.set_results(results, &mut app.view);
    app.results
        .sync(app.doc.project(), &mut app.view, ColorMap::Viridis, false);
    assert!(app.view.results().is_some_and(|r| r.mesh.is_2d()));
    app
}

fn area() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))
}

/// One frame of the panel; returns the centre of the text `wanted` if it was drawn.
fn frame(ctx: &Context, app: &mut SimpleSimApp, events: Vec<Event>, wanted: &str) -> Option<Pos2> {
    let input = egui::RawInput {
        screen_rect: Some(area()),
        events,
        ..Default::default()
    };
    let mut found = None;
    let mut out = ctx.run_ui(input, |ui| show(app, ui.ctx(), area()));
    for clipped in &out.shapes {
        if let egui::epaint::Shape::Text(t) = &clipped.shape
            && t.galley.text() == wanted
        {
            found = Some(t.visual_bounding_rect().center());
        }
    }
    out.textures_delta.clear();
    found
}

fn click(ctx: &Context, app: &mut SimpleSimApp, text: &str) {
    let at = (0..4)
        .find_map(|_| frame(ctx, app, vec![], text))
        .unwrap_or_else(|| panic!("'{text}' is not drawn"));
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(ctx, app, vec![Event::PointerMoved(at)], text);
    frame(ctx, app, vec![Event::PointerMoved(at), button(true)], text);
    frame(ctx, app, vec![Event::PointerMoved(at), button(false)], text);
    frame(ctx, app, vec![], text);
}

#[test]
fn choosing_lines_in_a_2d_study_draws_lines_at_the_level() {
    let mut app = app_with_2d_results();
    let ctx = Context::default();
    toggle(&mut app);
    assert_eq!(app.view.iso().mode, IsoMode::AtOrAbove);
    // Mid level of the range.
    let level = app.view.iso().level;
    assert!(app.view.iso_overlay.as_ref().unwrap().lines.is_empty());
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![], "Lines at the level");
    }
    click(&ctx, &mut app, "Lines at the level");
    assert_eq!(app.view.iso().mode, IsoMode::Lines);
    assert_eq!(app.view.iso().level, level);
    let lines = &app.view.iso_overlay.as_ref().unwrap().lines;
    assert!(!lines.is_empty(), "no lines at the mid level");
    assert!(app.view.iso_problem.is_none());
    // The plot itself is whole: both elements are still drawn.
    assert_eq!(app.view.results().unwrap().mesh.tris.len(), 2);
}

#[test]
fn the_panel_tells_when_the_level_has_no_line_and_when_lines_are_not_drawn() {
    let mut app = app_with_2d_results();
    toggle(&mut app);
    let range = app.view.results().unwrap().range;
    app.view.set_iso(IsoState {
        mode: IsoMode::Lines,
        level: range[1] + 1.0,
    });
    assert!(app.view.iso_overlay.as_ref().unwrap().lines.is_empty());
    let model = |app: &SimpleSimApp| Model {
        state: app.view.iso(),
        range,
        two_d: true,
        problem: app.view.iso_problem.clone(),
        counts: None,
        big: false,
        lines: app.view.iso_overlay.as_ref().map(|o| o.lines.len()),
    };
    let texts = |m: &Model| {
        let ctx = Context::default();
        let mut text = String::new();
        for pass in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                contents(ui, m, &|v| format!("{v}"));
            });
            if pass == 1 {
                for clipped in &out.shapes {
                    if let egui::epaint::Shape::Text(t) = &clipped.shape {
                        text.push_str(t.galley.text());
                        text.push('\n');
                    }
                }
            }
            out.textures_delta.clear();
        }
        text
    };
    let text = texts(&model(&app));
    assert!(text.contains("No line at this level"), "{text}");
    // Inside the range the note is the plain one.
    app.view.set_iso(IsoState {
        mode: IsoMode::Lines,
        level: 0.5 * (range[0] + range[1]),
    });
    let text = texts(&model(&app));
    assert!(!text.contains("No line at this level"), "{text}");
    assert!(text.contains("original shape"), "{text}");
    // The spun view is a 3D mesh: the panel gives the reason.
    let mut spun = app_with_2d_results();
    spun.view.set_results(Some(crate::view3d::ResultsView {
        mesh: Arc::new(crate::view3d::scene::test_data::two_tets()),
        ..app.view.results().unwrap().clone()
    }));
    spun.view.set_iso(IsoState {
        mode: IsoMode::Lines,
        level: 2.0,
    });
    assert!(spun.view.iso_overlay.is_none());
    let text = texts(&model(&spun));
    assert!(text.contains("flat 2D view"), "{text}");
}

/// The lines of a real run (a plate with a hole, plane stress, quadratic elements): every
/// end of every line has the level when read back through the sub-triangles that
/// `iso_lines` uses, to round-off. Through the full Tri6 shape functions the value is
/// close but not equal (the sub-triangles are straight-sided).
#[test]
fn the_lines_of_a_real_run_read_back_at_the_level() {
    if !simplesim_mesh::is_available() {
        assert!(
            !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
            "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
        );
        eprintln!("SKIPPED: the Gmsh library is not available");
        return;
    }
    let _gmsh = crate::testing::WaitForGmsh;
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plate-2d.ssim");
    let doc = crate::document::Document::open(&path).unwrap();
    let study: StudyId = doc.active_study().unwrap().id;
    let results = crate::run::solve_study(doc.project(), study, &RunControl::new()).unwrap();
    assert!(results.mesh.is_2d() && results.mesh.is_quadratic());
    let view = crate::results::plots::build_view(
        &results,
        Plot::VonMises,
        FosCriterion::VonMises,
        ColorMap::Viridis,
    )
    .unwrap();
    let [lo, hi] = view.range;
    let mesh = &results.mesh;
    let locator = simplesim_core::results_sampling::Locator::new(mesh, &results.dimension);
    let mut total = 0;
    for share in [0.2, 0.5, 0.8] {
        let level = lo + share * (hi - lo);
        let (_, overlay) = crate::view3d::iso::apply(
            &view,
            IsoState {
                mode: IsoMode::Lines,
                level,
            },
            &mut None,
        )
        .unwrap();
        let lines = overlay.unwrap().lines;
        assert!(!lines.is_empty(), "no lines at {share} of the range");
        for p in lines.iter().flatten() {
            let v = linear_pieces_value(mesh, &view.values, *p)
                .unwrap_or_else(|| panic!("{p:?} is in no element"));
            assert!(
                (v - level).abs() <= 1e-9 * (hi - lo),
                "{p:?}: {v} instead of {level}"
            );
            // The full quadratic interpolation differs only by the curvature of the field
            // inside an element: a small share of the range.
            if let Some(q) = locator.locate(*p) {
                let full = q.value(&view.values);
                assert!(
                    (full - level).abs() < 0.05 * (hi - lo),
                    "{p:?}: {full} against {level}"
                );
            }
            total += 1;
        }
    }
    assert!(total > 20);
    // A level outside the range: no lines.
    for level in [lo - 1.0, hi + 1.0] {
        let (_, overlay) = crate::view3d::iso::apply(
            &view,
            IsoState {
                mode: IsoMode::Lines,
                level,
            },
            &mut None,
        )
        .unwrap();
        assert!(overlay.unwrap().lines.is_empty());
    }
}

/// The value at `p` read through the straight-sided pieces a Tri6 is split into (corner and
/// mid-edge nodes), by barycentric weights; `None` when `p` is in no piece.
fn linear_pieces_value(
    mesh: &simplesim_core::run::FeMesh,
    values: &[f64],
    p: [f64; 3],
) -> Option<f64> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    for (e, c) in mesh.tris.iter().enumerate() {
        let m = mesh.tri_mid[e];
        let pieces = [
            [c[0], m[0], m[2]],
            [c[1], m[1], m[0]],
            [c[2], m[2], m[1]],
            [m[0], m[1], m[2]],
        ];
        for t in pieces {
            let [a, b, d] = t.map(|i| mesh.nodes[i]);
            let (v0, v1, v2) = (sub(b, a), sub(d, a), sub(p, a));
            let (d00, d01, d11) = (dot(v0, v0), dot(v0, v1), dot(v1, v1));
            let (d20, d21) = (dot(v2, v0), dot(v2, v1));
            let denom = d00 * d11 - d01 * d01;
            if denom.abs() < 1e-30 {
                continue;
            }
            let wb = (d11 * d20 - d01 * d21) / denom;
            let wd = (d00 * d21 - d01 * d20) / denom;
            let wa = 1.0 - wb - wd;
            let eps = -1e-9;
            if wa >= eps && wb >= eps && wd >= eps {
                return Some(wa * values[t[0]] + wb * values[t[1]] + wd * values[t[2]]);
            }
        }
    }
    None
}
