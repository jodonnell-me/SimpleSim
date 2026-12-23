//! Tests of the small pieces. Whole studies with shells and frames are tested in
//! `crates/simplesim-bench/tests/thin`.

use super::frames::not_resisted;
use super::shells::middle_point;

fn near(got: [f64; 3], want: [f64; 3]) {
    for i in 0..3 {
        assert!((got[i] - want[i]).abs() < 1e-12, "{got:?}, not {want:?}");
    }
}

/// Where the middles of sheets meet, against planes drawn by hand.
#[test]
fn the_middles_of_folded_sheets_meet_in_one_point() {
    let x = [10.0, 20.0, 30.0];
    // One sheet, or several in one plane: straight along the normal.
    near(
        middle_point(x, &[([0.0, 0.0, 1.0], 1.5)]),
        [10.0, 20.0, 31.5],
    );
    near(
        middle_point(x, &[([0.0, 0.0, 1.0], 1.5), ([0.0, 0.0, 1.0], 1.5)]),
        [10.0, 20.0, 31.5],
    );
    // In one plane with two thicknesses: between both middles.
    near(
        middle_point(x, &[([0.0, 0.0, 1.0], 1.0), ([0.0, 0.0, 1.0], 2.0)]),
        [10.0, 20.0, 31.5],
    );
    // A square fold: where the two planes cross, beside the node by both offsets.
    near(
        middle_point(x, &[([0.0, 0.0, 1.0], 1.0), ([1.0, 0.0, 0.0], -2.0)]),
        [8.0, 20.0, 31.0],
    );
    // A corner of a box.
    near(
        middle_point(
            x,
            &[
                ([1.0, 0.0, 0.0], 1.0),
                ([0.0, 1.0, 0.0], 2.0),
                ([0.0, 0.0, 1.0], 3.0),
            ],
        ),
        [11.0, 22.0, 33.0],
    );
    // A fold of 60°: the middles meet on the line that halves the angle, t/2 / cos 30° away.
    let (s, c) = 60.0_f64.to_radians().sin_cos();
    let p = middle_point(x, &[([0.0, 0.0, 1.0], 1.0), ([s, 0.0, c], 1.0)]);
    let d = 1.0 / 30.0_f64.to_radians().cos();
    near(
        p,
        [10.0 + d * 0.5, 20.0, 30.0 + d * 30.0_f64.to_radians().cos()],
    );
}

/// Which turns nothing resists, for rods between points where all ends are hinges.
#[test]
fn turns_that_nothing_resists_are_found() {
    // The torsion spring k of a rod along the unit vector x, between the points a and b.
    let add = |k: &mut [f64], n: usize, a: usize, b: usize, x: [f64; 3], stiff: f64| {
        for (p, q, sign) in [(a, a, 1.0), (b, b, 1.0), (a, b, -1.0), (b, a, -1.0)] {
            for i in 0..3 {
                for j in 0..3 {
                    k[(3 * p + i) * n + 3 * q + j] += sign * stiff * x[i] * x[j];
                }
            }
        }
    };
    // One rod: both ends turn freely across it, and together about it.
    let mut k = vec![0.0; 36];
    add(&mut k, 6, 0, 1, [1.0, 0.0, 0.0], 5.0);
    let left = not_resisted(&mut k, 6);
    assert_eq!(left.len(), 5);
    assert!((1..6).filter(|i| left.contains(i)).count() >= 4);
    // A flat triangle of rods: 9 turns, 3 springs, and no spring depends on the others.
    let (s, c) = 60.0_f64.to_radians().sin_cos();
    let rods = [
        ([1.0, 0.0, 0.0], 0, 1),
        ([-c, s, 0.0], 1, 2),
        ([c, s, 0.0], 0, 2),
    ];
    for scale in [1.0, 1e9] {
        let mut k = vec![0.0; 81];
        for (x, a, b) in rods {
            add(&mut k, 9, a, b, x, scale);
        }
        assert_eq!(not_resisted(&mut k, 9).len(), 6);
    }
    // A stiff and a soft spring at one point count alike until the soft one is as good as nothing.
    for (soft, count) in [(1e-6, 1), (1e-14, 2)] {
        let mut k = vec![0.0; 9];
        (k[0], k[4]) = (1.0, soft);
        assert_eq!(not_resisted(&mut k, 3).len(), count);
    }
}
