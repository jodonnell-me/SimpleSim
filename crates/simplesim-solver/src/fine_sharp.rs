//! The stress that the cut check of a fine model compares with (issue #355): the highest one
//! away from places where the exact stress has no limit.
//!
//! # Why
//! At a sharp inside corner and at the border of a fixture the highest calculated stress rises
//! as h^(λ − 1) when the elements get smaller, for ever (`adaptive::sharp` has the theory). A
//! difference given as a share of that stress falls towards zero with it: with a fine enough
//! mesh every cut would pass the check.
//!
//! # Which places
//! Adaptive meshing proves such a place by its passes. A fine model has one mesh, so here the
//! shape decides alone (`adaptive::sharp::by_shape_alone`: the angle of the material in the CAD
//! shape, and what the fixtures hold). An edge of the part that lies on the border of a cut
//! face counts too: the piece does not have the angle that the part has there.
//!
//! # How far from them
//! A distance in elements would not do: the stress two elements away rises for ever as well.
//! The distance must not depend on the fine mesh. It is the smaller of [`SHARE_OF_PART`] of the
//! diagonal of the part (the most that adaptive meshing leaves out) and [`SHARE_OF_PIECE`] of
//! the diagonal of the piece (so that a small box is not left out as a whole). Elements that
//! touch the edge are always left out, however large. The two shares are SimpleSim's choice.
//!
//! The reference is never above the highest stress, so a place that is left out without need
//! makes the check stricter, never easier.
//!
//! # Measured
//! `reference_table` in `simplesim-bench/tests/fine_study.rs`; Tet10 fine meshes. MPa, and the
//! measured difference of the cut in % of each stress. The Tet4 rows were made before draft
//! full runs were ruled out (`fine_study`):
//!
//! | Cut out | Full run | Fine size (mm) | Highest | Reference | Cut, % of highest | Cut, % of reference |
//! |---|---|---|---|---|---|---|
//! | Cantilever at its wall | Tet10, 10 mm | 5 / 2.5 / 1.25 | 38.4 / 45.3 / 57.9 | 34.3 / 34.8 / 35.6 | 1.7 / 1.4 / 1.3 | 1.9 / 1.9 / 2.0 |
//! | the same | Tet4, 5 mm | 5 / 2.5 / 1.25 | 32.8 / 38.7 / 49.5 | 29.1 / 29.5 / 30.3 | 8.9 / 10.3 / 8.8 | 10.0 / 13.5 / 14.4 |
//! | Sharp L-shaped notch | Tet10, 10 mm | 3 / 1.5 / 0.75 | 146 / 172 / 211 | 117 / 124 / 119 | 1.2 / 1.1 / 0.9 | 1.4 / 1.5 / 1.6 |
//! | the same | Tet4, 5 mm | 3 / 1.5 / 0.75 | 141 / 166 / 203 | 113 / 120 / 116 | 7.0 / 6.6 / 5.8 | 8.7 / 9.1 / 10.2 |
//! | the same, cut 6 mm away | Tet10, 10 mm | 1.6 / 0.8 / 0.4 | 168 / 199 / 249 | 128 / 136 / 131 | 4.2 / 3.7 / 3.6 | 5.6 / 5.4 / 6.7 |
//!
//! The last row passes the limit of 5 % with the plain highest stress and fails with the
//! reference. Its fine model is not clearly bad: next to the wide cut with a better full run
//! (5 mm) its highest stress at the same element size is about 0 to 4 % lower. So the reference
//! can also give a warning more where the cut is close.
//!
//! # What it does not know
//! Other places without a limit: a load that ends in the middle of a face or acts along an
//! edge, and the kinks that a Tet4 full run leaves in the movement of the cut.

use crate::adaptive::sharp::{by_shape_alone, pair, sides_3d, to_piece};
use simplesim_core::adaptive::{SharpCorner, SharpEvidence, SharpKind};
use simplesim_core::fine_piece::FinePiece;
use simplesim_core::run::{FeMesh, Point, bounds_of, von_mises};
use simplesim_core::{FaceGroup, FaceId, Fixture, PartEdgeId};
use std::collections::{BTreeSet, HashSet};

/// The distance left out, as a share of the diagonal of the whole part.
pub(crate) const SHARE_OF_PART: f64 = 0.02;
/// The same as a share of the diagonal of the piece.
pub(crate) const SHARE_OF_PIECE: f64 = 0.05;

/// The places of a piece where the exact stress has no limit.
pub(crate) struct Unlimited {
    lines: Vec<(PartEdgeId, SharpKind, [usize; 2])>,
    radius: f64,
}

/// What [`Unlimited::reference`] finds.
pub(crate) struct Reference {
    pub stress: f64,
    /// The place at which the plain highest stress is, if any.
    pub sharp: Option<SharpCorner>,
    /// There is nothing away from such places.
    pub all_near_sharp: bool,
}

impl Unlimited {
    /// Finds them; `full` is the mesh of the full run.
    pub fn of(
        full: &FeMesh,
        piece: &FinePiece,
        fixtures: &[Fixture],
        groups: &[FaceGroup],
    ) -> Self {
        let mesh = piece.mesh;
        let mut lines = by_shape_alone(mesh, fixtures, groups);
        // Edges of the part on the border of the cut; only where the mesher read the angles,
        // as for the others.
        if !mesh.cad_angles.lines.is_empty() {
            let cut: BTreeSet<FaceId> = piece.cut_faces.iter().map(|c| c.id).collect();
            let known: HashSet<(usize, usize)> =
                lines.iter().map(|(.., [a, b])| pair(*a, *b)).collect();
            let sides = sides_3d(mesh);
            for (edge, pieces) in &mesh.edge_lines {
                for &[a, b] in pieces {
                    let p = pair(a, b);
                    let on_cut = (sides.get(&p)).is_some_and(|s| s.iter().any(|f| cut.contains(f)));
                    if on_cut && !known.contains(&p) {
                        lines.push((*edge, SharpKind::InsideCorner, [a, b]));
                    }
                }
            }
        }
        let diagonal = |mesh: &FeMesh| {
            bounds_of(&mesh.nodes).map_or(0.0, |(lo, hi)| {
                (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
            })
        };
        let radius = (SHARE_OF_PART * diagonal(full)).min(SHARE_OF_PIECE * diagonal(mesh));
        Self { lines, radius }
    }

    /// The highest von Mises stress away from them.
    pub fn reference(&self, mesh: &FeMesh, stress: &[[f64; 6]]) -> Reference {
        let vm: Vec<f64> = stress.iter().map(von_mises).collect();
        let highest = vm.iter().copied().fold(0.0, f64::max);
        let plain = |all_near_sharp| Reference {
            stress: highest,
            sharp: None,
            all_near_sharp,
        };
        if self.lines.is_empty() {
            return plain(false);
        }
        // The nodes of the elements that touch a line.
        let on: HashSet<usize> = self.lines.iter().flat_map(|l| l.2).collect();
        let mut touching = vec![false; mesh.nodes.len()];
        for (e, t) in mesh.tets.iter().enumerate() {
            if t.iter().any(|n| on.contains(n)) {
                for &n in t.iter().chain(mesh.mid.get(e).into_iter().flatten()) {
                    touching[n] = true;
                }
            }
        }
        // The nearest line of a node, and how far it is.
        let nearest = |n: usize| {
            let p = mesh.nodes[n];
            let far =
                |(.., [a, b]): &(_, _, [usize; 2])| to_piece(p, mesh.nodes[*a], mesh.nodes[*b]).0;
            (self.lines.iter())
                .map(|l| (far(l), l))
                .min_by(|a, b| a.0.total_cmp(&b.0))
        };
        // From the highest down, so that few nodes are measured.
        let mut order: Vec<usize> = (0..vm.len()).collect();
        order.sort_by(|a, b| vm[*b].total_cmp(&vm[*a]).then(a.cmp(b)));
        let left_out =
            |n: usize| touching[n] || nearest(n).is_some_and(|(far, _)| far <= self.radius);
        let Some(first) = order.iter().position(|&n| !left_out(n)) else {
            return plain(true);
        };
        let sharp = (order.first().copied().filter(|_| first > 0))
            .and_then(&nearest)
            .map(|(_, (edge, kind, [a, b]))| {
                let ends: [Point; 2] = [mesh.nodes[*a], mesh.nodes[*b]];
                let along = to_piece(mesh.nodes[order[0]], ends[0], ends[1]).1;
                SharpCorner {
                    kind: *kind,
                    evidence: SharpEvidence::Shape,
                    position: std::array::from_fn(|k| {
                        ends[0][k] + along * (ends[1][k] - ends[0][k])
                    }),
                    pieces: (self.lines.iter())
                        .filter(|l| l.0 == *edge)
                        .map(|l| l.2.map(|n| mesh.nodes[n]))
                        .collect(),
                    radius: self.radius,
                    part_edges: vec![(None, *edge)],
                    edges: Vec::new(),
                }
            });
        Reference {
            stress: vm[order[first]],
            sharp,
            all_near_sharp: false,
        }
    }
}
