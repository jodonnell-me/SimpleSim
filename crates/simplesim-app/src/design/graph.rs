//! The graph of a design study: one table column against the varied value, drawn with
//! the egui painter (no plotting library).

use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, Ui, pos2, vec2};
use simplesim_core::design::{DesignStudy, DesignValue, RowState};
use simplesim_core::design_table::DesignColumn;
use simplesim_core::{DisplayUnits, Project};

/// One point of the graph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphPoint {
    /// Which table row (0 based).
    pub row: usize,
    /// The varied value (the run number, 1 based, for a material).
    pub x: f64,
    /// The column's number.
    pub y: f64,
}

/// The points of `column` for the finished rows of `ds`, in run order, in display units.
pub fn points(
    project: &Project,
    ds: &DesignStudy,
    column: DesignColumn,
    units: DisplayUnits,
) -> Vec<GraphPoint> {
    let kind = simplesim_core::design_table::param_kind(project, ds);
    ds.table
        .iter()
        .enumerate()
        .filter(|(_, r)| r.state == RowState::Done)
        .filter_map(|(i, r)| {
            let y = column.display(r, units)?;
            let x = match r.value {
                DesignValue::Number { value } => {
                    simplesim_core::design_table::to_display(units, kind, value)
                }
                DesignValue::Material { .. } => (i + 1) as f64,
            };
            (x.is_finite() && y.is_finite()).then_some(GraphPoint { row: i, x, y })
        })
        .collect()
}

/// A range `[lo, hi]` padded a little and never empty.
pub fn padded(lo: f64, hi: f64) -> (f64, f64) {
    if (hi - lo).abs() < 1e-12 {
        let d = if lo == 0.0 { 1.0 } else { lo.abs() * 0.1 };
        return (lo - d, hi + d);
    }
    let pad = (hi - lo) * 0.08;
    (lo - pad, hi + pad)
}

/// Draws the graph in `rect`: axes, the polyline and a dot per finished run (green when
/// it passed, red when it failed the check). `x_label` names the horizontal axis.
/// Returns the row whose dot is under `pointer`, if any.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &Ui,
    rect: Rect,
    pts: &[GraphPoint],
    y_label: &str,
    x_label: &str,
    passes: &[Option<bool>],
    stale: bool,
    pointer: Option<Pos2>,
) -> Option<usize> {
    let painter = ui.painter_at(rect);
    let text = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    let inner = Rect::from_min_max(rect.min + vec2(58.0, 26.0), rect.max - vec2(14.0, 34.0));
    painter.rect_stroke(inner, 0.0, Stroke::new(1.0, weak), egui::StrokeKind::Inside);
    let font = FontId::proportional(12.0);
    if pts.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Run the design study to see the graph.",
            font,
            weak,
        );
        return None;
    }
    // The horizontal axis runs from the first to the last value (no padding).
    let (xmin, xmax) = {
        let lo = pts.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let hi = pts.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        if hi - lo < 1e-12 {
            padded(lo, hi)
        } else {
            (lo, hi)
        }
    };
    let (ymin, ymax) = padded(
        pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min),
        pts.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max),
    );
    let to_screen = |x: f64, y: f64| {
        pos2(
            inner.left() + ((x - xmin) / (xmax - xmin)) as f32 * inner.width(),
            inner.bottom() - ((y - ymin) / (ymax - ymin)) as f32 * inner.height(),
        )
    };
    for k in 0..=4 {
        let t = k as f64 / 4.0;
        let (x, y) = (xmin + (xmax - xmin) * t, ymin + (ymax - ymin) * t);
        let sx = to_screen(x, ymin).x;
        let sy = to_screen(xmin, y).y;
        painter.line_segment(
            [pos2(inner.left(), sy), pos2(inner.right(), sy)],
            Stroke::new(0.5, weak.gamma_multiply(0.5)),
        );
        painter.text(
            pos2(inner.left() - 4.0, sy),
            Align2::RIGHT_CENTER,
            tick_text(y),
            font.clone(),
            weak,
        );
        painter.text(
            pos2(sx, inner.bottom() + 3.0),
            Align2::CENTER_TOP,
            tick_text(x),
            font.clone(),
            weak,
        );
    }
    painter.text(
        pos2(inner.center().x, rect.bottom() - 2.0),
        Align2::CENTER_BOTTOM,
        x_label,
        font.clone(),
        text,
    );
    painter.text(
        pos2(rect.left() + 2.0, rect.top() + 1.0),
        Align2::LEFT_TOP,
        y_label,
        font,
        text,
    );
    let line = Stroke::new(
        1.5,
        if stale {
            weak
        } else {
            Color32::from_rgb(60, 110, 200)
        },
    );
    let screen: Vec<Pos2> = pts.iter().map(|p| to_screen(p.x, p.y)).collect();
    for pair in screen.windows(2) {
        painter.line_segment([pair[0], pair[1]], line);
    }
    let mut hovered = None;
    for (p, at) in pts.iter().zip(&screen) {
        let colour = match passes.get(p.row).copied().flatten().filter(|_| !stale) {
            Some(true) => Color32::from_rgb(40, 150, 70),
            Some(false) => Color32::from_rgb(200, 50, 50),
            None if stale => weak,
            None => Color32::from_rgb(60, 110, 200),
        };
        painter.circle_filled(*at, 4.0, colour);
        if pointer.is_some_and(|m| m.distance(*at) < 8.0) {
            hovered = Some(p.row);
        }
    }
    hovered
}

/// A number on an axis: few digits.
pub fn tick_text(v: f64) -> String {
    let a = v.abs();
    if a != 0.0 && !(1e-3..1e6).contains(&a) {
        format!("{v:.2e}")
    } else if a >= 100.0 {
        format!("{v:.0}")
    } else if a >= 1.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

/// The pass flags of the table, row by row (for the dot colours). A row whose maximum
/// stress is not reliable is never shown as passed (its dot is not green).
pub fn pass_flags(ds: &DesignStudy) -> Vec<Option<bool>> {
    ds.table
        .iter()
        .map(|r| r.pass.filter(|pass| !(*pass && r.stress_unreliable)))
        .collect()
}

/// The title of the graph of `column`: marked when it is a stress or a factor of safety
/// and a run's maximum stress is not reliable.
pub fn title(ds: &DesignStudy, column: DesignColumn, units: DisplayUnits) -> String {
    let label = column.label(units);
    let stress = column != DesignColumn::MaxDisplacement;
    if stress && ds.table.iter().any(|r| r.stress_unreliable) {
        format!("{label} {}", simplesim_report::convergence::UNRELIABLE_MARK)
    } else {
        label
    }
}

/// The label of the horizontal axis.
pub fn x_label(project: &Project, ds: &DesignStudy, units: DisplayUnits) -> String {
    match ds.parameter {
        simplesim_core::design::DesignParameter::Material => "Run (material)".into(),
        _ => simplesim_core::design_table::parameter_label(project, ds, units),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::design::{DesignParameter, DesignRow, DesignValues};
    use simplesim_core::{DesignStudyId, StudyId};

    fn ds(rows: Vec<DesignRow>) -> DesignStudy {
        DesignStudy {
            id: DesignStudyId(1),
            name: "D".into(),
            study: StudyId(2),
            parameter: DesignParameter::MeshSize,
            values: DesignValues::List { values: vec![] },
            table: rows,
            adaptive_in_each_run: true,
        }
    }

    fn done(x: f64, vm: f64) -> DesignRow {
        DesignRow {
            state: RowState::Done,
            max_von_mises: Some(vm),
            ..DesignRow::not_run(DesignValue::Number { value: x })
        }
    }

    #[test]
    fn a_stress_that_is_not_reliable_is_named_and_never_green() {
        let mut bad = done(2.0, 20.0);
        bad.pass = Some(true);
        bad.stress_unreliable = true;
        let mut good = done(1.0, 10.0);
        good.pass = Some(true);
        let d = ds(vec![good, bad]);
        assert_eq!(pass_flags(&d), vec![Some(true), None]);
        let units = DisplayUnits::MmNMpa;
        for c in [DesignColumn::MaxVonMises, DesignColumn::MinFactorOfSafety] {
            assert!(title(&d, c, units).ends_with("(not reliable)"));
        }
        let c = DesignColumn::MaxDisplacement;
        assert_eq!(title(&d, c, units), c.label(units));
        let reliable = ds(vec![done(1.0, 10.0)]);
        let c = DesignColumn::MaxVonMises;
        assert_eq!(title(&reliable, c, units), c.label(units));
    }

    #[test]
    fn only_finished_rows_are_points() {
        let failed =
            simplesim_core::design_table::failed_row(DesignValue::Number { value: 2.0 }, "x");
        let d = ds(vec![done(1.0, 10.0), failed, done(3.0, 30.0)]);
        let p = points(
            &Project::new("T"),
            &d,
            DesignColumn::MaxVonMises,
            DisplayUnits::MmNMpa,
        );
        assert_eq!(
            p,
            vec![
                GraphPoint {
                    row: 0,
                    x: 1.0,
                    y: 10.0
                },
                GraphPoint {
                    row: 2,
                    x: 3.0,
                    y: 30.0
                }
            ]
        );
        // A column with no numbers gives no points.
        assert!(
            points(
                &Project::new("T"),
                &d,
                DesignColumn::MaxDisplacement,
                DisplayUnits::MmNMpa
            )
            .is_empty()
        );
    }

    #[test]
    fn a_flat_range_is_widened() {
        let (lo, hi) = padded(5.0, 5.0);
        assert!(lo < 5.0 && hi > 5.0);
        let (lo, hi) = padded(0.0, 10.0);
        assert!(lo < 0.0 && hi > 10.0);
    }
}
