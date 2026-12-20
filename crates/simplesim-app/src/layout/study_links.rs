//! The coloured link arrows of the study manager (issue #275, `docs/UI.md` "0.9.1 — owner
//! decisions 2026-12-20", part 5).
//!
//! Each recorded link (`Project::links`, see `simplesim_core::links`) is drawn as a curved
//! arrow from the cell of the study it was linked from to the same cell of the study it
//! was linked to, and both cells get an edge in the link's colour. The colour comes from
//! the number stored on the link, so it stays the same while the link exists. The arrows
//! are only a picture: they take no clicks (Unlink stays on right-clicking the cell).

use egui::epaint::CubicBezierShape;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use simplesim_core::links::{COLOUR_COUNT, link_of};
use simplesim_core::{CellKind, CellLink, Project, StudyId};

/// The link colours as (light mode, dark mode) pairs, `COLOUR_COUNT` of them.
///
/// The hues follow the colour-blind-safe set of Okabe and Ito ("Color Universal Design",
/// 2008: orange, sky blue, bluish green, yellow, blue, vermillion, reddish purple, and
/// black, here grey) — source to be checked. Each hue has a darker shade for light mode
/// and a lighter one for dark mode, so every colour keeps a contrast of at least 3:1 (the
/// WCAG figure for lines and shapes) on the panel and on an active study's green fill in
/// both modes; the test below checks that, and that the eight shades of one mode stay
/// well apart.
/// Red, green and blue of one colour.
type Rgb = (u8, u8, u8);

const COLOURS: [(Rgb, Rgb); COLOUR_COUNT as usize] = [
    ((170, 120, 0), (230, 159, 0)),    // orange
    ((26, 135, 197), (140, 205, 245)), // sky blue
    ((0, 140, 100), (0, 170, 125)),    // bluish green
    ((110, 105, 0), (240, 228, 66)),   // yellow
    ((0, 75, 145), (70, 140, 230)),    // blue
    ((200, 55, 0), (235, 95, 20)),     // vermillion
    ((190, 85, 145), (220, 125, 185)), // reddish purple
    ((90, 90, 90), (170, 170, 170)),   // grey
];

/// The colour of link colour number `index` in light or dark mode. Numbers past the end
/// wrap around.
pub fn colour(index: u8, dark: bool) -> Color32 {
    let (light, night) = COLOURS[usize::from(index % COLOUR_COUNT)];
    let (r, g, b) = if dark { night } else { light };
    Color32::from_rgb(r, g, b)
}

/// The edge colour of a study's cell: the colour of the link that points at it, else of
/// a link that starts at it. `None` when the cell is not linked.
pub fn cell_edge(project: &Project, study: StudyId, cell: CellKind, dark: bool) -> Option<Color32> {
    link_of(project, study, cell).map(|l| colour(l.colour, dark))
}

/// Line width of an arrow and of a linked cell's edge at zoom 1 (points).
pub const WIDTH: f32 = 2.0;

/// The four points of the cubic curve of an arrow from the cell at `from` to the cell at
/// `to` (both in the same row). It starts on the top edge of `from`, a quarter of the
/// width in from its middle towards `to`, rises above the row by `lift` (more for studies
/// further apart) and comes straight down onto the top edge of `to`, a quarter of the
/// width in from its middle towards `from`.
pub fn arrow_curve(from: Rect, to: Rect, lift: f32) -> [Pos2; 4] {
    let towards = if to.center().x >= from.center().x {
        1.0
    } else {
        -1.0
    };
    let start = Pos2::new(from.center().x + towards * from.width() * 0.25, from.top());
    let end = Pos2::new(to.center().x - towards * to.width() * 0.25, to.top());
    let span = ((end.x - start.x).abs() / from.width().max(1.0)).max(1.0);
    let rise = lift * (0.6 + 0.3 * span).min(2.5);
    [
        start,
        start - Vec2::new(0.0, rise),
        end - Vec2::new(0.0, rise),
        end,
    ]
}

/// The arrowhead at the end of a curve: a triangle whose tip is the end point, pointing
/// along the curve's last direction.
pub fn arrowhead(curve: &[Pos2; 4], size: f32) -> [Pos2; 3] {
    let tip = curve[3];
    let dir = (tip - curve[2]).normalized();
    let dir = if dir.is_finite() && dir != Vec2::ZERO {
        dir
    } else {
        Vec2::new(0.0, 1.0)
    };
    let side = Vec2::new(-dir.y, dir.x) * size * 0.5;
    let back = tip - dir * size;
    [tip, back + side, back - side]
}

/// Draws every link whose two cells were drawn this frame. `rects` holds where each
/// study's cells are; `row` is the height of one cell row (it sets how high arrows rise);
/// `scale` is the manager's zoom.
pub fn paint(
    painter: &Painter,
    links: &[CellLink],
    rects: &[(StudyId, CellKind, Rect)],
    row: f32,
    scale: f32,
    dark: bool,
) {
    let rect_of = |study: StudyId, cell: CellKind| {
        rects
            .iter()
            .find(|(s, c, _)| *s == study && *c == cell)
            .map(|(_, _, r)| *r)
    };
    for link in links {
        let (Some(from), Some(to)) = (rect_of(link.from, link.cell), rect_of(link.to, link.cell))
        else {
            continue;
        };
        let c = colour(link.colour, dark);
        let curve = arrow_curve(from, to, row);
        // Stop the line at the arrowhead's back so its end does not poke through the tip.
        let head = arrowhead(&curve, 8.0 * scale);
        let mut line = curve;
        line[3] = Pos2::new((head[1].x + head[2].x) * 0.5, (head[1].y + head[2].y) * 0.5);
        painter.add(CubicBezierShape::from_points_stroke(
            line,
            false,
            Color32::TRANSPARENT,
            Stroke::new(WIDTH * scale, c),
        ));
        painter.add(Shape::convex_polygon(head.to_vec(), c, Stroke::NONE));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::layout::material_bands::contrast;

    #[test]
    fn every_colour_reads_on_both_backgrounds_and_they_stay_apart() {
        for dark in [false, true] {
            // The panel (egui's default panel fill) and an active study's fill, as drawn
            // by `study_manager::draw_column`.
            let backgrounds = if dark {
                [Color32::from_gray(27), Color32::from_rgb(28, 58, 36)]
            } else {
                [Color32::from_gray(248), Color32::from_rgb(214, 238, 214)]
            };
            let all: Vec<Color32> = (0..COLOUR_COUNT).map(|i| colour(i, dark)).collect();
            for c in &all {
                for bg in backgrounds {
                    assert!(contrast(*c, bg) >= 3.0, "{c:?} on {bg:?} (dark {dark})");
                }
            }
            for (i, a) in all.iter().enumerate() {
                for b in all.iter().skip(i + 1) {
                    let d = [(a.r(), b.r()), (a.g(), b.g()), (a.b(), b.b())]
                        .iter()
                        .map(|(x, y)| (f32::from(*x) - f32::from(*y)).powi(2))
                        .sum::<f32>()
                        .sqrt();
                    assert!(d >= 60.0, "{a:?} and {b:?} are too alike (dark {dark})");
                }
            }
        }
    }

    #[test]
    fn colour_numbers_wrap() {
        assert_eq!(colour(COLOUR_COUNT, true), colour(0, true));
        assert_ne!(colour(0, false), colour(0, true));
    }

    fn cell(x: f32, y: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), Vec2::new(200.0, 20.0))
    }

    #[test]
    fn arrow_ends_are_on_the_right_cells_and_the_head_points_into_the_target() {
        let (a, b) = (cell(0.0, 100.0), cell(216.0, 100.0));
        for (from, to) in [(a, b), (b, a)] {
            let curve = arrow_curve(from, to, 20.0);
            let on_top =
                |p: Pos2, r: Rect| (p.y - r.top()).abs() < 1e-4 && r.x_range().contains(p.x);
            assert!(
                on_top(curve[0], from),
                "start {:?} not on {from:?}",
                curve[0]
            );
            assert!(on_top(curve[3], to), "end {:?} not on {to:?}", curve[3]);
            // Above the row in between.
            assert!(curve[1].y < from.top() && curve[2].y < to.top());
            let head = arrowhead(&curve, 8.0);
            assert_eq!(head[0], curve[3]);
            // The head's back is above the tip: it points down into the target cell.
            assert!(head[1].y < head[0].y && head[2].y < head[0].y);
        }
    }

    #[test]
    fn arrows_further_apart_rise_higher() {
        let near = arrow_curve(cell(0.0, 100.0), cell(216.0, 100.0), 20.0);
        let far = arrow_curve(cell(0.0, 100.0), cell(648.0, 100.0), 20.0);
        assert!(far[1].y < near[1].y);
    }

    /// Every source file under `src/` (recursively).
    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn the_old_linked_mark_is_gone_from_the_ui() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&src, &mut files);
        assert!(files.len() > 20);
        // Built at run time so this file does not hold the character itself.
        let mark = char::from_u32(0x21C4).unwrap().to_string();
        let escapes = ["21c4", "21C4"].map(|hex| format!("\\u{{{hex}}}"));
        for file in &files {
            let text = std::fs::read_to_string(file).unwrap();
            assert!(
                !text.contains(&mark),
                "{} still has the old linked mark",
                file.display()
            );
            for e in &escapes {
                assert!(
                    !text.contains(e.as_str()),
                    "{} still has {e}",
                    file.display()
                );
            }
        }
        // The study manager's own files no longer draw the arrows-left-right icon.
        for name in ["study_manager.rs", "study_drag.rs", "study_fold.rs"] {
            let text = std::fs::read_to_string(src.join("layout").join(name)).unwrap();
            assert!(!text.contains("ARROWS_LEFT_RIGHT"), "{name}");
        }
    }
}
