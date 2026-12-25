//! The forces inside beams as a graph shows them (0.9.6, issue #372): along one beam, or along
//! the straight run it is part of. For the window and the report; nothing here changes a
//! result.
//!
//! A **run** is a beam together with the beams that go on from its ends in a straight line, as
//! long as exactly two beams meet there. A load or a support at such a point then shows as a
//! step in the graph, not as a slope.
//!
//! All forces of a run are given in the axes of the beam that was asked for, whichever way the
//! other beams were drawn and however their sections are turned, with the signs of
//! [`crate::thin_results::BeamForces`]: what the part beyond a cut (towards the far end of the
//! run) puts on the part before it.
//!
//! Between two places of [`BeamResult::stations`] the pull, shear and torque are linear and a
//! bending moment is the parabola that the shear forces at both places give, which is exact for
//! a load spread evenly along the beam.

use crate::ids::BeamId;
use crate::run::Point;
use crate::thin_results::{
    BeamForces, BeamQuantity, BeamResult, BeamStation, ForceRange, FrameResult, ThinResults,
};

/// Beams that go on within this angle (degrees) are one straight line.
const STRAIGHT: f64 = 1.0;
/// Places between two stations of a graph.
const BETWEEN: usize = 4;
/// A force of a graph below this share of the largest force anywhere in the frame, or a moment
/// below this share of the largest moment, is what is left of the arithmetic and reads 0. It
/// is coarser than for stresses: the forces inside a beam are differences of large numbers.
const NOISE: f64 = 1e-6;
/// The same for a kind of which the frame has nothing of its own (moments of a frame that is
/// only pulled): a share of the largest force times the longest beam, and the other way.
const FLOOR: f64 = 1e-8;

/// One beam of a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    /// The beam.
    pub beam: BeamId,
    /// It runs from the far end of the run to its start.
    pub reversed: bool,
    /// The distance from the start of the run to where the piece begins (mm).
    pub offset: f64,
    /// Its length (mm).
    pub length: f64,
}

/// A straight row of beams, or one beam.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// Its beams, from the start to the end.
    pub pieces: Vec<Piece>,
    /// Its length (mm).
    pub length: f64,
    /// Where it starts (mm).
    pub start: Point,
    /// Where it ends (mm).
    pub end: Point,
    /// The axes x, y and z its forces are given in: those of the beam asked for.
    pub axes: [Point; 3],
}

impl Run {
    /// Where the place `s` mm from the start of the run is in a beam: the beam and the distance
    /// from its end `a`. At a joint between two beams the earlier one.
    pub fn place(&self, s: f64) -> Option<(BeamId, f64)> {
        let p = (self.pieces.iter())
            .find(|p| s <= p.offset + p.length)
            .or(self.pieces.last())?;
        let along = (s - p.offset).clamp(0.0, p.length);
        let at = if p.reversed { p.length - along } else { along };
        Some((p.beam, at))
    }
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn distance(a: Point, b: Point) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    dot(d, d).sqrt()
}

fn end(b: &BeamResult, far: bool) -> Point {
    b.position(if far { b.length } else { 0.0 })
}

/// The one beam that goes on in a straight line from the end of `from` at `point`, if exactly
/// one other beam ends there.
fn goes_on<'a>(
    frame: &'a FrameResult,
    from: &BeamResult,
    point: Point,
    used: &[BeamId],
) -> Option<(&'a BeamResult, bool)> {
    let close = 1e-6 * from.length.max(1.0);
    let mut there = (frame.beams.iter())
        .filter(|b| b.beam != from.beam)
        .filter_map(|b| {
            let at_a = distance(end(b, false), point) <= close;
            let at_b = distance(end(b, true), point) <= close;
            (at_a || at_b).then_some((b, at_b))
        });
    let (next, at_far) = there.next()?;
    if there.next().is_some() || used.contains(&next.beam) {
        return None;
    }
    let straight = dot(from.axes[0], next.axes[0]).abs() >= STRAIGHT.to_radians().cos();
    straight.then_some((next, at_far))
}

/// The run of `beam`: with `whole_line` also the beams it goes on into in a straight line,
/// otherwise the beam alone. `None` when the frame has no such beam.
pub fn run_of(frame: &FrameResult, beam: BeamId, whole_line: bool) -> Option<Run> {
    let first = frame.beam(beam)?;
    let mut used = vec![beam];
    let mut row: Vec<(&BeamResult, bool)> = vec![(first, false)];
    // Forwards from the end b of the beam asked for, then backwards from its end a.
    for forwards in [true, false] {
        if !whole_line {
            break;
        }
        let (mut here, mut point) = (first, end(first, forwards));
        while let Some((next, at_far)) = goes_on(frame, here, point, &used) {
            used.push(next.beam);
            point = end(next, !at_far);
            here = next;
            let reversed = dot(next.axes[0], first.axes[0]) < 0.0;
            if forwards {
                row.push((next, reversed));
            } else {
                row.insert(0, (next, reversed));
            }
        }
    }
    let mut offset = 0.0;
    let pieces: Vec<Piece> = (row.iter())
        .map(|(b, reversed)| {
            let piece = Piece {
                beam: b.beam,
                reversed: *reversed,
                offset,
                length: b.length,
            };
            offset += b.length;
            piece
        })
        .collect();
    let (head, head_reversed) = *row.first()?;
    let (tail, tail_reversed) = *row.last()?;
    Some(Run {
        pieces,
        length: offset,
        start: end(head, head_reversed),
        end: end(tail, !tail_reversed),
        axes: first.axes,
    })
}

/// The forces `x` mm from the end `a` of a beam, between two of its stations.
pub fn forces_between(a: &BeamStation, b: &BeamStation, x: f64) -> BeamForces {
    let length = b.at - a.at;
    if length <= 0.0 {
        return a.forces;
    }
    let t = x - a.at;
    let share = t / length;
    let (p, q) = (a.forces, b.forces);
    let line = |p: f64, q: f64| p + share * (q - p);
    // M' = shear_z for the moment about y and -shear_y for that about z. The parabola holds only
    // when the values at both ends fit the shear forces: where a joint acts at a node inside a
    // beam they do not, and the line is used.
    let moment = |m0: f64, m1: f64, s0: f64, s1: f64| {
        let fits = m0 + (s0 + s1) / 2.0 * length;
        let size = m0.abs().max(m1.abs()).max(s0.abs().max(s1.abs()) * length);
        if (fits - m1).abs() > 1e-6 * size {
            return line(m0, m1);
        }
        m0 + s0 * t + (s1 - s0) / length * t * t / 2.0
    };
    BeamForces {
        pull: line(p.pull, q.pull),
        shear_y: line(p.shear_y, q.shear_y),
        shear_z: line(p.shear_z, q.shear_z),
        torque: line(p.torque, q.torque),
        moment_y: moment(p.moment_y, q.moment_y, p.shear_z, q.shear_z),
        moment_z: moment(p.moment_z, q.moment_z, -p.shear_y, -q.shear_y),
    }
}

/// The forces of a beam, given along its own axes, in the axes of a run.
fn in_run(run: &Run, beam: &BeamResult, reversed: bool, f: BeamForces) -> BeamForces {
    // A beam drawn the other way has its "beyond" before the cut: action and reaction.
    let sign = if reversed { -1.0 } else { 1.0 };
    let vector = |a: f64, b: f64, c: f64| -> Point {
        let [x, y, z] = beam.axes;
        std::array::from_fn(|k| sign * (a * x[k] + b * y[k] + c * z[k]))
    };
    let force = vector(f.pull, f.shear_y, f.shear_z);
    let moment = vector(f.torque, f.moment_y, f.moment_z);
    let [x, y, z] = run.axes;
    BeamForces {
        pull: dot(force, x),
        shear_y: dot(force, y),
        shear_z: dot(force, z),
        torque: dot(moment, x),
        moment_y: dot(moment, y),
        moment_z: dot(moment, z),
    }
}

/// A place of a graph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// The distance from the start of the run (mm).
    pub s: f64,
    /// The forces there, in the axes of the run.
    pub forces: BeamForces,
}

/// The forces along a run, in order. Where two beams meet there are two samples at the same
/// distance, so that a step is drawn as a step. The exact extremes of every beam are among
/// them, and rounding noise reads 0.
pub fn samples(frame: &FrameResult, run: &Run) -> Vec<Sample> {
    let mut out: Vec<Sample> = Vec::new();
    for piece in &run.pieces {
        let Some(beam) = frame.beam(piece.beam) else {
            continue;
        };
        let mut own: Vec<Sample> = Vec::new();
        let mut add = |x: f64, forces: BeamForces| {
            let along = if piece.reversed { piece.length - x } else { x };
            own.push(Sample {
                s: piece.offset + along,
                forces: in_run(run, beam, piece.reversed, forces),
            });
        };
        for pair in beam.stations.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let mut places: Vec<f64> = (0..BETWEEN)
                .map(|i| a.at + (b.at - a.at) * i as f64 / BETWEEN as f64)
                .collect();
            let inside = beam.ranges.iter().flat_map(|r| {
                [r.smallest_at, r.largest_at]
                    .into_iter()
                    .filter(|x| *x > a.at && *x < b.at)
            });
            places.extend(inside);
            // A shear force of the run that changes sign: a moment has its extreme there.
            let [p, q] = [a, b].map(|s| in_run(run, beam, piece.reversed, s.forces));
            for (from, to) in [(p.shear_y, q.shear_y), (p.shear_z, q.shear_z)] {
                if from * to < 0.0 {
                    places.push(a.at + (b.at - a.at) * from / (from - to));
                }
            }
            places.sort_by(f64::total_cmp);
            places.dedup();
            for x in places {
                add(x, forces_between(a, b, x));
            }
        }
        if let Some(last) = beam.stations.last() {
            add(last.at, last.forces);
        }
        // Two places at the same distance are the two sides of a step: they must stay in the
        // order of the run, so a beam that runs backwards is turned round first (the sort
        // keeps the order of equals).
        if piece.reversed {
            own.reverse();
        }
        own.sort_by(|a, b| a.s.total_cmp(&b.s));
        out.extend(own);
    }
    let noise = ForceNoise::of(frame);
    for s in &mut out {
        s.forces = noise.tidy(s.forces);
    }
    out
}

/// What reads as 0 of the forces inside the beams of one frame. It is measured against the
/// whole frame (see [`NOISE`]): a beam that carries nothing has nothing to measure its own
/// noise against.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForceNoise {
    /// Pull and shear up to this size (N) read 0.
    force: f64,
    /// Torque and bending up to this size (N·mm) read 0.
    moment: f64,
}

impl ForceNoise {
    /// The limits of `frame`.
    pub fn of(frame: &FrameResult) -> Self {
        use BeamQuantity::{MomentY, MomentZ, Pull, ShearY, ShearZ, Torque};
        let largest = |which: &[BeamQuantity]| {
            (frame.beams.iter())
                .flat_map(|b| {
                    let stations = b.stations.iter().map(|s| s.forces);
                    let found = which.iter().map(|q| {
                        let r = b.range(*q);
                        r.smallest.abs().max(r.largest.abs())
                    });
                    stations
                        .flat_map(|f| which.iter().map(move |q| f.get(*q).abs()))
                        .chain(found)
                })
                .fold(0.0, f64::max)
        };
        let force = largest(&[Pull, ShearY, ShearZ]);
        let moment = largest(&[Torque, MomentY, MomentZ]);
        let length = frame.beams.iter().map(|b| b.length).fold(0.0, f64::max);
        Self {
            force: (NOISE * force).max(if length > 0.0 {
                FLOOR * moment / length
            } else {
                0.0
            }),
            moment: (NOISE * moment).max(FLOOR * force * length),
        }
    }

    /// `forces` as they are shown: what is only rounding as 0.
    pub fn tidy(&self, forces: BeamForces) -> BeamForces {
        use BeamQuantity::{MomentY, MomentZ, Pull, ShearY, ShearZ, Torque};
        let mut f = forces.list();
        for (q, v) in BeamQuantity::ALL.into_iter().zip(&mut f) {
            let noise = match q {
                Pull | ShearY | ShearZ => self.force,
                Torque | MomentY | MomentZ => self.moment,
            };
            if v.abs() <= noise {
                *v = 0.0;
            }
        }
        BeamForces::from_list(f)
    }
}

/// The largest and smallest value of a force over the samples of a run, and where each is
/// first reached.
pub fn range(samples: &[Sample], quantity: BeamQuantity) -> ForceRange {
    let Some(first) = samples.first() else {
        return ForceRange::default();
    };
    let v = first.forces.get(quantity);
    let mut out = ForceRange {
        smallest: v,
        smallest_at: first.s,
        largest: v,
        largest_at: first.s,
    };
    for s in samples {
        let v = s.forces.get(quantity);
        // Equal but for rounding: the place found first stays.
        let step = 1e-9 * v.abs();
        if v > out.largest + step {
            (out.largest, out.largest_at) = (v, s.s);
        }
        if v < out.smallest - step {
            (out.smallest, out.smallest_at) = (v, s.s);
        }
    }
    out
}

impl ThinResults {
    /// The highest von Mises stress of the study away from joints and connectors (MPa),
    /// also between the nodes of beams. `None` when every part is near one everywhere.
    pub fn highest_stress_away_from_joints(&self) -> Option<crate::thin_results::StressPlace> {
        (self.items.iter())
            .filter_map(|x| x.highest_stress_elsewhere)
            .max_by(|a, b| a.value.total_cmp(&b.value))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::ids::{CrossSectionId, FrameId};
    use crate::thin_results::BeamStress;

    fn beam(id: u32, start: Point, axes: [Point; 3], forces: [BeamForces; 2]) -> BeamResult {
        let station = |at, forces| BeamStation {
            at,
            node: Some(0),
            forces,
            von_mises: 0.0,
        };
        BeamResult {
            beam: BeamId(id),
            cross_section: CrossSectionId(1),
            section: 0,
            length: 10.0,
            start,
            axes,
            stations: vec![station(0.0, forces[0]), station(10.0, forces[1])],
            ranges: [ForceRange::default(); 6],
            highest_stress: BeamStress {
                von_mises: 0.0,
                at: 0.0,
                section: [0.0; 2],
                along: 0.0,
                shear: [0.0; 2],
                in_corner: false,
            },
            lowest_factor_of_safety: None,
        }
    }

    const ALONG: [Point; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
    /// The same beam drawn the other way: x turns round, y stays, z = x × y turns round.
    const BACK: [Point; 3] = [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];

    fn forces(pull: f64, shear_y: f64, moment_z: f64) -> BeamForces {
        BeamForces {
            pull,
            shear_y,
            moment_z,
            ..BeamForces::default()
        }
    }

    /// A simply supported beam of 20 with 8 in the middle, the second half drawn towards the
    /// first: a pull of 5 all along. Reversed, its own shear and moment about y keep or turn
    /// their signs so that the run reads as one beam.
    #[test]
    fn a_beam_drawn_the_other_way_reads_as_part_of_the_run() {
        // First half, own axes: shear -4, moment from 0 to -40.
        let a = beam(
            1,
            [0.0; 3],
            ALONG,
            [forces(5.0, -4.0, 0.0), forces(5.0, -4.0, 40.0)],
        );
        // In the run's axes the second half has shear +4 and moment 40 to 0. Seen from its own
        // end a (at x = 20) the shear along its y is the same number turned over.
        let b = beam(
            2,
            [20.0, 0.0, 0.0],
            BACK,
            [forces(5.0, -4.0, 0.0), forces(5.0, -4.0, 40.0)],
        );
        let frame = FrameResult {
            frame: FrameId(1),
            beams: vec![a, b],
            sections: Vec::new(),
        };
        let run = run_of(&frame, BeamId(1), true).unwrap();
        assert_eq!(run.pieces.len(), 2);
        assert!(run.pieces[1].reversed);
        assert_eq!((run.length, run.end), (20.0, [20.0, 0.0, 0.0]));
        assert_eq!(run.place(15.0), Some((BeamId(2), 5.0)));
        let along = samples(&frame, &run);
        assert!(along.iter().all(|s| s.forces.pull == 5.0));
        let at_middle: Vec<f64> = (along.iter())
            .filter(|s| s.s == 10.0)
            .map(|s| s.forces.shear_y)
            .collect();
        assert_eq!(at_middle, [-4.0, 4.0]);
        assert_eq!(run_of(&frame, BeamId(1), false).unwrap().pieces.len(), 1);
        // Asked from the other beam, the run goes the other way and reads the same.
        let back = run_of(&frame, BeamId(2), true).unwrap();
        assert_eq!(back.start, [20.0, 0.0, 0.0]);
        assert_eq!(samples(&frame, &back)[0].forces.shear_y, -4.0);
    }

    /// A beam that carries nothing beside one with 1000 N reads 0 and not the 0.000947 N that
    /// the solver leaves. The limit is a millionth of the largest force of the frame: such a
    /// force adds at most a millionth to any stress, which no result shows. 0.01 N, ten times
    /// the limit, is a force and stays.
    #[test]
    fn noise_is_measured_against_the_whole_frame_and_a_small_force_stays() {
        let loaded = beam(
            1,
            [0.0; 3],
            ALONG,
            [
                forces(1000.0, -1000.0, 0.0),
                forces(1000.0, -1000.0, 10_000.0),
            ],
        );
        let idle = beam(
            2,
            [0.0, 50.0, 0.0],
            ALONG,
            [
                forces(0.000_947, 0.01, 0.000_5),
                forces(0.000_947, 0.01, 0.0),
            ],
        );
        let frame = FrameResult {
            frame: FrameId(1),
            beams: vec![loaded, idle],
            sections: Vec::new(),
        };
        let run = run_of(&frame, BeamId(2), true).unwrap();
        for s in samples(&frame, &run) {
            assert_eq!(s.forces.pull, 0.0);
            assert_eq!(s.forces.shear_y, 0.01);
            assert_eq!(s.forces.moment_z, 0.0);
        }
    }

    /// A joint along a beam gives two stations at one place: the forces before it, then after
    /// it. Drawn either way, the graph goes from the one side to the other in the same order,
    /// and the signs are those of the run.
    #[test]
    fn a_step_inside_a_beam_reads_the_same_whichever_way_it_is_drawn() {
        let station = |at, forces| BeamStation {
            at,
            node: Some(0),
            forces,
            von_mises: 0.0,
        };
        // A pull that falls from 9 to 3 at 4 mm from the start of the run.
        let with = |id, start, axes, stations| {
            let mut b = beam(id, start, axes, [forces(0.0, 0.0, 0.0); 2]);
            b.stations = stations;
            b
        };
        let pull = |v| forces(v, 0.0, 0.0);
        let forwards = with(
            1,
            [0.0; 3],
            ALONG,
            vec![
                station(0.0, pull(9.0)),
                station(4.0, pull(9.0)),
                station(4.0, pull(3.0)),
                station(10.0, pull(3.0)),
            ],
        );
        // The same beam from its far end: 6 mm from there, and the pull is still a pull.
        let backwards = with(
            2,
            [10.0, 0.0, 0.0],
            BACK,
            vec![
                station(0.0, pull(3.0)),
                station(6.0, pull(3.0)),
                station(6.0, pull(9.0)),
                station(10.0, pull(9.0)),
            ],
        );
        let graph = |frame: &FrameResult, run: &Run| -> Vec<(f64, f64)> {
            samples(frame, run)
                .iter()
                .map(|s| (s.s, s.forces.pull))
                .collect()
        };
        let frame = FrameResult {
            frame: FrameId(1),
            beams: vec![forwards, backwards],
            sections: Vec::new(),
        };
        let run = run_of(&frame, BeamId(1), false).unwrap();
        let a = graph(&frame, &run);
        // The run of the backwards beam, told in the axes and from the start of the other.
        let mut turned = run.clone();
        turned.pieces = vec![Piece {
            beam: BeamId(2),
            reversed: true,
            offset: 0.0,
            length: 10.0,
        }];
        let b = graph(&frame, &turned);
        let at_step = |g: &[(f64, f64)]| -> Vec<f64> {
            g.iter().filter(|(s, _)| *s == 4.0).map(|x| x.1).collect()
        };
        assert_eq!(at_step(&a), [9.0, 3.0], "{a:?}");
        assert_eq!(at_step(&b), [9.0, 3.0], "{b:?}");
        for (s, v) in a.iter().chain(&b) {
            assert!(
                *s == 4.0 || *v == if *s < 4.0 { 9.0 } else { 3.0 },
                "{s} {v}"
            );
        }
    }

    /// Between two places the moment under a spread load is a parabola: 10 long, shear from 5
    /// to -5, moment 0 at both ends about y, 12.5 in the middle.
    #[test]
    fn the_moment_between_two_places_is_the_parabola_of_the_shear() {
        let end = |shear_z| BeamForces {
            shear_z,
            ..BeamForces::default()
        };
        let station = |at, forces| BeamStation {
            at,
            node: None,
            forces,
            von_mises: 0.0,
        };
        let f = forces_between(&station(0.0, end(5.0)), &station(10.0, end(-5.0)), 5.0);
        assert_eq!((f.moment_y, f.shear_z), (12.5, 0.0));
    }
}
