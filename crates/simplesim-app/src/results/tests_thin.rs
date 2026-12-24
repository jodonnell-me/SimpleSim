//! The numbers on the result screens of shells and beams (0.9.6, issue #372), against the
//! results of the solver and against hand calculations.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use simplesim_core::beam_runs::{range, run_of, samples};
use simplesim_core::cross_section::SectionShape;
use simplesim_core::run::{RunControl, RunResults, von_mises};
use simplesim_core::stress::FosCriterion;
use simplesim_core::thin_results::{BeamQuantity, SheetSide};
use simplesim_core::{
    Beam, BeamId, BeamPoint, BeamPointId, Command, CrossSectionId, FixtureKind, ForceDirection,
    ForceDistribution, FrameId, LoadKind, Target, Vec3,
};

use super::ResultsPanel;
use super::thin_draw::{DrawnOn, SideShown, cap};
use crate::document::Document;
use crate::view3d::ViewState;

pub(super) fn apply(doc: &mut Document, command: Command) -> u64 {
    let made = doc.apply(command).unwrap().created;
    made.first().copied().unwrap_or_default()
}

pub(super) fn steel(doc: &mut Document) {
    let study = doc.active_study().unwrap().id;
    let materials = simplesim_core::materials::starter_materials();
    crate::layout::materials_tab::assign_material(doc, study, &materials[0]).unwrap();
}

/// A straight row of beams along X with a 20 wide, 40 high rectangle, standing on its
/// height. `hinged` puts hinges at both ends of the row. The points are held as `fixtures`
/// say, and a force acts on one point.
pub(super) fn row(
    at: &[f64],
    hinged: bool,
    fixtures: &[(u32, FixtureKind)],
    (loaded, force): (u32, [f64; 3]),
) -> (Document, FrameId) {
    let mut doc = Document::new();
    let section = CrossSectionId(apply(
        &mut doc,
        Command::AddCrossSection {
            name: "Rectangle 40 × 20".into(),
            shape: SectionShape::Rectangle {
                height: 40.0,
                width: 20.0,
            },
        },
    ));
    let points = (at.iter().enumerate())
        .map(|(i, x)| BeamPoint {
            id: BeamPointId(i as u32 + 1),
            position: Vec3::new(*x, 0.0, 0.0),
        })
        .collect();
    let beams = (1..at.len() as u32)
        .map(|i| Beam {
            id: BeamId(i),
            a: BeamPointId(i),
            b: BeamPointId(i + 1),
            section: Some(section),
            direction: None,
            hinge_a: hinged && i == 1,
            hinge_b: hinged && i + 1 == at.len() as u32,
            line: None,
        })
        .collect();
    let study = doc.active_study().unwrap().id;
    let frame = FrameId(apply(
        &mut doc,
        Command::AddFrame {
            name: "Frame 1".into(),
            points,
            beams,
            source: None,
            studies: vec![study],
        },
    ));
    steel(&mut doc);
    for (i, (point, kind)) in fixtures.iter().enumerate() {
        apply(
            &mut doc,
            Command::AddFixture {
                study,
                name: format!("Fixture {i}"),
                target: Target::BeamPoints {
                    frame,
                    points: vec![BeamPointId(*point)],
                },
                kind: kind.clone(),
            },
        );
    }
    apply(
        &mut doc,
        Command::AddLoad {
            study,
            name: "Force 1".into(),
            target: Target::BeamPoints {
                frame,
                points: vec![BeamPointId(loaded)],
            },
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(force[0], force[1], force[2]),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        },
    );
    (doc, frame)
}

pub(super) fn solve(doc: &Document) -> RunResults {
    let study = doc.active_study().unwrap().id;
    crate::run::solve_study(doc.project(), study, &RunControl::new()).unwrap()
}

/// The panel showing `results` as the window does.
pub(super) fn shown(
    doc: &Document,
    results: RunResults,
    advanced: bool,
) -> (ResultsPanel, ViewState) {
    let mut panel = ResultsPanel::new();
    let mut view = ViewState::new();
    panel.set_results(results, &mut view);
    panel.set_advanced(advanced);
    panel.sync(doc.project(), &mut view, Default::default(), false);
    (panel, view)
}

pub(super) fn close(a: f64, b: f64, share: f64) {
    assert!(
        (a - b).abs() <= share * b.abs().max(1e-9),
        "{a} against {b}"
    );
}

/// Cantilever, 300 N down at the end of 800 mm: M = P L = 240 000 N·mm at the held end,
/// stress M c / I = 240000 × 20 / (20 × 40³ / 12) = 45 MPa, shear 300 N all along.
#[test]
fn a_cantilever_shows_the_hand_calculation() {
    let (doc, frame) = row(
        &[0.0, 800.0],
        false,
        &[(1, FixtureKind::Fixed)],
        (2, [0.0, 0.0, -300.0]),
    );
    let results = solve(&doc);
    let thin = results.thin.clone().unwrap();
    let f = thin.frame(frame).unwrap();
    let run = run_of(f, BeamId(1), true).unwrap();
    let along = samples(f, &run);
    // The section's y is up: the part beyond a cut pulls it down, and the top is stretched.
    let moment = range(&along, BeamQuantity::MomentZ);
    close(moment.smallest, -240_000.0, 1e-6);
    assert_eq!(moment.smallest_at, 0.0);
    assert!(moment.largest.abs() < 1e-3);
    let shear = range(&along, BeamQuantity::ShearY);
    close(shear.smallest, -300.0, 1e-6);
    close(shear.largest, -300.0, 1e-6);
    assert!(
        along
            .iter()
            .all(|s| s.forces.pull == 0.0 && s.forces.torque == 0.0)
    );
    // Halfway the moment is half.
    let middle = along.iter().find(|s| (s.s - 400.0).abs() < 1e-9).unwrap();
    close(middle.forces.moment_z, -120_000.0, 1e-6);

    // The legend's highest is the true highest, and the probe there reads it.
    let highest = results.highest_von_mises();
    let (mut panel, view) = shown(&doc, results, false);
    let data = panel.current_plot_data().unwrap();
    close(data.max, 45.0, 0.01);
    assert_eq!(data.max, highest);
    assert_eq!(panel.legend_range()[1], highest);
    let pin = panel.extremes().unwrap().max.clone();
    let drawn = panel.thin_drawn().unwrap();
    assert!(matches!(drawn.on[pin.node], DrawnOn::Beam(_, _, at) if at == 0.0));
    let at = view.results().unwrap().mesh.nodes[pin.node];
    panel.set_probe(pin.node, at, None);
    assert_eq!(panel.probe().unwrap().text, panel.value_text(highest));
    // The list of hot spots starts with it.
    panel.refresh_hot_spots();
    let rows = panel.hot_rows().unwrap();
    assert_eq!(rows[0].spot.value, highest);
    assert!(rows[0].place.ends_with("from end a"), "{}", rows[0].place);
    // The beam is drawn with its real section: 20 wide (Y) and 40 high (Z).
    let span = |k: usize| {
        let all = (drawn.on.iter().zip(&drawn.view.mesh.nodes))
            .filter(|(on, _)| matches!(on, DrawnOn::Beam(..)))
            .map(|(_, p)| p[k]);
        all.clone().fold(f64::MIN, f64::max) - all.fold(f64::MAX, f64::min)
    };
    close(span(1), 20.0, 1e-9);
    close(span(2), 40.0, 1e-9);
    // And bent down by the calculated movement at its end.
    let tip = -(0..drawn.view.displacement.len())
        .filter(|&i| matches!(drawn.on[i], DrawnOn::Beam(_, _, at) if at == 800.0))
        .map(|i| drawn.view.displacement[i][2])
        .fold(f64::MAX, f64::min);
    let node = (panel.results().unwrap().displacement.iter())
        .map(|u| -u[2])
        .fold(0.0, f64::max);
    close(tip, node, 0.01);
}

/// 1000 N in the middle of 1000 mm on two supports, hinged: the shear steps from one side of
/// the load to the other, M = P L / 4 = 250 000 N·mm, none at the hinges, and the stress is
/// 250000 × 20 / 106666.7 = 46.875 MPa.
#[test]
fn a_load_in_the_middle_gives_a_step_and_hinges_no_moment() {
    let rollers = FixtureKind::Displacement {
        x: None,
        y: Some(0.0),
        z: Some(0.0),
        system: None,
    };
    let (doc, frame) = row(
        &[0.0, 500.0, 1000.0],
        true,
        &[(1, FixtureKind::Fixed), (3, rollers)],
        (2, [0.0, 0.0, -1000.0]),
    );
    let results = solve(&doc);
    let thin = results.thin.clone().unwrap();
    let f = thin.frame(frame).unwrap();
    // Asked for either beam, the run is both.
    for beam in [1, 2] {
        let run = run_of(f, BeamId(beam), true).unwrap();
        assert_eq!(run.pieces.len(), 2);
        assert_eq!(run.length, 1000.0);
        let along = samples(f, &run);
        let at_load: Vec<f64> = (along.iter())
            .filter(|s| (s.s - 500.0).abs() < 1e-9)
            .map(|s| s.forces.shear_y)
            .collect();
        assert_eq!(at_load.len(), 2, "a step has two values at one place");
        close(at_load[0], -500.0, 1e-6);
        close(at_load[1], 500.0, 1e-6);
        close(
            range(&along, BeamQuantity::MomentZ).largest,
            250_000.0,
            1e-6,
        );
        for end in [along.first(), along.last()] {
            assert_eq!(end.unwrap().forces.moment_z, 0.0, "hinge");
        }
    }
    assert_eq!(run_of(f, BeamId(1), false).unwrap().pieces.len(), 1);
    close(results.highest_von_mises(), 46.875, 0.01);
    let highest = results.highest_von_mises();
    let (panel, _) = shown(&doc, results, true);
    assert_eq!(panel.current_plot_data().unwrap().max, highest);
}

#[test]
fn the_end_of_every_cross_section_is_closed_with_its_area() {
    let (h, w, t) = (60.0, 40.0, 6.0);
    let shapes = [
        SectionShape::RoundBar { diameter: 40.0 },
        SectionShape::RoundTube {
            diameter: 50.0,
            wall: t,
        },
        SectionShape::Rectangle {
            height: h,
            width: w,
        },
        SectionShape::RectangularTube {
            height: h,
            width: w,
            wall: t,
        },
        SectionShape::ISection {
            height: h,
            width: w,
            web: t,
            flange: t,
        },
        SectionShape::Channel {
            height: h,
            width: w,
            web: t,
            flange: t,
        },
        SectionShape::Angle {
            height: h,
            width: w,
            thickness: t,
        },
        SectionShape::TSection {
            height: h,
            width: w,
            web: t,
            flange: t,
        },
    ];
    for shape in shapes {
        // With points along the sides, as the outlines of the results have them.
        let outline = shape.outline(24);
        let split = |l: &Vec<[f64; 2]>| -> Vec<[f64; 2]> {
            (0..l.len())
                .flat_map(|i| {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    [a, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]]
                })
                .collect()
        };
        let loops: Vec<_> = std::iter::once(&outline.outer)
            .chain(outline.inner.as_ref())
            .map(split)
            .collect();
        let area = |l: &[[f64; 2]]| {
            let twice: f64 = (0..l.len())
                .map(|i| {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    a[0] * b[1] - a[1] * b[0]
                })
                .sum();
            twice.abs() / 2.0
        };
        let wanted = area(&loops[0]) - loops.get(1).map_or(0.0, |l| area(l));
        let flat: Vec<[f64; 2]> = loops.iter().flatten().copied().collect();
        let got: f64 = (cap(&loops).iter())
            .map(|t| area(&t.map(|i| flat[i])))
            .sum();
        assert!(
            (got - wanted).abs() < 1e-6 * wanted,
            "{shape:?}: {got} of {wanted}"
        );
    }
}

/// A flat strip 100 × 40 × 2 as a shell, one short edge held, a force at the other.
pub(super) fn strip(force: [f64; 3]) -> Document {
    let mut doc = Document::new();
    let bytes =
        simplesim_mesh::testing::cad_of_script("Rectangle(1) = {0,0,0, 100,40};", "step").unwrap();
    let cad = simplesim_mesh::read_cad("strip.step", &bytes).unwrap();
    let mut app = crate::app::SimpleSimApp::with_settings(Default::default());
    let mut choice = crate::import_window::BodiesChoice::of_file("strip.step".into(), bytes, cad);
    choice.surfaces.as_mut().unwrap().thickness = "2".into();
    crate::import_window::apply(&mut app, choice);
    std::mem::swap(&mut doc, &mut app.doc);
    steel(&mut doc);
    let study = doc.active_study().unwrap().id;
    let part = doc.project().parts[0].clone();
    let edge_at = |x: f64| {
        let shell = part.shell.as_ref().unwrap();
        *(shell.edges.iter())
            .find(|id| {
                let e = part.edges.iter().find(|e| e.id == **id).unwrap();
                (e.midpoint.x - x).abs() < 1e-6
            })
            .unwrap()
    };
    let on = |x| Target::PartEdges {
        part: part.id,
        edges: vec![edge_at(x)],
    };
    apply(
        &mut doc,
        Command::AddFixture {
            study,
            name: "Fixed 1".into(),
            target: on(0.0),
            kind: FixtureKind::Fixed,
        },
    );
    apply(
        &mut doc,
        Command::AddLoad {
            study,
            name: "Force 1".into(),
            target: on(100.0),
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(force[0], force[1], force[2]),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        },
    );
    doc
}

/// Every drawn corner of a sheet has the value of the chosen side of the solver's result,
/// and the plot's highest is the largest of those.
fn drawn_values_are_the_solvers(panel: &ResultsPanel, results: &RunResults, side: SideShown) {
    let drawn = panel.thin_drawn().unwrap();
    let shell = &results.thin.as_ref().unwrap().shells[0];
    let of = |v: &simplesim_core::thin_results::SheetValue| match side {
        SideShown::Highest => v.highest().1,
        SideShown::Top => v.von_mises(SheetSide::Top),
        SideShown::Middle => v.von_mises(SheetSide::Middle),
        SideShown::Bottom => v.von_mises(SheetSide::Bottom),
    };
    for (i, on) in drawn.on.iter().enumerate() {
        if matches!(on, DrawnOn::Sheet(..)) {
            let node = drawn.node_of[i];
            let value = shell.values.iter().find(|v| v.node == node).unwrap();
            assert_eq!(drawn.data.values[i], of(value));
        }
    }
    let most = shell.values.iter().map(of).fold(0.0, f64::max);
    assert_eq!(drawn.data.max, most);
}

/// The values near the middle of the strip.
fn middle(results: &RunResults) -> Vec<(f64, f64, f64)> {
    let shell = &results.thin.as_ref().unwrap().shells[0];
    (shell.values.iter())
        .filter(|v| {
            let p = results.mesh.nodes[v.node];
            (p[0] - 50.0).abs() < 4.0 && (p[1] - 20.0).abs() < 4.0
        })
        .map(|v| {
            let x = results.mesh.nodes[v.node][0];
            (x, v.top[0], v.bottom[0])
        })
        .collect()
}

/// Bending: σ = 6 P (L − x) / (b t²), the top stretched and the bottom pushed alike.
#[test]
fn a_bent_plate_has_top_opposite_to_bottom() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    let doc = strip([0.0, 0.0, -10.0]);
    let results = solve(&doc);
    let values = middle(&results);
    assert!(!values.is_empty());
    for (x, top, bottom) in values {
        close(top, 6.0 * 10.0 * (100.0 - x) / (40.0 * 4.0), 0.03);
        close(bottom, -top, 0.01);
    }
    let (mut panel, _) = shown(&doc, results.clone(), true);
    for side in SideShown::ALL {
        panel.set_side(side);
        drawn_values_are_the_solvers(&panel, &results, side);
    }
    panel.set_side(SideShown::Top);
    let top = panel.current_plot_data().unwrap().max;
    assert!(panel.legend_title().ends_with("top side"));
    panel.set_side(SideShown::Bottom);
    close(panel.current_plot_data().unwrap().max, top, 0.01);
    // The middle of a bent sheet has almost no stress away from its edges.
    for v in &results.thin.as_ref().unwrap().shells[0].values {
        let p = results.mesh.nodes[v.node];
        if (p[0] - 50.0).abs() < 4.0 && (p[1] - 20.0).abs() < 4.0 {
            assert!(v.von_mises(SheetSide::Middle) < 0.05 * v.von_mises(SheetSide::Top));
        }
    }
    panel.set_side(SideShown::Middle);
    assert!(panel.current_plot_data().unwrap().max < top);
    // Simple mode has no list: it shows the higher side, whatever was chosen.
    panel.set_advanced(false);
    assert_eq!(panel.effective_side(), SideShown::Highest);
    assert!(panel.legend_title().ends_with("highest of both sides"));
    drawn_values_are_the_solvers(&panel, &results, SideShown::Highest);
}

/// Pulled in its plane: σ = P / (b t) = 1000 / 80 = 12.5 MPa on both sides.
#[test]
fn a_pulled_sheet_has_the_same_stress_on_both_sides() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    let doc = strip([1000.0, 0.0, 0.0]);
    let results = solve(&doc);
    for (_, top, bottom) in middle(&results) {
        close(top, 12.5, 0.02);
        close(bottom, top, 1e-6);
    }
    let shell = &results.thin.as_ref().unwrap().shells[0];
    for v in &shell.values {
        close(
            v.von_mises(SheetSide::Top),
            v.von_mises(SheetSide::Bottom),
            1e-5,
        );
        assert_eq!(v.von_mises(SheetSide::Top), von_mises(&v.top));
    }
}

/// The report of a beam: the plots table has the true highest, the graphs come only in
/// Advanced mode, and the pictures are drawn. `SIMPLESIM_SCREENSHOT_DIR` keeps the PDF.
#[test]
fn the_report_of_beams_has_the_true_highest_and_graphs_in_advanced_mode() {
    let (doc, _) = row(
        &[0.0, 500.0, 1000.0],
        false,
        &[(1, FixtureKind::Fixed), (3, FixtureKind::Fixed)],
        (2, [0.0, 100.0, -1000.0]),
    );
    let project = doc.project();
    let study = doc.active_study().unwrap().id;
    let results = solve(&doc);
    let criterion = FosCriterion::default();
    let stat = simplesim_report::plot_stats(
        project,
        &results,
        &simplesim_core::report::ReportPlot::VonMises,
        criterion,
    )
    .unwrap();
    assert_eq!(
        stat.max,
        simplesim_report::text::number(results.highest_von_mises())
    );
    let blocks = |advanced| {
        let input = simplesim_report::ReportInput {
            project,
            study,
            results: Some(&results),
            pictures: Default::default(),
            logo: None,
            date: String::new(),
            criterion,
            results_stale: false,
            advanced,
        };
        simplesim_report::build(&input).unwrap().blocks
    };
    let graphs = |blocks: Vec<simplesim_report::model::Block>| {
        (blocks.iter())
            .filter(|b| matches!(b, simplesim_report::model::Block::Graph { .. }))
            .count()
    };
    assert_eq!(graphs(blocks(false)), 0);
    // One straight row: shear and bending moment, each along y and z.
    assert_eq!(graphs(blocks(true)), 2);
    if crate::screenshot::headless_device().is_err() {
        eprintln!("skipped the pictures: no renderer");
        return;
    }
    let written = crate::report_pictures::write(&crate::report_pictures::Request {
        project,
        study,
        results: Some(Arc::new(results)),
        camera: None,
        logo: None,
        criterion,
        results_stale: false,
        advanced: true,
    })
    .unwrap();
    assert!(written.notes.is_empty(), "{:?}", written.notes);
    if let Some(dir) = std::env::var_os("SIMPLESIM_SCREENSHOT_DIR") {
        let path = std::path::Path::new(&dir).join("beam-report.pdf");
        std::fs::write(path, &written.pdf).unwrap();
    }
}

/// The report of a sheet has its pictures, and no graphs without beams.
#[test]
fn the_report_of_a_sheet_has_its_pictures() {
    if !simplesim_mesh::is_available() || crate::screenshot::headless_device().is_err() {
        eprintln!("skipped: no Gmsh or no renderer");
        return;
    }
    let doc = strip([0.0, 0.0, -10.0]);
    let results = solve(&doc);
    let written = crate::report_pictures::write(&crate::report_pictures::Request {
        project: doc.project(),
        study: doc.active_study().unwrap().id,
        results: Some(Arc::new(results)),
        camera: None,
        logo: None,
        criterion: FosCriterion::default(),
        results_stale: false,
        advanced: true,
    })
    .unwrap();
    assert!(written.notes.is_empty(), "{:?}", written.notes);
    if let Some(dir) = std::env::var_os("SIMPLESIM_SCREENSHOT_DIR") {
        let path = std::path::Path::new(&dir).join("sheet-report.pdf");
        std::fs::write(path, &written.pdf).unwrap();
    }
}
