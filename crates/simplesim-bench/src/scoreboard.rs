//! The scoreboard: the benchmark results as Markdown (`docs/SCOREBOARD.md`).
//!
//! It is written from the JSON reports only, so the same input always gives the same
//! file: rows are sorted by case and quantity, and nothing is read from the machine it
//! runs on. When several files are given, a later file's value replaces an earlier one
//! for the same case, quantity and mesh.

use crate::case::Component;
use crate::fieldcraft::{self, Comparison, TARGETS, TimeToError, ToolSeries};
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
    /// Tet10 (2D: Tri6) error at coarse, medium, fine and automatic size.
    tet10: [Option<f64>; 4],
    /// Tet4 (2D: Tri3) error at the same four sizes (recorded, not gated).
    tet4: [Option<f64>; 4],
    /// True for a 2D case (its records are Tri6 / Tri3): shown in the "2D" sections.
    two_d: bool,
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
    render_full(reports, previous, None)
}

/// Renders the scoreboard for `reports`, with the "FieldCraft comparison" section when
/// the nightly run measured one.
pub fn render_with(reports: &[Report], comparison: Option<&Comparison>) -> String {
    render_full(reports, &[], comparison)
}

/// Renders the scoreboard for `reports` as Markdown: speed compared with `previous` (see
/// [`render_with_previous`]) and the "FieldCraft comparison" section when there is one.
pub fn render_full(
    reports: &[Report],
    previous: &[SpeedRecord],
    comparison: Option<&Comparison>,
) -> String {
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
                    "Tet10" | "Shell6" => row.tet10[slot] = m.error,
                    "Tet4" | "Shell3" => row.tet4[slot] = m.error,
                    "Tri6" => {
                        row.two_d = true;
                        row.tet10[slot] = m.error;
                    }
                    "Tri3" => {
                        row.two_d = true;
                        row.tet4[slot] = m.error;
                    }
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
    write_accuracy(&mut out, &rows, &gates, false);
    write_accuracy(&mut out, &rows, &gates, true);
    write_draft_mesh(&mut out, &rows, false);
    write_draft_mesh(&mut out, &rows, true);
    write_speed(&mut out, &mut speed, previous);
    write_draft_vs_high(&mut out, &mut draft);
    if let Some(c) = comparison {
        write_fieldcraft(&mut out, c);
    }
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
    write_full(reports, &[], None, path)
}

/// Writes the scoreboard for `reports` to `path`, comparing speed with `previous` and with
/// the FieldCraft comparison when there is one (see [`render_full`]).
pub fn write_full(
    reports: &[Report],
    previous: &[SpeedRecord],
    comparison: Option<&Comparison>,
    path: &Path,
) -> Result<(), String> {
    std::fs::write(path, render_full(reports, previous, comparison))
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
    two_d: bool,
) {
    if two_d && !rows.values().any(|r| r.two_d && r.meta.is_some()) {
        return;
    }
    if two_d {
        let _ = writeln!(out, "## 2D accuracy\n");
        let _ = writeln!(
            out,
            "Flat models: plane stress, plane strain and axisymmetric. Errors are against the reference value, on the high quality (Tri6) mesh. \"Default\" is the automatic mesh size the app uses.\n"
        );
    } else {
        let _ = writeln!(out, "## Accuracy\n");
        let _ = writeln!(
            out,
            "Errors are against the reference value, on the high quality (Tet10) mesh. \"Default\" is the automatic mesh size the app uses.\n"
        );
    }
    let _ = writeln!(
        out,
        "| Case | Quantity | Reference | Source | Coarse | Medium | Fine | Default | Result |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|");
    for ((case, measure), row) in rows.iter().filter(|(_, r)| r.two_d == two_d) {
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

fn write_draft_mesh(out: &mut String, rows: &BTreeMap<(String, String), Row>, two_d: bool) {
    let with_draft: Vec<_> = rows
        .iter()
        .filter(|(_, row)| {
            row.two_d == two_d && row.meta.is_some() && row.tet4.iter().any(Option::is_some)
        })
        .collect();
    if with_draft.is_empty() {
        return;
    }
    let title = if two_d {
        "## 2D draft mesh (Tri3): recorded, not gated"
    } else {
        "## Draft mesh (Tet4): recorded, not gated"
    };
    let _ = writeln!(out, "{title}\n");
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
        "A 1 million-unknown thick plate (NAFEMS LE10) does not fit in 16 GB of memory yet; lower-memory solving is planned for the performance pass (M9).\n"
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

/// "5 %" or "1 %".
fn target_text(target: f64) -> String {
    format!("{:.0} %", 100.0 * target)
}

/// The ratio of FieldCraft's time to SimpleSim's, as "2.0 x"; "-" when it cannot be
/// worked out (a tool did not get there, or one time is only an upper bound).
fn ratio_text(simplesim: TimeToError, fieldcraft: TimeToError) -> String {
    fieldcraft::speed_ratio(simplesim, fieldcraft).map_or("-".to_string(), |r| format!("{r:.1} x"))
}

fn write_fieldcraft(out: &mut String, c: &Comparison) {
    let _ = writeln!(out, "## FieldCraft comparison\n");
    let _ = writeln!(
        out,
        "How long SimpleSim and FieldCraft (another finite element program, \
         <https://github.com/tangency-labs/fieldcraft>, commit `{}`, {}) need to reach a given \
         accuracy on the same models. Both use the high quality mesh (Tet10) at four or five \
         element sizes. The time is meshing plus solving, and the time to reach 5 % and 1 % \
         error is found by interpolating between the sizes (straight line on log-log axes). \
         \"Not reached\" means no size got that close; \"at most\" means the coarsest size was \
         already inside the target. The last column is FieldCraft's time divided by SimpleSim's: \
         above 1 means SimpleSim is faster. Both ran on the same machine, one after the other. \
         Cloud machines vary by about 10 %, so read this as a trend. Each size is run twice and \
         the faster time of each part is kept. SimpleSim's times are its own mesh and solve \
         timers; FieldCraft is started afresh for each script, so its mesh time is the \
         time of a script that opens the file and meshes, minus one that only opens the file, \
         and its solve time is a script that also defines the model, solves and probes, minus \
         the meshing one (it includes defining the model and a few milliseconds of output). \
         Threads: FieldCraft's solver uses all cores by default (its FIELDCRAFT_THREADS setting \
         is not set here); SimpleSim's solver (faer) also uses all cores; the meshers are each \
         program's own default.\n",
        cell(&c.fieldcraft_commit.chars().take(12).collect::<String>()),
        cell(&c.fieldcraft_version)
    );
    let _ = writeln!(
        out,
        "| Model | Quantity | Reference | Error target | SimpleSim | FieldCraft | FieldCraft / SimpleSim |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|");
    for m in &c.models {
        for target in TARGETS {
            let ss = m.simplesim.time_to(target);
            let ss_text = m.simplesim.cell_text(target);
            let (fc_text, ratio) = match &m.fieldcraft {
                Some(f) => (f.cell_text(target), ratio_text(ss, f.time_to(target))),
                None => (m.fieldcraft_cell(target), "-".to_string()),
            };
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} | {} |",
                cell(&m.model),
                cell(&m.quantity),
                cell(&m.reference.value_text(&m.unit)),
                target_text(target),
                cell(&ss_text),
                cell(&fc_text),
                ratio
            );
        }
    }
    out.push('\n');
    let _ = writeln!(out, "### How each model was run\n");
    for m in &c.models {
        let _ = writeln!(
            out,
            "- **{}**: reference {}. {}",
            cell(&m.model),
            cell(&m.reference.full_text(&m.unit)),
            cell(&m.note)
        );
    }
    out.push('\n');
    let _ = writeln!(out, "### Every run\n");
    let _ = writeln!(
        out,
        "| Model | Program | Element size (mm) | Unknowns | Mesh (s) | Solve (s) | Value | Error |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|");
    let mut problems: Vec<String> = Vec::new();
    for m in &c.models {
        let mut series: Vec<(&str, &ToolSeries)> = vec![("SimpleSim", &m.simplesim)];
        if let Some(f) = &m.fieldcraft {
            series.push(("FieldCraft", f));
        }
        for (name, s) in series {
            for p in &s.points {
                let _ = writeln!(
                    out,
                    "| {} | {} | {} | {} | {:.2} | {:.2} | {:.6} | {} |",
                    cell(&m.model),
                    name,
                    p.size_mm,
                    if p.equations == 0 {
                        "-".to_string()
                    } else {
                        p.equations.to_string()
                    },
                    p.mesh_seconds,
                    p.solve_seconds,
                    p.value,
                    percent(Some(p.error))
                );
            }
            for why in &s.problems {
                problems.push(format!("{} ({name}): {why}", m.model));
            }
        }
    }
    out.push('\n');
    if !problems.is_empty() {
        let _ = writeln!(out, "Runs that did not finish:\n");
        for p in &problems {
            let _ = writeln!(out, "- {}", cell(p));
        }
        out.push('\n');
    }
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

    fn tiny_comparison() -> Comparison {
        use crate::fieldcraft::{ModelComparison, ReferenceInfo, SCHEMA_VERSION, SizePoint};
        let series = |scale: f64| ToolSeries {
            points: [(8.0, 1.0, 0.20), (4.0, 4.0, 0.05), (2.0, 20.0, 0.01)]
                .iter()
                .map(|&(size, t, e)| SizePoint {
                    size_mm: size,
                    nodes: 100,
                    equations: 300,
                    mesh_seconds: t * scale * 0.5,
                    solve_seconds: t * scale * 0.5,
                    value: 100.0 * (1.0 + e),
                    error: e,
                })
                .collect(),
            problems: Vec::new(),
        };
        Comparison {
            schema_version: SCHEMA_VERSION,
            fieldcraft_commit: "78e74b97ba115d542ae92ee8635661ef78f0d266".into(),
            fieldcraft_version: "fieldcraft-cli 1.2.3".into(),
            models: vec![
                ModelComparison {
                    model: "cantilever".into(),
                    quantity: "tip deflection (UZ)".into(),
                    unit: "mm".into(),
                    reference: ReferenceInfo::known(100.0, "a book"),
                    simplesim: series(1.0),
                    fieldcraft: Some(series(2.0)),
                    fieldcraft_error: None,
                    note: "Same STEP file.".into(),
                },
                ModelComparison {
                    model: "nafems-le10".into(),
                    quantity: "stress in Y at D".into(),
                    unit: "MPa".into(),
                    reference: ReferenceInfo::known(-5.38, "NAFEMS"),
                    simplesim: series(1.0),
                    fieldcraft: None,
                    fieldcraft_error: Some("no line support".into()),
                    note: "FieldCraft has no line support.".into(),
                },
            ],
        }
    }

    #[test]
    fn the_fieldcraft_section_shows_times_ratios_and_gaps() {
        let text = render_with(&[], Some(&tiny_comparison()));
        assert!(text.contains("## FieldCraft comparison"));
        // 5 % at 4 s for SimpleSim, 8 s for FieldCraft (twice as slow): ratio 2.0.
        assert!(
            text.contains(
                "| cantilever | tip deflection (UZ) | 100.000000 mm | 5 % | 4.00 s | 8.00 s | 2.0 x |"
            ),
            "{text}"
        );
        assert!(
            text.contains("| 1 % | 20.00 s | 40.00 s | 2.0 x |"),
            "{text}"
        );
        // A model FieldCraft could not run says so, and never shows a made-up number.
        assert!(
            text.contains("| nafems-le10 | stress in Y at D | -5.380000 MPa | 5 % | 4.00 s | could not run: no line support | - |"),
            "{text}"
        );
        assert!(text.contains("FieldCraft has no line support."));
        // Without a comparison the section is left out.
        assert!(!render_with(&[], None).contains("FieldCraft comparison"));
    }

    #[test]
    fn failed_fieldcraft_runs_are_named_in_the_table_not_just_not_reached() {
        let mut c = tiny_comparison();
        // Nothing ran: the first reason is in the cell.
        c.models[0].fieldcraft = Some(ToolSeries {
            points: Vec::new(),
            problems: vec!["element size 8 mm: FieldCraft stopped: out of memory".into()],
        });
        // Some ran, one failed, and the target was never reached.
        let mut partial = c.models[1].simplesim.clone();
        partial.points.truncate(1);
        partial.problems = vec!["a".into(), "b".into()];
        c.models[1].fieldcraft = Some(partial);
        c.models[1].fieldcraft_error = None;
        let text = render_with(&[], Some(&c));
        assert!(
            text.contains(
                "| could not run: element size 8 mm: FieldCraft stopped: out of memory | - |"
            ),
            "{text}"
        );
        assert!(
            text.contains("| not reached (2 runs failed) | - |"),
            "{text}"
        );
    }

    #[test]
    fn a_missing_reference_is_never_shown_as_a_number() {
        use crate::fieldcraft::{ModelComparison, ReferenceInfo};
        let mut c = tiny_comparison();
        // What `run_model` stores when the bracket's reference run fails.
        let why = "the reference run failed: Gmsh could not mesh the part";
        c.models.push(ModelComparison {
            model: "bracket".into(),
            quantity: "largest displacement".into(),
            unit: "mm".into(),
            reference: ReferenceInfo::unavailable(why),
            simplesim: ToolSeries {
                points: Vec::new(),
                problems: vec![why.into()],
            },
            fieldcraft: None,
            fieldcraft_error: Some("there is no reference to measure against".into()),
            note: "Same STEP file.".into(),
        });
        let text = render_with(&[], Some(&c));
        let bracket: Vec<&str> = text.lines().filter(|l| l.contains("bracket")).collect();
        assert_eq!(bracket.len(), 4, "{text}");
        for line in bracket {
            assert!(!line.contains("0.000000"), "{line}");
        }
        assert!(
            text.contains(&format!(
                "| bracket | largest displacement | not available ({why}) | 5 % | could not run: {why} | could not run: there is no reference to measure against | - |"
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "- **bracket**: reference not available ({why}). Same STEP file."
            )),
            "{text}"
        );
        assert!(!text.contains("not run: not run"), "{text}");
        assert!(!text.contains("could not run: not run"), "{text}");
        // A known reference still shows its value and source.
        assert!(
            text.contains("- **nafems-le10**: reference -5.380000 MPa (NAFEMS)."),
            "{text}"
        );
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

    fn two_d_record(element: &str, size: SizeLabel, error: f64) -> crate::run::RunRecord {
        crate::run::RunRecord {
            case: "lame-axisym".into(),
            element: element.into(),
            size,
            size_mm: None,
            nodes: 10,
            elements: 5,
            equations: 20,
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
            force_balance_error: None,
            measures: vec![crate::run::MeasureResult {
                name: "bore growth (UX)".into(),
                component: Component::Ux,
                value: Some(1.0),
                reference: 1.0,
                source: "Lame".into(),
                error: Some(error),
            }],
            failure: None,
        }
    }

    #[test]
    fn two_d_cases_get_their_own_sections() {
        let mut report = report_with(Vec::new());
        for (size, e) in [
            (SizeLabel::Coarse, 0.02),
            (SizeLabel::Medium, 0.01),
            (SizeLabel::Fine, 0.004),
            (SizeLabel::Auto, 0.003),
        ] {
            report.records.push(two_d_record("Tri6", size, e));
            report.records.push(two_d_record("Tri3", size, 4.0 * e));
        }
        let text = render(&[report]);
        assert!(text.contains("## 2D accuracy"), "{text}");
        assert!(
            text.contains("## 2D draft mesh (Tri3): recorded, not gated"),
            "{text}"
        );
        // The 2D row is in the 2D table only, not repeated in a 3D table.
        assert_eq!(
            text.matches("| lame-axisym | bore growth (UX) |").count(),
            2,
            "{text}"
        );
        assert!(
            text.find("## Accuracy") < text.find("## 2D accuracy"),
            "{text}"
        );
        assert!(
            text.contains("| lame-axisym | bore growth (UX) | 1.000000 mm | Lame | 2.00 % | 1.00 % | 0.40 % | 0.30 % | - |"),
            "{text}"
        );
        assert!(
            text.contains("| lame-axisym | bore growth (UX) | 8.00 % | 4.00 % | 1.60 % | 1.20 % |"),
            "{text}"
        );
    }
}
