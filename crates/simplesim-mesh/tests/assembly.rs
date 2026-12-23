//! Meshing the parts of a study together (issue #340): one mesh across faces that touch,
//! nodes of its own for every part, and the faces and edges of each part kept.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;

use simplesim_core::adaptive::AssemblyToMesh;
use simplesim_core::run::{FeMesh, Point, RunControl, tet_volume};
use simplesim_core::*;
use simplesim_mesh::{
    Solid, apply_with_joints, build_step_bodies, is_available, mesh_assembly, new_bodies,
    read_bodies,
};

fn gmsh() -> bool {
    if is_available() {
        return true;
    }
    assert!(
        std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
        "Gmsh is required but was not found"
    );
    eprintln!("skipped: Gmsh is not available");
    false
}

/// A project with one study of all the solids, joints found.
fn project(solids: &[Solid]) -> (Project, StudyId) {
    let mut s = Session::new(Project::new("t"));
    let new = Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    };
    let study = StudyId(s.apply(new).unwrap().created[0]);
    let bytes = build_step_bodies(solids).unwrap();
    let all = read_bodies("all.step", &bytes).unwrap();
    let ticked: Vec<u32> = all.iter().map(|b| b.index).collect();
    let add = Command::AddBodies {
        step: StepFile::new("all.step", bytes.to_vec()),
        bodies: new_bodies(s.project(), "all.step", &all, &ticked),
        studies: vec![study],
    };
    apply_with_joints(&mut s, vec![add]).unwrap();
    (s.project().clone(), study)
}

fn settings(size: Option<f64>, element: ElementOrder) -> MeshSettings {
    MeshSettings {
        size: size.map_or(MeshSize::Auto, |size| MeshSize::Value { size }),
        element,
        ..MeshSettings::default()
    }
}

fn mesh(p: &Project, study: StudyId, settings: &MeshSettings) -> FeMesh {
    let a = AssemblyToMesh::of(p, study).unwrap();
    mesh_assembly(&a, settings, None, &RunControl::new()).unwrap()
}

fn volume(m: &FeMesh, part: usize) -> f64 {
    let tets = &m.tets[m.parts[part].elements.clone()];
    tets.iter().map(|t| tet_volume(&m.nodes, t)).sum()
}

fn area(m: &FeMesh, tris: impl Iterator<Item = [usize; 3]>) -> f64 {
    tris.map(|t| {
        let [a, b, c] = t.map(|n| m.nodes[n]);
        let (u, v): (Point, Point) = (
            std::array::from_fn(|k| b[k] - a[k]),
            std::array::from_fn(|k| c[k] - a[k]),
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
    })
    .sum()
}

/// Every part keeps to its own nodes, and every face and edge of every part is there.
fn check_parts(p: &Project, study: StudyId, m: &FeMesh) {
    let ids = p.study(study).unwrap().parts();
    assert_eq!(m.parts.len(), ids.len());
    let mut nodes = 0;
    for (x, id) in m.parts.iter().zip(ids) {
        assert_eq!((x.keys.part, x.nodes.start), (id, nodes));
        nodes = x.nodes.end;
        for t in &m.tets[x.elements.clone()] {
            assert!(t.iter().all(|n| x.nodes.contains(n)));
        }
        let part = p.part(id).unwrap();
        for f in part.faces.iter() {
            let key = m.face_key(id, f.id).unwrap();
            assert_eq!(m.cad_face(key), (Some(id), f.id));
            let a = area(m, m.face_tris[&key].iter().copied());
            assert!((a - f.area).abs() < 0.06 * f.area, "{a} {}", f.area);
        }
        for e in part.edges.iter() {
            let key = m.edge_key(id, e.id).unwrap();
            assert_eq!(m.cad_edge(key), (Some(id), e.id));
            let length: f64 = m.edge_lines[&key]
                .iter()
                .map(|l| {
                    let [a, b] = l.map(|n| m.nodes[n]);
                    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
                })
                .sum();
            assert!((length - e.length).abs() < 0.03 * e.length);
        }
    }
    assert_eq!(nodes, m.nodes.len());
}

/// The two sides of every matched triangle are at the same place, on different parts.
fn matched_area(m: &FeMesh, joint: usize) -> f64 {
    let list = &m.matched[joint].triangles;
    for [a, b] in list {
        for k in 0..3 {
            assert_eq!(m.nodes[a[k]], m.nodes[b[k]]);
            assert_ne!(m.part_of_node(a[k]), m.part_of_node(b[k]));
        }
    }
    area(m, list.iter().map(|t| t[0]))
}

#[test]
fn a_small_block_on_a_large_one_shares_its_face() {
    if !gmsh() {
        return;
    }
    let (p, study) = project(&[
        Solid::cuboid([0.0; 3], [30.0, 30.0, 10.0]),
        Solid::cuboid([20.0, 5.0, 10.0], [20.0, 10.0, 8.0]),
    ]);
    for element in [ElementOrder::Linear, ElementOrder::Quadratic] {
        let m = mesh(&p, study, &settings(Some(4.0), element));
        check_parts(&p, study, &m);
        assert!((volume(&m, 0) - 9000.0).abs() < 1e-6);
        assert!((volume(&m, 1) - 1600.0).abs() < 1e-6);
        assert_eq!(m.matched.len(), 1);
        assert!((matched_area(&m, 0) - 100.0).abs() < 1e-9);
    }
}

#[test]
fn a_pin_in_a_hole_shares_the_round_face() {
    if !gmsh() {
        return;
    }
    let pin = || Solid::cylinder([15.0, 15.0, -5.0], [0.0, 0.0, 20.0], 5.0);
    let plate = Solid::cuboid([0.0; 3], [30.0, 30.0, 10.0]).cut(pin());
    let (p, study) = project(&[plate, pin()]);
    let m = mesh(&p, study, &settings(Some(3.0), ElementOrder::Quadratic));
    check_parts(&p, study, &m);
    assert_eq!(m.matched.len(), 1);
    let exact = 2.0 * PI * 5.0 * 10.0;
    assert!((matched_area(&m, 0) - exact).abs() < 0.03 * exact);
}

#[test]
fn a_gap_is_not_meshed_across() {
    if !gmsh() {
        return;
    }
    let (p, study) = project(&[
        Solid::cuboid([0.0; 3], [10.0; 3]),
        Solid::cuboid([0.0, 0.0, 10.005], [10.0; 3]),
    ]);
    assert_eq!(p.study(study).unwrap().assembly.joints.len(), 1);
    let m = mesh(&p, study, &settings(Some(4.0), ElementOrder::Linear));
    check_parts(&p, study, &m);
    assert!(m.matched.is_empty());
}

#[test]
fn three_parts_and_an_own_size_for_each() {
    if !gmsh() {
        return;
    }
    let (p, study) = project(&[
        Solid::cuboid([0.0; 3], [60.0, 60.0, 30.0]),
        Solid::cuboid([0.0, 0.0, 30.0], [6.0, 6.0, 6.0]),
        Solid::cuboid([6.0, 0.0, 30.0], [6.0, 6.0, 6.0]),
    ]);
    let m = mesh(&p, study, &settings(None, ElementOrder::Linear));
    check_parts(&p, study, &m);
    assert_eq!(m.matched.len(), 3);
    for j in 0..3 {
        assert!((matched_area(&m, j) - 36.0).abs() < 1e-9);
    }
    // The small blocks have the small size of their own.
    let edge = |i: usize| {
        let n = m.parts[i].elements.len() as f64;
        (volume(&m, i) / n).cbrt()
    };
    assert!(edge(1) < 0.35 * edge(0), "{} {}", edge(1), edge(0));
    // A local size on a face of the second part works.
    let part = p.study(study).unwrap().parts()[1];
    let fine = MeshSettings {
        controls: vec![MeshControl {
            region: MeshRegion::Target {
                target: Target::Faces {
                    part,
                    faces: vec![p.part(part).unwrap().faces[0].id],
                },
            },
            size: 0.2,
            growth: 1.5,
        }],
        min_size: Some(0.2),
        ..settings(Some(3.0), ElementOrder::Linear)
    };
    let plain = settings(Some(3.0), ElementOrder::Linear);
    let count = |s: &MeshSettings| mesh(&p, study, s).parts[1].elements.len();
    assert!(count(&fine) > 5 * count(&plain));
}
