//! The coloured link arrows of the study manager (issue #275, `docs/UI.md` "0.9.1 — owner
//! decisions 2026-12-20", part 5).
//!
//! Each recorded link (`Project::links`, see `simplesim_core::links`) is drawn as a curved
//! arrow from the cell of the study it was linked from to the same cell of the study it
//! was linked to, and both cells get an edge in the link's colour. The colour comes from
//! the number stored on the link, so it stays the same while the link exists. The arrows
//! are only a picture: they take no clicks (Unlink stays on right-clicking the cell).

use egui::epaint::CubicBezierShape;
use egui::{Color32, Pos2, Rect, Shape, Stroke, Vec2};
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

/// Room between two study columns at zoom 1 (points), so an arrow between neighbours
/// has a visible stretch of line and its head.
pub const COLUMN_GAP: f32 = 28.0;

/// The four points of the cubic curve of an arrow from the cell at `from` to the cell at
/// `to` (both in the same row). `pad` is the room between a cell and its column's edge;
/// `row` is the height of one cell row.
///
/// The arrow starts at the edge of `from`'s column that faces `to` (right edge going
/// right, left edge going left), at the middle of the row, and ends with its tip just
/// outside the facing edge of `to`'s column. It never starts or ends on a cell. Arrows are
/// painted behind the columns, whose backgrounds are opaque, so between studies that are
/// not neighbours only the stretches in the gaps between columns show, and no line is
/// ever drawn over a cell's text. A longer hop bows up a little (at most 0.45 of a row,
/// so it stays beside its own row), which keeps arrows of the same row apart in a gap.
pub fn arrow_curve(from: Rect, to: Rect, pad: f32, row: f32) -> [Pos2; 4] {
    let towards = if to.center().x >= from.center().x {
        1.0
    } else {
        -1.0
    };
    let (start_x, end_x) = if towards > 0.0 {
        (from.right() + pad, to.left() - pad - 1.0)
    } else {
        (from.left() - pad, to.right() + pad + 1.0)
    };
    let start = Pos2::new(start_x, from.center().y);
    let end = Pos2::new(end_x, to.center().y);
    let dx = end.x - start.x;
    // Columns skipped over: 0 for neighbours.
    let skipped = (dx.abs() / (from.width() + 2.0 * pad).max(1.0)).floor();
    let bow = row * (0.15 * skipped).min(0.45);
    // A cubic whose two inner points sit 4/3 of the bow above the ends rises by the bow.
    let up = Vec2::new(0.0, -bow * 4.0 / 3.0);
    [
        start,
        start + Vec2::new(dx / 3.0, 0.0) + up,
        end - Vec2::new(dx / 3.0, 0.0) + up,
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

/// The shapes of every link whose two cells were drawn this frame. `rects` holds where
/// each study's cells are; `pad` is the room between a cell and its column's edge, `row`
/// the height of one cell row and `scale` the manager's zoom. The caller paints them
/// behind the columns (see [`arrow_curve`]).
pub fn shapes(
    links: &[CellLink],
    rects: &[(StudyId, CellKind, Rect)],
    pad: f32,
    row: f32,
    scale: f32,
    dark: bool,
) -> Vec<Shape> {
    let mut out = Vec::new();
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
        let curve = arrow_curve(from, to, pad, row);
        // Stop the line at the arrowhead's back so its end does not poke through the tip.
        let head = arrowhead(&curve, 8.0 * scale);
        let mut line = curve;
        line[3] = Pos2::new((head[1].x + head[2].x) * 0.5, (head[1].y + head[2].y) * 0.5);
        out.push(Shape::CubicBezier(CubicBezierShape::from_points_stroke(
            line,
            false,
            Color32::TRANSPARENT,
            Stroke::new(WIDTH * scale, c),
        )));
        out.push(Shape::convex_polygon(head.to_vec(), c, Stroke::NONE));
    }
    out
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

    const PAD: f32 = 6.0;
    const ROW: f32 = 20.0;

    /// Cell `col` of a row of columns 200 wide (cells 188 wide) with `COLUMN_GAP` between.
    fn cell_at(col: f32) -> Rect {
        let x = col * (200.0 + COLUMN_GAP) + PAD;
        Rect::from_min_size(Pos2::new(x, 100.0), Vec2::new(200.0 - 2.0 * PAD, ROW))
    }

    fn column_of(cell: Rect) -> Rect {
        cell.expand(PAD)
    }

    fn point(c: &[Pos2; 4], t: f32) -> Pos2 {
        let u = 1.0 - t;
        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        let mut p = Vec2::ZERO;
        for (k, q) in c.iter().enumerate() {
            p += q.to_vec2() * w[k];
        }
        p.to_pos2()
    }

    #[test]
    fn arrow_ends_sit_outside_the_cells_at_the_facing_column_edges() {
        for (a, b) in [(0.0, 1.0), (1.0, 0.0), (0.0, 3.0), (3.0, 1.0)] {
            let (from, to) = (cell_at(a), cell_at(b));
            let curve = arrow_curve(from, to, PAD, ROW);
            let (start, end) = (curve[0], curve[3]);
            // Outside every cell and every column of the row.
            for c in 0..4 {
                let col = column_of(cell_at(c as f32));
                assert!(!cell_at(c as f32).contains(start) && !cell_at(c as f32).contains(end));
                assert!(start.x <= col.left() || start.x >= col.right(), "{start:?}");
                assert!(end.x < col.left() || end.x > col.right(), "{end:?}");
            }
            // On the edges that face each other, at the middle of the row.
            let (fc, tc) = (column_of(from), column_of(to));
            if b > a {
                assert_eq!(start.x, fc.right());
                assert!(end.x < tc.left() && tc.left() - end.x <= 1.0 + 1e-4);
            } else {
                assert_eq!(start.x, fc.left());
                assert!(end.x > tc.right() && end.x - tc.right() <= 1.0 + 1e-4);
            }
            assert_eq!(start.y, from.center().y);
            assert_eq!(end.y, to.center().y);
            // The head's tip is the end and it points at the target.
            let head = arrowhead(&curve, 8.0);
            assert_eq!(head[0], end);
            let back = (head[1].x + head[2].x) * 0.5;
            assert_eq!(back < end.x, b > a);
        }
    }

    #[test]
    fn neighbours_are_joined_inside_the_gap_and_every_arrow_stays_beside_its_row() {
        let (a, b) = (cell_at(0.0), cell_at(1.0));
        let curve = arrow_curve(a, b, PAD, ROW);
        for i in 0..=20 {
            let p = point(&curve, i as f32 / 20.0);
            assert!(
                p.x >= column_of(a).right() && p.x < column_of(b).left(),
                "{p:?}"
            );
        }
        for (x, y) in [(0.0, 3.0), (3.0, 0.0), (0.0, 2.0)] {
            let curve = arrow_curve(cell_at(x), cell_at(y), PAD, ROW);
            for i in 0..=40 {
                let p = point(&curve, i as f32 / 40.0);
                assert!(
                    (p.y - a.center().y).abs() <= ROW * 0.5,
                    "{p:?} leaves its row"
                );
            }
        }
    }

    #[test]
    fn longer_hops_bow_more() {
        let near = arrow_curve(cell_at(0.0), cell_at(1.0), PAD, ROW);
        let far = arrow_curve(cell_at(0.0), cell_at(3.0), PAD, ROW);
        assert!(far[1].y < near[1].y);
        assert_eq!(near[1].y, near[0].y);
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
