//! `simplesim-bench save`: a case saved as a `.ssim` project opens again with its fixtures,
//! loads and the chosen mesh settings. Needs Gmsh; skipped without it unless
//! `SIMPLESIM_REQUIRE_GMSH=1`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_bench::cases;
use simplesim_bench::run::SizeLabel;
use simplesim_bench::save::save_case;
use simplesim_core::{ElementOrder, FixtureKind, MeshSize};

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
    );
    eprintln!("Gmsh not available: test skipped");
    false
}

#[test]
fn a_saved_case_opens_with_its_setup() {
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bar.ssim");
    let case = cases::bar();
    save_case(&case, &path, ElementOrder::Quadratic, SizeLabel::Coarse).unwrap();
    let project = simplesim_core::file::open(&path).unwrap();
    let study = &project.studies[0];
    let fixtures = &project.fixture_cell(study.fixture_cell).unwrap().fixtures;
    assert_eq!(fixtures.len(), case.fixtures.len());
    assert!(fixtures.iter().all(|f| f.kind == FixtureKind::Roller));
    let loads = &project.load_cell(study.load_cell).unwrap().loads;
    assert_eq!(loads.len(), case.loads.len());
    let mesh = &project.mesh_cell(study.mesh_cell).unwrap().settings;
    assert_eq!(mesh.element, ElementOrder::Quadratic);
    assert_eq!(
        mesh.size,
        MeshSize::Value {
            size: case.sizes[0]
        }
    );
}

/// A 2D case saves as a 2D study with its section, edge fixtures and edge loads, and the
/// saved file opens again.
#[test]
fn a_saved_2d_case_opens_with_its_section_and_edge_setup() {
    use simplesim_core::{Dimension, Target};
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lame-axisym.ssim");
    let case = cases::lame_axisym();
    save_case(&case, &path, ElementOrder::Quadratic, SizeLabel::Medium).unwrap();
    let project = simplesim_core::file::open(&path).unwrap();
    let study = &project.studies[0];
    assert_eq!(study.dimension, Dimension::Axisymmetric);
    let section = study.section.expect("a 2D study has a section");
    let fixtures = &project.fixture_cell(study.fixture_cell).unwrap().fixtures;
    assert_eq!(fixtures.len(), 2);
    for f in fixtures {
        assert!(
            matches!(&f.target, Target::Edges { section: s, edges } if *s == section && edges.len() == 1)
        );
    }
    let loads = &project.load_cell(study.load_cell).unwrap().loads;
    assert_eq!(loads.len(), 1);
    assert!(matches!(&loads[0].target, Target::Edges { .. }));
    let mesh = &project.mesh_cell(study.mesh_cell).unwrap().settings;
    assert_eq!(
        mesh.size,
        MeshSize::Value {
            size: case.sizes[1]
        }
    );
}

#[test]
fn a_case_with_a_bench_only_support_is_refused() {
    // NAFEMS LE3 pins two points with bench-only constraints, which a project cannot hold.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("le3.ssim");
    let case = cases::nafems_le3();
    assert!(case.extra_constraints.is_some());
    let err = save_case(&case, &path, ElementOrder::Quadratic, SizeLabel::Coarse).unwrap_err();
    assert!(err.contains("bench-only support"), "{err}");
    assert!(!path.exists());
}

/// NAFEMS LE10 holds its line EE' with an app support on the CAD edge (file format 5),
/// so it now saves; the saved file holds that edge fixture and the part's edges.
#[test]
fn le10_saves_with_its_line_support_on_the_edge() {
    use simplesim_core::{FixtureKind, Target};
    if !gmsh() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("le10.ssim");
    save_case(
        &cases::nafems_le10(),
        &path,
        ElementOrder::Quadratic,
        SizeLabel::Coarse,
    )
    .unwrap();
    let project = simplesim_core::file::open(&path).unwrap();
    assert!(!project.parts[0].edges.is_empty());
    let study = &project.studies[0];
    let fixtures = &project.fixture_cell(study.fixture_cell).unwrap().fixtures;
    assert_eq!(fixtures.len(), 4);
    let line = &fixtures[3];
    assert_eq!(line.name, "No Z movement on the line EE'");
    assert!(matches!(&line.target, Target::PartEdges { edges, .. } if edges.len() == 1));
    assert_eq!(
        line.kind,
        FixtureKind::Displacement {
            x: None,
            y: None,
            z: Some(0.0),
            system: None
        }
    );
}
