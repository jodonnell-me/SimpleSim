//! The marks of sharp corners over the 3D view: a point in 2D, the line and a point in 3D,
//! each with its message on hover. Like the max and min pins they follow the deformed shape
//! and are not drawn where the section view cuts the part away.

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use glam::Vec4;

use crate::app::SimpleSimApp;
use crate::results::maxmin::node_point;

/// The nearest drawn node of every end of every piece, and of each corner's point, for the
/// deformed shape. Worked out once per set of results.
#[derive(Debug, Default)]
pub struct Cache {
    key: (u64, usize),
    nodes: Vec<CornerNodes>,
}

#[derive(Debug, Default)]
struct CornerNodes {
    point: usize,
    pieces: Vec<[usize; 2]>,
}

/// The index of the node nearest to `p`.
fn nearest(nodes: &[[f64; 3]], p: [f64; 3]) -> usize {
    let distance = |q: &[f64; 3]| (0..3).map(|k| (q[k] - p[k]).powi(2)).sum::<f64>();
    nodes
        .iter()
        .enumerate()
        .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
        .map_or(0, |(i, _)| i)
}

/// Draws the marks of the shown results over `area`, with their hover texts.
pub fn draw(app: &mut SimpleSimApp, ui: &Ui, area: Rect) {
    let Some(corners) = app
        .results
        .results()
        .and_then(|r| r.adaptive.as_deref())
        .map(|a| &a.sharp_corners)
        .filter(|c| !c.is_empty())
    else {
        return;
    };
    let Some(view) = app.view.results() else {
        return;
    };
    let deform = app.view.drawn_scale();
    let cache = &mut app.convergence.marks;
    let key = (app.results.revision(), view.mesh.nodes.len());
    if deform.is_some() && (cache.key != key || cache.nodes.len() != corners.len()) {
        cache.key = key;
        cache.nodes = corners
            .iter()
            .map(|c| CornerNodes {
                point: nearest(&view.mesh.nodes, c.position),
                pieces: c
                    .pieces
                    .iter()
                    .map(|[a, b]| [nearest(&view.mesh.nodes, *a), nearest(&view.mesh.nodes, *b)])
                    .collect(),
            })
            .collect();
    }
    let drawn = |p: [f64; 3], node: Option<usize>| {
        let at = node.and_then(|n| node_point(view, n, deform)).unwrap_or(p);
        at.map(|c| c as f32)
    };
    let aspect = (area.width() / area.height().max(1.0)).max(1e-3);
    let view_proj = app.view.camera.view_proj(aspect);
    let section = app.view.section_plane();
    let project = |p: [f32; 3]| -> Option<Pos2> {
        if section.is_some_and(|s| !s.keeps(glam::Vec3::from_array(p), 1e-4)) {
            return None;
        }
        let clip = view_proj * Vec4::new(p[0], p[1], p[2], 1.0);
        (clip.w > 0.0).then(|| {
            pos2(
                area.left() + (clip.x / clip.w * 0.5 + 0.5) * area.width(),
                area.top() + (0.5 - clip.y / clip.w * 0.5) * area.height(),
            )
        })
    };
    let dark = app.settings.dark;
    let colour = crate::layout::attention_color(dark);
    let painter = ui.painter_at(area);
    let units = app.doc.project().display_units;
    for (i, corner) in corners.iter().enumerate() {
        let nodes = cache.nodes.get(i).filter(|_| deform.is_some());
        for (k, [a, b]) in corner.pieces.iter().enumerate() {
            let ends = nodes.and_then(|n| n.pieces.get(k));
            if let (Some(a), Some(b)) = (
                project(drawn(*a, ends.map(|e| e[0]))),
                project(drawn(*b, ends.map(|e| e[1]))),
            ) {
                painter.line_segment([a, b], Stroke::new(3.0, colour));
            }
        }
        let Some(at) = project(drawn(corner.position, nodes.map(|n| n.point))) else {
            continue;
        };
        if !area.contains(at) {
            continue;
        }
        painter.circle_filled(at, 8.0, colour);
        painter.circle_stroke(at, 8.0, Stroke::new(1.5, Color32::WHITE));
        painter.text(
            at,
            Align2::CENTER_CENTER,
            "!",
            FontId::proportional(13.0),
            Color32::WHITE,
        );
        ui.interact(
            Rect::from_center_size(at, vec2(18.0, 18.0)),
            Id::unique(("sharp_corner_mark", i)),
            Sense::hover(),
        )
        .on_hover_text(corner.message(units));
    }
}
