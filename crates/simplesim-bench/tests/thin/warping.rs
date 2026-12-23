//! The warnings about stress that is higher than shown, and inside corners (owner decisions
//! 2026-12-23).

use super::*;
use simplesim_core::thin_results::{BeamQuantity, StressCause, StressWarning};

const CHANNEL: SectionShape = SectionShape::Channel {
    height: 100.0,
    width: 50.0,
    web: 6.0,
    flange: 8.5,
};

fn warnings(r: &RunResults) -> &[StressWarning] {
    &thin(r).warnings
}

fn held_at(w: &StressWarning) -> Vec<u32> {
    let StressCause::HeldWarping { at } = &w.cause;
    at.iter().map(|p| p.0).collect()
}

/// The example of the owner's question: a channel of 700 mm, held at one end, with 500 N down at the
/// other. Bending gives 8.5 MPa at the wall; the load goes through the centre of the area and not
/// through the shear centre, so it twists the channel, and held warping adds about 11.5 MPa (worked
/// out in the notes of `section_values` of the solver).
#[test]
fn a_channel_held_at_one_end() {
    let run = |shape: SectionShape, cut: &[f64]| {
        let m = Model::new();
        let s = m.section("Section", shape);
        let at: Vec<Point> = cut.iter().map(|x| [*x, 0.0, 0.0]).collect();
        let n = at.len() as u32;
        let f = m.frame("Arm", &at, (1..n).map(|i| beam(i, i, i + 1, s)).collect());
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[n]), [0.0, 0.0, -500.0]);
        m.run()
    };
    let r = run(CHANNEL, &[0.0, 700.0]);
    let [w] = warnings(&r) else {
        panic!("{:?}", warnings(&r));
    };
    println!("{}\n{w:?}", w.text);
    near("held warping", w.extra, 11.5, 1.0);
    assert_eq!((held_at(w), &w.beams), (vec![1], &vec![BeamId(1)]));
    assert!(w.in_simple_mode() && w.missing_share() > 0.1);
    assert!(
        w.text
            .starts_with("Beam 1 of frame 'Arm' is twisted, and at point 1"),
        "{}",
        w.text
    );
    assert!(w.text.contains("about 11.5 MPa more"), "{}", w.text);
    assert!(r.mesh.notes.contains(&w.text));
    // Bending: 500 × 700 × 50/I.
    let i = 50.0 * 1e6 / 12.0 - 44.0 * 83.0_f64.powi(3) / 12.0;
    let one = beam_of(&r, 1);
    let picture = &frame_of(&r).sections[0].loops[0];
    let bend = (picture.iter())
        .map(|p| p.stress(&one.stations[0].forces).0)
        .fold(0.0, f64::max);
    near("bending", bend, 500.0 * 700.0 * 50.0 / i, 1e-6);
    // Drawn as three beams in a line it is the same member.
    let three = run(CHANNEL, &[0.0, 100.0, 450.0, 700.0]);
    let [v] = warnings(&three) else {
        panic!("{:?}", warnings(&three));
    };
    near("the same in three pieces", v.extra, w.extra, 1e-6);
    assert_eq!((held_at(v), v.beams.len()), (vec![1], 3));
    // A round tube does not warp, and the load does not twist an I section.
    let i_section = SectionShape::ISection {
        height: 100.0,
        width: 50.0,
        web: 6.0,
        flange: 8.5,
    };
    let tube = SectionShape::RoundTube {
        diameter: 60.0,
        wall: 3.0,
    };
    for shape in [tube, i_section] {
        assert!(warnings(&run(shape, &[0.0, 700.0])).is_empty(), "{shape:?}");
    }
}

/// The torque comes in at the middle of a member whose ends are hinges, which let it warp: only the
/// place where the torque changes holds the warping, each side against the other.
#[test]
fn a_torque_in_the_middle_of_a_member() {
    let m = Model::new();
    let s = m.section("Section", CHANNEL);
    let at = [[0.0; 3], [600.0, 0.0, 0.0], [1200.0, 0.0, 0.0]];
    let ends = [
        Beam {
            hinge_a: true,
            ..beam(1, 1, 2, s)
        },
        Beam {
            hinge_b: true,
            ..beam(2, 2, 3, s)
        },
    ];
    let f = m.frame("Arm", &at, ends.to_vec());
    m.fix(points(f, &[1, 3]), FixtureKind::Fixed);
    m.load(
        points(f, &[2]),
        torque(100_000.0, [0.0; 3], [1.0, 0.0, 0.0]),
    );
    let r = m.run();
    near(
        "half on each side",
        beam_of(&r, 1).range(BeamQuantity::Torque).largest,
        50_000.0,
        1e-6,
    );
    let [w] = warnings(&r) else {
        panic!("{:?}", warnings(&r));
    };
    println!("{}", w.text);
    assert_eq!(held_at(w), [2]);
    // The estimate grows with the torque and hardly with the length: 50 000 N·mm against that of the
    // cantilever, whose load of 500 N is e from the shear centre. Checked there; here its share.
    assert!(w.extra > 0.0 && w.with_it > w.shown);
    // With the same torque at a free end and a hinge at the other nothing holds the warping.
    let m = Model::new();
    let s = m.section("Section", CHANNEL);
    let one = Beam {
        hinge_a: true,
        ..beam(1, 1, 2, s)
    };
    let f = m.frame("Arm", &at[..2], vec![one]);
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.hold(points(f, &[2]), [false, true, true]);
    m.load(points(f, &[2]), torque(50_000.0, [0.0; 3], [1.0, 0.0, 0.0]));
    assert!(warnings(&m.run()).is_empty());
}

/// An angle that is only twisted: the highest stress is in its inside corner, and 1.6 times what the
/// sharp section gives beside the corner; the note names the rounding. Bending has no such peak.
#[test]
fn an_inside_corner_counts_under_twist() {
    let run = |turn: Point| {
        let m = Model::new();
        let shape = SectionShape::Angle {
            height: 60.0,
            width: 40.0,
            thickness: 5.0,
        };
        let s = m.section("L60", shape);
        let f = m.frame(
            "Arm",
            &[[0.0; 3], [500.0, 0.0, 0.0]],
            vec![beam(1, 1, 2, s)],
        );
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.load(points(f, &[2]), torque(20_000.0, [0.0; 3], turn));
        m.run()
    };
    let r = run([1.0, 0.0, 0.0]);
    let s = beam_of(&r, 1).highest_stress;
    assert!(s.in_corner && s.along.abs() < 1e-9);
    // T t/J with J = Σ b t³/3 for thin walls, times 1.05 at the corner of the sharp section (measured
    // in the notes of `section_values`; J is 2 to 4 % lower than that) and 1.6 for the rounding.
    let thin_wall = 20_000.0 * 5.0 / ((60.0 + 35.0) * 125.0 / 3.0);
    let tau = s.shear[0].hypot(s.shear[1]);
    println!("τ = {tau:.2}, {:.3} T t/J of thin walls", tau / thin_wall);
    assert!((1.60..1.80).contains(&(tau / thin_wall)));
    near("von Mises", s.von_mises, 3.0_f64.sqrt() * tau, 1e-9);
    let note = "the inside corners of cross-section 'L60' are calculated with a rounding of 5";
    assert!(
        thin(&r).notes.iter().any(|n| n.contains(note)),
        "{:?}",
        thin(&r).notes
    );
    let r = run([0.0, 1.0, 0.0]);
    let s = beam_of(&r, 1).highest_stress;
    assert!(!s.in_corner && (s.von_mises - s.along.abs()).abs() < 1e-6 * s.von_mises);
}
