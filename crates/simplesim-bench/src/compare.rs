//! Same results before and after a change: every quantity of two benchmark reports side
//! by side (`simplesim-bench compare before.json after.json [--max-relative X]`). For speed
//! work, which must not move a result beyond round-off, and for changes the owner accepted
//! that may move results a little (inside their bands).
//!
//! Compared: every run (case, element, mesh size): mesh size, node / element / unknown
//! counts, failure, force balance; every measure: value, error, reference, source and
//! component; every gate: gated, passed and each check's name (which holds the band),
//! result and detail; every draft-against-high-quality row. Not compared: `info` (date,
//! commit and machine of the run, which differ by nature), `speed` and the run times
//! (times differ from run to run).

use crate::gate::MeasureGate;
use crate::run::{Report, RunRecord};

/// One number that differs between the two reports.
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
    /// Numbers compared (mesh counts, measured values and errors, force balances, draft
    /// and high quality values).
    pub compared: usize,
    /// Numbers that are not exactly equal, largest relative change first.
    pub changes: Vec<Change>,
    /// Gate check details (texts such as "error 0.5410 %") that differ. They follow the
    /// numbers, so they are accepted with `--max-relative`, not without.
    pub details: Vec<String>,
    /// Differences that are never accepted: a run, measure, gate or row in one report only
    /// or twice in one; another mesh size, node, element or unknown count; a run that
    /// failed in one only; another reference value, source or component; a gate switched
    /// between gated and not gated, another band (check name), or a gate or check result
    /// that differs.
    pub problems: Vec<String>,
}

impl Comparison {
    /// The largest relative change (0 when every number is equal).
    pub fn largest(&self) -> f64 {
        self.changes.first().map_or(0.0, |c| c.relative)
    }

    /// True when there is no problem and every number is within `max_relative` (0: every
    /// number and detail equal to the bit).
    pub fn passes(&self, max_relative: f64) -> bool {
        self.problems.is_empty()
            && self.changes.iter().all(|c| c.relative <= max_relative)
            && (max_relative > 0.0 || (self.changes.is_empty() && self.details.is_empty()))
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
        if self.changes.len() > limit {
            out.push_str(&format!("  ... and {} more\n", self.changes.len() - limit));
        }
        if !self.details.is_empty() {
            out.push_str(&format!(
                "{} gate check details differ (they follow the numbers):\n",
                self.details.len()
            ));
            for d in self.details.iter().take(limit) {
                out.push_str(&format!("  {d}\n"));
            }
            if self.details.len() > limit {
                out.push_str(&format!("  ... and {} more\n", self.details.len() - limit));
            }
        }
        if self.problems.is_empty() {
            out.push_str("Same runs, counts, references, bands and gate results in both.\n");
        } else {
            for p in &self.problems {
                out.push_str(&format!("  Not the same: {p}\n"));
            }
        }
        out
    }

    fn number(&mut self, what: String, a: f64, b: f64) {
        self.compared += 1;
        if a.to_bits() != b.to_bits() {
            self.changes.push(Change {
                what,
                before: a,
                after: b,
                relative: relative(a, b),
            });
        }
    }

    fn optional(&mut self, what: String, a: Option<f64>, b: Option<f64>) {
        match (a, b) {
            (Some(x), Some(y)) => self.number(what, x, y),
            (None, None) => {}
            _ => self
                .problems
                .push(format!("{what}: a number in one report only")),
        }
    }
}

fn relative(a: f64, b: f64) -> f64 {
    let scale = a.abs().max(b.abs());
    if a == b || scale == 0.0 {
        0.0
    } else if !scale.is_finite() || (a - b).is_nan() {
        f64::INFINITY
    } else {
        (a - b).abs() / scale
    }
}

fn label(r: &RunRecord) -> String {
    format!("{} {} {}", r.case, r.element, r.size.name())
}

/// Pairs the items of `before` and `after` by `key`. A key that is in one list only, or
/// more than once in either, is a problem (named with `what`); the pairs are the keys
/// found exactly once in each, in the order of `after`.
fn pair<'a, T, K: PartialEq + std::fmt::Debug>(
    before: &'a [T],
    after: &'a [T],
    key: impl Fn(&T) -> K,
    what: &str,
    problems: &mut Vec<String>,
) -> Vec<(&'a T, &'a T)> {
    let count = |list: &[T], k: &K| list.iter().filter(|x| key(x) == *k).count();
    let mut seen: Vec<K> = Vec::new();
    for b in before {
        let k = key(b);
        if seen.contains(&k) {
            continue;
        }
        match (count(before, &k), count(after, &k)) {
            (_, 0) => problems.push(format!("{what} {k:?} is only in the first report")),
            (1, 1) => {}
            (nb, na) => problems.push(format!(
                "{what} {k:?} is there {nb} times in the first report and {na} times in the \
                 second"
            )),
        }
        seen.push(k);
    }
    let mut pairs = Vec::new();
    for a in after {
        let k = key(a);
        if seen.contains(&k) {
            if let (1, 1) = (count(before, &k), count(after, &k))
                && let Some(b) = before.iter().find(|b| key(b) == k)
            {
                pairs.push((b, a));
            }
            continue;
        }
        let n = count(after, &k);
        problems.push(if n == 1 {
            format!("{what} {k:?} is only in the second report")
        } else {
            format!("{what} {k:?} is only in the second report, {n} times")
        });
        seen.push(k);
    }
    pairs
}

/// Compares two benchmark reports (see the module documentation for what is compared).
pub fn compare(before: &Report, after: &Report) -> Comparison {
    let mut out = Comparison::default();
    let mut problems = Vec::new();
    let runs = pair(
        &before.records,
        &after.records,
        |r| (r.case.clone(), r.element.clone(), r.size),
        "run",
        &mut problems,
    );
    for (b, a) in runs {
        let name = label(a);
        if a.size_mm != b.size_mm
            || a.nodes != b.nodes
            || a.elements != b.elements
            || a.equations != b.equations
        {
            problems.push(format!(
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
            problems.push(format!(
                "{name}: failure {:?} before, {:?} after",
                b.failure, a.failure
            ));
        }
        out.optional(
            format!("{name}: force balance"),
            b.force_balance_error,
            a.force_balance_error,
        );
        let measures = pair(
            &b.measures,
            &a.measures,
            |m| m.name.clone(),
            &format!("{name}: measure"),
            &mut problems,
        );
        for (mb, m) in measures {
            let what = format!("{name}: {}", m.name);
            out.optional(what.clone(), mb.value, m.value);
            out.optional(format!("{what} (error)"), mb.error, m.error);
            if mb.reference.to_bits() != m.reference.to_bits() {
                problems.push(format!(
                    "{what}: reference value {:e} before, {:e} after",
                    mb.reference, m.reference
                ));
            }
            if mb.source != m.source {
                problems.push(format!("{what}: the source of the reference differs"));
            }
            if mb.component != m.component {
                problems.push(format!(
                    "{what}: component {:?} before, {:?} after",
                    mb.component, m.component
                ));
            }
        }
    }
    let gates = pair(
        &before.gates,
        &after.gates,
        |g: &MeasureGate| (g.case.clone(), g.measure.clone()),
        "gate",
        &mut problems,
    );
    for (gb, g) in gates {
        let what = format!("gate {} / {}", g.case, g.measure);
        if gb.gated != g.gated {
            problems.push(format!(
                "{what}: gated {} before, {} after",
                gb.gated, g.gated
            ));
        }
        if gb.passed != g.passed {
            problems.push(format!(
                "{what}: passed {} before, {} after",
                gb.passed, g.passed
            ));
        }
        if gb.checks.len() != g.checks.len() {
            problems.push(format!(
                "{what}: {} checks before, {} after",
                gb.checks.len(),
                g.checks.len()
            ));
        }
        for (cb, c) in gb.checks.iter().zip(&g.checks) {
            if cb.name != c.name {
                problems.push(format!(
                    "{what}: check '{}' before, '{}' after",
                    cb.name, c.name
                ));
            } else if cb.passed != c.passed {
                problems.push(format!(
                    "{what}: check '{}' passed {} before, {} after",
                    c.name, cb.passed, c.passed
                ));
            }
            if cb.detail != c.detail {
                out.details.push(format!(
                    "{what}: '{}': {} -> {}",
                    c.name, cb.detail, c.detail
                ));
            }
        }
    }
    let rows = pair(
        &before.draft_vs_high,
        &after.draft_vs_high,
        |d| (d.case.clone(), d.measure.clone()),
        "draft against high quality row",
        &mut problems,
    );
    for (db, d) in rows {
        let what = format!("draft against high quality {} / {}", d.case, d.measure);
        if db.unit != d.unit {
            problems.push(format!("{what}: unit {} before, {} after", db.unit, d.unit));
        }
        out.number(format!("{what}: draft"), db.draft, d.draft);
        out.number(format!("{what}: high quality"), db.high, d.high);
    }
    out.problems = problems;
    out.changes
        .sort_by(|x, y| y.relative.total_cmp(&x.relative));
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::case::Component;
    use crate::gate::GateCheck;
    use crate::run::{DraftVsHigh, MeasureResult, SizeLabel};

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
                source: "Gere & Goodno".into(),
                error: Some(relative(value, 0.05)),
            }],
            failure: None,
        }
    }

    fn gate() -> MeasureGate {
        MeasureGate {
            case: "bar".into(),
            measure: "stretch".into(),
            gated: true,
            checks: vec![GateCheck {
                name: "fine mesh within 1.0000 %".into(),
                passed: true,
                detail: "error 0.0000 %".into(),
            }],
            passed: true,
        }
    }

    fn report(records: Vec<RunRecord>) -> Report {
        Report {
            schema_version: crate::run::SCHEMA_VERSION,
            level: crate::case::Level::Pr,
            simplesim_version: String::new(),
            records,
            gates: vec![gate()],
            info: None,
            speed: Vec::new(),
            draft_vs_high: vec![DraftVsHigh {
                case: "bracket".into(),
                measure: "peak".into(),
                unit: "MPa".into(),
                draft: 40.0,
                high: 50.0,
            }],
        }
    }

    #[test]
    fn equal_reports_have_no_change() {
        let a = report(vec![record(0.05, 10)]);
        let c = compare(&a, &a.clone());
        // Force balance, value, error, draft, high.
        assert_eq!(c.compared, 5);
        assert!(c.changes.is_empty() && c.problems.is_empty() && c.details.is_empty());
        assert_eq!(c.largest(), 0.0);
        assert!(c.passes(0.0));
    }

    #[test]
    fn a_value_that_moves_is_listed_with_its_relative_change() {
        let mut later = record(0.05 * (1.0 + 1e-13), 10);
        later.mesh_seconds = 9.0; // timings are not compared
        let c = compare(&report(vec![record(0.05, 10)]), &report(vec![later]));
        assert_eq!(c.changes.len(), 2, "value and error: {:?}", c.changes);
        assert!(c.problems.is_empty());
        assert!(c.text(5).contains("bar Tet10 coarse: stretch"));
        // Not bit for bit; accepted only within a limit above the change.
        assert!(!c.passes(0.0));
        assert!(!c.passes(1e-16));
        assert!(c.passes(1.0));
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
        assert!(!c.passes(1.0));
    }

    #[test]
    fn a_changed_reference_value_is_a_problem() {
        let mut later = record(0.05, 10);
        later.measures[0].reference = 0.051;
        let c = compare(
            &report(vec![record(0.05, 10)]),
            &report(vec![later.clone()]),
        );
        assert!(
            c.problems.iter().any(|p| p.contains("reference value")),
            "{:?}",
            c.problems
        );
        assert!(!c.passes(1.0));
        later.measures[0].reference = 0.05;
        later.measures[0].source = "another book".into();
        later.measures[0].component = Component::Uy;
        let c = compare(&report(vec![record(0.05, 10)]), &report(vec![later]));
        assert_eq!(c.problems.len(), 2, "{:?}", c.problems);
    }

    #[test]
    fn a_changed_band_is_a_problem() {
        let before = report(vec![record(0.05, 10)]);
        let mut after = before.clone();
        after.gates[0].checks[0].name = "fine mesh within 2.0000 %".into();
        let c = compare(&before, &after);
        assert_eq!(c.problems.len(), 1, "{:?}", c.problems);
        assert!(!c.passes(1.0));
        // A detail that follows a moved number is not a problem, but not bit for bit.
        let mut after = before.clone();
        after.gates[0].checks[0].detail = "error 0.0001 %".into();
        let c = compare(&before, &after);
        assert!(c.problems.is_empty());
        assert_eq!(c.details.len(), 1);
        assert!(!c.passes(0.0));
        assert!(c.passes(1e-3));
    }

    #[test]
    fn a_gate_dropped_to_ungated_is_a_problem() {
        let before = report(vec![record(0.05, 10)]);
        let mut after = before.clone();
        after.gates[0].gated = false;
        let c = compare(&before, &after);
        assert!(
            c.problems
                .iter()
                .any(|p| p.contains("gated true before, false after")),
            "{:?}",
            c.problems
        );
    }

    #[test]
    fn a_duplicated_gate_or_run_is_a_problem() {
        let before = report(vec![record(0.05, 10)]);
        let mut after = before.clone();
        let mut failing = gate();
        failing.passed = false;
        after.gates.push(failing);
        let c = compare(&before, &after);
        assert!(
            c.problems
                .iter()
                .any(|p| p.contains("2 times in the second")),
            "{:?}",
            c.problems
        );
        let after = report(vec![record(0.05, 10), record(0.05, 10)]);
        let c = compare(&before, &after);
        assert_eq!(c.problems.len(), 1, "{:?}", c.problems);
    }

    #[test]
    fn draft_and_high_quality_values_are_compared() {
        let before = report(vec![record(0.05, 10)]);
        let mut after = before.clone();
        after.draft_vs_high[0].high = 51.0;
        let c = compare(&before, &after);
        assert_eq!(c.changes.len(), 1);
        after.draft_vs_high[0].unit = "mm".into();
        assert_eq!(compare(&before, &after).problems.len(), 1);
    }
}
