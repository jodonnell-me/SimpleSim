//! No part of a contact stays unjoined without a word (review of issue #340): when two parts
//! share one mesh on most of their contact but not on all of it, the whole joint is tied.
//!
//! Two parts stand on each other on a large and a small place. The small one is 5e-5 mm away:
//! the search for joints counts it (limit 0.01 mm), the CAD kernel does not see one face
//! there (1e-7 mm), and it is only 3 to 4 % of the area. Reference: the same shape with the
//! small place touching exactly, one mesh everywhere. The gap itself adds nothing (see
//! `parts_with_a_small_gap_are_tied`), so what differs is the mesh near the small place, two or
//! three elements wide, and the tie. A tied joint was allowed 1 % (`bonded`); here the load
//! goes through a small place with sharp edges on a coarse mesh, so 5 % is allowed, set before
//! the first run. Without the small place the movement is many times larger.

use super::*;
use simplesim_core::assembly_results::JointMethod;
use std::f64::consts::PI;

const GAP: f64 = 5e-5;

/// A bridge on two feet on a plate; the small foot (5 × 5) ends `gap` above it.
fn bridge(gap: f64) -> Model {
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [100.0, 40.0, 10.0]),
        Solid::cuboid([5.0, 5.0, 20.0], [85.0, 30.0, 6.0])
            .fuse(Solid::cuboid([5.0, 5.0, 10.0], [30.0, 30.0, 10.0]))
            .fuse(Solid::cuboid(
                [85.0, 17.5, 10.0 + gap],
                [5.0, 5.0, 10.0 - gap],
            )),
    ]);
    m.fix(m.plane(0, 2, 0.0), FixtureKind::Fixed);
    // For the sliding joint; the same in every case.
    m.fix(m.plane(1, 1, 5.0), FixtureKind::Roller);
    m.fix(m.plane(1, 0, 5.0), FixtureKind::Roller);
    m.force(m.plane(1, 2, 26.0), [0.0, 0.0, -2000.0]);
    m.mesh(4.0, ElementOrder::Quadratic);
    m
}

/// A beam with a thick and a thin pin in the holes of a block; the thin one has `gap` around.
fn two_pins(gap: f64) -> Model {
    let up = [0.0, 0.0, 1.0];
    let pin = |x: f64, z0: f64, z1: f64, r: f64| {
        Solid::cylinder([x, 12.0, z0], up.map(|v| v * (z1 - z0)), r)
    };
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [70.0, 24.0, 20.0])
            .cut(pin(12.0, 0.0, 20.0, 8.0))
            .cut(pin(62.0, 12.0, 20.0, 1.5 + gap)),
        Solid::cuboid([4.0, 4.0, 22.0], [62.0, 16.0, 6.0])
            .fuse(pin(12.0, 0.0, 22.0, 8.0))
            .fuse(pin(62.0, 15.0, 22.0, 1.5)),
    ]);
    m.fix(m.plane(0, 2, 0.0), FixtureKind::Fixed);
    m.fix(m.plane(1, 2, 28.0), FixtureKind::Roller);
    m.force(m.plane(1, 0, 66.0), [0.0, 300.0, 0.0]);
    m.mesh(4.0, ElementOrder::Quadratic);
    m
}

fn largest(r: &RunResults) -> f64 {
    r.displacement_magnitude().into_iter().fold(0.0, f64::max)
}

fn left_out(r: &RunResults) -> Vec<&String> {
    let says = |n: &&String| n.contains("does not connect") || n.contains("could not be connected");
    assembly(r).notes.iter().filter(says).collect()
}

/// `area`: the exact one of the whole contact.
fn whole_contact_holds(shape: fn(f64) -> Model, area: f64, what: &str) {
    for kind in [JointKind::Bonded, JointKind::Sliding] {
        let run = |gap: f64| {
            let mut m = shape(gap);
            m.all_joints(kind);
            assert_eq!(m.joints().len(), 1);
            m.run()
        };
        let (exact, close) = (run(0.0), run(GAP));
        let joint = |r: &RunResults| assembly(r).joints[0].clone();
        assert_eq!(joint(&exact).method, JointMethod::SharedMesh);
        assert_eq!(joint(&close).method, JointMethod::Tied);
        // Facets of a round face lose less than 1 % of it with curved triangles.
        near(joint(&close).area, area, 0.01 * area, "area joined");
        near(
            largest(&close) / largest(&exact),
            1.0,
            0.05,
            &format!("{what}, {kind:?}: movement over that with one mesh"),
        );
        for r in [&exact, &close] {
            assert!(left_out(r).is_empty(), "{:?}", left_out(r));
        }
    }
}

#[test]
fn a_small_foot_a_hair_above_the_plate_is_joined_too() {
    if gmsh() {
        whole_contact_holds(bridge, 925.0, "bridge");
    }
}

#[test]
fn a_thin_pin_with_a_hair_of_play_is_joined_too() {
    if gmsh() {
        let area = 2.0 * PI * (8.0 * 20.0 + 1.5 * 5.0);
        whole_contact_holds(two_pins, area, "two pins");
    }
}

/// Meshes as if the small foot were not in the joint, so its face gets no partner.
struct WithoutSmallFoot;

impl StudyMesher for WithoutSmallFoot {
    fn mesh_part(
        &self,
        _: &Part,
        _: &MeshSettings,
        _: Option<&SizeField>,
        _: &RunControl,
    ) -> Result<FeMesh, String> {
        Err("several parts only".into())
    }

    fn mesh_section(
        &self,
        _: &Part,
        _: &Section,
        _: &MeshSettings,
        _: Option<&SizeField>,
        _: &RunControl,
    ) -> Result<FeMesh, String> {
        Err("3D only".into())
    }

    fn mesh_assembly(
        &self,
        assembly: &AssemblyToMesh,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        let mut a = assembly.clone();
        for (part, faces) in &mut a.joints[0].sides {
            let part = a.parts.iter().find(|p| p.id == *part).unwrap();
            faces.retain(|f| part.find_face(*f).unwrap().area > 26.0);
        }
        a.joints[0].area = 900.0;
        GmshMesher.mesh_assembly(&a, settings, sizes, control)
    }
}

/// Whatever the reason, a face of a joint that nothing connects is named.
#[test]
fn a_face_that_is_not_joined_is_named() {
    if !gmsh() {
        return;
    }
    for kind in [JointKind::Bonded, JointKind::Sliding] {
        let mut m = bridge(GAP);
        m.all_joints(kind);
        let r = m.run_with(&WithoutSmallFoot);
        assert_eq!(assembly(&r).joints[0].method, JointMethod::SharedMesh);
        let part = &m.p.parts[1];
        let foot = (part.faces.iter())
            .find(|f| (f.area - 25.0).abs() < 1e-6 && f.normal.unwrap().z < -0.9)
            .unwrap();
        let notes = left_out(&r);
        let name = format!("does not connect face {} of '{}'", foot.id.0, part.name);
        assert!(notes.len() == 1 && notes[0].contains(&name), "{notes:?}");
    }
}
