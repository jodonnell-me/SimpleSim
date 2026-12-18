//! 2D results in the view: shown flat and face-on, spun into 3D (axisymmetric) or as a
//! slab of the plate thickness (plane stress). All view only; the numbers shown (colour
//! bar, probe, max/min) are always those of the 2D result.

use std::sync::Arc;

use glam::Vec3;
use simplesim_core::Dimension;
use simplesim_core::run::{PlaneFrame, RunResults};

use super::spin::{Spin, slab_mesh, spin_mesh};
use crate::view3d::{ResultsView, ViewState};

/// How a result is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// A 3D result: its own surface.
    Solid,
    /// A 2D result, flat on its section plane.
    Flat,
    /// An axisymmetric result spun round the axis.
    Spun(Spin),
    /// A plane-stress result as a plate of this thickness (mm).
    Slab(f64),
}

impl Shape {
    /// The shape for results of `dimension` with the view settings `spin` (used only for
    /// axisymmetric results) and `show_thickness` (only for plane stress).
    pub fn choose(dimension: Dimension, spin: Spin, show_thickness: bool) -> Shape {
        match dimension {
            Dimension::Solid3d => Shape::Solid,
            Dimension::Axisymmetric if spin != Spin::Off => Shape::Spun(spin),
            Dimension::PlaneStress { thickness } if show_thickness && thickness > 0.0 => {
                Shape::Slab(thickness)
            }
            _ => Shape::Flat,
        }
    }

    /// How the camera looks at this shape, as (towards the viewer, screen up), or `None`
    /// for a 3D result (the camera is left alone). Flat: face-on, the section's v
    /// direction up (the axis, for axisymmetric). Spun and slab: from the +u, +n side and
    /// a little above, which looks into the ¾ cut-away.
    pub fn camera(self, frame: &PlaneFrame) -> Option<(Vec3, Vec3)> {
        let vec = |p: [f64; 3]| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
        let (u, v, n) = (vec(frame.u), vec(frame.v), vec(frame.normal()));
        match self {
            Shape::Solid => None,
            Shape::Flat => Some((n, v)),
            Shape::Spun(_) => Some((u + n + 0.8 * v, v)),
            Shape::Slab(_) => Some((n + 0.6 * u + 0.5 * v, v)),
        }
    }
}

/// A view to draw, with the 2D node behind each drawn node when they differ.
pub struct ShapedView {
    /// What the 3D view draws.
    pub view: ResultsView,
    /// For a spun or slab view: the 2D node of each drawn node (the probe reads the 2D
    /// value through it). `None` when the drawn nodes are the result's own.
    pub source: Option<Arc<Vec<usize>>>,
}

/// Turns the flat view of a 2D result into the view of `shape`. The flat view is kept
/// for [`Shape::Solid`] and [`Shape::Flat`], and when the mesh has no plane. A plot with a
/// value per element (mesh quality) is drawn with its per-node values (the worst element
/// at each node) when spun or as a slab.
pub fn shaped_view(flat: ResultsView, shape: Shape) -> ShapedView {
    let shaped = match shape {
        Shape::Solid | Shape::Flat => None,
        Shape::Spun(spin) => spin_mesh(&flat.mesh, spin),
        Shape::Slab(thickness) => slab_mesh(&flat.mesh, thickness),
    };
    let Some(shaped) = shaped else {
        return ShapedView {
            view: flat,
            source: None,
        };
    };
    let view = ResultsView {
        displacement: shaped.displacement(&flat.displacement),
        values: shaped.values(&flat.values),
        element_values: None,
        mesh: Arc::new(shaped.mesh.clone()),
        ..flat
    };
    ShapedView {
        view,
        source: Some(Arc::new(shaped.source)),
    }
}

/// The line in the Results tab that says what the numbers of a 2D result mean, or `None`
/// for 3D and plane stress (plane stress results are for the whole plate thickness).
pub fn results_note(dimension: Dimension) -> Option<&'static str> {
    match dimension {
        Dimension::PlaneStrain => Some("Results are per 1 mm of thickness"),
        Dimension::Axisymmetric => Some("Forces are totals around the full circle"),
        _ => None,
    }
}

/// Points the camera at a 2D result drawn as `shape`; nothing for 3D results.
pub fn aim_camera(results: &RunResults, shape: Shape, view: &mut ViewState) {
    if let Some(frame) = results.mesh.plane
        && let Some((back, up)) = shape.camera(&frame)
    {
        view.request_view(back, up);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::view3d::ColorMap;
    use crate::view3d::surface2d::tests::two_tris;

    #[test]
    fn the_shape_follows_the_study_kind_and_the_view_settings() {
        let axi = Dimension::Axisymmetric;
        let plate = Dimension::PlaneStress { thickness: 4.0 };
        assert_eq!(
            Shape::choose(Dimension::Solid3d, Spin::Full, true),
            Shape::Solid
        );
        assert_eq!(Shape::choose(axi, Spin::Off, true), Shape::Flat);
        assert_eq!(
            Shape::choose(axi, Spin::Wedge, false),
            Shape::Spun(Spin::Wedge)
        );
        assert_eq!(Shape::choose(plate, Spin::Full, false), Shape::Flat);
        assert_eq!(Shape::choose(plate, Spin::Full, true), Shape::Slab(4.0));
        // Plane strain has no slab.
        assert_eq!(
            Shape::choose(Dimension::PlaneStrain, Spin::Full, true),
            Shape::Flat
        );
    }

    #[test]
    fn a_flat_result_is_seen_face_on_with_the_axis_up() {
        let frame = two_tris().plane.unwrap();
        let (back, up) = Shape::Flat.camera(&frame).unwrap();
        assert_eq!(back, Vec3::new(0.0, -1.0, 0.0), "the normal u × v of XZ");
        assert_eq!(up, Vec3::Z);
        assert!(Shape::Solid.camera(&frame).is_none());
        let mut view = ViewState::new();
        view.request_view(back, up);
        view.apply_view_request();
        assert!((view.camera.back() - back).length() < 1e-6);
        assert!((view.camera.up() - up).length() < 1e-6);
    }

    #[test]
    fn a_spun_view_keeps_the_2d_values_and_names_their_nodes() {
        let mesh = Arc::new(two_tris());
        let flat = ResultsView {
            mesh: Arc::clone(&mesh),
            displacement: vec![[0.1, 0.0, 0.0]; 4],
            values: vec![1.0, 2.0, 3.0, 4.0],
            range: [1.0, 4.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: Some(vec![5.0, 6.0]),
        };
        let shaped = shaped_view(flat.clone(), Shape::Spun(Spin::Full));
        let source = shaped.source.unwrap();
        assert_eq!(source.len(), shaped.view.mesh.nodes.len());
        assert!(shaped.view.element_values.is_none());
        for (j, &i) in source.iter().enumerate() {
            assert_eq!(shaped.view.values[j], flat.values[i]);
        }
        assert_eq!(shaped.view.range, flat.range);
        // Flat: the view is kept as it is.
        let kept = shaped_view(flat.clone(), Shape::Flat);
        assert!(kept.source.is_none());
        assert_eq!(kept.view.values, flat.values);
    }

    #[test]
    fn the_results_note_says_what_the_numbers_are() {
        assert_eq!(
            results_note(Dimension::PlaneStrain),
            Some("Results are per 1 mm of thickness")
        );
        assert_eq!(
            results_note(Dimension::Axisymmetric),
            Some("Forces are totals around the full circle")
        );
        assert_eq!(results_note(Dimension::Solid3d), None);
        assert_eq!(
            results_note(Dimension::PlaneStress { thickness: 2.0 }),
            None
        );
    }
}
