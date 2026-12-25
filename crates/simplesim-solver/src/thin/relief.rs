//! Shells and frames without enough fixtures: the loads of their inertia and soft springs. The
//! methods are those of [`crate::free_parts`]; the turning nodes take part in both.

use super::{AXES, Thin};
use crate::connectors::small_solve;
use crate::coupling::cross;
use crate::free_parts::{Relief, hold_points_3d};
use crate::solve::SolveError;
use crate::springs::Spring;
use crate::surface::{norm, sub};
use simplesim_core::Study;
use simplesim_core::run::{Point, bounds_of};

impl Thin<'_> {
    /// Force and moment about `c` of nodal forces and moments.
    fn resultant(&self, f: &[f64], c: Point) -> [f64; 6] {
        let mut out = [0.0; 6];
        let n = self.points.len();
        for (i, v) in f.chunks(3).enumerate() {
            let v = [v[0], v[1], v[2]];
            let m = if i < n {
                (0..3).for_each(|k| out[k] += v[k]);
                cross(sub(self.points[i], c), v)
            } else {
                v
            };
            (0..3).for_each(|k| out[3 + k] += m[k]);
        }
        out
    }

    /// The loads of a force per mass that is linear in the place, on all shells and beams.
    fn mass_load(
        &mut self,
        per_mass: &dyn Fn(Point) -> Point,
        f: &mut [f64],
    ) -> Result<(), SolveError> {
        for s in &self.shells {
            let rho = s.material.density;
            for e in s.elements.clone() {
                let own = self
                    .element(s, e, false)?
                    .body_force(|x| per_mass(x).map(|a| rho * a));
                self.put(f, &self.mesh.shells.nodes_of(e), &own);
            }
        }
        for i in 0..self.frames.len() {
            let rho = self.frames[i].material.density;
            for r in self.frames[i].rods.clone() {
                self.add_linear_load(i, r, &|x| per_mass(x).map(|a| rho * a), f);
            }
        }
        Ok(())
    }

    /// Inertia relief: the loads −ρ (a + α × (x − c)) that balance the nodal loads `f`, and six
    /// supports that hold the part or frame without any force.
    ///
    /// The six accelerations (a, α) follow from M (a, α) = the force and moment of `f`, where the
    /// columns of M are the force and moment of the very same nodal loads for one unit of each. So
    /// the sum is in balance to round-off, whatever the elements make of a body force.
    pub fn inertia_relief(&mut self, study: &Study, f: &[f64]) -> Result<Relief, SolveError> {
        // Whether everything is joined is checked by the caller.
        if !self.mesh.tets.is_empty() {
            return Err(SolveError::NotSupported(format!(
                "Inertia relief does not work yet for solids together with shells or beams, and \
                 study '{}' has both. Add fixtures, or put each in a study of its own.",
                study.name
            )));
        }
        let (lo, hi) = bounds_of(&self.points).unwrap_or(([0.0; 3], [1.0; 3]));
        let size = norm(sub(hi, lo));
        let c: Point = std::array::from_fn(|k| 0.5 * (lo[k] + hi[k]));
        // Loads leave their mark on the beams; the six trials must not.
        let lines: Vec<Point> = self.rods.iter().map(|r| r.line).collect();
        let field = |q: [f64; 6]| {
            move |x: Point| {
                let spin = cross([q[3], q[4], q[5]], sub(x, c));
                std::array::from_fn(|k| -(q[k] + spin[k]))
            }
        };
        let mut m = vec![0.0; 36];
        // Turns count times the size, so that all six are alike.
        let unit = |k: usize| if k < 3 { 1.0 } else { 1.0 / size };
        for k in 0..6 {
            let mut q = [0.0; 6];
            q[k] = unit(k);
            let mut own = vec![0.0; f.len()];
            self.mass_load(&field(q), &mut own)?;
            for (i, v) in self.resultant(&own, c).into_iter().enumerate() {
                m[6 * i + k] = v * unit(i);
            }
        }
        for (r, line) in self.rods.iter_mut().zip(lines) {
            r.line = line;
        }
        let applied = self.resultant(f, c);
        let mut q: Vec<f64> = (0..6).map(|i| -applied[i] * unit(i)).collect();
        let mass = -m[0];
        small_solve(&mut m, 6, &mut q, 1).ok_or_else(|| {
            SolveError::Numerical("the mass of the shell or beams could not be found.".into())
        })?;
        let q: [f64; 6] = std::array::from_fn(|k| q[k] * unit(k));
        let mut loads = vec![0.0; f.len()];
        self.mass_load(&field(q), &mut loads)?;
        // At the centre of mass: the whole force over the mass.
        let acceleration = std::array::from_fn(|k| applied[k] / mass);
        Ok(Relief {
            loads,
            holds: self.holds(c)?,
            acceleration,
            angular: [q[3], q[4], q[5]],
        })
    }

    /// Six supports that hold everything and no more: as for solids at three nodes; for beams in one
    /// line, which have no third node, all movements and turns at one end.
    fn holds(&self, c: Point) -> Result<Vec<(usize, Point)>, SolveError> {
        if let Ok(holds) = hold_points_3d(&self.points, self.turning.iter().copied(), c) {
            return Ok(holds);
        }
        // An end that is not a hinge: a hinge would leave the beam free to turn.
        let stiff = |r: &super::frames::Rod| (0..2).find(|k| !r.hinges[*k]).map(|k| r.nodes[k]);
        let node = (self.rods.iter().find_map(stiff)).ok_or(SolveError::FreeToMove)?;
        Ok((AXES.iter())
            .flat_map(|e| [(node, *e), (self.turn(node), *e)])
            .collect())
    }

    /// The scale of the soft springs (N/mm), as E × size L for a solid: E t²/L for sheets and
    /// E h³/L² for beams, with h = √(12 I/A). It goes with how easily they bend, and not with how stiff
    /// they are along themselves, or the springs of a thin sheet would carry the load.
    pub fn soft_scale(&self, size: f64) -> Option<f64> {
        let shells = self.shells.iter().map(|s| {
            let faces = &self.mesh.shells.faces;
            let t = (faces.iter())
                .filter(|f| s.elements.contains(&f.elements.start))
                .map(|f| f.thickness)
                .fold(f64::INFINITY, f64::min);
            s.material.youngs_modulus * t * t / size
        });
        let frames = self.frames.iter().flat_map(|f| {
            f.sections.iter().map(|s| {
                let least = s.values.principal().smallest;
                let h = (12.0 * least / s.values.area).sqrt();
                f.material.youngs_modulus * h.powi(3) / (size * size)
            })
        });
        shells.chain(frames).reduce(f64::min)
    }

    /// Soft springs against the turns: `k` (N/mm) on an arm of a tenth of the model.
    pub fn soft_turns(&self, k: f64, size: f64, owner: usize) -> Vec<Spring> {
        let k = k * (0.1 * size).powi(2);
        let n = self.points.len();
        (0..self.turning.len())
            .map(|i| Spring {
                nodes: vec![n + i],
                k: vec![k, 0.0, 0.0, 0.0, k, 0.0, 0.0, 0.0, k],
                owner,
            })
            .collect()
    }

    /// The largest turn of a node counts as a movement over the size of the model; anything
    /// absurd means that something can move freely.
    pub fn check_turns(&self, turns: &[f64]) -> Result<(), SolveError> {
        if turns.iter().any(|v| !v.is_finite() || v.abs() > 1000.0) {
            return Err(SolveError::FreeToMove);
        }
        Ok(())
    }
}
