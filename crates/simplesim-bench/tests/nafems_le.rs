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
/// and the line EE' has nodes (only on z = 0).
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

    // The line EE' is one CAD edge: the outer ellipse at z = 0, from E = (3250, 0, 0) to
    // E' = (0, 2750, 0).
    let ee = simplesim_bench::case::resolve_part_edges(&b.edges, &[cases::line_ee()]).unwrap();
    assert_eq!(ee.len(), 1);
    let edge = b.edges.iter().find(|e| e.id == ee[0]).unwrap();
    let ends = [edge.start, edge.end];
    let near = |p: simplesim_core::Vec3, q: [f64; 3]| {
        (p.x - q[0]).abs() < 1e-6 && (p.y - q[1]).abs() < 1e-6 && (p.z - q[2]).abs() < 1e-6
    };
    assert!(
        ends.iter().any(|p| near(*p, [3250.0, 0.0, 0.0])),
        "{ends:?}"
    );
    assert!(
        ends.iter().any(|p| near(*p, [0.0, 2750.0, 0.0])),
        "{ends:?}"
    );

    // The line nodes found by position: they exist, lie on z = 0, and Tet10 has about
    // twice as many (corner plus mid-edge nodes) as Tet4.
    let mut counts = Vec::new();
    for order in [ElementOrder::Linear, ElementOrder::Quadratic] {
        let mesh = le10_mesh(&committed, &b, order);
        let line = cases::line_support(&mesh);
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

/// The LE10 part at the coarse size (450 mm).
fn le10_mesh(
    step: &[u8],
    imported: &simplesim_mesh::ImportedPart,
    order: ElementOrder,
) -> simplesim_core::run::FeMesh {
    let part = simplesim_core::Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: simplesim_core::PartId(1),
        name: "le10".into(),
        step: simplesim_core::StepFile::new("nafems_le10_split.step", step.to_vec()),
        faces: std::sync::Arc::new(imported.faces.clone()),
        edges: std::sync::Arc::new(imported.edges.clone()),
        division: None,
        split_lines: Vec::new(),
    };
    let settings = simplesim_core::MeshSettings {
        element: order,
        size: simplesim_core::MeshSize::Value { size: 450.0 },
        min_size: None,
        curvature: None,
        controls: Vec::new(),
        adaptive: None,
        draft_shells: false,
    };
    simplesim_mesh::mesh_part(&part, &settings, &simplesim_core::run::RunControl::new()).unwrap()
}

/// What one LE10 solve gives: the displacement of every node and sigma_yy at D.
struct Le10Solve {
    displacement: Vec<[f64; 3]>,
    syy_at_d: f64,
}

/// Solves the LE10 project of the case on `mesh` with `fixtures` (and, when given, the
/// bench-only constraints of the line EE' as it was held before format version 5).
fn le10_solve(
    project: &simplesim_core::Project,
    mesh: &simplesim_core::run::FeMesh,
    fixtures: &[simplesim_core::Fixture],
    old_line_constraints: bool,
) -> Le10Solve {
    let s = &project.studies[0];
    let material = project
        .material(
            project
                .material_cell(s.material_cell)
                .unwrap()
                .material
                .unwrap(),
        )
        .unwrap();
    let loads = &project.load_cell(s.load_cell).unwrap().loads;
    let part = &project.parts[0];
    let input = simplesim_solver::SolveInput {
        mesh,
        material,
        material_orientation: None,
        fixtures,
        loads,
        face_groups: &project.face_groups,
        dimension: simplesim_core::Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &part.faces,
        coordinate_systems: &[],
    };
    let extra = if old_line_constraints {
        cases::line_support(mesh)
    } else {
        Vec::new()
    };
    let r = simplesim_solver::solve_with_extra_constraints(
        &input,
        &extra,
        &simplesim_core::run::RunControl::new(),
    )
    .unwrap();
    let case = cases::nafems_le10();
    let fields = simplesim_bench::case::Fields {
        displacement: r.displacement.clone(),
        stress: r.stress,
        von_mises: r.von_mises,
    };
    let syy_at_d =
        simplesim_bench::run::measure_value(mesh, &fields, &part.faces, &case.measures[0]).unwrap();
    Le10Solve {
        displacement: r.displacement,
        syy_at_d,
    }
}

/// The line support of LE10 as an app support on the CAD edge EE' holds exactly the
/// nodes the bench-only constraints held before (Tet4 and Tet10, mid-edge nodes too),
/// and gives the same answer to round-off: every displacement and sigma_yy at D.
#[test]
fn le10_edge_support_is_the_old_line_support_to_round_off() {
    if !gmsh() {
        return;
    }
    let case = cases::nafems_le10();
    let prep = prepare(&case).unwrap();
    let project = prep.project();
    let part = &project.parts[0];
    let fixtures = &project
        .fixture_cell(project.studies[0].fixture_cell)
        .unwrap()
        .fixtures;
    assert_eq!(fixtures.len(), 4);
    let line = &fixtures[3];
    let simplesim_core::Target::PartEdges { edges, .. } = &line.target else {
        panic!("the line EE' is not an edge support: {:?}", line.target);
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../verification/models");
    let step = std::fs::read(dir.join("nafems_le10_split.step")).unwrap();
    let imported = simplesim_mesh::import_cad("nafems_le10_split.step", &step).unwrap();
    assert_eq!(imported.edges, part.edges.as_slice());
    for order in [ElementOrder::Linear, ElementOrder::Quadratic] {
        let mesh = le10_mesh(&step, &imported, order);
        // The same nodes: on the edge's segments (and their mid nodes) = found by position.
        let mut by_edge: std::collections::BTreeSet<usize> = edges
            .iter()
            .flat_map(|e| mesh.edge_lines[e].iter().flatten().copied())
            .collect();
        if order == ElementOrder::Quadratic {
            for e in edges {
                for [a, b] in &mesh.edge_lines[e] {
                    let mid = mesh.tets.iter().zip(&mesh.mid).find_map(|(t, m)| {
                        simplesim_core::run::TET_EDGES
                            .iter()
                            .position(|[i, j]| {
                                (t[*i] == *a && t[*j] == *b) || (t[*i] == *b && t[*j] == *a)
                            })
                            .map(|k| m[k])
                    });
                    by_edge.insert(mid.unwrap());
                }
            }
        }
        let by_position: std::collections::BTreeSet<usize> = cases::line_support(&mesh)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(by_edge, by_position, "{order:?}: not the same nodes");

        let new = le10_solve(project, &mesh, fixtures, false);
        let old = le10_solve(project, &mesh, &fixtures[..3], true);
        let scale = old
            .displacement
            .iter()
            .flatten()
            .fold(0.0_f64, |m, v| m.max(v.abs()));
        let worst = new
            .displacement
            .iter()
            .flatten()
            .zip(old.displacement.iter().flatten())
            .fold(0.0_f64, |m, (a, b)| m.max((a - b).abs()));
        println!(
            "{order:?}: sigma_yy at D {:.15} (edge support) vs {:.15} (old), largest \
             displacement difference {worst:e} of {scale:e} mm",
            new.syy_at_d, old.syy_at_d
        );
        assert!(worst <= 1e-9 * scale, "{order:?}: {worst:e} of {scale:e}");
        assert!(
            (new.syy_at_d - old.syy_at_d).abs() <= 1e-9 * old.syy_at_d.abs(),
            "{order:?}: {} vs {}",
            new.syy_at_d,
            old.syy_at_d
        );
    }
}

/// Holding the line EE' is not the same as holding a whole face: the old app work-around
/// (the whole outer face held in Z instead of the line) gives a clearly different stress
/// at D, so the line support matters for LE10.
#[test]
fn le10_line_support_differs_from_holding_the_whole_outer_face() {
    if !gmsh() {
        return;
    }
    let case = cases::nafems_le10();
    let prep = prepare(&case).unwrap();
    let project = prep.project();
    let fixtures = &project
        .fixture_cell(project.studies[0].fixture_cell)
        .unwrap()
        .fixtures;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../verification/models");
    let step = std::fs::read(dir.join("nafems_le10_split.step")).unwrap();
    let imported = simplesim_mesh::import_cad("nafems_le10_split.step", &step).unwrap();
    let mesh = le10_mesh(&step, &imported, ElementOrder::Quadratic);
    let line = le10_solve(project, &mesh, fixtures, false);
    // Fixture 2 holds the outer face in X and Y; also hold it in Z, without the line.
    let mut wall = fixtures[..3].to_vec();
    wall[2].kind = simplesim_core::FixtureKind::Fixed;
    let face = le10_solve(project, &mesh, &wall, false);
    println!(
        "sigma_yy at D: line support {:.4} MPa, whole outer face held {:.4} MPa",
        line.syy_at_d, face.syy_at_d
    );
    assert!(
        (line.syy_at_d - face.syy_at_d).abs() > 0.01 * line.syy_at_d.abs(),
        "{} vs {}",
        line.syy_at_d,
        face.syy_at_d
    );
}
