//! Can the parts of a study move without anything stopping them? The rigid movements of all
//! parts together (three slides and three turns of each) against everything that holds them:
//! fixtures, joints and connectors. The one-part form is `checks::free_motion_message`; the
//! method is the same (the null space of G = Σ rowᵀ row).

use crate::SolveError;
use crate::coupling::cross;
use crate::surface::sub;
use faer::{Mat, Side};
use simplesim_core::run::{Point, bounds_of};

/// As `checks::RANK_TOLERANCE`: a movement counts as free below this share of the largest
/// eigenvalue.
const RANK_TOLERANCE: f64 = 1e-12;

/// Movements of all parts: 6 numbers each, the slides (mm) and the turns about the common
/// centre times the size of the model (mm).
#[derive(Clone)]
pub(crate) struct Movements {
    parts: usize,
    centre: Point,
    /// Size of the model (mm).
    pub size: f64,
    /// G, by rows.
    g: Vec<f64>,
}

/// The movement of one part at a point in a direction (`turn`: its turn about the direction,
/// times the size of the model).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Measure {
    pub part: usize,
    pub point: Point,
    pub dir: Point,
    pub turn: bool,
}

impl Movements {
    /// Nothing holds the parts yet.
    pub fn new(parts: usize, nodes: &[Point]) -> Self {
        let (lo, hi) = bounds_of(nodes).unwrap_or(([0.0; 3], [1.0; 3]));
        let size = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        Self {
            parts,
            centre: std::array::from_fn(|k| 0.5 * (lo[k] + hi[k])),
            size: if size > 0.0 { size } else { 1.0 },
            g: vec![0.0; 36 * parts * parts],
        }
    }

    /// The six coefficients of a measure on its part's movements.
    fn row(&self, m: &Measure) -> [f64; 6] {
        let d = m.dir;
        if m.turn {
            return [0.0, 0.0, 0.0, d[0], d[1], d[2]];
        }
        let t = cross(sub(m.point, self.centre), d).map(|v| v / self.size);
        [d[0], d[1], d[2], t[0], t[1], t[2]]
    }

    /// A measure of the movement `v` (6 numbers per part).
    pub fn value(&self, m: &Measure, v: &[f64]) -> f64 {
        let r = self.row(m);
        (0..6).map(|k| r[k] * v[6 * m.part + k]).sum()
    }

    /// Holds Σ sign · measure at zero, with a weight.
    pub fn hold(&mut self, terms: &[(f64, Measure)], weight: f64) {
        let rows: Vec<(usize, [f64; 6])> = terms
            .iter()
            .map(|(s, m)| (6 * m.part, self.row(m).map(|v| s * v)))
            .collect();
        let n = 6 * self.parts;
        for (a, ra) in &rows {
            for (b, rb) in &rows {
                for i in 0..6 {
                    for j in 0..6 {
                        self.g[(a + i) * n + b + j] += weight * ra[i] * rb[j];
                    }
                }
            }
        }
    }

    /// Adds the energy ½ qᵀ `k` q of the measures q (`k` by rows).
    pub fn spring(&mut self, measures: &[Measure], k: &[f64]) {
        let rows: Vec<(usize, [f64; 6])> =
            measures.iter().map(|m| (6 * m.part, self.row(m))).collect();
        let n = 6 * self.parts;
        for (p, (a, ra)) in rows.iter().enumerate() {
            for (q, (b, rb)) in rows.iter().enumerate() {
                let kpq = k[p * measures.len() + q];
                for i in 0..6 {
                    for j in 0..6 {
                        self.g[(a + i) * n + b + j] += kpq * ra[i] * rb[j];
                    }
                }
            }
        }
    }

    /// Holds a condition on the movements and turns of some nodes at zero: `terms` has for each the
    /// part, the point, the numbers for its three unknowns, and whether these are turns (rad). All
    /// conditions count alike, whatever the size of their numbers.
    pub fn condition(&mut self, terms: impl Iterator<Item = (usize, Point, Point, bool)>) {
        let mut of: std::collections::BTreeMap<usize, [f64; 6]> = Default::default();
        // From the size of the single numbers: within one part they can cancel out.
        let mut whole = 0.0;
        for (part, point, numbers, turn) in terms {
            let to = of.entry(part).or_default();
            let mut add = |k: usize, v: f64| {
                to[k] += v;
                whole += v.abs();
            };
            if turn {
                (0..3).for_each(|k| add(3 + k, numbers[k] / self.size));
            } else {
                let t = cross(sub(point, self.centre), numbers).map(|v| v / self.size);
                (0..3).for_each(|k| add(k, numbers[k]));
                (0..3).for_each(|k| add(3 + k, t[k]));
            }
        }
        let whole = whole * whole;
        if whole.is_nan() || whole <= 0.0 {
            return;
        }
        let n = 6 * self.parts;
        for (a, ra) in &of {
            for (b, rb) in &of {
                for i in 0..6 {
                    for j in 0..6 {
                        self.g[(6 * a + i) * n + 6 * b + j] += ra[i] * rb[j] / whole;
                    }
                }
            }
        }
    }

    /// Holds a part at a point in the three directions, or in one.
    pub fn hold_point(&mut self, part: usize, point: Point, dirs: &[Point]) {
        for &dir in dirs {
            let m = Measure {
                part,
                point,
                dir,
                turn: false,
            };
            self.hold(&[(1.0, m)], 1.0);
        }
    }

    /// Makes two parts move as one at a point, in the given directions.
    pub fn join(&mut self, a: usize, b: usize, point: Point, dirs: &[Point], weight: f64) {
        for &dir in dirs {
            let m = |part| Measure {
                part,
                point,
                dir,
                turn: false,
            };
            self.hold(&[(1.0, m(a)), (-1.0, m(b))], weight);
        }
    }

    /// The free movements: orthonormal, 6 numbers per part.
    pub fn free(&self) -> Result<Vec<Vec<f64>>, SolveError> {
        let n = 6 * self.parts;
        let g = Mat::from_fn(n, n, |i, j| self.g[i * n + j]);
        let e = g
            .self_adjoint_eigen(Side::Lower)
            .map_err(|_| SolveError::Numerical("the supports could not be checked.".into()))?;
        let values: Vec<f64> = (0..n).map(|i| e.S()[i]).collect();
        let max = values.iter().copied().fold(0.0, f64::max);
        Ok((0..n)
            .filter(|&i| values[i].is_nan() || values[i] <= RANK_TOLERANCE * max)
            .map(|i| (0..n).map(|k| e.U()[(k, i)]).collect())
            .collect())
    }

    /// The parts that take part in any of the movements `free`.
    pub fn moving(&self, free: &[Vec<f64>]) -> Vec<usize> {
        (0..self.parts)
            .filter(|p| {
                let share: f64 = free
                    .iter()
                    .flat_map(|v| &v[6 * p..6 * p + 6])
                    .map(|v| v * v)
                    .sum();
                share > 1e-6
            })
            .collect()
    }

    /// Says which parts can move and how; `None` when nothing is free. From number `frames` on they
    /// are frames of beams.
    pub fn message(&self, free: &[Vec<f64>], names: &[String], frames: usize) -> Option<String> {
        const WAYS: [&str; 6] = [
            "slide in X",
            "slide in Y",
            "slide in Z",
            "turn about X",
            "turn about Y",
            "turn about Z",
        ];
        // For every part the ways it moves: the axis movements that lie in the space of its
        // free ones.
        let mut said: Vec<(Vec<&str>, bool, Vec<String>)> = Vec::new();
        for p in self.moving(free) {
            let mut basis: Vec<[f64; 6]> = Vec::new();
            for v in free {
                let mut w: [f64; 6] = std::array::from_fn(|k| v[6 * p + k]);
                for b in &basis {
                    let c: f64 = (0..6).map(|k| b[k] * w[k]).sum();
                    (0..6).for_each(|k| w[k] -= c * b[k]);
                }
                let l = w.iter().map(|x| x * x).sum::<f64>().sqrt();
                if l > 1e-3 {
                    basis.push(w.map(|x| x / l));
                }
            }
            let share = |k: usize| basis.iter().map(|b| b[k] * b[k]).sum::<f64>();
            let mut ways: Vec<&str> = (0..6)
                .filter(|&k| share(k) > 0.5)
                .map(|k| WAYS[k])
                .collect();
            if ways.is_empty()
                && let Some(k) = (0..6).max_by(|&a, &b| share(a).total_cmp(&share(b)))
            {
                ways.push(WAYS[k]);
            }
            let name = format!("'{}'", names.get(p).map_or("", String::as_str));
            let is_frame = p >= frames;
            match said
                .iter_mut()
                .find(|(w, f, _)| *w == ways && *f == is_frame)
            {
                Some((_, _, list)) => list.push(name),
                None => said.push((ways, is_frame, vec![name])),
            }
        }
        if said.is_empty() {
            return None;
        }
        let join = |list: &[String]| match list {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        };
        let lines: Vec<String> = said
            .iter()
            .map(|(ways, is_frame, parts)| {
                let ways: Vec<String> = ways.iter().map(|w| (*w).to_string()).collect();
                let what = match (is_frame, parts.len()) {
                    (false, 1) => "part",
                    (false, _) => "parts",
                    (true, 1) => "frame",
                    (true, _) => "frames",
                };
                format!("The {what} {} can {}", join(parts), join(&ways))
            })
            .collect();
        // Nothing but a fixture or a joint with a shell can hold beams.
        let what = if said.iter().all(|(_, is_frame, _)| *is_frame) {
            "a fixture"
        } else {
            "a fixture, a joint or a connector"
        };
        Some(format!(
            "{} \u{2014} add {what} that stops it.",
            lines.join(". ")
        ))
    }
}
