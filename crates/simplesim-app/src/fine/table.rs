//! The comparison of the full run and the fine model in the Results tab (0.9.5): the small
//! table, the cut check, the notes about places near the cut, and the buttons "Make the area
//! larger" and "Side by side".
//!
//! Every number is one of [`FineOutcome`]; nothing is worked out here but the difference in
//! per cent ([`Compared::percent`]) and the display units.

use egui::{CollapsingHeader, Grid, RichText, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::fine_results::{Compared, CutCheck, FineOutcome, NearCut};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{DisplayUnits, FineModel, Quantity};
use simplesim_solver::FullRunKind;

use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::results::picked::sig3;
use crate::results::plots::format_value;
use crate::settings::UiMode;

/// The button under a cut check that fails.
pub const MAKE_LARGER: &str = "Make the area larger";
/// The button that opens the compare view with the full run and the fine area.
pub const SIDE_BY_SIDE: &str = "Side by side";
/// What a passed check does not tell.
pub const PASS_LIMITS: &str =
    "A pass does not show that the mesh of the full study is fine enough there.";

/// One row of the table as it reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The quantity and its unit.
    pub label: String,
    /// The full run's value, "–" when there is none.
    pub full: String,
    /// The fine model's value.
    pub fine: String,
    /// The difference in % of the full run's value.
    pub difference: String,
}

fn row(label: String, c: Option<&Compared>, value: impl Fn(f64) -> String) -> Row {
    let text = |v: Option<f64>| v.map_or_else(|| "\u{2013}".into(), &value);
    let percent = c.and_then(Compared::percent).map_or_else(
        || "\u{2013}".into(),
        |p| {
            if p != 0.0 && p.abs() < 0.01 {
                return "under 0.01 %".into();
            }
            let sign = match p {
                p if p > 0.0 => "+",
                p if p < 0.0 => "\u{2212}",
                _ => "",
            };
            format!("{sign}{} %", format_value(p.abs()))
        },
    );
    Row {
        label,
        full: text(c.and_then(|c| c.full).map(|a| a.value)),
        fine: text(c.and_then(|c| c.fine).map(|a| a.value)),
        difference: percent,
    }
}

/// The three rows, in the project's display units, the factor of safety by `criterion`, and
/// the reason when that cannot be worked out.
pub fn rows(
    outcome: &FineOutcome,
    criterion: FosCriterion,
    units: DisplayUnits,
) -> (Vec<Row>, Option<String>) {
    let numbers = &outcome.numbers;
    let in_units = |q: Quantity| move |v: f64| sig3(units.to_display(q, v));
    let safety = numbers.safety_by(criterion).map(|r| &r.values);
    let why = match safety {
        Some(Err(missing)) => Some(missing.to_string()),
        _ => None,
    };
    let rows = vec![
        row(
            format!("Highest\nstress ({})", units.unit_label(Quantity::Stress)),
            Some(&numbers.highest_stress),
            in_units(Quantity::Stress),
        ),
        row(
            "Lowest factor\nof safety".into(),
            safety.and_then(|s| s.as_ref().ok()),
            |v| {
                if v.is_finite() {
                    sig3(v)
                } else {
                    "no limit".into()
                }
            },
        ),
        row(
            format!(
                "Largest\ndisplacement\n({})",
                units.unit_label(Quantity::Length)
            ),
            Some(&numbers.largest_displacement),
            in_units(Quantity::Length),
        ),
    ];
    (rows, why)
}

/// The notes about the shown numbers that lie on or next to the cut.
pub fn near_cut_notes(outcome: &FineOutcome, criterion: FosCriterion) -> Vec<String> {
    let numbers = &outcome.numbers;
    let mut notes: Vec<String> = numbers.near_cut_note().into_iter().collect();
    // For von Mises the factor of safety's place is that of the highest stress.
    if criterion != FosCriterion::VonMises || numbers.highest_stress_is == NearCut::Away {
        notes.extend(
            (numbers.safety_by(criterion))
                .and_then(simplesim_core::fine_results::SafetyRow::near_cut_note),
        );
    }
    notes
}

fn comparison(app: &SimpleSimApp, ui: &mut Ui, outcome: &FineOutcome, full: FullRunKind) {
    let criterion = app.results.criterion();
    let (rows, why) = rows(outcome, criterion, app.doc.project().display_units);
    Grid::new("fine_table")
        .num_columns(4)
        .spacing([8.0, 6.0])
        .striped(true)
        .show(ui, |ui| {
            ui.label(RichText::new("In the area").weak().small());
            let full_name = match full {
                FullRunKind::Own => "Full run",
                FullRunKind::HighQuality => "Full run,\nhigh quality",
            };
            ui.label(RichText::new(full_name).strong());
            ui.label(RichText::new("Fine\nmodel").strong());
            ui.label(RichText::new("Difference").strong());
            ui.end_row();
            for r in &rows {
                ui.label(&r.label);
                ui.label(&r.full);
                ui.label(&r.fine);
                ui.label(&r.difference);
                ui.end_row();
            }
        });
    ui.label(
        RichText::new(format!("Factor of safety by: {}", criterion.label()))
            .weak()
            .small(),
    );
    if let Some(why) = why {
        ui.label(RichText::new(why).color(attention_color(app.settings.dark)));
    }
}

/// The cut check in words: the result, the difference and the limit, the warning and what
/// goes with it. Returns true when "Make the area larger" was clicked.
fn cut_check(app: &SimpleSimApp, ui: &mut Ui, check: &CutCheck, model: &FineModel) -> bool {
    let dark = app.settings.dark;
    let limit = format_value(model.cut_limit * 100.0);
    let passes = check.passes(model);
    let title = if passes {
        RichText::new(format!("{} Cut check passed", icons::CHECK_CIRCLE)).strong()
    } else {
        RichText::new(format!("{} Cut check failed", icons::WARNING))
            .color(attention_color(dark))
            .strong()
    };
    ui.label(title).on_hover_text(
        "How much the stress on the cut faces differs between the full study and the fine \
         model: 95 % of each cut face stays within it. A check, not a proof.",
    );
    ui.label(format!(
        "Difference at the cut: {} % (limit {limit} %)",
        CutCheck::difference_text(check.difference, model)
    ));
    let mut larger = false;
    if let Some(warning) = check.warning(model) {
        ui.label(RichText::new(warning).color(attention_color(dark)).strong());
        larger = ui.button(MAKE_LARGER).clicked();
    } else {
        ui.label(RichText::new(PASS_LIMITS).weak());
    }
    let largest = (check.faces.iter().map(|f| f.largest.value)).reduce(f64::max);
    if let Some(largest) = largest {
        ui.label(
            RichText::new(format!(
                "Largest difference at one point: {} %",
                format_value(largest * 100.0)
            ))
            .weak(),
        );
    }
    let units = app.doc.project().display_units;
    let stress = |v| format_value(units.to_display(Quantity::Stress, v));
    let differ = check.reference_stress < check.highest_stress;
    if differ {
        ui.label(
            RichText::new(format!(
                "Highest stress in the fine model: {} {unit}; the differences are compared \
                 with {} {unit}.",
                stress(check.highest_stress),
                stress(check.reference_stress),
                unit = units.unit_label(Quantity::Stress),
            ))
            .weak(),
        );
    }
    if let Some(note) = check.reference_note() {
        ui.label(RichText::new(note).weak());
    }
    if app.settings.mode == UiMode::Advanced {
        CollapsingHeader::new("Each cut face")
            .id_salt("fine_cut_faces")
            .show(ui, |ui| {
                for face in &check.faces {
                    let mut text = format!(
                        "{}: {} % (largest at one point {} %)",
                        face.side.words(),
                        CutCheck::difference_text(face.difference, model),
                        format_value(face.largest.value * 100.0),
                    );
                    if differ {
                        text += &format!(
                            "; {} % of the highest stress",
                            format_value(check.of_highest(face.difference) * 100.0)
                        );
                    }
                    ui.label(text);
                }
            });
    }
    larger
}

/// What was asked for.
#[derive(Default)]
pub(crate) struct Asked {
    pub larger: bool,
    pub side_by_side: bool,
}

/// The table, the cut check, the notes about places near the cut and "Side by side".
pub(crate) fn show(
    app: &SimpleSimApp,
    ui: &mut Ui,
    stored: &super::StoredFine,
    model: &FineModel,
) -> Asked {
    let outcome = &stored.outcome;
    comparison(app, ui, outcome, stored.full_run);
    let side_by_side = ui
        .add_enabled(
            stored.full.is_some(),
            egui::Button::new(format!("{} {SIDE_BY_SIDE}", icons::SIDEBAR)),
        )
        .on_hover_text("The full run and the fine area next to each other, with one colour scale.")
        .clicked();
    ui.add_space(4.0);
    let larger = cut_check(app, ui, &outcome.cut_check, model);
    for note in near_cut_notes(outcome, app.results.criterion()) {
        ui.label(RichText::new(note).color(attention_color(app.settings.dark)));
    }
    Asked {
        larger,
        side_by_side,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simplesim_core::fine_results::AtPlace;

    #[test]
    fn the_difference_is_written_in_plain_numbers() {
        let at = |value| {
            Some(AtPlace {
                value,
                position: [0.0; 3],
                node: None,
            })
        };
        for (fine, text) in [
            (102.0, "+2 %"),
            (98.0, "\u{2212}2 %"),
            (100.0, "0 %"),
            (99.9997, "under 0.01 %"),
        ] {
            let c = Compared {
                full: at(100.0),
                fine: at(fine),
            };
            let r = row(String::new(), Some(&c), |v| v.to_string());
            assert_eq!(r.difference, text);
        }
    }
}
