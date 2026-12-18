//! The probe: a label at the point the user clicked on the results, showing the value
//! of the shown plot at the nearest node. Esc clears it.

use egui::{Color32, FontId, Painter, Rect, pos2, vec2};
use glam::Vec4;

use crate::view3d::ViewState;

/// A placed probe.
#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    /// Index of the node (into the mesh's nodes).
    pub node: usize,
    /// Where the click hit the drawn surface (mm).
    pub point: [f64; 3],
    /// The value at the node with its unit, for example "250 MPa".
    pub text: String,
}

/// Draws the probe's marker and label at its point, projected with the view's camera.
/// Nothing is drawn if the point is behind the camera.
pub fn draw(painter: &Painter, area: Rect, view: &ViewState, probe: &Probe, dark: bool) {
    let aspect = (area.width() / area.height().max(1.0)).max(1e-3);
    let [x, y, z] = probe.point.map(|c| c as f32);
    let clip = view.camera.view_proj(aspect) * Vec4::new(x, y, z, 1.0);
    if clip.w <= 0.0 {
        return;
    }
    let ndc_x = clip.x / clip.w;
    let ndc_y = clip.y / clip.w;
    let at = pos2(
        area.left() + (ndc_x * 0.5 + 0.5) * area.width(),
        area.top() + (0.5 - ndc_y * 0.5) * area.height(),
    );

    let (accent, background, foreground) = if dark {
        (
            Color32::from_rgb(255, 220, 90),
            Color32::from_black_alpha(190),
            Color32::WHITE,
        )
    } else {
        (
            Color32::from_rgb(200, 60, 20),
            Color32::from_white_alpha(230),
            Color32::BLACK,
        )
    };
    painter.circle_filled(at, 4.0, accent);
    painter.circle_stroke(at, 4.0, egui::Stroke::new(1.0, foreground));

    let galley = painter.layout_no_wrap(probe.text.clone(), FontId::proportional(14.0), foreground);
    let text_at = at + vec2(8.0, -8.0 - galley.size().y);
    let frame = Rect::from_min_size(text_at, galley.size()).expand(4.0);
    painter.rect_filled(frame, 0.0, background);
    painter.galley(text_at, galley, foreground);
}
