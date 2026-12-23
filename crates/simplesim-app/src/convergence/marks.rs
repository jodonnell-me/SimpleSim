//! The marks of sharp corners over the 3D view: a point in 2D, the line and a point in 3D,
//! each with its message on hover. Like the max and min pins they follow the deformed shape
//! and are not drawn where the section view cuts the part away. With several parts they also
//! move with their part in the exploded view and are left out when it is not shown.

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use glam::Vec4;

use simplesim_core::PartId;
use simplesim_core::run::FeMesh;

use crate::app::SimpleSimApp;
use crate::results::maxmin::node_point;
use crate::results::shown_parts::Placing;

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

/// The node of a mesh of several parts that is nearest to `p`, among those of `part` when
/// it is known.
fn nearest_of(mesh: &FeMesh, part: Option<PartId>, p: [f64; 3]) -> usize {
    let range = part
        .and_then(|id| mesh.parts.iter().find(|m| m.keys.part == id))
        .map_or(0..mesh.nodes.len(), |m| m.nodes.clone());
    let start = range.start;
    start + nearest(mesh.nodes.get(range).unwrap_or(&[]), p)
}

/// Where the place `p` of `node`'s part is drawn: `None` when that part is not shown.
pub(crate) fn placed(placing: &Placing, node: usize, p: [f64; 3]) -> Option<[f64; 3]> {
    let by = placing.offset(node);
    placing
        .draws(node)
        .then(|| [p[0] + by[0], p[1] + by[1], p[2] + by[2]])
}

/// Draws the marks of the shown results over `area`, with their hover texts.
pub fn draw(app: &mut SimpleSimApp, ui: &Ui, area: Rect) {
    let Some(results) = app.results.results() else {
        return;
    };
    // The mesh as solved; the view's has its parts moved apart.
    let several = (results.mesh.parts.len() > 1).then_some(&results.mesh);
    let Some(corners) = results
        .adaptive
        .as_deref()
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
    let needed = deform.is_some() || several.is_some();
    if needed && (cache.key != key || cache.nodes.len() != corners.len()) {
        cache.key = key;
        cache.nodes = corners
            .iter()
            .map(|c| {
                let part = c.part_edges.iter().find_map(|(p, _)| *p);
                let at = |p: [f64; 3]| match several {
                    Some(mesh) => nearest_of(mesh, part, p),
                    None => nearest(&view.mesh.nodes, p),
                };
                CornerNodes {
                    point: at(c.position),
                    pieces: c.pieces.iter().map(|[a, b]| [at(*a), at(*b)]).collect(),
                }
            })
            .collect();
    }
    let placing = app.results.placing();
    // The deformed node is read from the view, which already has the parts apart.
    let drawn = |p: [f64; 3], node: Option<usize>| {
        let at = match node {
            Some(n) if !placing.draws(n) => return None,
            Some(n) if deform.is_some() => node_point(view, n, deform).unwrap_or(p),
            Some(n) => placed(placing, n, p)?,
            None => p,
        };
        Some(at.map(|c| c as f32))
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
        let nodes = cache.nodes.get(i).filter(|_| needed);
        for (k, [a, b]) in corner.pieces.iter().enumerate() {
            let ends = nodes.and_then(|n| n.pieces.get(k));
            if let (Some(a), Some(b)) = (
                drawn(*a, ends.map(|e| e[0])).and_then(project),
                drawn(*b, ends.map(|e| e[1])).and_then(project),
            ) {
                painter.line_segment([a, b], Stroke::new(3.0, colour));
            }
        }
        let Some(at) = drawn(corner.position, nodes.map(|n| n.point)).and_then(project) else {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::results::shown_parts::Choice;
    use crate::view3d::assembly::PartsView;

    /// Two one-element parts, one above the other.
    fn two() -> FeMesh {
        let tet = |z: f64| {
            [
                [0.0, 0.0, z],
                [10.0, 0.0, z],
                [0.0, 10.0, z],
                [0.0, 0.0, z + 10.0],
            ]
        };
        let mut mesh = FeMesh {
            nodes: [tet(0.0), tet(10.0)].concat(),
            ..FeMesh::default()
        };
        for (i, id) in [1, 2].into_iter().enumerate() {
            mesh.parts.push(simplesim_core::run::MeshPart {
                keys: simplesim_core::run::PartKeys {
                    part: PartId(id),
                    faces: 0,
                    edges: 0,
                },
                nodes: i * 4..i * 4 + 4,
                elements: i..i + 1,
            });
        }
        mesh
    }

    #[test]
    fn a_mark_follows_its_part_apart_and_is_left_out_with_it() {
        let mesh = two();
        // The corner is on the face where the parts touch: the part says whose node.
        let at = [0.0, 0.0, 10.0];
        let node = nearest_of(&mesh, Some(PartId(2)), at);
        assert_eq!(node, 4);
        let mut view = PartsView {
            explode: 1.0,
            ..PartsView::default()
        };
        let apart = Placing::new(&mesh, &Choice::new(&mesh, None, &view));
        let drawn = placed(&apart, node, at).unwrap();
        assert!(drawn[2] > 10.0, "{drawn:?}");
        view.hide(PartId(2));
        let hidden = Placing::new(&mesh, &Choice::new(&mesh, None, &view));
        assert_eq!(placed(&hidden, node, at), None);
    }
}
