#![allow(clippy::unwrap_used)]
//! The max/min pins and the hot-spot pin under a section view, on a solved cantilever
//! (needs Gmsh): a pin whose node the plane cuts away is not drawn, and comes back when
//! the section is off. The numbers stay in the lists.

use super::*;
use crate::diagram::tests::{cantilever, gmsh_ready};
use crate::testing::WaitForGmsh;
use crate::view3d::{ColorMap, SectionPlane};
use egui::{Context, RawInput, Rect, pos2, vec2};

/// Solves the cantilever and shows its von Mises plot in a view with the camera on the part.
fn shown(plot: Plot) -> Option<(crate::document::Document, ResultsPanel, ViewState)> {
    if !gmsh_ready() {
        return None;
    }
    let (doc, results) = cantilever();
    let mut view = ViewState::new();
    let mut panel = ResultsPanel::default();
    panel.set_results(results, &mut view);
    panel.plots_mut().select(plot);
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    let (centre, radius) = {
        let r = view.results().unwrap();
        let (lo, hi) = simplesim_core::run::bounds_of(&r.mesh.nodes).unwrap();
        (
            glam::Vec3::new(
                (0.5 * (lo[0] + hi[0])) as f32,
                (0.5 * (lo[1] + hi[1])) as f32,
                (0.5 * (lo[2] + hi[2])) as f32,
            ),
            (0.5 * ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2))
                .sqrt()) as f32,
        )
    };
    view.camera.fit(centre, radius, 4.0 / 3.0);
    Some((doc, panel, view))
}

/// How many shapes `draw` paints for the pins in a 800 x 600 area.
fn painted(pins: &maxmin::Extremes, view: &ViewState) -> usize {
    let ctx = Context::default();
    let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    let out = ctx.run_pass(RawInput::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        maxmin::draw(&painter, area, view, pins, false);
    });
    count_and_drop(out)
}

fn count_and_drop(out: egui::FullOutput) -> usize {
    let n = out.shapes.len();
    out.drop_without_applying_deltas();
    n
}

#[test]
fn a_pin_whose_node_the_section_cuts_away_is_not_drawn_and_returns_with_the_section_off() {
    let _idle = WaitForGmsh;
    let Some((_doc, panel, mut view)) = shown(Plot::Displacement) else {
        return;
    };
    let pins = panel.extremes().unwrap().clone();
    let results = view.results().unwrap().clone();
    let x_of = |node: usize| maxmin::node_point(&results, node, None).unwrap()[0];
    // The bar is fixed at x = 0: the displacement is largest at the free end (the max pin)
    // and zero at the wall (the min pin).
    assert!(
        x_of(pins.max.node) > 80.0,
        "max at x = {}",
        x_of(pins.max.node)
    );
    assert!(
        x_of(pins.min.node) < 20.0,
        "min at x = {}",
        x_of(pins.min.node)
    );

    let both = painted(&pins, &view);
    assert!(both > 0, "both pins are drawn without a section");
    assert_eq!(maxmin::visible_pins(&pins, &results, None, None).len(), 2);

    // Cut away the fixed half (x < 50): the min pin goes, the max pin stays.
    let plane = SectionPlane {
        axis: crate::view3d::Axis::X,
        offset: 50.0,
        flip: true,
    };
    view.section_on = true;
    view.section = plane;
    let shown_pins = maxmin::visible_pins(&pins, &results, None, view.section_plane());
    assert_eq!(shown_pins.len(), 1);
    assert_eq!(shown_pins[0].extreme, maxmin::Extreme::Max);
    let with_section = painted(&pins, &view);
    assert!(
        with_section > 0 && with_section < both,
        "one pin less: {with_section} of {both} shapes"
    );

    // The other side cut away: the max pin goes, the min pin stays.
    view.section.flip = false;
    let shown_pins = maxmin::visible_pins(&pins, &results, None, view.section_plane());
    assert_eq!(shown_pins.len(), 1);
    assert_eq!(shown_pins[0].extreme, maxmin::Extreme::Min);

    // Section off again: both come back.
    view.section_on = false;
    assert_eq!(painted(&pins, &view), both);
    // The number is still listed in the Results tab data, whatever the section does.
    assert!(pins.max.text.starts_with("Max "), "{}", pins.max.text);
}

#[test]
fn the_hot_spot_pin_follows_the_same_rule() {
    let _idle = WaitForGmsh;
    let Some((_doc, panel, mut view)) = shown(Plot::VonMises) else {
        return;
    };
    let results = panel.results().unwrap();
    let rows = hot_spots::list(
        results,
        panel.plots().current(),
        panel.criterion(),
        3,
        panel.hot_extreme(),
    )
    .unwrap();
    let row = &rows[0];
    assert!(row.spot.point[0] < 20.0, "the hottest spot is at the wall");
    let draw = |view: &ViewState| {
        let ctx = Context::default();
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        count_and_drop(ctx.run_pass(RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            hot_spots::draw_pin(&painter, area, view, row, false, false);
        }))
    };
    let plain = draw(&view);
    assert!(plain > 0, "the pin is drawn without a section");
    view.section_on = true;
    view.section = SectionPlane {
        axis: crate::view3d::Axis::X,
        offset: 50.0,
        flip: true,
    };
    assert_eq!(draw(&view), 0, "cut away: not drawn");
    view.section.flip = false;
    assert_eq!(draw(&view), plain, "kept side: drawn");
    view.section_on = false;
    assert_eq!(draw(&view), plain, "section off: drawn");
    // The row, with its value, is still in the list.
    assert!(!row.value.is_empty());
}
