//! What the review of the result screens of shells and beams found (0.9.6, issue #372).

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use simplesim_core::model::StepFile;
use simplesim_core::run::{RunControl, RunResults};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{
    BeamId, Command, FixtureKind, ForceDirection, ForceDistribution, FrameId, LoadKind, PartId,
    Target, Vec3,
};
use simplesim_mesh::new_bodies;

use super::Plot;
use super::tests_thin::{apply, close, row, shown, solve, steel, strip};
use super::thin_draw::{DrawnOn, Materials, Shown, SideShown, draw};
use crate::compare::{CompareState, PaneSettings};
use crate::document::Document;
use crate::view3d::{ColorMap, ViewState};

/// A cantilever of 800 mm, 20 wide and 40 high, with 300 N down at its end.
fn cantilever() -> (Document, FrameId) {
    row(
        &[0.0, 800.0],
        false,
        &[(1, FixtureKind::Fixed)],
        (2, [0.0, 0.0, -300.0]),
    )
}

/// A block 40 × 20 × 10 with an upright sheet 40 × 30 × 2 joined on the middle of its top. The
/// block is held underneath, the sheet is pushed at its upper edge.
fn block_with_sheet() -> (Document, PartId, PartId) {
    let mut doc = Document::new();
    let study = doc.active_study().unwrap().id;
    let cad = |script: &str, name: &str| {
        let bytes = simplesim_mesh::testing::cad_of_script(script, "step").unwrap();
        let cad = simplesim_mesh::read_cad(name, &bytes).unwrap();
        (bytes, cad)
    };
    let (bytes, solid) = cad("Box(1) = {0,0,0, 40,20,10};", "block.step");
    let ticked: Vec<u32> = solid.bodies.iter().map(|b| b.index).collect();
    let bodies = new_bodies(doc.project(), "block.step", &solid.bodies, &ticked);
    let block = PartId(apply(
        &mut doc,
        Command::AddBodies {
            step: StepFile::new("block.step", bytes),
            bodies,
            studies: vec![study],
        },
    ));
    let (bytes, surface) = cad(
        "Rectangle(1) = {0,0,0, 40,30}; Rotate {{1,0,0}, {0,0,0}, Pi/2} {Surface{1};} \
         Translate {0,10,10} {Surface{1};}",
        "wall.step",
    );
    let step = StepFile::new("wall.step", bytes);
    let add = surface
        .surfaces
        .unwrap()
        .add_part("Wall", step, vec![study]);
    let wall = PartId(apply(&mut doc, add));
    let mut shell = doc.project().part(wall).unwrap().shell.clone().unwrap();
    shell.faces.iter_mut().for_each(|f| f.typed = Some(2.0));
    apply(
        &mut doc,
        Command::SetPartShell {
            part: wall,
            faces: shell.faces,
            edges: shell.edges,
        },
    );
    steel(&mut doc);
    let mut app = crate::app::SimpleSimApp::with_settings(Default::default());
    app.doc = doc;
    crate::joint_search::finish(&mut app);
    let mut doc = std::mem::take(&mut app.doc);
    let project = doc.project();
    let bottom = (project.part(block).unwrap().faces.iter())
        .find(|f| f.centroid.z.abs() < 1e-6)
        .unwrap()
        .id;
    let part = project.part(wall).unwrap();
    let top = *(part.shell.as_ref().unwrap().edges.iter())
        .find(|id| {
            let e = part.edges.iter().find(|e| e.id == **id).unwrap();
            (e.midpoint.z - 40.0).abs() < 1e-6
        })
        .unwrap();
    apply(
        &mut doc,
        Command::AddFixture {
            study,
            name: "Fixed 1".into(),
            target: Target::Faces {
                part: block,
                faces: vec![bottom],
            },
            kind: FixtureKind::Fixed,
        },
    );
    apply(
        &mut doc,
        Command::AddLoad {
            study,
            name: "Force 1".into(),
            target: Target::PartEdges {
                part: wall,
                edges: vec![top],
            },
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(0.0, 100.0, 0.0),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        },
    );
    (doc, block, wall)
}

/// Finds the joints of the studies again, as the window does after a change.
fn with_joints(doc: Document) -> Document {
    let mut app = crate::app::SimpleSimApp::with_settings(Default::default());
    app.doc = doc;
    crate::joint_search::finish(&mut app);
    std::mem::take(&mut app.doc)
}

/// The first load of the active study.
fn first_load(doc: &Document) -> simplesim_core::Load {
    let project = doc.project();
    let cell = doc.active_study().unwrap().load_cell;
    let cell = project.load_cells.iter().find(|c| c.id == cell).unwrap();
    cell.loads[0].clone()
}

/// Clicks the drawn node `node` and keeps it; returns the probe's text and the table's row.
fn click_and_keep(
    panel: &mut super::ResultsPanel,
    view: &ViewState,
    node: usize,
) -> (String, [f64; 3], super::picked::Row) {
    let at = view.results().unwrap().mesh.nodes[node];
    panel.clear_picked();
    panel.set_probe(node, at, None);
    let text = panel.probe().unwrap().text.clone();
    panel.keep_probe().unwrap();
    (text, at, panel.picked_rows(false).remove(0))
}

fn same(a: [f64; 3], b: [f64; 3]) {
    for k in 0..3 {
        assert!((a[k] - b[k]).abs() < 1e-6, "{a:?} against {b:?}");
    }
}

/// A kept point of a beam reads what the probe read, at the clicked place, also after a new
/// run with twice the load.
#[test]
fn a_kept_point_on_a_beam_is_the_clicked_place_and_value() {
    let (mut doc, _) = cantilever();
    let results = solve(&doc);
    let (mut panel, mut view) = shown(&doc, results, false);
    let drawn = panel.thin_drawn().unwrap();
    // The corner with the highest stress: top or bottom face at the held end.
    let node = panel.extremes().unwrap().max.node;
    assert!(matches!(drawn.on[node], DrawnOn::Beam(..)));
    let (probe, at, row) = click_and_keep(&mut panel, &view, node);
    assert!((at[2].abs() - 20.0).abs() < 1e-9, "on the surface: {at:?}");
    same(row.point, at);
    let value = row.reading.as_ref().unwrap().value.unwrap();
    assert_eq!(panel.value_text(value), probe);
    assert!(row.reading.as_ref().unwrap().inside);
    let displacement = row.reading.as_ref().unwrap().displacement;

    let heavier = first_load(&doc);
    let kind = LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(0.0, 0.0, -600.0),
            system: None,
        },
        distribution: ForceDistribution::Total,
    };
    apply(
        &mut doc,
        Command::UpdateLoad {
            id: heavier.id,
            name: heavier.name,
            target: heavier.target,
            kind,
        },
    );
    panel.set_results(solve(&doc), &mut view);
    panel.sync(doc.project(), &mut view, Default::default(), false);
    let again = panel.picked_rows(false).remove(0);
    same(again.point, at);
    let reading = again.reading.unwrap();
    close(reading.value.unwrap(), 2.0 * value, 1e-6);
    close(reading.displacement, 2.0 * displacement + 0.0, 1e-6);
}

/// Where an upright sheet stands on a block, the click on the sheet reads the sheet, and the
/// click on the block the block.
#[test]
fn a_kept_point_on_a_joint_line_is_what_was_clicked() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    let (doc, _, wall) = block_with_sheet();
    let results = solve(&doc);
    let (mut panel, view) = shown(&doc, results.clone(), false);
    let drawn = panel.thin_drawn().unwrap();
    let nodes = view.results().unwrap().mesh.nodes.clone();
    // The corners of the sheet along the joint line, and the one where the two readings differ
    // most.
    let on_joint: Vec<usize> = (0..nodes.len())
        .filter(|&i| {
            matches!(drawn.on[i], DrawnOn::Sheet(p, _) if p == wall)
                && (nodes[i][2] - 10.0).abs() < 1e-6
        })
        .collect();
    assert!(!on_joint.is_empty());
    for &node in &on_joint {
        let (probe, at, row) = click_and_keep(&mut panel, &view, node);
        same(row.point, at);
        let reading = row.reading.unwrap();
        assert_eq!(panel.value_text(reading.value.unwrap()), probe, "{at:?}");
        assert!(reading.inside, "{at:?}");
    }
    // Every other corner too: nothing of a sheet is "outside the part".
    for node in (0..nodes.len()).filter(|&i| matches!(drawn.on[i], DrawnOn::Sheet(..))) {
        let (probe, at, row) = click_and_keep(&mut panel, &view, node);
        let reading = row.reading.unwrap();
        assert_eq!(panel.value_text(reading.value.unwrap()), probe, "{at:?}");
        same(row.point, at);
    }
}

/// Plots of every kind: the Compare pane shows what the single view shows.
#[test]
fn compare_shows_what_the_main_view_shows_for_every_plot() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    // A sheet and a beam in one study.
    let mut doc = strip([0.0, 0.0, -10.0]);
    let study = doc.active_study().unwrap().id;
    let (beams, _) = cantilever();
    for section in &beams.project().cross_sections {
        apply(
            &mut doc,
            Command::AddCrossSection {
                name: section.name.clone(),
                shape: section.shape,
            },
        );
    }
    let section = doc.project().cross_sections[0].id;
    let mut frame = beams.project().frames[0].clone();
    frame.points.iter_mut().for_each(|p| p.position.y += 200.0);
    frame
        .beams
        .iter_mut()
        .for_each(|b| b.section = Some(section));
    let frame_id = FrameId(apply(
        &mut doc,
        Command::AddFrame {
            name: frame.name,
            points: frame.points,
            beams: frame.beams,
            source: None,
            studies: vec![study],
        },
    ));
    steel(&mut doc);
    {
        let load = first_load(&beams);
        let Target::BeamPoints { points, .. } = load.target.clone() else {
            unreachable!()
        };
        apply(
            &mut doc,
            Command::AddLoad {
                study,
                name: "Force 2".into(),
                target: Target::BeamPoints {
                    frame: frame_id,
                    points,
                },
                kind: load.kind.clone(),
            },
        );
    }
    apply(
        &mut doc,
        Command::AddFixture {
            study,
            name: "Fixed 2".into(),
            target: Target::BeamPoints {
                frame: frame_id,
                points: vec![simplesim_core::BeamPointId(1)],
            },
            kind: FixtureKind::Fixed,
        },
    );
    let other = apply(
        &mut doc,
        Command::NewStudy {
            name: "Study 2".into(),
            dimension: simplesim_core::Dimension::Solid3d,
            part: None,
            section: None,
        },
    );
    let _ = other;
    let doc = with_joints(doc);
    let results = Arc::new(solve_in(&doc, study));
    let mut store = crate::results::ResultsStore::default();
    store.insert(study, Arc::clone(&results), Duration::from_secs(1));
    let materials = Materials::of(doc.project(), &results);
    let mut compare = CompareState::default();
    compare.enter(
        doc.project(),
        &store,
        Some(study),
        (Plot::VonMises, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    let (mut panel, mut view) = (super::ResultsPanel::new(), ViewState::new());
    panel.set_results((*results).clone(), &mut view);
    panel.set_advanced(false);
    let mut checked = 0;
    for plot in Plot::ALL {
        if plot == Plot::Component || !panel.is_available(plot) {
            continue;
        }
        panel.plots_mut().select(plot);
        panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
        compare.set_plot(plot);
        compare.sync(doc.project(), &store, &PaneSettings::default());
        let main = panel.thin_drawn().unwrap();
        let pane = compare.panes[0].data.as_ref().unwrap();
        assert_eq!(pane.values.len(), main.data.values.len(), "{plot:?}");
        for (i, (a, b)) in pane.values.iter().zip(&main.data.values).enumerate() {
            assert!(
                a.to_bits() == b.to_bits(),
                "{plot:?} at {i}: {a} against {b}"
            );
        }
        checked += 1;
    }
    assert!(checked > 20, "{checked}");
    // The strain of the beam at its held end is its stress over E.
    let drawn = draw(
        &results,
        &materials,
        Plot::EquivalentStrain,
        FosCriterion::VonMises,
        ColorMap::Viridis,
        None,
        SideShown::Highest,
        &Shown::all(),
    )
    .unwrap();
    assert!(drawn.data.max > 0.0);
}

fn solve_in(doc: &Document, study: simplesim_core::StudyId) -> RunResults {
    crate::run::solve_study(doc.project(), study, &RunControl::new()).unwrap()
}

/// The drawing of a component plot is made once, not for every frame.
#[test]
fn a_component_plot_is_drawn_once_and_in_the_units_of_the_project() {
    let (mut doc, _) = cantilever();
    apply(
        &mut doc,
        Command::SetDisplayUnits {
            units: simplesim_core::DisplayUnits::Ips,
        },
    );
    let results = solve(&doc);
    let (mut panel, mut view) = shown(&doc, results, true);
    let choice = panel.component_draft(doc.project());
    panel.show_component(doc.project(), choice).unwrap();
    panel.sync(doc.project(), &mut view, Default::default(), false);
    let first = panel.thin_drawn().unwrap();
    for _ in 0..3 {
        panel.sync(doc.project(), &mut view, Default::default(), false);
        assert!(Arc::ptr_eq(&first, &panel.thin_drawn().unwrap()));
    }
    panel.refresh_hot_spots();
    let rows = panel.hot_rows().unwrap();
    assert!(
        rows[0].place.contains(" in from end a"),
        "{}",
        rows[0].place
    );
}

/// What is left of the arithmetic reads 0. The limit is a billionth of the highest value of the
/// plot: the solver's numbers have 16 digits and are solved to about 1e-10, and a billionth of
/// 45 MPa is 0.000045 Pa, which no part can tell from nothing. A value of a millionth of the
/// highest is kept.
#[test]
fn noise_reads_as_zero_and_a_small_value_stays() {
    let (doc, _) = row(
        &[0.0, 400.0, 800.0],
        false,
        &[(1, FixtureKind::Fixed)],
        (2, [0.0, 0.0, -300.0]),
    );
    let results = solve(&doc);
    let (mut panel, _) = shown(&doc, results, true);
    let data = panel.current_plot_data().unwrap();
    // Beyond the load the beam carries nothing: what the solver leaves there reads 0.
    assert_eq!(data.min, 0.0, "nothing beyond the load");
    assert!(
        data.values
            .iter()
            .all(|v| !(*v > 0.0 && *v < 1e-9 * data.max))
    );
    panel.refresh_hot_spots();
    assert_eq!(panel.hot_rows().unwrap()[0].spot.value, data.max);
    let mut values = vec![1.0, 1e-6, -1e-6, 1e-10, -1e-12, f64::NAN];
    super::thin_draw::drop_noise(&mut values);
    assert_eq!(&values[..5], &[1.0, 1e-6, -1e-6, 0.0, 0.0]);
    // Beams are coarser for stresses, against the highest of the beams; what is not of a
    // beam (the first value) keeps the finer limit.
    let mut values = vec![3.0e-7, 1.0, 9.0e-7, 2.0e-6, -9.0e-7];
    super::thin_draw::drop_beam_noise(&mut values, &[1, 2, 3, 4]);
    assert_eq!(values, [3.0e-7, 1.0, 0.0, 2.0e-6, 0.0]);
}

/// A simply supported beam of two halves with hinges at its ends: the corners and ends where
/// there is no stress read 0 and not a few millionths of a millionth.
#[test]
fn a_simply_supported_beam_has_a_lowest_stress_of_nothing() {
    let rollers = FixtureKind::Displacement {
        x: None,
        y: Some(0.0),
        z: Some(0.0),
        system: None,
    };
    let (doc, _) = row(
        &[0.0, 500.0, 1000.0],
        true,
        &[(1, FixtureKind::Fixed), (3, rollers)],
        (2, [0.0, 0.0, -1000.0]),
    );
    let (panel, _) = shown(&doc, solve(&doc), false);
    let data = panel.current_plot_data().unwrap();
    assert_eq!(data.min, 0.0, "max {}", data.max);
}

/// A plate with a bar along it, the bar drawn in two halves; `backwards` draws the second half
/// from the far end. The bar is held at its start and pulled through the plate.
fn stiffened(backwards: bool) -> (Document, FrameId) {
    let mut doc = strip([0.0, 0.0, -10.0]);
    let study = doc.active_study().unwrap().id;
    let section = simplesim_core::CrossSectionId(apply(
        &mut doc,
        Command::AddCrossSection {
            name: "Rib".into(),
            shape: simplesim_core::cross_section::SectionShape::Rectangle {
                height: 10.0,
                width: 4.0,
            },
        },
    ));
    let points = [0.0, 50.0, 100.0]
        .into_iter()
        .zip(1..)
        .map(|(x, id)| simplesim_core::BeamPoint {
            id: simplesim_core::BeamPointId(id),
            position: Vec3::new(x, 20.0, 6.0),
        })
        .collect();
    let beam = |id, a, b| simplesim_core::Beam {
        id: BeamId(id),
        a: simplesim_core::BeamPointId(a),
        b: simplesim_core::BeamPointId(b),
        section: Some(section),
        direction: None,
        hinge_a: false,
        hinge_b: false,
        line: None,
    };
    let second = if backwards {
        beam(2, 3, 2)
    } else {
        beam(2, 2, 3)
    };
    let frame = FrameId(apply(
        &mut doc,
        Command::AddFrame {
            name: "Rib".into(),
            points,
            beams: vec![beam(1, 1, 2), second],
            source: None,
            studies: vec![study],
        },
    ));
    steel(&mut doc);
    apply(
        &mut doc,
        Command::AddFixture {
            study,
            name: "Fixed 2".into(),
            target: Target::BeamPoints {
                frame,
                points: vec![simplesim_core::BeamPointId(1)],
            },
            kind: FixtureKind::Fixed,
        },
    );
    (with_joints(doc), frame)
}

/// The joint along a bar acts at its nodes: the graph goes in vertical steps, the same whether
/// the second half is drawn forwards or backwards.
#[test]
fn a_bar_joined_along_a_sheet_reads_the_same_drawn_either_way() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    let graph = |backwards| {
        let (doc, frame) = stiffened(backwards);
        let results = solve(&doc);
        let thin = results.thin.clone().unwrap();
        let frame = thin.frame(frame).unwrap();
        let run = simplesim_core::beam_runs::run_of(frame, BeamId(1), true).unwrap();
        assert_eq!(run.pieces.len(), 2);
        assert_eq!(run.pieces[1].reversed, backwards);
        simplesim_core::beam_runs::samples(frame, &run)
    };
    let (forwards, backwards) = (graph(false), graph(true));
    let largest = |q: usize| {
        (forwards.iter())
            .map(|s| s.forces.list()[q].abs())
            .fold(0.0, f64::max)
    };
    let steps = |g: &[simplesim_core::beam_runs::Sample]| {
        g.windows(2)
            .filter(|w| {
                w[1].s == w[0].s && (w[1].forces.pull - w[0].forces.pull).abs() > 1e-3 * largest(0)
            })
            .count()
    };
    assert!(steps(&forwards) > 4, "{}", steps(&forwards));
    assert_eq!(steps(&backwards), steps(&forwards));
    assert_eq!(forwards.len(), backwards.len());
    let force = largest(0).max(largest(1)).max(largest(2));
    let moment = largest(3).max(largest(4)).max(largest(5));
    for (a, b) in forwards.iter().zip(&backwards) {
        assert!((a.s - b.s).abs() < 1e-6, "{} {}", a.s, b.s);
        for (q, (x, y)) in a.forces.list().iter().zip(b.forces.list()).enumerate() {
            let size = if q < 3 { force } else { moment };
            assert!(
                (x - y).abs() < 1e-6 * size,
                "at {}: {q}: {x} against {y}",
                a.s
            );
        }
    }
}

/// A point kept at a step keeps its side of it, and the table reads what the probe read; the
/// highest stress is drawn on the side that has it.
#[test]
fn a_kept_point_at_a_step_keeps_its_side() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    let (doc, frame) = stiffened(false);
    let results = solve(&doc);
    let highest = results.highest_von_mises();
    let (mut panel, view) = shown(&doc, results, false);
    let drawn = panel.thin_drawn().unwrap();
    assert!(drawn.data.max >= highest, "{} {highest}", drawn.data.max);
    let nodes: Vec<usize> = (0..drawn.on.len())
        .filter(|&i| matches!(drawn.on[i], DrawnOn::Beam(f, ..) if f == frame))
        .collect();
    let mut at_steps = 0;
    for node in nodes {
        let before = (drawn.on.iter().zip(&drawn.view.mesh.nodes).take(node)).any(|(on, p)| {
            *on == drawn.on[node]
                && (0..3).all(|k| (p[k] - drawn.view.mesh.nodes[node][k]).abs() < 1e-9)
        });
        at_steps += usize::from(before);
        let (probe, at, row) = click_and_keep(&mut panel, &view, node);
        let reading = row.reading.unwrap();
        assert_eq!(panel.value_text(reading.value.unwrap()), probe, "{at:?}");
        same(row.point, at);
    }
    assert!(at_steps > 0);
}

/// Adaptive meshing and draft shells together are said at once in the Mesh editor, in either
/// order, and OK changes nothing.
#[test]
fn the_mesh_editor_refuses_draft_shells_with_adaptive_meshing() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    use crate::editors::mesh::MeshEditor;
    let doc = strip([0.0, 0.0, -10.0]);
    let project = doc.project();
    let study = doc.active_study().unwrap();
    let refusal = Err(simplesim_core::adaptive::NO_DRAFT_SHELLS.to_owned());
    // Draft chosen while adaptive meshing is on.
    let mut editor = MeshEditor::new(project, study);
    let mut element = editor.element;
    editor.adaptive.set_on(true, &mut element);
    editor.element = element;
    assert!(editor.command(project, study).is_ok());
    editor.draft_shells = true;
    assert_eq!(editor.command(project, study).map(|_| ()), refusal);
    // Adaptive meshing switched on while draft is on.
    let mut editor = MeshEditor::new(project, study);
    editor.draft_shells = true;
    assert!(editor.command(project, study).is_ok());
    let mut element = editor.element;
    editor.adaptive.set_on(true, &mut element);
    editor.element = element;
    assert_eq!(editor.command(project, study).map(|_| ()), refusal);
    // The sentence is on screen, not only the greyed OK.
    let mut app = crate::app::SimpleSimApp::with_settings(Default::default());
    app.doc = doc;
    app.start.open = false;
    app.setup.editor = Some(crate::editors::Editor::Mesh(MeshEditor::new(
        app.doc.project(),
        app.doc.active_study().unwrap(),
    )));
    let Some(crate::editors::Editor::Mesh(open)) = app.setup.editor.as_mut() else {
        panic!("no Mesh editor");
    };
    *open = editor;
    let ctx = egui::Context::default();
    let mut text = String::new();
    for _ in 0..3 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest());
        });
        text.clear();
        for clipped in &output.shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                text.push_str(t.galley.text());
                text.push('\n');
            }
        }
        output.textures_delta.clear();
    }
    assert!(
        text.contains(simplesim_core::adaptive::NO_DRAFT_SHELLS),
        "{text}"
    );
}

/// The window of the graphs, opened while the work tree is there, is not under it: it opens
/// beside the tree or, in a small window, above it.
#[test]
fn the_graphs_window_does_not_open_under_the_work_tree() {
    let (doc, _) = cantilever();
    let study = doc.active_study().unwrap().id;
    let results = Arc::new(solve(&doc));
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(1024.0, 640.0)] {
        let mut app = crate::app::SimpleSimApp::with_settings(Default::default());
        app.settings.mode = crate::settings::UiMode::Advanced;
        app.start.open = false;
        app.doc = cantilever().0;
        app.store
            .insert(study, Arc::clone(&results), Duration::from_secs(1));
        let ctx = egui::Context::default();
        let frame = |app: &mut crate::app::SimpleSimApp| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
            output.textures_delta.clear();
        };
        frame(&mut app);
        frame(&mut app);
        app.beam_graphs.open = true;
        for _ in 0..4 {
            frame(&mut app);
        }
        let tree = egui::LayerId::new(egui::Order::Middle, egui::Id::unique("work_tree_overlay"));
        let rect = |id| ctx.memory(|m| m.area_rect(id)).unwrap();
        let area = rect(tree.id);
        // A window's id is made of its title as egui holds it.
        let title = Some(std::borrow::Cow::Borrowed(crate::beam_graphs::TITLE));
        let window = rect(egui::Id::unique(title));
        let both = area.intersect(window);
        if both.is_positive() {
            assert_ne!(ctx.layer_id_at(both.center()), Some(tree), "{size:?}");
        }
    }
}

/// Every text the Results tab draws in one frame (after a first one that loads the fonts).
fn tab_texts(app: &mut crate::app::SimpleSimApp) -> String {
    app.results
        .sync(app.doc.project(), &mut app.view, ColorMap::Viridis, false);
    let ctx = egui::Context::default();
    let mut out = String::new();
    for pass in 0..2 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::layout::results_tab::show(app, ui);
        });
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

/// The line about the units of the warnings shows once after the display units changed, and
/// not before: for a study with a sheet and a solid too, which has the lines of an assembly.
#[test]
fn the_units_line_shows_once_when_the_units_changed_after_the_run() {
    if !simplesim_mesh::is_available() {
        eprintln!("skipped: no Gmsh");
        return;
    }
    const LINE: &str = "Warnings and notes are in the units of the run";
    let (doc, ..) = block_with_sheet();
    let results = solve(&doc);
    assert!(results.thin.is_some() && results.assembly.is_some());
    let mut app = crate::app::SimpleSimApp::with_settings(Default::default());
    app.doc = doc;
    app.results.set_results(results, &mut app.view);
    let text = tab_texts(&mut app);
    assert_eq!(text.matches(LINE).count(), 0, "{text}");
    apply(
        &mut app.doc,
        Command::SetDisplayUnits {
            units: simplesim_core::DisplayUnits::Ips,
        },
    );
    let text = tab_texts(&mut app);
    assert_eq!(text.matches(LINE).count(), 1, "{text}");
}
