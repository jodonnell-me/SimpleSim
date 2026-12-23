//! Acceptance tests for issue #105: cut the 2D shape from a part and mesh it (Tri3/Tri6).
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it). Reference values are exact geometry of the
//! test parts (areas of rectangles and circles), not published results.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

use simplesim_core::run::{FeMesh, PlaneFrame, Point, RunControl, tri_area};
use simplesim_core::{
    Axis, EdgeKind, ElementOrder, FaceKind, InPlaneAxes, MeshSettings, MeshSize, Part, PartId,
    Section, SectionId, SectionSource, StepFile, Vec3,
};
use simplesim_mesh::{
    CROSSES_AXIS, MeshError, NOT_SYMMETRIC_NOTE, Solid, build_step, import_cad, mesh_section,
    section_shape, suggest_axes,
};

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

fn part_from(name: &str, solid: &Solid) -> Part {
    let bytes = build_step(solid).expect("build");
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

/// Plate 100 × 50 × 10 with a Ø20 through hole in the middle.
fn plate_with_hole() -> Part {
    part_from(
        "plate.step",
        &Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]).cut(Solid::cylinder(
            [50.0, 25.0, -1.0],
            [0.0, 0.0, 12.0],
            10.0,
        )),
    )
}

/// Tube along Z: inner radius 50, outer 80, length 200, from z = 0.
fn tube() -> Part {
    part_from(
        "tube.step",
        &Solid::cylinder([0.0; 3], [0.0, 0.0, 200.0], 80.0).cut(Solid::cylinder(
            [0.0, 0.0, -1.0],
            [0.0, 0.0, 202.0],
            50.0,
        )),
    )
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The top face (normal +Z) of a part.
fn top_face(part: &Part) -> SectionSource {
    let f = part
        .faces
        .iter()
        .filter(|f| f.kind == FaceKind::Plane)
        .find(|f| f.normal.is_some_and(|n| n.z > 0.5))
        .expect("top face");
    SectionSource::FlatFace { face: f.id }
}

fn xy_axes() -> InPlaneAxes {
    InPlaneAxes {
        u: v(1.0, 0.0, 0.0),
        v: v(0.0, 1.0, 0.0),
    }
}

/// The plane y = 0 through the tube's axis, with u = X (radial) and v = Z (axis).
fn tube_cut() -> (SectionSource, InPlaneAxes, Axis) {
    (
        SectionSource::Plane {
            origin: v(0.0, 0.0, 0.0),
            normal: v(0.0, 1.0, 0.0),
        },
        InPlaneAxes {
            u: v(1.0, 0.0, 0.0),
            v: v(0.0, 0.0, 1.0),
        },
        Axis {
            origin: v(0.0, 0.0, 0.0),
            direction: v(0.0, 0.0, 1.0),
        },
    )
}

fn section(part: &Part, source: SectionSource, axes: InPlaneAxes, axis: Option<Axis>) -> Section {
    Section {
        id: SectionId(1),
        name: "Section".into(),
        part: part.id,
        source,
        axes,
        axis,
        edges: Arc::new(Vec::new()),
        division: None,
        split_points: Vec::new(),
    }
}

fn settings(order: ElementOrder, size: MeshSize) -> MeshSettings {
    MeshSettings {
        element: order,
        size,
        ..Default::default()
    }
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

fn local(frame: &PlaneFrame, p: Point) -> [f64; 2] {
    frame.to_local(p)
}

/// Area of a mesh: straight triangles for Tri3; for Tri6 the exact area of the curved
/// quadratic triangles (the Jacobian determinant is quadratic, so the 3-point rule at
/// the edge midpoints integrates it exactly).
fn mesh_area(m: &FeMesh) -> f64 {
    let Some(frame) = m.plane else { return 0.0 };
    if m.tri_mid.is_empty() {
        return m.tris.iter().map(|t| tri_area(&frame, &m.nodes, t)).sum();
    }
    let mut total = 0.0;
    for (t, mid) in m.tris.iter().zip(&m.tri_mid) {
        let p: Vec<[f64; 2]> = t
            .iter()
            .chain(mid.iter())
            .map(|&i| local(&frame, m.nodes[i]))
            .collect();
        // Node order: corners 0, 1, 2; mids of (0,1), (1,2), (2,0) as 3, 4, 5.
        let det = |l1: f64, l2: f64| {
            let l0 = 1.0 - l1 - l2;
            // dN/dl1 and dN/dl2 of the quadratic shape functions (l0 = 1 - l1 - l2).
            let d1 = [
                -(4.0 * l0 - 1.0),
                4.0 * l1 - 1.0,
                0.0,
                4.0 * (l0 - l1),
                4.0 * l2,
                -4.0 * l2,
            ];
            let d2 = [
                -(4.0 * l0 - 1.0),
                0.0,
                4.0 * l2 - 1.0,
                -4.0 * l1,
                4.0 * l1,
                4.0 * (l0 - l2),
            ];
            let (mut xa, mut ya, mut xb, mut yb) = (0.0, 0.0, 0.0, 0.0);
            for k in 0..6 {
                xa += d1[k] * p[k][0];
                ya += d1[k] * p[k][1];
                xb += d2[k] * p[k][0];
                yb += d2[k] * p[k][1];
            }
            xa * yb - xb * ya
        };
        total += (det(0.5, 0.0) + det(0.5, 0.5) + det(0.0, 0.5)) / 6.0;
    }
    total
}

/// Boundary segments of the triangles (edges used by exactly one triangle), sorted pairs.
fn boundary_segments(m: &FeMesh) -> Vec<[usize; 2]> {
    let mut count: HashMap<[usize; 2], usize> = HashMap::new();
    for t in &m.tris {
        for k in 0..3 {
            let mut e = [t[k], t[(k + 1) % 3]];
            e.sort_unstable();
            *count.entry(e).or_default() += 1;
        }
    }
    let mut out: Vec<[usize; 2]> = count
        .into_iter()
        .filter(|(_, c)| *c == 1)
        .map(|(e, _)| e)
        .collect();
    out.sort_unstable();
    out
}

fn assert_edge_segs_cover_boundary(m: &FeMesh) {
    let mut segs: Vec<[usize; 2]> = m
        .edge_segs
        .values()
        .flatten()
        .map(|s| {
            let mut s = *s;
            s.sort_unstable();
            s
        })
        .collect();
    segs.sort_unstable();
    let n = segs.len();
    segs.dedup();
    assert_eq!(segs.len(), n, "a boundary segment is on two edges");
    assert_eq!(segs, boundary_segments(m));
}

#[test]
fn plate_face_has_five_edges_exact_area_and_stable_ids() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let source = top_face(&part);
    let shape = section_shape(&part, &source, &xy_axes(), None).expect("shape");
    // Exact area of the face: 100 × 50 − π·10².
    let exact = 100.0 * 50.0 - PI * 100.0;
    assert!(rel(shape.area, exact) < 1e-9, "area {}", shape.area);
    let lines = shape
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Line)
        .count();
    let arcs = shape
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Arc)
        .count();
    assert_eq!(lines, 4, "{:?}", shape.edges);
    assert!(arcs == 1 || arcs == 2, "{:?}", shape.edges);
    let hole: f64 = shape
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Arc)
        .map(|e| e.length)
        .sum();
    assert!(rel(hole, 2.0 * PI * 10.0) < 1e-9);
    for (i, e) in shape.edges.iter().enumerate() {
        assert_eq!(e.id.0 as usize, i + 1);
        assert!(e.midpoint.z > 10.0 - 1e-9 && e.midpoint.z < 10.0 + 1e-9);
    }
    assert_eq!(shape.outline.len(), shape.edges.len());
    assert!(!shape.triangles.is_empty());
    let drawn: f64 = shape
        .triangles
        .iter()
        .map(|t| tri_area(&shape.frame, &shape.positions, &t.map(|i| i as usize)))
        .sum();
    assert!(rel(drawn, exact) < 1e-2);
    assert!(shape.triangles.iter().all(|t| tri_area(
        &shape.frame,
        &shape.positions,
        &t.map(|i| i as usize)
    ) > 0.0));

    // Same inputs, same ids and fingerprints.
    let again = section_shape(&part, &source, &xy_axes(), None).expect("shape");
    assert_eq!(shape.edges, again.edges);

    // The plane z = 5 through the plate gives the same shape (same edge kinds and area).
    let cut = SectionSource::Plane {
        origin: v(0.0, 0.0, 5.0),
        normal: v(0.0, 0.0, 1.0),
    };
    let mid = section_shape(&part, &cut, &xy_axes(), None).expect("shape");
    assert!(rel(mid.area, exact) < 1e-9);
    assert_eq!(mid.edges.len(), shape.edges.len());
}

#[test]
fn plate_mesh_tri3_and_tri6() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let source = top_face(&part);
    let shape = section_shape(&part, &source, &xy_axes(), None).expect("shape");
    let mut sec = section(&part, source, xy_axes(), None);
    sec.edges = Arc::new(shape.edges.clone());
    let exact = 100.0 * 50.0 - PI * 100.0;

    let tri3 = mesh_section(
        &part,
        &sec,
        &settings(ElementOrder::Linear, MeshSize::Auto),
        &RunControl::new(),
    )
    .expect("tri3");
    assert!(tri3.validate().is_ok());
    assert_eq!(tri3.element_name(), "Tri3");
    assert!(tri3.tri_mid.is_empty() && tri3.tets.is_empty());
    assert!(rel(mesh_area(&tri3), exact) < 1e-2);
    assert_edge_segs_cover_boundary(&tri3);
    // Same edge ids as the shape.
    let ids: Vec<_> = shape.edges.iter().map(|e| e.id).collect();
    let mesh_ids: Vec<_> = tri3.edge_segs.keys().copied().collect();
    assert_eq!(ids, mesh_ids);
    // Every node lies on the plate's top face plane.
    assert!(tri3.nodes.iter().all(|p| (p[2] - 10.0).abs() < 1e-9));

    let tri6 = mesh_section(
        &part,
        &sec,
        &settings(ElementOrder::Quadratic, MeshSize::Value { size: 5.0 }),
        &RunControl::new(),
    )
    .expect("tri6");
    assert_eq!(tri6.element_name(), "Tri6");
    assert_eq!(tri6.tri_mid.len(), tri6.tris.len());
    let a6 = mesh_area(&tri6);
    assert!(rel(a6, exact) < 1e-4, "Tri6 area {a6} vs {exact}");
    assert_edge_segs_cover_boundary(&tri6);

    // Mid nodes on the hole's edge lie on the circle (centre (50, 25), radius 10).
    let hole: Vec<_> = shape
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Arc)
        .map(|e| e.id)
        .collect();
    let mut mid_of: HashMap<[usize; 2], usize> = HashMap::new();
    for (t, m) in tri6.tris.iter().zip(&tri6.tri_mid) {
        for k in 0..3 {
            let mut e = [t[k], t[(k + 1) % 3]];
            e.sort_unstable();
            mid_of.insert(e, m[k]);
        }
    }
    let mut checked = 0;
    for id in hole {
        for s in &tri6.edge_segs[&id] {
            let mut e = *s;
            e.sort_unstable();
            let p = tri6.nodes[mid_of[&e]];
            let r = (p[0] - 50.0).hypot(p[1] - 25.0);
            assert!((r - 10.0).abs() < 1e-9 * 10.0, "mid node at r = {r}");
            checked += 1;
        }
    }
    assert!(checked >= 8);

    // Stored edges that no longer match the cut are refused, not silently re-mapped.
    let mut stale = shape.edges.clone();
    stale[0].fingerprint.push('x');
    sec.edges = Arc::new(stale);
    let r = mesh_section(
        &part,
        &sec,
        &settings(ElementOrder::Linear, MeshSize::Auto),
        &RunControl::new(),
    );
    assert!(matches!(r, Err(MeshError::Input(m)) if m.contains("no longer matches")));

    // A stored edge that the cut no longer has (the stored list is longer) is refused too.
    let mut longer = shape.edges.clone();
    let mut gone = longer[0].clone();
    gone.id = simplesim_core::EdgeId(shape.edges.len() as u32 + 1);
    longer.push(gone);
    sec.edges = Arc::new(longer);
    let r = mesh_section(
        &part,
        &sec,
        &settings(ElementOrder::Linear, MeshSize::Auto),
        &RunControl::new(),
    );
    assert!(matches!(r, Err(MeshError::Input(m)) if m.contains("no longer matches")));
}

#[test]
fn point_symmetric_shape_keeps_the_near_half_with_a_note() {
    if !gmsh_ready() {
        return;
    }
    // A parallelogram prism: point-symmetric about the origin, so both sides of the Y axis
    // have the same area, but it is not its own mirror image across that axis.
    let part = part_from(
        "parallelogram.step",
        &Solid::prism(
            vec![[-20.0, -5.0], [0.0, -5.0], [20.0, 5.0], [0.0, 5.0]],
            0.0,
            10.0,
        ),
    );
    let source = SectionSource::Plane {
        origin: v(0.0, 0.0, 5.0),
        normal: v(0.0, 0.0, 1.0),
    };
    let axis = Axis {
        origin: v(0.0, 0.0, 5.0),
        direction: v(0.0, 1.0, 0.0),
    };
    let shape = section_shape(&part, &source, &xy_axes(), Some(&axis)).expect("near half");
    // The near side (x ≥ 0) is the triangle (0, −5), (20, 5), (0, 5): area 100.
    assert!(rel(shape.area, 100.0) < 1e-9, "area {}", shape.area);
    assert_eq!(shape.edges.len(), 3);
    assert_eq!(shape.notes, vec![NOT_SYMMETRIC_NOTE.to_string()]);
    let sec = section(&part, source, xy_axes(), Some(axis));
    let m = mesh_section(
        &part,
        &sec,
        &settings(ElementOrder::Linear, MeshSize::Auto),
        &RunControl::new(),
    )
    .expect("mesh");
    assert_eq!(m.notes, vec![NOT_SYMMETRIC_NOTE.to_string()]);
    let frame = m.plane.expect("plane");
    assert!(m.nodes.iter().all(|p| local(&frame, *p)[0] >= 0.0));
}

#[test]
fn tube_cut_through_axis_one_wall_or_two() {
    if !gmsh_ready() {
        return;
    }
    let part = tube();
    let (source, axes, axis) = tube_cut();
    // Axisymmetric: one wall, 30 × 200.
    let axi = section_shape(&part, &source, &axes, Some(&axis)).expect("axisymmetric");
    assert!(rel(axi.area, 30.0 * 200.0) < 1e-9, "area {}", axi.area);
    assert!(axi.notes.is_empty(), "{:?}", axi.notes);
    assert_eq!(axi.edges.len(), 4);
    assert!(
        axi.edges
            .iter()
            .all(|e| e.start.x > 50.0 - 1e-9 && e.end.x > 50.0 - 1e-9)
    );
    // Plane strain use (no axis): both walls.
    let both = section_shape(&part, &source, &axes, None).expect("both walls");
    assert!(rel(both.area, 2.0 * 30.0 * 200.0) < 1e-9);
    assert_eq!(both.edges.len(), 8);

    // The mesh: frame origin on the axis, u radial, all nodes at r ≥ 50.
    let sec = section(&part, source, axes, Some(axis));
    let m = mesh_section(
        &part,
        &sec,
        &settings(ElementOrder::Quadratic, MeshSize::Auto),
        &RunControl::new(),
    )
    .expect("mesh");
    let frame = m.plane.expect("plane");
    assert_eq!(frame.origin, [0.0; 3]);
    assert!(m.nodes.iter().all(|p| local(&frame, *p)[0] > 50.0 - 1e-9));
    assert!(rel(mesh_area(&m), 6000.0) < 1e-9);
    assert_edge_segs_cover_boundary(&m);
    let ids: Vec<_> = axi.edges.iter().map(|e| e.id).collect();
    assert_eq!(m.edge_segs.keys().copied().collect::<Vec<_>>(), ids);

    // suggest_axes points u towards the material and v along the axis.
    let s = suggest_axes(&part, &sec.source, Some(&axis)).expect("axes");
    assert!((s.v.z - 1.0).abs() < 1e-12);
    assert!(s.u.dot(v(0.0, 1.0, 0.0)).abs() < 1e-12 && (s.u.length() - 1.0).abs() < 1e-12);
}

#[test]
fn axis_crossing_is_refused_and_a_bar_on_the_axis_is_allowed() {
    if !gmsh_ready() {
        return;
    }
    let part = tube();
    let (_, axes, axis) = tube_cut();
    // A plane that does not contain the axis (z = 100, across the tube).
    let across = SectionSource::Plane {
        origin: v(0.0, 0.0, 100.0),
        normal: v(0.0, 0.0, 1.0),
    };
    let err = section_shape(&part, &across, &xy_axes(), Some(&axis));
    assert_eq!(err, Err(MeshError::Input(CROSSES_AXIS.into())));

    // A solid bar off the axis but crossing it: the near side is kept, with a note.
    let bar = part_from(
        "bar.step",
        &Solid::cuboid([-10.0, -10.0, 0.0], [40.0, 20.0, 100.0]),
    );
    let (through, _, _) = tube_cut();
    let near = section_shape(&bar, &through, &axes, Some(&axis)).expect("near side");
    assert!(rel(near.area, 30.0 * 100.0) < 1e-9, "area {}", near.area);
    assert_eq!(near.notes, vec![NOT_SYMMETRIC_NOTE.to_string()]);

    // Nothing on the near side: refused.
    let far_bar = part_from(
        "far.step",
        &Solid::cuboid([-40.0, -10.0, 0.0], [30.0, 20.0, 100.0]),
    );
    let err = section_shape(&far_bar, &through, &axes, Some(&axis));
    assert_eq!(err, Err(MeshError::Input(CROSSES_AXIS.into())));

    // A solid round bar on the axis: allowed, and the kept half touches the axis.
    let round = part_from(
        "round.step",
        &Solid::cylinder([0.0; 3], [0.0, 0.0, 100.0], 20.0),
    );
    let shape = section_shape(&round, &through, &axes, Some(&axis)).expect("round bar");
    assert!(rel(shape.area, 20.0 * 100.0) < 1e-9);
    assert!(shape.notes.is_empty(), "{:?}", shape.notes);
    let sec = section(&round, through, axes, Some(axis));
    let m = mesh_section(
        &round,
        &sec,
        &settings(ElementOrder::Linear, MeshSize::Auto),
        &RunControl::new(),
    )
    .expect("mesh");
    let frame = m.plane.expect("plane");
    let on_axis = m
        .nodes
        .iter()
        .filter(|p| local(&frame, **p)[0] == 0.0)
        .count();
    assert!(on_axis >= 2);
    assert!(m.nodes.iter().all(|p| local(&frame, *p)[0] >= 0.0));
}

#[test]
fn cancel_stops_the_section_mesh() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let sec = section(&part, top_face(&part), xy_axes(), None);
    let control = RunControl::new();
    control.cancel();
    let r = mesh_section(
        &part,
        &sec,
        &settings(ElementOrder::Linear, MeshSize::Auto),
        &control,
    );
    assert_eq!(r, Err(MeshError::Cancelled));
}

#[test]
fn slanted_cut_of_a_round_bar_and_a_plane_on_a_face() {
    if !gmsh_ready() {
        return;
    }
    // A plane at 45 degrees through a round bar (radius 10, along Z) cuts an ellipse of
    // area π·r²/cos 45° (exact geometry).
    let round = part_from(
        "round.step",
        &Solid::cylinder([0.0; 3], [0.0, 0.0, 100.0], 10.0),
    );
    let s2 = 0.5f64.sqrt();
    let slant = SectionSource::Plane {
        origin: v(0.0, 0.0, 50.0),
        normal: v(0.0, -s2, s2),
    };
    let axes = suggest_axes(&round, &slant, None).expect("axes");
    let shape = section_shape(&round, &slant, &axes, None).expect("ellipse");
    assert!(
        rel(shape.area, PI * 100.0 / s2) < 1e-9,
        "area {}",
        shape.area
    );
    // The ellipse's length (Ramanujan's second formula is exact to ~1e-10 relative
    // here; to be checked against a reference table).
    let (a, b) = (10.0 / s2, 10.0);
    let h = ((a - b) / (a + b)).powi(2);
    let perimeter = PI * (a + b) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()));
    let total: f64 = shape.edges.iter().map(|e| e.length).sum();
    assert!(rel(total, perimeter) < 1e-6, "{total} vs {perimeter}");
    for e in &shape.edges {
        // Midpoints lie on the plane and on the bar's surface.
        let m = e.midpoint;
        assert!((m.z - 50.0 - m.y).abs() < 1e-9);
        assert!((m.x.hypot(m.y) - 10.0).abs() < 1e-6);
    }
    let sec = section(&round, slant, axes, None);
    let m = mesh_section(
        &round,
        &sec,
        &settings(ElementOrder::Quadratic, MeshSize::Auto),
        &RunControl::new(),
    )
    .expect("mesh");
    assert!(rel(mesh_area(&m), PI * 100.0 / s2) < 1e-4);
    assert_edge_segs_cover_boundary(&m);

    // A cutting plane that lies on the plate's top face gives that face.
    let part = plate_with_hole();
    let on_top = SectionSource::Plane {
        origin: v(0.0, 0.0, 10.0),
        normal: v(0.0, 0.0, 1.0),
    };
    match section_shape(&part, &on_top, &xy_axes(), None) {
        Ok(shape) => assert!(rel(shape.area, 100.0 * 50.0 - PI * 100.0) < 1e-9),
        Err(e) => panic!("plane on a face: {e}"),
    }
}
