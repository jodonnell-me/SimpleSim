//! NAFEMS LE1 and LE10 at the coarsest mesh (issue #42): the pull-request level. The
//! full set of sizes runs in the nightly suite. Needs Gmsh; without it the tests are
//! skipped unless `SIMPLESIM_REQUIRE_GMSH=1`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_bench::cases;
use simplesim_bench::run::{SizeLabel, prepare, run_once};
use simplesim_core::ElementOrder;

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

/// Coarsest mesh, Tet4 and Tet10: every run finishes, the reactions balance the load and
/// the stress has the right sign and size (a wrong sign, unit or support would be off by
/// far more than the bound; the accuracy bands themselves are gated by the nightly run).
#[test]
fn coarse_meshes_run_and_give_the_right_kind_of_answer() {
    if !gmsh() {
        return;
    }
    let t = std::time::Instant::now();
    for case in [cases::nafems_le1(), cases::nafems_le10()] {
        let mut prep = prepare(&case).unwrap();
        for order in [ElementOrder::Quadratic, ElementOrder::Linear] {
            let r = run_once(&case, &mut prep, order, SizeLabel::Coarse);
            println!(
                "{} {} coarse: {} nodes, {:?}",
                r.case,
                r.element,
                r.nodes,
                r.measures
                    .iter()
                    .map(|m| (m.value, m.error))
                    .collect::<Vec<_>>()
            );
            assert!(
                r.failure.is_none(),
                "{} {}: {:?}",
                r.case,
                r.element,
                r.failure
            );
            let fb = r.force_balance_error.unwrap();
            assert!(fb < 1e-6, "{} {} force balance {fb}", r.case, r.element);
            let m = &r.measures[0];
            let (value, error) = (m.value.unwrap(), m.error.unwrap());
            assert!(value * m.reference > 0.0, "{}: wrong sign {value}", r.case);
            if r.element == "Tet10" {
                // A sanity bound for the coarsest mesh, not a gate (the gates run nightly).
                assert!(error < 0.25, "{}: Tet10 error {error}", r.case);
            }
        }
    }
    let elapsed = t.elapsed().as_secs_f64();
    println!("LE1 + LE10 coarse took {elapsed:.1} s");
    assert!(elapsed < 60.0, "took {elapsed:.1} s (limit 60 s)");
}

/// The LE10 file with split faces is the original part with extra edges at z = 0 only,
/// and the line support finds nodes on that edge (and only there).
#[test]
fn le10_split_file_matches_the_original_and_the_line_has_nodes() {
    if !gmsh() {
        return;
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../verification/models");
    let original = std::fs::read(dir.join("nafems_le10.step")).unwrap();
    let committed = std::fs::read(dir.join("nafems_le10_split.step")).unwrap();
    let regenerated = simplesim_mesh::testing::split_step_at_z(&original, 0.0).unwrap();
    let load = |bytes: &[u8]| simplesim_mesh::import_cad("part.step", bytes).unwrap();
    let (a, b, c) = (load(&original), load(&committed), load(&regenerated));
    let area = |p: &simplesim_mesh::ImportedPart| p.faces.iter().map(|f| f.area).sum::<f64>();
    assert_eq!(a.faces.len(), 6);
    assert_eq!(b.faces.len(), 10, "the committed split file changed");
    assert_eq!(c.faces.len(), b.faces.len());
    assert!((area(&a) - area(&b)).abs() < 1e-6 * area(&a));
    assert!((area(&b) - area(&c)).abs() < 1e-6 * area(&b));

    // The line support: nodes exist, lie on z = 0, and Tet10 has about twice as many
    // (corner plus mid-edge nodes) as Tet4.
    let case = cases::nafems_le10();
    let hook = case.extra_constraints.unwrap();
    let mut counts = Vec::new();
    for order in [ElementOrder::Linear, ElementOrder::Quadratic] {
        let part = simplesim_core::Part {
            id: simplesim_core::PartId(1),
            name: "le10".into(),
            step: simplesim_core::StepFile::new("nafems_le10_split.step", committed.clone()),
            faces: std::sync::Arc::new(b.faces.clone()),
        };
        let settings = simplesim_core::MeshSettings {
            element: order,
            size: simplesim_core::MeshSize::Value { size: 450.0 },
            min_size: None,
            curvature: None,
            controls: Vec::new(),
        };
        let mesh =
            simplesim_mesh::mesh_part(&part, &settings, &simplesim_core::run::RunControl::new())
                .unwrap();
        let line = hook(&mesh);
        assert!(
            line.iter()
                .all(|&(n, dir)| dir == 2 && mesh.nodes[n][2].abs() < 1e-3)
        );
        counts.push(line.len());
    }
    println!(
        "line support nodes: Tet4 {}, Tet10 {}",
        counts[0], counts[1]
    );
    assert!(counts[0] >= 4, "too few line nodes: {counts:?}");
    assert_eq!(counts[1], 2 * counts[0] - 1, "Tet10 line nodes {counts:?}");
}
