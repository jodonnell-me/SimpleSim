//! Over the 3D view while beams are drawn: a grid on the plane that clicks put points on,
//! the numbers of the points, and where the plane is.

use egui::{Align2, Color32, FontId, Rect, Stroke, Ui, pos2, vec2};
use glam::Vec3;
use simplesim_core::Quantity;

use crate::app::SimpleSimApp;
use crate::editors::Editor;
use crate::measure::overlay::Projector;
use crate::view3d::thin::frame_size;

/// A grid spacing of 1, 2 or 5 times a power of ten that gives about `lines` lines over
/// `span`.
fn spacing(span: f64, lines: f64) -> f64 {
    let raw = (span / lines).max(1e-6);
    let power = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .find(|s| s * power >= raw)
        .unwrap_or(10.0);
    step * power
}

/// Draws the grid and the point numbers, while the Beams editor is open.
pub fn show(app: &SimpleSimApp, ui: &mut Ui, area: Rect) {
    let Some(Editor::Beams(editor)) = app.setup.editor.as_ref() else {
        return;
    };
    let project = app.doc.project();
    let aspect = (area.width() / area.height().max(1.0)).max(1e-3);
    let proj = Projector::new(&app.view.camera, area, aspect);
    let painter = ui.painter_at(area);
    let size = if editor.draft.points.len() < 2 {
        0.0
    } else {
        frame_size(&editor.draft)
    };
    // In display units, so that the lines stand on round numbers.
    let one = project.display_units.from_display(Quantity::Length, 1.0);
    let span = size.max(200.0) * 1.6 / one;
    let step = spacing(span, 10.0) * one;
    let half = ((span * one / 2.0 / step).ceil() * step).max(step);
    let k = editor.plane.fixed();
    // With no number for the plane there is no grid; the editor says why.
    let typed = editor.plane_offset(project);
    let offset = typed.clone().unwrap_or(0.0);
    let (u, v) = ((k + 1) % 3, (k + 2) % 3);
    let mut middle = [0.0; 3];
    for i in [u, v] {
        let values = editor.draft.points.iter().map(|p| p.position.to_array()[i]);
        let (lo, hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(x), b.max(x))
        });
        if lo <= hi {
            middle[i] = (((lo + hi) / 2.0) / step).round() * step;
        }
    }
    let at = |a: f64, b: f64| {
        let mut p = [0.0; 3];
        p[k] = offset;
        p[u] = middle[u] + a;
        p[v] = middle[v] + b;
        proj.project(Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32))
            .map(|x| x.0)
    };
    let grey = if app.settings.dark { 150 } else { 110 };
    let line = Stroke::new(1.0, Color32::from_gray(grey).gamma_multiply(0.45));
    let n = (half / step).round() as i32;
    for i in (-n..=n).filter(|_| typed.is_ok()) {
        let t = f64::from(i) * step;
        for (from, to) in [((t, -half), (t, half)), ((-half, t), (half, t))] {
            if let (Some(a), Some(b)) = (at(from.0, from.1), at(to.0, to.1)) {
                painter.line_segment([a, b], line);
            }
        }
    }
    let text = if app.settings.dark { 220 } else { 40 };
    let colour = Color32::from_gray(text);
    for p in &editor.draft.points {
        let c = p.position.to_array().map(|x| x as f32);
        if let Some((s, _)) = proj.project(Vec3::from_array(c)) {
            painter.text(
                s + vec2(8.0, -6.0),
                Align2::LEFT_BOTTOM,
                p.id.0.to_string(),
                FontId::proportional(14.0),
                colour,
            );
        }
    }
    let show = |mm: f64| {
        crate::summary::fmt_number(project.display_units.to_display(Quantity::Length, mm))
    };
    let unit = project.display_units.unit_label(Quantity::Length);
    let where_it_is = match typed {
        Ok(_) => format!(
            "Click to place points at {} = {} {unit} · grid {} {unit}",
            ["X", "Y", "Z"][k],
            show(offset),
            show(step)
        ),
        Err(why) => format!("No points by clicking: {why}"),
    };
    let words = painter.layout_no_wrap(where_it_is, FontId::proportional(14.0), colour);
    let at = Align2::CENTER_BOTTOM
        .anchor_size(pos2(area.center().x, area.bottom() - 10.0), words.size());
    // Above the grid and the model, so it stays readable.
    painter.rect_filled(at.expand(4.0), 0.0, ui.visuals().panel_fill);
    painter.galley(at.min, words, colour);
}
