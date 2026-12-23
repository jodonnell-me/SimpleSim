//! Solids, shells and frames side by side in one study.

use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Which {
    Solid,
    Shell,
    Frame,
}

/// A block, a plate and an arm, far apart, each with its own fixture and load.
pub(super) fn study(with: &[Which]) -> Model {
    let m = Model::new();
    // In another order than that of the nodes.
    if with.contains(&Which::Shell) {
        let p = m.surface("Plate", "Rectangle(1) = {200,0,0, 100,60, 0};", 3.0);
        m.fix(
            m.edges(p, |x| (x[0] - 200.0).abs() < 1e-6),
            FixtureKind::Fixed,
        );
        m.pressure(m.faces(p, |_| true), 0.02);
        m.size(10.0);
    }
    if with.contains(&Which::Solid) {
        let p = m.solid("Block", "Box(1) = {0,0,0, 80,20,20};");
        let end = |x: f64| m.faces(p, move |f| (f.centroid.x - x).abs() < 1e-6);
        m.fix(end(0.0), FixtureKind::Fixed);
        m.force(end(80.0), [0.0, 0.0, -400.0]);
        m.size(10.0);
    }
    if with.contains(&Which::Frame) {
        let s = m.section("Bar", SectionShape::RoundBar { diameter: 12.0 });
        let at = [[0.0, 200.0, 0.0], [150.0, 200.0, 0.0], [150.0, 200.0, 90.0]];
        let f = m.frame("Arm", &at, vec![beam(1, 1, 2, s), beam(2, 2, 3, s)]);
        let alu = m.material("Alu", 70_000.0, 0.33);
        m.ok(Command::SetFrameMaterial {
            study: m.study,
            frame: f,
            material: Some(alu),
        });
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[3]), [0.0, 50.0, 0.0]);
    }
    m.load(
        Target::Body,
        LoadKind::Gravity {
            acceleration: Vec3::new(0.0, 0.0, -9806.65),
        },
    );
    m
}

/// Together they give what each gives alone: movements, stress, reactions, and the numbers of each part.
#[test]
fn unjoined_items_give_what_they_give_alone() {
    if !gmsh() {
        return;
    }
    let order = [Which::Solid, Which::Shell, Which::Frame];
    let all = study(&order).run();
    let alone = order.map(|w| study(&[w]).run());
    assert_eq!(
        all.mesh.nodes.len(),
        alone.iter().map(|r| r.mesh.nodes.len()).sum::<usize>()
    );
    let mut n = 0;
    let largest = |r: &RunResults| r.displacement_magnitude().into_iter().fold(0.0, f64::max);
    for r in &alone {
        let (u, s) = (largest(r), r.highest_von_mises());
        let mut worst = [0.0_f64; 3];
        for i in 0..r.mesh.nodes.len() {
            assert_eq!(all.mesh.nodes[n + i], r.mesh.nodes[i]);
            worst[0] = worst[0].max(norm(sub(all.displacement[n + i], r.displacement[i])) / u);
            worst[2] = worst[2].max((all.von_mises[n + i] - r.von_mises[i]).abs() / s);
            for k in 0..6 {
                worst[1] = worst[1].max((all.stress[n + i][k] - r.stress[i][k]).abs() / s);
            }
        }
        println!(
            "largest difference: movement {:.1e}, components of stress {:.1e}, von Mises {:.1e}",
            worst[0], worst[1], worst[2]
        );
        assert!(worst[0] < 1e-9 && worst[2] < 1e-9);
        // The place of the highest stress around a round bar is searched for. Near a maximum the
        // place, and with it each component, is only as exact as the square root of the value.
        assert!(worst[1] < 1e-6);
        n += r.mesh.nodes.len();
    }
    let t = thin(&all);
    // The study has the parts in the order they were added, then the frames.
    let names: Vec<&str> = t.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["Plate", "Block", "Arm"]);
    // Each item's own numbers. (The solid alone has no `thin`.)
    let own = |i: usize, name: &str| {
        let r = alone[i]
            .thin
            .as_ref()
            .map_or(alone[i].highest_von_mises(), |t| {
                t.items[0].highest_stress.unwrap().value
            });
        let x = t.items.iter().find(|x| x.name == name).unwrap();
        near(name, x.highest_stress.unwrap().value, r, 1e-7);
        assert!(x.nodes.contains(&x.largest_displacement.unwrap().node));
    };
    own(0, "Block");
    own(1, "Plate");
    own(2, "Arm");
    near(
        "mass of the block",
        t.items[1].mass,
        7.85e-9 * 80.0 * 400.0,
        1e-6,
    );
    near(
        "mass of the plate",
        t.items[0].mass,
        7.85e-9 * 6000.0 * 3.0,
        1e-6,
    );
    // Reactions, by the name of the fixture in each study.
    for (r, i) in alone.iter().zip([1, 0, 2]) {
        let scale = norm(r.reactions[0].force);
        same3(
            "reaction",
            all.reactions[i].force,
            r.reactions[0].force,
            scale,
        );
        same3(
            "moment",
            all.reactions[i].moment,
            r.reactions[0].moment,
            100.0 * scale,
        );
    }
    // The factor of safety uses each one's own strength, and has a place for every node.
    assert_eq!(all.factor_of_safety().unwrap().len(), all.mesh.nodes.len());
    assert_eq!(all.assembly.as_ref().map(|a| a.parts.len()), Some(2));
    assert!((all.mesh.notes.iter()).any(|x| x.starts_with("Nothing joins 'Plate' and 'Arm' to")));
}

/// Two solids that are bonded, with a frame beside them: the joint works as without the frame.
#[test]
fn bonded_solids_beside_a_frame() {
    if !gmsh() {
        return;
    }
    let run = |frame: bool| {
        let m = Model::new();
        let a = m.solid("A", "Box(1) = {0,0,0, 40,20,20};");
        let b = m.solid("B", "Box(1) = {40,0,0, 40,20,20};");
        let end = |p, x: f64| m.faces(p, move |f| (f.centroid.x - x).abs() < 1e-6);
        m.fix(end(a, 0.0), FixtureKind::Fixed);
        m.force(end(b, 80.0), [0.0, 0.0, -400.0]);
        m.size(8.0);
        if frame {
            let s = m.section("Bar", SectionShape::RoundBar { diameter: 12.0 });
            let f = m.frame(
                "Arm",
                &[[0.0, 99.0, 0.0], [50.0, 99.0, 0.0]],
                vec![beam(1, 1, 2, s)],
            );
            m.fix(points(f, &[1]), FixtureKind::Fixed);
            m.force(points(f, &[2]), [0.0, 50.0, 0.0]);
        }
        m.run()
    };
    let (with, without) = (run(true), run(false));
    let joint = |r: &RunResults| r.assembly.as_ref().unwrap().joints[0].force;
    same3("force of the joint", joint(&with), joint(&without), 400.0);
    for (a, b) in with.displacement.iter().zip(&without.displacement) {
        assert!(norm(sub(*a, *b)) < 1e-9 * norm(*b).max(1e-3));
    }
}

/// Inertia relief and soft springs on a shell and on a frame: a strip and a bar that are pulled apart at both
/// ends, and one that is pushed at one end only, which speeds it up.
#[test]
fn shells_and_frames_without_fixtures() {
    if !gmsh() {
        return;
    }
    let (l, b, t, f) = (200.0, 20.0, 2.0, 100.0);
    for free_parts in [FreeParts::InertiaRelief, FreeParts::SoftSprings] {
        let make = |shell: bool, forces: [f64; 2]| {
            let m = Model::new();
            let settings = SolverSettings { free_parts };
            m.ok(Command::SetSolverSettings {
                study: m.study,
                settings,
            });
            if shell {
                let p = m.surface(
                    "Strip",
                    &format!("Rectangle(1) = {{0,0,0, {l},{b}, 0}};"),
                    t,
                );
                for (x, f) in [(0.0, forces[0]), (l, forces[1])] {
                    if f != 0.0 {
                        m.force(m.edges(p, |y| (y[0] - x).abs() < 1e-6), [f, 0.0, 0.0]);
                    }
                }
                m.size(5.0);
            } else {
                let s = m.section(
                    "Bar",
                    SectionShape::Rectangle {
                        height: b,
                        width: t,
                    },
                );
                let at = [[0.0; 3], [l, 0.0, 0.0]];
                let frame = m.frame("Bar", &at, vec![beam(1, 1, 2, s)]);
                for (p, f) in [(1, forces[0]), (2, forces[1])] {
                    if f != 0.0 {
                        m.force(points(frame, &[p]), [f, 0.0, 0.0]);
                    }
                }
            }
            m.run()
        };
        for shell in [true, false] {
            let r = make(shell, [-f, f]);
            assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
            near("pulled apart", r.highest_von_mises(), f / (b * t), 0.01);
            if free_parts == FreeParts::InertiaRelief {
                // σ falls from F/A at the pulled end to 0 at the other.
                let r = make(shell, [0.0, f]);
                assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
                let middle = nearest(&r, [l / 2.0, b / 2.0, 0.0]);
                let share = r.mesh.nodes[middle][0] / l;
                near("speeded up", r.von_mises[middle], f / (b * t) * share, 0.1);
            }
        }
    }
}
