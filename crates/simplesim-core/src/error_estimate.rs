//! The Zienkiewicz–Zhu error estimate of a run: where the mesh is too coarse.
//!
//! **It is a guide only and changes no result.** The stresses, displacements and every
//! other result are exactly what the solve gave; this module only describes how far the
//! element stresses are from a smoothed (recovered) stress field, element by element.
//!
//! Method (O. C. Zienkiewicz, J. Z. Zhu, "A simple error estimator and adaptive procedure
//! for practical engineering analysis", Int. J. Numer. Meth. Eng. 24 (1987) 337–357;
//! equation numbers to be checked against the paper):
//! - The recovered stress σ* is a nodal stress field interpolated inside each element
//!   with the element's own shape functions, as ZZ 1987 prescribe.
//!   - Tet4 and Tri3: the solver's own nodal stress (the average, at each node, of the
//!     values the elements around it give — the field the stress plots show). This is
//!     the averaging recovery of ZZ 1987 and is chosen because it is exactly the
//!     smoothing SimpleSim already shows; with it the estimate is close to the true
//!     error on linear elements (docs/BENCHMARKS.md, section 10).
//!   - Tet10 and Tri6: superconvergent patch recovery (SPR; O. C. Zienkiewicz,
//!     J. Z. Zhu, Int. J. Numer. Meth. Eng. 33 (1992) 1331–1364): a quadratic fitted
//!     round each corner node to the element stresses at the Gauss points. Plain
//!     averaging is not used for these elements because it under-estimates the error
//!     more and more as the mesh is refined (measured on the Lamé cylinder: effectivity
//!     0.6 falling to 0.4), while SPR's estimate tends to the true error. The plots
//!     still show the averaged stress: this recovery is used for the estimate only.
//! - The error of an element K in the energy norm is
//!   ‖e‖²_K = ∫_K (σ* − σ_h)ᵀ D⁻¹ (σ* − σ_h) dV, with σ_h the element's own stress and D
//!   the elasticity matrix. The energy norm of the solution is
//!   ‖u‖² = Σ_K ∫_K σ_hᵀ D⁻¹ σ_h dV (twice the strain energy).
//! - The overall relative error is η = ‖e‖ / √(‖u‖² + ‖e‖²), shown as a percentage
//!   ("Estimated overall error: 4 %").
//! - The element percentage is ZZ 1987's refinement measure: element K's error against
//!   an equal share of the total, η_K = ‖e‖_K / √((‖u‖² + ‖e‖²) / N) with N elements.
//!   Its root mean square over all elements is η. ZZ 1987 refine the elements whose
//!   η_K is above the error wanted η̄ (ξ_K = η_K / η̄ > 1) and ask for a new size
//!   h_K / ξ_K^(1/p), p the polynomial order (1 for Tet4 / Tri3, 2 for Tet10 / Tri6);
//!   [`ErrorEstimate::refine_hint`] gives that size. A share-based measure is used rather
//!   than each element's error over its own energy because the latter reads near 100 % in
//!   unloaded corners where the error is tiny.
//!
//! The element values themselves are worked out by `simplesim_solver::error_estimate`
//! (it has the element shape functions); this module holds the results and everything
//! built from them. Units: N·mm for energies, mm for sizes.

use std::collections::BTreeSet;

use crate::ids::{EdgeId, FaceId};
use crate::run::{FeMesh, Point};

/// The error asked for when none is given, as a percentage: elements above it are
/// marked for refinement. SimpleSim's choice (a common engineering target, not a value
/// from the paper).
pub const DEFAULT_TARGET_PERCENT: f64 = 5.0;

/// The error estimate of one run, element by element (in `FeMesh` element order:
/// `tets` for 3D, `tris` for 2D).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ErrorEstimate {
    /// ‖e‖²_K of each element (N·mm): the squared energy-norm distance between the
    /// element stress and the recovered stress. 2D: per the study's thickness, per mm
    /// (plane strain) or round the full circle (axisymmetric).
    pub element_error_energy: Vec<f64>,
    /// ∫_K σ_hᵀ D⁻¹ σ_h dV of each element (N·mm): twice the element's strain energy.
    pub element_energy: Vec<f64>,
    /// η_K of each element as a percentage (see the module notes).
    pub element_percent: Vec<f64>,
    /// The overall estimated error η as a percentage.
    pub overall_percent: f64,
}

/// One element with a large error, for the "refine here" hint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorstElement {
    /// Index of the element (into `tets` or `tris`).
    pub element: usize,
    /// Its error η_K as a percentage.
    pub percent: f64,
    /// The mean of its corner positions (mm, world axes).
    pub centre: Point,
    /// Its size: the longest distance between two of its corners (mm).
    pub size: f64,
    /// The element size that would bring it to the target error by ZZ 1987's rule
    /// h / (η_K / η̄)^(1/p) (mm); its own size when it is already at or below the target.
    pub suggested_size: f64,
}

/// What the "refine here" hint needs: the overall error, the worst elements, and the
/// part faces (3D) or section edges (2D) nearest to them.
#[derive(Debug, Clone, PartialEq)]
pub struct RefineHint {
    /// The overall estimated error (%).
    pub overall_percent: f64,
    /// The error asked for (%).
    pub target_percent: f64,
    /// How many elements have an error above `target_percent`.
    pub elements_above_target: usize,
    /// The worst elements, largest error first.
    pub worst: Vec<WorstElement>,
    /// 3D: the CAD faces nearest to the worst elements, nearest to the worst first, no
    /// repeats. Empty for 2D.
    pub faces: Vec<FaceId>,
    /// 2D: the section edges nearest to the worst elements, likewise. Empty for 3D.
    pub edges: Vec<EdgeId>,
}

impl ErrorEstimate {
    /// The estimate from the per-element energies (both in element order, same length):
    /// works out the element and overall percentages. With no strain energy and no error
    /// (an unloaded part) every percentage is 0.
    pub fn from_energies(element_error_energy: Vec<f64>, element_energy: Vec<f64>) -> Self {
        let n = element_error_energy.len();
        let error: f64 = element_error_energy.iter().sum();
        let energy: f64 = element_energy.iter().sum();
        let total = error + energy;
        let overall_percent = if total > 0.0 {
            100.0 * (error / total).sqrt()
        } else {
            0.0
        };
        let share = if n > 0 { total / n as f64 } else { 0.0 };
        let element_percent = element_error_energy
            .iter()
            .map(|&e| {
                if share > 0.0 {
                    100.0 * (e.max(0.0) / share).sqrt()
                } else {
                    0.0
                }
            })
            .collect();
        Self {
            element_error_energy,
            element_energy,
            element_percent,
            overall_percent,
        }
    }

    /// The one-line summary, e.g. "Estimated overall error: 4 %" (below 1 %, one decimal:
    /// "Estimated overall error: 0.4 %").
    pub fn overall_line(&self) -> String {
        format!(
            "Estimated overall error: {} %",
            percent_text(self.overall_percent)
        )
    }

    /// The error at every node (%), for a smooth plot and for reading at points: the
    /// mean of η_K over the elements that use the node (corner and mid-edge nodes). 0 at
    /// a node no element uses. The element values ([`ErrorEstimate::element_percent`])
    /// are the estimate itself; this is only a way to draw it.
    pub fn nodal_percent(&self, mesh: &FeMesh) -> Vec<f64> {
        let mut sum = vec![0.0; mesh.nodes.len()];
        let mut count = vec![0u32; mesh.nodes.len()];
        for (e, &p) in self.element_percent.iter().enumerate() {
            for n in element_nodes(mesh, e) {
                if let (Some(s), Some(c)) = (sum.get_mut(n), count.get_mut(n)) {
                    *s += p;
                    *c += 1;
                }
            }
        }
        sum.iter()
            .zip(&count)
            .map(|(&s, &c)| if c > 0 { s / f64::from(c) } else { 0.0 })
            .collect()
    }

    /// The summary for the "refine here" hint: the `count` worst elements (largest η_K
    /// first) with the size ZZ 1987's rule asks for to reach `target_percent`, how many
    /// elements are above it, and the faces (3D) or edges (2D) nearest to the worst
    /// elements. `mesh` must be the mesh of the run.
    pub fn refine_hint(&self, mesh: &FeMesh, count: usize, target_percent: f64) -> RefineHint {
        let mut order: Vec<usize> = (0..self.element_percent.len()).collect();
        order.sort_by(|&a, &b| {
            self.element_percent[b]
                .total_cmp(&self.element_percent[a])
                .then(a.cmp(&b))
        });
        let p = if mesh.is_quadratic() { 2.0 } else { 1.0 };
        let worst: Vec<WorstElement> = order
            .iter()
            .take(count)
            .map(|&e| {
                let corners = element_corners(mesh, e);
                let centre = mean(&corners);
                let size = longest_side(&corners);
                let percent = self.element_percent[e];
                let suggested_size = if target_percent > 0.0 && percent > target_percent {
                    size / (percent / target_percent).powf(1.0 / p)
                } else {
                    size
                };
                WorstElement {
                    element: e,
                    percent,
                    centre,
                    size,
                    suggested_size,
                }
            })
            .collect();
        let elements_above_target = self
            .element_percent
            .iter()
            .filter(|&&v| v > target_percent)
            .count();
        let (faces, edges) = if mesh.is_2d() {
            (
                Vec::new(),
                nearest_keys(&mesh.edge_segs, &mesh.nodes, &worst),
            )
        } else {
            (
                nearest_keys(&mesh.face_tris, &mesh.nodes, &worst),
                Vec::new(),
            )
        };
        RefineHint {
            overall_percent: self.overall_percent,
            target_percent,
            elements_above_target,
            worst,
            faces,
            edges,
        }
    }
}

/// A percentage as text: whole numbers from 1 % up, one decimal below.
pub fn percent_text(p: f64) -> String {
    if !p.is_finite() {
        return "?".to_string();
    }
    if p < 1.0 {
        format!("{p:.1}")
    } else {
        format!("{p:.0}")
    }
}

/// Every node of element `e` (corners and mid-edge nodes).
fn element_nodes(mesh: &FeMesh, e: usize) -> Vec<usize> {
    let mut v = Vec::new();
    if mesh.is_2d() {
        if let Some(t) = mesh.tris.get(e) {
            v.extend_from_slice(t);
        }
        if let Some(m) = mesh.tri_mid.get(e) {
            v.extend_from_slice(m);
        }
    } else {
        if let Some(t) = mesh.tets.get(e) {
            v.extend_from_slice(t);
        }
        if let Some(m) = mesh.mid.get(e) {
            v.extend_from_slice(m);
        }
    }
    v
}

/// The corner positions of element `e`.
fn element_corners(mesh: &FeMesh, e: usize) -> Vec<Point> {
    let ids: Vec<usize> = if mesh.is_2d() {
        mesh.tris.get(e).map(|t| t.to_vec()).unwrap_or_default()
    } else {
        mesh.tets.get(e).map(|t| t.to_vec()).unwrap_or_default()
    };
    ids.iter()
        .filter_map(|&n| mesh.nodes.get(n).copied())
        .collect()
}

fn mean(points: &[Point]) -> Point {
    if points.is_empty() {
        return [0.0; 3];
    }
    let n = points.len() as f64;
    std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / n)
}

fn distance(a: Point, b: Point) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn longest_side(points: &[Point]) -> f64 {
    let mut h: f64 = 0.0;
    for (i, a) in points.iter().enumerate() {
        for b in &points[i + 1..] {
            h = h.max(distance(*a, *b));
        }
    }
    h
}

/// For each worst element in turn, the key (face or edge) whose boundary pieces come
/// nearest its centre (distance to the pieces' corners and their middles); keys in that
/// order, no repeats.
fn nearest_keys<K: Copy + Ord, const N: usize>(
    pieces: &std::collections::BTreeMap<K, Vec<[usize; N]>>,
    nodes: &[Point],
    worst: &[WorstElement],
) -> Vec<K> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for w in worst {
        let mut best: Option<(f64, K)> = None;
        for (&key, list) in pieces {
            for piece in list {
                let corners: Vec<Point> = piece
                    .iter()
                    .filter_map(|&n| nodes.get(n).copied())
                    .collect();
                let middle = mean(&corners);
                let d = corners
                    .iter()
                    .chain(std::iter::once(&middle))
                    .map(|&p| distance(p, w.centre))
                    .fold(f64::INFINITY, f64::min);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, key));
                }
            }
        }
        if let Some((_, key)) = best
            && seen.insert(key)
        {
            out.push(key);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::run::PlaneFrame;
    use std::collections::BTreeMap;

    /// Two Tet4 elements sharing a face, the second touching face 7 only.
    fn two_tets() -> FeMesh {
        let mut face_tris = BTreeMap::new();
        face_tris.insert(FaceId(3), vec![[0, 1, 2]]);
        face_tris.insert(FaceId(7), vec![[1, 2, 4]]);
        FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
            ],
            tets: vec![[0, 1, 2, 3], [1, 2, 3, 4]],
            face_tris,
            ..FeMesh::default()
        }
    }

    /// η = √(Σe / (Σe + Σu)); η_K = √(e_K / ((Σe + Σu)/N)); the RMS of η_K is η.
    #[test]
    fn percentages_follow_the_formulas() {
        let est = ErrorEstimate::from_energies(vec![1.0, 3.0], vec![40.0, 56.0]);
        assert!((est.overall_percent - 20.0).abs() < 1e-12);
        let share = 100.0_f64 / 2.0;
        assert!((est.element_percent[0] - 100.0_f64 * (1.0 / share).sqrt()).abs() < 1e-12);
        assert!((est.element_percent[1] - 100.0_f64 * (3.0 / share).sqrt()).abs() < 1e-12);
        let rms = (est.element_percent.iter().map(|p| p * p).sum::<f64>() / 2.0).sqrt();
        assert!((rms - est.overall_percent).abs() < 1e-12);
        assert_eq!(est.overall_line(), "Estimated overall error: 20 %");
    }

    #[test]
    fn an_unloaded_part_reads_zero() {
        let est = ErrorEstimate::from_energies(vec![0.0; 3], vec![0.0; 3]);
        assert_eq!(est.overall_percent, 0.0);
        assert_eq!(est.element_percent, vec![0.0; 3]);
        assert_eq!(est.overall_line(), "Estimated overall error: 0.0 %");
        let none = ErrorEstimate::from_energies(Vec::new(), Vec::new());
        assert_eq!(none.overall_percent, 0.0);
    }

    #[test]
    fn percent_text_rounds() {
        assert_eq!(percent_text(4.4), "4");
        assert_eq!(percent_text(12.6), "13");
        assert_eq!(percent_text(0.44), "0.4");
        assert_eq!(percent_text(f64::NAN), "?");
    }

    #[test]
    fn nodal_values_are_element_means() {
        let mesh = two_tets();
        let est = ErrorEstimate {
            element_percent: vec![2.0, 6.0],
            ..ErrorEstimate::default()
        };
        let n = est.nodal_percent(&mesh);
        assert_eq!(n, vec![2.0, 4.0, 4.0, 4.0, 6.0]);
    }

    /// The worst element comes first, with ZZ's size h / (η_K/η̄)^(1/p) (Tet4: p = 1),
    /// and the nearest face of each worst element in that order.
    #[test]
    fn refine_hint_lists_worst_elements_and_nearest_faces() {
        let mesh = two_tets();
        let est = ErrorEstimate::from_energies(vec![2.0, 18.0], vec![40.0, 40.0]);
        let hint = est.refine_hint(&mesh, 5, 10.0);
        assert_eq!(hint.worst.len(), 2);
        assert_eq!(hint.worst[0].element, 1);
        assert_eq!(hint.elements_above_target, 2);
        let w = hint.worst[0];
        assert!((w.percent - 60.0).abs() < 1e-9, "{w:?}");
        assert!((w.size - 2.0_f64.sqrt()).abs() < 1e-12);
        assert!((w.suggested_size - w.size / 6.0).abs() < 1e-12);
        assert_eq!(hint.faces, vec![FaceId(7), FaceId(3)]);
        assert!(hint.edges.is_empty());
        // At or below the target: the size stays.
        let calm = est.refine_hint(&mesh, 1, 100.0);
        assert_eq!(calm.worst[0].suggested_size, calm.worst[0].size);
        assert_eq!(calm.elements_above_target, 0);
    }

    #[test]
    fn refine_hint_names_edges_in_2d() {
        let mut edge_segs = BTreeMap::new();
        edge_segs.insert(EdgeId(1), vec![[0, 1]]);
        edge_segs.insert(EdgeId(2), vec![[2, 3]]);
        let mesh = FeMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 5.0, 0.0],
                [0.0, 5.0, 0.0],
                [0.5, 1.0, 0.0],
                [0.5, 4.0, 0.0],
            ],
            tris: vec![[0, 1, 4], [2, 3, 5]],
            edge_segs,
            plane: Some(PlaneFrame {
                origin: [0.0; 3],
                u: [1.0, 0.0, 0.0],
                v: [0.0, 1.0, 0.0],
            }),
            ..FeMesh::default()
        };
        let est = ErrorEstimate::from_energies(vec![0.1, 4.0], vec![10.0, 10.0]);
        let hint = est.refine_hint(&mesh, 1, DEFAULT_TARGET_PERCENT);
        assert_eq!(hint.edges, vec![EdgeId(2)]);
        assert!(hint.faces.is_empty());
    }
}
