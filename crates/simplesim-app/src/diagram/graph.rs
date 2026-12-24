//! Draws one graph with the egui painter (no plotting library): axes with ticks, the
//! lines (a gap in the data is a gap in the line), rings for points just outside the part,
//! a legend and a read-out under the pointer.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::data::{Graph, GraphKind, Series};

/// Room left of the plot for the tick labels (points).
const LEFT: f32 = 62.0;
/// Room under the plot for the tick labels.
const BOTTOM: f32 = 36.0;

/// A number for a tick label: short, plain.
pub fn short(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if !(1e-3..1e6).contains(&a) {
        return format!("{v:.2e}");
    }
    let text = if a >= 100.0 {
        format!("{v:.0}")
    } else if a >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    };
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// "Nice" tick values covering `lo..=hi` (about `want` of them).
pub fn ticks(lo: f64, hi: f64, want: usize) -> Vec<f64> {
    let span = hi - lo;
    if !(span.is_finite() && span > 0.0) {
        return vec![lo];
    }
    let raw = span / want.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * mag)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * mag);
    let first = (lo / step).ceil() as i64;
    let last = (hi / step).floor() as i64;
    (first..=last).map(|k| k as f64 * step).collect()
}

/// The data range of all series, with zero kept in view and a little room.
pub fn bounds(series: &[Series]) -> Option<([f64; 2], [f64; 2])> {
    let xs: Vec<f64> = series
        .iter()
        .flat_map(|s| s.xs.iter().copied())
        .filter(|x| x.is_finite())
        .collect();
    let pts: Vec<[f64; 2]> = series
        .iter()
        .flat_map(|s| s.points.iter().flatten().copied())
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();
    if pts.is_empty() {
        return None;
    }
    let fold = |i: usize| {
        pts.iter()
            .map(|p| p[i])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    };
    // The x range covers every sample, so a stretch with no value stays visible as a gap.
    let (x0, x1) = xs
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(*v), hi.max(*v))
        });
    let (x0, x1) = if x0.is_finite() { (x0, x1) } else { fold(0) };
    let (mut y0, mut y1) = fold(1);
    y0 = y0.min(0.0);
    y1 = y1.max(0.0);
    if y1 - y0 <= 0.0 {
        y0 -= 1.0;
        y1 += 1.0;
    }
    let pad = (y1 - y0) * 0.06;
    let x1 = if x1 - x0 > 0.0 { x1 } else { x0 + 1.0 };
    Some(([x0, x1], [y0 - pad, y1 + pad]))
}

fn color(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A value marked on a graph: where (x, y) and what to write there.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// The point, in the graph's units.
    pub at: [f64; 2],
    /// The label.
    pub text: String,
}

/// Draws the graph `height` points tall, as wide as the space allows.
pub fn draw(ui: &mut Ui, graph: &Graph, height: f32) {
    draw_room(ui, graph, height, &[], 10.0);
}

/// [`draw`] with points marked and labelled.
pub fn draw_marked(ui: &mut Ui, graph: &Graph, height: f32, marks: &[Mark]) {
    // Room for the last number under the axis.
    draw_room(ui, graph, height, marks, 22.0);
}

/// The graph with `room` points right of the plot.
fn draw_room(ui: &mut Ui, graph: &Graph, height: f32, marks: &[Mark], room: f32) {
    let title = ui.strong(&graph.title);
    if let Some(note) = &graph.note {
        title.on_hover_text(note);
    }
    ui.horizontal_wrapped(|ui| {
        for s in &graph.series {
            ui.colored_label(color(s.color), format!("— {}", s.name));
        }
        if graph
            .series
            .iter()
            .any(|s| s.near_boundary.iter().any(|n| *n))
        {
            ui.label("○ just outside the part");
        }
    });
    if graph.kind == GraphKind::Axial {
        ui.label(
            egui::RichText::new(
                "A small axial force on a cut with none by statics is stress recovery error.",
            )
            .weak(),
        );
    }
    let width = ui.available_width().max(200.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let text = ui.visuals().text_color();
    let faint = ui.visuals().weak_text_color();
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    let plot = Rect::from_min_max(
        pos2(rect.left() + LEFT, rect.top() + 18.0),
        pos2(rect.right() - room, rect.bottom() - BOTTOM),
    );
    let Some((xr, yr)) = bounds(&graph.series) else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Nothing to draw: the cuts or the path are outside the part.",
            FontId::proportional(13.0),
            faint,
        );
        return;
    };
    let to_screen = |p: [f64; 2]| -> Pos2 {
        pos2(
            plot.left() + ((p[0] - xr[0]) / (xr[1] - xr[0])) as f32 * plot.width(),
            plot.bottom() - ((p[1] - yr[0]) / (yr[1] - yr[0])) as f32 * plot.height(),
        )
    };
    for t in ticks(yr[0], yr[1], 4) {
        let y = to_screen([xr[0], t]).y;
        let zero = t == 0.0;
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(
                if zero { 1.2 } else { 0.5 },
                if zero { text } else { faint },
            ),
        );
        painter.text(
            pos2(plot.left() - 4.0, y),
            Align2::RIGHT_CENTER,
            short(t),
            FontId::proportional(11.0),
            text,
        );
    }
    for t in ticks(xr[0], xr[1], 5) {
        let x = to_screen([t, yr[0]]).x;
        painter.line_segment(
            [pos2(x, plot.bottom()), pos2(x, plot.bottom() + 3.0)],
            Stroke::new(1.0, text),
        );
        painter.text(
            pos2(x, plot.bottom() + 4.0),
            Align2::CENTER_TOP,
            short(t),
            FontId::proportional(11.0),
            text,
        );
    }
    painter.rect_stroke(plot, 0.0, Stroke::new(1.0, faint), egui::StrokeKind::Inside);
    for s in &graph.series {
        let stroke = Stroke::new(1.8, color(s.color));
        let mut run: Vec<Pos2> = Vec::new();
        let flush = |run: &mut Vec<Pos2>| {
            if run.len() > 1 {
                painter.add(egui::Shape::line(std::mem::take(run), stroke));
            } else if let Some(p) = run.pop() {
                painter.circle_filled(p, 2.0, stroke.color);
            }
            run.clear();
        };
        for (i, p) in s.points.iter().enumerate() {
            match p {
                Some(p) => {
                    let at = to_screen(*p);
                    run.push(at);
                    if s.near_boundary.get(i).copied().unwrap_or(false) {
                        painter.circle_stroke(at, 3.5, Stroke::new(1.2, stroke.color));
                    }
                }
                None => flush(&mut run),
            }
        }
        flush(&mut run);
    }
    let mut placed: Vec<Rect> = Vec::new();
    for mark in marks {
        let at = to_screen(mark.at);
        painter.circle_filled(at, 3.5, text);
        let galley = painter.layout_no_wrap(mark.text.clone(), FontId::proportional(11.0), text);
        let size = galley.size();
        // Right of the point, or left of it near the right edge; above it, or below.
        let x = if at.x + 6.0 + size.x > plot.right() {
            at.x - 6.0 - size.x
        } else {
            at.x + 6.0
        };
        let mut label = Rect::from_min_size(pos2(x, at.y - size.y - 2.0), size);
        if label.top() < rect.top() + 14.0 || placed.iter().any(|r| r.intersects(label)) {
            label = label.translate(vec2(0.0, size.y + 4.0));
        }
        placed.push(label);
        painter.rect_filled(label, 0.0, ui.visuals().extreme_bg_color);
        painter.galley(label.min, galley, text);
    }
    painter.text(
        pos2(plot.center().x, rect.bottom() - 1.0),
        Align2::CENTER_BOTTOM,
        &graph.x_label,
        FontId::proportional(11.0),
        faint,
    );
    painter.text(
        pos2(rect.left() + 2.0, rect.top() + 1.0),
        Align2::LEFT_TOP,
        &graph.y_label,
        FontId::proportional(11.0),
        faint,
    );
    // Read-out: the sample nearest to the pointer along x. Over a gap it says there is no
    // value, never the value of the far side.
    if let Some(pointer) = response.hover_pos().filter(|p| plot.contains(*p)) {
        let x = xr[0] + f64::from((pointer.x - plot.left()) / plot.width()) * (xr[1] - xr[0]);
        let mut lines = Vec::new();
        let mut at_x = None;
        for s in &graph.series {
            let nearest =
                s.xs.iter()
                    .enumerate()
                    .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
                    .map(|(i, _)| i);
            if let Some(i) = nearest {
                at_x = Some(s.xs[i]);
                match s.points.get(i).copied().flatten() {
                    Some(p) => lines.push(format!("{} = {}", s.name, short(p[1]))),
                    None => lines.push(format!("{}: no value here", s.name)),
                }
            }
        }
        if let Some(px) = at_x {
            let sx = to_screen([px, yr[0]]).x;
            painter.line_segment(
                [pos2(sx, plot.top()), pos2(sx, plot.bottom())],
                Stroke::new(1.0, faint),
            );
            response.on_hover_text(format!("at {}\n{}", short(px), lines.join("\n")));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn numbers_are_short_and_plain() {
        assert_eq!(short(0.0), "0");
        assert_eq!(short(1000.0), "1000");
        assert_eq!(short(2.5), "2.5");
        assert_eq!(short(0.12345), "0.123");
        assert_eq!(short(1.5e7), "1.50e7");
        assert_eq!(short(-12.34), "-12.3");
    }

    #[test]
    fn ticks_are_round_numbers_inside_the_range() {
        assert_eq!(ticks(0.0, 10.0, 5), vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
        let t = ticks(-300.0, 900.0, 4);
        assert!(t.contains(&0.0));
        assert!(t.iter().all(|v| (-300.0..=900.0).contains(v)));
        assert_eq!(ticks(5.0, 5.0, 4), vec![5.0]);
    }

    #[test]
    fn bounds_skip_gaps_and_keep_zero_in_view() {
        let s = Series {
            name: "a".into(),
            color: [0; 3],
            xs: vec![0.0, 5.0, 10.0],
            points: vec![Some([0.0, 5.0]), None, Some([10.0, 9.0])],
            near_boundary: vec![false; 3],
        };
        let (x, y) = bounds(&[s]).unwrap();
        assert_eq!(x, [0.0, 10.0]);
        assert!(y[0] < 0.0 && y[1] > 9.0);
        // A path whose last samples have no value still spans them.
        let gap = Series {
            name: "g".into(),
            color: [0; 3],
            xs: vec![0.0, 5.0, 10.0],
            points: vec![Some([0.0, 1.0]), Some([5.0, 2.0]), None],
            near_boundary: vec![false; 3],
        };
        assert_eq!(bounds(&[gap]).unwrap().0, [0.0, 10.0]);
        let empty = Series {
            name: "e".into(),
            color: [0; 3],
            xs: vec![0.0, 1.0],
            points: vec![None, None],
            near_boundary: vec![false; 2],
        };
        assert!(bounds(&[empty]).is_none());
    }
}
