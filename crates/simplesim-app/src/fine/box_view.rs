//! The box of the open fine model editor, drawn over the 3D view. Each side has a square
//! handle at its middle that drags it along its own axis.

use egui::{Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, Ui, vec2};
use glam::Vec3;
use simplesim_core::FineBox;
use simplesim_core::fine_results::BoxSide;
use simplesim_core::run::Point;

use crate::app::SimpleSimApp;
use crate::editors::Editor;
use crate::view3d::Camera;
use crate::view3d::section2d::project_point;

/// The colour of the box and its handles.
const COLOUR: Color32 = Color32::from_rgb(38, 90, 200);
/// Side of a handle (points).
const HANDLE: f32 = 12.0;

fn vec3(p: Point) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}

/// The middle of one side of the box (mm).
pub(crate) fn side_middle(area: &FineBox, side: BoxSide) -> Point {
    let (lo, hi) = area.bounds();
    let mut p = area.centre.to_array();
    let k = side.axis();
    p[k] = if side.is_high() { hi[k] } else { lo[k] };
    p
}

/// Screen points per mm along the side's axis at its handle, when the handle can be
/// dragged: not when the axis points (nearly) at the viewer.
fn along(camera: &Camera, rect: Rect, area: &FineBox, side: BoxSide) -> Option<(Pos2, egui::Vec2)> {
    let middle = side_middle(area, side);
    let size = area.size.to_array();
    let length = size.iter().fold(0.0_f64, |m, v| m.max(*v)) * 0.1;
    let mut further = middle;
    further[side.axis()] += length;
    let at = project_point(camera, rect, vec3(middle))?;
    let to = project_point(camera, rect, vec3(further))?;
    let per_mm = (to - at) / length as f32;
    // A drag of 10 mm per point of the pointer is too coarse to be useful.
    let whole = per_mm.length() * size[side.axis()] as f32;
    (whole.is_finite() && whole > 8.0).then_some((at, per_mm))
}

/// Draws the twelve edges of the box.
fn draw_edges(painter: &egui::Painter, camera: &Camera, rect: Rect, area: &FineBox) {
    let (lo, hi) = area.bounds();
    let corner = |k: usize| {
        project_point(
            camera,
            rect,
            vec3(std::array::from_fn(|i| {
                if k & (1 << i) == 0 { lo[i] } else { hi[i] }
            })),
        )
    };
    let stroke = Stroke::new(2.0, COLOUR);
    for a in 0..8usize {
        for bit in [1, 2, 4] {
            if a & bit == 0
                && let (Some(p), Some(q)) = (corner(a), corner(a | bit))
            {
                painter.line_segment([p, q], stroke);
            }
        }
    }
}

/// Where the handle of a side is drawn.
#[cfg(test)]
pub(crate) fn handle_at(app: &SimpleSimApp, side: BoxSide) -> Option<Pos2> {
    let Some(Editor::FineModel(e)) = &app.setup.editor else {
        return None;
    };
    let rect = app.export.view_rect?;
    along(&app.view.camera, rect, &e.area, side).map(|h| h.0)
}

/// The step dragged sides land on: a round number about a thousandth of the part.
fn step_of(bounds: Option<(Point, Point)>, area: &FineBox) -> f64 {
    let size = match bounds {
        Some((lo, hi)) => (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max),
        None => area.size.to_array().into_iter().fold(0.0, f64::max),
    };
    10f64.powf((size / 500.0).max(1e-9).log10().floor())
}

/// Draws the box and takes the drags, while the fine model editor is open.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui, rect: Rect) {
    let Some(Editor::FineModel(editor)) = app.setup.editor.as_mut() else {
        return;
    };
    let camera = app.view.camera;
    let painter = ui.painter_at(rect);
    let step = step_of(editor.part_bounds, &editor.area);
    for side in BoxSide::ALL {
        let Some((at, per_mm)) = along(&camera, rect, &editor.area, side) else {
            continue;
        };
        if !rect.contains(at) {
            continue;
        }
        let response = ui.interact(
            Rect::from_center_size(at, vec2(HANDLE + 6.0, HANDLE + 6.0)),
            Id::unique(("fine_box_handle", side)),
            Sense::drag(),
        );
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if response.dragged() {
            let drag = response.drag_delta();
            let by = drag.dot(per_mm) / per_mm.length_sq();
            editor.drag_side(side, f64::from(by), step);
            ui.ctx().request_repaint();
        }
    }
    // Drawn after the drags, so that the picture is that of the box as it is now.
    draw_edges(&painter, &camera, rect, &editor.area);
    for side in BoxSide::ALL {
        let Some((at, _)) = along(&camera, rect, &editor.area, side) else {
            continue;
        };
        let square = Rect::from_center_size(at, vec2(HANDLE, HANDLE));
        painter.rect_filled(square, 0.0, Color32::WHITE);
        painter.rect_stroke(
            square,
            0.0,
            Stroke::new(2.0, COLOUR),
            egui::StrokeKind::Inside,
        );
    }
}
