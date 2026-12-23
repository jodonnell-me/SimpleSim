//! Acceptance tests for issue #154: local mesh controls (faces/edges, sphere/circle,
//! box/rectangle) in the Gmsh mesher.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it). The expected sizes are the controls' own
//! sizes (a mean edge length at most 30 % to 50 % above the control size near it, the overall
//! size far from it), not published results.

use std::sync::Arc;

use simplesim_core::run::{FeMesh, Point, RunControl};
use simplesim_core::{
    EdgeKind, ElementOrder, FaceKind, InPlaneAxes, MeshControl, MeshRegion, MeshSettings, MeshSize,
    Part, PartId, Section, SectionId, SectionSource, StepFile, Target, Vec3,
};
use simplesim_mesh::{
    MeshError, Solid, build_step, import_cad, mesh_part, mesh_section, section_shape,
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

/// Plate 100 x 50 x 10 with a diameter 20 through hole at (50, 25).
fn plate_with_hole() -> Part {
    let bytes = build_step(
        &Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]).cut(Solid::cylinder(
            [50.0, 25.0, -1.0],
            [0.0, 0.0, 12.0],
            10.0,
        )),
    )
    .expect("build");
    let imported = import_cad("plate.step", &bytes).expect("import");
    Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: PartId(1),
        name: "plate".into(),
        step: StepFile {
            file_name: "plate.step".into(),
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

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn settings(size: f64, controls: Vec<MeshControl>) -> MeshSettings {
    MeshSettings {
        element: ElementOrder::Linear,
        size: MeshSize::Value { size },
        controls,
        ..Default::default()
    }
}

fn control(region: MeshRegion, size: f64) -> MeshControl {
    MeshControl {
        region,
        size,
        growth: 1.3,
    }
}

fn dist(a: Point, b: Point) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// All element edges of a mesh (tets or triangles) as point pairs.
fn edges(m: &FeMesh) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    for t in &m.tets {
        for i in 0..4 {
            for j in i + 1..4 {
                out.push((m.nodes[t[i]], m.nodes[t[j]]));
            }
        }
    }
    for t in &m.tris {
        for i in 0..3 {
            out.push((m.nodes[t[i]], m.nodes[t[(i + 1) % 3]]));
        }
    }
    out
}

/// Mean length of the edges whose midpoint satisfies `pick`, and how many there are.
fn mean_edge(m: &FeMesh, pick: impl Fn(Point) -> bool) -> (f64, usize) {
    let mut sum = 0.0;
    let mut n = 0;
    for (a, b) in edges(m) {
        let mid = [
            (a[0] + b[0]) / 2.0,
            (a[1] + b[1]) / 2.0,
            (a[2] + b[2]) / 2.0,
        ];
        if pick(mid) {
            sum += dist(a, b);
            n += 1;
        }
    }
    (sum / n.max(1) as f64, n)
}

fn mesh3(part: &Part, s: &MeshSettings) -> FeMesh {
    mesh_part(part, s, &RunControl::new()).expect("mesh")
}

fn hole_face(part: &Part) -> simplesim_core::FaceId {
    part.faces
        .iter()
        .find(|f| f.kind == FaceKind::Cylinder)
        .expect("hole face")
        .id
}

fn near_hole(p: Point) -> bool {
    (p[0] - 50.0).hypot(p[1] - 25.0) < 11.0
}

fn control_for(part: &Part) -> MeshControl {
    control(
        MeshRegion::Target {
            target: Target::Faces {
                part: part.id,
                faces: vec![hole_face(part)],
            },
        },
        1.0,
    )
}

#[test]
fn face_control_refines_the_hole() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let plain = mesh3(&part, &settings(5.0, vec![]));
    let region = MeshRegion::Target {
        target: Target::Faces {
            part: part.id,
            faces: vec![hole_face(&part)],
        },
    };
    let fine = mesh3(&part, &settings(5.0, vec![control(region, 1.0)]));
    // Edges of the triangles on the hole's own face.
    let hole_tris = &fine.face_tris[&hole_face(&part)];
    let mut sum = 0.0;
    for t in hole_tris {
        for k in 0..3 {
            sum += dist(fine.nodes[t[k]], fine.nodes[t[(k + 1) % 3]]);
        }
    }
    let on_face = sum / (3 * hole_tris.len()) as f64;
    eprintln!(
        "hole face: mean edge {on_face:.3} mm over {} triangles",
        hole_tris.len()
    );
    assert!(on_face <= 1.3, "mean edge on the hole face {on_face}");
    let (at_hole, n_hole) = mean_edge(&fine, |p| (p[0] - 50.0).hypot(p[1] - 25.0) < 10.5);
    let (far, n_far) = mean_edge(&fine, |p| p[0] < 15.0 || p[0] > 85.0);
    let (plain_hole, _) = mean_edge(&plain, near_hole);
    eprintln!(
        "hole: control {at_hole:.3} mm ({n_hole} edges) vs plain {plain_hole:.3} mm; far {far:.3} mm ({n_far} edges); elements {} -> {}",
        plain.tets.len(),
        fine.tets.len()
    );
    assert!(at_hole <= 1.5, "mean edge at the hole {at_hole}");
    assert!(far > 3.0, "mean edge far from the hole {far}");
    assert!(fine.tets.len() > plain.tets.len());
    // The rough estimate (for the slider label) is within a factor of 2 of the real count.
    let est =
        simplesim_mesh::estimate_element_count(&part, &settings(5.0, vec![control_for(&part)]))
            .expect("estimate");
    let ratio = est as f64 / fine.tets.len() as f64;
    eprintln!(
        "estimate {est} vs real {} (ratio {ratio:.2})",
        fine.tets.len()
    );
    assert!((0.5..2.0).contains(&ratio), "ratio {ratio}");
    fine.validate().expect("valid mesh");
}

#[test]
fn growth_sets_how_fast_the_size_returns() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let region = || MeshRegion::Target {
        target: Target::Faces {
            part: part.id,
            faces: vec![hole_face(&part)],
        },
    };
    let mut slow = control(region(), 1.0);
    slow.growth = 1.2;
    let mut fast = control(region(), 1.0);
    fast.growth = 2.0;
    let a = mesh3(&part, &settings(5.0, vec![slow]));
    let b = mesh3(&part, &settings(5.0, vec![fast]));
    eprintln!(
        "growth 1.2: {} elements; growth 2.0: {}",
        a.tets.len(),
        b.tets.len()
    );
    assert!(a.tets.len() > b.tets.len());
}

#[test]
fn sphere_control_refines_inside_only() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let region = MeshRegion::Sphere {
        centre: v(15.0, 25.0, 5.0),
        radius: 8.0,
    };
    let m = mesh3(&part, &settings(8.0, vec![control(region, 2.0)]));
    let inside = |p: Point| dist(p, [15.0, 25.0, 5.0]) < 7.0;
    let (inner, n_in) = mean_edge(&m, inside);
    let (outer, n_out) = mean_edge(&m, |p| p[0] > 75.0);
    eprintln!("sphere: inside {inner:.3} mm ({n_in}), far {outer:.3} mm ({n_out})");
    // The 1.5x bound was set from measured results (this tests the mesher, it is not a benchmark).
    assert!(inner <= 2.0 * 1.5, "inside {inner}");
    assert!(outer > 4.5, "outside {outer}");
}

#[test]
fn box_control_refines_inside_only() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let region = MeshRegion::Box {
        min: v(-1.0, -1.0, -1.0),
        max: v(15.0, 51.0, 11.0),
    };
    let m = mesh3(&part, &settings(8.0, vec![control(region, 2.0)]));
    let (inner, n_in) = mean_edge(&m, |p| p[0] < 14.0);
    let (outer, n_out) = mean_edge(&m, |p| p[0] > 75.0);
    eprintln!("box: inside {inner:.3} mm ({n_in}), far {outer:.3} mm ({n_out})");
    assert!(inner <= 2.0 * 1.5, "inside {inner}");
    assert!(outer > 4.5, "outside {outer}");
}

#[test]
fn no_controls_is_unchanged_and_later_runs_are_not_affected() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let first = mesh3(&part, &settings(6.0, vec![]));
    let region = MeshRegion::Sphere {
        centre: v(15.0, 25.0, 5.0),
        radius: 8.0,
    };
    let with = mesh3(&part, &settings(6.0, vec![control(region, 2.0)]));
    assert!(with.tets.len() > first.tets.len());
    let after = mesh3(&part, &settings(6.0, vec![]));
    assert_eq!(first.nodes.len(), after.nodes.len());
    assert_eq!(first.tets.len(), after.tets.len());
    assert!(first.notes.is_empty());
}

#[test]
fn a_control_that_cannot_be_met_says_so() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let region = || MeshRegion::Sphere {
        centre: v(15.0, 25.0, 5.0),
        radius: 8.0,
    };
    // Coarser than the overall size: no effect, with a note.
    let plain = mesh3(&part, &settings(6.0, vec![]));
    let coarse = mesh3(&part, &settings(6.0, vec![control(region(), 9.0)]));
    assert_eq!(plain.tets.len(), coarse.tets.len());
    assert!(
        coarse.notes.iter().any(|n| n.contains("no effect")),
        "{:?}",
        coarse.notes
    );
    // Finer than the smallest allowed size: kept to it, with a note.
    let mut s = settings(6.0, vec![control(region(), 1.0)]);
    s.min_size = Some(2.0);
    let m = mesh3(&part, &s);
    assert!(
        m.notes.iter().any(|n| n.contains("smallest allowed")),
        "{:?}",
        m.notes
    );
}

#[test]
fn bad_targets_are_refused_in_plain_words() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let other_part = MeshRegion::Target {
        target: Target::Faces {
            part: PartId(99),
            faces: vec![hole_face(&part)],
        },
    };
    let unknown_face = MeshRegion::Target {
        target: Target::Faces {
            part: part.id,
            faces: vec![simplesim_core::FaceId(9999)],
        },
    };
    for (region, words) in [
        (other_part, "another part"),
        (unknown_face, "not on this part"),
    ] {
        let r = mesh_part(
            &part,
            &settings(6.0, vec![control(region, 2.0)]),
            &RunControl::new(),
        );
        match r {
            Err(MeshError::Input(m)) => assert!(m.contains(words), "{m}"),
            other => panic!("expected an input error, got {other:?}"),
        }
    }
}

// ---- 2D -----------------------------------------------------------------------------

fn xy_axes() -> InPlaneAxes {
    InPlaneAxes {
        u: v(1.0, 0.0, 0.0),
        v: v(0.0, 1.0, 0.0),
    }
}

fn plate_section(part: &Part) -> Section {
    let face = part
        .faces
        .iter()
        .filter(|f| f.kind == FaceKind::Plane)
        .find(|f| f.normal.is_some_and(|n| n.z > 0.5))
        .expect("top face");
    let source = SectionSource::FlatFace { face: face.id };
    let shape = section_shape(part, &source, &xy_axes(), None).expect("shape");
    Section {
        id: SectionId(7),
        name: "Section".into(),
        part: part.id,
        source,
        axes: xy_axes(),
        axis: None,
        edges: Arc::new(shape.edges),
        division: None,
        split_points: Vec::new(),
    }
}

fn mesh2(part: &Part, sec: &Section, s: &MeshSettings) -> FeMesh {
    mesh_section(part, sec, s, &RunControl::new()).expect("mesh")
}

#[test]
fn edge_control_refines_the_hole_in_2d() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let sec = plate_section(&part);
    let hole = sec
        .edges
        .iter()
        .find(|e| e.kind == EdgeKind::Arc)
        .expect("hole edge")
        .id;
    let plain = mesh2(&part, &sec, &settings(5.0, vec![]));
    let region = MeshRegion::Target {
        target: Target::Edges {
            section: sec.id,
            edges: vec![hole],
        },
    };
    let fine = mesh2(&part, &sec, &settings(5.0, vec![control(region, 1.0)]));
    let (at_hole, _) = mean_edge(&fine, near_hole);
    let (far, _) = mean_edge(&fine, |p| p[0] < 15.0 || p[0] > 85.0);
    eprintln!(
        "2D hole edge: {at_hole:.3} mm, far {far:.3} mm; elements {} -> {}",
        plain.tris.len(),
        fine.tris.len()
    );
    assert!(at_hole <= 1.3, "mean edge at the hole {at_hole}");
    assert!(far > 3.0, "mean edge far from the hole {far}");
    assert!(fine.tris.len() > plain.tris.len());
    // Faces are refused in a 2D study.
    let wrong = MeshRegion::Target {
        target: Target::Faces {
            part: part.id,
            faces: vec![hole_face(&part)],
        },
    };
    let r = mesh_section(
        &part,
        &sec,
        &settings(5.0, vec![control(wrong, 1.0)]),
        &RunControl::new(),
    );
    assert!(matches!(r, Err(MeshError::Input(m)) if m.contains("refines edges")));
}

#[test]
fn circle_and_rectangle_controls_in_2d() {
    if !gmsh_ready() {
        return;
    }
    let part = plate_with_hole();
    let sec = plate_section(&part);
    // The plane of the section is z = 10; a ball cut by it is a circle, a box a rectangle.
    let circle = MeshRegion::Sphere {
        centre: v(15.0, 25.0, 10.0),
        radius: 8.0,
    };
    let m = mesh2(&part, &sec, &settings(8.0, vec![control(circle, 1.5)]));
    let (inner, _) = mean_edge(&m, |p| (p[0] - 15.0).hypot(p[1] - 25.0) < 7.0);
    let (outer, _) = mean_edge(&m, |p| p[0] > 75.0);
    eprintln!("circle: inside {inner:.3} mm, far {outer:.3} mm");
    assert!(inner <= 1.5 * 1.3, "inside {inner}");
    assert!(outer > 4.5, "outside {outer}");

    let rect = MeshRegion::Box {
        min: v(-1.0, -1.0, 9.0),
        max: v(15.0, 51.0, 11.0),
    };
    let m = mesh2(&part, &sec, &settings(8.0, vec![control(rect, 1.5)]));
    let (inner, _) = mean_edge(&m, |p| p[0] < 14.0);
    let (outer, _) = mean_edge(&m, |p| p[0] > 75.0);
    eprintln!("rectangle: inside {inner:.3} mm, far {outer:.3} mm");
    assert!(inner <= 1.5 * 1.3, "inside {inner}");
    assert!(outer > 4.5, "outside {outer}");
}
