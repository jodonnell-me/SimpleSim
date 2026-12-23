#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Acceptance tests for the Measure tool (issue #83): exact values on solids built with
//! the OpenCASCADE kernel. Tests that need Gmsh are skipped with a note when it is
//! missing, but fail when `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).

use std::sync::Arc;

use simplesim_core::model::{Part, StepFile};
use simplesim_core::{DisplayUnits, FaceId, FaceKind, PartId};
use simplesim_mesh::{EdgeKind, Pick, Solid, build_step, cad_reads, import_cad, measure, topology};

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

fn part_of(solid: &Solid) -> Part {
    let bytes = build_step(solid).unwrap();
    let imported = import_cad("part.step", &bytes).unwrap();
    Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: PartId(1),
        name: "Test".into(),
        step: StepFile::new("part.step", bytes),
        faces: Arc::new(imported.faces),
        edges: Arc::new(imported.edges),
        division: None,
        split_lines: Vec::new(),
    }
}

/// Asserts `a` is within `tol` (absolute) of `b`.
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} is not within {tol} of {b}");
}

fn face_with_normal(part: &Part, n: [f64; 3]) -> FaceId {
    part.faces
        .iter()
        .find(|f| {
            f.normal.is_some_and(|m| {
                (m.x - n[0]).abs() < 1e-9 && (m.y - n[1]).abs() < 1e-9 && (m.z - n[2]).abs() < 1e-9
            })
        })
        .unwrap()
        .id
}

fn cylinder_face(part: &Part) -> FaceId {
    part.faces
        .iter()
        .find(|f| f.kind == FaceKind::Cylinder)
        .unwrap()
        .id
}

#[test]
fn box_volume_mass_and_surface_area_are_exact() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0]));
    // Steel, 7.85e-9 t/mm^3.
    let m = measure(&part, &[], Some(7.85e-9)).unwrap();
    near(m.part.volume, 20_000.0, 1e-6);
    near(m.part.surface_area, 2.0 * (2000.0 + 1000.0 + 200.0), 1e-6);
    near(m.part.mass.unwrap(), 20_000.0 * 7.85e-9, 1e-15);
    for (got, want) in m.part.centre_of_mass.iter().zip([50.0, 10.0, 5.0]) {
        near(*got, want, 1e-9);
    }
    assert!(measure(&part, &[], None).unwrap().part.mass.is_none());
}

#[test]
fn box_face_area_and_perimeter() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0]));
    let top = face_with_normal(&part, [0.0, 0.0, 1.0]);
    let end = face_with_normal(&part, [-1.0, 0.0, 0.0]);
    let m = measure(&part, &[Pick::Face(top), Pick::Face(end)], None).unwrap();
    near(m.items[0].area.unwrap(), 2000.0, 1e-9);
    near(m.items[0].perimeter.unwrap(), 240.0, 1e-9);
    near(m.items[1].area.unwrap(), 200.0, 1e-9);
    near(m.items[1].perimeter.unwrap(), 60.0, 1e-9);
    near(m.total_area.unwrap(), 2200.0, 1e-9);
}

#[test]
fn box_distances_and_angles() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0]));
    let (xmin, xmax) = (
        face_with_normal(&part, [-1.0, 0.0, 0.0]),
        face_with_normal(&part, [1.0, 0.0, 0.0]),
    );
    let top = face_with_normal(&part, [0.0, 0.0, 1.0]);
    // Opposite faces: 100 mm apart along X, parallel.
    let p = measure(&part, &[Pick::Face(xmin), Pick::Face(xmax)], None)
        .unwrap()
        .pair
        .unwrap();
    near(p.distance, 100.0, 1e-9);
    near(p.delta[0].abs(), 100.0, 1e-9);
    near(p.delta[1], 0.0, 1e-9);
    near(p.delta[2], 0.0, 1e-9);
    near(p.angle_degrees.unwrap(), 0.0, 1e-9);
    // Neighbouring faces: touching, 90 degrees inside the material.
    let p = measure(&part, &[Pick::Face(xmin), Pick::Face(top)], None)
        .unwrap()
        .pair
        .unwrap();
    near(p.distance, 0.0, 1e-9);
    near(p.angle_degrees.unwrap(), 90.0, 1e-9);
}

#[test]
fn box_edges_and_corners() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0]));
    let topo = topology(&part).unwrap();
    assert_eq!(topo.edges.len(), 12);
    assert_eq!(topo.vertices.len(), 8);
    assert!(topo.edges.iter().all(|e| e.kind == EdgeKind::Line));
    let mut lengths: Vec<f64> = topo.edges.iter().map(|e| e.length).collect();
    lengths.sort_by(f64::total_cmp);
    for (got, want) in lengths.iter().zip([
        10.0, 10.0, 10.0, 10.0, 20.0, 20.0, 20.0, 20.0, 100.0, 100.0, 100.0, 100.0,
    ]) {
        near(*got, want, 1e-9);
    }
    // Two corners on opposite ends of the body diagonal.
    let corner = |p: [f64; 3]| {
        topo.vertices
            .iter()
            .find(|v| v.position.iter().zip(p).all(|(a, b)| (a - b).abs() < 1e-9))
            .unwrap()
            .id
    };
    let a = corner([0.0, 0.0, 0.0]);
    let b = corner([100.0, 20.0, 10.0]);
    let m = measure(&part, &[Pick::Vertex(a), Pick::Vertex(b)], None).unwrap();
    let p = m.pair.unwrap();
    near(p.distance, (100.0f64 * 100.0 + 400.0 + 100.0).sqrt(), 1e-9);
    near(p.delta[0], 100.0, 1e-9);
    near(p.delta[1], 20.0, 1e-9);
    near(p.delta[2], 10.0, 1e-9);
    // A corner on a face further away: distance is perpendicular.
    let xmax = face_with_normal(&part, [1.0, 0.0, 0.0]);
    let p = measure(&part, &[Pick::Vertex(a), Pick::Face(xmax)], None)
        .unwrap()
        .pair
        .unwrap();
    near(p.distance, 100.0, 1e-9);
    // The four 100 mm edges run along X; the one diagonally opposite the first is
    // sqrt(20^2 + 10^2) away.
    let along_x: Vec<_> = topo
        .edges
        .iter()
        .filter(|e| (e.length - 100.0).abs() < 1e-9)
        .collect();
    let e0 = along_x[0];
    let far = along_x
        .iter()
        .filter(|e| e.id != e0.id)
        .map(|e| {
            measure(&part, &[Pick::Edge(e0.id), Pick::Edge(e.id)], None)
                .unwrap()
                .pair
                .unwrap()
        })
        .map(|p| p.distance)
        .fold(0.0f64, f64::max);
    near(far, (400.0f64 + 100.0).sqrt(), 1e-9);
}

#[test]
fn cylinder_radius_area_perimeter_and_circles() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cylinder([0.0; 3], [0.0, 0.0, 30.0], 5.0));
    let side = cylinder_face(&part);
    let top = face_with_normal(&part, [0.0, 0.0, 1.0]);
    let m = measure(&part, &[Pick::Face(side), Pick::Face(top)], None).unwrap();
    let tau = std::f64::consts::TAU;
    near(m.items[0].radius.unwrap(), 5.0, 1e-6);
    near(m.items[0].area.unwrap(), tau * 5.0 * 30.0, 1e-6);
    // Two circular ends; the seam line is not part of the outline.
    near(m.items[0].perimeter.unwrap(), 2.0 * tau * 5.0, 1e-6);
    near(m.items[1].area.unwrap(), tau / 2.0 * 25.0, 1e-6);
    near(m.items[1].perimeter.unwrap(), tau * 5.0, 1e-6);
    // The top is a plane at right angles to the cylinder's axis.
    near(m.pair.unwrap().angle_degrees.unwrap(), 90.0, 1e-6);
    // Volume.
    near(
        measure(&part, &[], None).unwrap().part.volume,
        tau / 2.0 * 25.0 * 30.0,
        1e-6,
    );
    // The two circular edges: radius 5, 30 mm apart, centres 30 mm apart.
    let topo = topology(&part).unwrap();
    let circles: Vec<_> = topo
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Circle)
        .collect();
    assert_eq!(circles.len(), 2);
    let m = measure(
        &part,
        &[Pick::Edge(circles[0].id), Pick::Edge(circles[1].id)],
        None,
    )
    .unwrap();
    near(m.items[0].radius.unwrap(), 5.0, 1e-6);
    near(m.items[0].length.unwrap(), tau * 5.0, 1e-6);
    near(m.total_length.unwrap(), 2.0 * tau * 5.0, 1e-6);
    let p = m.pair.unwrap();
    near(p.distance, 30.0, 1e-6);
    near(p.centre_distance.unwrap(), 30.0, 1e-6);
    near(p.angle_degrees.unwrap(), 0.0, 1e-6);
}

#[test]
fn distance_between_two_holes() {
    if !gmsh_ready() {
        return;
    }
    // A 100 x 50 x 10 plate with two 6 mm radius holes whose axes are 40 mm apart.
    let plate = Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0])
        .cut(Solid::cylinder([30.0, 25.0, -1.0], [0.0, 0.0, 12.0], 6.0))
        .cut(Solid::cylinder([70.0, 25.0, -1.0], [0.0, 0.0, 12.0], 6.0));
    let part = part_of(&plate);
    let holes: Vec<FaceId> = part
        .faces
        .iter()
        .filter(|f| f.kind == FaceKind::Cylinder)
        .map(|f| f.id)
        .collect();
    assert_eq!(holes.len(), 2);
    let m = measure(
        &part,
        &[Pick::Face(holes[0]), Pick::Face(holes[1])],
        Some(7.85e-9),
    )
    .unwrap();
    let p = m.pair.unwrap();
    near(p.centre_distance.unwrap(), 40.0, 1e-6);
    near(p.distance, 40.0 - 12.0, 1e-6);
    near(p.angle_degrees.unwrap(), 0.0, 1e-6);
    near(m.items[0].radius.unwrap(), 6.0, 1e-6);
    // Volume of the plate minus two holes.
    let want = 50_000.0 - 2.0 * std::f64::consts::PI * 36.0 * 10.0;
    near(m.part.volume, want, 1e-6);
    near(m.part.mass.unwrap(), want * 7.85e-9, 1e-12);
    // A hole's wall has an inner outline: two circles.
    near(
        m.items[0].perimeter.unwrap(),
        2.0 * std::f64::consts::TAU * 6.0,
        1e-6,
    );
}

#[test]
fn report_uses_display_units() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cuboid([0.0; 3], [25.4, 25.4, 25.4]));
    let m = measure(&part, &[], Some(7.85e-9)).unwrap();
    let find = |units, label: &str| {
        m.sections(units)
            .into_iter()
            .flat_map(|s| s.rows)
            .find(|r| r.label == label)
            .unwrap()
            .value
    };
    assert_eq!(find(DisplayUnits::Ips, "Volume"), "1 in³");
    assert_eq!(find(DisplayUnits::Ips, "Surface area"), "6 in²");
    assert_eq!(find(DisplayUnits::MmNMpa, "Volume"), "16387.1 mm³");
    assert!(find(DisplayUnits::MmNMpa, "Mass").ends_with(" kg"));
}

#[test]
fn unknown_pick_is_a_plain_error() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cuboid([0.0; 3], [1.0, 1.0, 1.0]));
    let e = measure(&part, &[Pick::Edge(9999)], None).unwrap_err();
    assert!(e.to_string().contains("no edge number 9999"), "{e}");
}

#[test]
fn parallel_faces_pointing_the_same_way_are_0_degrees() {
    if !gmsh_ready() {
        return;
    }
    // A step: two flat faces both facing +Z, at different heights (coplanar-style).
    let solid = Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0])
        .fuse(Solid::cuboid([0.0, 0.0, 10.0], [50.0, 20.0, 5.0]));
    let part = part_of(&solid);
    let ups: Vec<FaceId> = part
        .faces
        .iter()
        .filter(|f| f.normal.is_some_and(|n| (n.z - 1.0).abs() < 1e-9))
        .map(|f| f.id)
        .collect();
    assert_eq!(ups.len(), 2, "{:?}", part.faces);
    let p = measure(&part, &[Pick::Face(ups[0]), Pick::Face(ups[1])], None)
        .unwrap()
        .pair
        .unwrap();
    near(p.angle_degrees.unwrap(), 0.0, 1e-9);
    // Opposite faces are still 0.
    let top = face_with_normal(&part, [0.0, 0.0, 1.0]);
    let bottom = face_with_normal(&part, [0.0, 0.0, -1.0]);
    let p = measure(&part, &[Pick::Face(top), Pick::Face(bottom)], None)
        .unwrap()
        .pair
        .unwrap();
    near(p.angle_degrees.unwrap(), 0.0, 1e-9);
}

#[test]
fn corners_are_exact_not_padded_bounding_boxes() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cuboid([1.25, -3.5, 7.125], [10.5, 20.25, 3.0]));
    let topo = topology(&part).unwrap();
    assert_eq!(topo.vertices.len(), 8);
    for x in [1.25, 11.75] {
        for y in [-3.5, 16.75] {
            for z in [7.125, 10.125] {
                assert!(
                    topo.vertices.iter().any(|v| {
                        (v.position[0] - x).abs() < 1e-12
                            && (v.position[1] - y).abs() < 1e-12
                            && (v.position[2] - z).abs() < 1e-12
                    }),
                    "no corner at ({x}, {y}, {z}): {:?}",
                    topo.vertices
                );
            }
        }
    }
}

#[test]
fn measuring_the_same_part_again_does_not_read_the_cad_file_again() {
    if !gmsh_ready() {
        return;
    }
    let part = part_of(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0]));
    let top = face_with_normal(&part, [0.0, 0.0, 1.0]);
    // Another test using Gmsh at the same moment clears the shared model, which makes the
    // next measurement read the file again; so allow a few tries. Never caching would
    // fail every one of them.
    let mut cached = false;
    for _ in 0..10 {
        measure(&part, &[], None).unwrap();
        let before = cad_reads(&part);
        assert!(before >= 1);
        let m = measure(&part, &[Pick::Face(top)], None).unwrap();
        near(m.items[0].area.unwrap(), 2000.0, 1e-9);
        if cad_reads(&part) == before {
            cached = true;
            break;
        }
    }
    assert!(cached, "every measurement read the CAD file again");
    simplesim_mesh::wait_idle();
}
