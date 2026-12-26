//! Box sides of a fine model that stop just short of a face with a load or fixture (issue
//! #355): such a face stays outside, and its load or fixture acts through the movement of the
//! cut faces only. That is right, but seldom what the user meant, so it is said by name.
//!
//! A face or edge is "just outside" a cut side when the mesh of the full run has some of it in
//! the slab between that side and [`JUST_SHORT`] of the piece's diagonal further out (and
//! between the other sides of the box). Its triangles are clipped with the slab, so a large
//! triangle with no corner near the box counts too.

use crate::solve::{SolveError, SolveInput, dot3, target_faces};
use simplesim_core::fine_piece::{FaceInArea, FinePiece};
use simplesim_core::fine_results::BoxSide;
use simplesim_core::run::{Point, bounds_of};
use simplesim_core::{PartEdgeId, Target};
use std::collections::BTreeSet;

/// How far outside a side counts as just short of it, as a share of the piece's diagonal.
pub(crate) const JUST_SHORT: f64 = 0.01;

/// One sentence for each load and fixture with a face or edge just outside the box.
pub(crate) fn just_outside(
    full: &SolveInput,
    piece: &FinePiece,
) -> Result<Vec<String>, SolveError> {
    let Some((lo, hi)) = bounds_of(&piece.mesh.nodes) else {
        return Ok(Vec::new());
    };
    let d: Point = std::array::from_fn(|k| hi[k] - lo[k]);
    let reach = JUST_SHORT * dot3(d, d).sqrt();
    let cut: BTreeSet<BoxSide> = piece.cut_faces.iter().map(|c| c.side).collect();
    let slabs: Vec<(BoxSide, Point, Point)> = (cut.into_iter())
        .map(|side| {
            let (mut low, mut high, k) = (piece.low, piece.high, side.axis());
            if side.is_high() {
                (low[k], high[k]) = (high[k], high[k] + reach);
            } else {
                (low[k], high[k]) = (low[k] - reach, low[k]);
            }
            (side, low, high)
        })
        .collect();
    let at = |n: &usize| full.mesh.nodes[*n];
    let fixtures =
        (full.fixtures.iter().filter(|f| !f.suppressed)).map(|f| ("fixture", &f.name, &f.target));
    let loads = (full.loads.iter().filter(|l| !l.suppressed)).map(|l| ("load", &l.name, &l.target));
    let mut out = Vec::new();
    for (what, name, target) in fixtures.chain(loads) {
        // Every piece outside, with the words for it.
        let mut shapes: Vec<(String, Vec<Vec<Point>>)> = Vec::new();
        match target {
            Target::Faces { .. } | Target::FaceGroup { .. } => {
                let faces: BTreeSet<_> = (target_faces(target, full.face_groups, name)?)
                    .into_iter()
                    .collect();
                for f in faces {
                    if (piece.faces.get(&f)).is_some_and(|s| s.place == FaceInArea::Outside) {
                        let tris = full.mesh.face_tris.get(&f).into_iter().flatten();
                        let corners = tris.map(|t| t.iter().map(at).collect()).collect();
                        shapes.push((format!("face {}", f.0), corners));
                    }
                }
            }
            Target::PartEdges { edges, .. } => {
                let edges: BTreeSet<PartEdgeId> = edges.iter().copied().collect();
                for e in edges {
                    if (piece.mesh.edge_lines.get(&e)).is_none_or(|l| l.is_empty()) {
                        let lines = full.mesh.edge_lines.get(&e).into_iter().flatten();
                        let ends = lines.map(|l| l.iter().map(at).collect()).collect();
                        shapes.push((format!("edge {}", e.0), ends));
                    }
                }
            }
            Target::Body
            | Target::Edges { .. }
            | Target::EdgeGroup { .. }
            | Target::Beams { .. }
            | Target::BeamPoints { .. } => {}
        }
        for (side, low, high) in &slabs {
            let near: Vec<String> = (shapes.iter())
                .filter(|(_, list)| list.iter().any(|p| meets(p, low, high)))
                .map(|(words, _)| words.clone())
                .collect();
            if !near.is_empty() {
                let (them, they) = if near.len() == 1 {
                    ("it", "it is")
                } else {
                    ("them", "they are")
                };
                out.push(format!(
                    "The {} of the area stops just short of {} of {what} '{name}', so {they} \
                     outside and only the movement of the cut faces stands for {them}. Move that \
                     side a little further out to take {them} in.",
                    side.words(),
                    simplesim_core::command::join_and(&near),
                ));
            }
        }
    }
    Ok(out)
}

/// Whether some of a flat polygon (or line) is in the box `low`..`high`, its sides included:
/// clipped with one side after the other (Sutherland and Hodgman 1974 — to be checked).
fn meets(polygon: &[Point], low: &Point, high: &Point) -> bool {
    let mut left = polygon.to_vec();
    for k in 0..3 {
        for (at, sign) in [(low[k], 1.0), (high[k], -1.0)] {
            let depth = |p: &Point| sign * (p[k] - at);
            let mut next = Vec::with_capacity(left.len() + 1);
            for (i, p) in left.iter().enumerate() {
                let q = &left[(i + 1) % left.len()];
                let (a, b) = (depth(p), depth(q));
                if a >= 0.0 {
                    next.push(*p);
                }
                if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
                    let t = a / (a - b);
                    let mut x: Point = std::array::from_fn(|i| p[i] + t * (q[i] - p[i]));
                    x[k] = at;
                    next.push(x);
                }
            }
            left = next;
        }
    }
    !left.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_triangle_through_a_small_box() {
        let (low, high) = ([0.0; 3], [1.0, 1.0, 0.1]);
        let tri = |z: f64| [[-50.0, -50.0, z], [80.0, -50.0, z], [0.0, 90.0, z]];
        assert!(meets(&tri(0.05), &low, &high));
        assert!(meets(&tri(0.1), &low, &high));
        assert!(!meets(&tri(0.11), &low, &high));
        let aside = [[2.0, 0.0, 0.05], [3.0, 0.0, 0.05], [2.0, 1.0, 0.05]];
        assert!(!meets(&aside, &low, &high));
        assert!(meets(&[[-1.0, 0.5, 0.05], [2.0, 0.5, 0.05]], &low, &high));
        assert!(!meets(&[[-1.0, 1.5, 0.05], [2.0, 1.5, 0.05]], &low, &high));
    }
}
