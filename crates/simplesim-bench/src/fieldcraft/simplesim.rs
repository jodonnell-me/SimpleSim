//! SimpleSim's side of the comparison: the same project the app builds, meshed with
//! Tet10 at a chosen element size and solved, timed as mesh plus solve.

use super::{RawRun, Runner};
use crate::case::Case;
use crate::run::{Prepared, SizeLabel, prepare, run_once};
use simplesim_core::ElementOrder;

/// How many times each size is run; the minimum time is kept.
pub const REPEATS: usize = 2;

/// Runs one measure of a [`Case`] at any element size.
pub struct SimpleSimRunner {
    case: Case,
    prepared: Prepared,
    /// The measures whose values are averaged (one, or the four tip corners).
    measures: Vec<usize>,
    /// Runs per size (the minimum time is kept); one for the reference run.
    pub repeats: usize,
}

impl SimpleSimRunner {
    /// Builds the project of `case` (through the same commands as the app). The quantity
    /// read is the mean of the measures at indices `measures`.
    pub fn new(case: &Case, measures: Vec<usize>) -> Result<SimpleSimRunner, String> {
        if measures.is_empty() || measures.iter().any(|&m| m >= case.measures.len()) {
            return Err(format!("case '{}' has no such measure", case.name));
        }
        let prepared = prepare(case).map_err(|e| e.to_string())?;
        Ok(SimpleSimRunner {
            case: case.clone(),
            prepared,
            measures,
            repeats: REPEATS,
        })
    }
}

impl Runner for SimpleSimRunner {
    fn run(&mut self, size_mm: f64) -> Result<RawRun, String> {
        // The runner takes its mesh size from the case; give it this one for all three.
        self.case.sizes = [size_mm; 3];
        // Two runs; the faster mesh time and the faster solve time are kept (noise on a
        // shared machine only ever adds time). The value is the same in both.
        let mut best: Option<(f64, f64)> = None;
        let mut record = None;
        for _ in 0..self.repeats.max(1) {
            let r = run_once(
                &self.case,
                &mut self.prepared,
                ElementOrder::Quadratic,
                SizeLabel::Coarse,
            );
            if let Some(why) = r.failure {
                return Err(why);
            }
            best = Some(best.map_or((r.mesh_seconds, r.solve_seconds), |(m, s)| {
                (m.min(r.mesh_seconds), s.min(r.solve_seconds))
            }));
            record = Some(r);
        }
        let (Some(mut record), Some((mesh_seconds, solve_seconds))) = (record, best) else {
            return Err("no run was made".into());
        };
        record.mesh_seconds = mesh_seconds;
        record.solve_seconds = solve_seconds;
        let mut sum = 0.0;
        for &i in &self.measures {
            sum += record
                .measures
                .get(i)
                .and_then(|m| m.value)
                .ok_or("the quantity could not be read")?;
        }
        let value = sum / self.measures.len() as f64;
        Ok(RawRun {
            nodes: record.nodes,
            equations: record.equations,
            mesh_seconds: record.mesh_seconds,
            solve_seconds: record.solve_seconds,
            value,
        })
    }
}
