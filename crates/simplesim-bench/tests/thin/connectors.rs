//! Connectors on sheets (0.9.6, issue #368): what must hold whatever the mesh. The comparisons with
//! solids are in `holes.rs`. The references are statics, written out at each test.

use super::holes::{all_joints, balanced, bolt, connect, cross, ring};
use super::*;
use simplesim_core::assembly::{
    BoltEnd, ConnectorKind, JointKind, Pin, RigidLink, Spring, Tightening, bonded_joints_of,
};
use simplesim_core::assembly_results::{AreaCause, AssemblyResults};

fn assembly(r: &RunResults) -> &AssemblyResults {
    r.assembly.as_deref().unwrap()
}

fn steel(m: &Model) -> MaterialId {
    m.project().materials[0].id
}

/// Runs it with every connector in balance.
fn run(m: &Model) -> RunResults {
    let r = m.run();
    balanced(&r);
    r
}

/// The same with a spring to the ground, whose force is in the total of the reactions only, or with
/// nothing but tightened bolts: the reactions are then round-off of the bolts' forces.
fn run_apart(m: &Model) -> RunResults {
    let r = m.try_run().unwrap();
    solved(&r);
    balanced(&r);
    r
}

/// A flat sheet with round holes of 9 mm, as the script of its surface, number `n`.
fn strip(n: usize, [x, y, z]: Point, [w, h]: [f64; 2], holes: &[[f64; 2]]) -> String {
    let mut out = format!("Rectangle({n}) = {{{x},{y},{z}, {w},{h}, 0}};\n");
    for (i, [hx, hy]) in holes.iter().enumerate() {
        let tool = 100 * n + i;
        out += &format!(
            "Disk({tool}) = {{{hx},{hy},{z}, 4.5}};
BooleanDifference{{ Surface{{{n}}}; Delete; }}{{ Surface{{{tool}}}; Delete; }}\n"
        );
    }
    out
}

fn pin(holes: Vec<Target>, material: MaterialId) -> Pin {
    Pin {
        holes,
        diameter: None,
        material: Some(material),
        stiff: false,
        hold_turning: false,
        hold_sliding: true,
    }
}

/// Two strips of 100 × 40 mm, 3 mm thick, that overlap by 40 mm at the origin, with a bolt there.
fn lap(force: f64) -> (Model, PartId, PartId) {
    let m = Model::new();
    let a = m.surface(
        "A",
        &strip(1, [-80.0, -20.0, 0.0], [100.0, 40.0], &[[0.0; 2]]),
        3.0,
    );
    let b = m.surface(
        "B",
        &strip(1, [-20.0, -20.0, 3.0], [100.0, 40.0], &[[0.0; 2]]),
        3.0,
    );
    all_joints(&m, JointKind::Sliding);
    let (head, nut) = (
        ring(&m, b, [0.0, 0.0, 3.0], 4.5),
        ring(&m, a, [0.0; 3], 4.5),
    );
    connect(&m, bolt(steel(&m), head, nut, force));
    m.size(8.0);
    (m, a, b)
}

/// Tightening alone gives exactly the typed force in every bolt, as for solids, and the sheets press on
/// each other with the sum.
#[test]
fn tightening_alone_gives_the_typed_force() {
    if !gmsh() {
        return;
    }
    let at = [[-15.0, -12.0], [15.0, -12.0], [-15.0, 12.0], [15.0, 12.0]];
    let forces = [10_000.0, 14_000.0, 6_000.0, 0.0];
    for (kind, draft) in [
        (JointKind::Sliding, false),
        (JointKind::Sliding, true),
        (JointKind::Bonded, false),
    ] {
        let m = Model::new();
        let low = m.surface(
            "Low",
            &strip(1, [-30.0, -25.0, 0.0], [60.0, 50.0], &at),
            2.0,
        );
        let up = m.surface("Up", &strip(1, [-30.0, -25.0, 2.5], [60.0, 50.0], &at), 3.0);
        all_joints(&m, kind);
        for ([x, y], f) in at.iter().zip(forces) {
            let (head, nut) = (
                ring(&m, up, [*x, *y, 2.5], 4.5),
                ring(&m, low, [*x, *y, 0.0], 4.5),
            );
            connect(&m, bolt(steel(&m), head, nut, f));
        }
        m.fix(m.edges(low, |x| x[0] < -29.9), FixtureKind::Fixed);
        m.size(6.0);
        m.mesh(|s| s.draft_shells = draft);
        let r = run_apart(&m);
        let a = assembly(&r);
        for (c, f) in a.connectors.iter().zip(forces) {
            within("pull (N)", c.pull.unwrap(), f, 14_000.0, 1e-6);
            // From the outside of one sheet to that of the other.
            same3(
                "head",
                c.ends[0].point,
                [c.ends[0].point[0], c.ends[0].point[1], 4.0],
                1.0,
            );
            same3(
                "nut",
                c.ends[1].point,
                [c.ends[1].point[0], c.ends[1].point[1], -1.0],
                1.0,
            );
            // (Sideways the bolts share what the sheets do to each other.)
            let down = c.ends[0].force[2];
            within("on the upper sheet", down, -f, 14_000.0, 1e-6);
        }
        within(
            "between the sheets",
            a.joints[0].force[2].abs(),
            30_000.0,
            30_000.0,
            1e-6,
        );
        assert!(norm(r.reaction_total) < 1e-3);
        let glued = (a.notes.iter()).any(|n| n.contains("carries most of the load"));
        assert_eq!(glued, kind == JointKind::Bonded);
    }
}

/// The two sheets of a fork as one part of two surfaces: the same as two parts. The lug is held by the
/// pin alone. Each half of the pin carries half of the load by symmetry.
#[test]
fn a_pin_through_two_sheets_of_one_part() {
    if !gmsh() {
        return;
    }
    let make = |one: bool| {
        let m = Model::new();
        let ear = |n, z| strip(n, [-60.0, -20.0, z], [80.0, 40.0], &[[0.0; 2]]);
        let ears = match one {
            true => vec![m.surface("Fork", &(ear(1, -5.0) + &ear(2, 5.0)), 3.0); 2],
            false => vec![
                m.surface("Ear 1", &ear(1, -5.0), 3.0),
                m.surface("Ear 2", &ear(1, 5.0), 3.0),
            ],
        };
        let lug = strip(1, [-20.0, -20.0, 0.0], [80.0, 40.0], &[[0.0; 2]]);
        let lug = m.surface("Lug", &lug, 5.0);
        let holes = vec![
            ring(&m, ears[0], [0.0, 0.0, -5.0], 4.5),
            ring(&m, lug, [0.0; 3], 4.5),
            ring(&m, ears[1], [0.0, 0.0, 5.0], 4.5),
        ];
        connect(&m, ConnectorKind::Pin(pin(holes, steel(&m))));
        ears.iter().take(if one { 1 } else { 2 }).for_each(|p| {
            m.fix(m.edges(*p, |x| x[0] < -59.9), FixtureKind::Fixed);
        });
        // Stops the turn about the pin and takes nothing.
        let end = |x: Point| x[0] > 59.9;
        m.hold(m.edges(lug, end), [false, true, false]);
        m.force(m.edges(lug, end), [4000.0, 0.0, 0.0]);
        m.size(8.0);
        let r = run(&m);
        let at = nearest(&r, [60.0, 0.0, 0.0]);
        (r.displacement[at][0], assembly(&r).connectors[0].clone())
    };
    let ((u, one), (v, two)) = (make(true), make(false));
    near("movement", u, v, 0.5);
    for c in [&one, &two] {
        near("shear", c.shear().unwrap(), 2000.0, 0.5);
        within("pull", c.pull.unwrap(), 0.0, 4000.0, 0.5);
        same3(
            "on the lug",
            c.ends[1].force,
            [-c.ends[0].force[0] - c.ends[2].force[0], 0.0, 0.0],
            1e6,
        );
        within(
            "force on the lug",
            c.ends[1].force[0].abs(),
            4000.0,
            4000.0,
            1e-5,
        );
    }
    near(
        "bending",
        one.bending().unwrap(),
        two.bending().unwrap(),
        0.5,
    );
}

/// The lap joint with both strips in one part. Its joint can be made Sliding, and the bolt's editor
/// offers it.
#[test]
fn a_bolt_through_two_sheets_of_one_part() {
    if !gmsh() {
        return;
    }
    let moved = |one: bool| {
        let (m, right) = if one {
            let m = Model::new();
            let script = strip(1, [-80.0, -20.0, 0.0], [100.0, 40.0], &[[0.0; 2]])
                + &strip(2, [-20.0, -20.0, 3.0], [100.0, 40.0], &[[0.0; 2]]);
            let p = m.surface("Both", &script, 3.0);
            let kind = bolt(
                steel(&m),
                ring(&m, p, [0.0, 0.0, 3.0], 4.5),
                ring(&m, p, [0.0; 3], 4.5),
                2000.0,
            );
            let joints = m.joints();
            assert_eq!(joints.len(), 1);
            assert_eq!(
                bonded_joints_of(&m.project(), m.study, &kind),
                [joints[0].id]
            );
            all_joints(&m, JointKind::Sliding);
            assert!(bonded_joints_of(&m.project(), m.study, &kind).is_empty());
            connect(&m, kind);
            m.size(8.0);
            (m, p)
        } else {
            let (m, _, b) = lap(2000.0);
            (m, b)
        };
        let left = m.project().parts[0].id;
        m.fix(m.edges(left, |x| x[0] < -79.9), FixtureKind::Fixed);
        m.force(m.edges(right, |x| x[0] > 79.9), [800.0, 0.0, 0.0]);
        let r = run(&m);
        let c = assembly(&r).connectors[0].clone();
        near("shear", c.shear().unwrap(), 800.0, 1e-5);
        r.displacement[nearest(&r, [80.0, 0.0, 3.0])]
    };
    let (a, b) = (moved(true), moved(false));
    near("along", a[0], b[0], 0.5);
    near("down", a[2], b[2], 0.5);
}

/// A lever that only a pin and a spring to the ground hold (`pins.rs` of the solids): load Q down at
/// x = −40, the spring at the middle of its face at x = 30, the pin at 0. Moments about the pin:
/// S = 40/30 Q; the pin carries Q + S. The springs that help the solution leave no trace.
#[test]
fn a_sheet_held_by_connectors_only() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    // The lever stands upright in the plane x, z; the block with the pin's other hole beside it.
    let upright = "Rotate { {1,0,0}, {0,0,0}, Pi/2 } { Surface{:}; }";
    let script = "Rectangle(1) = {-40,-10,0, 60,20, 0};
Disk(2) = {0,0,0, 5};
BooleanDifference{ Surface{1}; Delete; }{ Surface{2}; Delete; }
Rectangle(3) = {20,-10,0, 20,20, 0};
Coherence;\n";
    let lever = m.surface("Lever", &format!("{script}{upright}"), 4.0);
    let block = m.solid(
        "Block",
        "Box(1) = {-15,5,-15, 30,10,30};
Cylinder(2) = {0,5,0, 0,10,0, 5};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
    );
    m.fix(m.faces(block, |f| f.centroid.y > 14.9), FixtureKind::Fixed);
    let holes = vec![
        m.faces(block, |f| f.kind == FaceKind::Cylinder),
        ring(&m, lever, [0.0; 3], 5.0),
    ];
    connect(&m, ConnectorKind::Pin(pin(holes, steel(&m))));
    let end = m.faces(lever, |f| f.centroid.x > 20.0);
    connect(
        &m,
        ConnectorKind::Spring(Spring {
            a: end,
            b: None,
            stiffness: 20_000.0,
            sideways_stiffness: 0.0,
            turning_stiffness: 0.0,
            start_force: 0.0,
            direction: Some(vec3([0.0, 0.0, 1.0])),
        }),
    );
    let q = 300.0;
    m.force(m.edges(lever, |x| x[0] < -39.9), [0.0, 0.0, -q]);
    m.size(6.0);
    let r = run_apart(&m);
    let c = &assembly(&r).connectors;
    let s = q * 40.0 / 30.0;
    same3("spring", c[1].ends[0].force, [0.0, 0.0, -s], q);
    same3("pin", c[0].ends[1].force, [0.0, 0.0, q + s], q);
    // Nothing holds the turn about the pin without the spring.
    let id = m.project().studies[0].assembly.connectors[1].id;
    m.ok(Command::SetSuppressed {
        id: id.0,
        suppressed: true,
    });
    let e = m.refused();
    assert!(e.contains("'Lever' can turn about Y"), "{e}");
}

/// A spring to the ground, stiff in all ways, as the only support of a sheet whose top is the picked
/// face: force and moment on the sheet about the middle of that face, by statics. The load is at the
/// middle of the thickness, 1 mm below.
#[test]
fn a_spring_holds_the_picked_side_of_a_sheet() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let p = m.surface("Sheet", "Rectangle(1) = {0,0,0, 40,30, 0};", 2.0);
    m.position(p, SurfacePosition::Top);
    connect(
        &m,
        ConnectorKind::Spring(Spring {
            a: m.faces(p, |_| true),
            b: None,
            stiffness: 1000.0,
            sideways_stiffness: 400.0,
            turning_stiffness: 1e6,
            start_force: 0.0,
            direction: Some(vec3([0.0, 0.0, 1.0])),
        }),
    );
    let f = [10.0, 20.0, -30.0];
    m.force(m.edges(p, |x| x[0] > 39.9), f);
    m.size(8.0);
    let r = run_apart(&m);
    let c = &assembly(&r).connectors[0];
    same3("point", c.ends[0].point, [20.0, 15.0, 0.0], 1.0);
    same3("force", c.ends[0].force, f.map(|v| -v), 40.0);
    // The sheet lies on the other side of the face's normal.
    let up = r.mesh.shells.normals[0][0][2];
    let arm = [20.0, 0.0, -up];
    same3("moment", c.ends[0].moment, cross(arm, f).map(|v| -v), 800.0);
    within(
        "shorter by",
        c.length_change.unwrap().abs(),
        0.03,
        0.03,
        1e-5,
    );
}

/// A rigid link between a face of a sheet and another one, or a face of a block: statics, and no
/// distance between any two points of the two faces changes.
#[test]
fn a_rigid_link_on_sheets() {
    if !gmsh() {
        return;
    }
    // Strips of two faces; those next to each other are linked.
    let two = |x: f64, z: f64| {
        format!(
            "Rectangle(1) = {{{x},0,{z}, 30,20, 0}};
Rectangle(2) = {{{},0,{z}, 30,20, 0}};
Coherence;",
            x + 30.0
        )
    };
    for solid in [false, true] {
        let m = Model::new();
        let a = m.surface("A", &two(-60.0, 0.0), 2.0);
        let on_a = m.faces(a, |f| f.centroid.x > -30.0);
        let (b, on_b) = if solid {
            let b = m.solid("B", "Box(1) = {20,0,5, 40,20,10};");
            (b, m.faces(b, |f| f.centroid.x < 20.1))
        } else {
            let b = m.surface("B", &two(20.0, 8.0), 2.0);
            (b, m.faces(b, |f| f.centroid.x < 50.0))
        };
        let nodes_of = |r: &RunResults, t: &Target| -> Vec<usize> {
            let Target::Faces { part, faces } = t else {
                unreachable!()
            };
            let key = r.mesh.face_key(*part, faces[0]).unwrap();
            r.mesh.face_tris[&key].iter().flatten().copied().collect()
        };
        connect(
            &m,
            ConnectorKind::RigidLink(RigidLink {
                a: on_a.clone(),
                b: on_b.clone(),
            }),
        );
        m.fix(m.edges(a, |x| x[0] < -59.9), FixtureKind::Fixed);
        let f = [50.0, 8.0, -12.0];
        let at = if solid {
            m.force(m.faces(b, |f| f.centroid.x > 59.9), f);
            [60.0, 10.0, 10.0]
        } else {
            m.force(m.edges(b, |x| x[0] > 79.9), f);
            [80.0, 10.0, 8.0]
        };
        m.size(6.0);
        let r = run(&m);
        let c = &assembly(&r).connectors[0];
        same3("on the first", c.ends[0].force, f, 60.0);
        let moment = cross(sub(at, c.ends[0].point), f);
        same3("moment on the first", c.ends[0].moment, moment, 5000.0);
        same3(
            "on the second",
            c.ends[1].moment,
            moment.map(|v| -v),
            5000.0,
        );
        let (p, q) = (nodes_of(&r, &on_a), nodes_of(&r, &on_b));
        let largest = r.displacement.iter().map(|u| norm(*u)).fold(0.0, f64::max);
        for (i, j) in p.iter().zip(q.iter().rev()) {
            let (x, u) = (
                sub(r.mesh.nodes[*i], r.mesh.nodes[*j]),
                sub(r.displacement[*i], r.displacement[*j]),
            );
            let longer = (0..3).map(|k| x[k] * u[k]).sum::<f64>() / norm(x);
            assert!(longer.abs() < 1e-8 * largest, "{longer:e}");
        }
        let area = (assembly(&r).unreliable.iter())
            .find(|a| matches!(a.cause, AreaCause::Connector(_)))
            .unwrap();
        assert!(!area.shells.is_empty() && area.elements.is_empty() != solid);
    }
    // A fixture that stops turning on the same points.
    let m = Model::new();
    let a = m.surface("A", &two(-60.0, 0.0), 2.0);
    let b = m.surface("B", &two(20.0, 8.0), 2.0);
    let (on_a, on_b) = (m.faces(a, |_| true), m.faces(b, |f| f.centroid.x < 50.0));
    connect(&m, ConnectorKind::RigidLink(RigidLink { a: on_a, b: on_b }));
    m.fix(m.edges(a, |x| x[0] < -59.9), FixtureKind::Fixed);
    m.force(m.edges(b, |x| x[0] > 79.9), [1.0, 0.0, 0.0]);
    let e = m.refused();
    assert!(e.contains("a fixture stops from turning"), "{e}");
}

/// The lap joint without fixtures. Pulled at both ends the bolt carries the load F; pulled at one end
/// it speeds up the other strip, which is half of the mass: F/2. The two pulls are 3 mm apart in height, or
/// the one 1.5 mm above the middle of all, so it also starts to turn with α = M/I, M = 3 F or 1.5 F and
/// I = 2 m (100²/12 + 30²) for two strips of length 100 whose middles are at ±30 (the thickness and the
/// holes left out). Each strip, 1.5 mm from the middle, takes 1.5 m α of the pull by that. Soft springs
/// give the first too.
#[test]
fn a_bolted_joint_without_fixtures() {
    if !gmsh() {
        return;
    }
    for free_parts in [FreeParts::InertiaRelief, FreeParts::SoftSprings] {
        let shear = |both: bool| {
            let (m, a, b) = lap(3000.0);
            m.ok(Command::SetSolverSettings {
                study: m.study,
                settings: SolverSettings { free_parts },
            });
            // Soft springs need loads in balance, so the ends also take the turning moment 3 F.
            let up = match free_parts {
                FreeParts::SoftSprings => 1800.0 / 160.0,
                _ => 0.0,
            };
            if both {
                m.force(m.edges(a, |x| x[0] < -79.9), [-600.0, 0.0, -up]);
            }
            m.force(m.edges(b, |x| x[0] > 79.9), [600.0, 0.0, up]);
            let r = run(&m);
            assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
            assembly(&r).connectors[0].shear().unwrap()
        };
        let limit = match free_parts {
            FreeParts::InertiaRelief => 0.01,
            // The springs take a little of the load.
            _ => 0.5,
        };
        let turning = |m: f64| match free_parts {
            FreeParts::InertiaRelief => 1.5 * m / (2.0 * (100.0 * 100.0 / 12.0 + 30.0 * 30.0)),
            _ => 0.0,
        };
        near(
            "pulled at both ends",
            shear(true),
            600.0 - turning(1800.0),
            limit,
        );
        if free_parts == FreeParts::InertiaRelief {
            near(
                "pulled at one end",
                shear(false),
                300.0 - turning(900.0),
                0.01,
            );
        }
    }
}

/// A post of beams on a sheet that only a bolt holds: the bolt carries the load of the post.
#[test]
fn a_frame_on_a_bolted_sheet() {
    if !gmsh() {
        return;
    }
    let (m, _, b) = lap(0.0);
    let left = m.project().parts[0].id;
    m.fix(m.edges(left, |x| x[0] < -79.9), FixtureKind::Fixed);
    all_joints(&m, JointKind::NotJoined);
    let s = m.section("Post", SectionShape::RoundBar { diameter: 10.0 });
    let f = m.frame(
        "Post",
        &[[50.0, 0.0, 4.5], [50.0, 0.0, 54.5]],
        vec![beam(1, 1, 2, s)],
    );
    assert_eq!(m.joints().iter().filter(|j| j.holds()).count(), 1);
    let load = [30.0, 20.0, -50.0];
    m.force(points(f, &[2]), load);
    let r = run(&m);
    let c = &assembly(&r).connectors[0];
    // Two digits less than round-off: a stiff joint, and a sheet that hangs on a bolt.
    let moment = cross(sub([50.0, 0.0, 54.5], c.ends[1].point), load);
    let off = norm(sub(c.ends[1].force, load)) / 60.0;
    let turned = norm(sub(c.ends[1].moment, moment)) / 3000.0;
    println!("off by {off:.1e}, {turned:.1e}");
    assert!(off < 1e-6 && turned < 1e-6);
    assert!(b != left);
}

/// The sheets within one hole diameter of the wall are marked, named and left out of adaptive meshing.
#[test]
fn the_area_round_a_bolt() {
    if !gmsh() {
        return;
    }
    let (m, a, b) = lap(5000.0);
    m.fix(m.edges(a, |x| x[0] < -79.9), FixtureKind::Fixed);
    m.force(m.edges(b, |x| x[0] > 79.9), [2000.0, 0.0, 0.0]);
    let check = |r: &RunResults| {
        let a = assembly(r);
        for (n, x) in r.mesh.nodes.iter().enumerate() {
            if x[0].hypot(x[1]) <= 13.5 {
                assert!(a.unreliable_nodes[n], "{x:?}");
            }
        }
        let area = (a.unreliable.iter())
            .find(|a| matches!(a.cause, AreaCause::Connector(_)))
            .unwrap();
        assert!(!area.shells.is_empty() && area.elements.is_empty());
        assert_eq!(area.text, "bolt 'Connector 1'");
        let place = a.highest_stress_elsewhere.unwrap().position;
        assert!(place[0].hypot(place[1]) > 13.5);
        assert!((a.notes.iter()).any(|n| n.contains("contact is not calculated")));
    };
    check(&run(&m));
    // With the sheets joined by the bolt alone, so that the joint does not hide it.
    let (m, a, b) = lap(0.0);
    m.fix(m.edges(a, |x| x[0] < -79.9), FixtureKind::Fixed);
    m.force(m.edges(b, |x| x[0] > 79.9), [2000.0, 0.0, 0.0]);
    all_joints(&m, JointKind::NotJoined);
    m.ok(Command::SetAdaptiveMeshing {
        study: m.study,
        adaptive: Some(AdaptiveSettings {
            target_percent: 2.0,
            max_passes: 4,
            max_nodes: 100_000,
        }),
    });
    m.size(15.0);
    let r = run(&m);
    check(&r);
    let a = r.adaptive.as_deref().unwrap();
    for p in &a.passes {
        println!("{} nodes, {:.2} %", p.nodes, p.error_percent);
    }
    assert!(a.passes.len() > 1 && a.last().unwrap().error_percent <= 2.0);
    let area = &assembly(&r).unreliable[0];
    assert!((area.shells.iter()).all(|e| a.left_out.contains(&r.mesh.shell_number(*e))));
    assert!((a.left_out_areas.iter()).any(|t| t.contains("bolt 'Connector 1'")));
}

/// A head over the edge of its sheet: the share of the ring is that of the solid (85 %, `bolts.rs`
/// of the solids has the geometry), and is told.
#[test]
fn a_head_that_hangs_over_the_edge_of_a_sheet() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let low = strip(1, [-20.0, 0.0, 0.0], [60.0, 30.0], &[[5.0, 15.0]]);
    let up = strip(1, [0.0, 0.0, 3.0], [40.0, 30.0], &[[5.0, 15.0]]);
    let (low, up) = (m.surface("Low", &low, 3.0), m.surface("Up", &up, 3.0));
    let (head, nut) = (
        ring(&m, up, [5.0, 15.0, 3.0], 4.5),
        ring(&m, low, [5.0, 15.0, 0.0], 4.5),
    );
    connect(&m, bolt(steel(&m), head, nut, 5000.0));
    m.fix(m.edges(low, |x| x[0] > 39.9), FixtureKind::Fixed);
    m.size(5.0);
    let r = run(&m);
    let notes: Vec<&String> = (assembly(&r).notes.iter())
        .filter(|n| n.contains("hangs over"))
        .collect();
    assert!(
        notes.len() == 1 && notes[0].contains("only 85 % of the area under its head"),
        "{notes:?}"
    );
}

/// A spring pulls on the picked face evenly. So the stress of a sheet on a spring is that of the same sheet
/// with that force as a load, everywhere, and nothing of it is marked as not reliable.
#[test]
fn a_spring_hides_no_stress() {
    if !gmsh() {
        return;
    }
    let plate = |with: &dyn Fn(&Model, PartId)| -> Model {
        let m = Model::new();
        let p = m.surface(
            "Plate",
            &strip(1, [0.0; 3], [200.0, 100.0], &[[100.0, 50.0]]),
            2.0,
        );
        m.fix(m.edges(p, |x| x[0] < 0.1), FixtureKind::Fixed);
        m.force(m.edges(p, |x| x[0] > 199.9), [1000.0, 0.0, 10.0]);
        with(&m, p);
        m.size(10.0);
        m
    };
    let on_spring = plate(&|m, p| {
        connect(
            m,
            ConnectorKind::Spring(Spring {
                a: m.faces(p, |_| true),
                b: None,
                stiffness: 5.0,
                sideways_stiffness: 0.0,
                turning_stiffness: 0.0,
                start_force: 0.0,
                direction: Some(vec3([0.0, 0.0, 1.0])),
            }),
        );
    });
    let r = run_apart(&on_spring);
    let a = assembly(&r);
    let end = a.connectors[0].ends[0].force;
    assert!(end[2] < -1.0, "{end:?}");
    let loaded = plate(&|m, p| {
        m.force(m.faces(p, |_| true), end);
    })
    .run();
    let top = r.von_mises.iter().copied().fold(0.0, f64::max);
    for (x, y) in r.von_mises.iter().zip(&loaded.von_mises) {
        assert!((x - y).abs() < 1e-5 * top, "{x} {y}");
    }
    assert!(a.unreliable.is_empty(), "{:?}", a.unreliable);
    let elsewhere = a.highest_stress_elsewhere.unwrap();
    assert_eq!(elsewhere.value, top);
}

/// A pin in a part of a circle works as in solids, and both say so.
#[test]
fn a_pin_in_a_part_of_a_circle() {
    if !gmsh() {
        return;
    }
    for (cut, share) in [
        (None, None),
        (Some(20.0), Some("50 %")),
        (Some(80.0), Some("25 %")),
    ] {
        for solid in [false, true] {
            let m = Model::new();
            // The pin at the middle, in the middle of a long side, or at a corner.
            let at = match cut {
                None => [0.0, 0.0],
                Some(x) if x < 50.0 => [0.0, 20.0],
                Some(x) => [x, 20.0],
            };
            let part = |name: &str, [x, y, w, h]: [f64; 4], z: f64| -> PartId {
                let [cx, cy] = at;
                if solid {
                    let z = z - 1.5;
                    let s = format!(
                        "Box(1) = {{{x},{y},{z}, {w},{h},3}};\nCylinder(2) = {{{cx},{cy},{z}, 0,0,3, 4.5}};
BooleanDifference{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}"
                    );
                    m.solid(name, &s)
                } else {
                    let s = format!(
                        "Rectangle(1) = {{{x},{y},{z}, {w},{h}, 0}};\nDisk(2) = {{{cx},{cy},{z}, 4.5}};
BooleanDifference{{ Surface{{1}}; Delete; }}{{ Surface{{2}}; Delete; }}"
                    );
                    m.surface(name, &s, 3.0)
                }
            };
            let low = part("Low", [-80.0, -30.0, 180.0, 60.0], 0.0);
            let up = part("Up", [-20.0, -20.0, 100.0, 40.0], 3.0);
            all_joints(&m, JointKind::NotJoined);
            let hole = |p: PartId, z: f64| match solid {
                true => m.faces(p, |f| f.kind == FaceKind::Cylinder),
                false => ring(&m, p, [at[0], at[1], z], 4.5),
            };
            let kind = Pin {
                hold_turning: true,
                ..pin(vec![hole(low, 0.0), hole(up, 3.0)], steel(&m))
            };
            connect(&m, ConnectorKind::Pin(kind));
            let side = |p: PartId, on: &dyn Fn(Point) -> bool| match solid {
                true => m.faces(p, |f| on(f.centroid.to_array())),
                false => m.edges(p, on),
            };
            m.fix(side(low, &|x| x[0] < -79.9), FixtureKind::Fixed);
            let end = |x: Point| match cut {
                Some(_) => x[1] < -19.9,
                None => x[0] > 79.9,
            };
            m.force(side(up, &end), [100.0, 30.0, 0.0]);
            m.size(4.0);
            let r = run_apart(&m);
            let c = &assembly(&r).connectors[0];
            println!(
                "{cut:?} solid {solid}: shear {:?}, bending {:?}",
                c.shear(),
                c.bending()
            );
            near("shear", c.shear().unwrap(), 100.0_f64.hypot(30.0), 1e-3);
            let told = |n: &&String| n.contains("of a full circle");
            let notes: Vec<&String> = assembly(&r).notes.iter().filter(told).collect();
            match share {
                None => assert!(notes.is_empty(), "{notes:?}"),
                Some(share) => {
                    assert_eq!(notes.len(), 1, "{notes:?}");
                    assert!(
                        notes[0].contains(&format!("hole 2 is only {share}")),
                        "{notes:?}"
                    );
                }
            }
        }
    }
}

/// Two holes on one bolt or pin may be a little off one line. On thin sheets that is a large angle
/// between their middles, but the bolt stays square to the sheets and carries the same.
#[test]
fn holes_a_little_off_one_line() {
    if !gmsh() {
        return;
    }
    for (t, turned) in [(2.0, false), (0.5, false), (0.5, true), (0.1, false)] {
        let run_with = |off: f64, pinned: bool, force: f64| {
            let m = Model::new();
            let around = match turned {
                true => "\nRotate { {1,0,0}, {0,0,0}, 0.7 } { Surface{:}; }",
                false => "",
            };
            // The same turn for places.
            let at = |[x, y, z]: Point| match turned {
                true => {
                    let (s, c) = 0.7_f64.sin_cos();
                    [x, c * y - s * z, s * y + c * z]
                }
                false => [x, y, z],
            };
            let a = strip(1, [-80.0, -20.0, 0.0], [100.0, 40.0], &[[0.0; 2]]) + around;
            let b = strip(1, [-20.0, -20.0, t], [100.0, 40.0], &[[off, 0.0]]) + around;
            let (a, b) = (m.surface("A", &a, t), m.surface("B", &b, t));
            let kind = if force > 0.0 {
                JointKind::Sliding
            } else {
                JointKind::NotJoined
            };
            all_joints(&m, kind);
            let (head, nut) = (
                ring(&m, b, at([off, 0.0, t]), 4.5),
                ring(&m, a, [0.0; 3], 4.5),
            );
            connect(
                &m,
                match pinned {
                    true => {
                        let pin = pin(vec![head, nut], steel(&m));
                        ConnectorKind::Pin(Pin {
                            hold_turning: true,
                            ..pin
                        })
                    }
                    false => bolt(steel(&m), head, nut, force),
                },
            );
            m.fix(m.edges(a, |x| x[0] < -79.9), FixtureKind::Fixed);
            let up = 10.0 * t.powi(3);
            if force == 0.0 {
                m.force(m.edges(b, |x| x[0] > 79.9), at([10.0 * up, 0.0, up]));
            }
            m.size(5.0);
            // (Foils move far more than they stretch: the limits of the program, not round-off.)
            let r = m.try_run().unwrap();
            solved(&r);
            if t >= 0.5 {
                balanced(&r);
            }
            r
        };
        // Tightening alone gives the typed force. (In foils without a load the balance of forces is only
        // good to 3e-6, holes on one line or not.)
        for off in [0.0, 0.002, 0.008].into_iter().filter(|_| t == 2.0) {
            let r = run_with(off, false, 500.0);
            let pull = assembly(&r).connectors[0].pull.unwrap();
            near(
                &format!("t {t}, {off} off, tightened: pull"),
                pull,
                500.0,
                1e-4,
            );
        }
        for pinned in [false, true] {
            let straight = run_with(0.0, pinned, 0.0);
            for off in [0.002, 0.008] {
                let r = run_with(off, pinned, 0.0);
                let [c, s] = [&r, &straight].map(|r| &assembly(r).connectors[0]);
                let what = format!("t {t}, {off} off, pin {pinned}");
                if !pinned {
                    let (got, want) = (c.pull.unwrap(), s.pull.unwrap());
                    near(&format!("{what}: pull"), got, want, 0.5);
                }
                let (got, want) = (c.bending().unwrap(), s.bending().unwrap());
                near(&format!("{what}: bending"), got, want, 0.5);
                let [c, s] = [&r, &straight]
                    .map(|r| r.displacement.iter().map(|u| norm(*u)).fold(0.0, f64::max));
                near(&format!("{what}: movement"), c, s, 0.5);
            }
        }
    }
}

#[test]
fn what_is_refused() {
    if !gmsh() {
        return;
    }
    let refused_edit = |m: &Model, kind: ConnectorKind| -> String {
        let add = Command::AddConnector {
            study: m.study,
            name: "C".into(),
            kind,
        };
        let out = m.s.borrow_mut().apply(add);
        out.unwrap_err().to_string()
    };
    // A bolt that closes a gap which nothing keeps open.
    let (m, a, b) = lap(1000.0);
    all_joints(&m, JointKind::NotJoined);
    m.fix(m.edges(a, |x| x[0] < -79.9), FixtureKind::Fixed);
    m.force(m.edges(b, |x| x[0] > 79.9), [1.0, 0.0, 0.0]);
    let e = m.refused();
    assert!(e.contains("nothing resists its tightening"), "{e}");
    // A tube has no wall for a thread, and no flat sheet at its end.
    let m = Model::new();
    let low = strip(1, [-30.0, -30.0, 0.0], [60.0, 60.0], &[[0.0; 2]]);
    let low = m.surface("Low", &low, 2.0);
    let tube = "Circle(1) = {0,0,5, 4.5};\nExtrude {0,0,20} { Curve{1}; }";
    let tube = m.surface("Tube", tube, 1.0);
    let head = ring(&m, low, [0.0; 3], 4.5);
    let round = m.faces(tube, |f| f.kind == FaceKind::Cylinder);
    let mut kind = bolt(steel(&m), head.clone(), head.clone(), 0.0);
    if let ConnectorKind::Bolt(b) = &mut kind {
        b.end = BoltEnd::Thread {
            hole: round.clone(),
        };
        b.tightening = Tightening::None;
    }
    let e = refused_edit(&m, kind);
    assert!(e.contains("has no wall for a thread"), "{e}");
    let e = refused_edit(
        &m,
        ConnectorKind::Pin(pin(vec![head.clone(), round], steel(&m))),
    );
    assert!(e.contains("Pick the round edge"), "{e}");
    let e = refused_edit(&m, bolt(steel(&m), head.clone(), head.clone(), 0.0));
    assert!(e.contains("at the same place"), "{e}");
    let end = ring(&m, tube, [0.0, 0.0, 5.0], 4.5);
    connect(&m, ConnectorKind::Pin(pin(vec![head, end], steel(&m))));
    m.fix(m.edges(low, |x| x[0] < -29.9), FixtureKind::Fixed);
    m.force(m.edges(tube, |x| x[2] > 24.9), [1.0, 0.0, 0.0]);
    let e = m.refused();
    assert!(e.contains("is not flat round the picked edge"), "{e}");
    // The outside of a disc, and a hole between two thicknesses.
    let hole_and = |script: &str, change: &dyn Fn(&Model, PartId)| {
        let m = Model::new();
        let low = strip(1, [-30.0, -30.0, 0.0], [60.0, 60.0], &[[0.0; 2]]);
        let low = m.surface("Low", &low, 2.0);
        let up = m.surface("Up", script, 2.0);
        change(&m, up);
        let holes = vec![
            ring(&m, low, [0.0; 3], 4.5),
            ring(&m, up, [0.0, 0.0, 5.0], 4.5),
        ];
        connect(&m, ConnectorKind::Pin(pin(holes, steel(&m))));
        m.fix(m.edges(low, |x| x[0] < -29.9), FixtureKind::Fixed);
        m.force(m.faces(up, |_| true), [1.0, 0.0, 0.0]);
        m.refused()
    };
    let e = hole_and("Disk(1) = {0,0,5, 4.5};", &|_, _| {});
    assert!(e.contains("is the outside of a sheet"), "{e}");
    let two = strip(1, [-30.0, -30.0, 5.0], [60.0, 60.0], &[[0.0; 2]])
        + "Point(90) = {0,-40,5}; Point(91) = {0,40,5}; Line(90) = {90,91};
BooleanFragments{ Surface{1}; Delete; }{ Curve{90}; Delete; }
Recursive Delete { Curve{:}; Point{:}; }";
    let e = hole_and(&two, &|m, up| {
        let thick = m.face_ids(up, |f| f.centroid.x > 0.0);
        m.sheet(up, |f| {
            if thick.contains(&f.face) {
                f.typed = Some(3.0);
            }
        });
    });
    assert!(e.contains("different thicknesses"), "{e}");
}

/// Sheets of 0.1 mm, 200 times as wide as thick: they move far more than they stretch, and the
/// checks of the solution must still hold.
#[test]
fn thin_foils_on_a_bolt() {
    if !gmsh() {
        return;
    }
    for t in [0.5, 0.1] {
        let m = Model::new();
        let sheet = |x: f64, z: f64| strip(1, [x, -20.0, z], [100.0, 40.0], &[[0.0; 2]]);
        let a = m.surface("A", &sheet(-80.0, 0.0), t);
        let b = m.surface("B", &sheet(-20.0, t), t);
        all_joints(&m, JointKind::NotJoined);
        let (head, nut) = (ring(&m, b, [0.0, 0.0, t], 4.5), ring(&m, a, [0.0; 3], 4.5));
        connect(&m, bolt(steel(&m), head, nut, 0.0));
        m.fix(m.edges(a, |x| x[0] < -79.9), FixtureKind::Fixed);
        m.force(m.edges(b, |x| x[0] > 79.9), [0.0, 0.0, 0.01]);
        m.size(5.0);
        let r = m.try_run().unwrap();
        solved(&r);
        let c = &assembly(&r).connectors[0];
        within("pull", c.pull.unwrap(), 0.01, 0.01, 1e-3);
        within("bending", c.bending().unwrap(), 0.8, 0.8, 0.1);
    }
}

/// The same for plates calculated as solids: the bolt is on the line between the middles of its two edges, and
/// the faces under its head and its nut are measured from their own edges.
#[test]
fn solid_plates_with_holes_a_little_off_one_line() {
    if !gmsh() {
        return;
    }
    for t in [2.0, 0.5] {
        let run_with = |off: f64| {
            let m = Model::new();
            let plate = |x: f64, z: f64, hole: f64| {
                format!(
                    "Box(1) = {{{x},-20,{z}, 100,40,{t}}};\nCylinder(2) = {{{hole},0,{z}, 0,0,{t}, 4.5}};
BooleanDifference{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}"
                )
            };
            let a = m.solid("A", &plate(-80.0, 0.0, 0.0));
            let b = m.solid("B", &plate(-20.0, t, off));
            all_joints(&m, JointKind::NotJoined);
            let head = ring(&m, b, [off, 0.0, 2.0 * t], 4.5);
            let nut = ring(&m, a, [0.0; 3], 4.5);
            connect(&m, bolt(steel(&m), head, nut, 0.0));
            m.fix(m.faces(a, |f| f.centroid.x < -79.9), FixtureKind::Fixed);
            m.force(m.faces(b, |f| f.centroid.x > 79.9), [0.0, 0.0, 0.01]);
            m.size(8.0);
            let r = run_apart(&m);
            let c = &assembly(&r).connectors[0];
            let top = r.displacement.iter().map(|u| u[2]).fold(0.0, f64::max);
            [c.pull.unwrap(), c.bending().unwrap(), top]
        };
        let want = run_with(0.0);
        for off in [0.002, 0.008] {
            let got = run_with(off);
            println!("@@ solid plates {t}, off {off}: {got:?}, in line {want:?}");
            near("pull", got[0], want[0], 0.01);
            near("bending", got[1], want[1], 0.01);
            // The mesh is another one too.
            near("movement", got[2], want[2], 2.0);
        }
    }
}

/// A full hole whose wall is in pieces, with one of them picked for the pin: the note says that a part is
/// not picked, and not that the hole has an opening.
#[test]
fn a_part_of_the_wall_of_a_full_hole() {
    if !gmsh() {
        return;
    }
    for solid in [true, false] {
        let m = Model::new();
        // The wall is three arcs of 120°.
        let mut s = String::from("Point(10) = {0,0,0};\n");
        for (i, [x, y]) in [[-20, -20], [20, -20], [20, 20], [-20, 20]]
            .iter()
            .enumerate()
        {
            s += &format!("Point({}) = {{{x},{y},0}};\n", i + 1);
            s += &format!(
                "Point({}) = {{4.5*Cos({i}*2*Pi/3),4.5*Sin({i}*2*Pi/3),0}};\n",
                i + 11
            );
        }
        s += "Line(1) = {1,2}; Line(2) = {2,3}; Line(3) = {3,4}; Line(4) = {4,1};
Circle(5) = {11,10,12}; Circle(6) = {12,10,13}; Circle(7) = {13,10,11};
Curve Loop(1) = {1:4}; Curve Loop(2) = {5:7}; Plane Surface(1) = {1,2};
Recursive Delete { Point{10}; Point{14}; }\n";
        if solid {
            s += "Extrude {0,0,3} { Surface{1}; }";
        }
        let part = match solid {
            true => m.solid("Plate", &s),
            false => m.surface("Plate", &s, 3.0),
        };
        let wall = match solid {
            true => m.faces(part, |f| f.kind == FaceKind::Cylinder && f.centroid.y > 1.0),
            false => m.edges(part, |x| {
                x[1] > -1e-6 && (x[0].hypot(x[1]) - 4.5).abs() < 1e-6
            }),
        };
        let count = match &wall {
            Target::Faces { faces, .. } => faces.len(),
            Target::PartEdges { edges, .. } => edges.len(),
            _ => 0,
        };
        assert_eq!(count, 1, "solid {solid}");
        let other = m.solid(
            "Arm",
            "Box(1) = {-20,-20,5, 40,40,3};\nCylinder(2) = {0,0,5, 0,0,3, 4.5};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
        );
        let bore = m.faces(other, |f| f.kind == FaceKind::Cylinder);
        let kind = Pin {
            hold_turning: true,
            ..pin(vec![wall, bore], steel(&m))
        };
        connect(&m, ConnectorKind::Pin(kind));
        let side = |p: PartId, solid: bool| match solid {
            true => m.faces(p, |f| f.centroid.x < -19.9),
            false => m.edges(p, |x| x[0] < -19.9),
        };
        m.fix(side(part, solid), FixtureKind::Fixed);
        m.force(side(other, true), [0.0, 100.0, 0.0]);
        m.size(5.0);
        let r = run_apart(&m);
        let notes = &assembly(&r).notes;
        let told = |what: &str| notes.iter().filter(|n| n.contains(what)).count();
        assert_eq!(
            told("only 33 % of the wall of hole 1 is picked"),
            1,
            "{notes:?}"
        );
        assert_eq!(told("opening"), 0, "{notes:?}");
    }
}
