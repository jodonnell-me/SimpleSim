//! Same results before and after a change: every quantity of two benchmark reports side
//! by side (`simplesim-bench compare before.json after.json`). For speed work, which must
//! not move a result beyond round-off.

use crate::run::{Report, RunRecord};

/// One quantity that differs between the two reports.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Which run and quantity ("bar Tet10 coarse: end stretch (UX)").
    pub what: String,
    /// Value before.
    pub before: f64,
    /// Value after.
    pub after: f64,
    /// `|after - before| / max(|before|, |after|)` (0 when both are 0).
    pub relative: f64,
}

/// What [`compare`] found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Comparison {
    /// Numbers compared (mesh counts, measured values, force balances).
    pub compared: usize,
    /// Quantities that are not exactly equal, largest relative change first.
    pub changes: Vec<Change>,
    /// Differences that are not numbers: a run, measure or gate in one report only, a
    /// different mesh size, node, element or equation count, a run that failed in one
    /// only, a gate that passes in one only.
    pub problems: Vec<String>,
}

impl Comparison {
    /// The largest relative change (0 when every number is equal).
    pub fn largest(&self) -> f64 {
        self.changes.first().map_or(0.0, |c| c.relative)
    }

    /// The comparison in plain words, with the largest changes (at most `limit`).
    pub fn text(&self, limit: usize) -> String {
        let mut out = format!(
            "{} numbers compared; {} differ; largest relative change {:.3e}.\n",
            self.compared,
            self.changes.len(),
            self.largest()
        );
        for c in self.changes.iter().take(limit) {
            out.push_str(&format!(
                "  {}: {:.17e} -> {:.17e} (relative {:.3e})\n",
                c.what, c.before, c.after, c.relative
            ));
        }
        if self.problems.is_empty() {
            out.push_str("Same runs, counts and gate results in both.\n");
        } else {
            for p in &self.problems {
                out.push_str(&format!("  Not the same: {p}\n"));
            }
        }
        out
    }
}

fn relative(a: f64, b: f64) -> f64 {
    let scale = a.abs().max(b.abs());
    if a == b || scale == 0.0 {
        0.0
    } else {
        (a - b).abs() / scale
    }
}

fn label(r: &RunRecord) -> String {
    format!("{} {} {}", r.case, r.element, r.size.name())
}

/// Compares every record of `after` with the record of the same case, element and size in
/// `before`: mesh size and counts, failure, force balance and each measured value; and every
/// gate's result. Timings are not compared.
pub fn compare(before: &Report, after: &Report) -> Comparison {
    let mut out = Comparison::default();
    let number = |out: &mut Comparison, what: String, a: f64, b: f64| {
        out.compared += 1;
        if a.to_bits() != b.to_bits() {
            out.changes.push(Change {
                what,
                before: a,
                after: b,
                relative: relative(a, b),
            });
        }
    };
    for b in &before.records {
        let found = after
            .records
            .iter()
            .any(|a| a.case == b.case && a.element == b.element && a.size == b.size);
        if !found {
            out.problems
                .push(format!("{} is only in the first report", label(b)));
        }
    }
    for a in &after.records {
        let name = label(a);
        let Some(b) = before
            .records
            .iter()
            .find(|b| b.case == a.case && b.element == a.element && b.size == a.size)
        else {
            out.problems
                .push(format!("{name} is only in the second report"));
            continue;
        };
        if a.size_mm != b.size_mm
            || a.nodes != b.nodes
            || a.elements != b.elements
            || a.equations != b.equations
        {
            out.problems.push(format!(
                "{name}: mesh {:?} mm, {} nodes, {} elements, {} unknowns before; {:?} mm, {} \
                 nodes, {} elements, {} unknowns after",
                b.size_mm,
                b.nodes,
                b.elements,
                b.equations,
                a.size_mm,
                a.nodes,
                a.elements,
                a.equations
            ));
        }
        if a.failure != b.failure {
            out.problems.push(format!(
                "{name}: failure {:?} before, {:?} after",
                b.failure, a.failure
            ));
        }
        match (b.force_balance_error, a.force_balance_error) {
            (Some(x), Some(y)) => number(&mut out, format!("{name}: force balance"), x, y),
            (None, None) => {}
            _ => out
                .problems
                .push(format!("{name}: force balance in one report only")),
        }
        for m in &a.measures {
            let Some(mb) = b.measures.iter().find(|mb| mb.name == m.name) else {
                out.problems
                    .push(format!("{name}: '{}' is only in the second report", m.name));
                continue;
            };
            match (mb.value, m.value) {
                (Some(x), Some(y)) => number(&mut out, format!("{name}: {}", m.name), x, y),
                (None, None) => {}
                _ => out.problems.push(format!(
                    "{name}: '{}' has a value in one report only",
                    m.name
                )),
            }
        }
        if a.measures.len() != b.measures.len() {
            out.problems.push(format!(
                "{name}: {} measures before, {} after",
                b.measures.len(),
                a.measures.len()
            ));
        }
    }
    for g in &after.gates {
        match before
            .gates
            .iter()
            .find(|gb| gb.case == g.case && gb.measure == g.measure)
        {
            Some(gb) if gb.passed != g.passed => out.problems.push(format!(
                "gate {} / {}: passed {} before, {} after",
                g.case, g.measure, gb.passed, g.passed
            )),
            Some(_) => {}
            None => out.problems.push(format!(
                "gate {} / {} is only in the second report",
                g.case, g.measure
            )),
        }
    }
    if before.gates.len() != after.gates.len() {
        out.problems.push(format!(
            "{} gates before, {} after",
            before.gates.len(),
            after.gates.len()
        ));
    }
    out.changes
        .sort_by(|x, y| y.relative.total_cmp(&x.relative));
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::case::Component;
    use crate::run::{MeasureResult, SizeLabel};

    fn record(value: f64, nodes: usize) -> RunRecord {
        RunRecord {
            case: "bar".into(),
            element: "Tet10".into(),
            size: SizeLabel::Coarse,
            size_mm: Some(2.0),
            nodes,
            elements: 4,
            equations: 3 * nodes,
            mesh_seconds: 1.0,
            solve_seconds: 1.0,
            force_balance_error: Some(1e-12),
            measures: vec![MeasureResult {
                name: "stretch".into(),
                component: Component::Ux,
                value: Some(value),
                reference: 0.05,
                source: String::new(),
                error: None,
            }],
            failure: None,
        }
    }

    fn report(records: Vec<RunRecord>) -> Report {
        Report {
            schema_version: crate::run::SCHEMA_VERSION,
            level: crate::case::Level::Pr,
            simplesim_version: String::new(),
            records,
            gates: Vec::new(),
            info: None,
            speed: Vec::new(),
            draft_vs_high: Vec::new(),
        }
    }

    #[test]
    fn equal_reports_have_no_change() {
        let a = report(vec![record(0.05, 10)]);
        let c = compare(&a, &a.clone());
        assert_eq!(c.compared, 2);
        assert!(c.changes.is_empty() && c.problems.is_empty());
        assert_eq!(c.largest(), 0.0);
    }

    #[test]
    fn a_value_that_moves_is_listed_with_its_relative_change() {
        let mut later = record(0.05, 10);
        later.measures[0].value = Some(0.05 * (1.0 + 1e-13));
        later.mesh_seconds = 9.0; // timings are not compared
        let c = compare(&report(vec![record(0.05, 10)]), &report(vec![later]));
        assert_eq!(c.changes.len(), 1);
        assert!((c.largest() - 1e-13).abs() < 1e-15, "{}", c.largest());
        assert!(c.problems.is_empty());
        assert!(c.text(5).contains("bar Tet10 coarse: stretch"));
    }

    #[test]
    fn another_mesh_or_a_missing_run_is_a_problem() {
        let c = compare(
            &report(vec![record(0.05, 10)]),
            &report(vec![record(0.05, 11)]),
        );
        assert_eq!(c.problems.len(), 1, "{:?}", c.problems);
        let c = compare(&report(vec![record(0.05, 10)]), &report(Vec::new()));
        assert_eq!(c.problems.len(), 1, "{:?}", c.problems);
    }
}
