//! Tests of 2D results in the app: the results panel with plane-stress and axisymmetric
//! results, the spun view and its probe, and (with Gmsh) whole runs of a plate with a hole
//! and a tube.
//!
//! With `SIMPLESIM_SAMPLES_DIR=<folder>` the Gmsh tests also save their projects there
//! (`plate-2d.ssim`, `tube-2d.ssim`), for `simplesim --screenshot --run`.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use glam::Vec3;
use simplesim_core::run::{PlaneFrame, RunControl, RunResults, study_inputs_hash};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{
    Axis, Command, Dimension, EdgeId, FixtureKind, ForceDirection, ForceDistribution, InPlaneAxes,
    LoadKind, MaterialId, Part, SectionId, SectionSource, StudyId, Target, Vec3 as V3,
};

use super::plots::{self, Plot};
use super::spin::{Spin, rotate_vector, rotation};
use super::{Freshness, ResultsPanel};
use crate::document::Document;
use crate::view3d::surface2d::tests::two_tri6;
use crate::view3d::{ColorMap, ResultsSurface, ViewState};

/// Axisymmetric results on the Tri6 tube wall of `surface2d` (r = 1..3, z = 0..1, axis Z
/// through the origin, section in the XZ plane), with a different stress at every node.
fn axisymmetric_results(doc: &Document) -> RunResults {
    let study = doc.active_study().unwrap().id;
    let mesh = two_tri6();
    let frame = mesh.plane.unwrap();
    let n = mesh.nodes.len();
    let stress: Vec<[f64; 6]> = (0..n)
        .map(|i| {
            let k = i as f64;
            frame.stress_to_world([10.0 + k, -5.0 + 2.0 * k, 100.0 - 9.0 * k, 3.0 * k])
        })
        .collect();
    RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        strain: Vec::new(),
        reactions: Vec::new(),
        dimension: Dimension::Axisymmetric,
        study,
        inputs_hash: study_inputs_hash(doc.project(), study).unwrap(),
        displacement: vec![[0.01, 0.0, 0.0]; n],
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
    }
}

#[test]
fn the_2d_plots_belong_to_their_kind_of_study() {
    let doc = Document::new();
    let mut view = ViewState::new();
    let mut panel = ResultsPanel::new();
    // No results: the 2D plots are not offered.
    assert!(!panel.is_available(Plot::HoopStress));
    panel.set_results(axisymmetric_results(&doc), &mut view);
    for plot in [Plot::HoopStress, Plot::RadialStress, Plot::AxialStress] {
        assert!(panel.is_available(plot), "{plot:?}");
    }
    for plot in [Plot::StressU, Plot::StressV] {
        assert!(!panel.is_available(plot));
        assert_eq!(
            panel.unavailable_reason(plot).unwrap(),
            "Only for plane stress and plane strain 2D studies."
        );
    }
    let r = panel.results().unwrap();
    let hoop = plots::plot_data(r, Plot::HoopStress, FosCriterion::VonMises).unwrap();
    assert_eq!(hoop.values, r.hoop_stress().unwrap());
    let radial = plots::plot_data(r, Plot::RadialStress, FosCriterion::VonMises).unwrap();
    assert!((radial.values[3] - 13.0).abs() < 1e-12);
    // Principal stresses, Tresca and the factor of safety work on 2D results too.
    for plot in [
        Plot::PrincipalP1,
        Plot::PrincipalP3,
        Plot::Tresca,
        Plot::FactorOfSafety,
        Plot::MeshQuality,
    ] {
        let data = plots::plot_data(r, plot, FosCriterion::VonMises).unwrap();
        assert_eq!(data.values.len(), r.mesh.nodes.len(), "{plot:?}");
    }
    let quality = plots::plot_data(r, Plot::MeshQuality, FosCriterion::VonMises).unwrap();
    assert_eq!(quality.element_values.unwrap().len(), 2);
    assert!(quality.values.iter().all(|&v| v >= 1.0));
    // A 3D result has no 2D plots.
    assert!(!Plot::HoopStress.applies_to(Dimension::Solid3d));
    assert!(Plot::StressU.applies_to(Dimension::PlaneStrain));
}

#[test]
fn a_2d_result_is_drawn_flat_and_face_on_and_spun_on_request() {
    let doc = Document::new();
    let mut view = ViewState::new();
    let mut panel = ResultsPanel::new();
    panel.set_results(axisymmetric_results(&doc), &mut view);
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    assert_eq!(panel.freshness(), Freshness::Current);
    let flat = view.results().unwrap();
    assert!(flat.mesh.is_2d(), "drawn flat: the 2D mesh itself");
    let surface = ResultsSurface::new(flat, None);
    assert_eq!(surface.tris.len(), 8, "Tri6: four triangles per element");
    // The camera looks along the plane normal (−Y for the XZ plane), axis up.
    view.apply_view_request();
    assert!((view.camera.back() - Vec3::new(0.0, -1.0, 0.0)).length() < 1e-6);
    assert!((view.camera.up() - Vec3::Z).length() < 1e-6);

    panel.set_spin(Spin::Wedge);
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    let spun = view.results().unwrap();
    assert!(!spun.mesh.is_2d());
    assert!(spun.mesh.nodes.len() > 20);
    // The colour bar and the max/min pins are the 2D result's.
    let r = panel.results().unwrap();
    let data = plots::plot_data(r, Plot::VonMises, FosCriterion::VonMises).unwrap();
    assert_eq!(panel.legend_range(), data.range);
    let pins = panel.extremes().unwrap();
    // A pin's node is a 2D node, and the drawn node of that index is at the same place.
    assert_eq!(spun.mesh.nodes[pins.max.node], r.mesh.nodes[pins.max.node]);

    // Spin is only for axisymmetric results; Show thickness only for plane stress.
    panel.set_spin(Spin::Off);
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    assert!(view.results().unwrap().mesh.is_2d());
}

#[test]
fn the_probe_on_the_spun_view_returns_the_2d_node_value() {
    let doc = Document::new();
    let mut view = ViewState::new();
    let mut panel = ResultsPanel::new();
    panel.set_results(axisymmetric_results(&doc), &mut view);
    panel.select(Plot::HoopStress);
    panel.set_spin(Spin::Full);
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    let r = panel.results().unwrap().clone();
    let frame: PlaneFrame = r.mesh.plane.unwrap();
    let hoop = r.hoop_stress().unwrap();
    let surface = ResultsSurface::new(view.results().unwrap(), None);
    let n = r.mesh.nodes.len();
    // Shoot rays at the outer wall (r = 3) from several angles round the axis.
    for degrees in [17.0_f64, 123.0, 250.0, 301.0] {
        let turn = rotation(frame.v, degrees.to_radians());
        let out = rotate_vector(&turn, frame.u);
        let on_wall = [3.0 * out[0], 3.0 * out[1], 0.37];
        let to = |p: [f64; 3]| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
        let origin = to(on_wall) + 10.0 * to(out);
        let hit = surface.pick_probe(origin, -to(out)).unwrap();
        assert!(hit.node >= n, "{degrees}°: a spun copy, not a 2D node");
        panel.set_probe(hit.node, hit.point.to_array().map(f64::from), hit.value);
        let probe = panel.probe().unwrap();
        assert!(probe.node < n);
        assert_eq!(
            probe.text,
            plots::value_text(Plot::HoopStress, hoop[probe.node]),
            "{degrees}°"
        );
        // That 2D node is on the outer wall, where the ray hit.
        assert!((frame.to_local(r.mesh.nodes[probe.node])[0] - 3.0).abs() < 1e-12);
    }
}

// ---- Whole runs (Gmsh) ----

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

fn v(x: f64, y: f64, z: f64) -> V3 {
    V3::new(x, y, z)
}

/// A document with `solid` as its only part, and a steel material.
fn document_with(name: &str, solid: &simplesim_mesh::Solid) -> (Document, Part, MaterialId) {
    let bytes = simplesim_mesh::build_step(solid).unwrap();
    let imported = simplesim_mesh::import_cad(name, &bytes).unwrap();
    // No 3D study: the 2D study is the project's first (and active when opened).
    let mut doc = Document::from_recovered(simplesim_core::Project::new(name));
    let created = doc
        .apply(Command::AddPart {
            name: name.trim_end_matches(".step").into(),
            step: simplesim_core::StepFile::new(name, bytes),
            faces: imported.faces,
            edges: Vec::new(),
        })
        .unwrap();
    let part = doc
        .project()
        .part(simplesim_core::PartId(created.created[0]))
        .unwrap()
        .clone();
    let steel = simplesim_core::materials::starter_materials()
        .into_iter()
        .find(|m| m.name.to_lowercase().contains("steel"))
        .unwrap();
    let material = MaterialId(
        doc.apply(Command::AddMaterial { material: steel })
            .unwrap()
            .created[0],
    );
    (doc, part, material)
}

/// Makes a 2D study with its section (edges found by the mesher) and makes it active.
fn new_2d_study(
    doc: &mut Document,
    part: &Part,
    material: MaterialId,
    dimension: Dimension,
    source: SectionSource,
    axes: InPlaneAxes,
    axis: Option<Axis>,
) -> (StudyId, SectionId, Vec<simplesim_core::SectionEdge>) {
    let shape = simplesim_mesh::section_shape(part, &source, &axes, axis.as_ref()).unwrap();
    assert_eq!(doc.project().studies.len(), 0);
    let out = doc
        .apply(Command::NewStudy2d {
            name: "2D study".into(),
            dimension,
            part: part.id,
            section_name: "2D shape".into(),
            source,
            axes,
            axis,
            edges: shape.edges.clone(),
        })
        .unwrap();
    let section = SectionId(out.created[0]);
    let study = StudyId(out.created[1]);
    doc.set_active_study(study);
    doc.apply(Command::SetStudyMaterial {
        study,
        material: Some(material),
    })
    .unwrap();
    (study, section, shape.edges)
}

/// The edges whose midpoint passes `test`.
fn edges_where(edges: &[simplesim_core::SectionEdge], test: impl Fn(V3) -> bool) -> Vec<EdgeId> {
    edges
        .iter()
        .filter(|e| test(e.midpoint))
        .map(|e| e.id)
        .collect()
}

fn save_sample(doc: &mut Document, name: &str) {
    if let Some(dir) = std::env::var_os("SIMPLESIM_SAMPLES_DIR") {
        let path = std::path::Path::new(&dir).join(name);
        doc.save_to(&path).unwrap();
    }
}

#[test]
fn a_plate_with_a_hole_runs_in_plane_stress_and_is_drawn_flat_or_as_a_slab() {
    if !gmsh_ready() {
        return;
    }
    let _gmsh = crate::testing::WaitForGmsh;
    // Plate 100 × 50 × 10 with a Ø20 hole; the 2D shape is its top face.
    let solid = simplesim_mesh::Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]).cut(
        simplesim_mesh::Solid::cylinder([50.0, 25.0, -1.0], [0.0, 0.0, 12.0], 10.0),
    );
    let (mut doc, part, material) = document_with("plate.step", &solid);
    let top = part
        .faces
        .iter()
        .find(|f| f.normal.is_some_and(|n| n.z > 0.5))
        .unwrap()
        .id;
    let (study, section, edges) = new_2d_study(
        &mut doc,
        &part,
        material,
        Dimension::PlaneStress { thickness: 10.0 },
        SectionSource::FlatFace { face: top },
        InPlaneAxes {
            u: v(1.0, 0.0, 0.0),
            v: v(0.0, 1.0, 0.0),
        },
        None,
    );
    let on = |e: Vec<EdgeId>| Target::Edges { section, edges: e };
    let left = edges_where(&edges, |m| m.x.abs() < 1e-6);
    let right = edges_where(&edges, |m| (m.x - 100.0).abs() < 1e-6);
    assert_eq!((left.len(), right.len()), (1, 1));
    doc.apply(Command::AddFixture {
        study,
        name: "Left end".into(),
        target: on(left),
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    doc.apply(Command::AddLoad {
        study,
        name: "Pull".into(),
        target: on(right),
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v(10_000.0, 0.0, 0.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();
    doc.apply(Command::SetMeshSettings {
        study,
        settings: simplesim_core::MeshSettings {
            element: simplesim_core::ElementOrder::Quadratic,
            ..Default::default()
        },
    })
    .unwrap();
    save_sample(&mut doc, "plate-2d.ssim");

    let results = crate::run::solve_study(doc.project(), study, &RunControl::new()).unwrap();
    assert_eq!(
        results.dimension,
        Dimension::PlaneStress { thickness: 10.0 }
    );
    assert!(results.mesh.is_2d());
    let mut view = ViewState::new();
    let mut panel = ResultsPanel::new();
    panel.set_results(results, &mut view);
    assert!(panel.is_available(Plot::StressU) && !panel.is_available(Plot::HoopStress));
    panel.select(Plot::StressU);
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    assert_eq!(panel.freshness(), Freshness::Current);
    assert!(view.results().unwrap().mesh.is_2d());
    // The pull (20 MPa away from the hole) is raised next to the hole.
    let r = panel.results().unwrap();
    let sxx = plots::plot_data(r, Plot::StressU, FosCriterion::VonMises).unwrap();
    assert!(sxx.max > 40.0, "stress raised at the hole: {}", sxx.max);
    // Show thickness: a closed slab, 10 mm thick, same colour bar.
    panel.set_show_thickness(true);
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    let slab = view.results().unwrap();
    assert!(!slab.mesh.is_2d());
    let (lo, hi) = simplesim_core::run::bounds_of(&slab.mesh.nodes).unwrap();
    assert!((hi[2] - lo[2] - 10.0).abs() < 1e-9);
    assert_eq!(panel.legend_range(), sxx.range);
}

#[test]
fn a_tube_runs_axisymmetric_and_spins_into_3d() {
    if !gmsh_ready() {
        return;
    }
    let _gmsh = crate::testing::WaitForGmsh;
    // Tube along Z: bore radius 50, outside 80, length 200.
    let solid = simplesim_mesh::Solid::cylinder([0.0; 3], [0.0, 0.0, 200.0], 80.0).cut(
        simplesim_mesh::Solid::cylinder([0.0, 0.0, -1.0], [0.0, 0.0, 202.0], 50.0),
    );
    let (mut doc, part, material) = document_with("tube.step", &solid);
    let (study, section, edges) = new_2d_study(
        &mut doc,
        &part,
        material,
        Dimension::Axisymmetric,
        SectionSource::Plane {
            origin: v(0.0, 0.0, 0.0),
            normal: v(0.0, -1.0, 0.0),
        },
        InPlaneAxes {
            u: v(1.0, 0.0, 0.0),
            v: v(0.0, 0.0, 1.0),
        },
        Some(Axis {
            origin: v(0.0, 0.0, 0.0),
            direction: v(0.0, 0.0, 1.0),
        }),
    );
    let on = |e: Vec<EdgeId>| Target::Edges { section, edges: e };
    let ends = edges_where(&edges, |m| m.z.abs() < 1e-6 || (m.z - 200.0).abs() < 1e-6);
    let bore = edges_where(&edges, |m| (m.x - 50.0).abs() < 1e-6);
    assert_eq!((ends.len(), bore.len()), (2, 1));
    doc.apply(Command::AddFixture {
        study,
        name: "Ends".into(),
        target: on(ends),
        kind: FixtureKind::Roller,
    })
    .unwrap();
    doc.apply(Command::AddLoad {
        study,
        name: "Bore pressure".into(),
        target: on(bore),
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(10.0),
        },
    })
    .unwrap();
    doc.apply(Command::SetMeshSettings {
        study,
        settings: simplesim_core::MeshSettings {
            element: simplesim_core::ElementOrder::Quadratic,
            ..Default::default()
        },
    })
    .unwrap();
    save_sample(&mut doc, "tube-2d.ssim");

    let results = crate::run::solve_study(doc.project(), study, &RunControl::new()).unwrap();
    assert_eq!(results.dimension, Dimension::Axisymmetric);
    // A sanity check of the plot, not a benchmark: the hoop stress at the bore is near
    // Lamé's thick-cylinder value p (b² + a²) / (b² − a²) (Timoshenko & Goodier, Theory
    // of Elasticity, 3rd ed., thick-walled cylinder — section to be checked).
    let lame = 10.0 * (80.0_f64.powi(2) + 50.0_f64.powi(2)) / (80.0_f64.powi(2) - 50.0_f64.powi(2));
    let mut view = ViewState::new();
    let mut panel = ResultsPanel::new();
    panel.set_results(results, &mut view);
    panel.select(Plot::HoopStress);
    panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
    let r = panel.results().unwrap().clone();
    let hoop = plots::plot_data(&r, Plot::HoopStress, FosCriterion::VonMises).unwrap();
    assert!(
        (hoop.max - lame).abs() < 0.05 * lame,
        "{} vs {lame}",
        hoop.max
    );
    for spin in [Spin::Full, Spin::Wedge] {
        panel.set_spin(spin);
        panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
        let spun = view.results().unwrap();
        let (lo, hi) = simplesim_core::run::bounds_of(&spun.mesh.nodes).unwrap();
        assert!(
            (hi[0] - 80.0).abs() < 1e-6 && (lo[2]).abs() < 1e-6 && (hi[2] - 200.0).abs() < 1e-6
        );
        // The probe on the outer wall reads the 2D value there.
        let surface = ResultsSurface::new(spun, None);
        let angle: f64 = 200.0_f64.to_radians();
        let out = Vec3::new(angle.cos() as f32, angle.sin() as f32, 0.0);
        let origin = out * 300.0 + Vec3::new(0.0, 0.0, 100.0);
        let hit = surface.pick_probe(origin, -out).unwrap();
        panel.set_probe(hit.node, hit.point.to_array().map(f64::from), hit.value);
        let probe = panel.probe().unwrap();
        assert!(probe.node < r.mesh.nodes.len());
        assert_eq!(
            probe.text,
            plots::value_text(Plot::HoopStress, hoop.values[probe.node])
        );
    }
}

#[test]
fn a_real_run_fills_the_store_with_its_time_and_the_next_run_replaces_it() {
    if !gmsh_ready() {
        return;
    }
    let _gmsh = crate::testing::WaitForGmsh;
    let solid = simplesim_mesh::Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]);
    let (mut doc, part, material) = document_with("run-store.step", &solid);
    let top = part
        .faces
        .iter()
        .find(|f| f.normal.is_some_and(|n| n.z > 0.5))
        .unwrap()
        .id;
    let (study, section, edges) = new_2d_study(
        &mut doc,
        &part,
        material,
        Dimension::PlaneStress { thickness: 10.0 },
        SectionSource::FlatFace { face: top },
        InPlaneAxes {
            u: v(1.0, 0.0, 0.0),
            v: v(0.0, 1.0, 0.0),
        },
        None,
    );
    let on = |e: Vec<EdgeId>| Target::Edges { section, edges: e };
    let left = edges_where(&edges, |m| m.x.abs() < 1e-6);
    let right = edges_where(&edges, |m| (m.x - 100.0).abs() < 1e-6);
    doc.apply(Command::AddFixture {
        study,
        name: "Left end".into(),
        target: on(left),
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    doc.apply(Command::AddLoad {
        study,
        name: "Pull".into(),
        target: on(right),
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v(1_000.0, 0.0, 0.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();

    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = doc;
    app.doc.set_active_study(study);
    let ctx = egui::Context::default();
    let run_once = |app: &mut crate::app::SimpleSimApp, previous: Option<std::time::Instant>| {
        app.start_run();
        assert!(app.error.is_none(), "{:?}", app.error);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            app.run_frame(&ctx);
            let done = app
                .store
                .get(study)
                .filter(|r| previous.is_none_or(|p| r.finished > p));
            if done.is_some() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the run did not finish"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        app.store.get(study).unwrap().finished
    };
    let first = run_once(&mut app, None);
    let stored = app.store.get(study).unwrap();
    assert_eq!(stored.results.study, study);
    assert!(stored.took > std::time::Duration::ZERO);
    assert_eq!(app.results.results().unwrap().study, study);
    let second = run_once(&mut app, Some(first));
    assert!(second > first, "the entry was replaced by the later run");
    assert!(app.store.last_took(study).unwrap() > std::time::Duration::ZERO);
}
