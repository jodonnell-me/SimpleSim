//! The convergence graph: one value of the passes against the pass number or the number of
//! elements, drawn with the egui painter. The error has its target as a dashed line.

use egui::{Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use simplesim_core::adaptive::AdaptiveOutcome;
use simplesim_core::{DisplayUnits, Quantity};

use super::Value;
use crate::design::graph::{padded, tick_text};

/// The name of a value with its unit; an unreliable maximum stress says so.
pub fn title(value: Value, outcome: &AdaptiveOutcome, units: DisplayUnits) -> String {
    match value {
        Value::MaxVonMises => {
            let name = format!("Max von Mises ({})", units.unit_label(Quantity::Stress));
            if outcome.maximum_is_unreliable() {
                format!("{name} {}", super::UNRELIABLE_MARK)
            } else {
                name
            }
        }
        Value::MaxDisplacement => {
            format!("Max displacement ({})", units.unit_label(Quantity::Length))
        }
        Value::Error => "Estimated error (%)".to_owned(),
    }
}

/// One point per pass: (pass number or elements, value in display units).
pub fn points(
    value: Value,
    by_elements: bool,
    outcome: &AdaptiveOutcome,
    units: DisplayUnits,
) -> Vec<(f64, f64)> {
    outcome
        .passes
        .iter()
        .map(|p| {
            let x = if by_elements {
                p.elements as f64
            } else {
                f64::from(p.pass)
            };
            let y = match value {
                Value::MaxVonMises => units.to_display(Quantity::Stress, p.max_von_mises),
                Value::MaxDisplacement => units.to_display(Quantity::Length, p.max_displacement),
                Value::Error => p.error_percent,
            };
            (x, y)
        })
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .collect()
}

/// The dashed line of the graph: the target, for the error only.
pub fn target(value: Value, outcome: &AdaptiveOutcome) -> Option<f64> {
    (value == Value::Error).then_some(outcome.settings.target_percent)
}

/// Draws the graph in `rect`.
pub fn draw(
    ui: &Ui,
    rect: Rect,
    value: Value,
    by_elements: bool,
    outcome: &AdaptiveOutcome,
    units: DisplayUnits,
) {
    let painter = ui.painter_at(rect);
    let text = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    let attention = crate::layout::attention_color(ui.visuals().dark_mode);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    let inner = Rect::from_min_max(rect.min + vec2(52.0, 10.0), rect.max - vec2(14.0, 34.0));
    painter.rect_stroke(inner, 0.0, Stroke::new(1.0, weak), egui::StrokeKind::Inside);
    let font = FontId::proportional(12.0);
    let pts = points(value, by_elements, outcome, units);
    if pts.is_empty() {
        return;
    }
    let lo_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let hi_x = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let (xmin, xmax) = padded(lo_x, hi_x);
    let target = target(value, outcome);
    let all_y = pts.iter().map(|p| p.1).chain(target);
    let (ymin, ymax) = padded(
        all_y.clone().fold(f64::INFINITY, f64::min),
        all_y.fold(f64::NEG_INFINITY, f64::max),
    );
    let to_screen = |x: f64, y: f64| {
        pos2(
            inner.left() + ((x - xmin) / (xmax - xmin)) as f32 * inner.width(),
            inner.bottom() - ((y - ymin) / (ymax - ymin)) as f32 * inner.height(),
        )
    };
    for k in 0..=4 {
        let y = ymin + (ymax - ymin) * f64::from(k) / 4.0;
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
    }
    let screen: Vec<Pos2> = pts.iter().map(|p| to_screen(p.0, p.1)).collect();
    // A label under each point, left out where it would run into the one before.
    let mut used_to = f32::NEG_INFINITY;
    for (p, at) in pts.iter().zip(&screen) {
        let galley = painter.layout_no_wrap(format!("{:.0}", p.0), font.clone(), weak);
        let left = at.x - galley.size().x / 2.0;
        if left > used_to + 4.0 {
            used_to = left + galley.size().x;
            painter.galley(pos2(left, inner.bottom() + 3.0), galley, weak);
        }
    }
    painter.text(
        pos2(inner.center().x, rect.bottom() - 2.0),
        Align2::CENTER_BOTTOM,
        if by_elements {
            "Number of elements"
        } else {
            "Pass number"
        },
        font.clone(),
        text,
    );
    if let Some(t) = target {
        let y = to_screen(xmin, t).y;
        painter.extend(Shape::dashed_line(
            &[pos2(inner.left(), y), pos2(inner.right(), y)],
            Stroke::new(1.5, attention),
            8.0,
            5.0,
        ));
        painter.text(
            pos2(inner.right() - 4.0, y - 2.0),
            Align2::RIGHT_BOTTOM,
            format!("Target {t} %"),
            font,
            attention,
        );
    }
    let colour = Color32::from_rgb(60, 110, 200);
    for pair in screen.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(1.5, colour));
    }
    for at in &screen {
        painter.circle_filled(*at, 4.0, colour);
    }
}
