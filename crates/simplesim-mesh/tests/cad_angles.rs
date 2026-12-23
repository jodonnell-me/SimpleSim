//! The angle of the material at the edges of a part and at the corners of a 2D shape, read
//! from the CAD geometry for adaptive meshing (issue #328). The expected values are plain
//! geometry: 90° at the edge of a box, 270° at its inside corner, 180° at a smooth join.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).

use std::sync::Arc;

use simplesim_core::run::{CadAngles, FeMesh, Point, RunControl};
use simplesim_core::{
    AdaptiveSettings, ElementOrder, InPlaneAxes, MeshSettings, MeshSize, Part, PartId, Section,
    SectionId, SectionSource, StepFile, Vec3,
};
use simplesim_mesh::{Solid, build_step, import_cad, mesh_part, mesh_section, section_shape};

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

fn part_from(solid: &Solid) -> Part {
    let bytes = build_step(solid).expect("build");
    let imported = import_cad("p.step", &bytes).expect("import");
    Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: PartId(1),
        name: "p".into(),
        step: StepFile {
            file_name: "p.step".into(),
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

fn settings(size: f64, adaptive: bool) -> MeshSettings {
    MeshSettings {
        size: MeshSize::Value { size },
        element: ElementOrder::Quadratic,
        adaptive: adaptive.then(AdaptiveSettings::default),
        ..Default::default()
    }
}

fn mesh(solid: &Solid, size: f64) -> FeMesh {
    mesh_part(&part_from(solid), &settings(size, true), &RunControl::new()).expect("mesh")
}

/// Whether the piece is on the seam of a closed round face: one face on both its sides.
fn is_seam(m: &FeMesh, [a, b]: [usize; 2]) -> bool {
    let has = |tris: &Vec<[usize; 3]>| tris.iter().any(|t| t.contains(&a) && t.contains(&b));
    m.face_tris.values().filter(|t| has(t)).count() == 1
}

/// The angles at the pieces whose both ends `pick` accepts; every one must be known, but
/// for the seams of round faces, which are not real edges.
fn at(m: &FeMesh, pick: impl Fn(Point) -> bool) -> Vec<f64> {
    let mut out = Vec::new();
    for (id, pieces) in &m.edge_lines {
        let angles = &m.cad_angles.lines[id];
        assert_eq!(angles.len(), pieces.len(), "one angle per piece");
        for (piece, angle) in pieces.iter().zip(angles) {
            if piece.iter().all(|&n| pick(m.nodes[n])) && !is_seam(m, *piece) {
                out.push(angle.unwrap_or_else(|| panic!("no angle on edge {id:?}")));
            }
        }
    }
    assert!(!out.is_empty(), "no edge there");
    assert!(m.notes.is_empty(), "every edge was read: {:?}", m.notes);
    out
}

fn all_are(angles: &[f64], expected: f64) {
    for a in angles {
        assert!((a - expected).abs() < 0.1, "{a} is not {expected}");
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// A plate 60 x 60 x 10 with a round boss (radius 10, up to z = 30).
fn boss() -> Solid {
    Solid::cuboid([-30.0, -30.0, 0.0], [60.0, 60.0, 10.0]).fuse(Solid::cylinder(
        [0.0, 0.0, 5.0],
        [0.0, 0.0, 25.0],
        10.0,
    ))
}

#[test]
fn a_sharp_junction_is_270_degrees_and_a_fillet_of_any_size_is_smooth() {
    if !gmsh_ready() {
        return;
    }
    let r = |p: Point| p[0].hypot(p[1]);
    // Far coarser than the boss: the CAD shape decides, not the mesh.
    let m = mesh(&boss(), 12.0);
    all_are(&at(&m, |p| near(p[2], 10.0) && near(r(p), 10.0)), 270.0);
    all_are(&at(&m, |p| near(p[2], 30.0) && near(r(p), 10.0)), 90.0);
    all_are(&at(&m, |p| near(p[2], 0.0)), 90.0);
    for radius in [0.5, 1.0, 2.0] {
        let m = mesh(&boss().fillet([10.0, 0.0, 10.0], radius), 12.0);
        // Where the ring-shaped face meets the plate and the boss.
        all_are(
            &at(&m, |p| near(p[2], 10.0) && near(r(p), 10.0 + radius)),
            180.0,
        );
        all_are(
            &at(&m, |p| near(p[2], 10.0 + radius) && near(r(p), 10.0)),
            180.0,
        );
    }
}

#[test]
fn a_fillet_with_a_free_form_face_is_smooth() {
    if !gmsh_ready() {
        return;
    }
    // A round branch (radius 6) on a round bar (radius 10): the junction is a space curve
    // and its fillet a spline surface.
    let tee = Solid::cylinder([-30.0, 0.0, 0.0], [60.0, 0.0, 0.0], 10.0).fuse(Solid::cylinder(
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 30.0],
        6.0,
    ));
    let junction = |p: Point| near(p[0].hypot(p[1]), 6.0) && p[2] > 5.0 && p[2] < 20.0;
    let on_bar = |p: Point| (p[1].hypot(p[2]) - 10.0).abs() < 1e-4;
    let m = mesh(&tee, 6.0);
    for a in at(&m, |p| junction(p) && on_bar(p)) {
        // cos = n_bar . n_branch: a right angle at the sides, less where the bar falls away.
        assert!((230.0..271.0).contains(&a), "{a}");
    }
    let m = mesh(&tee.fillet([6.0, 0.0, 10.0], 1.0), 6.0);
    let smooth = at(&m, |p| p[0].hypot(p[1]) < 9.0 && p[2] > 5.0 && p[2] < 20.0);
    assert!(smooth.len() >= 20, "{}", smooth.len());
    for a in smooth {
        assert!((a - 180.0).abs() < 1.0, "{a}");
    }
}

#[test]
fn only_a_mesh_for_adaptive_meshing_has_the_angles_and_they_change_nothing_else() {
    if !gmsh_ready() {
        return;
    }
    let part = part_from(&boss());
    let c = RunControl::new();
    let plain = mesh_part(&part, &settings(8.0, false), &c).expect("mesh");
    let mut with = mesh_part(&part, &settings(8.0, true), &c).expect("mesh");
    assert_eq!(plain.cad_angles, CadAngles::default());
    assert!(!with.cad_angles.lines.is_empty());
    with.cad_angles = CadAngles::default();
    assert!(plain == with, "the mesh is the same");
}

/// The 2D mesh of `solid` cut by the plane y = `offset`, and the angle at the corner (x, z).
fn corner_2d(solid: &Solid, offset: f64, size: f64, x: f64, z: f64) -> f64 {
    let part = part_from(solid);
    let (source, axes) = (
        SectionSource::Plane {
            origin: Vec3::new(0.0, offset, 0.0),
            normal: Vec3::new(0.0, -1.0, 0.0),
        },
        InPlaneAxes {
            u: Vec3::new(1.0, 0.0, 0.0),
            v: Vec3::new(0.0, 0.0, 1.0),
        },
    );
    let shape = section_shape(&part, &source, &axes, None).expect("cut");
    let section = Section {
        id: SectionId(1),
        name: "S".into(),
        part: PartId(1),
        source,
        axes,
        axis: None,
        edges: Arc::new(shape.edges),
        division: None,
        split_points: Vec::new(),
    };
    let m = mesh_section(&part, &section, &settings(size, true), &RunControl::new()).expect("mesh");
    let (_, a) = m
        .cad_angles
        .corners
        .iter()
        .find(|(n, _)| {
            let p = m.nodes[**n];
            (p[0] - x).abs() < 1e-3 && (p[2] - z).abs() < 1e-3
        })
        .expect("a corner there");
    *a
}

#[test]
fn the_corners_of_a_2d_shape() {
    if !gmsh_ready() {
        return;
    }
    let close = |a: f64, b: f64| assert!((a - b).abs() < 0.1, "{a} is not {b}");
    close(corner_2d(&boss(), 0.0, 12.0, 10.0, 10.0), 270.0);
    close(corner_2d(&boss(), 0.0, 12.0, 30.0, 0.0), 90.0);
    let round = boss().fillet([10.0, 0.0, 10.0], 1.0);
    // Through the axis the fillet is an arc; beside it, a free-form curve.
    close(corner_2d(&round, 0.0, 12.0, 11.0, 10.0), 180.0);
    close(corner_2d(&round, 0.0, 12.0, 10.0, 11.0), 180.0);
    let y: f64 = 6.0;
    let at = |r: f64| (r * r - y * y).sqrt();
    close(corner_2d(&round, y, 12.0, at(11.0), 10.0), 180.0);
    close(corner_2d(&round, y, 12.0, at(10.0), 11.0), 180.0);
    close(corner_2d(&boss(), y, 12.0, at(10.0), 10.0), 270.0);
}
