//! The part of the full run that lies in the box of a fine model, for the "Full run" pane
//! of side by side: the part's surface clipped by the box, and the cuts through the
//! elements on the box's six sides, with the values interpolated. The picture and the
//! colour scale are then of the same place as the fine model's, with no element of the
//! coarse mesh reaching past the box.
//!
//! Only what is drawn is made here: values, range and probe readings come from the full
//! run's own mesh.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use glam::Vec3;
use simplesim_core::FaceId;
use simplesim_core::run::{FeMesh, Point, TET_EDGES};

use crate::view3d::scene::{ResultsSurface, ResultsView};
use crate::view3d::slice::{Axis, SectionPlane, slice_mesh};

/// A corner of a drawn triangle: place, displacement and value.
#[derive(Debug, Clone, Copy)]
struct Corner {
    at: [f64; 3],
    moved: [f64; 3],
    value: f64,
}

fn between(a: &Corner, b: &Corner, t: f64) -> Corner {
    let mix = |x: f64, y: f64| x + (y - x) * t;
    Corner {
        at: std::array::from_fn(|k| mix(a.at[k], b.at[k])),
        moved: std::array::from_fn(|k| mix(a.moved[k], b.moved[k])),
        value: mix(a.value, b.value),
    }
}

/// The polygon cut down to the box (Sutherland–Hodgman).
fn clip(mut polygon: Vec<Corner>, lo: Point, hi: Point, slack: f64) -> Vec<Corner> {
    for k in 0..3 {
        for (bound, sign) in [(lo[k] - slack, 1.0), (hi[k] + slack, -1.0)] {
            let inside = |c: &Corner| sign * (c.at[k] - bound);
            let mut out = Vec::with_capacity(polygon.len() + 1);
            for (i, a) in polygon.iter().enumerate() {
                let b = &polygon[(i + 1) % polygon.len()];
                let (da, db) = (inside(a), inside(b));
                if da >= 0.0 {
                    out.push(*a);
                }
                if (da >= 0.0) != (db >= 0.0) {
                    out.push(between(a, b, da / (da - db)));
                }
            }
            polygon = out;
            if polygon.is_empty() {
                return polygon;
            }
        }
    }
    polygon
}

/// Gathers clipped triangles into a surface.
struct Surface {
    lo: Point,
    hi: Point,
    slack: f64,
    nodes: Vec<Point>,
    moved: Vec<Point>,
    values: Vec<f64>,
    tris: Vec<[usize; 3]>,
}

impl Surface {
    fn add(&mut self, triangle: [Corner; 3]) {
        let polygon = clip(triangle.to_vec(), self.lo, self.hi, self.slack);
        if polygon.len() < 3 {
            return;
        }
        let first = self.nodes.len();
        for c in &polygon {
            self.nodes.push(c.at);
            self.moved.push(c.moved);
            self.values.push(c.value);
        }
        for i in 1..polygon.len() - 1 {
            self.tris.push([first, first + i, first + i + 1]);
        }
    }
}

/// The mid-edge node of each edge of a quadratic mesh (empty for a linear one).
fn mid_nodes(mesh: &FeMesh) -> HashMap<(usize, usize), usize> {
    let mut out = HashMap::new();
    for (tet, mid) in mesh.tets.iter().zip(&mesh.mid) {
        for ([i, j], &m) in TET_EDGES.iter().zip(mid) {
            let (a, b) = (tet[*i], tet[*j]);
            out.insert((a.min(b), a.max(b)), m);
        }
    }
    out
}

/// What of the 3D plot `view` lies in the box from `lo` to `hi` (mm). The result is drawn
/// like `view`, with the same colour range; it has no elements of its own.
pub fn crop(view: &ResultsView, lo: Point, hi: Point) -> ResultsView {
    let size = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let mut out = Surface {
        lo,
        hi,
        slack: 1e-5 * size,
        nodes: Vec::new(),
        moved: Vec::new(),
        values: Vec::new(),
        tris: Vec::new(),
    };
    let moved = |n: usize| view.displacement.get(n).copied().unwrap_or([0.0; 3]);
    let surface = ResultsSurface::new(view, None);
    let corner = |n: usize| Corner {
        at: view.mesh.nodes[n],
        moved: moved(n),
        value: view.values.get(n).copied().unwrap_or(0.0),
    };
    let mids = mid_nodes(&view.mesh);
    let mid = |a: usize, b: usize| mids.get(&(a.min(b), a.max(b))).copied();
    for &[a, b, c] in &surface.tris {
        // A quadratic element's face in four, so that its mid-edge values are drawn: the
        // coarse full run's highest stress is often at one.
        match (mid(a, b), mid(b, c), mid(c, a)) {
            (Some(ab), Some(bc), Some(ca)) => {
                for t in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] {
                    out.add(t.map(corner));
                }
            }
            _ => out.add([a, b, c].map(corner)),
        }
    }
    // The cuts: the value and each part of the displacement, interpolated the same way.
    let pos: Vec<Vec3> = (view.mesh.nodes.iter())
        .map(|p| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32))
        .collect();
    let part: Vec<Vec<f64>> = (0..3)
        .map(|k| (0..view.mesh.nodes.len()).map(|n| moved(n)[k]).collect())
        .collect();
    for (k, axis) in Axis::ALL.into_iter().enumerate() {
        for bound in [lo[k], hi[k]] {
            let plane = SectionPlane {
                axis,
                offset: bound as f32,
                flip: false,
            };
            let cut =
                |values: &[f64]| slice_mesh(&view.mesh.tets, &view.mesh.mid, &pos, values, &plane);
            let values = cut(&view.values);
            let [x, y, z] = [cut(&part[0]), cut(&part[1]), cut(&part[2])];
            for (((v, x), y), z) in values.iter().zip(&x).zip(&y).zip(&z) {
                out.add(std::array::from_fn(|i| {
                    let p = v.pos[i];
                    Corner {
                        at: [f64::from(p.x), f64::from(p.y), f64::from(p.z)],
                        moved: [
                            f64::from(x.value[i]),
                            f64::from(y.value[i]),
                            f64::from(z.value[i]),
                        ],
                        value: f64::from(v.value[i]),
                    }
                }));
            }
        }
    }
    ResultsView {
        mesh: Arc::new(FeMesh {
            nodes: out.nodes,
            face_tris: BTreeMap::from([(FaceId(0), out.tris)]),
            ..Default::default()
        }),
        displacement: out.moved,
        values: out.values,
        element_values: None,
        ..view.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view3d::ColorMap;
    use crate::view3d::scene::test_data::two_tets;

    #[test]
    fn only_what_is_in_the_box_is_drawn_with_the_values_of_the_place() {
        let mesh = Arc::new(two_tets());
        let view = ResultsView {
            displacement: mesh.nodes.iter().map(|p| [p[0] * 0.1, 0.0, 0.0]).collect(),
            // The value is the height, so a place's value is easy to tell.
            values: mesh.nodes.iter().map(|p| p[2]).collect(),
            mesh: Arc::clone(&mesh),
            range: [0.0, 10.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        };
        let (lo, hi) = ([1.0, 1.0, 1.0], [4.0, 4.0, 4.0]);
        let cropped = crop(&view, lo, hi);
        assert!(!cropped.mesh.face_tris[&FaceId(0)].is_empty());
        for (n, p) in cropped.mesh.nodes.iter().enumerate() {
            assert!(
                (0..3).all(|k| p[k] > lo[k] - 0.01 && p[k] < hi[k] + 0.01),
                "{p:?}"
            );
            assert!((cropped.values[n] - p[2]).abs() < 1e-4, "{p:?}");
            assert!(
                (cropped.displacement[n][0] - 0.1 * p[0]).abs() < 1e-4,
                "{p:?}"
            );
        }
        // The box lies inside the mesh: what is drawn are its own six sides.
        for k in 0..3 {
            for bound in [lo[k], hi[k]] {
                assert!(
                    (cropped.mesh.nodes.iter()).any(|p| (p[k] - bound).abs() < 0.01),
                    "no cut at {k} = {bound}"
                );
            }
        }
        // A box beside the part holds nothing.
        let none = crop(&view, [20.0; 3], [30.0; 3]);
        assert!(none.mesh.nodes.is_empty());
    }
}
