//! SimpleSim's side of the comparison: the same project the app builds, meshed with
//! Tet10 at a chosen element size and solved, timed as mesh plus solve.

use super::{RawRun, Runner};
use crate::case::Case;
use crate::run::{Prepared, SizeLabel, prepare, run_once};
use simplesim_core::ElementOrder;

/// Runs one measure of a [`Case`] at any element size.
pub struct SimpleSimRunner {
    case: Case,
    prepared: Prepared,
    /// The measures whose values are averaged (one, or the four tip corners).
    measures: Vec<usize>,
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
        })
    }
}

impl Runner for SimpleSimRunner {
    fn run(&mut self, size_mm: f64) -> Result<RawRun, String> {
        // The runner takes its mesh size from the case; give it this one for all three.
        self.case.sizes = [size_mm; 3];
        let record = run_once(
            &self.case,
            &mut self.prepared,
            ElementOrder::Quadratic,
            SizeLabel::Coarse,
        );
        if let Some(why) = record.failure {
            return Err(why);
        }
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
