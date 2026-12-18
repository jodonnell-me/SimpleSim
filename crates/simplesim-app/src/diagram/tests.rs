#![allow(clippy::unwrap_used)]
//! Whole-run tests of the diagrams: a cantilever is solved and the shear, moment and path
//! graphs are checked against statics (needs Gmsh).

use super::*;
use crate::document::Document;
use simplesim_core::run::RunControl;
use simplesim_core::{
    Command, FixtureKind, ForceDirection, ForceDistribution, LoadKind, Target, Vec3,
};

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
    );
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

/// A 100 x 10 x 10 mm bar along X, fixed at x = 0 with 1000 N pulling down (-Z) at x = 100.
fn cantilever() -> (Document, RunResults) {
    let solid = simplesim_mesh::Solid::cuboid([0.0; 3], [100.0, 10.0, 10.0]);
    let bytes = simplesim_mesh::build_step(&solid).unwrap();
    let imported = simplesim_mesh::import_cad("bar.step", &bytes).unwrap();
    let mut doc = Document::new();
    crate::import::add_part(&mut doc, "bar.step", bytes, imported.faces.clone()).unwrap();
    let study = doc.active_study().unwrap().id;
    let part = doc.active_study().unwrap().part.unwrap();
    let face_at = |nx: f64| {
        imported
            .faces
            .iter()
            .find(|f| f.normal.is_some_and(|n| (n.x - nx).abs() < 1e-9))
            .unwrap()
            .id
    };
    let on = |f| Target::Faces {
        part,
        faces: vec![f],
    };
    let steel = simplesim_core::materials::starter_materials()
        .into_iter()
        .find(|m| m.name.to_lowercase().contains("steel"))
        .unwrap();
    let material = doc
        .apply(Command::AddMaterial { material: steel })
        .unwrap()
        .created[0];
    doc.apply(Command::SetStudyMaterial {
        study,
        material: Some(simplesim_core::MaterialId(material)),
    })
    .unwrap();
    doc.apply(Command::AddFixture {
        study,
        name: "Wall".into(),
        target: on(face_at(-1.0)),
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    doc.apply(Command::AddLoad {
        study,
        name: "Tip".into(),
        target: on(face_at(1.0)),
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, 0.0, -1000.0),
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();
    // Quadratic elements, 4 mm: the draft mesh is too coarse for forces from the stress.
    doc.apply(Command::SetMeshSettings {
        study,
        settings: simplesim_core::MeshSettings {
            element: simplesim_core::ElementOrder::Quadratic,
            size: simplesim_core::MeshSize::Value { size: 4.0 },
            ..Default::default()
        },
    })
    .unwrap();
    let results = crate::run::solve_study(doc.project(), study, &RunControl::new()).unwrap();
    (doc, results)
}

#[test]
fn a_cantilever_has_constant_shear_and_a_straight_moment_diagram() {
    if !gmsh_ready() {
        return;
    }
    let (_doc, results) = cantilever();
    let state = DiagramState {
        a: ["25".into(), "5".into(), "5".into()],
        b: ["90".into(), "5".into(), "5".into()],
        ..Default::default()
    };
    let Output::Section(out) = make(&state, &results, DisplayUnits::MmNMpa).unwrap() else {
        panic!("not a section diagram");
    };
    assert_eq!(out.stations.len(), data::STATIONS);
    // Statics: V = 1000 N everywhere; |M| = 1000 * (100 - x) N·mm.
    for s in &out.stations {
        let f = s.forces.unwrap();
        let x = s.point[0];
        let v = (f.shear_1.powi(2) + f.shear_2.unwrap().powi(2)).sqrt();
        assert!((v - 1000.0).abs() < 30.0, "shear {v} at x = {x}");
        let m = (f.bending_1.unwrap().powi(2) + f.bending_2.powi(2)).sqrt();
        let want = 1000.0 * (100.0 - x);
        assert!(
            (m - want).abs() < 0.03 * 1000.0 * 100.0,
            "moment {m} vs {want} at x = {x}"
        );
    }
    // The graphs and the CSV have a row per station.
    let g = graphs(&Output::Section(out.clone()), DisplayUnits::MmNMpa);
    assert_eq!(g.len(), 4);
    assert_eq!(
        csv(&Output::Section(out), DisplayUnits::MmNMpa)
            .lines()
            .count(),
        51
    );
}

#[test]
fn a_path_through_the_bar_and_out_of_it_has_a_gap() {
    if !gmsh_ready() {
        return;
    }
    let (_doc, results) = cantilever();
    // From inside the bar to well beyond its free end.
    let state = DiagramState {
        kind: DiagramKind::Path,
        a: ["50".into(), "5".into(), "5".into()],
        b: ["150".into(), "5".into(), "5".into()],
        ..Default::default()
    };
    let Output::Path(out) = make(&state, &results, DisplayUnits::MmNMpa).unwrap() else {
        panic!("not a path graph");
    };
    assert_eq!(out.samples.len(), data::PATH_POINTS);
    assert!(out.samples[0].value.is_some());
    let last = out.samples.last().unwrap();
    assert!(
        last.value.is_none(),
        "the end of the path is outside the bar"
    );
    // Points beyond the end carry no value at all (a gap, never zero).
    let graph = data::path_graph(&out, DisplayUnits::MmNMpa);
    assert!(graph.series[0].points.last().unwrap().is_none());
}

#[test]
fn typed_points_are_read_in_display_units_and_errors_are_plain() {
    let t = |a: &str, b: &str, c: &str| [a.to_owned(), b.to_owned(), c.to_owned()];
    let p = read_point(&t("1", "2", "3"), DisplayUnits::Ips, "A").unwrap();
    assert!((p[0] - 25.4).abs() < 1e-12 && (p[2] - 76.2).abs() < 1e-12);
    let err = read_point(&t("1", "", "3"), DisplayUnits::MmNMpa, "B").unwrap_err();
    assert!(err.contains("Y of point B"), "{err}");
}

#[test]
fn a_click_on_the_part_sets_the_point_being_picked() {
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    assert!(!take_pick(&mut app, [1.0, 2.0, 3.0]));
    app.diagram.picking = Some(End::B);
    assert!(take_pick(&mut app, [12.5, 0.0, 3.0]));
    assert_eq!(
        app.diagram.b,
        ["12.5".to_owned(), "0".to_owned(), "3".to_owned()]
    );
    assert!(app.diagram.picking.is_none());
}

#[test]
fn the_diagram_buttons_need_results() {
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.pending_action = Some(Action::DiagramShearMoment);
    app.handle_pending_action();
    assert!(!app.diagram.open);
    assert!(app.status_note.contains("Run the study"));
}
