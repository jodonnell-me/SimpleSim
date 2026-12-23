//! Window tests of the 0.9.4 joint and connector screens: they run the real frame code,
//! click what is on screen and read what it did.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::{PointerButton, pos2};
use glam::Vec3;
use simplesim_core::assembly::{BoltEnd, BoltSize, ConnectorKind, JointKind, Tightening};
use simplesim_core::{ConnectorId, PartId};
use simplesim_mesh::{Solid, build_step};

use crate::editors::{Editor, Which};
use crate::parts_window_tests::{Window, gmsh, named_step, solids};
use crate::settings::UiMode;
use crate::testing::WaitForGmsh;
use crate::view3d::StandardView;

const CHECK: &str = egui_phosphor::regular::CHECK;

fn ok(w: &mut Window) {
    w.click(&format!("{CHECK} OK"));
    w.joined();
}

/// A base plate and a cover on it, each with two holes of 9 mm, one above the other.
pub(crate) fn two_plates() -> [Solid; 2] {
    let plate = |z: f64, height: f64| {
        let block = Solid::cuboid([0.0, 0.0, z], [60.0, 30.0, height]);
        [15.0, 45.0].into_iter().fold(block, |b, x| {
            b.cut(Solid::cylinder(
                [x, 15.0, z - 1.0],
                [0.0, 0.0, height + 2.0],
                4.5,
            ))
        })
    };
    [plate(0.0, 10.0), plate(10.0, 6.0)]
}

fn bolted() -> Window {
    let mut w = Window::new();
    w.app.settings.mode = UiMode::Advanced;
    w.import(
        "plates.step",
        &named_step(&two_plates(), &["Base", "Cover"]),
    );
    w.click("Import 2 parts");
    w.ready();
    w
}

fn view(w: &mut Window, view: StandardView) {
    w.app.settings.smooth_view_changes = false;
    w.app.view.show_view(view);
    w.frames(2);
    let area = w.app.export.view_rect.unwrap();
    let aspect = area.width() / area.height();
    w.app
        .view
        .camera
        .fit(Vec3::new(30.0, 15.0, 8.0), 40.0, aspect);
    w.frames(2);
}

fn right_click(w: &mut Window, text: &str) {
    // The last of its kind: the view also names the connectors.
    let at = w.texts.iter().rev().find(|(t, _)| t == text);
    let at = at.map_or_else(|| w.find(text), |(_, r)| *r).center();
    w.click_with(at, PointerButton::Secondary);
}

fn connectors(w: &Window) -> Vec<(String, ConnectorKind)> {
    let study = w.app.doc.active_study().unwrap();
    (study.assembly.connectors.iter())
        .map(|c| (c.name.clone(), c.kind.clone()))
        .collect()
}

fn joint_kinds(w: &Window) -> Vec<JointKind> {
    let study = w.app.doc.active_study().unwrap();
    study.assembly.joints.iter().map(|j| j.kind).collect()
}

#[test]
fn folders_show_only_with_several_parts_and_simple_mode_offers_bolts_only() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let [plate, _, _] = solids();
    w.import("plate.step", &build_step(&plate).unwrap());
    assert!(!w.shows("Joints") && !w.shows("Connectors"));
    let mut w = Window::three();
    w.find("Joints");
    w.find("Connectors");
    w.find("Plate \u{2013} Block");
    assert_eq!(w.app.settings.mode, UiMode::Simple);
    right_click(&mut w, "Connectors");
    w.find("Add bolt…");
    assert!(!w.shows("Add pin…") && !w.shows("Add spring…"));
    w.app.settings.mode = UiMode::Advanced;
    w.click_at(pos2(900.0, 500.0));
    right_click(&mut w, "Connectors");
    for text in ["Add bolt…", "Add pin…", "Add spring…", "Add rigid link…"] {
        w.find(text);
    }
}

#[test]
fn a_bolt_is_picked_on_two_holes_sized_copied_and_makes_the_joint_slide_in_one_step() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = bolted();
    assert_eq!(joint_kinds(&w), [JointKind::Bonded]);
    w.app.settings.mode = UiMode::Simple;
    right_click(&mut w, "Connectors");
    w.click("Add bolt…");
    view(&mut w, StandardView::Top);
    // Just outside the hole's edge on the cover's top face.
    w.click_at(w.on_screen(Vec3::new(19.6, 15.0, 16.0)));
    view(&mut w, StandardView::Bottom);
    w.click_at(w.on_screen(Vec3::new(19.6, 15.0, 0.0)));
    let Some(Editor::Connector(e)) = w.app.setup.editor.as_ref() else {
        panic!("no editor");
    };
    let (cover, base) = (w.part("Cover"), w.part("Base"));
    assert_eq!(
        e.head.as_ref().map(|h| h.0),
        Some(cover),
        "{:?}",
        w.app.status_note
    );
    assert_eq!(
        e.nut.as_ref().map(|h| h.0),
        Some(base),
        "{:?}",
        w.app.status_note
    );
    assert_eq!(e.size, 8, "M8 fits a 9 mm hole");
    w.find("M8 fits this hole");
    w.find("Change the joint between these parts from Bonded to Sliding");
    w.click("Same bolt in all equal holes (1 more hole)");
    let Some(Editor::Connector(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    e.force = "5000".into();
    w.frames(2);
    let before = w.app.doc.project().clone();
    ok(&mut w);
    assert!(w.app.setup.editor.is_none(), "{:?}", w.app.error);
    let made = connectors(&w);
    assert_eq!(
        made.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
        ["Bolt 1", "Bolt 2"]
    );
    for (_, kind) in &made {
        let ConnectorKind::Bolt(b) = kind else {
            panic!("{kind:?}");
        };
        assert_eq!(b.size, BoltSize::Metric { m: 8 });
        assert_eq!(b.tightening, Tightening::Force { force: 5000.0 });
        assert!(matches!(b.end, BoltEnd::Nut { .. }));
    }
    assert_eq!(joint_kinds(&w), [JointKind::Sliding]);
    // Simple mode shows the Sliding joint as what it is.
    w.find("Base \u{2013} Cover · Sliding");
    w.app.doc.undo();
    w.frames(3);
    assert_eq!(w.app.doc.project().studies, before.studies);
    w.app.doc.redo();
    w.joined();
    assert_eq!(connectors(&w).len(), 2);
    assert_eq!(joint_kinds(&w), [JointKind::Sliding]);
}

#[test]
fn a_joint_is_added_by_picking_two_faces_and_edited_and_simple_mode_hides_sliding() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    w.look_down();
    w.app.settings.mode = UiMode::Advanced;
    right_click(&mut w, "Joints");
    w.click("Add joint…");
    let (plate, cube) = (w.part("Plate"), w.part("Cube"));
    w.click_at(w.on_screen(Vec3::new(87.0, 7.0, 15.0)));
    w.click_at(w.on_screen(Vec3::new(45.0, 20.0, 10.0)));
    let Some(Editor::Joint(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    assert_eq!(
        e.picks.iter().map(|p| p.0).collect::<Vec<_>>(),
        [cube, plate]
    );
    e.gap = "100".into();
    w.click("Sliding: can slide, but not separate");
    ok(&mut w);
    assert!(w.app.setup.editor.is_none(), "{:?}", w.app.error);
    assert_eq!(joint_kinds(&w), [JointKind::Bonded, JointKind::Sliding]);
    w.find("Cube \u{2013} Plate · Sliding");
    // Edit it in Simple mode: Sliding is still shown, and Not joined can be chosen.
    w.app.settings.mode = UiMode::Simple;
    right_click(&mut w, "Cube \u{2013} Plate · Sliding");
    w.click("Edit");
    w.find("Sliding: can slide, but not separate");
    w.click("Not joined: do not hold each other");
    ok(&mut w);
    assert_eq!(joint_kinds(&w), [JointKind::Bonded, JointKind::NotJoined]);
    // A Bonded joint offers no Sliding in Simple mode.
    right_click(&mut w, "Plate \u{2013} Block");
    w.click("Edit");
    w.find("Bonded: are glued and move as one");
    assert!(!w.shows("Sliding: can slide"));
    w.click(&format!("{} Cancel", egui_phosphor::regular::X));
    w.app.doc.undo();
    w.frames(3);
    w.app.doc.undo();
    w.joined();
    assert_eq!(joint_kinds(&w), [JointKind::Bonded]);
}

#[test]
fn the_study_gap_limit_is_one_undo_step_and_joins_what_is_now_near_enough() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::three();
    w.app.settings.mode = UiMode::Advanced;
    assert_eq!(joint_kinds(&w).len(), 1);
    right_click(&mut w, "Joints");
    w.click("Gap that counts as touching…");
    let Some(Editor::Gap(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    // The cube stands 20 mm from the plate.
    e.gap = "25".into();
    w.frames(2);
    ok(&mut w);
    assert!(joint_kinds(&w).len() > 1, "{:?}", w.app.error);
    w.app.doc.undo();
    w.joined();
    assert_eq!(joint_kinds(&w).len(), 1);
}

#[test]
fn pins_springs_and_rigid_links_are_picked_on_faces_and_can_be_changed() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = bolted();
    let (base, cover) = (w.part("Base"), w.part("Cover"));
    let hole = |w: &Window, part: PartId, x: f64| {
        let p = w.app.doc.project().part(part).unwrap();
        p.faces
            .iter()
            .find(|f| f.radius.is_some() && (f.centroid.x - x).abs() < 5.0)
            .unwrap()
            .id
    };
    for which in [Which::Pin, Which::Spring, Which::Link] {
        crate::editors::open_new_connector(&mut w.app, which);
        w.frames(2);
        let (a, b) = (hole(&w, base, 15.0), hole(&w, cover, 15.0));
        let Some(Editor::Connector(e)) = w.app.setup.editor.as_mut() else {
            panic!("no editor");
        };
        e.face_clicked(base, a).unwrap();
        e.face_clicked(cover, b).unwrap();
        e.stiffness = "1000".into();
        if which == Which::Spring {
            e.typed_direction = true;
        }
        w.frames(2);
        ok(&mut w);
        assert!(w.app.setup.editor.is_none(), "{which:?}: {:?}", w.app.error);
    }
    let made = connectors(&w);
    assert_eq!(made.len(), 3);
    let ConnectorKind::Pin(pin) = &made[0].1 else {
        panic!("{made:?}");
    };
    assert!(pin.material.is_some() && pin.holes.len() == 2);
    // A pin through the bonded joint made it slide.
    assert_eq!(joint_kinds(&w), [JointKind::Sliding]);
    w.find("Pin 1");
    w.find("Spring 1");
    w.find("Rigid link 1");
    // Change the spring from the tree, then delete it, then undo both.
    let spring = |w: &Window| match &connectors(w)[1].1 {
        ConnectorKind::Spring(s) => s.clone(),
        other => panic!("{other:?}"),
    };
    let id = ConnectorId(
        w.app.doc.active_study().unwrap().assembly.connectors[1]
            .id
            .0,
    );
    crate::editors::edit_item(&mut w.app, id.0);
    w.frames(2);
    let Some(Editor::Connector(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    assert_eq!(e.stiffness, "1000");
    e.stiffness = "2000".into();
    w.frames(2);
    ok(&mut w);
    assert_eq!(spring(&w).stiffness, 2000.0);
    right_click(&mut w, "Spring 1");
    w.click("Delete");
    assert_eq!(connectors(&w).len(), 2);
    w.app.doc.undo();
    w.app.doc.undo();
    w.frames(3);
    assert_eq!(spring(&w).stiffness, 1000.0);
}

#[test]
fn a_spring_to_the_ground_from_a_one_part_study_shows_the_connectors_folder() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    w.app.settings.mode = UiMode::Advanced;
    let [plate, _, _] = solids();
    w.import("plate.step", &build_step(&plate).unwrap());
    w.look_down();
    right_click(&mut w, "Part");
    w.click("Add spring to the ground…");
    w.click_at(w.on_screen(Vec3::new(45.0, 20.0, 10.0)));
    let Some(Editor::Connector(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    assert!(e.ground && e.picks.len() == 1);
    e.stiffness = "500".into();
    w.frames(2);
    ok(&mut w);
    w.find("Connectors");
    w.find("Spring 1");
    assert!(!w.shows("Joints"));
    w.app.doc.undo();
    w.frames(3);
    assert!(!w.shows("Connectors"));
}

/// The bolted plates, held underneath, pushed on top, with two bolts, run.
fn run_bolted() -> Window {
    run_bolted_held("Base", "Cover")
}

fn run_bolted_held(held: &str, pushed: &str) -> Window {
    use simplesim_core::{Command, FixtureKind, LoadKind, Magnitude, Target};
    let mut w = bolted();
    let study = w.app.doc.active_study().unwrap().id;
    let materials = simplesim_core::materials::starter_materials();
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &materials[0]).unwrap();
    let face = |w: &Window, part: PartId, up: f64| {
        let p = w.app.doc.project().part(part).unwrap();
        (p.faces.iter())
            .filter(|f| f.normal.is_some_and(|n| n.z * up > 0.9))
            .map(|f| f.id)
            .next()
            .unwrap()
    };
    let (base, cover) = (w.part("Base"), w.part("Cover"));
    let target = |part, face| Target::Faces {
        part,
        faces: vec![face],
    };
    let up = |name: &str| if name == "Base" { -1.0 } else { 1.0 };
    let (on, under) = (w.part(held), w.part(pushed));
    let bottom = face(&w, on, up(held));
    let top = face(&w, under, up(pushed));
    for command in [
        Command::AddFixture {
            study,
            name: "Held".into(),
            target: target(on, bottom),
            kind: FixtureKind::Fixed,
        },
        Command::AddLoad {
            study,
            name: "Push".into(),
            target: target(under, top),
            kind: LoadKind::Pressure {
                value: Magnitude::Value(1.0),
            },
        },
    ] {
        w.app.doc.apply(command).unwrap();
    }
    w.joined();
    crate::editors::open_new_connector(&mut w.app, Which::Bolt);
    w.frames(2);
    let edge = |w: &Window, part: PartId, z: f64| {
        let p = w.app.doc.project().part(part).unwrap();
        (p.edges.iter())
            .find(|e| {
                e.circle.is_some_and(|c| {
                    (c.centre.x - 15.0).abs() < 0.1 && (c.centre.z - z).abs() < 0.1
                })
            })
            .unwrap()
            .id
    };
    let (head, nut) = (edge(&w, cover, 16.0), edge(&w, base, 0.0));
    let project = w.app.doc.project().clone();
    let Some(Editor::Connector(e)) = w.app.setup.editor.as_mut() else {
        panic!("no editor");
    };
    e.edge_clicked(&project, cover, head).unwrap();
    e.edge_clicked(&project, base, nut).unwrap();
    e.force = "2000".into();
    e.all_equal = true;
    w.frames(2);
    ok(&mut w);
    assert_eq!(connectors(&w).len(), 2, "{:?}", w.app.error);
    w.app.pending_action = Some(crate::actions::Action::Run);
    w.frames(2);
    w.until("the run", |a| {
        a.run.running_study().is_none() && a.results.results().is_some()
    });
    w.app.right_tab = crate::app::RightTab::Results;
    w.size = egui::vec2(1500.0, 6000.0);
    w.frames(3);
    w
}

#[test]
fn results_of_an_assembly_follow_the_parts_and_can_be_limited_to_one() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = run_bolted();
    let results = w.app.results.shared_results().unwrap();
    let a = results.assembly.as_ref().unwrap();
    assert!(w.shows("Parts (2)"), "{:?}", w.app.run.status);
    w.find("Joints (1)");
    w.find("Connectors (2)");
    assert!(w.shows(simplesim_core::assembly_results::FASTENER_FORMULA));
    assert!(w.shows(simplesim_core::assembly_results::FASTENER_LIMITS));
    assert!(w.shows(simplesim_core::assembly_results::FASTENER_SOURCE));
    assert!(w.shows("Highest stress away from joints and connectors"));
    for note in &a.notes {
        assert!(w.shows(note), "missing note: {note}");
    }
    for area in &a.unreliable {
        assert!(w.shows(&area.text), "{}", area.text);
    }
    let range = w.app.results.legend_range();

    // The report has the assembly's sections.
    let text = report_text(&w);
    for wanted in [
        "Base",
        "Cover",
        "Materials",
        "Joints",
        "Connectors",
        "Results per part",
        "Forces in the joints",
        "Forces in the connectors",
        "Factor of safety",
        "How pins and bolts are checked",
        "not a full check to a design code",
        "Where the stress is not reliable",
        "bolt 'Bolt 1'",
    ] {
        assert!(
            text.contains(wanted),
            "no '{wanted}' in the report:\n{text}"
        );
    }
    let formula = simplesim_core::assembly_results::FASTENER_FORMULA;
    assert_eq!(
        simplesim_report::font::Metrics::roboto().clean(formula),
        formula
    );

    // The exploded view moves the results with their parts.
    let cover = results
        .mesh
        .parts
        .iter()
        .find(|p| p.keys.part == w.part("Cover"))
        .unwrap();
    let node = cover.nodes.start;
    let z = |w: &Window| w.app.view.results().unwrap().mesh.nodes[node][2];
    let before = z(&w);
    w.app.view.parts_view.explode = 1.0;
    w.frames(3);
    assert!(z(&w) > before + 1.0, "{} {before}", z(&w));
    w.find("Exploded view");
    // A kept point is where the node really is.
    w.app.results.set_probe(node, [0.0; 3], None);
    w.app.results.keep_probe();
    assert_eq!(w.app.results.picked().points()[0], results.mesh.nodes[node]);
    w.app.view.parts_view.explode = 0.0;
    w.frames(3);
    assert_eq!(z(&w), before);

    // A hidden part is not drawn; the scale stays.
    let base = w.part("Base");
    let faces = |w: &Window| {
        let v = w.app.view.results().unwrap();
        v.mesh.face_tris.values().map(Vec::len).sum::<usize>()
    };
    let all = faces(&w);
    w.app.view.parts_view.hide(base);
    w.frames(3);
    assert!(faces(&w) < all);
    assert_eq!(w.app.results.legend_range(), range);
    w.app.view.parts_view.show_all();
    w.frames(3);

    // "Show results for" limits plot, scale, maximum and minimum to the part.
    w.find("Show results for");
    w.click("All parts");
    w.click_last("Cover");
    assert_eq!(w.app.results.shown_part(), Some(w.part("Cover")));
    assert!(faces(&w) < all);
    let data = w.app.results.current_plot_data().unwrap();
    let in_cover = |i: usize| cover.nodes.contains(&i);
    let highest = (0..results.von_mises.len())
        .filter(|&i| in_cover(i))
        .map(|i| results.von_mises[i])
        .fold(0.0, f64::max);
    assert_eq!(data.max, highest);
    assert_eq!(w.app.results.legend_range()[1], highest);
    let pins = w.app.results.extremes().unwrap();
    assert!(in_cover(pins.max.node) && in_cover(pins.min.node));
    w.app.results.refresh_hot_spots();
    let rows = w.app.results.hot_rows().unwrap();
    assert!(
        rows.iter()
            .all(|r| in_cover(r.spot.node) && r.part == Some(w.part("Cover")))
    );
    assert!(rows[0].place.ends_with("of 'Cover'"), "{}", rows[0].place);
}

#[test]
fn a_one_part_study_has_no_assembly_sections_in_its_results() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = Window::new();
    let [plate, _, _] = solids();
    w.import("plate.step", &build_step(&plate).unwrap());
    let part = w.app.doc.project().parts[0].id;
    let study = w.app.doc.active_study().unwrap().id;
    let materials = simplesim_core::materials::starter_materials();
    crate::layout::materials_tab::assign_material(&mut w.app.doc, study, &materials[0]).unwrap();
    let faces: Vec<_> = w.app.doc.project().parts[0]
        .faces
        .iter()
        .map(|f| f.id)
        .collect();
    use simplesim_core::{Command, FixtureKind, LoadKind, Magnitude, Target};
    let target = |f| Target::Faces {
        part,
        faces: vec![f],
    };
    for command in [
        Command::AddFixture {
            study,
            name: "Held".into(),
            target: target(faces[0]),
            kind: FixtureKind::Fixed,
        },
        Command::AddLoad {
            study,
            name: "Push".into(),
            target: target(faces[1]),
            kind: LoadKind::Pressure {
                value: Magnitude::Value(1.0),
            },
        },
    ] {
        w.app.doc.apply(command).unwrap();
    }
    w.app.pending_action = Some(crate::actions::Action::Run);
    w.frames(2);
    w.until("the run", |a| {
        a.run.running_study().is_none() && a.results.results().is_some()
    });
    w.app.right_tab = crate::app::RightTab::Results;
    w.size = egui::vec2(1500.0, 4000.0);
    w.frames(3);
    w.find("Plots in the cycle");
    for text in [
        "Show results for",
        "Parts (",
        "Joints (",
        "Connectors (",
        "Notes (",
    ] {
        assert!(!w.shows(text), "{text}");
    }
    let text = report_text(&w);
    assert!(
        text.contains("CAD file") && text.contains("Material"),
        "{text}"
    );
    for unwanted in ["Materials", "Joints", "Connectors", "Results per part"] {
        assert!(
            !text.contains(unwanted),
            "'{unwanted}' in a one-part report:\n{text}"
        );
    }
}

#[test]
fn a_click_on_results_and_a_fixture_of_the_second_part_stay_on_that_part() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    // Both plates number their faces alike; the second one is held.
    let mut w = run_bolted_held("Cover", "Base");
    let results = w.app.results.shared_results().unwrap();
    let cover = w.part("Cover");
    let nodes = (results.mesh.parts.iter())
        .find(|p| p.keys.part == cover)
        .unwrap()
        .nodes
        .clone();

    let project = w.app.doc.project();
    let study = w.app.doc.active_study().unwrap();
    let fixture = project.fixture_cell(study.fixture_cell).unwrap().fixtures[0].id;
    let shape = crate::results::reactions::focus_shape(project, &results, fixture).unwrap();
    assert!(!shape.triangles.is_empty());
    assert!(shape.triangles.iter().flatten().all(|n| nodes.contains(n)));

    // A ray at the cover's top face reads a node of the cover (there is no graphics card
    // in a test, so the surface is built here as the view builds it).
    let surface = crate::view3d::scene::ResultsSurface::new(w.app.view.results().unwrap(), None);
    let (node, point) = surface
        .pick_node(Vec3::new(30.0, 15.0, 100.0), -Vec3::Z)
        .unwrap();
    assert!(nodes.contains(&node), "{node}");
    w.app
        .results
        .set_probe(node, point.to_array().map(f64::from), None);
    w.app.results.keep_probe().unwrap();
    let kept = w.app.results.picked().points()[0];
    assert!((kept[2] - 16.0).abs() < 1e-6, "{kept:?}");

    // "Refine here" makes a local size on each part the hint names.
    let key = |part, face| {
        results
            .mesh
            .face_key(part, simplesim_core::FaceId(face))
            .unwrap()
    };
    let base = w.part("Base");
    let mut hint = w.app.results.refine_hint().unwrap().clone();
    hint.faces = vec![key(cover, 3), key(base, 3)];
    for element in &mut hint.worst {
        element.percent = 90.0;
        element.suggested_size = 2.0;
    }
    let study = w.app.doc.active_study().unwrap().id;
    let mesh = Some(results.mesh.as_ref());
    crate::results::refine::apply_refine(&mut w.app.doc, study, &hint, mesh).unwrap();
    let cell = w.app.doc.active_study().unwrap().mesh_cell;
    let controls = &w
        .app
        .doc
        .project()
        .mesh_cell(cell)
        .unwrap()
        .settings
        .controls;
    let regions: Vec<_> = (controls.iter())
        .map(|c| match &c.region {
            simplesim_core::MeshRegion::Target {
                target: simplesim_core::Target::Faces { part, faces },
            } => (*part, faces.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    let three = vec![simplesim_core::FaceId(3)];
    assert_eq!(regions, [(cover, three.clone()), (base, three)]);
}

/// The text of the report of the active study.
fn report_text(w: &Window) -> String {
    let results = w.app.results.shared_results();
    let document = simplesim_report::build(&simplesim_report::ReportInput {
        project: w.app.doc.project(),
        study: w.app.doc.active_study().unwrap().id,
        results: results.as_deref(),
        pictures: Default::default(),
        logo: None,
        date: "2026-12-23".into(),
        criterion: Default::default(),
        results_stale: false,
    })
    .unwrap();
    (simplesim_report::layout::layout(&document).iter())
        .map(simplesim_report::layout::Page::text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// An edit that does not come from the window's own buttons (an AI suggestion applied, any
/// command) gets its joints found too, in the same undo step.
#[test]
fn joints_are_found_after_an_edit_from_anywhere() {
    if !gmsh() {
        return;
    }
    let _idle = WaitForGmsh;
    let mut w = bolted();
    let study = w.app.doc.active_study().unwrap().id;
    assert_eq!(joint_kinds(&w).len(), 1);
    let cover = w.part("Cover");
    w.app
        .doc
        .apply(simplesim_core::Command::SetPartPlacement {
            part: cover,
            placement: Some(simplesim_core::Placement::moved(simplesim_core::Vec3::new(
                0.0, 0.0, 5.0,
            ))),
        })
        .unwrap();
    w.ready();
    assert!(joint_kinds(&w).is_empty(), "moved away");
    assert!(simplesim_core::assembly::joints_current(
        w.app.doc.project(),
        study
    ));
    w.app.doc.undo();
    w.ready();
    assert_eq!(joint_kinds(&w).len(), 1, "one undo takes both back");
}
