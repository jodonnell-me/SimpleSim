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
    if !crate::testing::gmsh() {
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
    if !crate::testing::gmsh() {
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
    if !crate::testing::gmsh() {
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
    if !crate::testing::gmsh() {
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
        // The second bar (index 1) is drawn 0.05 % thinner round its line (y = 20, z = 6);
        // the point is kept at its true place.
        let drawn_as = match drawn.on[node] {
            DrawnOn::Beam(_, BeamId(2), _) => 1.0 - 5e-4,
            _ => 1.0,
        };
        let true_place = [
            at[0],
            20.0 + (at[1] - 20.0) / drawn_as,
            6.0 + (at[2] - 6.0) / drawn_as,
        ];
        same(row.point, true_place);
    }
    assert!(at_steps > 0);
}

/// Adaptive meshing and draft shells together are said at once in the Mesh editor, in either
/// order, and OK changes nothing.
#[test]
fn the_mesh_editor_refuses_draft_shells_with_adaptive_meshing() {
    if !crate::testing::gmsh() {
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
    if !crate::testing::gmsh() {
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

/// `doc` with a copy of its study meshed with elements of `size` mm, both solved.
fn two_meshes(
    mut doc: Document,
    size: f64,
) -> (
    Document,
    [simplesim_core::StudyId; 2],
    crate::results::ResultsStore,
) {
    let study = doc.active_study().unwrap().id;
    let other = simplesim_core::StudyId(apply(
        &mut doc,
        Command::DuplicateStudy {
            study,
            name: "Study 2".into(),
        },
    ));
    let cell = doc.project().study(other).unwrap().mesh_cell;
    let mut settings = doc.project().mesh_cell(cell).unwrap().settings.clone();
    settings.size = simplesim_core::MeshSize::Value { size };
    apply(
        &mut doc,
        Command::SetMeshSettings {
            study: other,
            settings,
        },
    );
    let doc = with_joints(doc);
    let mut store = crate::results::ResultsStore::default();
    for s in [study, other] {
        let results = Arc::new(solve_in(&doc, s));
        store.insert(s, results, Duration::from_secs(1));
    }
    (doc, [study, other], store)
}

/// Compare on `doc`, synced with `settings`.
fn compared(
    doc: &Document,
    study: simplesim_core::StudyId,
    store: &crate::results::ResultsStore,
    settings: &PaneSettings,
) -> CompareState {
    let mut compare = CompareState::default();
    compare.enter(
        doc.project(),
        store,
        Some(study),
        (Plot::VonMises, FosCriterion::VonMises),
        crate::view3d::Camera::default(),
    );
    compare.sync(doc.project(), store, settings);
    compare
}

/// Every pane of Compare marks the place its number was read from, also on the drawn surfaces
/// of sheets and beams, with different meshes and in the deformed shape.
#[test]
fn compare_marks_the_place_each_pane_read_on_sheets_and_beams() {
    if !crate::testing::gmsh() {
        return;
    }
    let (sheet, _, _) = block_with_sheet();
    let (beam, _) = cantilever();
    // The mesh size changes the mesh of the sheet and solid, not the elements along a beam.
    for (doc, meshes_differ) in [(sheet, true), (beam, false)] {
        let (doc, [study, _], store) = two_meshes(with_joints(doc), 3.0);
        let settings = PaneSettings {
            show_deformed: true,
            ..PaneSettings::default()
        };
        let mut compare = compared(&doc, study, &store, &settings);
        let meshes = [0, 1].map(|i| compare.panes[i].results.as_ref().unwrap().mesh.clone());
        assert_eq!(meshes[0].nodes != meshes[1].nodes, meshes_differ);
        let solver_nodes = compare.panes[0].results.as_ref().unwrap().mesh.nodes.len();
        let values = compare.panes[0].data.as_ref().unwrap().values.clone();
        let node = (solver_nodes..values.len())
            .filter(|&i| values[i].is_finite())
            .max_by(|&a, &b| values[a].total_cmp(&values[b]))
            .unwrap();
        let hit = compare.panes[0].view.results().unwrap().mesh.nodes[node];
        compare.probe_click(study, node, hit, None);
        let probe = compare.probe().unwrap().clone();
        let (at, _) = compare.probe_marker(0).unwrap();
        assert_eq!(at, hit);
        let crate::compare::Reading::Value {
            node: read, value, ..
        } = probe.readings[1].1
        else {
            panic!("{:?}", probe.readings);
        };
        let pane = &compare.panes[1];
        assert_eq!(value, pane.data.as_ref().unwrap().values[read]);
        let drawn = pane.view.results().unwrap();
        let scale = pane.view.drawn_scale().unwrap();
        let expected: [f64; 3] = std::array::from_fn(|k| {
            drawn.mesh.nodes[read][k] + scale * drawn.displacement[read][k]
        });
        let (marker, text) = compare.probe_marker(1).expect("a marker in the other pane");
        same(marker, expected);
        assert!(text.starts_with("2: "), "{text}");
    }
}

/// Compare shows the side of the sheets chosen in the Results tab, says which, and follows a
/// change of the choice.
#[test]
fn compare_shows_the_chosen_side_of_the_sheets_and_says_which() {
    if !crate::testing::gmsh() {
        return;
    }
    let (doc, _, _) = block_with_sheet();
    let (doc, [study, _], store) = two_meshes(with_joints(doc), 4.0);
    let results = (*store.get(study).unwrap().results).clone();
    let mut app = crate::app::SimpleSimApp::with_settings(Default::default());
    app.results.set_results(results, &mut app.view);
    app.results.set_advanced(true);
    let settings = crate::compare::view::pane_settings(&app);
    let mut compare = compared(&doc, study, &store, &settings);
    let mut highest = Vec::new();
    for side in [SideShown::Middle, SideShown::Bottom, SideShown::Highest] {
        app.results.set_side(side);
        app.results
            .sync(doc.project(), &mut app.view, ColorMap::Viridis, false);
        let settings = crate::compare::view::pane_settings(&app);
        compare.sync(doc.project(), &store, &settings);
        let single = app.results.current_plot_data().unwrap();
        let pane = compare.panes[0].data.clone().unwrap();
        assert_eq!((pane.min, pane.max), (single.min, single.max), "{side:?}");
        assert_eq!(
            compare.legend_title(app.results.criterion()),
            app.results.legend_title()
        );
        assert!(
            app.results.legend_title().ends_with(side.title_words()),
            "{}",
            app.results.legend_title()
        );
        // The one scale and the probe line read the same numbers.
        let other = compare.panes[1].data.as_ref().unwrap().max;
        assert_eq!(compare.shared_range.unwrap()[1], pane.max.max(other));
        let node = (0..single.values.len())
            .find(|&i| single.values[i] == single.max)
            .unwrap();
        let hit = compare.panes[0].view.results().unwrap().mesh.nodes[node];
        compare.probe_click(study, node, hit, None);
        let line = compare.probe_line().unwrap();
        let text = crate::results::plots::value_text(Plot::VonMises, single.max);
        assert!(line.starts_with(&format!("1: {text}")), "{line}");
        highest.push(pane.max);
    }
    assert!(highest[0] < highest[2], "{highest:?}");
}

/// A kept point on a beam that is drawn a hair thinner is stored and printed at its true
/// place, not at that of the drawing.
#[test]
fn a_kept_point_on_a_thinned_beam_is_at_the_true_place() {
    let (doc, _) = row(
        &[0.0, 350.0, 700.0, 1050.0, 1400.0, 1750.0],
        false,
        &[(1, FixtureKind::Fixed)],
        (6, [0.0, 0.0, -100.0]),
    );
    let results = solve(&doc);
    let (mut panel, view) = shown(&doc, results, false);
    let drawn = panel.thin_drawn().unwrap();
    for beam in [2, 5] {
        let node = (0..drawn.on.len())
            .find(
                |&i| matches!(drawn.on[i], DrawnOn::Beam(_, b, x) if b == BeamId(beam) && x == 0.0),
            )
            .unwrap();
        let (probe, at, row) = click_and_keep(&mut panel, &view, node);
        // The drawing is thinner than the beam.
        assert!(at[2].abs() < 20.0 - 1e-3, "{at:?}");
        assert!((row.point[1].abs() - 10.0).abs() < 1e-9, "{:?}", row.point);
        assert!((row.point[2].abs() - 20.0).abs() < 1e-9, "{:?}", row.point);
        let reading = row.reading.as_ref().unwrap();
        assert!(reading.inside);
        assert_eq!(panel.value_text(reading.value.unwrap()), probe);
        let csv = super::picked::csv(
            std::slice::from_ref(&row),
            Plot::VonMises,
            simplesim_core::DisplayUnits::MmNMpa,
        );
        assert!(csv.contains("2e1,"), "{csv}");
    }
}

/// The rows of the report's table that has a column whose title starts with `title`.
fn report_rows(blocks: &[simplesim_report::model::Block], title: &str) -> Vec<Vec<String>> {
    (blocks.iter())
        .find_map(|b| match b {
            simplesim_report::model::Block::Table { columns, rows }
                if columns.iter().any(|c| c.title.starts_with(title)) =>
            {
                Some(rows.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no table with '{title}'"))
}

fn report(doc: &Document, results: &RunResults) -> Vec<simplesim_report::model::Block> {
    let input = simplesim_report::ReportInput {
        project: doc.project(),
        study: results.study,
        results: Some(results),
        pictures: Default::default(),
        logo: None,
        date: String::new(),
        criterion: FosCriterion::VonMises,
        results_stale: false,
        advanced: true,
    };
    simplesim_report::build(&input).unwrap().blocks
}

/// The report shows as 0 what is only rounding, measured against the largest of its kind:
/// small but real values stay.
#[test]
fn the_report_shows_rounding_as_nothing_and_keeps_small_values() {
    let (mut doc, _) = cantilever();
    let study = doc.active_study().unwrap().id;
    let mut small = doc.project().frames[0].clone();
    small.points.iter_mut().for_each(|p| p.position.y += 500.0);
    let second = FrameId(apply(
        &mut doc,
        Command::AddFrame {
            name: "Small".into(),
            points: small.points,
            beams: small.beams,
            source: None,
            studies: vec![study],
        },
    ));
    steel(&mut doc);
    let tip = vec![simplesim_core::BeamPointId(2)];
    let held = vec![simplesim_core::BeamPointId(1)];
    apply(
        &mut doc,
        Command::AddFixture {
            study,
            name: "Fixed 2".into(),
            target: Target::BeamPoints {
                frame: second,
                points: held,
            },
            kind: FixtureKind::Fixed,
        },
    );
    apply(
        &mut doc,
        Command::AddLoad {
            study,
            name: "Force 2".into(),
            target: Target::BeamPoints {
                frame: second,
                points: tip,
            },
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(0.0, 0.0, -0.0003),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        },
    );
    let results = solve(&doc);
    let stat = simplesim_report::plot_stats(
        doc.project(),
        &results,
        &simplesim_core::report::ReportPlot::VonMises,
        FosCriterion::VonMises,
    )
    .unwrap();
    assert_eq!(stat.min, "0");
    let blocks = report(&doc, &results);
    let ends = report_rows(&blocks, "Torque");
    // Every force and moment at the free end of the loaded beam but its shear is nothing.
    for row in [&ends[1], &ends[3]] {
        assert_eq!(row[1], "b");
        for (i, cell) in row.iter().enumerate().skip(2) {
            assert!(i == 3 || cell == "0", "{row:?}");
        }
    }
    // The small beam's own forces and stress are real and stay.
    assert_eq!(ends[2][3].trim_start_matches('-'), "3e-4", "{:?}", ends[2]);
    assert!(
        ends[2][6..]
            .iter()
            .any(|c| c.trim_start_matches('-') == "0.24")
    );
    let stresses = report_rows(&blocks, "Highest stress (");
    assert_ne!(stresses[1][1], "0", "{stresses:?}");
    // A factor of safety is never rounded.
    let safety = results.thin.as_ref().unwrap().frames[1].beams[0]
        .lowest_factor_of_safety
        .unwrap();
    assert_eq!(stresses[1][3], simplesim_report::text::number(safety));
}

/// The moments of a joint that are only rounding read 0 in the report.
#[test]
fn the_report_shows_a_joint_moment_of_rounding_as_nothing() {
    if !crate::testing::gmsh() {
        return;
    }
    let (doc, _, _) = block_with_sheet();
    let doc = with_joints(doc);
    let results = solve(&doc);
    let joint = &results.assembly.as_ref().unwrap().joints[0];
    let rows = report_rows(&report(&doc, &results), "Moment X");
    for (cell, values) in [(&rows[0][2], joint.force), (&rows[0][3], joint.moment)] {
        let largest = values.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        let expected: Vec<String> = (values.iter())
            .map(|&v| {
                let v = if v.abs() <= 1e-7 * largest { 0.0 } else { v };
                simplesim_report::text::number(v)
            })
            .collect();
        assert_eq!(cell, &expected.join(", "), "{values:?}");
    }
}

/// The joint block of the Results tab reads rounding as 0, as the report does.
#[test]
fn the_results_tab_shows_a_joint_moment_of_rounding_as_nothing() {
    if !crate::testing::gmsh() {
        return;
    }
    let (doc, _, _) = block_with_sheet();
    let doc = with_joints(doc);
    let results = solve(&doc);
    let moment = results.assembly.as_ref().unwrap().joints[0].moment;
    assert!(moment[2] != 0.0 && moment[2].abs() < 1e-7, "{moment:?}");
    let mut app = crate::app::SimpleSimApp::with_settings(Default::default());
    app.doc = doc;
    app.results.set_results(results, &mut app.view);
    let text = tab_texts(&mut app);
    let line = (text.lines().find(|l| l.starts_with("Moment: ")))
        .unwrap_or_else(|| panic!("no moment in {text}"));
    assert!(line.contains("(X 3000 N·mm, Y 0 N·mm, Z 0 N·mm)"), "{line}");
}

/// The part or beams a drawn node is on, told from the drawing and the mesh.
fn body_of(results: &RunResults, on: &[DrawnOn], node: usize) -> Option<simplesim_core::StudyItem> {
    use simplesim_core::StudyItem;
    match on[node] {
        DrawnOn::Sheet(part, _) => Some(StudyItem::Part(part)),
        DrawnOn::Beam(frame, ..) => Some(StudyItem::Frame(frame)),
        DrawnOn::Mesh => (results.mesh.parts.iter())
            .find(|p| p.nodes.contains(&node))
            .map(|p| StudyItem::Part(p.keys.part)),
    }
}

/// Where a sheet stands on a solid, the other pane reads the body that was clicked, also with
/// another mesh and though nodes of both are at the same places.
#[test]
fn compare_reads_the_clicked_body_where_a_sheet_meets_a_solid() {
    if !crate::testing::gmsh() {
        return;
    }
    let (doc, block, wall) = block_with_sheet();
    let (doc, [study, other], store) = two_meshes(with_joints(doc), 3.0);
    let mut compare = compared(&doc, study, &store, &PaneSettings::default());
    let drawn: Vec<_> = [study, other]
        .iter()
        .map(|s| {
            let results = store.get(*s).unwrap().results.clone();
            let made = draw(
                &results,
                &Materials::of(doc.project(), &results),
                Plot::VonMises,
                FosCriterion::VonMises,
                ColorMap::Viridis,
                None,
                SideShown::Highest,
                &Shown::all(),
            )
            .unwrap();
            (results, made)
        })
        .collect();
    let [(first, a), (second, b)] = [&drawn[0], &drawn[1]];
    // Round the joint: the top of the block and the foot of the wall.
    let near: Vec<usize> = (0..a.data.values.len())
        .filter(|&i| a.data.values[i].is_finite())
        .filter(|&i| {
            let p = a.view.mesh.nodes[i];
            (p[2] - 10.0).abs() < 1e-6 && (p[1] - 10.0).abs() < 2.0
        })
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    for node in near {
        let clicked = body_of(first, &a.on, node).unwrap();
        compare.probe_click(study, node, a.view.mesh.nodes[node], None);
        let reading = compare.probe().unwrap().readings[1].1.clone();
        let crate::compare::Reading::Value { node: read, .. } = reading else {
            panic!("{reading:?}");
        };
        assert_eq!(
            body_of(second, &b.on, read),
            Some(clicked),
            "clicked {:?}, read {:?}",
            a.view.mesh.nodes[node],
            b.view.mesh.nodes[read]
        );
        seen.insert(clicked);
    }
    let both = [block, wall].map(simplesim_core::StudyItem::Part);
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), both);
}
