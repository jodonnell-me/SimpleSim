#![allow(clippy::unwrap_used)]
//! Whole-run tests of the diagrams: a cantilever is solved and the shear, moment and path
//! graphs are checked against statics (needs Gmsh).

use super::*;
use crate::document::Document;
use simplesim_core::run::{RunControl, RunResults};
use simplesim_core::{
    Command, FixtureKind, ForceDirection, ForceDistribution, LoadKind, Target, Vec3,
};

pub(crate) fn gmsh_ready() -> bool {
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
pub(crate) fn cantilever() -> (Document, RunResults) {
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
                system: None,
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

/// Statics of the cantilever: fixed at x = 0, P = 1000 N pulling down (-Z) at x = L = 100.
/// A to B runs along +X, so the cut normal is n = +X; the first cross direction is
/// e2 = Z (world Z made square to n) and e1 = e2 x n = Y (`section_forces`, module notes).
/// The force the B side puts on the A side is F = P = (0, 0, -1000): along e2, so
/// V2 = -1000 N and V1 = 0, and the axial force N = F.n = 0. Its moment about the cut
/// centroid is M = r x F with r = (L - x) n: M = (L - x) (n x e2) Pz = (L - x) (-e1) (-1000)
/// = +1000 (L - x) e1, so M1 = +1000 (L - x) N·mm, M2 = 0 and T = M.n = 0.
#[test]
fn a_cantilever_has_its_shear_in_v2_and_its_moment_in_m1_with_the_signs_of_statics() {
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
    let f0 = out.stations[0].forces.unwrap();
    let close = |v: [f64; 3], w: [f64; 3]| (0..3).all(|i| (v[i] - w[i]).abs() < 1e-9);
    assert!(close(f0.normal, [1.0, 0.0, 0.0]), "n = {:?}", f0.normal);
    assert!(close(f0.axis_1, [0.0, 1.0, 0.0]), "e1 = {:?}", f0.axis_1);
    assert!(close(f0.axis_2, [0.0, 0.0, 1.0]), "e2 = {:?}", f0.axis_2);
    for s in &out.stations {
        let f = s.forces.unwrap();
        let x = s.point[0];
        // V2 carries the load (negative: along -Z); V1 is near 0.
        assert!(
            (f.shear_2.unwrap() + 1000.0).abs() < 30.0,
            "V2 {} at x = {x}",
            f.shear_2.unwrap()
        );
        assert!(f.shear_1.abs() < 30.0, "V1 {} at x = {x}", f.shear_1);
        // M1 carries the moment (positive here); M2 is near 0 (2 % of the largest moment).
        let tol = 0.02 * 1000.0 * 100.0;
        let want = 1000.0 * (100.0 - x);
        assert!(
            (f.bending_1.unwrap() - want).abs() < tol,
            "M1 {} vs {want} at x = {x}",
            f.bending_1.unwrap()
        );
        assert!(f.bending_2.abs() < tol, "M2 {} at x = {x}", f.bending_2);
        // No torque and (by statics) no axial force; what shows is recovery error.
        assert!(
            f.torque.unwrap().abs() < tol * 0.1,
            "T {}",
            f.torque.unwrap()
        );
        assert!(f.axial.abs() < 100.0, "N {}", f.axial);
    }
    // The graphs carry the same numbers under the right names.
    let g = graphs(&Output::Section(out.clone()), DisplayUnits::MmNMpa);
    assert_eq!(g.len(), 4);
    let v2 = g[0].series.iter().find(|s| s.name == "V2").unwrap();
    assert!((v2.points[0].unwrap()[1] + 1000.0).abs() < 30.0);
    let m1 = g[1].series.iter().find(|s| s.name == "M1").unwrap();
    assert!(m1.points[0].unwrap()[1] > 0.0);
    assert_eq!(
        csv(&Output::Section(out), DisplayUnits::MmNMpa)
            .lines()
            .count(),
        51
    );
}

/// Results on the Tri6 rectangle of `surface2d` (x = 1..3, z = 0..1, in the XZ plane) with
/// a uniform 100 MPa pull in the plane's first direction.
fn flat_results(dimension: simplesim_core::Dimension) -> RunResults {
    use simplesim_core::run::von_mises;
    let mesh = crate::view3d::surface2d::tests::two_tri6();
    let frame = mesh.plane.unwrap();
    let n = mesh.nodes.len();
    let stress: Vec<[f64; 6]> = (0..n)
        .map(|_| frame.stress_to_world([100.0, 0.0, 0.0, 0.0]))
        .collect();
    RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        strain: Vec::new(),
        reactions: Vec::new(),
        dimension,
        study: simplesim_core::StudyId(1),
        inputs_hash: String::new(),
        displacement: vec![[0.0; 3]; n],
        von_mises: stress.iter().map(von_mises).collect(),
        stress,
        mesh: std::sync::Arc::new(mesh),
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: Default::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    }
}

fn across_the_rectangle() -> DiagramState {
    DiagramState {
        a: ["1.5".into(), "0".into(), "0.5".into()],
        b: ["2.5".into(), "0".into(), "0.5".into()],
        ..Default::default()
    }
}

#[test]
fn an_axisymmetric_study_gets_the_plain_not_available_message() {
    let results = flat_results(simplesim_core::Dimension::Axisymmetric);
    let err = make(&across_the_rectangle(), &results, DisplayUnits::MmNMpa).unwrap_err();
    assert!(
        err.contains("not available for axisymmetric studies"),
        "{err}"
    );
}

#[test]
fn a_2d_diagram_has_axial_shear_and_in_plane_moment_only_and_says_per_mm() {
    use simplesim_core::Dimension;
    // Plane stress, 4 mm thick: a uniform 100 MPa over the 1 mm cut line x 4 mm = 400 N.
    let results = flat_results(Dimension::PlaneStress { thickness: 4.0 });
    let Output::Section(out) =
        make(&across_the_rectangle(), &results, DisplayUnits::MmNMpa).unwrap()
    else {
        panic!("not a section diagram");
    };
    assert!(out.two_d && !out.per_mm);
    let f = out.stations.iter().find_map(|s| s.forces).unwrap();
    assert!((f.axial - 400.0).abs() < 1e-6, "N = {}", f.axial);
    assert!(f.shear_2.is_none() && f.torque.is_none() && f.bending_1.is_none());
    let g = graphs(&Output::Section(out.clone()), DisplayUnits::MmNMpa);
    assert_eq!(g.len(), 3, "shear, moment and axial; no torque graph");
    assert!(g.iter().all(|g| g.kind != data::GraphKind::Torque));
    assert!(!g[0].y_label.contains("per mm"));
    // The moment graph is the in-plane bending moment M = bending_2, one series.
    assert_eq!(g[1].series.len(), 1);
    assert_eq!(g[1].series[0].name, "M");
    let station = out
        .stations
        .iter()
        .position(|s| s.forces.is_some())
        .unwrap();
    let shown = g[1].series[0].points[station].unwrap()[1];
    assert!((shown - out.stations[station].forces.unwrap().bending_2).abs() < 1e-9);
    // Plane strain: per mm of thickness, so 100 MPa x 1 mm x 1 mm = 100 N per mm.
    let results = flat_results(Dimension::PlaneStrain);
    let Output::Section(out) =
        make(&across_the_rectangle(), &results, DisplayUnits::MmNMpa).unwrap()
    else {
        panic!("not a section diagram");
    };
    assert!(out.per_mm);
    let f = out.stations.iter().find_map(|s| s.forces).unwrap();
    assert!((f.axial - 100.0).abs() < 1e-6, "N = {}", f.axial);
    let g = graphs(&Output::Section(out), DisplayUnits::MmNMpa);
    assert!(g[0].y_label.contains("per mm") && g[1].y_label.contains("per mm"));
    assert!(g[2].y_label.contains("per mm"));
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
