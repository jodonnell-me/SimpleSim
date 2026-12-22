//! Adaptive meshing in the report: the warning for a maximum that is not reliable, and the
//! "Convergence" section (graphs, table of passes and every message). The app uses the same
//! rules so that the window and the PDF never disagree.

use simplesim_core::Project;
use simplesim_core::adaptive::{AdaptiveOutcome, AdaptivePass, SharpEvidence};
use simplesim_core::run::RunResults;
use simplesim_core::units::Quantity;

use crate::model::{Block, Column};
use crate::text::number;

/// Shown wherever a maximum stress or factor of safety is a headline and a sharp corner
/// makes it unreliable (CLAUDE.md rule 6).
pub const UNRELIABLE: &str = "Maximum stress and factor of safety not reliable: sharp corner";

/// The short mark beside one unreliable number.
pub const UNRELIABLE_MARK: &str = "(not reliable)";

/// True when a sharp corner makes the maximum stress of these results unreliable.
pub fn unreliable_maximum(results: &RunResults) -> bool {
    results
        .adaptive
        .as_ref()
        .is_some_and(|a| a.maximum_is_unreliable())
}

/// True when the largest von Mises stress of this pass is not reliable.
pub fn pass_is_unreliable(outcome: &AdaptiveOutcome, pass: &AdaptivePass) -> bool {
    !outcome.sharp_corners.is_empty()
        && (outcome
            .sharp_corners
            .iter()
            .any(|c| c.evidence == SharpEvidence::Shape)
            || pass.max_von_mises > pass.max_von_mises_elsewhere)
}

/// The column titles of the table of passes, in the project's display units.
pub fn table_titles(project: &Project, outcome: &AdaptiveOutcome) -> Vec<String> {
    let units = project.display_units;
    let stress = units.unit_label(Quantity::Stress);
    let mut titles = vec![
        "Pass".to_owned(),
        "Nodes".to_owned(),
        "Elements".to_owned(),
        format!("Max von Mises ({stress})"),
        format!("Max displacement ({})", units.unit_label(Quantity::Length)),
        "Estimated error (%)".to_owned(),
        "Error at highest stress (%)".to_owned(),
    ];
    if !outcome.sharp_corners.is_empty() {
        titles.push(format!("Max away from sharp corners ({stress})"));
    }
    titles
}

/// The table of passes as texts, one row per pass, under [`table_titles`]. An unreliable
/// maximum has a `*`.
pub fn table_rows(project: &Project, outcome: &AdaptiveOutcome) -> Vec<Vec<String>> {
    let units = project.display_units;
    let stress = |v: f64| number(units.to_display(Quantity::Stress, v));
    outcome
        .passes
        .iter()
        .map(|p| {
            let mark = if pass_is_unreliable(outcome, p) {
                " *"
            } else {
                ""
            };
            let mut row = vec![
                p.pass.to_string(),
                p.nodes.to_string(),
                p.elements.to_string(),
                format!("{}{mark}", stress(p.max_von_mises)),
                number(units.to_display(Quantity::Length, p.max_displacement)),
                number(p.error_percent),
                number(p.peak_error_percent),
            ];
            if !outcome.sharp_corners.is_empty() {
                row.push(stress(p.max_von_mises_elsewhere));
            }
            row
        })
        .collect()
}

/// The footnote of the table when a number has a `*`.
pub const TABLE_FOOTNOTE: &str = "* at a sharp corner: this maximum is not reliable.";

fn chart(
    title: String,
    y_label: String,
    outcome: &AdaptiveOutcome,
    value: impl Fn(&AdaptivePass) -> f64,
    limit: Option<(f64, String)>,
) -> Block {
    Block::Chart {
        title,
        x_label: "Pass number".into(),
        y_label,
        points: outcome
            .passes
            .iter()
            .map(|p| (f64::from(p.pass), value(p)))
            .collect(),
        limit,
    }
}

/// The "Convergence" section of the report; empty for results without adaptive meshing.
pub fn blocks(project: &Project, results: &RunResults) -> Vec<Block> {
    let Some(outcome) = results.adaptive.as_deref() else {
        return Vec::new();
    };
    let units = project.display_units;
    let su = units.unit_label(Quantity::Stress);
    let lu = units.unit_label(Quantity::Length);
    let mut out = vec![
        Block::PageBreak,
        Block::Heading("Convergence".into()),
        Block::Text(
            "Adaptive meshing: the study was run several times, each time with a finer mesh \
             where the estimated error was large. The results in this report are those of the \
             last pass."
                .into(),
        ),
    ];
    if outcome.maximum_is_unreliable() {
        out.push(Block::Check {
            ok: false,
            text: UNRELIABLE.into(),
        });
    }
    out.push(Block::Bullets(outcome.messages(units)));
    let columns = table_titles(project, outcome)
        .into_iter()
        // The longest word of the headings needs a wider column.
        .map(|t| {
            let weight = if t.contains("displacement") {
                1.35
            } else {
                1.0
            };
            Column::number(t, weight)
        })
        .collect();
    out.push(Block::Table {
        columns,
        rows: table_rows(project, outcome),
    });
    if outcome
        .passes
        .iter()
        .any(|p| pass_is_unreliable(outcome, p))
    {
        out.push(Block::Text(TABLE_FOOTNOTE.into()));
    }
    let stress_title = if outcome.maximum_is_unreliable() {
        format!("Largest von Mises stress ({su}) {UNRELIABLE_MARK}")
    } else {
        format!("Largest von Mises stress ({su})")
    };
    out.push(chart(
        stress_title,
        format!("Von Mises ({su})"),
        outcome,
        |p| units.to_display(Quantity::Stress, p.max_von_mises),
        None,
    ));
    out.push(chart(
        format!("Largest displacement ({lu})"),
        format!("Displacement ({lu})"),
        outcome,
        |p| units.to_display(Quantity::Length, p.max_displacement),
        None,
    ));
    let target = outcome.settings.target_percent;
    out.push(chart(
        "Estimated overall error (%), with the target dashed".into(),
        "Error (%)".into(),
        outcome,
        |p| p.error_percent,
        Some((target, format!("Target {} %", number(target)))),
    ));
    out
}
