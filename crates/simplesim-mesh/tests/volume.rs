//! Acceptance tests for issue #18: automatic Tet4/Tet10 volume mesh.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use simplesim_core::run::{FeMesh, Point, RunControl, Stage, TET_EDGES, tet_volume};
use simplesim_core::{
    ElementOrder, FaceKind, MeshSettings, MeshSize, Part, PartId, StepFile, Vec3,
};
use simplesim_mesh::{MeshError, import_cad, mesh_part, testing};

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
        panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
    }
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

fn part_from(name: &str, bytes: Vec<u8>) -> Part {
    let imported = import_cad(name, &bytes).expect("import");
    Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: PartId(1),
        name: name.into(),
        step: StepFile {
            file_name: name.into(),
            sha256: String::new(),
            size_bytes: bytes.len() as u64,
            bytes: Arc::new(bytes),
        },
        faces: Arc::new(imported.faces),
        edges: Arc::new(imported.edges),
        division: None,
        split_lines: Vec::new(),
    }
}

fn box_part() -> Part {
    part_from(
        "box.step",
        testing::box_step([100.0, 20.0, 10.0]).expect("box"),
    )
}

fn settings(order: ElementOrder, size: MeshSize) -> MeshSettings {
    MeshSettings {
        element: order,
        size,
        ..Default::default()
    }
}

fn mesh(part: &Part, s: &MeshSettings) -> FeMesh {
    mesh_part(part, s, &RunControl::new()).expect("mesh")
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn corner_volume(m: &FeMesh) -> f64 {
    m.tets.iter().map(|t| tet_volume(&m.nodes, t)).sum()
}

/// Volume of a Tet10 element from its curved geometry: the integral of the Jacobian
/// determinant with the 5-point degree-3 rule for tetrahedra (Keast 1971, rule 2 in
/// Zienkiewicz & Taylor, *The Finite Element Method*, 6th ed., table 5.3).
fn tet10_volume(m: &FeMesh, e: usize) -> f64 {
    let t = m.tets[e];
    let mm = m.mid[e];
    // Node order: corners 0..4, then mids in TET_EDGES order.
    let p: Vec<Point> = t.iter().chain(mm.iter()).map(|&i| m.nodes[i]).collect();
    let pts: [([f64; 4], f64); 5] = [
        ([0.25, 0.25, 0.25, 0.25], -0.8),
        ([0.5, 1.0 / 6.0, 1.0 / 6.0, 1.0 / 6.0], 0.45),
        ([1.0 / 6.0, 0.5, 1.0 / 6.0, 1.0 / 6.0], 0.45),
        ([1.0 / 6.0, 1.0 / 6.0, 0.5, 1.0 / 6.0], 0.45),
        ([1.0 / 6.0, 1.0 / 6.0, 1.0 / 6.0, 0.5], 0.45),
    ];
    let mut vol = 0.0;
    for (l, w) in pts {
        // Shape functions N_i = L_i (2 L_i - 1); N_edge = 4 L_a L_b, as functions of
        // the barycentric coordinates; derivatives w.r.t. (L1, L2, L3) with L0 = 1-ΣL.
        // dN/dL_k for k = 1..3 (L0 depends on them with derivative -1).
        let mut jac = [[0.0f64; 3]; 3]; // jac[k][axis] = d x_axis / d L_{k+1}
        // d(shape)/dL_a (treating the four as independent), then chain rule.
        let mut dn = [[0.0f64; 4]; 10];
        for i in 0..4 {
            dn[i][i] = 4.0 * l[i] - 1.0;
        }
        for (k, e) in TET_EDGES.iter().enumerate() {
            dn[4 + k][e[0]] = 4.0 * l[e[1]];
            dn[4 + k][e[1]] = 4.0 * l[e[0]];
        }
        for (n, x) in p.iter().enumerate() {
            for k in 0..3 {
                let d = dn[n][k + 1] - dn[n][0];
                for ax in 0..3 {
                    jac[k][ax] += d * x[ax];
                }
            }
        }
        let det = dot(jac[0], cross(jac[1], jac[2]));
        vol += w * det / 6.0;
    }
    vol
}

#[test]
fn box_tet4_is_valid_with_exact_volume_and_outward_faces() {
    if !gmsh_ready() {
        return;
    }
    let part = box_part();
    let m = mesh(&part, &MeshSettings::default());
    assert_eq!(m.validate(), Ok(()));
    assert!(!m.is_quadratic());
    assert!(rel(corner_volume(&m), 20_000.0) < 1e-9);
    assert_eq!(m.face_tris.len(), 6);
    for f in part.faces.iter() {
        let tris = m.face_tris.get(&f.id).expect("face has triangles");
        let area: f64 = tris
            .iter()
            .map(|t| {
                let n = cross(
                    sub(m.nodes[t[1]], m.nodes[t[0]]),
                    sub(m.nodes[t[2]], m.nodes[t[0]]),
                );
                0.5 * dot(n, n).sqrt()
            })
            .sum();
        assert!(rel(area, f.area) < 1e-9, "face {:?} area", f.id);
        let fnorm: Vec3 = f.normal.expect("plane normal");
        for t in tris {
            let n = cross(
                sub(m.nodes[t[1]], m.nodes[t[0]]),
                sub(m.nodes[t[2]], m.nodes[t[0]]),
            );
            assert!(dot(n, [fnorm.x, fnorm.y, fnorm.z]) > 0.0, "inward triangle");
        }
    }
}

#[test]
fn box_tet10_mid_nodes_are_at_edge_midpoints() {
    if !gmsh_ready() {
        return;
    }
    let part = box_part();
    let m = mesh(&part, &settings(ElementOrder::Quadratic, MeshSize::Auto));
    assert_eq!(m.validate(), Ok(()));
    assert!(m.is_quadratic());
    let corners: std::collections::HashSet<usize> = m.tets.iter().flatten().copied().collect();
    assert!(m.nodes.len() > corners.len());
    for (t, mids) in m.tets.iter().zip(&m.mid) {
        for (e, &mn) in TET_EDGES.iter().zip(mids) {
            let (a, b) = (m.nodes[t[e[0]]], m.nodes[t[e[1]]]);
            for ax in 0..3 {
                assert!(
                    (m.nodes[mn][ax] - 0.5 * (a[ax] + b[ax])).abs() < 1e-9,
                    "mid node off its edge midpoint"
                );
            }
        }
    }
    assert!(rel(corner_volume(&m), 20_000.0) < 1e-9);
}

#[test]
fn cylinder_tet10_mid_nodes_lie_on_the_curved_face() {
    if !gmsh_ready() {
        return;
    }
    let part = part_from(
        "cyl.step",
        testing::cylinder_step(10.0, 50.0).expect("cylinder"),
    );
    let m = mesh(&part, &settings(ElementOrder::Quadratic, MeshSize::Auto));
    assert_eq!(m.validate(), Ok(()));
    let curved = part
        .faces
        .iter()
        .find(|f| f.kind == FaceKind::Cylinder)
        .expect("curved face");
    // Mid nodes of the edges of the curved face's triangles.
    let mut mid_of: HashMap<[usize; 2], usize> = HashMap::new();
    for (t, mids) in m.tets.iter().zip(&m.mid) {
        for (e, &mn) in TET_EDGES.iter().zip(mids) {
            let mut k = [t[e[0]], t[e[1]]];
            k.sort_unstable();
            mid_of.insert(k, mn);
        }
    }
    let tris = &m.face_tris[&curved.id];
    assert!(!tris.is_empty());
    let mut checked = 0;
    for t in tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let mut k = [a, b];
            k.sort_unstable();
            let p = m.nodes[mid_of[&k]];
            let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
            assert!((r - 10.0).abs() < 1e-6, "mid node at radius {r}");
            checked += 1;
        }
    }
    assert!(checked > 0);
    let volume: f64 = (0..m.tets.len()).map(|e| tet10_volume(&m, e)).sum();
    let exact = std::f64::consts::PI * 100.0 * 50.0;
    assert!(rel(volume, exact) < 0.005, "volume {volume} vs {exact}");
}

#[test]
fn smaller_size_gives_more_elements() {
    if !gmsh_ready() {
        return;
    }
    let part = box_part();
    let coarse = mesh(
        &part,
        &settings(ElementOrder::Linear, MeshSize::Value { size: 10.0 }),
    );
    let fine = mesh(
        &part,
        &settings(ElementOrder::Linear, MeshSize::Value { size: 5.0 }),
    );
    assert!(fine.tets.len() > coarse.tets.len());
}

#[test]
fn bad_settings_are_rejected() {
    if !gmsh_ready() {
        return;
    }
    let part = box_part();
    let s = settings(ElementOrder::Linear, MeshSize::Value { size: 0.0 });
    assert!(matches!(
        mesh_part(&part, &s, &RunControl::new()),
        Err(MeshError::Input(_))
    ));
}

#[test]
fn cancelled_before_the_call() {
    if !gmsh_ready() {
        return;
    }
    let part = box_part();
    let c = RunControl::new();
    c.cancel();
    assert_eq!(
        mesh_part(&part, &MeshSettings::default(), &c),
        Err(MeshError::Cancelled)
    );
}

#[test]
fn progress_reports_meshing_and_counts() {
    if !gmsh_ready() {
        return;
    }
    let part = box_part();
    let c = RunControl::new();
    let m = mesh_part(&part, &MeshSettings::default(), &c).expect("mesh");
    let p = c.progress();
    assert_eq!(p.stage, Stage::Meshing);
    assert!((p.fraction - 0.3).abs() < 1e-12);
    assert_eq!(p.nodes, Some(m.nodes.len()));
    assert_eq!(p.elements, Some(m.tets.len()));
}

#[test]
fn bracket_meshes_quickly_and_validates() {
    if !gmsh_ready() {
        return;
    }
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/bracket.step"
    ))
    .expect("bracket.step");
    let part = part_from("bracket.step", bytes);
    for order in [ElementOrder::Linear, ElementOrder::Quadratic] {
        let t = Instant::now();
        let m = mesh(&part, &settings(order, MeshSize::Auto));
        let secs = t.elapsed().as_secs_f64();
        eprintln!(
            "bracket {:?}: {} nodes, {} elements, {secs:.2} s",
            order,
            m.nodes.len(),
            m.tets.len()
        );
        assert_eq!(m.validate(), Ok(()));
        // The 30 s limit of the issue is for release builds; debug is allowed more.
        let limit = if cfg!(debug_assertions) { 120.0 } else { 30.0 };
        assert!(secs < limit, "meshing took {secs} s");
    }
}
