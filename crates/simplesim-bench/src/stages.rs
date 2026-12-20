//! Where the time of one run goes: the stage timings of `simplesim_core::timing` for a
//! speed model or a benchmark case, as a Markdown table (`simplesim-bench stages`).
//!
//! Measuring only: the runs are the same as `speed-one` and `run`, with the stage clock on.

use crate::cases;
use crate::run::{SizeLabel, prepare, run_once};
use simplesim_core::ElementOrder;
use simplesim_core::timing;

/// The stage timings of one run.
#[derive(Debug, Clone, PartialEq)]
pub struct StageTimes {
    /// What was run ("bracket Tet10 medium").
    pub title: String,
    /// Unknowns (equations) of the run.
    pub equations: usize,
    /// `(stage, seconds)`, in the order the stages ended.
    pub stages: Vec<(String, f64)>,
}

impl StageTimes {
    /// Keeps the smaller time of each stage of `self` and `other` (best of several runs);
    /// stages only `other` has are added at the end.
    pub fn best_of(mut self, other: &StageTimes) -> StageTimes {
        for (name, s) in &other.stages {
            match self.stages.iter_mut().find(|(n, _)| n == name) {
                Some(entry) => entry.1 = entry.1.min(*s),
                None => self.stages.push((name.clone(), *s)),
            }
        }
        self
    }
}

fn collected() -> Vec<(String, f64)> {
    timing::finish()
        .into_iter()
        .map(|(n, s)| (n.to_string(), s))
        .collect()
}

/// Stage timings of the speed model `name` at size index `index` (Tet10), as
/// [`crate::speed::measure`] runs it.
pub fn speed_model(name: &str, index: usize) -> Result<StageTimes, String> {
    timing::start();
    let record = crate::speed::measure(name, index);
    let stages = collected();
    let record = record?;
    Ok(StageTimes {
        title: format!("{} {} {}", record.case, record.element, record.size.name()),
        equations: record.equations,
        stages,
    })
}

/// Stage timings of the benchmark case `name` at `size` and `order`, as the benchmark
/// run makes it (set-up included).
pub fn case(name: &str, size: SizeLabel, order: ElementOrder) -> Result<StageTimes, String> {
    let case = cases::all()
        .into_iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("There is no case called '{name}'."))?;
    timing::start();
    let result = (|| {
        let mut prep = timing::time("set-up: read the part and build the project", || {
            prepare(&case)
        })
        .map_err(|e| e.to_string())?;
        let record = run_once(&case, &mut prep, order, size);
        match record.failure {
            Some(why) => Err(why),
            None => Ok(record),
        }
    })();
    let stages = collected();
    let record = result?;
    Ok(StageTimes {
        title: format!("{} {} {}", record.case, record.element, size.name()),
        equations: record.equations,
        stages,
    })
}

/// A Markdown table: one row per stage (in the order first seen), one column of seconds
/// per run. A run without a stage shows "–".
pub fn table(runs: &[StageTimes]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for r in runs {
        for (n, _) in &r.stages {
            if !names.contains(&n.as_str()) {
                names.push(n);
            }
        }
    }
    let mut out = String::from("| Stage |");
    for r in runs {
        out.push_str(&format!(" {} ({} unknowns) |", r.title, r.equations));
    }
    out.push_str("\n|---|");
    for _ in runs {
        out.push_str("---:|");
    }
    out.push('\n');
    for name in names {
        out.push_str(&format!("| {name} |"));
        for r in runs {
            match r.stages.iter().find(|(n, _)| n == name) {
                Some((_, s)) => out.push_str(&format!(" {s:.3} s |")),
                None => out.push_str(" – |"),
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(title: &str, stages: &[(&str, f64)]) -> StageTimes {
        StageTimes {
            title: title.into(),
            equations: 12,
            stages: stages.iter().map(|(n, s)| (n.to_string(), *s)).collect(),
        }
    }

    #[test]
    fn best_of_keeps_the_smaller_time_of_each_stage() {
        let a = times("a", &[("mesh", 2.0), ("solve", 1.0)]);
        let b = times("a", &[("mesh", 1.5), ("solve", 3.0), ("draw", 0.5)]);
        let best = a.best_of(&b);
        assert_eq!(best.stages[0], ("mesh".to_string(), 1.5));
        assert_eq!(best.stages[1], ("solve".to_string(), 1.0));
        assert_eq!(best.stages[2], ("draw".to_string(), 0.5));
    }

    #[test]
    fn the_table_has_a_row_per_stage_and_a_column_per_run() {
        let t = table(&[
            times("bracket", &[("mesh", 2.0), ("solve", 1.0)]),
            times("plate", &[("solve", 0.25)]),
        ]);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(
            lines[0],
            "| Stage | bracket (12 unknowns) | plate (12 unknowns) |"
        );
        assert_eq!(lines[2], "| mesh | 2.000 s | – |");
        assert_eq!(lines[3], "| solve | 1.000 s | 0.250 s |");
    }

    #[test]
    fn a_small_case_reports_its_stages() {
        if !simplesim_mesh::is_available() {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
                "Gmsh is required but was not found"
            );
            return;
        }
        let t = case("bar", SizeLabel::Coarse, ElementOrder::Quadratic).unwrap_or_else(|e| {
            panic!("the bar case runs: {e}");
        });
        let names: Vec<&str> = t.stages.iter().map(|(n, _)| n.as_str()).collect();
        for want in [
            "set-up: read the part and build the project",
            "mesh: Gmsh generate",
            "mesh: convert to our mesh",
            "solve: element matrices",
            "solve: numeric factorisation (all cores)",
            "recover: element stresses and internal forces",
            "total: meshing",
            "total: solve and stresses",
        ] {
            assert!(names.contains(&want), "{want} is missing from {names:?}");
        }
        assert!(t.equations > 0);
        assert!(!timing::is_on(), "collection is off again after the run");
    }
}
