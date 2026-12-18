//! Where the heads-up button row goes: centred on the view's width at the top, never over
//! the part information (top left) or the top-right items (the Section panel, the corner
//! view cube). The row's width is measured, not counted, so it works for any number of
//! buttons.

use egui::{Pos2, Rect, vec2};

/// Free space between the part information and the row.
pub const GAP: f32 = 12.0;
/// Space kept free at the right edge for the corner view cube.
pub const RIGHT_MARGIN: f32 = 8.0;
/// Width the Section panel takes at the top right (its width plus margins).
pub const SECTION_PANEL: f32 = 280.0;
/// Space between the top of the view and the row, and between the two lines.
pub const TOP: f32 = 4.0;

/// Where the row is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Top-left corner of the row.
    pub at: Pos2,
    /// The row did not fit beside the part information and sits on a line of its own
    /// below it.
    pub wrapped: bool,
}

/// Places a row of `row` size in `area`. `info` is the part information's rectangle and
/// `right_reserved` the width kept free at the right edge.
///
/// The row is centred on the area's width. If that would put it left of the part
/// information's right edge plus [`GAP`], it moves right. If it then runs past the right
/// reserve, it goes on a second line below the part information, centred (and no further
/// left than the area's edge).
pub fn place(area: Rect, info: Rect, row: egui::Vec2, right_reserved: f32) -> Placement {
    let centred = area.center().x - row.x / 2.0;
    let min_x = info.right() + GAP;
    let max_right = area.right() - right_reserved;
    let x = centred.max(min_x);
    if x + row.x <= max_right {
        return Placement {
            at: Pos2::new(x, area.top() + TOP),
            wrapped: false,
        };
    }
    Placement {
        at: Pos2::new(centred.max(area.left() + 6.0), info.bottom() + TOP),
        wrapped: true,
    }
}

/// The top-left corner of the work tree overlay: below the part information (and below
/// the row when that is on its own line). It does not depend on where the row is
/// otherwise.
pub fn overlay_anchor(area: Rect, info: Rect, placed: Placement, row_height: f32) -> Pos2 {
    let below = if placed.wrapped {
        placed.at.y + row_height
    } else {
        info.bottom()
    };
    Pos2::new(area.left() + 8.0, below.max(info.bottom()) + 8.0)
}

/// Rectangle of the row once placed.
pub fn rect(placed: Placement, row: egui::Vec2) -> Rect {
    Rect::from_min_size(placed.at, vec2(row.x, row.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(w: f32) -> Rect {
        Rect::from_min_size(Pos2::new(250.0, 90.0), vec2(w, 700.0))
    }

    fn info(a: Rect) -> Rect {
        Rect::from_min_size(a.min + vec2(6.0, 4.0), vec2(190.0, 54.0))
    }

    #[test]
    fn a_wide_view_centres_the_row_within_one_pixel_for_any_button_count() {
        let a = area(1500.0);
        for buttons in [6.0_f32, 11.0, 14.0] {
            let row = vec2(buttons * 34.0, 22.0);
            let p = place(a, info(a), row, RIGHT_MARGIN);
            assert!(!p.wrapped);
            let centre = rect(p, row).center().x;
            assert!((centre - a.center().x).abs() <= 1.0, "{buttons}: {centre}");
            assert_eq!(p.at.y, a.top() + TOP);
        }
    }

    #[test]
    fn a_narrow_view_never_covers_the_part_information() {
        for w in [500.0_f32, 600.0, 700.0, 850.0, 1000.0] {
            let a = area(w);
            let i = info(a);
            let row = vec2(11.0 * 34.0, 22.0);
            let p = place(a, i, row, RIGHT_MARGIN);
            assert!(!rect(p, row).intersects(i), "width {w}");
            assert!(rect(p, row).right() <= a.right() || p.wrapped);
            // Moved right of the information with its gap, or on its own line.
            assert!(p.wrapped || p.at.x >= i.right() + GAP - 0.01, "width {w}");
        }
    }

    #[test]
    fn the_section_panel_at_the_top_right_is_not_covered() {
        let a = area(1000.0);
        let row = vec2(11.0 * 34.0, 22.0);
        let p = place(a, info(a), row, SECTION_PANEL);
        assert!(p.wrapped || rect(p, row).right() <= a.right() - SECTION_PANEL);
    }

    #[test]
    fn the_work_tree_overlay_does_not_move_with_the_row() {
        let a = area(1500.0);
        let i = info(a);
        let anchors: Vec<Pos2> = [200.0_f32, 400.0, 900.0]
            .iter()
            .map(|w| {
                let row = vec2(*w, 22.0);
                overlay_anchor(a, i, place(a, i, row, RIGHT_MARGIN), 22.0)
            })
            .collect();
        assert!(anchors.windows(2).all(|p| p[0] == p[1]));
        assert_eq!(anchors[0], Pos2::new(a.left() + 8.0, i.bottom() + 8.0));
    }
}
