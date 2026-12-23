//! Max/min markers: two labelled pins on the model at the highest and the lowest value of
//! the shown plot, for example "Max 205 MPa" and "Min 0 MPa".
//!
//! The pins are 2D overlays drawn with the view's camera, so the 3D render is not touched.
//! They follow the deformed shape while it is shown. The node search is pure and
//! unit-tested here; [`draw`] only paints.

use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};
use glam::{Mat4, Vec4};

use crate::results::plots::{self, Plot};
use crate::view3d::scene::CLIP_TOLERANCE;
use crate::view3d::slice::SectionPlane;
use crate::view3d::{ResultsView, ViewState};

/// Which end of the plot a pin marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extreme {
    /// The highest value.
    Max,
    /// The lowest value.
    Min,
}

impl Extreme {
    /// The word on the label.
    pub fn word(self) -> &'static str {
        match self {
            Extreme::Max => "Max",
            Extreme::Min => "Min",
        }
    }
}

/// One pin: the node that holds the value, and the text of its label.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// Max or min.
    pub extreme: Extreme,
    /// Index of the node (into the mesh's nodes).
    pub node: usize,
    /// The label, for example "Max 205 MPa".
    pub text: String,
}

/// The two pins of one plot.
#[derive(Debug, Clone, PartialEq)]
pub struct Extremes {
    /// The pin at the highest value.
    pub max: Pin,
    /// The pin at the lowest value. For the factor of safety this is the value to watch.
    pub min: Pin,
}

/// The label of a pin: the word, then the value with its unit ("Min 1.2", "Max ≥ 10").
pub fn pin_text(extreme: Extreme, plot: Plot, value: f64) -> String {
    format!("{} {}", extreme.word(), plots::value_text(plot, value))
}

/// Finds the node with the highest and the lowest finite value of `values` (one per node).
/// Non-finite values are skipped. If several nodes share a value, the first one wins.
/// Returns `None` when there is no finite value.
pub fn find(values: &[f64], plot: Plot) -> Option<Extremes> {
    let mut highest: Option<(usize, f64)> = None;
    let mut lowest: Option<(usize, f64)> = None;
    for (node, &value) in values.iter().enumerate() {
        if !value.is_finite() {
            continue;
        }
        if highest.is_none_or(|(_, best)| value > best) {
            highest = Some((node, value));
        }
        if lowest.is_none_or(|(_, best)| value < best) {
            lowest = Some((node, value));
        }
    }
    let (max_node, max_value) = highest?;
    let (min_node, min_value) = lowest?;
    Some(Extremes {
        max: Pin {
            extreme: Extreme::Max,
            node: max_node,
            text: pin_text(Extreme::Max, plot, max_value),
        },
        min: Pin {
            extreme: Extreme::Min,
            node: min_node,
            text: pin_text(Extreme::Min, plot, min_value),
        },
    })
}

/// Where a node is drawn (mm): moved by `deform` times its displacement when the deformed
/// shape is shown, as the 3D surface does. `None` if the node does not exist.
pub fn node_point(results: &ResultsView, node: usize, deform: Option<f64>) -> Option<[f64; 3]> {
    let p = *results.mesh.nodes.get(node)?;
    Some(match (deform, results.displacement.get(node)) {
        (Some(s), Some(u)) => [p[0] + s * u[0], p[1] + s * u[1], p[2] + s * u[2]],
        _ => p,
    })
}

/// True when the node is cut away by the section view, that is on the removed side of the
/// plane, as drawn (deformed when the deformed shape is shown). Such a pin is not drawn
/// while the section is on; the value stays in the Results tab. A node on the plane
/// counts as kept, like the picking of the cut face.
pub fn is_cut_away(
    results: &ResultsView,
    node: usize,
    deform: Option<f64>,
    section: Option<SectionPlane>,
) -> bool {
    let (Some(plane), Some(p)) = (section, node_point(results, node, deform)) else {
        return false;
    };
    let p = glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
    !plane.keeps(p, CLIP_TOLERANCE)
}

/// Says on the pins that their value is not reliable (a sharp corner): with `maximum`
/// (the maximum stress is not reliable) on the pin that shows the extreme stress (the
/// lowest factor of safety); with `min_at_corner` also on the smallest value of a signed
/// stress or strain, when that lies at a sharp corner.
pub fn mark_unreliable(pins: &mut Extremes, plot: Plot, maximum: bool, min_at_corner: bool) {
    let fos = plot == Plot::FactorOfSafety;
    let signed = crate::results::hot_spots::offers_choice(plot);
    let marked = [
        (&mut pins.max, maximum && !fos),
        (&mut pins.min, (maximum && fos) || (signed && min_at_corner)),
    ];
    for (pin, mark) in marked {
        if mark {
            pin.text = format!("{} {}", pin.text, crate::convergence::UNRELIABLE_MARK);
        }
    }
}

/// The pins to draw: both pins, less those whose node the section view cuts away.
pub fn visible_pins<'a>(
    pins: &'a Extremes,
    results: &ResultsView,
    deform: Option<f64>,
    section: Option<SectionPlane>,
) -> Vec<&'a Pin> {
    [&pins.max, &pins.min]
        .into_iter()
        .filter(|pin| !is_cut_away(results, pin.node, deform, section))
        .collect()
}

/// Projects a point (mm) to the screen inside `area`. `None` if it is behind the camera.
fn to_screen(view_proj: Mat4, area: Rect, point: [f64; 3]) -> Option<Pos2> {
    let [x, y, z] = point.map(|c| c as f32);
    let clip = view_proj * Vec4::new(x, y, z, 1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc_x = clip.x / clip.w;
    let ndc_y = clip.y / clip.w;
    Some(pos2(
        area.left() + (ndc_x * 0.5 + 0.5) * area.width(),
        area.top() + (0.5 - ndc_y * 0.5) * area.height(),
    ))
}

/// Draws both pins and their labels over the 3D view. A pin is not drawn when its node is
/// behind the camera, outside the view, or cut away by the section view. The max pin is a round dot, the min pin a square,
/// and the two colours differ, so the pins stay apart without colour alone.
pub fn draw(painter: &Painter, area: Rect, view: &ViewState, pins: &Extremes, dark: bool) {
    draw_some(painter, area, view, pins, [true, true], dark);
}

/// [`draw`] for the pins (maximum, minimum) asked for.
pub fn draw_some(
    painter: &Painter,
    area: Rect,
    view: &ViewState,
    pins: &Extremes,
    wanted: [bool; 2],
    dark: bool,
) {
    let Some(results) = view.results() else {
        return;
    };
    let deform = view.drawn_scale();
    let aspect = (area.width() / area.height().max(1.0)).max(1e-3);
    let view_proj = view.camera.view_proj(aspect);
    for pin in visible_pins(pins, results, deform, view.section_plane()) {
        let index = usize::from(pin.extreme == pins.min.extreme);
        if !wanted[index] {
            continue;
        }
        let Some(point) = node_point(results, pin.node, deform) else {
            continue;
        };
        let Some(at) = to_screen(view_proj, area, point) else {
            continue;
        };
        if !area.contains(at) {
            continue;
        }
        draw_pin(painter, at, pin, dark);
    }
}

/// One pin: a marker on the node and a label. The max label sits above the marker and the
/// min label below it, so both stay readable when the nodes are close on screen.
fn draw_pin(painter: &Painter, at: Pos2, pin: &Pin, dark: bool) {
    let (max_accent, min_accent, background, foreground) = if dark {
        (
            Color32::from_rgb(255, 220, 90),
            Color32::from_rgb(120, 200, 255),
            Color32::from_black_alpha(190),
            Color32::WHITE,
        )
    } else {
        (
            Color32::from_rgb(200, 60, 20),
            Color32::from_rgb(0, 90, 200),
            Color32::from_white_alpha(230),
            Color32::BLACK,
        )
    };
    let outline = Stroke::new(1.0, foreground);
    let (accent, above) = match pin.extreme {
        Extreme::Max => (max_accent, true),
        Extreme::Min => (min_accent, false),
    };
    match pin.extreme {
        Extreme::Max => {
            painter.circle_filled(at, 4.5, accent);
            painter.circle_stroke(at, 4.5, outline);
        }
        Extreme::Min => {
            let square = Rect::from_center_size(at, vec2(8.0, 8.0));
            painter.rect_filled(square, 0.0, accent);
            painter.rect_stroke(square, 0.0, outline, egui::StrokeKind::Middle);
        }
    }

    let galley = painter.layout_no_wrap(pin.text.clone(), FontId::proportional(14.0), foreground);
    let y = if above { -8.0 - galley.size().y } else { 8.0 };
    let text_at = at + vec2(8.0, y);
    let frame = Rect::from_min_size(text_at, galley.size()).expand(4.0);
    painter.rect_filled(frame, 0.0, background);
    painter.galley(text_at, galley, foreground);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::view3d::{Camera, ColorMap};
    use simplesim_core::run::FeMesh;
    use std::sync::Arc;

    fn view_with(nodes: Vec<[f64; 3]>, displacement: Vec<[f64; 3]>) -> ResultsView {
        ResultsView {
            mesh: Arc::new(FeMesh {
                nodes,
                ..FeMesh::default()
            }),
            displacement,
            values: vec![],
            range: [0.0, 1.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        }
    }

    #[test]
    fn von_mises_max_and_min_nodes_and_labels() {
        let found = find(&[4.0, 205.0, 0.0, 120.0], Plot::VonMises).unwrap();
        assert_eq!(found.max.node, 1);
        assert_eq!(found.max.text, "Max 205 MPa");
        assert_eq!(found.min.node, 2);
        assert_eq!(found.min.text, "Min 0 MPa");
    }

    #[test]
    fn displacement_labels_use_millimetres() {
        let found = find(&[0.1, 2.5, 0.02], Plot::Displacement).unwrap();
        assert_eq!(found.max.node, 1);
        assert_eq!(found.max.text, "Max 2.5 mm");
        assert_eq!(found.min.text, "Min 0.02 mm");
    }

    #[test]
    fn factor_of_safety_labels_both_ends_and_shows_the_cap() {
        // Values as plot_data hands them over: already clamped to [0, 10].
        let found = find(&[1.2, 10.0, 3.4], Plot::FactorOfSafety).unwrap();
        assert_eq!(found.max.node, 1);
        assert_eq!(found.max.text, "Max ≥ 10");
        assert_eq!(found.min.node, 0);
        assert_eq!(found.min.text, "Min 1.2");
    }

    #[test]
    fn non_finite_values_are_skipped() {
        let found = find(&[f64::NAN, 2.0, f64::INFINITY, -1.0], Plot::VonMises).unwrap();
        assert_eq!(found.max.node, 1);
        assert_eq!(found.min.node, 3);
        assert_eq!(found.min.text, "Min -1 MPa");
    }

    #[test]
    fn ties_go_to_the_first_node_and_a_flat_field_gives_one_node() {
        let found = find(&[5.0, 5.0, 5.0], Plot::VonMises).unwrap();
        assert_eq!(found.max.node, 0);
        assert_eq!(found.min.node, 0);
    }

    #[test]
    fn no_finite_values_gives_no_pins() {
        assert!(find(&[], Plot::VonMises).is_none());
        assert!(find(&[f64::NAN, f64::INFINITY], Plot::VonMises).is_none());
    }

    #[test]
    fn pins_follow_the_deformed_shape() {
        let view = view_with(vec![[1.0, 2.0, 3.0]], vec![[0.5, 0.0, -1.0]]);
        assert_eq!(node_point(&view, 0, None), Some([1.0, 2.0, 3.0]));
        assert_eq!(node_point(&view, 0, Some(2.0)), Some([2.0, 2.0, 1.0]));
        assert_eq!(node_point(&view, 5, None), None, "no such node");
    }

    #[test]
    fn the_camera_target_projects_to_the_centre_and_points_behind_are_hidden() {
        let camera = Camera {
            target: glam::Vec3::new(3.0, 4.0, 5.0),
            ..Camera::default()
        };
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 300.0));
        let aspect = area.width() / area.height();
        let view_proj = camera.view_proj(aspect);
        let centre = to_screen(view_proj, area, [3.0, 4.0, 5.0]).unwrap();
        assert!((centre - area.center()).length() < 1e-2);

        let behind = camera.eye() + camera.back() * 50.0;
        assert!(to_screen(view_proj, area, behind.to_array().map(f64::from)).is_none());
    }
}
