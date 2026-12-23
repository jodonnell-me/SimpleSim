//! Sliding joints and what holds the parts (issue #340).

use super::*;
use std::f64::consts::PI;

/// Two blocks of different materials pressed together, each with a corner of rollers. The
/// joint lets each widen as it wants, so each has the plain state σ_z = −p and
/// ε_x = ε_y = ν p / E: exact, linear in each part, with a step along the joint. Bonded it
/// would be another problem without a simple answer.
#[test]
fn two_materials_pressed_together_slide_freely() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [20.0, 16.0, 10.0]),
        Solid::cuboid([0.0, 0.0, 10.0], [20.0, 16.0, 8.0]),
    ]);
    let rubbery = m.material("Plastic", 3_000.0, 0.4);
    m.own(1, rubbery);
    m.all_joints(JointKind::Sliding);
    m.fix(m.plane(0, 2, 0.0), FixtureKind::Roller);
    for part in 0..2 {
        m.fix(m.plane(part, 0, 0.0), FixtureKind::Roller);
        m.fix(m.plane(part, 1, 0.0), FixtureKind::Roller);
    }
    let p = 12.0;
    let value = Magnitude::Value(p);
    m.load(m.plane(1, 2, 18.0), LoadKind::Pressure { value });
    let props = [(210_000.0, 0.3), (3_000.0, 0.4)];
    for element in [ElementOrder::Linear, ElementOrder::Quadratic] {
        m.mesh(5.0, element);
        for r in [m.run(), m.run_with(&Separate(vec![4.0, 6.0]))] {
            let (mut off, mut moved) = (0.0_f64, 0.0_f64);
            for (part, (e, nu)) in props.into_iter().enumerate() {
                for n in r.mesh.parts[part].nodes.clone() {
                    for c in 0..6 {
                        let want = if c == 2 { -p } else { 0.0 };
                        off = off.max((r.stress[n][c] - want).abs());
                    }
                    let want = nu * p / e * r.mesh.nodes[n][0];
                    moved = moved.max((r.displacement[n][0] - want).abs());
                }
            }
            near(
                off / p,
                0.0,
                ROUND_OFF,
                "sliding under pressure: stress off by (share)",
            );
            let widest = 0.4 * p / 3_000.0 * 20.0;
            near(
                moved / widest,
                0.0,
                ROUND_OFF,
                "sliding under pressure: widening off by",
            );
            let j = &assembly(&r).joints[0];
            near(
                j.force[2].abs(),
                p * 320.0,
                1e-5,
                "force square to the joint",
            );
            near(
                j.force[0].hypot(j.force[1]),
                0.0,
                1e-7,
                "force along the joint",
            );
            assert!(j.pulls.is_none(), "it only presses");
        }
    }
}

/// A sliding joint that pulls is reported, with where and how much: all of it, 10 MPa.
#[test]
fn a_sliding_joint_that_pulls_says_so() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [20.0, 10.0, 10.0]),
        Solid::cuboid([20.0, 0.0, 0.0], [20.0, 10.0, 10.0]),
    ]);
    m.all_joints(JointKind::Sliding);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Roller);
    for part in 0..2 {
        m.fix(m.plane(part, 1, 0.0), FixtureKind::Roller);
        m.fix(m.plane(part, 2, 0.0), FixtureKind::Roller);
    }
    let value = Magnitude::Value(-10.0);
    m.load(m.plane(1, 0, 40.0), LoadKind::Pressure { value });
    let r = m.run();
    let a = assembly(&r);
    let pull = a.joints[0].pulls.unwrap();
    near(pull.stress, 10.0, 1e-6, "pull");
    near(pull.area, 100.0, 1e-6, "area that pulls");
    assert!(
        a.notes
            .iter()
            .any(|n| n.contains("pulls on 100 % of its area"))
    );
    assert!(
        r.mesh
            .notes
            .iter()
            .any(|n| n.contains("pulls on 100 % of its area"))
    );
}

/// A round bar in a round hole, one end fixed and the other twisted, with a Sliding joint
/// halfway: the block round it takes no torque, so the bar twists like a free one,
/// θ = T L / (G J), J = π r⁴/2 (Saint-Venant; exact for a round bar whose ends are loaded and
/// held as the solution is: the torque is applied as a force per area that grows with the
/// radius, and the fixed end does not warp). Tolerance 0.1 %: the movement is quadratic, so
/// Tet10 has only the error of the round shape, below 1e-4 of the area and so 2e-4 of J,
/// and that of the ties to a facetted neighbour.
#[test]
fn a_bar_turns_in_a_sliding_hole_without_resistance() {
    if !gmsh() {
        return;
    }
    let (radius, l) = (6.0, 40.0);
    let bar = Solid::cylinder([0.0; 3], [0.0, 0.0, l], radius);
    let hole = Solid::cylinder([0.0, 0.0, 14.0], [0.0, 0.0, 12.0], radius);
    let mut m = Model::new(&[
        Solid::cuboid([-15.0, -15.0, 14.0], [30.0, 30.0, 12.0]).cut(hole),
        bar,
    ]);
    m.all_joints(JointKind::Sliding);
    for at in [-15.0, 15.0] {
        m.fix(m.plane(0, 0, at), FixtureKind::Fixed);
    }
    m.fix(m.plane(1, 2, 0.0), FixtureKind::Fixed);
    let torque = 50_000.0;
    let axis = Axis {
        origin: Vec3::new(0.0, 0.0, 0.0),
        direction: Vec3::new(0.0, 0.0, 1.0),
    };
    let value = torque;
    m.load(m.plane(1, 2, l), LoadKind::Torque { value, axis });
    m.mesh(3.0, ElementOrder::Quadratic);
    let g = 210_000.0 / 2.6;
    let turn = torque * l / (g * PI * radius.powi(4) / 2.0);
    for r in [m.run(), m.run_with(&Separate(vec![4.0, 2.5]))] {
        let far = r.displacement_magnitude().into_iter().fold(0.0, f64::max);
        near(
            far / radius / turn,
            1.0,
            1e-3,
            "twist of a bar in a sliding hole",
        );
        let j = &assembly(&r).joints[0];
        near(
            j.moment[2] / torque,
            0.0,
            1e-3,
            "torque that the hole takes (share)",
        );
    }
}

/// Nothing stops the upper block from sliding on the lower one: the run stops and names it.
#[test]
fn a_part_that_can_slide_is_named() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [20.0, 20.0, 10.0]),
        Solid::cuboid([5.0, 5.0, 10.0], [10.0, 10.0, 8.0]),
    ]);
    m.all_joints(JointKind::Sliding);
    m.fix(m.plane(0, 2, 0.0), FixtureKind::Fixed);
    m.force(m.plane(1, 2, 18.0), [0.0, 0.0, -100.0]);
    let name = m.p.parts[1].name.clone();
    let error = m.try_run().unwrap_err().to_string();
    let want = format!("The part '{name}' can slide in X, slide in Y and turn about Z");
    assert!(error.contains(&want), "{error}");
    // Soft springs hold it in place, as for one part.
    m.p.studies[0].solver_settings.free_parts = FreeParts::SoftSprings;
    let r = m.run();
    assert!(r.checks.free_parts.is_some());
}

/// Gravity on two parts of different density: the reaction is the weight of both, and the
/// joint carries that of the upper one.
#[test]
fn every_part_has_its_own_weight() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [20.0, 20.0, 10.0]),
        Solid::cuboid([5.0, 5.0, 10.0], [10.0, 10.0, 8.0]),
    ]);
    let light = m.material("Light", 70_000.0, 0.33);
    m.p.materials.last_mut().unwrap().density = 2.7e-9;
    m.own(1, light);
    m.fix(m.plane(0, 2, 0.0), FixtureKind::Fixed);
    let acceleration = Vec3::new(0.0, 0.0, -9810.0);
    m.load(Target::Body, LoadKind::Gravity { acceleration });
    let r = m.run();
    let (lower, upper) = (4000.0 * 7.85e-9 * 9810.0, 800.0 * 2.7e-9 * 9810.0);
    near(
        r.reaction_total[2],
        lower + upper,
        1e-9,
        "weight of both parts (N)",
    );
    let a = assembly(&r);
    near(
        a.joints[0].force[2].abs(),
        upper,
        1e-9,
        "weight on the joint (N)",
    );
    near(
        a.parts[1].mass,
        800.0 * 2.7e-9,
        1e-15,
        "mass of the upper part (t)",
    );
}
