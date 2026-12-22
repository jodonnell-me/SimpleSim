//! The 2D edge editors along a local coordinate system, checked against the same case
//! along the global axes (the example plate and vessel, meshed and solved).
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use simplesim_core::coords::CsDefinition;
use simplesim_core::run::{RunControl, RunResults};
use simplesim_core::{Command, CsId, EdgeId, FixtureKind, Project, Vec3};

use crate::document::Document;
use crate::editors::edges::{EdgeDirection, EdgeLoadEditor};
use crate::editors::fixture_kinds::{EdgeFixtureKindEditor, FixtureChoice};
use crate::editors::load::LoadChoice;

fn example(name: &str) -> Document {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name);
    Document::open(&path).unwrap()
}

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH) but could not be loaded"
    );
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

/// A system turned about X, Y and Z by these angles (degrees).
fn system(doc: &mut Document, angles: [f64; 3]) -> CsId {
    let definition = CsDefinition::Typed {
        origin: Vec3::new(0.0, 0.0, 0.0),
        angles_deg: angles,
    };
    let out = doc
        .apply(Command::AddCoordinateSystem {
            name: "Turned".into(),
            definition,
        })
        .unwrap();
    CsId(out.created[0])
}

/// The first edge of the study's shape that no fixture or load uses.
fn free_edge(project: &Project) -> EdgeId {
    let study = &project.studies[0];
    let section = project.section(study.section.unwrap()).unwrap();
    let used: Vec<EdgeId> = project
        .fixture_cells
        .iter()
        .flat_map(|c| c.fixtures.iter().map(|f| &f.target))
        .chain(
            project
                .load_cells
                .iter()
                .flat_map(|c| c.loads.iter().map(|l| &l.target)),
        )
        .flat_map(|t| match t {
            simplesim_core::Target::Edges { edges, .. } => edges.clone(),
            _ => Vec::new(),
        })
        .collect();
    let edge = section.edges.iter().find(|e| !used.contains(&e.id));
    edge.unwrap().id
}

fn solve(doc: &Document) -> RunResults {
    let study = doc.active_study().unwrap().id;
    crate::run::solve_study(doc.project(), study, &RunControl::new()).unwrap()
}

fn same(a: &RunResults, b: &RunResults) {
    let largest = a
        .displacement
        .iter()
        .flatten()
        .fold(0.0_f64, |m, v| m.max(v.abs()));
    assert!(largest > 0.0);
    for (p, q) in a.displacement.iter().zip(&b.displacement) {
        for (x, y) in p.iter().zip(q) {
            assert!((x - y).abs() <= 1e-9 * largest, "{x} {y}");
        }
    }
}

/// The components along the global X and Y of (a, b) given along axes turned 30 degrees.
fn turned_30(a: f64, b: f64) -> [f64; 2] {
    let (s, c) = 30.0_f64.to_radians().sin_cos();
    [a * c - b * s, a * s + b * c]
}

fn force(doc: &Document, system: Option<CsId>, value: [f64; 2]) -> EdgeLoadEditor {
    let project = doc.project();
    let mut e = EdgeLoadEditor::new(project, &project.studies[0], LoadChoice::Force);
    e.edges.insert(free_edge(project));
    e.direction = EdgeDirection::InPlane;
    e.force_system = system;
    e.components = value.map(|v| format!("{v}"));
    e
}

#[test]
fn a_force_along_a_turned_system_solves_like_the_global_one_and_opens_again() {
    if !gmsh_ready() {
        return;
    }
    let _idle = crate::testing::WaitForGmsh;
    let mut turned = example("plate-2d.ssim");
    let id = system(&mut turned, [0.0, 0.0, 30.0]);
    let e = force(&turned, Some(id), [300.0, -120.0]);
    let project = turned.project();
    let command = e.command(project, &project.studies[0]).unwrap().unwrap();
    turned.apply(command).unwrap();

    // Opening it again shows the same numbers and system.
    let project = turned.project();
    let load = project.load_cells[0].loads.last().unwrap();
    let again = EdgeLoadEditor::edit(project, &project.studies[0], load).unwrap();
    assert_eq!(again.force_system, Some(id));
    assert_eq!(again.components, ["300".to_owned(), "-120".to_owned()]);

    let mut global = example("plate-2d.ssim");
    let e = force(&global, None, turned_30(300.0, -120.0));
    let project = global.project();
    let command = e.command(project, &project.studies[0]).unwrap().unwrap();
    global.apply(command).unwrap();
    same(&solve(&global), &solve(&turned));
}

fn movement(doc: &Document, system: Option<CsId>, value: [f64; 2]) -> EdgeFixtureKindEditor {
    let project = doc.project();
    let mut e =
        EdgeFixtureKindEditor::new(project, &project.studies[0], FixtureChoice::Displacement);
    e.edges.insert(free_edge(project));
    e.displacement.system = system;
    e.displacement.on = [true, true, false];
    e.displacement.text = [
        format!("{}", value[0]),
        format!("{}", value[1]),
        String::new(),
    ];
    e
}

#[test]
fn a_movement_along_a_turned_system_solves_like_the_global_one_and_opens_again() {
    if !gmsh_ready() {
        return;
    }
    let _idle = crate::testing::WaitForGmsh;
    let mut turned = example("plate-2d.ssim");
    let id = system(&mut turned, [0.0, 0.0, 30.0]);
    let e = movement(&turned, Some(id), [0.02, 0.01]);
    let project = turned.project();
    let command = e.command(project, &project.studies[0]).unwrap().unwrap();
    turned.apply(command).unwrap();

    let project = turned.project();
    let fixture = project.fixture_cells[0].fixtures.last().unwrap();
    let again = EdgeFixtureKindEditor::edit(project, fixture).unwrap();
    assert_eq!(again.displacement.system, Some(id));
    assert_eq!(again.displacement.text[..2], ["0.02", "0.01"]);
    assert!(!again.out_of_plane);

    let mut global = example("plate-2d.ssim");
    let e = movement(&global, None, turned_30(0.02, 0.01));
    let project = global.project();
    let command = e.command(project, &project.studies[0]).unwrap().unwrap();
    global.apply(command).unwrap();
    same(&solve(&global), &solve(&turned));
}

#[test]
fn a_tilted_system_is_refused_in_plain_words() {
    let mut doc = example("plate-2d.ssim");
    let id = system(&mut doc, [30.0, 0.0, 0.0]);
    let e = force(&doc, Some(id), [1.0, 0.0]);
    let project = doc.project();
    let why = e.command(project, &project.studies[0]).unwrap_err();
    assert!(why.contains("'Turned' is tilted out of the plane"), "{why}");
    let e = movement(&doc, Some(id), [1.0, 0.0]);
    let why = e
        .command(doc.project(), &doc.project().studies[0])
        .unwrap_err();
    assert!(why.contains("tilted out of the plane"), "{why}");
}

#[test]
fn an_axisymmetric_axial_movement_is_stored_along_z_not_y() {
    let doc = example("vessel-axisymmetric.ssim");
    let project = doc.project();
    let mut e = movement(&doc, None, [0.0, 0.5]);
    e.displacement.on = [false, true, false];
    let Some(Command::AddFixture { kind, .. }) = e.command(project, &project.studies[0]).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        kind,
        FixtureKind::Displacement {
            x: None,
            y: None,
            z: Some(0.5),
            system: None
        }
    );
    // One saved with the value along Y (which held nothing) says so when opened.
    let mut doc = example("vessel-axisymmetric.ssim");
    let study = doc.project().studies[0].id;
    let target = e.command(doc.project(), &doc.project().studies[0]).unwrap();
    let Some(Command::AddFixture { target, .. }) = target else {
        panic!()
    };
    doc.apply(Command::AddFixture {
        study,
        name: "Old".into(),
        target,
        kind: FixtureKind::Displacement {
            x: None,
            y: Some(0.0),
            z: None,
            system: None,
        },
    })
    .unwrap();
    let fixture = doc.project().fixture_cells[0].fixtures.last().unwrap();
    let again = EdgeFixtureKindEditor::edit(doc.project(), fixture).unwrap();
    assert!(again.out_of_plane);
    assert_eq!(again.displacement.on, [false; 3]);
    // The project says so without the support being opened, and so does every run.
    let said = "Support 'Old' does not hold the part along the axis. Open it and tick Axial \
                again.";
    let warnings = doc.project().warnings();
    assert_eq!(
        warnings.iter().filter(|w| w.message == said).count(),
        1,
        "{warnings:?}"
    );
    assert!(
        !example("vessel-axisymmetric.ssim")
            .project()
            .warnings()
            .iter()
            .any(|w| w.message.contains("along the axis"))
    );
    if gmsh_ready() {
        let results = solve(&doc);
        assert!(
            results.mesh.notes.iter().any(|n| n == said),
            "{:?}",
            results.mesh.notes
        );
    }
}
