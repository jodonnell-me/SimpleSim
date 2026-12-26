//! Acceptance tests for issue #227: CAD edges of a 3D part (facts at import) and the
//! mesh nodes on them (`FeMesh::edge_lines`), Tet4 and Tet10.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use simplesim_core::run::{FeMesh, RunControl, TET_EDGES};
use simplesim_core::{
    EdgeKind, ElementOrder, MeshSettings, MeshSize, Part, PartEdge, PartId, StepFile,
};
use simplesim_mesh::{import_cad, mesh_part, testing};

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

fn part(name: &str, bytes: Vec<u8>) -> Part {
    let imported = import_cad(name, &bytes).expect("import");
    Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: PartId(1),
        name: name.into(),
        step: StepFile::new(name, bytes),
        faces: Arc::new(imported.faces),
        edges: Arc::new(imported.edges),
        division: None,
        split_lines: Vec::new(),
    }
}

fn mesh(part: &Part, order: ElementOrder, size: f64) -> FeMesh {
    let settings = MeshSettings {
        element: order,
        size: MeshSize::Value { size },
        ..Default::default()
    };
    mesh_part(part, &settings, &RunControl::new()).expect("mesh")
}

/// The box edge along X at y = 0, z = 0 (from (0,0,0) to (100,0,0)).
fn bottom_front_edge(p: &Part) -> &PartEdge {
    let on = |v: simplesim_core::Vec3| v.y.abs() < 1e-9 && v.z.abs() < 1e-9;
    let found: Vec<&PartEdge> = p
        .edges
        .iter()
        .filter(|e| on(e.start) && on(e.end) && on(e.midpoint))
        .collect();
    assert_eq!(found.len(), 1, "{:?}", p.edges);
    found[0]
}

#[test]
fn a_box_has_twelve_straight_edges_with_exact_facts() {
    if !gmsh_ready() {
        return;
    }
    let p = part("box.step", testing::box_step([100.0, 20.0, 10.0]).unwrap());
    assert_eq!(p.edges.len(), 12);
    assert!(p.edges.iter().all(|e| e.kind == EdgeKind::Line));
    let mut lengths: Vec<f64> = p.edges.iter().map(|e| e.length).collect();
    lengths.sort_by(f64::total_cmp);
    for (i, want) in [10.0, 20.0, 100.0].iter().enumerate() {
        for l in &lengths[4 * i..4 * i + 4] {
            assert!((l - want).abs() < 1e-9, "{lengths:?}");
        }
    }
    let e = bottom_front_edge(&p);
    assert!((e.length - 100.0).abs() < 1e-9);
    assert!((e.midpoint.x - 50.0).abs() < 1e-9);
    let ids: BTreeSet<u32> = p.edges.iter().map(|e| e.id.0).collect();
    assert_eq!(ids.len(), 12, "ids are unique");
    let fps: BTreeSet<&str> = p.edges.iter().map(|e| e.fingerprint.as_str()).collect();
    assert_eq!(fps.len(), 12, "fingerprints tell the edges apart");
    // The same file gives the same facts (fingerprints are stable).
    let again = part("box.step", testing::box_step([100.0, 20.0, 10.0]).unwrap());
    assert_eq!(again.edges, p.edges);
}

#[test]
fn a_cylinder_has_circle_edges() {
    if !gmsh_ready() {
        return;
    }
    let p = part("cyl.step", testing::cylinder_step(10.0, 30.0).unwrap());
    let arcs: Vec<&PartEdge> = p.edges.iter().filter(|e| e.kind == EdgeKind::Arc).collect();
    assert_eq!(arcs.len(), 2, "{:?}", p.edges);
    for a in arcs {
        assert!((a.length - 2.0 * std::f64::consts::PI * 10.0).abs() < 1e-6);
    }
}

/// The nodes of the mesh that lie on the segment (0,0,0)-(100,0,0), found by position.
fn nodes_on_bottom_front(mesh: &FeMesh) -> BTreeSet<usize> {
    mesh.nodes
        .iter()
        .enumerate()
        .filter(|(_, p)| p[1].abs() < 1e-9 && p[2].abs() < 1e-9)
        .map(|(i, _)| i)
        .collect()
}

fn mid_node(mesh: &FeMesh, a: usize, b: usize) -> Option<usize> {
    mesh.tets.iter().zip(&mesh.mid).find_map(|(t, m)| {
        TET_EDGES
            .iter()
            .position(|[i, j]| (t[*i], t[*j]) == (a, b) || (t[*i], t[*j]) == (b, a))
            .map(|k| m[k])
    })
}

#[test]
fn tet4_edge_lines_hold_exactly_the_nodes_on_the_cad_edge() {
    if !gmsh_ready() {
        return;
    }
    let p = part("box.step", testing::box_step([100.0, 20.0, 10.0]).unwrap());
    let e = bottom_front_edge(&p).id;
    let m = mesh(&p, ElementOrder::Linear, 10.0);
    assert_eq!(m.edge_lines.len(), 12, "every CAD edge has segments");
    let segs = &m.edge_lines[&e];
    // 100 mm at 10 mm: ten segments, which join end to end from x = 0 to x = 100.
    assert_eq!(segs.len(), 10, "{segs:?}");
    let on_edge: BTreeSet<usize> = segs.iter().flatten().copied().collect();
    assert_eq!(on_edge.len(), 11);
    assert_eq!(on_edge, nodes_on_bottom_front(&m));
    let total: f64 = segs
        .iter()
        .map(|[a, b]| (m.nodes[*a][0] - m.nodes[*b][0]).abs())
        .sum();
    assert!(
        (total - 100.0).abs() < 1e-9,
        "the segments cover the edge once"
    );
    // Every segment is an element edge.
    for [a, b] in segs {
        assert!(
            m.tets.iter().any(|t| t.contains(a) && t.contains(b)),
            "segment {a}-{b} is no element edge"
        );
    }
}

#[test]
fn tet10_edge_lines_give_the_corner_and_mid_side_nodes_on_the_cad_edge() {
    if !gmsh_ready() {
        return;
    }
    let p = part("box.step", testing::box_step([100.0, 20.0, 10.0]).unwrap());
    let e = bottom_front_edge(&p).id;
    let m = mesh(&p, ElementOrder::Quadratic, 10.0);
    let segs = &m.edge_lines[&e];
    assert_eq!(segs.len(), 10);
    let mut nodes: BTreeSet<usize> = segs.iter().flatten().copied().collect();
    for [a, b] in segs {
        let mid = mid_node(&m, *a, *b).expect("mid node");
        // The mid node is halfway between the corners, on the edge.
        let (pa, pb, pm) = (m.nodes[*a], m.nodes[*b], m.nodes[mid]);
        for k in 0..3 {
            assert!((pm[k] - 0.5 * (pa[k] + pb[k])).abs() < 1e-9);
        }
        nodes.insert(mid);
    }
    // 11 corners and 10 mid-side nodes: exactly the nodes of the mesh on that line.
    assert_eq!(nodes.len(), 21);
    assert_eq!(nodes, nodes_on_bottom_front(&m));
}

/// The MacNeal-Harder twisted beam (the nightly cases `mh-twisted-in-plane` and
/// `mh-twisted-out-of-plane`, coarse size 32 mm). Its STEP file, a loft through 19
/// sections, also holds the 19 section outlines as free curves (76 straight lines that
/// are not part of the solid). Those must neither break meshing nor be offered as edges
/// of the part: only the 12 curves of the solid are edges, and each has mesh segments.
#[test]
fn a_part_whose_file_has_free_curves_meshes_and_lists_only_its_own_edges() {
    if !gmsh_ready() {
        return;
    }
    let bytes = simplesim_mesh::build_step(&simplesim_mesh::Solid::twisted_bar(
        1200.0,
        110.0,
        32.0,
        std::f64::consts::FRAC_PI_2,
        18,
    ))
    .unwrap();
    let p = part("twisted.step", bytes);
    assert_eq!(p.edges.len(), 12, "{:?}", p.edges);
    // The four long edges run from the root (x = 0) to the tip (x = 1200).
    let long = p
        .edges
        .iter()
        .filter(|e| (e.start.x - e.end.x).abs() > 1199.0)
        .count();
    assert_eq!(long, 4);
    for order in [ElementOrder::Linear, ElementOrder::Quadratic] {
        let m = mesh(&p, order, 32.0);
        assert!(!m.tets.is_empty());
        let ids: BTreeSet<u32> = m.edge_lines.keys().map(|e| e.0).collect();
        let want: BTreeSet<u32> = p.edges.iter().map(|e| e.id.0).collect();
        assert_eq!(
            ids, want,
            "{order:?}: edge lines on exactly the part's edges"
        );
        assert!(m.edge_lines.values().all(|l| !l.is_empty()));
    }
}
