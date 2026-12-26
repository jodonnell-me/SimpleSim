//! A fine model from the CAD part to the stress (issue #354): the full part is
//! meshed and run, a box is cut out of the same CAD part and meshed finely, and the piece is
//! solved with its cut faces moved as the full run moved them. Loads and fixtures are the
//! study's own, by the part's face ids. Needs Gmsh; without it the test is skipped unless
//! `SIMPLESIM_REQUIRE_GMSH=1`.
//!
//! Reference: a thick tube under internal pressure p (Lamé; Timoshenko & Goodier, *Theory of
//! Elasticity*, §28, as in docs/BENCHMARKS.md, to be checked there):
//! σ_θ(r) = p a² / (b² − a²) · (1 + b²/r²), σ_r(r) = p a² / (b² − a²) · (1 − b²/r²).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use simplesim_core::run::{Point, RunControl};
use simplesim_core::*;
use simplesim_mesh::{
    FaceInBox, FineArea, Solid, build_step, import_cad, mesh_fine_area, mesh_part,
};
use simplesim_solver::{CoarseRun, SolveInput, cut_face_nodes, solve, solve_submodel};

/// Inner and outer radius, length (mm), pressure (MPa).
const A: f64 = 50.0;
const B: f64 = 100.0;
const LENGTH: f64 = 20.0;
const P: f64 = 10.0;
/// Allowed difference of the stress from Lamé, as a share of the largest stress.
const TOLERANCE: f64 = 0.01;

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

fn quarter_tube() -> Part {
    let round = |r: f64| Solid::cylinder([0.0; 3], [0.0, 0.0, LENGTH], r);
    let solid = round(B)
        .cut(round(A))
        .intersect(Solid::cuboid([0.0; 3], [2.0 * B, 2.0 * B, LENGTH]));
    let bytes = build_step(&solid).unwrap();
    let cad = import_cad("tube.step", &bytes).unwrap();
    Part {
        body: None,
        placement: None,
        file_geometry: None,
        id: PartId(1),
        name: "Tube".into(),
        step: StepFile::new("tube.step", bytes),
        faces: Arc::new(cad.faces),
        edges: Arc::new(cad.edges),
        division: None,
        split_lines: Vec::new(),
        shell: None,
    }
}

/// (σ_θ, σ_r) at `p` from a stress (xx, yy, zz, xy, yz, zx).
fn polar(s: &[f64; 6], p: Point) -> (f64, f64) {
    let r = f64::hypot(p[0], p[1]);
    let (c, n) = (p[0] / r, p[1] / r);
    (
        s[0] * n * n + s[1] * c * c - 2.0 * s[3] * n * c,
        s[0] * c * c + s[1] * n * n + 2.0 * s[3] * n * c,
    )
}

fn lame(p: Point) -> (f64, f64) {
    let k = P * A * A / (B * B - A * A);
    let q = B * B / (p[0] * p[0] + p[1] * p[1]);
    (k * (1.0 + q), k * (1.0 - q))
}

#[test]
fn a_piece_of_a_tube_has_the_stress_of_lame() {
    if !gmsh() {
        return;
    }
    let part = quarter_tube();
    let target = |faces: Vec<FaceId>| Target::Faces {
        part: part.id,
        faces,
    };
    // Rollers on the two cuts of the tube and on both ends: plane strain.
    let flat = (part.faces.iter())
        .filter(|f| f.kind == FaceKind::Plane)
        .map(|f| f.id)
        .collect::<Vec<_>>();
    assert_eq!(flat.len(), 4);
    let bore = (part.faces.iter())
        .filter(|f| f.kind == FaceKind::Cylinder)
        .min_by(|a, b| a.area.total_cmp(&b.area))
        .unwrap()
        .id;
    let fixtures = [Fixture {
        id: FixtureId(1),
        name: "Rollers".into(),
        suppressed: false,
        target: target(flat),
        kind: FixtureKind::Roller,
    }];
    let loads = [Load {
        id: LoadId(1),
        name: "Pressure".into(),
        suppressed: false,
        target: target(vec![bore]),
        kind: LoadKind::Pressure { value: P.into() },
    }];
    let steel = Material {
        orthotropic: None,
        id: MaterialId(1),
        name: "Steel".into(),
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: None,
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::User,
    };
    let settings = MeshSettings {
        element: ElementOrder::Quadratic,
        size: MeshSize::Value { size: 12.0 },
        ..Default::default()
    };
    let control = RunControl::new();
    let full_mesh = mesh_part(&part, &settings, &control).unwrap();

    // A piece at the middle of the bore, from one end to half the length.
    let area = FineArea {
        low: [22.0, 22.0, -1.0],
        high: [55.0, 55.0, 10.0],
        size: Some(3.0),
        element: ElementOrder::Quadratic,
        full_mesh: Some(&full_mesh),
    };
    let fine = mesh_fine_area(&part, &area, &control).unwrap();
    assert_eq!(fine.faces[&bore].place, FaceInBox::Partly);
    // The study's fixtures and loads, on their faces that are in the piece.
    let here = |t: &Target| match t {
        Target::Faces { part, faces } => Target::Faces {
            part: *part,
            faces: (faces.iter().copied())
                .filter(|f| fine.faces[f].place != FaceInBox::Outside)
                .collect(),
        },
        other => other.clone(),
    };
    let mut fine_fixtures = fixtures.clone();
    fine_fixtures[0].target = here(&fixtures[0].target);
    let mut fine_loads = loads.clone();
    fine_loads[0].target = here(&loads[0].target);

    let input = |mesh, fixtures, loads| SolveInput {
        material_orientation: None,
        mesh,
        material: &steel,
        fixtures,
        loads,
        face_groups: &[],
        dimension: Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &part.faces,
        coordinate_systems: &[],
    };
    let full = solve(&input(&full_mesh, &fixtures, &loads), &control).unwrap();
    let cut: Vec<FaceId> = fine.cut_faces.iter().map(|c| c.id).collect();
    let cut = cut_face_nodes(&fine.mesh, &cut).unwrap();
    let coarse = CoarseRun {
        mesh: &full_mesh,
        displacement: &full.displacement,
    };
    let out = solve_submodel(
        &input(&fine.mesh, &fine_fixtures, &fine_loads),
        &coarse,
        &cut,
        &control,
    )
    .unwrap();
    assert!(out.fields.checks.all_ok(), "{:?}", out.fields.checks);

    // Away from the cut: 8 mm, about a quarter of the piece.
    let inner = |p: &Point| p[0].min(p[1]) > 30.0 && p[0].max(p[1]) < 47.0 && p[2] < 2.0;
    let highest = lame([A, 0.0, 0.0]).0;
    let worst = |nodes: &[Point], stress: &[[f64; 6]]| {
        let mut worst = (0, 0.0_f64);
        for (p, s) in nodes.iter().zip(stress).filter(|(p, _)| inner(p)) {
            let (got, want) = (polar(s, *p), lame(*p));
            let off = (got.0 - want.0).abs().max((got.1 - want.1).abs());
            worst = (worst.0 + 1, worst.1.max(off / highest));
        }
        worst
    };
    let (n, fine_off) = worst(&fine.mesh.nodes, &out.fields.stress);
    let (_, full_off) = worst(&full_mesh.nodes, &full.stress);
    println!("largest difference: fine {fine_off:.5} at {n} nodes, full run {full_off:.5}");
    assert!(n > 100);
    assert!(fine_off < TOLERANCE, "{fine_off}");
}
