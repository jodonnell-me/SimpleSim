//! Acceptance tests for issue #136: the automatic 2D mesh size resolves small holes and
//! narrow parts.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it). The limits are the issue's acceptance
//! criteria (element size near a Ø4 hole at most π·4/12 mm; at least 2.5 elements across
//! a narrow strip), not published results.

use std::f64::consts::PI;
use std::sync::Arc;

use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::{
    ElementOrder, FaceKind, InPlaneAxes, MeshSettings, MeshSize, Part, PartId, Section, SectionId,
    SectionSource, StepFile, Vec3,
};
use simplesim_mesh::{COARSE_NOTE_2D, Solid, build_step, import_cad, mesh_section};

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

/// The 2D section on the top face (normal +Z) of a part, with u = X, v = Y.
fn top_section(part: &Part) -> Section {
    let f = part
        .faces
        .iter()
        .filter(|f| f.kind == FaceKind::Plane)
        .find(|f| f.normal.is_some_and(|n| n.z > 0.5))
        .expect("top face");
    Section {
        id: SectionId(1),
        name: "Section".into(),
        part: part.id,
        source: SectionSource::FlatFace { face: f.id },
        axes: InPlaneAxes {
            u: Vec3::new(1.0, 0.0, 0.0),
            v: Vec3::new(0.0, 1.0, 0.0),
        },
        axis: None,
        edges: Arc::new(Vec::new()),
        division: None,
        split_points: Vec::new(),
    }
}

fn auto_mesh(part: &Part, order: ElementOrder) -> FeMesh {
    let settings = MeshSettings {
        element: order,
        size: MeshSize::Auto,
        ..Default::default()
    };
    mesh_section(part, &top_section(part), &settings, &RunControl::new()).expect("mesh")
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Longest corner-to-corner edge of each triangle, with the triangle's centroid.
fn triangle_sizes(m: &FeMesh) -> Vec<([f64; 3], f64)> {
    m.tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| m.nodes[i]);
            let longest = dist(a, b).max(dist(b, c)).max(dist(c, a));
            let centroid = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0);
            (centroid, longest)
        })
        .collect()
}

#[test]
fn small_hole_in_a_wide_plate_is_meshed_finely_around_the_hole() {
    if !gmsh_ready() {
        return;
    }
    // Plate 80 x 80 x 1 with a Ø4 hole in the middle (the Kirsch benchmark's plate).
    let part = part_from(
        "kirsch.step",
        &Solid::cuboid([0.0; 3], [80.0, 80.0, 1.0]).cut(Solid::cylinder(
            [40.0, 40.0, -1.0],
            [0.0, 0.0, 3.0],
            2.0,
        )),
    );
    let limit = PI * 4.0 / 12.0;
    for order in [ElementOrder::Linear, ElementOrder::Quadratic] {
        let m = auto_mesh(&part, order);
        assert!(m.notes.is_empty(), "notes {:?}", m.notes);
        let centre = [40.0, 40.0, 1.0];
        let sizes = triangle_sizes(&m);
        // Every element touching the ring 1 mm wide around the hole is at most π·4/12.
        let near: Vec<f64> = sizes
            .iter()
            .filter(|(c, _)| dist(*c, centre) < 3.0)
            .map(|(_, l)| *l)
            .collect();
        assert!(near.len() >= 30, "{} elements near the hole", near.len());
        let worst = near.iter().copied().fold(0.0, f64::max);
        assert!(
            worst <= limit,
            "{order:?}: element of {worst} mm near the hole"
        );
        // Far from the hole the mesh keeps the plain automatic size (about 4.5 mm).
        let far = sizes
            .iter()
            .filter(|(c, _)| dist(*c, centre) > 20.0)
            .map(|(_, l)| *l)
            .fold(0.0, f64::max);
        assert!(far > 3.0, "{order:?}: far elements only {far} mm");
        assert!(m.nodes.len() < 10_000, "{} nodes", m.nodes.len());
    }
}

#[test]
fn narrow_strip_gets_at_least_two_and_a_half_elements_across() {
    if !gmsh_ready() {
        return;
    }
    // Strip 100 x 4 (2D shape of a bar 100 x 4 x 10): the plain size would be 4 mm, one
    // element across.
    let part = part_from("strip.step", &Solid::cuboid([0.0; 3], [100.0, 4.0, 10.0]));
    for order in [ElementOrder::Linear, ElementOrder::Quadratic] {
        let m = auto_mesh(&part, order);
        assert!(m.notes.is_empty(), "notes {:?}", m.notes);
        // The short end edges (length 4) are split into at least 3 pieces, and no
        // element is longer than 4 / 2.5 (plus Gmsh's usual 30 % spread).
        for segs in m.edge_segs.values() {
            let length: f64 = segs
                .iter()
                .map(|s| dist(m.nodes[s[0]], m.nodes[s[1]]))
                .sum();
            if (length - 4.0).abs() < 1e-6 {
                assert!(segs.len() >= 3, "{order:?}: {} elements across", segs.len());
            }
        }
        let worst = triangle_sizes(&m)
            .iter()
            .map(|(_, l)| *l)
            .fold(0.0, f64::max);
        assert!(worst <= 1.6 * 1.3, "{order:?}: element of {worst} mm");
    }
}

#[test]
fn guard_keeps_a_very_long_thin_strip_coarser_and_says_so() {
    if !gmsh_ready() {
        return;
    }
    // Strip 2000 x 1: 0.4 mm elements would need about 29 000 triangles.
    let part = part_from(
        "long-strip.step",
        &Solid::cuboid([0.0; 3], [2000.0, 1.0, 10.0]),
    );
    let m = auto_mesh(&part, ElementOrder::Linear);
    assert_eq!(m.notes, vec![COARSE_NOTE_2D.to_owned()]);
    assert!(m.tris.len() < 24_000, "{} triangles", m.tris.len());
}
