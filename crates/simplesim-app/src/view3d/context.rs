//! What a results view draws besides its plotted surface: a whole part in see-through grey
//! round a small area ([`grey_vertices`], a fine model in its full part), and faces painted
//! in a warning colour that is on no colour scale ([`mark`], the cut faces of a cut check
//! that fails).
//!
//! Neither is picked by the probe or counted in the colour scale. The renderer draws the
//! grey surface behind everything else (see `Renderer::set_context`), so it never hides
//! the coloured area.

use std::collections::BTreeSet;
use std::sync::Arc;

use simplesim_core::FaceId;
use simplesim_core::run::{FeMesh, RunResults};

use super::ColorMap;
use super::scene::{ResultsSurface, ResultsView, Vertex};

/// The grey of the surrounding part. An alpha of 2.5 is drawn see-through (every second
/// pixel) and without a cut face, as a see-through part of an assembly is.
pub const GREY: [f32; 4] = [0.78, 0.79, 0.81, 2.5];

/// The colour of a failed cut face, in light and dark mode: magenta, which neither colour
/// map (Viridis, rainbow) has.
pub const MARK: [f32; 3] = [0.90, 0.0, 0.85];

/// The surface of the whole part of `results` in grey, deformed by `scale` as the plot
/// inside it is.
pub fn grey_vertices(results: &RunResults, scale: Option<f64>) -> Vec<Vertex> {
    let view = ResultsView {
        mesh: Arc::clone(&results.mesh),
        displacement: results.displacement.clone(),
        values: Vec::new(),
        range: [0.0, 1.0],
        color_map: ColorMap::Viridis,
        bands: 0,
        reverse: false,
        element_values: None,
    };
    let mut out = ResultsSurface::new(&view, scale).vertices(&view.values);
    for v in &mut out {
        v.tint = GREY;
    }
    out
}

/// Paints the triangles of the faces in `marked` in [`MARK`]. `vertices` are those of
/// [`ResultsSurface::vertices`] for `mesh` (a 3D mesh): three per boundary triangle, in the
/// order of `face_tris`.
pub fn mark(vertices: &mut [Vertex], mesh: &FeMesh, marked: &BTreeSet<FaceId>) {
    paint(vertices, mesh, marked, [MARK[0], MARK[1], MARK[2], 1.0]);
}

/// Paints the faces in `plain` grey, as [`mark`] does: they have no value in the plot.
pub fn grey_out(vertices: &mut [Vertex], mesh: &FeMesh, plain: &BTreeSet<FaceId>) {
    paint(vertices, mesh, plain, [GREY[0], GREY[1], GREY[2], 1.0]);
}

fn paint(vertices: &mut [Vertex], mesh: &FeMesh, faces: &BTreeSet<FaceId>, tint: [f32; 4]) {
    if faces.is_empty() || mesh.is_2d() {
        return;
    }
    let mut at = 0;
    for (face, tris) in &mesh.face_tris {
        let drawn = tris
            .iter()
            .filter(|t| t.iter().all(|&n| n < mesh.nodes.len()))
            .count();
        if faces.contains(face) {
            for v in vertices.iter_mut().skip(at * 3).take(drawn * 3) {
                v.tint = tint;
            }
        }
        at += drawn;
    }
}
