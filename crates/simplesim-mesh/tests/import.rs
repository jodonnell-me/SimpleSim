//! Acceptance tests for issue #15: Gmsh wrapper and STEP/IGES import.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).

use std::collections::HashSet;

use simplesim_core::{Face, FaceKind};
use simplesim_mesh::{ImportedPart, MeshError, import_cad, testing};

/// True if Gmsh is usable; otherwise prints a note (or panics when it is required).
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

fn import(name: &str, bytes: &[u8]) -> ImportedPart {
    import_cad(name, bytes).unwrap_or_else(|e| panic!("import of {name} failed: {e}"))
}

fn box_part() -> ImportedPart {
    let bytes = testing::box_step([100.0, 20.0, 10.0]).expect("make box");
    import("box.step", &bytes)
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

fn display_area(p: &ImportedPart) -> f64 {
    let d = &p.display;
    d.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| d.positions[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
        })
        .sum()
}

#[test]
fn reports_gmsh_version() {
    if !gmsh_ready() {
        return;
    }
    let v = simplesim_mesh::version().expect("version");
    assert!(v.starts_with("4."), "unexpected Gmsh version {v}");
}

// 1. Box faces, areas, normals, display area.
#[test]
fn box_has_six_planes_with_right_areas_and_outward_normals() {
    if !gmsh_ready() {
        return;
    }
    let p = box_part();
    assert_eq!(p.faces.len(), 6);
    assert!(p.faces.iter().all(|f| f.kind == FaceKind::Plane));
    let mut areas: Vec<f64> = p.faces.iter().map(|f| f.area).collect();
    areas.sort_by(f64::total_cmp);
    for (a, e) in areas
        .iter()
        .zip([200.0, 200.0, 1000.0, 1000.0, 2000.0, 2000.0])
    {
        assert!(rel(*a, e) < 1e-6, "area {a} vs {e}");
    }
    // Box [0,100] x [0,20] x [0,10]: each face's outward normal is +-axis, and its
    // centroid lies on the matching side of the box centre.
    let centre = [50.0, 10.0, 5.0];
    let mut seen = HashSet::new();
    for f in &p.faces {
        let n = f.normal.expect("plane has a normal");
        let comps = [n.x, n.y, n.z];
        let axis = (0..3).find(|&i| comps[i].abs() > 0.5).expect("axis");
        for (i, c) in comps.iter().enumerate() {
            let want = if i == axis { comps[axis].signum() } else { 0.0 };
            assert!(
                (c - want).abs() < 1e-9,
                "normal {n:?} is not a unit axis vector"
            );
        }
        let c = [f.centroid.x, f.centroid.y, f.centroid.z];
        assert!(
            (c[axis] - centre[axis]) * comps[axis] > 0.0,
            "normal {n:?} points into the solid on face {:?}",
            f.id
        );
        seen.insert((axis, comps[axis] > 0.0));
    }
    assert_eq!(seen.len(), 6, "each of +-X, +-Y, +-Z exactly once");
    // Source: surface area of a box 2(ab + bc + ca) = 2(2000 + 200 + 1000) = 6400 mm2.
    let a = display_area(&p);
    assert!(rel(a, 6400.0) < 0.005, "display area {a}");
}

// 2. Cylinder.
#[test]
fn cylinder_has_a_cylindrical_face_and_two_caps() {
    if !gmsh_ready() {
        return;
    }
    let bytes = testing::cylinder_step(10.0, 50.0).expect("make cylinder");
    let p = import("cyl.step", &bytes);
    let cyl: Vec<&Face> = p
        .faces
        .iter()
        .filter(|f| f.kind == FaceKind::Cylinder)
        .collect();
    let planes: Vec<&Face> = p
        .faces
        .iter()
        .filter(|f| f.kind == FaceKind::Plane)
        .collect();
    assert_eq!(cyl.len(), 1);
    assert_eq!(planes.len(), 2);
    assert_eq!(p.faces.len(), 3);
    let c = cyl[0];
    // Lateral area 2 pi r h.
    let want = 2.0 * std::f64::consts::PI * 10.0 * 50.0;
    assert!(rel(c.area, want) < 0.01, "area {} vs {want}", c.area);
    let r = c.radius.expect("radius");
    assert!((r - 10.0).abs() < 1e-6, "radius {r}");
    let ax = c.axis.expect("axis");
    assert!(ax.direction.z.abs() > 1.0 - 1e-9, "axis {:?}", ax.direction);
    assert!(ax.origin.x.abs() < 1e-6 && ax.origin.y.abs() < 1e-6);
    // Caps: normals along -Z (bottom) and +Z (top).
    let mut nz: Vec<f64> = planes.iter().map(|f| f.normal.expect("n").z).collect();
    nz.sort_by(f64::total_cmp);
    assert!(
        (nz[0] + 1.0).abs() < 1e-9 && (nz[1] - 1.0).abs() < 1e-9,
        "{nz:?}"
    );
    // Display triangles on the cylinder face are wound outward.
    let d = &p.display;
    for (t, id) in d.triangles.iter().zip(&d.triangle_faces) {
        if *id != c.id {
            continue;
        }
        let [a, b, cc] = t.map(|i| d.positions[i as usize]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let mid = [(a[0] + b[0] + cc[0]) / 3.0, (a[1] + b[1] + cc[1]) / 3.0];
        assert!(
            n[0] * mid[0] + n[1] * mid[1] > 0.0,
            "inward triangle on the cylinder"
        );
    }
}

// 3. Fingerprints.
#[test]
fn fingerprints_are_stable_and_distinct() {
    if !gmsh_ready() {
        return;
    }
    let bytes = testing::box_step([100.0, 20.0, 10.0]).expect("make box");
    let a = import("box.step", &bytes);
    let b = import("box.step", &bytes);
    let fa: Vec<&str> = a.faces.iter().map(|f| f.fingerprint.as_str()).collect();
    let fb: Vec<&str> = b.faces.iter().map(|f| f.fingerprint.as_str()).collect();
    assert_eq!(fa, fb);
    let distinct: HashSet<&str> = fa.iter().copied().collect();
    assert_eq!(distinct.len(), 6, "fingerprints: {fa:?}");
}

// 4. Display mesh consistency.
#[test]
fn display_mesh_is_consistent() {
    if !gmsh_ready() {
        return;
    }
    let bytes = testing::cylinder_step(10.0, 50.0).expect("make cylinder");
    for p in [box_part(), import("cyl.step", &bytes)] {
        let d = &p.display;
        assert_eq!(d.positions.len(), d.normals.len());
        assert_eq!(d.triangles.len(), d.triangle_faces.len());
        let ids: HashSet<_> = p.faces.iter().map(|f| f.id).collect();
        assert!(d.triangle_faces.iter().all(|f| ids.contains(f)));
        for f in &p.faces {
            assert!(
                d.triangle_faces.contains(&f.id),
                "no triangle on face {:?}",
                f.id
            );
        }
        for (t, id) in d.triangles.iter().zip(&d.triangle_faces) {
            let [a, b, c] = t.map(|i| d.positions[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            for &i in t {
                let vn = d.normals[i as usize];
                let len = (vn[0] * vn[0] + vn[1] * vn[1] + vn[2] * vn[2]).sqrt();
                assert!((len - 1.0).abs() < 1e-9, "vertex normal not unit");
                assert!(
                    n[0] * vn[0] + n[1] * vn[1] + n[2] * vn[2] > 0.0,
                    "face {id:?}"
                );
            }
        }
        // Vertices are not shared between faces.
        let mut owner = std::collections::HashMap::new();
        for (t, id) in d.triangles.iter().zip(&d.triangle_faces) {
            for &i in t {
                assert_eq!(*owner.entry(i).or_insert(*id), *id, "vertex {i} shared");
            }
        }
        assert!(!d.edges.is_empty());
        assert!(d.edges.iter().all(|e| e.len() >= 2));
    }
}

// 5. Units.
#[test]
fn a_file_in_metres_imports_in_millimetres() {
    if !gmsh_ready() {
        return;
    }
    let bytes = testing::box_step_metres([0.1, 0.02, 0.01]).expect("make box");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(".METRE.") && !text.contains(".MILLI.,.METRE."),
        "the test file should be in metres"
    );
    let p = import("metres.step", &bytes);
    let (lo, hi) = p.display.bounds().expect("bounds");
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    for (s, e) in size.iter().zip([100.0, 20.0, 10.0]) {
        assert!(rel(*s, e) < 1e-6, "size {size:?}");
    }
}

// 6. Bad input.
#[test]
fn garbage_and_two_bodies_give_plain_errors() {
    if !gmsh_ready() {
        return;
    }
    let junk = b"this is not a CAD file at all \x00\x01\x02";
    for name in ["junk.step", "junk.iges"] {
        match import_cad(name, junk) {
            Err(MeshError::Gmsh(m)) | Err(MeshError::Input(m)) => assert!(!m.is_empty()),
            other => panic!("expected an error, got {other:?}"),
        }
    }
    let bytes = testing::two_boxes_step().expect("make two boxes");
    match import_cad("two.step", &bytes) {
        Err(MeshError::Input(m)) => assert_eq!(
            m,
            "This file has 2 solid bodies. SimpleSim 0.1 handles one body per part."
        ),
        other => panic!("expected the one-body error, got {other:?}"),
    }
    assert!(matches!(
        import_cad("part.stl", b"x"),
        Err(MeshError::Input(_))
    ));
}

// 7. A real bracket.
#[test]
fn bracket_step_imports() {
    if !gmsh_ready() {
        return;
    }
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/bracket.step"
    ))
    .expect("read bracket.step");
    let p = import("bracket.step", &bytes);
    assert!(p.faces.len() > 10, "{} faces", p.faces.len());
    assert!(
        p.faces
            .iter()
            .all(|f| f.area > 0.0 && !f.fingerprint.is_empty())
    );
    assert!(!p.display.triangles.is_empty());
}

#[test]
fn imports_work_from_several_threads() {
    if !gmsh_ready() {
        return;
    }
    let bytes = testing::box_step([30.0, 20.0, 10.0]).expect("make box");
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..4)
            .map(|_| s.spawn(|| import("b.step", &bytes).faces.len()))
            .collect();
        for h in hs {
            assert_eq!(h.join().expect("thread"), 6);
        }
    });
}
