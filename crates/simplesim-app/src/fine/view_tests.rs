//! Window tests of the fine model's results (issue #358): the grey part and the switch, the
//! table, side by side, the cut check warning, out-of-date results and the assistant.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use simplesim_core::stress::FosCriterion;
use simplesim_core::{Command, DisplayUnits, ElementOrder, Quantity, SuggestedChange};
use simplesim_solver::FullRunKind;

use super::tests::*;
use super::{side, table, view};
use crate::editors::Editor;
use crate::parts_window_tests::gmsh;
use crate::results::Freshness;
use crate::results::picked::sig3;
use crate::results::plots::Plot;
use crate::testing::WaitForGmsh;

#[test]
fn the_switch_shows_the_full_run_with_the_same_plot_and_scale() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    // Plates start at draft quality: here the study's own run drives the fine model.
    set_element(&mut w, ElementOrder::Quadratic);
    run_study(&mut w);
    // A study without a fine model: nothing new is drawn.
    assert!(w.app.view.context.is_none() && w.app.view.marked_faces.is_empty());
    assert!(!w.shows(view::FINE_AREA) && !w.shows(view::FULL_PART));
    let study_results = Arc::clone(w.app.results.results_arc().unwrap());

    let id = add(&mut w, box_at_hole(20.0));
    run_fine(&mut w, id);
    w.frames(3);
    let stored = w.app.fine.results(id).unwrap().clone();
    assert!(Arc::ptr_eq(
        w.app.results.results_arc().unwrap(),
        &stored.results
    ));
    assert!(Arc::ptr_eq(
        w.app.view.context.as_ref().unwrap(),
        stored.full.as_ref().unwrap()
    ));
    assert!(w.shows(view::FINE_AREA) && w.shows(view::FULL_PART));
    w.app.results.select(Plot::Displacement);
    w.frames(2);
    let scale = w.app.view.deform_scale;

    w.click(view::FULL_PART);
    w.frames(3);
    let full = stored.full.as_ref().unwrap();
    assert!(Arc::ptr_eq(w.app.results.results_arc().unwrap(), full));
    assert!(Arc::ptr_eq(full, &study_results), "the study's own run");
    assert_eq!(w.app.results.freshness(), Freshness::Current);
    assert!(w.app.view.context.is_none() && w.app.view.marked_faces.is_empty());
    assert!(w.app.results.fine_area().is_none());
    assert_eq!(w.app.results.plots().current(), Plot::Displacement);
    assert_eq!(w.app.view.deform_scale, scale);
    assert!(w.shows("Showing: full run of the study"));
    assert!(!w.shows(view::HIGH_QUALITY_RUN));

    w.click(view::FINE_AREA);
    w.frames(3);
    assert!(Arc::ptr_eq(
        w.app.results.results_arc().unwrap(),
        &stored.results
    ));
    assert_eq!(w.app.view.deform_scale, scale);
    // The tree's "Results" row is the way back to the study.
    w.click("Results");
    w.frames(3);
    assert!(w.app.results.fine_model().is_none() && w.app.view.context.is_none());
    assert!(!w.shows(view::FULL_PART));
}

#[test]
fn the_table_has_the_numbers_of_the_run_in_the_units_and_by_the_criterion() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    let id = add(&mut w, box_at_hole(20.0));
    run_fine(&mut w, id);
    w.frames(3);
    let outcome = Arc::clone(&w.app.fine.results(id).unwrap().outcome);
    let numbers = &outcome.numbers;
    for units in [DisplayUnits::MmNMpa, DisplayUnits::Ips] {
        w.app.doc.apply(Command::SetDisplayUnits { units }).unwrap();
        w.frames(3);
        for criterion in [FosCriterion::VonMises, FosCriterion::Tresca] {
            w.app.results.set_criterion(criterion);
            w.frames(2);
            let (rows, why) = table::rows(&outcome, criterion, units);
            assert_eq!(why, None);
            let stress = |v: f64| sig3(units.to_display(Quantity::Stress, v));
            let length = |v: f64| sig3(units.to_display(Quantity::Length, v));
            let value = |a: Option<simplesim_core::fine_results::AtPlace>| a.unwrap().value;
            assert_eq!(rows[0].full, stress(value(numbers.highest_stress.full)));
            assert_eq!(rows[0].fine, stress(value(numbers.highest_stress.fine)));
            let safety = numbers.safety_by(criterion).unwrap();
            let safety = safety.values.as_ref().unwrap();
            assert_eq!(rows[1].full, sig3(value(safety.full)));
            assert_eq!(rows[1].fine, sig3(value(safety.fine)));
            assert_eq!(
                rows[2].fine,
                length(value(numbers.largest_displacement.fine))
            );
            let percent = numbers.highest_stress.percent().unwrap();
            assert!(
                rows[0]
                    .difference
                    .starts_with(if percent > 0.0 { "+" } else { "\u{2212}" })
            );
            // What the table says is on screen.
            for row in &rows {
                w.find(&row.label);
                w.find(&row.fine);
            }
            assert!(w.shows(&format!("Factor of safety by: {}", criterion.label())));
        }
    }
    // A criterion the material has no strength for: a dash and the plain reason.
    w.app.results.set_criterion(FosCriterion::MohrCoulomb);
    w.frames(3);
    let (rows, why) = table::rows(&outcome, FosCriterion::MohrCoulomb, DisplayUnits::MmNMpa);
    assert_eq!(rows[1].fine, "\u{2013}");
    assert!(w.shows(&why.unwrap()));
    // The measured difference at the cut and the limit always show.
    let model = w.app.doc.project().fine_model(id).unwrap().1.clone();
    let text = simplesim_core::fine_results::CutCheck::difference_text(
        outcome.cut_check.difference,
        &model,
    );
    assert!(w.shows(&format!("Difference at the cut: {text} % (limit 5 %)")));
}

#[test]
fn a_draft_studys_high_quality_run_is_never_shown_as_the_studys() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    set_element(&mut w, ElementOrder::Linear);
    run_study(&mut w);
    let own = Arc::clone(w.app.results.results_arc().unwrap());
    let id = add(&mut w, box_at_hole(20.0));
    run_fine(&mut w, id);
    w.frames(3);
    let stored = w.app.fine.results(id).unwrap().clone();
    assert_eq!(stored.full_run, FullRunKind::HighQuality);
    w.click(view::FULL_PART);
    w.frames(3);
    let full = stored.full.unwrap();
    assert!(Arc::ptr_eq(w.app.results.results_arc().unwrap(), &full));
    assert!(w.shows("Showing: full run at high quality"));
    assert!(w.shows("These are not the results of the study"));
    assert!(w.shows("Full run,\nhigh quality"));
    assert_eq!(w.app.export_stem(), "Untitled full run for Fine model 1");
    // The study's results are still the draft ones.
    let study = study_id(&w);
    assert!(Arc::ptr_eq(&w.app.store.get(study).unwrap().results, &own));
    side::open(&mut w.app, id);
    w.frames(3);
    assert!(w.shows(side::HIGH_QUALITY_PANE) && !w.shows("Full run, in the area"));
    w.app.compare.leave();
    w.click("Results");
    w.frames(3);
    assert!(Arc::ptr_eq(w.app.results.results_arc().unwrap(), &own));
    assert!(!w.shows(view::HIGH_QUALITY_RUN) && !w.shows("Full run,\nhigh quality"));
    assert!(!w.shows("Showing: full run"));
}

#[test]
fn out_of_date_results_are_not_shown_in_any_view_until_undo() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    let id = add(&mut w, box_at_hole(20.0));
    run_fine(&mut w, id);
    w.frames(3);
    for full_part in [false, true] {
        w.app.fine.full_part = full_part;
        w.frames(3);
        toggle_load(&mut w, true);
        assert_eq!(w.app.results.freshness(), Freshness::OutOfDate);
        assert!(!w.app.view.showing_results(), "full part {full_part}");
        assert!(w.app.view.context.is_none() && w.app.view.marked_faces.is_empty());
        assert!(w.shows(super::OUT_OF_DATE) && w.shows(": out of date"));
        assert!(!w.shows("Showing: "));
        assert!(!w.shows("Difference at the cut") && !w.shows(table::SIDE_BY_SIDE));
        w.app.undo();
        w.frames(3);
        assert_eq!(w.app.results.freshness(), Freshness::Current);
        assert!(w.app.view.showing_results());
    }
    // Side by side closes when a change comes, and does not open again by itself.
    w.app.fine.full_part = false;
    side::open(&mut w.app, id);
    w.frames(3);
    assert!(w.app.compare.is_on());
    toggle_load(&mut w, true);
    assert!(!w.app.compare.is_on());
    assert_eq!(w.app.status_note, side::CLOSED_STALE);
    side::open(&mut w.app, id);
    assert!(!w.app.compare.is_on(), "no side by side of old results");
    w.app.undo();
    w.frames(3);
    assert!(!w.app.compare.is_on());
    // Closed by the user, then stale: nothing happens.
    side::open(&mut w.app, id);
    w.frames(3);
    w.app.compare.leave();
    toggle_load(&mut w, true);
    assert!(!w.app.compare.is_on() && !w.app.view.showing_results());
    w.app.undo();
    w.frames(3);
    // The study deleted: nothing of its fine model stays.
    side::open(&mut w.app, id);
    w.frames(3);
    let study = study_id(&w);
    w.app.doc.apply(Command::Delete { id: study.0 }).unwrap();
    w.frames(3);
    assert!(!w.app.compare.is_on());
    assert!(w.app.results.fine_model().is_none() && w.app.view.context.is_none());
    assert!(!w.shows(view::FINE_AREA));
}

#[test]
fn side_by_side_shows_the_same_place_with_one_scale_and_reads_one_point() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    // Plates start at draft quality: here the study's own run drives the fine model.
    set_element(&mut w, ElementOrder::Quadratic);
    let id = add(&mut w, box_at_hole(20.0));
    run_fine(&mut w, id);
    w.frames(3);
    w.click(&format!(
        "{} {}",
        egui_phosphor::regular::SIDEBAR,
        table::SIDE_BY_SIDE
    ));
    w.frames(3);
    assert!(w.app.compare.is_on());
    assert!(w.shows(side::FULL_PANE) && w.shows(side::FINE_PANE));
    let panes = &w.app.compare.panes;
    assert_eq!(panes.len(), 2);
    // The full run is drawn in the box only: its pane is about the size of the other.
    let (full, fine) = (panes[0].bounds().unwrap(), panes[1].bounds().unwrap());
    assert!((full.1 - fine.1).abs() < 0.2 * fine.1, "{full:?} {fine:?}");
    let [lo, hi] = w.app.compare.shared_range.unwrap();
    for pane in panes {
        let data = pane.data.as_ref().unwrap();
        assert!(lo <= data.min && data.max <= hi);
    }
    let whole = w.app.fine.results(id).unwrap().full.as_ref().unwrap();
    assert!(
        panes[0].data.as_ref().unwrap().min
            >= whole.von_mises.iter().fold(f64::MAX, |m, v| m.min(*v))
    );
    // A point on the hole is read in both.
    w.app.compare.probe_point([50.0, 33.0, 5.0]);
    let line = w.app.compare.probe_line().unwrap();
    assert!(
        line.starts_with("1: ") && line.contains("2: ") && !line.contains('\u{2014}'),
        "{line}"
    );
    // Leaving works with one study, by the toolbar as by Esc.
    w.click("\u{eab6} Compare");
    w.frames(3);
    assert!(!w.app.compare.is_on());
    assert!(w.app.view.showing_results() && w.app.results.fine_area() == Some(id));
}

#[test]
fn a_failed_cut_check_is_marked_and_making_the_area_larger_is_one_undo_step() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    let id = add(&mut w, box_at_hole(20.0));
    run_fine(&mut w, id);
    w.frames(3);
    assert!(
        super::cut_warning(&w.app, id).is_some(),
        "this box is too close"
    );
    let outcome = Arc::clone(&w.app.fine.results(id).unwrap().outcome);
    let model = w.app.doc.project().fine_model(id).unwrap().1.clone();
    let failing: Vec<_> = outcome.cut_check.failing(&model).map(|f| f.face).collect();
    assert_eq!(
        w.app.view.marked_faces.iter().copied().collect::<Vec<_>>(),
        failing
    );
    assert!(w.shows(view::MARK_LABEL));
    // A warning sign in the tree, not a tick.
    assert!(w.shows(egui_phosphor::regular::WARNING));

    w.click(table::MAKE_LARGER);
    w.frames(3);
    let Some(Editor::FineModel(e)) = &w.app.setup.editor else {
        panic!("no editor: {}", w.app.status_note);
    };
    let (old_lo, old_hi) = model.area.bounds();
    let (lo, hi) = e.area.bounds();
    for k in 0..3 {
        assert!(lo[k] <= old_lo[k] && hi[k] >= old_hi[k], "nothing moves in");
    }
    assert_ne!(e.area, model.area);
    assert!(!w.app.run.is_running());
    w.click(&format!("{} OK", egui_phosphor::regular::CHECK));
    w.frames(3);
    assert_ne!(
        w.app.doc.project().fine_model(id).unwrap().1.area,
        model.area
    );
    assert!(!w.app.run.is_running(), "the user runs it");
    assert!(
        super::cut_warning(&w.app, id).is_none(),
        "not current any more"
    );
    assert!(w.app.view.marked_faces.is_empty());
    w.app.undo();
    w.frames(3);
    assert_eq!(
        w.app.doc.project().fine_model(id).unwrap().1.area,
        model.area
    );
    assert!(super::cut_warning(&w.app, id).is_some());

    // A limit the difference is within: no warning, and no claim of a proof.
    w.app
        .doc
        .apply(Command::UpdateFineModel {
            id,
            name: model.name.clone(),
            area: model.area,
            mesh: model.mesh,
            cut_limit: 0.5,
        })
        .unwrap();
    w.frames(3);
    assert!(super::cut_warning(&w.app, id).is_none());
    assert!(w.app.view.marked_faces.is_empty() && !w.shows(view::MARK_LABEL));
    assert!(w.shows("Cut check passed") && w.shows(table::PASS_LIMITS));
    assert!(!w.shows(table::MAKE_LARGER));
}

#[test]
fn an_accepted_suggestion_runs_the_fine_model_and_the_ai_reads_its_results() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    let id = add(&mut w, box_at_hole(20.0));
    let ask = |w: &mut crate::parts_window_tests::Window| {
        let project = w.app.doc.project().clone();
        w.app
            .agent
            .assistant
            .propose(
                &project,
                None,
                "Look closer.".into(),
                SuggestedChange::RunFine { model: id },
                "test".into(),
            )
            .unwrap()
    };
    let args = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"fine_results","arguments":{}}}"#;
    assert!(w.app.live_reply(args).contains("no results"));
    let rejected = ask(&mut w);
    assert!(w.app.reject_suggestion(rejected));
    assert!(!w.app.run.is_running());

    let accepted = ask(&mut w);
    let undo = w.app.doc.undo_description().map(str::to_owned);
    assert!(!w.app.run.is_running(), "nothing runs before Apply");
    w.app.apply_suggestion(accepted).unwrap();
    assert_eq!(w.app.run.running_fine(), Some(id));
    // A second one waits for the first.
    let second = ask(&mut w);
    w.app.apply_suggestion(second).unwrap();
    assert!(w.app.status_note.starts_with("Queued"));
    finish_run(&mut w);
    w.frames(3);
    finish_run(&mut w);
    assert!(w.app.fine.current(w.app.doc.project(), id).is_some());
    assert_eq!(w.app.doc.undo_description(), undo.as_deref());
    let reply = w.app.live_reply(args);
    assert!(reply.contains("Cut check"), "{reply}");
    toggle_load(&mut w, true);
    assert!(w.app.live_reply(args).contains("out of date"));
}

#[test]
fn stop_also_drops_an_accepted_run_that_waits() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    let id = add(&mut w, box_at_hole(20.0));
    w.app.start_run();
    let project = w.app.doc.project().clone();
    let suggestion = (w.app.agent.assistant)
        .propose(
            &project,
            None,
            "Look closer.".into(),
            SuggestedChange::RunFine { model: id },
            "test".into(),
        )
        .unwrap();
    w.app.apply_suggestion(suggestion).unwrap();
    assert_eq!(w.app.agent.fine_queue, [id]);
    w.app.stop_run();
    // At once: the run can also end by itself in the moment of the click.
    assert!(w.app.agent.fine_queue.is_empty());
    finish_run(&mut w);
    w.frames(3);
    assert!(!w.app.run.is_running() && w.app.fine.results(id).is_none());
}

#[test]
fn no_shear_and_moment_diagram_of_a_fine_area() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = plate();
    let id = add(&mut w, box_at_hole(20.0));
    run_fine(&mut w, id);
    w.app.diagram.open = true;
    w.app.diagram.kind = crate::diagram::DiagramKind::ShearMoment;
    w.frames(3);
    let why = crate::diagram::ONLY_PART_OF_THE_SECTION;
    assert!(w.shows(why) && !w.shows("Draw graph"));
    // A graph along a path reads values at places, which a fine area has.
    w.app.diagram.kind = crate::diagram::DiagramKind::Path;
    w.frames(3);
    assert!(!w.shows(why) && w.shows("Draw graph"));
    w.app.diagram.kind = crate::diagram::DiagramKind::ShearMoment;
    w.click(view::FULL_PART);
    w.frames(3);
    assert!(!w.shows(why) && w.shows("Draw graph"));
}

#[test]
fn the_grey_part_never_hides_the_area_or_takes_its_clicks() {
    use crate::screenshot::{headless_device, render_image};
    use crate::view3d::widget::ViewInput;
    use crate::view3d::{ColorMap, ResultsView, ViewState};

    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let Ok((device, queue)) = headless_device() else {
        assert!(
            !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
            "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1)"
        );
        return;
    };
    let mut w = plate();
    let id = add(&mut w, box_at_hole(20.0));
    run_fine(&mut w, id);
    w.frames(3);
    let stored = w.app.fine.results(id).unwrap().clone();
    let results = &stored.results;
    let mut v = ViewState::new();
    v.set_results(Some(ResultsView {
        mesh: Arc::clone(&results.mesh),
        displacement: results.displacement.clone(),
        values: results.von_mises.clone(),
        range: [0.0, 200.0],
        color_map: ColorMap::Viridis,
        bands: 0,
        reverse: false,
        element_values: None,
    }));
    let input = ViewInput {
        part: None,
        symbols: &[],
        dark: false,
        message: None,
    };
    let size = [320, 240];
    let alone = render_image(&mut v, &input, &device, &queue, size).unwrap();
    let points: Vec<_> = (-4..=4)
        .flat_map(|x| (-4..=4).map(move |y| glam::vec2(x as f32 / 10.0, y as f32 / 10.0)))
        .collect();
    let read = |v: &ViewState| {
        let hits = points.iter().map(|p| v.probe(*p, 4.0 / 3.0));
        hits.map(|h| h.map(|h| h.node)).collect::<Vec<_>>()
    };
    let before = read(&v);
    assert!(before.iter().any(Option::is_some));
    v.context = stored.full.clone();
    let with = render_image(&mut v, &input, &device, &queue, size).unwrap();
    assert_eq!(read(&v), before, "the grey part takes no clicks");
    // Every pixel wholly inside the area is as it was (edges are smoothed with what is
    // behind them, so they may differ).
    let plot = |x: u32, y: u32| {
        let p = alone.pixel(x, y);
        // The plot is coloured; the background is near grey.
        p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap() > 40
    };
    let mut inside = 0;
    for y in 1..size[1] - 1 {
        for x in 1..size[0] - 1 {
            if (x - 1..=x + 1).all(|i| (y - 1..=y + 1).all(|j| plot(i, j))) {
                inside += 1;
                assert_eq!(with.pixel(x, y), alone.pixel(x, y), "({x}, {y})");
            }
        }
    }
    assert!(inside > 500, "{inside}");
    assert_ne!(with.rgba, alone.rgba, "the grey part is drawn");
    // A marked face is magenta, which the plot is not.
    let magenta = |image: &crate::screenshot::Image| {
        // The dark end of Viridis is a purple with less red than this.
        let of = |p: &[u8]| p[0] > 80 && p[2] > 70 && p[1] < 10;
        image.rgba.chunks(4).filter(|p| of(p)).count()
    };
    assert_eq!(magenta(&with), 0);
    v.marked_faces = results.mesh.face_tris.keys().copied().collect();
    let marked = render_image(&mut v, &input, &device, &queue, size).unwrap();
    assert!(magenta(&marked) > 500);
}
