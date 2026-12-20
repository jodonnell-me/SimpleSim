//! The colour bar ("legend") of the result plot: a title with the unit, 64 colour slices,
//! nine labelled values and, when the deformed shape is shown, its scale.
//!
//! Drawn with the egui painter over the viewport (bottom left).

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};

use super::plots::{Plot, legend_labels};
use crate::view3d::ColorMap;
use crate::view3d::colormap::normalise;

/// Height of the colour bar (points).
const BAR_HEIGHT: f32 = 200.0;
/// Width of the colour bar (points).
const BAR_WIDTH: f32 = 18.0;
/// Number of colour slices in the bar.
const SLICES: usize = 64;

/// Height of the strip under the colour bar that holds the ◀ ▶ plot buttons (points).
pub const BUTTON_STRIP: f32 = 30.0;

/// The part of `area` the colour bar may use in the window: `area` without the strip at
/// the bottom for the plot buttons (`results::plot_buttons`).
pub fn bar_area(area: Rect) -> Rect {
    Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - BUTTON_STRIP))
}

/// Where [`draw`] puts the legend's panel in `area`: the bottom-right corner, 190 points
/// wide or wider for a title `title_width` points long, taller when the deformed-shape
/// label is shown.
pub fn panel_rect(area: Rect, title_width: f32, deform: bool) -> Rect {
    let deform_height = if deform { 22.0 } else { 0.0 };
    let size = vec2(
        190.0_f32.max(title_width + 20.0),
        BAR_HEIGHT + 22.0 + deform_height + 24.0,
    );
    Rect::from_min_size(
        pos2(area.right() - 12.0 - size.x, area.bottom() - 12.0 - size.y),
        size,
    )
}

/// Draws the legend in the bottom-right corner of `area` (the work tree overlay sits on
/// the left). `title` is the colour bar's title (see `plots::legend_title`); `range` is
/// the colour range of the shown plot; `deform` is the deformed-shape label, if that
/// shape is shown. The panel widens to fit a long title.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &Painter,
    area: Rect,
    plot: Plot,
    title: &str,
    range: [f64; 2],
    color_map: ColorMap,
    dark: bool,
    deform: Option<&str>,
) {
    let [lo, hi] = range;
    let reverse = plot == Plot::FactorOfSafety;
    let (background, foreground) = if dark {
        (Color32::from_black_alpha(170), Color32::from_gray(235))
    } else {
        (Color32::from_white_alpha(220), Color32::from_gray(30))
    };

    let title_height = 22.0;
    let title_font = FontId::proportional(13.0);
    let title_width = painter
        .layout_no_wrap(title.to_owned(), title_font.clone(), foreground)
        .size()
        .x;
    let panel = panel_rect(area, title_width, deform.is_some());
    painter.rect_filled(panel, 0.0, background);

    let top_left = panel.left_top() + vec2(10.0, 10.0);
    painter.text(top_left, Align2::LEFT_TOP, title, title_font, foreground);

    let bar = Rect::from_min_size(
        top_left + vec2(0.0, title_height),
        vec2(BAR_WIDTH, BAR_HEIGHT),
    );
    let slice_height = BAR_HEIGHT / SLICES as f32;
    for k in 0..SLICES {
        // Top slice is the high end of the range.
        let value = hi - (hi - lo) * (k as f64 + 0.5) / SLICES as f64;
        let colour = color_map.color32(normalise(value, lo, hi, reverse));
        let slice = Rect::from_min_size(
            bar.left_top() + vec2(0.0, k as f32 * slice_height),
            vec2(BAR_WIDTH, slice_height + 0.5),
        );
        painter.rect_filled(slice, 0.0, colour);
    }
    painter.rect_stroke(
        bar,
        0.0,
        Stroke::new(1.0, foreground),
        egui::StrokeKind::Inside,
    );

    for (i, label) in legend_labels(plot, range).iter().enumerate() {
        let y = bar.bottom() - BAR_HEIGHT * i as f32 / 8.0;
        painter.text(
            pos2(bar.right() + 6.0, y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.0),
            foreground,
        );
    }

    if let Some(text) = deform {
        painter.text(
            Pos2::new(top_left.x, panel.bottom() - 8.0),
            Align2::LEFT_BOTTOM,
            text,
            FontId::proportional(12.0),
            foreground,
        );
    }
}
