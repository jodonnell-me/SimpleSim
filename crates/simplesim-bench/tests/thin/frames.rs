//! Frames of beams against statics and beam theory.

use super::*;
use simplesim_core::thin_results::BeamQuantity;

/// Shear modulus.
const G: f64 = E / (2.0 * (1.0 + NU));

/// The place of the largest and the smallest value in one line each.
fn show(b: &BeamResult) {
    for q in BeamQuantity::ALL {
        let r = b.range(q);
        println!(
            "  {}: {:.6e} at {:.1} to {:.6e} at {:.1}",
            q.label(),
            r.smallest,
            r.smallest_at,
            r.largest,
            r.largest_at
        );
    }
}

/// A rectangle 20 wide and 40 high, held at one end; 1000 N down at the other, 800 mm away, and
/// 0.5 N/mm along it. The height is along y, which points up.
#[test]
fn a_cantilever() {
    if !gmsh() {
        return;
    }
    let (l, b, h, p, q) = (800.0, 20.0, 40.0, 1000.0, 0.5);
    let m = Model::new();
    let s = m.section(
        "Bar",
        SectionShape::Rectangle {
            height: h,
            width: b,
        },
    );
    let f = m.frame("Arm", &[[0.0; 3], [l, 0.0, 0.0]], vec![beam(1, 1, 2, s)]);
    let held = m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[2]), [0.0, 0.0, -p]);
    m.force(beams(f, &[1]), [0.0, 0.0, -q * l]);
    let r = m.run();
    let bar = beam_of(&r, 1);
    show(bar);
    // y is up, z = x × y = −Y. V_y(x) = what the part beyond puts on the part before: −P − q(L − x).
    assert_eq!(bar.axes[1], [0.0, 0.0, 1.0]);
    let shear = bar.range(BeamQuantity::ShearY);
    near("shear at the wall", shear.smallest, -(p + q * l), 1e-7);
    near("shear at the tip", shear.largest, -p, 1e-7);
    let moment = p * l + q * l * l / 2.0;
    let bending = bar.range(BeamQuantity::MomentZ);
    // M_z' = −V_y: from −M at the wall up to 0; below zero pulls the side y > 0, the top.
    near("moment at the wall", bending.smallest, -moment, 1e-7);
    assert_eq!(bending.smallest_at, 0.0);
    within("moment at the tip", bending.largest, 0.0, moment, 1e-7);
    // σ = M c / I at the top and bottom.
    let i = b * h.powi(3) / 12.0;
    let stress = &bar.highest_stress;
    near(
        "stress along the beam",
        stress.along.abs(),
        moment * h / 2.0 / i,
        1e-7,
    );
    assert_eq!((stress.at, stress.section[0].abs()), (0.0, h / 2.0));
    near(
        "highest stress",
        r.highest_von_mises(),
        stress.von_mises,
        1e-9,
    );
    near(
        "factor of safety",
        bar.lowest_factor_of_safety.unwrap(),
        355.0 / stress.von_mises,
        1e-9,
    );
    near(
        "the same from the nodes",
        r.lowest_factor_of_safety().unwrap(),
        355.0 / stress.von_mises,
        1e-9,
    );
    // Movement: P L³/3EI + q L⁴/8EI, and the shear part (P + q L/2) L / (κ G A). κ = 5/6 for this
    // slope of the shear stress, a little less with ν in the exact section theory: that part is
    // 0.2 % of the whole.
    let bend = (p * l.powi(3) / 3.0 + q * l.powi(4) / 8.0) / (E * i);
    let shear = (p + q * l / 2.0) * l / (5.0 / 6.0 * G * b * h);
    near(
        "tip",
        r.displacement[node_at(&r, 2)][2],
        -(bend + shear),
        0.02,
    );
    // The turn at the tip about Y: down means about +Y.
    let turn = (p * l * l / 2.0 + q * l.powi(3) / 6.0) / (E * i);
    near("turn", thin(&r).rotation[node_at(&r, 2)][1], turn, 1e-6);
    // The reaction: up, and a moment about −Y that holds the arm up (x × F = l X × −P Z = +P l Y).
    let x = r.reactions.iter().find(|x| x.fixture == held).unwrap();
    same3("force", x.force, [0.0, 0.0, p + q * l], p);
    same3("moment", x.moment, [0.0, -moment, 0.0], moment);
}

/// A beam on two supports that leave its ends free to bend, with an even load: q L²/8 in the
/// middle, and 5 q L⁴/384 E I + q L²/8 κ G A down.
#[test]
fn a_beam_on_two_supports() {
    if !gmsh() {
        return;
    }
    let (l, d, wall, q) = (1200.0, 60.0, 4.0, 2.0);
    let tube = SectionShape::RoundTube { diameter: d, wall };
    let m = Model::new();
    let s = m.section("Tube", tube);
    let f = m.frame("Beam", &[[0.0; 3], [0.0, l, 0.0]], vec![beam(1, 1, 2, s)]);
    m.hold(points(f, &[1]), [true, true, true]);
    m.hold(points(f, &[2]), [true, false, true]);
    m.force(beams(f, &[1]), [0.0, 0.0, -q * l]);
    // It can still turn about itself.
    let why = m.refused();
    assert!(why.contains("The frame 'Beam' can turn about Y"), "{why}");

    // A hinge passes on the twist: with a stiff piece behind it the beam stays put.
    let m = Model::new();
    let s = m.section("Tube", tube);
    let at = [[0.0; 3], [0.0, l, 0.0], [0.0, -50.0, 0.0]];
    let own = Beam {
        hinge_a: true,
        ..beam(1, 1, 2, s)
    };
    let f = m.frame("Beam", &at, vec![own, beam(2, 1, 3, s)]);
    m.fix(points(f, &[1, 3]), FixtureKind::Fixed);
    m.hold(points(f, &[2]), [true, false, true]);
    m.force(beams(f, &[1]), [0.0, 0.0, -q * l]);
    let r = m.run();
    let bar = beam_of(&r, 1);
    show(bar);
    let moment = q * l * l / 8.0;
    // Along +Y: x = Y, y = Z, z = X; below zero would pull the top.
    let bending = bar.range(BeamQuantity::MomentZ);
    near("moment in the middle", bending.largest, moment, 1e-7);
    near("its place", bending.largest_at, l / 2.0, 1e-7);
    within("moment at the hinge", bending.smallest, 0.0, moment, 1e-7);
    let (a, b) = (d / 2.0 - wall, d / 2.0);
    let ring = std::f64::consts::PI * (b.powi(4) - a.powi(4)) / 4.0;
    near(
        "stress",
        bar.highest_stress.von_mises,
        moment * b / ring,
        1e-6,
    );
    // A thin tube has κ near 0.5; the shear part is 1.4 % of the whole.
    let middle = nearest(&r, [0.0, l / 2.0, 0.0]);
    let bend = 5.0 * q * l.powi(4) / (384.0 * E * ring);
    let area = std::f64::consts::PI * (b * b - a * a);
    let shear = q * l * l / (8.0 * 0.53 * G * area);
    near("middle", r.displacement[middle][2], -(bend + shear), 0.1);

    // A rail across that ends at the beam in a hinge does not stop its twist.
    let m = Model::new();
    let s = m.section("Tube", tube);
    let across = Beam {
        hinge_a: true,
        ..beam(2, 1, 3, s)
    };
    let at = [[0.0; 3], [0.0, l, 0.0], [200.0, 0.0, 0.0]];
    let f = m.frame("Beam", &at, vec![beam(1, 1, 2, s), across]);
    m.hold(points(f, &[1]), [true, true, true]);
    m.hold(points(f, &[2]), [true, false, true]);
    m.fix(points(f, &[3]), FixtureKind::Fixed);
    m.force(beams(f, &[1]), [0.0, 0.0, -q * l]);
    let why = m.refused();
    assert!(why.contains("Frame 'Beam' can move freely"), "{why}");
}

/// A truss: three points, two rods up to the top one. Statics: with the rods at 60° from the
/// ground, P on top gives P/(2 sin 60°) push in each, and the tie between the feet pulls with
/// P/(2 tan 60°).
#[test]
fn a_truss_with_hinges() {
    if !gmsh() {
        return;
    }
    let (l, p) = (1000.0, 5000.0);
    let up = l * 0.75_f64.sqrt();
    let m = Model::new();
    let s = m.section("Rod", SectionShape::RoundBar { diameter: 20.0 });
    let f = m.frame(
        "Truss",
        &[[0.0; 3], [l, 0.0, 0.0], [l / 2.0, 0.0, up]],
        vec![rod(1, 1, 3, s), rod(2, 2, 3, s), rod(3, 1, 2, s)],
    );
    let left = m.hold(points(f, &[1]), [true, true, true]);
    let right = m.hold(points(f, &[2]), [false, true, true]);
    m.hold(points(f, &[3]), [false, true, false]);
    m.force(points(f, &[3]), [0.0, 0.0, -p]);
    let r = m.run();
    let push = -p / (2.0 * 0.75_f64.sqrt());
    for (id, want) in [(1, push), (2, push), (3, p / (2.0 * 3.0_f64.sqrt()))] {
        let pull = beam_of(&r, id).range(BeamQuantity::Pull);
        near(&format!("rod {id}"), pull.smallest, want, 1e-6);
        near(&format!("rod {id}"), pull.largest, want, 1e-6);
        let area = std::f64::consts::PI * 100.0;
        near(
            "stress",
            beam_of(&r, id).highest_stress.von_mises,
            (want / area).abs(),
            1e-6,
        );
        for q in &BeamQuantity::ALL[1..] {
            let x = beam_of(&r, id).range(*q);
            assert!(x.largest.max(-x.smallest) < 1e-6 * p * l, "{q:?}: {x:?}");
        }
    }
    for id in [left, right] {
        let x = r.reactions.iter().find(|x| x.fixture == id).unwrap();
        near("reaction", x.force[2], p / 2.0, 1e-6);
    }
    // Movement by energy: Σ N² L / (E A P).
    let area = std::f64::consts::PI * 100.0;
    let sum = 2.0 * push * push * l + (p / (2.0 * 3.0_f64.sqrt())).powi(2) * l;
    near(
        "top",
        r.displacement[node_at(&r, 3)][2],
        -sum / (E * area * p),
        1e-5,
    );

    // A square of four rods folds, whatever holds two of its corners.
    let m = Model::new();
    let s = m.section("Rod", SectionShape::RoundBar { diameter: 20.0 });
    let corners = [[0.0; 3], [l, 0.0, 0.0], [l, 0.0, l], [0.0, 0.0, l]];
    let square = vec![
        rod(1, 1, 2, s),
        rod(2, 2, 3, s),
        rod(3, 3, 4, s),
        rod(4, 4, 1, s),
    ];
    let f = m.frame("Square", &corners, square);
    m.fix(points(f, &[1, 2]), FixtureKind::Fixed);
    m.hold(points(f, &[3, 4]), [false, true, false]);
    // The load does not even push it over.
    m.force(points(f, &[3, 4]), [0.0, 0.0, -p]);
    let why = m.refused();
    assert!(
        why.contains("Frame 'Square' can move freely at points 3 and 4"),
        "{why}"
    );
    // With a diagonal it stands.
    m.ok(Command::AddBeams {
        frame: f,
        points: vec![],
        beams: vec![rod(5, 1, 3, s)],
    });
    let r = m.run();
    near(
        "post",
        beam_of(&r, 2).range(BeamQuantity::Pull).largest,
        -p / 2.0,
        1e-3,
    );
}

/// A portal: two posts 3000 mm high, fixed at the foot, and a beam of 4000 between them, all of one
/// section; 1000 N sideways at the top and 2 N/mm along the beam. The reference is the
/// slope-deflection method for beams that only bend: with bars this slender, shear and stretch
/// are below 0.1 % (12 E I/(κ G A h²) = 0.04 %).
#[test]
fn a_portal_frame() {
    if !gmsh() {
        return;
    }
    let (h, l, d, p, q) = (3000.0, 4000.0, 40.0, 1000.0, 2.0);
    let m = Model::new();
    let s = m.section("Bar", SectionShape::RoundBar { diameter: d });
    let at = [[0.0; 3], [0.0, 0.0, h], [l, 0.0, h], [l, 0.0, 0.0]];
    let f = m.frame(
        "Portal",
        &at,
        vec![beam(1, 1, 2, s), beam(2, 2, 3, s), beam(3, 3, 4, s)],
    );
    let feet = m.fix(points(f, &[1, 4]), FixtureKind::Fixed);
    m.force(points(f, &[2]), [p, 0.0, 0.0]);
    m.force(beams(f, &[2]), [0.0, 0.0, -q * l]);
    let r = m.run();
    let ei = E * std::f64::consts::PI * d.powi(4) / 64.0;
    let (kp, kb, w) = (ei / h, ei / l, q * l * l / 12.0);
    // Turns a and b clockwise, ψ = u/h. Clockwise moments on the ends of each member:
    //   post top 2 kp (2a − 3ψ), foot 2 kp (a − 3ψ), beam left 2 kb (2a + b) − w, right 2 kb (2b + a) + w.
    // Corners: 4 (kp + kb) a + 2 kb b − 6 kp ψ = w ;  2 kb a + 4 (kp + kb) b − 6 kp ψ = −w.
    // Posts:   Σ (top + foot) + P h = 0 → 6 kp (a + b) − 24 kp ψ = −P h.
    // The sum and difference of the first two: (4 kp + 6 kb)(a + b) = 12 kp ψ, (4 kp + 2 kb)(a − b) = 2 w.
    let ratio = 12.0 * kp / (4.0 * kp + 6.0 * kb); // (a + b)/ψ
    let psi = p * h / (kp * (24.0 - 6.0 * ratio));
    let (sum, diff) = (ratio * psi, w / (2.0 * kp + kb));
    let (a, b) = ((sum + diff) / 2.0, (sum - diff) / 2.0);
    near("sway", r.displacement[node_at(&r, 2)][0], psi * h, 0.3);
    let foot = |turn: f64| 2.0 * kp * (turn - 3.0 * psi);
    let range = |id: u32| beam_of(&r, id).range(BeamQuantity::MomentY);
    let largest = |id: u32| {
        let (y, z) = (range(id), beam_of(&r, id).range(BeamQuantity::MomentZ));
        y.largest
            .abs()
            .max(y.smallest.abs())
            .max(z.largest.abs())
            .max(z.smallest.abs())
    };
    // The largest moment of each post is at its foot or top.
    let top = |turn: f64| 2.0 * kp * (2.0 * turn - 3.0 * psi);
    near(
        "left post",
        largest(1),
        foot(a).abs().max(top(a).abs()),
        0.3,
    );
    near(
        "right post",
        largest(3),
        foot(b).abs().max(top(b).abs()),
        0.3,
    );
    let corner = 2.0 * kb * (2.0 * b + a) + w;
    near("beam at the right corner", largest(2), corner, 0.3);
    let x = r.reactions.iter().find(|x| x.fixture == feet).unwrap();
    same3("reaction", x.force, [-p, 0.0, q * l], q * l);
    // About the origin: P at height h about +Y, and q l at l/2: x × F = (l/2) X × −q l Z = +Y.
    let about = -(p * h + q * l * l / 2.0);
    same3("moment", x.moment, [0.0, about, 0.0], about);
}

/// A space frame of a channel: an arm along X from a wall, stiffly joined to one along Y, with a load
/// down at its end. The forces inside follow from statics alone, about the centre of the area.
#[test]
fn a_space_frame_of_channels() {
    if !gmsh() {
        return;
    }
    let (a, b, p) = (700.0, 400.0, 500.0);
    let m = Model::new();
    let shape = SectionShape::Channel {
        height: 100.0,
        width: 50.0,
        web: 6.0,
        flange: 8.5,
    };
    let s = m.section("C100", shape);
    let at = [[0.0; 3], [a, 0.0, 0.0], [a, b, 0.0]];
    let f = m.frame("Arm", &at, vec![beam(1, 1, 2, s), beam(2, 2, 3, s)]);
    let wall = m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[3]), [0.0, 0.0, -p]);
    let r = m.run();
    let (one, two) = (beam_of(&r, 1), beam_of(&r, 2));
    show(one);
    // Along X: y = Z, z = −Y. The part beyond a cut at x puts on it the force −P Z and the moment
    // (r_end − r_cut) × (−P Z) = (a − x, b, 0) × (0, 0, −P) = (−P b, P (a − x), 0): the torque −P b
    // about X, and M_z = −(P (a − x)) as z = −Y.
    let torque = one.range(BeamQuantity::Torque);
    near("torque", torque.smallest, -p * b, 1e-6);
    near("torque", torque.largest, -p * b, 1e-6);
    near(
        "bending of the first",
        one.range(BeamQuantity::MomentZ).smallest,
        -p * a,
        1e-6,
    );
    // Along Y: y = Z, z = X. The moment is (0, b − y, 0) × (0, 0, −P) = (−P (b − y), 0, 0) = M_z X.
    near(
        "bending of the second",
        two.range(BeamQuantity::MomentZ).smallest,
        -p * b,
        1e-6,
    );
    let still = two.range(BeamQuantity::Torque);
    assert!(still.largest.max(-still.smallest) < 1e-6 * p * b);
    let x = r.reactions.iter().find(|x| x.fixture == wall).unwrap();
    same3("reaction", x.force, [0.0, 0.0, p], p);
    // −(r × F) = −(a, b, 0) × (0, 0, −P) = (P b, −P a, 0).
    same3("moment", x.moment, [p * b, -p * a, 0.0], p * a);
    // I_z of the channel by hand: 50 × 100³/12 − 44 × 83³/12.
    let i = 50.0 * 1e6 / 12.0 - 44.0 * 83.0_f64.powi(3) / 12.0;
    // The picture of the section at the corner has the bending stress P b 50/I at its top and
    // bottom, the same as at the highest place when only that counted.
    let start = &two.stations[0];
    let points = &frame_of(&r).sections[two.section].loops[0];
    let along = points
        .iter()
        .map(|x| x.stress(&start.forces).0.abs())
        .fold(0.0, f64::max);
    near("stress along the second arm", along, p * b * 50.0 / i, 1e-6);
    let picture = frame_of(&r).picture(two, start);
    let highest = picture[0].iter().copied().fold(0.0, f64::max);
    near(
        "the picture has the highest stress",
        highest,
        start.von_mises,
        1.0,
    );
    // The first is twisted: far more than bending.
    println!("first arm: {:?}", one.highest_stress);
    assert!(one.highest_stress.in_corner && one.highest_stress.von_mises > p * a * 50.0 / i);
    near(
        "rounding",
        frame_of(&r).sections[0].corner_rounding.unwrap(),
        6.0,
        1e-9,
    );
}

/// Long lines of beams and very slender bars are not taken for mechanisms, and a frame without a
/// hinge is never told that its hinges let it fold (found in the review of #365). The solution is
/// refined, so that the check of the solver holds: 1e-6 of the loads.
#[test]
fn very_slender_frames_are_solved() {
    let line = |n: u32, hinge: Option<u32>| {
        let m = Model::new();
        let s = m.section("Bar", SectionShape::RoundBar { diameter: 30.0 });
        let at: Vec<Point> = (0..=n).map(|i| [100.0 * f64::from(i), 0.0, 0.0]).collect();
        let beams = (1..=n).map(|i| Beam {
            hinge_b: hinge == Some(i),
            ..beam(i, i, i + 1, s)
        });
        let f = m.frame("Line", &at, beams.collect());
        m.fix(points(f, &[1, n + 1]), FixtureKind::Fixed);
        m.force(points(f, &[n / 2 + 1]), [0.0, 0.0, -1.0]);
        let r = m.try_run().unwrap();
        solved(&r);
        r
    };
    let r = line(1200, None);
    let (l, i) = (
        120_000.0_f64,
        std::f64::consts::PI * 30.0_f64.powi(4) / 64.0,
    );
    // Fixed at both ends, F in the middle: F L³/(192 E I).
    let middle = r.displacement[nearest(&r, [60_000.0, 0.0, 0.0])][2];
    near("1200 beams", middle, -l.powi(3) / (192.0 * E * i), 0.01);
    line(600, Some(300));
    let m = Model::new();
    let s = m.section("Wire", SectionShape::RoundBar { diameter: 1.0 });
    let f = m.frame("Wire", &[[0.0; 3], [6e5, 0.0, 8e5]], vec![beam(1, 1, 2, s)]);
    m.fix(points(f, &[1, 2]), FixtureKind::Fixed);
    // Along itself: across, its own weight would move it by far more than its length.
    m.force(
        Target::Beams {
            frame: f,
            beams: vec![BeamId(1)],
        },
        [0.6, 0.0, 0.8],
    );
    let r = m.try_run().unwrap();
    solved(&r);
}
