//! Where the panels at the top right of the 3D view sit, in one place: the Section panel,
//! the Iso / clip panel (below the Section panel when both are open) and, free for it,
//! the corner view cube. The heads-up row uses [`reserved_width`] to stay clear of them.

use egui::{Pos2, Rect, vec2};

/// Distance of a panel from the right and top edges of the view.
pub const EDGE_MARGIN: f32 = 12.0;
/// Width of the Section panel's content.
pub const SECTION_CONTENT: f32 = 250.0;
/// Width of the Iso / clip panel's content.
pub const ISO_CONTENT: f32 = 270.0;
/// What the popup frame adds to the content width (margins and outline).
pub const FRAME_EXTRA: f32 = 14.0;
/// Space between the heads-up row and a panel.
pub const CLEARANCE: f32 = 8.0;
/// Height of the Section panel plus a gap: the Iso / clip panel starts this far lower
/// while the Section panel is open.
pub const SECTION_HEIGHT: f32 = 190.0;
/// Width the corner view cube takes at the top right (its drawing area, its distance from
/// the corner and a little clearance), kept free while the cube is shown.
pub const CUBE_RESERVE: f32 = super::corner_cube::SIZE + super::corner_cube::MARGIN + CLEARANCE;
/// Free space at the right edge when nothing is in the corner (a flat 2D view).
pub const EMPTY_CORNER: f32 = 8.0;

/// Top-right anchor (the panel's right-top corner) of the Section panel.
pub fn section_anchor(area: Rect) -> Pos2 {
    area.right_top() + vec2(-EDGE_MARGIN, EDGE_MARGIN)
}

/// Top-right anchor of the Iso / clip panel.
pub fn iso_anchor(area: Rect, section_on: bool) -> Pos2 {
    let below = if section_on { SECTION_HEIGHT } else { 0.0 };
    area.right_top() + vec2(-EDGE_MARGIN, EDGE_MARGIN + below)
}

/// Width the heads-up row must leave free at the right edge: the panel that is at the
/// top (the Section panel, else the Iso / clip panel), else the corner view cube when it
/// is shown (`cube_shown`, see `corner_cube::hidden_for`), else a small margin.
pub fn reserved_width(section_on: bool, iso_open: bool, cube_shown: bool) -> f32 {
    let content = if section_on {
        SECTION_CONTENT
    } else if iso_open {
        ISO_CONTENT
    } else if cube_shown {
        return CUBE_RESERVE;
    } else {
        return EMPTY_CORNER;
    };
    EDGE_MARGIN + content + FRAME_EXTRA + CLEARANCE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_panel_at_the_top_decides_the_reserve() {
        assert_eq!(reserved_width(false, false, true), CUBE_RESERVE);
        assert_eq!(reserved_width(false, false, false), EMPTY_CORNER);
        let section = reserved_width(true, false, false);
        let iso = reserved_width(false, true, false);
        assert!(section > SECTION_CONTENT && iso > ISO_CONTENT && iso > section);
        // With both open the Section panel is on top and the Iso panel below it.
        assert_eq!(reserved_width(true, true, false), section);
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        assert!(iso_anchor(area, true).y > section_anchor(area).y);
        assert_eq!(iso_anchor(area, false), section_anchor(area));
    }
}
