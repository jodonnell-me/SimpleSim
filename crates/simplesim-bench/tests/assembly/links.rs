//! Rigid links and springs (issue #341). The references are statics (free-body balance)
//! and Hooke's law, written out at each test.

use super::*;

/// Steel without sideways shrinking (ν = 0): stiff faces then do not disturb an even pull,
/// so the pull of a bar stays exactly σ = F / A.
fn plain(m: &mut Model) {
    let id = m.material("Plain", 210_000.0, 0.0);
    m.p.material_cells[0].material = Some(id);
}

/// Two blocks 30 mm apart, 20 long, 10 × 10.
fn apart() -> Model {
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [20.0, 10.0, 10.0]),
        Solid::cuboid([50.0, 0.0, 0.0], [20.0, 10.0, 10.0]),
    ]);
    plain(&mut m);
    m
}

fn link(m: &mut Model) {
    let (a, b) = (m.plane(0, 0, 20.0), m.plane(1, 0, 50.0));
    m.connect(ConnectorKind::RigidLink(RigidLink { a, b }));
}

/// Free-body balance of the second block: the link gives it −F, and about the middle of the
/// link c the moment −(x_F − c) × F; the first block gets the opposite. The two faces move as
/// one stiff piece: the distance between any two of their points stays the same,
/// (u_p − u_q) · (x_p − x_q) = 0 for small movements. And the pull part: u = F (20 + 20)/(E A).
#[test]
fn a_rigid_link_carries_force_and_moment_and_stays_stiff() {
    if !gmsh() {
        return;
    }
    let mut m = apart();
    link(&mut m);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Fixed);
    let f = [500.0, 80.0, -120.0];
    m.force(m.plane(1, 0, 70.0), f);
    for element in [ElementOrder::Linear, ElementOrder::Quadratic] {
        m.mesh(4.0, element);
        let r = m.run();
        let c = &assembly(&r).connectors[0];
        near3(c.ends[0].point, [35.0, 5.0, 5.0], 1e-9, "point of the link");
        let moment = cross([35.0, 0.0, 0.0], f);
        near3(c.ends[0].force, f, 1e-6, "link: force on the first part");
        near3(
            c.ends[0].moment,
            moment,
            1e-4,
            "link: moment on the first part",
        );
        near3(
            c.ends[1].force,
            f.map(|v| -v),
            1e-6,
            "link: force on the second part",
        );
        near3(
            c.ends[1].moment,
            moment.map(|v| -v),
            1e-4,
            "link: moment on the second",
        );
        let at: Vec<usize> = (0..r.mesh.nodes.len())
            .filter(|n| [20.0, 50.0].contains(&r.mesh.nodes[*n][0]))
            .collect();
        let mut stretch = 0.0_f64;
        for p in &at {
            for q in &at {
                let x = sub(r.mesh.nodes[*p], r.mesh.nodes[*q]);
                let u = sub(r.displacement[*p], r.displacement[*q]);
                stretch = stretch.max((0..3).map(|k| x[k] * u[k]).sum::<f64>().abs());
            }
        }
        let top = r.displacement_magnitude().into_iter().fold(0.0, f64::max);
        near(
            stretch / (top * 30.0),
            0.0,
            ROUND_OFF,
            "link: change of shape (share)",
        );
    }
    m.p.load_cells[0].loads.clear();
    m.force(m.plane(1, 0, 70.0), [500.0, 0.0, 0.0]);
    let r = m.run();
    let end = r.displacement.iter().map(|u| u[0]).fold(0.0, f64::max);
    let want = 500.0 * 40.0 / (210_000.0 * 100.0);
    // The fixed end and the link are plane as in an even pull (ν = 0): exact.
    near(
        end,
        want,
        ROUND_OFF * want,
        "link: pull of the two blocks (mm)",
    );
}

/// The faces of the link share edges with rollers: the rollers then also hold the link. An
/// even pull does not need them (ν = 0), a load across does: its reactions still balance.
/// With F across (−z) on the rollers at z = 0, all of it goes to them and to the wall.
#[test]
fn fixtures_may_hold_the_faces_of_a_link() {
    if !gmsh() {
        return;
    }
    let mut m = apart();
    link(&mut m);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Roller);
    for part in 0..2 {
        m.fix(m.plane(part, 1, 0.0), FixtureKind::Roller);
        m.fix(m.plane(part, 2, 0.0), FixtureKind::Roller);
    }
    m.force(m.plane(1, 0, 70.0), [500.0, 0.0, 0.0]);
    let r = m.run();
    let end = r.displacement.iter().map(|u| u[0]).fold(0.0, f64::max);
    let want = 500.0 * 40.0 / (210_000.0 * 100.0);
    near(end, want, ROUND_OFF * want, "held link: pull (mm)");
    let c = &assembly(&r).connectors[0];
    near3(c.ends[0].force, [500.0, 0.0, 0.0], 1e-6, "held link: force");
    m.force(m.plane(1, 0, 70.0), [0.0, 0.0, -300.0]);
    near3(
        m.run().reaction_total,
        [-500.0, 0.0, 300.0],
        1e-6,
        "held link: reactions",
    );
}

/// What cannot work is refused by name.
#[test]
fn links_that_cannot_work_are_refused() {
    if !gmsh() {
        return;
    }
    let mut m = apart();
    link(&mut m);
    m.fix(m.plane(0, 0, 20.0), FixtureKind::Fixed);
    let kind = FixtureKind::Displacement {
        x: Some(0.1),
        y: None,
        z: None,
        system: None,
    };
    m.fix(m.plane(1, 0, 50.0), kind);
    m.force(m.plane(1, 0, 70.0), [500.0, 0.0, 0.0]);
    let e = m.try_run().unwrap_err().to_string();
    assert!(e.contains("keeps its faces stiff, but a fixture"), "{e}");
    let mut m = apart();
    link(&mut m);
    link(&mut m);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Fixed);
    m.force(m.plane(1, 0, 70.0), [500.0, 0.0, 0.0]);
    let e = m.try_run().unwrap_err().to_string();
    assert!(
        e.contains("hold the same points of the parts stiffly"),
        "{e}"
    );
}

fn spring(a: Target, b: Option<Target>, stiffness: f64) -> Spring {
    Spring {
        a,
        b,
        stiffness,
        sideways_stiffness: 0.0,
        turning_stiffness: 0.0,
        start_force: 0.0,
        direction: None,
    }
}

/// Two blocks guided along x with a spring between them: the pull is the load F, and with
/// N = N₀ + k Δ it gets longer by Δ = (F − N₀)/k. The far end moves by that and by the even
/// stretch of the blocks F · 40/(E A): the spring pulls evenly on its faces, so ν = 0 is
/// not needed for the pull, only for the simple stretch.
#[test]
fn a_spring_between_two_parts() {
    if !gmsh() {
        return;
    }
    let mut m = apart();
    let mut s = spring(m.plane(0, 0, 20.0), Some(m.plane(1, 0, 50.0)), 4_000.0);
    s.start_force = 150.0;
    m.connect(ConnectorKind::Spring(s));
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Roller);
    for part in 0..2 {
        m.fix(m.plane(part, 1, 0.0), FixtureKind::Roller);
        m.fix(m.plane(part, 2, 0.0), FixtureKind::Roller);
    }
    m.force(m.plane(1, 0, 70.0), [500.0, 0.0, 0.0]);
    for element in [ElementOrder::Linear, ElementOrder::Quadratic] {
        m.mesh(4.0, element);
        let r = m.run();
        let c = &assembly(&r).connectors[0];
        near(c.pull.unwrap(), 500.0, 1e-6, "spring: pull (N)");
        near(
            c.length_change.unwrap(),
            350.0 / 4_000.0,
            1e-9,
            "spring: longer by (mm)",
        );
        near3(
            c.ends[0].force,
            [500.0, 0.0, 0.0],
            1e-6,
            "spring: force on the first",
        );
        let end = r.displacement.iter().map(|u| u[0]).fold(0.0, f64::max);
        let want = 350.0 / 4_000.0 + 500.0 * 40.0 / (210_000.0 * 100.0);
        near(end, want, 1e-8, "spring: far end (mm)");
    }
}

/// One part held by a spring to the ground alone, with sideways and turning stiffness (no
/// fixture at all). Statics about the middle c of its face: the spring gives the part −F and
/// −(x_F − c) × F. The face moves by F_x/k and F_y/k_s, F_z/k_s on average.
#[test]
fn a_part_on_a_spring_to_the_ground() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[Solid::cuboid([0.0; 3], [20.0, 10.0, 10.0])]);
    let mut s = spring(m.plane(0, 0, 0.0), None, 5_000.0);
    s.direction = Some(Vec3::new(-1.0, 0.0, 0.0));
    s.sideways_stiffness = 2_000.0;
    s.turning_stiffness = 1.0e6;
    m.connect(ConnectorKind::Spring(s));
    let f = [600.0, 100.0, -200.0];
    m.force(m.plane(0, 0, 20.0), f);
    let r = m.run();
    near3(
        r.reaction_total,
        f.map(|v| -v),
        1e-6,
        "spring to the ground: reaction",
    );
    let c = &assembly(&r).connectors[0];
    near3(c.ends[0].force, f.map(|v| -v), 1e-6, "force on the part");
    let moment = cross([20.0, 0.0, 0.0], f).map(|v| -v);
    near3(c.ends[0].moment, moment, 1e-4, "moment on the part");
    assert_eq!(c.ends[1].part, None);
    // The spring points to the ground (−x); the part moves away from it: longer.
    near(c.pull.unwrap(), 600.0, 1e-6, "pull");
    near(c.length_change.unwrap(), 600.0 / 5_000.0, 1e-9, "longer by");
    // An axial spring alone lets the part swing: the run stops and says so.
    if let ConnectorKind::Spring(s) = &mut m.p.studies[0].assembly.connectors[0].kind {
        s.sideways_stiffness = 0.0;
        s.turning_stiffness = 0.0;
    }
    let e = m.try_run().unwrap_err().to_string();
    assert!(
        e.contains("slide in Y, slide in Z") && e.contains("turn about X"),
        "{e}"
    );
}

/// A stiff plate on two springs of 1000 and 3000 N/mm, guided so that it stays level: they
/// share the load as 1 : 3 (Hooke's law with one movement). The plate also bends and shears a
/// little: over the springs' movement about k L³/(48 E I) + k L/(4 κ G A) = 1.3e-6 for
/// L = 40, a section of 10 × 40 and E = 2.1e8 (1000 × steel): tolerance 1e-5.
#[test]
fn springs_share_a_load_by_their_stiffness() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([0.0, 0.0, -30.0], [40.0, 10.0, 40.0]),
        Solid::cuboid([0.0, 0.0, 30.0], [10.0, 10.0, 10.0]),
        Solid::cuboid([30.0, 0.0, 30.0], [10.0, 10.0, 10.0]),
    ]);
    let hard = m.material("Hard", 2.1e8, 0.3);
    m.p.material_cells[0].material = Some(hard);
    for (part, k) in [(1, 1_000.0), (2, 3_000.0)] {
        let b = m.plane(part, 2, 30.0);
        let mut s = spring(m.plane(0, 2, 10.0), Some(b), k);
        s.direction = Some(Vec3::new(0.0, 0.0, 1.0));
        m.connect(ConnectorKind::Spring(s));
        m.fix(m.plane(part, 2, 40.0), FixtureKind::Fixed);
    }
    for (axis, at) in [(0, 0.0), (0, 40.0), (1, 0.0)] {
        m.fix(m.plane(0, axis, at), FixtureKind::Roller);
    }
    m.force(m.plane(0, 2, -30.0), [0.0, 0.0, -800.0]);
    let r = m.run();
    let c = &assembly(&r).connectors;
    near(
        c[0].pull.unwrap() / 200.0,
        1.0,
        1e-5,
        "softer spring's share",
    );
    near(
        c[1].pull.unwrap() / 600.0,
        1.0,
        1e-5,
        "stiffer spring's share",
    );
}

/// Nothing holds two blocks with a spring between them, and the load is in balance: with
/// "soft springs" and with "inertia relief" the spring still carries exactly the pull F
/// (statics of one block). The soft springs are about a millionth as stiff as the parts and
/// take that share when the blocks move apart: tolerance 1e-3 N of 500 N (2e-6).
#[test]
fn free_parts_settings_work_with_a_connector() {
    if !gmsh() {
        return;
    }
    let mut m = apart();
    let mut s = spring(m.plane(0, 0, 20.0), Some(m.plane(1, 0, 50.0)), 4_000.0);
    s.sideways_stiffness = 1_000.0;
    s.turning_stiffness = 1.0e6;
    m.connect(ConnectorKind::Spring(s));
    m.force(m.plane(0, 0, 0.0), [-500.0, 0.0, 0.0]);
    m.force(m.plane(1, 0, 70.0), [500.0, 0.0, 0.0]);
    let e = m.try_run().unwrap_err();
    assert!(matches!(e, RunError::NoFixtures), "{e}");
    for setting in [FreeParts::SoftSprings, FreeParts::InertiaRelief] {
        m.p.studies[0].solver_settings.free_parts = setting;
        let r = m.run();
        let c = &assembly(&r).connectors[0];
        near(
            c.pull.unwrap(),
            500.0,
            1e-3,
            "free parts: pull of the spring",
        );
        near(
            c.length_change.unwrap(),
            0.125,
            1e-6,
            "free parts: longer by",
        );
    }
}
