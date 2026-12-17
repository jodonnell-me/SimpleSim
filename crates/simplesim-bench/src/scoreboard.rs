//! The scoreboard: the benchmark results as Markdown (`docs/SCOREBOARD.md`).
//!
//! It is written from the JSON reports only, so the same input always gives the same
//! file: rows are sorted by case and quantity, and nothing is read from the machine it
//! runs on. When several files are given, a later file's value replaces an earlier one
//! for the same case, quantity and mesh.

use crate::case::Component;
use crate::gate::MeasureGate;
use crate::run::{DraftVsHigh, Report, SizeLabel, SpeedRecord};
use crate::speed;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

fn size_index(size: SizeLabel) -> usize {
    match size {
        SizeLabel::Coarse => 0,
        SizeLabel::Medium => 1,
        SizeLabel::Fine => 2,
        SizeLabel::Auto => 3,
    }
}

fn size_words(size: SizeLabel) -> &'static str {
    match size {
        SizeLabel::Coarse => "coarse",
        SizeLabel::Medium => "medium",
        SizeLabel::Fine => "fine",
        SizeLabel::Auto => "automatic",
    }
}

/// The unit a component is reported in.
fn unit(component: Component) -> &'static str {
    match component {
        Component::Ux | Component::Uy | Component::Uz | Component::DisplacementMagnitude => "mm",
        _ => "MPa",
    }
}

/// A relative error as a percentage with two decimals, or "-" when there is none.
fn percent(error: Option<f64>) -> String {
    error.map_or("-".to_string(), |e| format!("{:.2} %", 100.0 * e))
}

/// Text for a table cell: a pipe would start a new column, so it is replaced.
fn cell(text: &str) -> String {
    text.replace('|', "/")
}

/// One measured quantity of one case, gathered from every record of every report.
#[derive(Debug, Default)]
struct Row {
    /// Component, reference and source, from the first record that has them.
    meta: Option<(Component, f64, String)>,
    /// Tet10 error at coarse, medium, fine and automatic size.
    tet10: [Option<f64>; 4],
    /// Tet4 error at the same four sizes (recorded, not gated).
    tet4: [Option<f64>; 4],
}

/// Renders the scoreboard for `reports` as Markdown, with no previous nightly run to compare
/// the speed section with.
pub fn render(reports: &[Report]) -> String {
    render_with_previous(reports, &[])
}

/// Renders the scoreboard for `reports` as Markdown. `previous` holds the speed records of
/// the previous nightly run: a speed run more than 15 % slower than its match there is
/// flagged (issue #45).
pub fn render_with_previous(reports: &[Report], previous: &[SpeedRecord]) -> String {
    let mut rows: BTreeMap<(String, String), Row> = BTreeMap::new();
    let mut gates: BTreeMap<(String, String), MeasureGate> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();
    let mut speed: Vec<SpeedRecord> = Vec::new();
    let mut draft: Vec<DraftVsHigh> = Vec::new();
    for report in reports {
        for r in &report.records {
            if let Some(why) = &r.failure {
                failures.push(format!(
                    "{} ({}, {} mesh): {}",
                    r.case,
                    r.element,
                    size_words(r.size),
                    why
                ));
            }
            for m in &r.measures {
                let row = rows.entry((r.case.clone(), m.name.clone())).or_default();
                row.meta
                    .get_or_insert((m.component, m.reference, m.source.clone()));
                let slot = size_index(r.size);
                match r.element.as_str() {
                    "Tet10" => row.tet10[slot] = m.error,
                    "Tet4" => row.tet4[slot] = m.error,
                    _ => {}
                }
            }
        }
        for g in &report.gates {
            gates.insert((g.case.clone(), g.measure.clone()), g.clone());
        }
        speed.extend(report.speed.iter().cloned());
        draft.extend(report.draft_vs_high.iter().cloned());
    }
    failures.sort();
    failures.dedup();

    let mut out = String::new();
    let _ = writeln!(out, "# SimpleSim benchmark scoreboard\n");
    let _ = writeln!(
        out,
        "_Generated automatically from the benchmark results by `simplesim-bench scoreboard`. Do not edit by hand._\n"
    );
    let _ = writeln!(
        out,
        "SimpleSim is checked against known answers: textbook formulas and published benchmark results, with the source of each reference shown. A gated quantity must stay inside its pass band (docs/BENCHMARKS.md). A tracked quantity is measured and shown, but not yet held to a band.\n"
    );
    write_run_information(&mut out, reports);
    write_summary(&mut out, &gates, failures.len());
    write_accuracy(&mut out, &rows, &gates);
    write_draft_mesh(&mut out, &rows);
    write_speed(&mut out, &mut speed, previous);
    write_draft_vs_high(&mut out, &mut draft);
    if !failures.is_empty() {
        let _ = writeln!(out, "## Runs that did not finish\n");
        let _ = writeln!(
            out,
            "These runs gave no result, so the values they should have shown are missing (\"-\").\n"
        );
        for f in &failures {
            let _ = writeln!(out, "- {}", cell(f));
        }
        out.push('\n');
    }
    out
}

/// Writes the scoreboard for `reports` to `path`, without a previous run (see [`render`]).
pub fn write(reports: &[Report], path: &Path) -> Result<(), String> {
    write_with_previous(reports, &[], path)
}

/// Writes the scoreboard for `reports` to `path`, comparing speed with `previous`.
pub fn write_with_previous(
    reports: &[Report],
    previous: &[SpeedRecord],
    path: &Path,
) -> Result<(), String> {
    std::fs::write(path, render_with_previous(reports, previous))
        .map_err(|e| format!("Could not write {}: {e}", path.display()))
}

fn write_run_information(out: &mut String, reports: &[Report]) {
    let _ = writeln!(out, "## Run information\n");
    let _ = writeln!(out, "| Level | Day (UTC) | Commit | Machine | SimpleSim |");
    let _ = writeln!(out, "|---|---|---|---|---|");
    // Reports from one run (the accuracy and the speed file) describe the same run: one row.
    let mut rows: Vec<String> = Vec::new();
    for r in reports {
        let (day, commit, machine) = match &r.info {
            Some(i) => (
                i.generated_on.clone(),
                i.commit.chars().take(12).collect::<String>(),
                format!("{}, {} processors", i.os, i.cpus),
            ),
            None => ("unknown".into(), "unknown".into(), "unknown".into()),
        };
        rows.push(format!(
            "| {} | {} | {} | {} | {} |",
            r.level.name(),
            day,
            commit,
            machine,
            cell(&r.simplesim_version)
        ));
    }
    rows.dedup();
    for row in rows {
        let _ = writeln!(out, "{row}");
    }
    out.push('\n');
}

fn write_summary(
    out: &mut String,
    gates: &BTreeMap<(String, String), MeasureGate>,
    unfinished: usize,
) {
    let gated = gates.values().filter(|g| g.gated).count();
    let passing = gates.values().filter(|g| g.gated && g.passed).count();
    let line = if gated == 0 {
        "There are no gated quantities in these results.".to_string()
    } else if passing == gated {
        format!("Gated quantities that pass their bands: {passing} of {gated}.")
    } else {
        format!(
            "Gated quantities that pass their bands: {passing} of {gated}. The others are marked ✗ below."
        )
    };
    let line = match unfinished {
        0 => line,
        1 => format!("{line} 1 run did not finish; see below."),
        n => format!("{line} {n} runs did not finish; see below."),
    };
    let _ = writeln!(out, "## Summary\n\n{line}\n");
}

fn write_accuracy(
    out: &mut String,
    rows: &BTreeMap<(String, String), Row>,
    gates: &BTreeMap<(String, String), MeasureGate>,
) {
    let _ = writeln!(out, "## Accuracy\n");
    let _ = writeln!(
        out,
        "Errors are against the reference value, on the high quality (Tet10) mesh. \"Default\" is the automatic mesh size the app uses.\n"
    );
    let _ = writeln!(
        out,
        "| Case | Quantity | Reference | Source | Coarse | Medium | Fine | Default | Result |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|");
    for ((case, measure), row) in rows {
        let Some((component, reference, source)) = &row.meta else {
            continue;
        };
        let result = match gates.get(&(case.clone(), measure.clone())) {
            None => "-",
            Some(g) if !g.gated => "tracked",
            Some(g) if g.passed => "✓",
            Some(_) => "✗",
        };
        let errors: Vec<String> = row.tet10.iter().map(|e| percent(*e)).collect();
        let _ = writeln!(
            out,
            "| {} | {} | {:.6} {} | {} | {} | {} | {} | {} | {} |",
            cell(case),
            cell(measure),
            reference,
            unit(*component),
            cell(source),
            errors[0],
            errors[1],
            errors[2],
            errors[3],
            result
        );
    }
    out.push('\n');
}

fn write_draft_mesh(out: &mut String, rows: &BTreeMap<(String, String), Row>) {
    let with_draft: Vec<_> = rows
        .iter()
        .filter(|(_, row)| row.meta.is_some() && row.tet4.iter().any(Option::is_some))
        .collect();
    if with_draft.is_empty() {
        return;
    }
    let _ = writeln!(out, "## Draft mesh (Tet4): recorded, not gated\n");
    let _ = writeln!(
        out,
        "The draft mesh is faster and less accurate. Its errors are shown for information only.\n"
    );
    let _ = writeln!(
        out,
        "| Case | Quantity | Coarse | Medium | Fine | Default |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|");
    for ((case, measure), row) in with_draft {
        let errors: Vec<String> = row.tet4.iter().map(|e| percent(*e)).collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            cell(case),
            cell(measure),
            errors[0],
            errors[1],
            errors[2],
            errors[3]
        );
    }
    out.push('\n');
}

fn write_speed(out: &mut String, speed: &mut [SpeedRecord], previous: &[SpeedRecord]) {
    if speed.is_empty() {
        return;
    }
    speed.sort_by(|a, b| {
        (&a.case, &a.element, size_index(a.size)).cmp(&(&b.case, &b.element, size_index(b.size)))
    });
    let _ = writeln!(out, "## Speed\n");
    let _ = writeln!(
        out,
        "How long each run took on the machine that ran it. Unknowns are the degrees of freedom of the solve. Peak memory is the most the process used (\"n/a\" outside Linux).\n"
    );
    let _ = writeln!(
        out,
        "The last column compares the solve time with the previous nightly run. A solve more than 15 % slower is flagged: cloud machines vary by about ±10 %, so this is a warning, not a failure. A \"-\" means there is nothing to compare with: no run last night, or the mesh size was changed (the unknowns differ by more than 5 %).\n"
    );
    let _ = writeln!(
        out,
        "| Model | Element | Mesh size | Unknowns | Mesh (s) | Solve (s) | Peak memory | Versus last night |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|");
    for s in speed.iter() {
        let memory = s
            .peak_memory_mb
            .map_or("n/a".to_string(), |m| format!("{m:.0} MB"));
        let versus = match speed::change_since(s, previous) {
            None => "-".to_string(),
            Some(change) if speed::is_slower(change) => {
                format!("⚠ slower than last night ({:+.0} %)", 100.0 * change)
            }
            Some(change) => format!("{:+.0} %", 100.0 * change),
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {:.2} | {:.2} | {} | {} |",
            cell(&s.case),
            cell(&s.element),
            size_words(s.size),
            s.equations,
            s.mesh_seconds,
            s.solve_seconds,
            memory,
            versus
        );
    }
    out.push('\n');
}

fn write_draft_vs_high(out: &mut String, draft: &mut [DraftVsHigh]) {
    if draft.is_empty() {
        return;
    }
    draft.sort_by(|a, b| (&a.case, &a.measure).cmp(&(&b.case, &b.measure)));
    let _ = writeln!(out, "## Draft mesh against high quality\n");
    let _ = writeln!(
        out,
        "The same quantity at the default mesh size: the draft mesh (Tet4) against the high quality mesh (Tet10). The difference is the draft value relative to the high quality value.\n"
    );
    let _ = writeln!(
        out,
        "| Case | Quantity | Draft | High quality | Difference |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|");
    for d in draft.iter() {
        let difference = if d.high == 0.0 {
            "-".to_string()
        } else {
            format!("{:+.1} %", 100.0 * (d.draft - d.high) / d.high)
        };
        let _ = writeln!(
            out,
            "| {} | {} | {:.1} {} | {:.1} {} | {} |",
            cell(&d.case),
            cell(&d.measure),
            d.draft,
            cell(&d.unit),
            d.high,
            cell(&d.unit),
            difference
        );
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentages_and_units() {
        assert_eq!(percent(Some(0.0123)), "1.23 %");
        assert_eq!(percent(None), "-");
        assert_eq!(unit(Component::Uz), "mm");
        assert_eq!(unit(Component::VonMises), "MPa");
    }

    #[test]
    fn pipes_do_not_break_a_table() {
        assert_eq!(cell("a | b"), "a / b");
    }

    fn speed(solve: f64) -> SpeedRecord {
        SpeedRecord {
            case: "bracket".into(),
            element: "Tet10".into(),
            size: SizeLabel::Fine,
            equations: 1_000_000,
            mesh_seconds: 3.0,
            solve_seconds: solve,
            peak_memory_mb: None,
        }
    }

    fn report_with(speed: Vec<SpeedRecord>) -> Report {
        Report {
            schema_version: crate::run::SCHEMA_VERSION,
            level: crate::case::Level::Nightly,
            simplesim_version: "0.0.0".into(),
            records: Vec::new(),
            gates: Vec::new(),
            info: None,
            speed,
            draft_vs_high: Vec::new(),
        }
    }

    #[test]
    fn a_speed_run_more_than_15_percent_slower_is_flagged_on_the_scoreboard() {
        // 12.0 s against 10.0 s for the same model, element and size: 20 % slower, flagged.
        let now = report_with(vec![speed(12.0)]);
        let before = vec![speed(10.0)];
        let text = render_with_previous(&[now], &before);
        assert!(text.contains("⚠ slower than last night (+20 %)"), "{text}");
        assert!(text.contains("Peak memory"), "{text}");
        assert!(text.contains("| n/a |"), "{text}");
    }

    #[test]
    fn without_a_previous_run_the_comparison_column_is_a_dash() {
        let text = render(&[report_with(vec![speed(12.0)])]);
        assert!(text.contains("| 3.00 | 12.00 | n/a | - |"), "{text}");
        assert!(!text.contains("slower than last night"), "{text}");
    }
}
