//! Where the panes of Compare go: 2 side by side, 3 in three columns, 4 in a 2 × 2 grid
//! (`docs/UI.md`, "Compare").

use egui::{Rect, pos2};

/// Gap between two panes (points); a thin line is drawn in it.
pub const GAP: f32 = 2.0;

/// Width of the strip on the right that holds the one colour bar of every pane (points),
/// so the colour bar never covers a pane. Fits a legend title up to 200 points long.
pub const LEGEND_STRIP: f32 = 236.0;

/// Splits the area under the bar into the panes' area (left) and the colour bar's strip
/// (right, [`LEGEND_STRIP`] wide).
pub fn split_legend(area: Rect) -> (Rect, Rect) {
    let x = (area.right() - LEGEND_STRIP).max(area.left());
    (
        Rect::from_min_max(area.min, pos2(x, area.bottom())),
        Rect::from_min_max(pos2(x, area.top()), area.max),
    )
}

/// The rectangles of `count` equal panes inside `area`, in study order (left to right,
/// then top to bottom). One pane fills the area; more than four are not laid out (Compare
/// never shows more than four).
pub fn pane_rects(area: Rect, count: usize) -> Vec<Rect> {
    let (cols, rows) = match count {
        0 => return Vec::new(),
        1 => (1, 1),
        2 => (2, 1),
        3 => (3, 1),
        4 => (2, 2),
        _ => return Vec::new(),
    };
    let w = (area.width() - GAP * (cols - 1) as f32) / cols as f32;
    let h = (area.height() - GAP * (rows - 1) as f32) / rows as f32;
    (0..count)
        .map(|i| {
            let (c, r) = (i % cols, i / cols);
            let min = pos2(
                area.left() + c as f32 * (w + GAP),
                area.top() + r as f32 * (h + GAP),
            );
            Rect::from_min_size(min, egui::vec2(w.max(1.0), h.max(1.0)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), egui::vec2(1202.0, 802.0))
    }

    #[test]
    fn the_colour_bar_covers_no_pane() {
        let whole = Rect::from_min_size(pos2(0.0, 34.0), egui::vec2(1280.0, 740.0));
        let (panes, strip) = split_legend(whole);
        assert_eq!(strip.width(), LEGEND_STRIP);
        for count in 2..=4 {
            let rects = pane_rects(panes, count);
            // Every title width the strip is made for, with and without the deformed label.
            for title in [0.0, 120.0, 200.0] {
                for deform in [false, true] {
                    let legend = crate::results::legend::panel_rect(strip, title, deform);
                    assert!(strip.contains_rect(legend), "{count} panes, title {title}");
                    for r in &rects {
                        assert!(!legend.intersects(*r), "{count} panes: {legend:?} on {r:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn two_panes_sit_side_by_side_and_four_in_a_grid() {
        let two = pane_rects(area(), 2);
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].width(), 600.0);
        assert_eq!(two[0].height(), 802.0);
        assert_eq!(two[1].left(), two[0].right() + GAP);
        assert_eq!(two[1].right(), area().right());

        let three = pane_rects(area(), 3);
        assert!(three.iter().all(|r| r.top() == 20.0 && r.height() == 802.0));
        assert!((three[2].right() - area().right()).abs() < 1e-3);

        let four = pane_rects(area(), 4);
        assert_eq!(four[0].size(), egui::vec2(600.0, 400.0));
        assert_eq!(four[1].top(), four[0].top());
        assert_eq!(four[2].left(), four[0].left());
        assert_eq!(four[3].bottom(), area().bottom());
        // No pane overlaps another.
        for (i, a) in four.iter().enumerate() {
            for b in four.iter().skip(i + 1) {
                assert!(!a.intersects(b.shrink(0.5)));
            }
        }
        assert!(pane_rects(area(), 5).is_empty());
        assert!(pane_rects(area(), 0).is_empty());
    }
}
