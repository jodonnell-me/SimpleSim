//! Tests of beams with any section, of hinges, and of the forces along a beam. The expected
//! values are beam theory by hand: energy and statics, not the element's own formulas.
#![allow(clippy::unwrap_used)]

use crate::beam::{Beam, BeamError, Ends, Forces, GeneralSection, Material, Section};
use crate::connectors::small_solve;
use crate::coupling::cross;
use crate::section_values::SectionValues;
use crate::surface::{add_scaled, dot, norm, sub};
use simplesim_core::cross_section::SectionShape::{self, *};
use simplesim_core::run::Point;

const E: f64 = 210_000.0;
const G: f64 = E / 2.6;
const L: f64 = 700.0;
const STIFF: [bool; 2] = [false, false];
const NO_LOAD: Point = [0.0; 3];
/// Beam and first axis: along the global axes (local = global), then a general one.
const DIRECTIONS: [(Point, Point); 2] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([-3.0, 1.0, -2.0], [1.0, 1.0, 0.0]),
];

fn steel() -> Material {
    Material::isotropic(E, 0.3).unwrap()
}

fn section(shape: SectionShape) -> GeneralSection {
    SectionValues::new(&shape, 0.3).unwrap().for_beam()
}

fn channel() -> GeneralSection {
    section(Channel {
        height: 100.0,
        width: 50.0,
        web: 6.0,
        flange: 8.5,
    })
}

fn angle() -> GeneralSection {
    section(Angle {
        height: 80.0,
        width: 50.0,
        thickness: 8.0,
    })
}

/// Every term is there and none is small: finds mix-ups that a real section could hide.
fn made_up() -> GeneralSection {
    GeneralSection {
        area: 900.0,
        second_moment_y: 3e5,
        second_moment_z: 5e5,
        product: -1.7e5,
        torsion_constant: 2e4,
        shear_flexibility: [1.0 / 300.0, 1.0 / 900.0, 1.0 / 250.0],
        shear_centre: [13.0, -21.0],
    }
}

/// Keeps the largest error; `cargo test -- --nocapture` shows it.
struct Worst(&'static str, f64, f64);

impl Worst {
    fn check(&mut self, error: f64, scale: f64, what: &str) {
        let relative = if error == 0.0 {
            0.0
        } else {
            error.abs() / scale
        };
        assert!(
            relative <= self.2,
            "{}, {what}: {relative:e} > {:e}",
            self.0,
            self.2
        );
        self.1 = self.1.max(relative);
    }

    /// Three movements (or forces) and three turns (or moments), whose size counts times
    /// `turn` against the others.
    fn six(&mut self, got: [f64; 6], want: [f64; 6], turn: f64, what: &str) {
        let scale = |i: usize| if i < 3 { 1.0 } else { turn };
        let largest = (0..6).fold(0.0_f64, |m, i| m.max((want[i] * scale(i)).abs()));
        for i in 0..6 {
            let error = (got[i] - want[i]) * scale(i);
            self.check(error, largest, &format!("{what}: {got:?}, not {want:?}"));
        }
    }
}

impl Drop for Worst {
    fn drop(&mut self) {
        println!(
            "largest error, {}: {:.1e} (limit {:.0e})",
            self.0, self.1, self.2
        );
    }
}

/// Points joined by beams (first point, second point, the element).
struct Frame {
    points: usize,
    beams: Vec<(usize, usize, Beam)>,
}

impl Frame {
    /// `count` equal beams in a row; `hinges` at the two ends of the row.
    fn row(dir: (Point, Point), count: usize, s: &GeneralSection, hinges: [bool; 2]) -> Self {
        let step = L / count as f64 / norm(dir.0);
        let point = |i: usize| add_scaled([30.0, -70.0, 110.0], step * i as f64, dir.0);
        let beams = (0..count).map(|i| {
            let hinges = [hinges[0] && i == 0, hinges[1] && i + 1 == count];
            let ends = [point(i), point(i + 1)];
            let beam = Beam::general(ends, dir.1, s, &steel(), hinges).unwrap();
            (i, i + 1, beam)
        });
        Self {
            points: count + 1,
            beams: beams.collect(),
        }
    }

    fn axes(&self) -> [Point; 3] {
        self.beams[0].2.axes
    }

    /// The stiffness (by rows) and the line load on all beams.
    fn assembled(&self, q: Point) -> (Vec<f64>, Vec<f64>) {
        let n = 6 * self.points;
        let (mut k, mut f) = (vec![0.0; n * n], vec![0.0; n]);
        for (a, b, beam) in &self.beams {
            let at = |i: usize| if i < 6 { 6 * a + i } else { 6 * b + i - 6 };
            let (ke, fe) = (beam.stiffness(), beam.line_load(q));
            for i in 0..12 {
                f[at(i)] += fe[i];
                for j in 0..12 {
                    k[at(i) * n + at(j)] += ke[i][j];
                }
            }
        }
        (k, f)
    }

    /// The movements with the unknowns `held` at zero; `None` for a singular matrix.
    fn solve(&self, held: &[usize], forces: &[f64], q: Point) -> Option<Vec<f64>> {
        let n = 6 * self.points;
        let (k, mut f) = self.assembled(q);
        f.iter_mut().zip(forces).for_each(|(f, more)| *f += more);
        let free: Vec<usize> = (0..n).filter(|i| !held.contains(i)).collect();
        let mut a: Vec<f64> = (free.iter())
            .flat_map(|i| free.iter().map(|j| k[i * n + j]).collect::<Vec<_>>())
            .collect();
        let mut x: Vec<f64> = free.iter().map(|i| f[*i]).collect();
        small_solve(&mut a, free.len(), &mut x, 1)?;
        let mut u = vec![0.0; n];
        free.iter().zip(x).for_each(|(i, v)| u[*i] = v);
        Some(u)
    }

    fn movements(&self, u: &[f64], beam: usize) -> Ends {
        let (a, b, _) = &self.beams[beam];
        std::array::from_fn(|i| {
            if i < 6 {
                u[6 * a + i]
            } else {
                u[6 * b + i - 6]
            }
        })
    }

    fn forces(&self, u: &[f64], beam: usize, q: Point) -> [Forces; 2] {
        self.beams[beam].2.end_forces(&self.movements(u, beam), q)
    }

    /// Movements and turns of a point along the axes of the first beam.
    fn local(&self, u: &[f64], point: usize) -> [f64; 6] {
        std::array::from_fn(|i| {
            let at = 6 * point + i / 3 * 3;
            dot(self.axes()[i % 3], [u[at], u[at + 1], u[at + 2]])
        })
    }

    /// Forces and moments at a point along the axes of the first beam, for all points.
    fn load(&self, point: usize, local: [f64; 6]) -> Vec<f64> {
        let mut f = vec![0.0; 6 * self.points];
        for i in 0..6 {
            for c in 0..3 {
                f[6 * point + i / 3 * 3 + c] += local[i] * self.axes()[i % 3][c];
            }
        }
        f
    }

    fn global(&self, local: Point) -> Point {
        std::array::from_fn(|c| (0..3).map(|a| local[a] * self.axes()[a][c]).sum())
    }
}

fn clamp(point: usize) -> Vec<usize> {
    (6 * point..6 * point + 6).collect()
}

/// Force and moment `p` at the free end and a line load `q` on a cantilever, all local: the
/// forces inside at `x`, by statics.
fn cantilever_forces(p: [f64; 6], q: Point, x: f64) -> [f64; 6] {
    let a = L - x;
    [
        p[0] + q[0] * a,
        p[1] + q[1] * a,
        p[2] + q[2] * a,
        p[3],
        p[4] - p[2] * a - q[2] * a * a / 2.0,
        p[5] + p[1] * a + q[1] * a * a / 2.0,
    ]
}

/// The movement of the free end by the unit-load theorem: ∫ of the work of the forces of a unit
/// load on the strains of the real ones, with Simpson's rule on 200 pieces. The strains
/// per mm are N/EA, Σ f V/G, (T − e × V)/GJ and the curvatures that give M_y and M_z.
fn tip(s: &GeneralSection, p: [f64; 6], q: Point) -> [f64; 6] {
    let det = s.second_moment_y * s.second_moment_z - s.product * s.product;
    let [f_yy, f_yz, f_zz] = s.shear_flexibility;
    let [e_y, e_z] = s.shear_centre;
    let twisting = |f: &[f64; 6]| f[3] - (e_y * f[2] - e_z * f[1]);
    std::array::from_fn(|i| {
        let mut unit = [0.0; 6];
        unit[i] = 1.0;
        let n = 200;
        (0..=n)
            .map(|k| {
                let x = L * k as f64 / n as f64;
                let (f, g) = (
                    cantilever_forces(p, q, x),
                    cantilever_forces(unit, NO_LOAD, x),
                );
                let turn_y = (s.second_moment_z * f[4] + s.product * f[5]) / (E * det);
                let turn_z = (s.product * f[4] + s.second_moment_y * f[5]) / (E * det);
                let work = g[0] * f[0] / (E * s.area)
                    + g[1] * (f_yy * f[1] + f_yz * f[2]) / G
                    + g[2] * (f_yz * f[1] + f_zz * f[2]) / G
                    + twisting(&g) * twisting(&f) / (G * s.torsion_constant)
                    + g[4] * turn_y
                    + g[5] * turn_z;
                let weight = match k {
                    0 => 1.0,
                    k if k == n => 1.0,
                    k if k % 2 == 1 => 4.0,
                    _ => 2.0,
                };
                weight * work * L / (3.0 * n as f64)
            })
            .sum()
    })
}

/// The stiffness terms of Przemieniecki's form (module notes of `beam`), written out.
#[test]
fn a_section_with_principal_axes_gives_the_known_matrix() {
    let mut worst = Worst("known matrix of a symmetric section", 0.0, 1e-14);
    let s = Section {
        area: 360.0,
        second_moment_y: 27_000.0,
        second_moment_z: 4_320.0,
        torsion_constant: 12_000.0,
        shear_area_y: 300.0,
        shear_area_z: 250.0,
    };
    let ends = [[0.0; 3], [L, 0.0, 0.0]];
    let k = Beam::new(ends, [0.0, 1.0, 0.0], &s, &steel())
        .unwrap()
        .stiffness();
    let mut want = [[0.0; 12]; 12];
    let mut put = |i: usize, j: usize, v: f64| (want[i][j], want[j][i]) = (v, v);
    for (at, v) in [(0, E * s.area / L), (3, G * s.torsion_constant / L)] {
        put(at, at, v);
        put(at + 6, at + 6, v);
        put(at, at + 6, -v);
    }
    // Along y with turns about z, then along z with turns about −y.
    for (v, r, i, a, sign) in [
        (1, 5, s.second_moment_z, s.shear_area_y, 1.0),
        (2, 4, s.second_moment_y, s.shear_area_z, -1.0),
    ] {
        let phi = 12.0 * E * i / (G * a * L * L);
        let b = E * i / (L * (1.0 + phi));
        put(v, v, 12.0 * b / (L * L));
        put(v + 6, v + 6, 12.0 * b / (L * L));
        put(v, v + 6, -12.0 * b / (L * L));
        put(r, r, (4.0 + phi) * b);
        put(r + 6, r + 6, (4.0 + phi) * b);
        put(r, r + 6, (2.0 - phi) * b);
        put(v, r, sign * 6.0 * b / L);
        put(v, r + 6, sign * 6.0 * b / L);
        put(v + 6, r, -sign * 6.0 * b / L);
        put(v + 6, r + 6, -sign * 6.0 * b / L);
    }
    for i in 0..12 {
        for j in 0..12 {
            let scale = (k[i][i] * k[j][j]).sqrt();
            worst.check(k[i][j] - want[i][j], scale, &format!("{i}, {j}"));
        }
    }
}

#[test]
fn cantilever_of_any_section() {
    let mut moves = Worst("cantilever of any section, movement", 0.0, 1e-9);
    let mut loads = Worst("cantilever of any section, forces inside", 0.0, 1e-9);
    let p = [900.0, -40.0, 70.0, 6e3, -9e3, 5e3];
    let q = [2.0, 0.3, -0.4];
    for s in [channel(), angle(), made_up()] {
        for dir in DIRECTIONS {
            for count in [1, 4] {
                let row = Frame::row(dir, count, &s, STIFF);
                let what = format!("{s:?}, {count} beams");
                // Each force alone, then all with the line load.
                for i in 0..7 {
                    let (one, q) = match i {
                        6 => (p, q),
                        _ => (
                            std::array::from_fn(|j| if i == j { p[j] } else { 0.0 }),
                            NO_LOAD,
                        ),
                    };
                    let load = row.global(q);
                    let u = row.solve(&clamp(0), &row.load(count, one), load).unwrap();
                    moves.six(row.local(&u, count), tip(&s, one, q), L, &what);
                    for beam in 0..count {
                        let ends = row.forces(&u, beam, load);
                        for (end, f) in ends.iter().enumerate() {
                            let x = L * (beam + end) as f64 / count as f64;
                            loads.six(f.list(), cantilever_forces(one, q, x), 1.0 / L, &what);
                        }
                    }
                }
            }
        }
    }
}

/// A side load along the web: through the centre of the area it also twists the channel, by
/// F e L/(G J) with e the distance to the shear centre, and through the shear centre not.
#[test]
fn channel_loaded_through_its_centre_and_through_its_shear_centre() {
    let s = channel();
    // The web is towards −z, and the shear centre beyond it.
    let e = -s.shear_centre[1];
    assert!(e > 30.0 && e < 35.0 && s.shear_centre[0].abs() < 1e-6);
    let mut worst = Worst("channel cantilever", 0.0, 1e-9);
    let f = 500.0;
    let row = Frame::row(DIRECTIONS[0], 1, &s, STIFF);
    // The bending movement of the shear centre, in both cases.
    let bend = f * L.powi(3) / (3.0 * E * s.second_moment_z) + f * L * s.shear_flexibility[0] / G;

    let u = row.solve(
        &clamp(0),
        &row.load(1, [0.0, f, 0.0, 0.0, 0.0, 0.0]),
        NO_LOAD,
    );
    let [_, v, _, twist, ..] = row.local(&u.unwrap(), 1);
    // The load is on the +z side of the shear centre: (0, 0, e) × (0, f, 0) = (−e f, 0, 0).
    let want = -f * e * L / (G * s.torsion_constant);
    worst.check(twist - want, want.abs(), "twist, through the centre");
    // The centre of the area turns about the shear centre: more movement, never less.
    worst.check(v - (bend - want * e), bend, "movement, through the centre");
    assert!(v > bend);
    println!(
        "channel, 700 mm, 500 N through the centre: twist {:.2}°",
        twist.to_degrees()
    );

    let moment = f * e;
    let u = row.solve(
        &clamp(0),
        &row.load(1, [0.0, f, 0.0, moment, 0.0, 0.0]),
        NO_LOAD,
    );
    let [_, v, _, twist, ..] = row.local(&u.unwrap(), 1);
    worst.check(twist, want.abs(), "twist, through the shear centre");
    worst.check(v - bend, bend, "movement, through the shear centre");
}

/// An angle loaded along a leg: split the load along the principal axes, each with its own
/// second moment, and add up. Shear is left out by a very high shear stiffness.
#[test]
fn angle_loaded_along_a_leg_also_bends_sideways() {
    let shape = Angle {
        height: 80.0,
        width: 50.0,
        thickness: 8.0,
    };
    let values = SectionValues::new(&shape, 0.3).unwrap();
    let mut s = values.for_beam();
    s.shear_flexibility = [1e-14, 0.0, 1e-14];
    s.shear_centre = [0.0; 2];
    let p = values.principal();
    let mut worst = Worst("angle against its principal axes", 0.0, 1e-9);
    let row = Frame::row(DIRECTIONS[0], 1, &s, STIFF);
    let f = 300.0;
    let u = row.solve(
        &clamp(0),
        &row.load(1, [0.0, f, 0.0, 0.0, 0.0, 0.0]),
        NO_LOAD,
    );
    let [_, v, w, ..] = row.local(&u.unwrap(), 1);
    let (sin, cos) = p.angle.sin_cos();
    let along = f * cos * L.powi(3) / (3.0 * E * p.largest);
    let across = -f * sin * L.powi(3) / (3.0 * E * p.smallest);
    let want = [along * cos - across * sin, along * sin + across * cos];
    worst.check(v - want[0], want[0], "along the leg");
    worst.check(w - want[1], want[0], "sideways");
    assert!(w.abs() > 0.4 * v.abs(), "{v} {w}");
    // The weak direction is between +y and +z.
    assert!(w > 0.0);
    println!("angle, load along the long leg: moves {v:.3} along and {w:.3} sideways");
}

/// Between the ends the channel twists under a load on its line of centres although nothing
/// turns at the ends: T about the shear centre is e_z q (L/2 − x) with e_z below zero.
#[test]
fn line_load_on_a_channel_held_at_both_ends() {
    let s = channel();
    let mut worst = Worst("channel held at both ends, line load", 0.0, 1e-9);
    let q = 5.0;
    for count in [2, 6] {
        let row = Frame::row(DIRECTIONS[1], count, &s, STIFF);
        let load = row.global([0.0, q, 0.0]);
        let held = [clamp(0), clamp(count)].concat();
        let u = row.solve(&held, &row.load(0, [0.0; 6]), load).unwrap();
        let [_, v, w, twist, ..] = row.local(&u, count / 2);
        // T − (e_y V_z − e_z V_y) = e_z V_y, added up from the end to the middle.
        let want = s.shear_centre[1] * q * L * L / 8.0 / (G * s.torsion_constant);
        worst.check(twist - want, want.abs(), "twist in the middle");
        let bend = q * L.powi(4) / (384.0 * E * s.second_moment_z)
            + q * L * L * s.shear_flexibility[0] / (8.0 * G);
        // v of the centre of the area is that of the shear centre plus e_z times the turn.
        worst.check(v - (bend + s.shear_centre[1] * want), v, "movement");
        worst.check(w, v, "sideways");
        let m = q * L * L / 12.0;
        let [start, _] = row.forces(&u, 0, load);
        worst.six(
            start.list(),
            [0.0, q * L / 2.0, 0.0, 0.0, 0.0, m],
            1.0 / L,
            "held end",
        );
    }
}

/// A beam between two hinges on held points: q L²/8 in the middle, about both axes, whatever
/// the section, and nothing else on the points than q L/2.
#[test]
fn two_hinges_with_a_line_load() {
    let mut worst = Worst("two hinges, line load", 0.0, 1e-12);
    let q = [3.0, 5.0, -2.0];
    for s in [channel(), angle(), made_up()] {
        for dir in DIRECTIONS {
            let row = Frame::row(dir, 1, &s, [true, true]);
            let beam = &row.beams[0].2;
            let load = row.global(q);
            let ends = beam.end_forces(&[0.0; 12], load);
            let half = q.map(|q| q * L / 2.0);
            let end = [half[0], half[1], half[2], 0.0, 0.0, 0.0];
            worst.six(ends[0].list(), end, 1.0 / L, "first end");
            worst.six(ends[1].list(), end.map(|v| -v), 1.0 / L, "second end");
            let middle = beam.forces_at(&ends[0], load, L / 2.0).list();
            let m = [q[2] * L * L / 8.0, -q[1] * L * L / 8.0];
            worst.six(middle, [0.0, 0.0, 0.0, 0.0, m[0], m[1]], 1.0 / L, "middle");
            // Turns about y and z at the points do nothing; a twist passes through.
            let mut u = [0.0; 12];
            u[3..6].copy_from_slice(&row.global([0.01, 0.4, -0.7]));
            u[9..12].copy_from_slice(&row.global([0.03, 0.2, 0.9]));
            let ends = beam.end_forces(&u, NO_LOAD);
            let twist = G * s.torsion_constant * 0.02 / L;
            for f in ends {
                worst.six(
                    f.list(),
                    [0.0, 0.0, 0.0, twist, 0.0, 0.0],
                    1.0 / L,
                    "turned",
                );
            }
        }
    }
}

/// Held at one end, a hinge on a held point at the other: a uniform load gives
/// R = (q L⁴/8EI + q L² f/2G)/(L³/3EI + L f/G) at the hinge, 3qL/8 without shear.
#[test]
fn hinge_at_one_end_is_a_propped_cantilever() {
    let mut worst = Worst("propped cantilever by a hinge", 0.0, 1e-9);
    let s = Section {
        area: 36_000.0,
        second_moment_y: 6e7,
        second_moment_z: 1.7e8,
        torsion_constant: 9e7,
        shear_area_y: 9_000.0,
        shear_area_z: 8_000.0,
    };
    let s = GeneralSection {
        area: s.area,
        second_moment_y: s.second_moment_y,
        second_moment_z: s.second_moment_z,
        product: 0.0,
        torsion_constant: s.torsion_constant,
        shear_flexibility: [1.0 / s.shear_area_y, 0.0, 1.0 / s.shear_area_z],
        shear_centre: [0.0; 2],
    };
    let q = 60.0;
    let (ei, f) = (E * s.second_moment_z, s.shear_flexibility[0] / G);
    let r = (q * L.powi(4) / (8.0 * ei) + q * L * L * f / 2.0) / (L.powi(3) / (3.0 * ei) + L * f);
    assert!(r > 1.03 * 3.0 * q * L / 8.0);
    let moment = q * L * L / 2.0 - r * L;
    for count in [1, 3] {
        for dir in DIRECTIONS {
            for first in [false, true] {
                let row = Frame::row(dir, count, &s, [first, !first]);
                let load = row.global([0.0, q, 0.0]);
                let held = [clamp(0), clamp(count)].concat();
                let u = if count == 1 {
                    vec![0.0; 12]
                } else {
                    row.solve(&held, &row.load(0, [0.0; 6]), load).unwrap()
                };
                let start = row.forces(&u, 0, load)[0].list();
                let end = row.forces(&u, count - 1, load)[1].list();
                let (at_start, at_end) = if first {
                    (
                        [0.0, r, 0.0, 0.0, 0.0, 0.0],
                        [0.0, r - q * L, 0.0, 0.0, 0.0, moment],
                    )
                } else {
                    (
                        [0.0, q * L - r, 0.0, 0.0, 0.0, moment],
                        [0.0, -r, 0.0, 0.0, 0.0, 0.0],
                    )
                };
                worst.six(start, at_start, 1.0 / L, &format!("start, {first}"));
                worst.six(end, at_end, 1.0 / L, &format!("end, {first}"));
            }
        }
    }
}

/// A hinge must be the same as a stiff beam whose end is free to turn about its own y and z,
/// apart from the point. Those two turns are extra unknowns here, solved for without a
/// moment on them, for any movements of the points and any line load.
#[test]
fn hinges_against_extra_unknowns() {
    let mut worst = Worst("hinges against extra unknowns", 0.0, 1e-9);
    let u: Ends = [
        0.3, -0.7, 0.2, 0.01, 0.03, -0.02, -0.4, 0.5, 0.9, -0.02, 0.01, 0.04,
    ];
    let q = [2.0, -7.0, 4.0];
    for s in [channel(), angle(), made_up()] {
        for hinges in [[true, false], [false, true], [true, true]] {
            // Local axes are the global ones, so that the turns are unknowns of their own.
            let of = |hinges| Frame::row(DIRECTIONS[0], 1, &s, hinges);
            let (stiff, hinged) = (of(STIFF), of(hinges));
            let (k, f) = stiff.assembled(q);
            let own: Vec<usize> = [
                (hinges[0], 4),
                (hinges[0], 5),
                (hinges[1], 10),
                (hinges[1], 11),
            ]
            .into_iter()
            .filter_map(|(on, i)| on.then_some(i))
            .collect();
            let mut a: Vec<f64> = (own.iter())
                .flat_map(|i| own.iter().map(|j| k[i * 12 + j]).collect::<Vec<_>>())
                .collect();
            let given = (0..12).filter(|j| !own.contains(j));
            let mut x: Vec<f64> = (own.iter())
                .map(|i| f[*i] - given.clone().map(|j| k[i * 12 + j] * u[j]).sum::<f64>())
                .collect();
            small_solve(&mut a, own.len(), &mut x, 1).unwrap();
            let mut real = u;
            own.iter().zip(x).for_each(|(i, x)| real[*i] = x);
            let want = stiff.beams[0].2.end_forces(&real, q);
            let got = hinged.beams[0].2.end_forces(&u, q);
            for (got, want) in got.iter().zip(want) {
                worst.six(got.list(), want.list(), 1.0 / L, &format!("{hinges:?}"));
            }
            // And K u − f are the forces on the ends.
            let (k, f) = hinged.assembled(q);
            let ends = [got[0].list().map(|v| -v), got[1].list()].concat();
            for i in 0..12 {
                let terms: Vec<f64> = (0..12).map(|j| k[i * 12 + j] * u[j]).collect();
                let size: f64 = terms.iter().map(|t| t.abs()).sum::<f64>() + f[i].abs() + 1.0;
                worst.check(terms.iter().sum::<f64>() - f[i] - ends[i], size, "K u − f");
            }
        }
    }
}

#[test]
fn rigid_movements_and_symmetry() {
    let mut worst = Worst("rigid body, any section and hinges", 0.0, 1e-13);
    for s in [channel(), angle(), made_up()] {
        for hinges in [STIFF, [true, false], [false, true], [true, true]] {
            for dir in DIRECTIONS {
                let row = Frame::row(dir, 1, &s, hinges);
                let k = row.beams[0].2.stiffness();
                let first = [30.0, -70.0, 110.0];
                let points = [first, add_scaled(first, L, row.axes()[0])];
                for i in 0..12 {
                    for j in 0..12 {
                        assert_eq!(k[i][j], k[j][i]);
                    }
                }
                for motion in 0..6 {
                    let mut way = [0.0; 3];
                    way[motion % 3] = 1.0;
                    let r: Vec<f64> = (points.iter())
                        .flat_map(|p| match motion {
                            0..3 => [way, [0.0; 3]].concat(),
                            _ => [cross(way, *p), way].concat(),
                        })
                        .collect();
                    for row in &k {
                        let terms = row.iter().zip(&r).map(|(k, r)| k * r);
                        let size: f64 = terms.clone().map(f64::abs).sum();
                        worst.check(terms.sum(), size, "force");
                    }
                }
            }
        }
    }
}

/// Against cutting the beam in many pieces, and against looking at many places.
#[test]
fn forces_and_extremes_along_a_beam() {
    let mut worst = Worst("forces along a beam", 0.0, 1e-9);
    let s = made_up();
    let q = [3.0, 0.7, -1.1];
    let p = [700.0, -240.0, 390.0, 5e3, -8e3, 6e3];
    for dir in DIRECTIONS {
        let row = Frame::row(dir, 1, &s, STIFF);
        let beam = &row.beams[0].2;
        let load = row.global(q);
        let u = row.solve(&clamp(0), &row.load(1, p), load).unwrap();
        let [start, end] = row.forces(&u, 0, load);
        worst.six(
            beam.forces_at(&start, load, L).list(),
            end.list(),
            1.0 / L,
            "second end",
        );
        let extremes = beam.extremes(&start, load);
        for (i, e) in extremes.iter().enumerate() {
            let at = |x: f64| beam.forces_at(&start, load, x).list()[i];
            let all: Vec<f64> = (0..=10_000).map(|k| at(L * f64::from(k) / 1e4)).collect();
            let lowest = all.iter().copied().fold(f64::INFINITY, f64::min);
            let highest = all.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let size = lowest.abs().max(highest.abs());
            assert!(e.smallest <= lowest + 1e-9 * size && e.largest >= highest - 1e-9 * size);
            worst.check((e.smallest - lowest) * 1e-2, size, "smallest");
            worst.check((e.largest - highest) * 1e-2, size, "largest");
            assert_eq!(
                (at(e.smallest_at), at(e.largest_at)),
                (e.smallest, e.largest)
            );
        }
        for k in 0..=7 {
            let x = L * f64::from(k) / 7.0;
            let got = beam.forces_at(&start, load, x).list();
            worst.six(got, cantilever_forces(p, q, x), 1.0 / L, "by statics");
        }
        // Without a load all but the moments are the same everywhere: the first place counts.
        let same = beam.extremes(&start, NO_LOAD);
        assert_eq!((same[0].smallest_at, same[0].largest_at), (0.0, 0.0));
    }
    // Between two hinges: 0 at the ends and −q L²/8 in the middle, at L/2.
    let row = Frame::row(DIRECTIONS[0], 1, &s, [true, true]);
    let beam = &row.beams[0].2;
    let load = [0.0, 2.0, 0.0];
    let [start, _] = beam.end_forces(&[0.0; 12], load);
    let m = beam.extremes(&start, load)[5];
    worst.check(m.smallest + 2.0 * L * L / 8.0, L * L, "q L²/8");
    worst.check(m.smallest_at - L / 2.0, L, "its place");
    worst.check(m.largest, L * L, "zero at the ends");
}

/// Turns that a block of the stiffness does not resist, as places in the block: step 2 of
/// "What the caller must do" in the module notes of `beam`. `points` says whose turn each is.
fn loose(block: &[f64], points: &[usize]) -> Vec<usize> {
    let n = points.len();
    let mut a = block.to_vec();
    let own = |i: usize| {
        let of_point = (0..n).filter(|j| points[*j] == points[i]);
        of_point.fold(0.0_f64, |m, j| m.max(block[j * n + j]))
    };
    let own: Vec<f64> = (0..n).map(own).collect();
    let mut left: Vec<usize> = (0..n).collect();
    loop {
        let share = |i: usize| a[i * n + i] / own[i];
        let next = (0..left.len()).max_by(|p, q| share(left[*p]).total_cmp(&share(left[*q])));
        let Some(at) = next.filter(|at| share(left[*at]) > 1e-12) else {
            break;
        };
        let p = left.swap_remove(at);
        for &i in &left {
            for &j in &left {
                a[i * n + j] -= a[i * n + p] * a[p * n + j] / a[p * n + p];
            }
        }
    }
    left.sort_unstable();
    left
}

impl Frame {
    /// The turns to hold by the rule for the caller, for points whose beam ends are all hinges.
    fn loose_turns(&self, hinged: &[usize], held: &[usize]) -> Vec<usize> {
        let n = 6 * self.points;
        let (k, _) = self.assembled(NO_LOAD);
        let turns: Vec<usize> = (hinged.iter())
            .flat_map(|p| 6 * p + 3..6 * p + 6)
            .filter(|i| !held.contains(i))
            .collect();
        let block: Vec<f64> = (turns.iter())
            .flat_map(|i| turns.iter().map(|j| k[i * n + j]).collect::<Vec<_>>())
            .collect();
        let points: Vec<usize> = turns.iter().map(|i| i / 6).collect();
        let free = loose(&block, &points);
        free.into_iter().map(|i| turns[i]).collect()
    }
}

/// Beams between `points`, all with hinges at both ends.
fn hinged_frame(points: &[Point], pairs: &[(usize, usize, GeneralSection)]) -> Frame {
    let beams = pairs.iter().map(|(a, b, s)| {
        let ends = [points[*a], points[*b]];
        let beam = Beam::general(ends, [0.1, 0.2, 1.0], s, &steel(), [true, true]).unwrap();
        (*a, *b, beam)
    });
    Frame {
        points: points.len(),
        beams: beams.collect(),
    }
}

const TRIPOD: [Point; 4] = [
    [0.0, 0.0, 0.0],
    [900.0, 0.0, 0.0],
    [200.0, 700.0, 0.0],
    [300.0, 300.0, 800.0],
];

/// A foot whose fixture holds only two of its three turns still has a loose one.
#[test]
fn a_hinged_point_with_some_turns_fixed() {
    let s = angle();
    let frame = hinged_frame(&TRIPOD, &[(0, 3, s), (1, 3, s), (2, 3, s)]);
    let mut worst = Worst("tripod with a foot held about two axes", 0.0, 1e-9);
    // Movements of the feet, and the turns of foot 0 about x and y.
    let held = vec![0, 1, 2, 3, 4, 6, 7, 8, 12, 13, 14];
    let mut f = vec![0.0; 24];
    f[18..21].copy_from_slice(&[120.0, -340.0, 90.0]);
    // Leaving foot 0 out because it has a fixture of its turns: still singular.
    let others = frame.loose_turns(&[1, 2, 3], &held);
    let all = [held.clone(), others].concat();
    let left_out = frame.solve(&all, &f, NO_LOAD);
    let free = frame.loose_turns(&[0, 1, 2, 3], &held);
    let all = [held.clone(), free.clone()].concat();
    let u = frame.solve(&all, &f, NO_LOAD).unwrap();
    assert!(left_out.is_none());
    // Twelve turns, two held, three twists that resist: 12 − 2 − 3 = 7.
    assert_eq!(free.len(), 7);
    let plain = [0, 1, 2, 6, 7, 8, 12, 13, 14];
    let without = [plain.to_vec(), frame.loose_turns(&[0, 1, 2, 3], &plain)].concat();
    let want = frame.solve(&without, &f, NO_LOAD).unwrap();
    for b in 0..3 {
        let (got, want) = (
            frame.forces(&u, b, NO_LOAD)[0],
            frame.forces(&want, b, NO_LOAD)[0],
        );
        worst.check(got.axial - want.axial, want.axial.abs(), "pull");
        worst.check(got.torque, want.axial.abs() * L, "no twist");
    }

    // A flat pair of beams along x and y: about z nothing resists at any point. Point 0 is
    // held about x and y only, so its turn about z is loose, and leaving it out is singular.
    let points = [[0.0; 3], [500.0, 0.0, 0.0], [0.0, 400.0, 0.0]];
    let flat = hinged_frame(&points, &[(0, 1, s), (0, 2, s)]);
    let held = [vec![0, 1, 2, 3, 4], (6..12).collect(), (12..18).collect()].concat();
    let f = vec![0.0; 18];
    assert_eq!(flat.loose_turns(&[0], &held), [5]);
    assert!(flat.solve(&held, &f, NO_LOAD).is_none());
    assert!(flat.solve(&[held, vec![5]].concat(), &f, NO_LOAD).is_some());
}

/// Thin rods in the same model as big beams: their twist stiffness is 10⁻¹² of the big ones',
/// but it is there, and it must not be taken for nothing.
#[test]
fn a_thin_rod_beside_a_big_beam_is_not_free() {
    let bar = |diameter| section(RoundBar { diameter });
    let (big, thin) = (bar(300.0), bar(0.3));
    let shift = |p: Point| add_scaled(p, 5000.0, [1.0, 0.0, 0.0]);
    let points: Vec<Point> = TRIPOD.into_iter().chain(TRIPOD.map(shift)).collect();
    let mut pairs = Vec::new();
    for foot in 0..3 {
        pairs.extend([(foot, 3, big), (foot + 4, 7, thin)]);
    }
    let both = hinged_frame(&points, &pairs);
    let hinged: Vec<usize> = (0..8).collect();
    let free = both.loose_turns(&hinged, &[]);
    // As many as for each tripod alone: twelve turns less three twists.
    let count = |points: std::ops::Range<usize>| {
        free.iter().filter(|i| points.contains(&(**i / 6))).count()
    };
    assert_eq!((count(0..4), count(4..8)), (9, 9));

    // And what it passes on is not nothing: G J/L times the twist between its ends.
    let rod = &both.beams[1].2;
    let mut u = [0.0; 12];
    u[3..6].copy_from_slice(&rod.axes[0].map(|c| 0.1 * c));
    let want = -G * thin.torsion_constant / rod.length * 0.1;
    let mut worst = Worst("twist of a thin rod", 0.0, 1e-9);
    let got = rod.end_forces(&u, NO_LOAD)[0].torque;
    worst.check(got - want, want.abs(), "torque");
}

/// A tripod on held points with every end a hinge, and a flat triangle whose corners all have
/// hinges: singular as they stand, and right with the rule for the caller.
#[test]
fn points_where_every_beam_has_a_hinge() {
    let s = angle();
    let mut worst = Worst("frames with hinges at every end", 0.0, 1e-9);
    let joined = |points: &[Point], pairs: &[(usize, usize)]| {
        hinged_frame(
            points,
            &pairs.iter().map(|(a, b)| (*a, *b, s)).collect::<Vec<_>>(),
        )
    };
    // Tripod: three feet and a top. Feet hold movements only.
    let feet = TRIPOD;
    let tripod = joined(&feet, &[(0, 3), (1, 3), (2, 3)]);
    // Triangle in the plane z = 0: point 0 held, point 1 on a slide along x, all in the plane.
    let corners = [[0.0, 0.0, 0.0], [800.0, 0.0, 0.0], [300.0, 500.0, 0.0]];
    let triangle = joined(&corners, &[(0, 1), (1, 2), (0, 2)]);
    let force = [120.0, -340.0, 0.0];
    for (frame, points, held, at) in [
        (&tripod, &feet[..], vec![0, 1, 2, 6, 7, 8, 12, 13, 14], 3),
        (&triangle, &corners[..], vec![0, 1, 2, 7, 8, 14], 2),
    ] {
        let n = 6 * frame.points;
        let mut f = vec![0.0; n];
        f[6 * at..6 * at + 3].copy_from_slice(&force);
        assert!(frame.solve(&held, &f, NO_LOAD).is_none(), "not singular");

        let (k, _) = frame.assembled(NO_LOAD);
        let hinged: Vec<usize> = (0..frame.points).collect();
        let free = frame.loose_turns(&hinged, &held);
        println!(
            "{} points: {} turns that nothing resists",
            points.len(),
            free.len()
        );
        assert!(!free.is_empty() && free.len() < 3 * frame.points);
        let all = [held.clone(), free.clone()].concat();
        let u = frame.solve(&all, &f, NO_LOAD).unwrap();

        // The held turns need no moment, so nothing was added.
        for i in &free {
            let moment: f64 = (0..n).map(|j| k[i * n + j] * u[j]).sum();
            worst.check(moment, norm(force) * L, "moment of a held turn");
        }
        // Only pulls and pushes, and they carry the load.
        let mut sum = force;
        for b in 0..frame.beams.len() {
            let [_, end] = frame.forces(&u, b, NO_LOAD);
            let (first, second, beam) = &frame.beams[b];
            let list = end.list();
            for v in &list[1..] {
                worst.check(*v / L, norm(force), "only along the beam");
            }
            for (point, sign) in [(first, 1.0), (second, -1.0)] {
                if *point == at {
                    sum = add_scaled(sum, sign * list[0], beam.axes[0]);
                }
            }
        }
        worst.check(norm(sum), norm(force), "balance of the loaded point");
        // The movement: by energy, F·u = Σ N² L/EA.
        let energy: f64 = (0..frame.beams.len())
            .map(|b| {
                let (first, second, _) = &frame.beams[b];
                let n = frame.forces(&u, b, NO_LOAD)[0].axial;
                n * n * norm(sub(points[*second], points[*first])) / (E * s.area)
            })
            .sum();
        let work = dot(force, [u[6 * at], u[6 * at + 1], u[6 * at + 2]]);
        worst.check(work - energy, energy, "work of the load");
    }
}

#[test]
fn unusable_general_sections_are_refused() {
    let error = |s: &GeneralSection| {
        let ends = [[0.0; 3], [L, 0.0, 0.0]];
        Beam::general(ends, [0.0, 1.0, 0.0], s, &steel(), STIFF).err()
    };
    let good = made_up();
    assert_eq!(error(&good), None);
    // No real section has a product as large as this.
    for product in [4e5, f64::NAN, f64::INFINITY] {
        let s = GeneralSection { product, ..good };
        assert_eq!(error(&s), Some(BeamError::OutOfRange));
    }
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let s = GeneralSection {
            shear_flexibility: [bad, 0.0, 1.0],
            ..good
        };
        let want = BeamError::Property("shear flexibility along y");
        assert_eq!(error(&s), Some(want));
    }
    let s = GeneralSection {
        shear_centre: [0.0, f64::NAN],
        ..good
    };
    assert_eq!(error(&s), Some(BeamError::OutOfRange));
}
