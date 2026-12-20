//! Where the heads-up button row goes: centred on the view's width at the top, never over
//! the part information (top left) or the top-right items (the Section panel, the corner
//! view cube). The row's width is measured, not counted, so it works for any number of
//! buttons.

use egui::{Pos2, Rect, vec2};

#[cfg(test)]
use super::top_right::{CUBE_RESERVE, ISO_CONTENT, reserved_width};

/// Free space between the part information and the row.
pub const GAP: f32 = 12.0;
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
/// reserve, it goes on a second line below the part information, centred, and moved left
/// as needed to stay clear of the right reserve (never past the area's left edge).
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
    // Own line: centred, but still inside the left edge and clear of the right reserve
    // (when the row is wider than that, the left edge wins).
    let left = area.left() + 6.0;
    Placement {
        at: Pos2::new(
            centred.min(max_right - row.x).max(left),
            info.bottom() + TOP,
        ),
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
    Pos2::new(
        area.left() + super::work_tree::LEFT_GAP,
        below.max(info.bottom()) + 8.0,
    )
}

/// Memory id under which the viewport keeps the row's measured size.
pub fn size_id() -> egui::Id {
    egui::Id::unique("heads_up_row_size")
}

/// Memory id under which the viewport keeps the row's rectangle as last drawn (for tests).
pub fn rect_id() -> egui::Id {
    egui::Id::unique("heads_up_row_rect")
}

/// Rectangle of the row once placed.
pub fn rect(placed: Placement, row: egui::Vec2) -> Rect {
    Rect::from_min_size(placed.at, vec2(row.x, row.y))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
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
            let p = place(a, info(a), row, CUBE_RESERVE);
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
            let p = place(a, i, row, CUBE_RESERVE);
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
        let reserve = reserved_width(true, false, false);
        let p = place(a, info(a), row, reserve);
        assert!(p.wrapped || rect(p, row).right() <= a.right() - reserve);
    }

    #[test]
    fn the_row_never_overlaps_the_corner_cube_when_no_panel_is_open() {
        for w in [500.0_f32, 700.0, 900.0, 1100.0, 1500.0] {
            let a = area(w);
            let row = vec2(12.0 * 34.0, 22.0);
            let reserve = reserved_width(false, false, true);
            let p = place(a, info(a), row, reserve);
            let cube = super::super::corner_cube::rect(a);
            let r = rect(p, row);
            // Wider than the space left of the cube (left edge wins): then it is the
            // only case allowed to touch.
            assert!(
                !r.intersects(cube) || p.at.x <= a.left() + 6.01,
                "width {w}: {r:?}"
            );
        }
    }

    #[test]
    fn the_iso_panel_at_the_top_right_is_not_covered_either() {
        for w in [900.0_f32, 1000.0, 1200.0, 1500.0] {
            let a = area(w);
            let row = vec2(12.0 * 34.0, 22.0);
            let reserve = reserved_width(false, true, false);
            assert!(reserve > ISO_CONTENT);
            let p = place(a, info(a), row, reserve);
            assert!(
                rect(p, row).right() <= a.right() - reserve,
                "width {w}: right edge {}",
                rect(p, row).right()
            );
        }
    }

    #[test]
    fn a_wrapped_row_also_keeps_clear_of_the_right_reserve() {
        // Too narrow to fit beside the info: the row is on its own line, centred where
        // possible and never into the reserve.
        let a = area(560.0);
        let row = vec2(380.0, 22.0);
        for reserve in [
            CUBE_RESERVE,
            reserved_width(true, false, false),
            reserved_width(false, true, false),
        ] {
            let p = place(a, info(a), row, reserve);
            assert!(p.wrapped, "reserve {reserve}");
            assert!(p.at.x >= a.left() + 6.0 - 0.01);
            assert!(
                rect(p, row).right() <= a.right() - reserve + 0.01 || p.at.x <= a.left() + 6.01,
                "reserve {reserve}: {:?}",
                rect(p, row)
            );
        }
    }

    #[test]
    fn the_work_tree_overlay_does_not_move_with_the_row() {
        let a = area(1500.0);
        let i = info(a);
        let anchors: Vec<Pos2> = [200.0_f32, 400.0, 900.0]
            .iter()
            .map(|w| {
                let row = vec2(*w, 22.0);
                overlay_anchor(a, i, place(a, i, row, CUBE_RESERVE), 22.0)
            })
            .collect();
        assert!(anchors.windows(2).all(|p| p[0] == p[1]));
        assert_eq!(anchors[0], Pos2::new(a.left() + 8.0, i.bottom() + 8.0));
    }

    /// Draws the real viewport twice (the row's size is measured on the first frame) in a
    /// wide and a narrow window and checks the row's centre and the overlay's top edge.
    #[test]
    fn the_viewport_centres_the_row_and_leaves_the_overlay_where_it_was() {
        let overlay_id = egui::Id::unique("work_tree_overlay");
        let mut tops = Vec::new();
        for width in [1700.0_f32, 900.0] {
            let mut app =
                crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
            let ctx = egui::Context::default();
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 700.0));
            let mut outs = Vec::new();
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                outs.push(ctx.run_ui(input, |ui| {
                    super::super::viewport::show(&mut app, ui);
                }));
            }
            for mut out in outs {
                out.textures_delta.clear();
            }
            let row: Rect = ctx.data(|d| d.get_temp(rect_id())).unwrap();
            let overlay = ctx.memory(|m| m.area_rect(overlay_id)).unwrap();
            if width > 1500.0 {
                assert!((row.center().x - screen.center().x).abs() <= 1.0, "{row:?}");
            } else {
                // Narrow: right of the part information (the overlay is as wide as it).
                assert!(row.left() >= 6.0 + 100.0, "{row:?}");
            }
            tops.push(overlay.top());
        }
        assert!(
            (tops[0] - tops[1]).abs() < 0.5,
            "overlay top edge moved: {tops:?}"
        );
    }
}
