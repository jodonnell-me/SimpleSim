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
//! - The element percentage (what the plot shows) is the element's error as a share of
//!   the part's stress level: its RMS stress error in energy terms over the part's RMS
//!   stress level, P_K = √(‖e‖²_K / V_K) / √((‖u‖² + ‖e‖²) / V) × 100, with V_K the
//!   element's volume and V = Σ V_K (2D: the same measure as the energy integrals, t·A,
//!   1 mm × A or 2πr·A). It does not depend on how many elements there are or how the
//!   mesh is graded, and its volume-weighted root mean square, √(Σ V_K P_K² / V), is the
//!   overall η. It is not an element's error over its own energy, which reads near 100 %
//!   in unloaded corners where the error is tiny.
//! - ZZ 1987's refinement measure is kept for the size the hint suggests: element K's
//!   error against an equal share of the total, η_K = ‖e‖_K / √((‖u‖² + ‖e‖²) / N) with N
//!   elements ([`ErrorEstimate::share_percent`]; its plain root mean square is η). ZZ 1987
//!   refine the elements whose η_K is above the error wanted η̄ (ξ_K = η_K / η̄ > 1) and
//!   ask for a new size h_K / ξ_K^(1/p), p the polynomial order (1 for Tet4 / Tri3, 2 for
//!   Tet10 / Tri6). [`ErrorEstimate::refine_hint`] picks the worst elements by the
//!   plotted percentage, so the hint points where the plot is red, and gives ZZ's size
//!   for each.
//!
//! The element values themselves are worked out by `simplesim_solver::error_estimate`
//! (it has the element shape functions); this module holds the results and everything
//! built from them. Units: N·mm for energies, mm for sizes.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{EdgeId, FaceId, PartId};
use crate::run::{FeMesh, Point};

/// The error asked for when none is given, as a percentage: elements above it are
/// marked for refinement. SimpleSim's choice (a common engineering target, not a value
/// from the paper).
pub const DEFAULT_TARGET_PERCENT: f64 = 5.0;

/// The error estimate of one run, element by element: for 2D in the order of `FeMesh::tris`; for
/// 3D first `FeMesh::tets`, then the shell elements, `ShellMesh::tris`
/// ([`FeMesh::shell_number`]). Beam elements have none: [`ErrorEstimate::beams_left_out`].
///
/// Solids and shells in one study have one overall error: both are energies of the same model, so
/// they add up.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ErrorEstimate {
    /// ‖e‖²_K of each element (N·mm): the squared energy-norm distance between the
    /// element stress and the recovered stress. 2D: per the study's thickness, per mm
    /// (plane strain) or round the full circle (axisymmetric).
    pub element_error_energy: Vec<f64>,
    /// ∫_K σ_hᵀ D⁻¹ σ_h dV of each element (N·mm): twice the element's strain energy.
    pub element_energy: Vec<f64>,
    /// V_K of each element (mm³; 2D: t·A, 1 mm × A or 2πr·A, as the energies).
    pub element_volume: Vec<f64>,
    /// P_K of each element: its error as a percentage of the part's stress level (see
    /// the module notes). This is what the plot shows.
    pub element_percent: Vec<f64>,
    /// The overall estimated error η as a percentage.
    pub overall_percent: f64,
    /// How many beam elements the study has. **Their error is not known and not in here**, neither
    /// as an error nor as energy, so every percentage is that of the solids and shells alone.
    pub beams_left_out: usize,
    /// The study has draft elements (three nodes) on shells: see [`DRAFT_SHELLS`].
    pub draft_shells: bool,
    /// The elements of shells whose error lies mostly in the thin layer at an edge of the sheet, with
    /// their size there against the length over which the layer falls (about a third of the thickness).
    /// It only becomes smaller once the elements are about as small as the sheet is thick.
    pub in_edge_layer: BTreeMap<usize, f64>,
}

/// One element with a large error, for the "refine here" hint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorstElement {
    /// Index of the element (into `tets` or `tris`).
    pub element: usize,
    /// Its error as a percentage of the part's stress level (as plotted).
    pub percent: f64,
    /// ZZ 1987's equal-share measure η_K (%), which `suggested_size` uses.
    pub share_percent: f64,
    /// The mean of its corner positions (mm, world axes).
    pub centre: Point,
    /// Its size: the longest distance between two of its corners (mm).
    pub size: f64,
    /// The element size that would bring it to the target error by ZZ 1987's rule
    /// h / (η_K / η̄)^(1/p) with the equal-share η_K (mm); its own size when η_K is already
    /// at or below the target.
    pub suggested_size: f64,
}

/// What the "refine here" hint needs: the overall error, the worst elements, and the
/// part faces (3D) or section edges (2D) nearest to them.
#[derive(Debug, Clone, PartialEq)]
pub struct RefineHint {
    /// The overall estimated error (%).
    pub overall_percent: f64,
    /// How many elements of beams are not in it ([`ErrorEstimate::beams_left_out`]).
    pub beams_left_out: usize,
    /// The study has draft elements on shells ([`ErrorEstimate::draft_shells`]).
    pub draft_shells: bool,
    /// The error asked for (%).
    pub target_percent: f64,
    /// How many elements have a plotted error above `target_percent`.
    pub elements_above_target: usize,
    /// The worst elements, largest error first.
    pub worst: Vec<WorstElement>,
    /// 3D: the CAD faces nearest to the worst elements, nearest to the worst first, no
    /// repeats. Empty for 2D. With the part each belongs to, for a study with several.
    pub faces: Vec<(Option<PartId>, FaceId)>,
    /// 2D: the section edges nearest to the worst elements, likewise. Empty for 3D.
    pub edges: Vec<EdgeId>,
}

impl ErrorEstimate {
    /// The estimate from the per-element energies and volumes (all in element order, same
    /// length): works out the element and overall percentages. With no strain energy and
    /// no error (an unloaded part) every percentage is 0; an element without volume reads 0.
    pub fn from_energies(
        element_error_energy: Vec<f64>,
        element_energy: Vec<f64>,
        element_volume: Vec<f64>,
    ) -> Self {
        let error: f64 = element_error_energy.iter().sum();
        let energy: f64 = element_energy.iter().sum();
        let volume: f64 = element_volume.iter().sum();
        let total = error + energy;
        let overall_percent = if total > 0.0 {
            100.0 * (error / total).sqrt()
        } else {
            0.0
        };
        // The part's mean energy density (N·mm / mm³) of error plus solution.
        let level = if volume > 0.0 { total / volume } else { 0.0 };
        let element_percent = element_error_energy
            .iter()
            .zip(&element_volume)
            .map(|(&e, &v)| {
                if level > 0.0 && v > 0.0 {
                    100.0 * (e.max(0.0) / v / level).sqrt()
                } else {
                    0.0
                }
            })
            .collect();
        Self {
            element_error_energy,
            element_energy,
            element_volume,
            element_percent,
            in_edge_layer: BTreeMap::new(),
            overall_percent,
            beams_left_out: 0,
            draft_shells: false,
        }
    }

    /// ZZ 1987's equal-share measure η_K = ‖e‖_K / √((‖u‖² + ‖e‖²) / N) of element `e`
    /// as a percentage (module notes); 0 for an unknown element or an unloaded part.
    pub fn share_percent(&self, e: usize) -> f64 {
        let n = self.element_error_energy.len();
        let total: f64 =
            self.element_error_energy.iter().sum::<f64>() + self.element_energy.iter().sum::<f64>();
        match self.element_error_energy.get(e) {
            Some(&err) if total > 0.0 => 100.0 * (err.max(0.0) * n as f64 / total).sqrt(),
            _ => 0.0,
        }
    }

    /// Makes every error larger by the same: `by` times as an energy.
    pub fn raise(&mut self, by: f64) {
        let energies = std::mem::take(&mut self.element_error_energy);
        let raised = Self::from_energies(
            energies.into_iter().map(|e| by * e).collect(),
            std::mem::take(&mut self.element_energy),
            std::mem::take(&mut self.element_volume),
        );
        *self = Self {
            beams_left_out: self.beams_left_out,
            draft_shells: self.draft_shells,
            in_edge_layer: std::mem::take(&mut self.in_edge_layer),
            ..raised
        };
    }

    /// The one-line summary, e.g. "Estimated overall error: 4 %" (below 1 %, one decimal:
    /// "Estimated overall error: 0.4 %"). With beams in the study it says that they are not in it,
    /// and with draft shells how large the real error can be.
    pub fn overall_line(&self) -> String {
        let line = format!(
            "Estimated overall error: {} %",
            percent_text(self.overall_percent)
        );
        let remarks = remarks(self.beams_left_out, self.draft_shells);
        if remarks.is_empty() {
            return line;
        }
        format!("{line} ({})", remarks.join("; "))
    }

    /// The error at every node (%), for a smooth plot and for reading at points: the
    /// mean of the plotted element percentages over the elements that use the node (corner and mid-edge nodes). 0 at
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

    /// The summary for the "refine here" hint: the `count` worst elements (largest plotted
    /// percentage first, so the hint points where the plot is red) with the size ZZ 1987's
    /// rule asks for to reach `target_percent` (from the equal-share measure, module
    /// notes), how many elements plot above the target, and the faces (3D) or edges (2D)
    /// nearest to the worst elements. `mesh` must be the mesh of the run.
    pub fn refine_hint(&self, mesh: &FeMesh, count: usize, target_percent: f64) -> RefineHint {
        let mut order: Vec<usize> = (0..self.element_percent.len()).collect();
        order.sort_by(|&a, &b| {
            self.element_percent[b]
                .total_cmp(&self.element_percent[a])
                .then(a.cmp(&b))
        });
        // Beside draft solids there can be shells of high quality.
        let power = |e: usize| {
            let shell = !mesh.is_2d() && e >= mesh.tets.len();
            let quadratic = if shell {
                !mesh.shells.tri_mid.is_empty()
            } else {
                mesh.is_quadratic()
            };
            if quadratic { 2.0 } else { 1.0 }
        };
        let worst: Vec<WorstElement> = order
            .iter()
            .take(count)
            .map(|&e| {
                let corners = element_corners(mesh, e);
                let centre = mean(&corners);
                let size = longest_side(&corners);
                let percent = self.element_percent[e];
                let share_percent = self.share_percent(e);
                let suggested_size = if target_percent > 0.0 && share_percent > target_percent {
                    size / (share_percent / target_percent).powf(1.0 / power(e))
                } else {
                    size
                };
                WorstElement {
                    element: e,
                    percent,
                    share_percent,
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
                nearest_keys(&mesh.edge_segs, &mesh.nodes, &worst, |_, _| true),
            )
        } else {
            (
                // The faces of the element's own part.
                nearest_keys(&mesh.face_tris, &mesh.nodes, &worst, |e, key| {
                    mesh.cad_face(key).0 == mesh.part_of_element(e)
                })
                .into_iter()
                .map(|key| mesh.cad_face(key))
                .collect(),
                Vec::new(),
            )
        };
        RefineHint {
            beams_left_out: self.beams_left_out,
            draft_shells: self.draft_shells,
            overall_percent: self.overall_percent,
            target_percent,
            elements_above_target,
            worst,
            faces,
            edges,
        }
    }
}

/// A percentage of the kind of [`ErrorEstimate::overall_percent`] once the error is `by` times as large as an
/// energy.
pub fn raised_percent(percent: f64, by: f64) -> f64 {
    let share = (percent / 100.0).powi(2);
    100.0 * (by * share / (1.0 - share + by * share)).sqrt()
}

/// What is said with an overall error that beams are not in.
pub const WITHOUT_BEAMS: &str = "without the beams";

/// What is said with the estimate of draft shell elements. Against the true error it is 0.55 to 1.0 on plates
/// and as low as 0.32 on round ones and very thin tubes (docs/BENCHMARKS.md, section 18). Nothing is added to the number: how
/// much is missing depends on the shape of the mesh and not on something that the results show.
pub const DRAFT_SHELLS: &str =
    "with draft shell elements the real error can be 2 times as large or more";

/// What has to be said with an overall error, for a list in brackets.
pub fn remarks(beams_left_out: usize, draft_shells: bool) -> Vec<&'static str> {
    let both = [
        (beams_left_out > 0, WITHOUT_BEAMS),
        (draft_shells, DRAFT_SHELLS),
    ];
    (both.into_iter())
        .filter_map(|(is, text)| is.then_some(text))
        .collect()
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
        if let Some(shell) = e.checked_sub(mesh.tets.len()) {
            v = mesh.shells.nodes_of(shell);
        }
    }
    v
}

/// The corner positions of element `e`.
fn element_corners(mesh: &FeMesh, e: usize) -> Vec<Point> {
    let ids: Vec<usize> = if mesh.is_2d() {
        mesh.tris.get(e).map(|t| t.to_vec()).unwrap_or_default()
    } else {
        let shell = || mesh.shells.tris.get(e.checked_sub(mesh.tets.len())?);
        (mesh.tets.get(e).map(|t| t.to_vec()))
            .or_else(|| shell().map(|t| t.to_vec()))
            .unwrap_or_default()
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
/// order, no repeats. `may`: whether a key may be given for an element.
fn nearest_keys<K: Copy + Ord, const N: usize>(
    pieces: &std::collections::BTreeMap<K, Vec<[usize; N]>>,
    nodes: &[Point],
    worst: &[WorstElement],
    may: impl Fn(usize, K) -> bool,
) -> Vec<K> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for w in worst {
        let mut best: Option<(f64, K)> = None;
        for (&key, list) in pieces.iter().filter(|(k, _)| may(w.element, **k)) {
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

    /// η = √(Σe / (Σe + Σu)); P_K = √(e_K / V_K) / √((Σe + Σu) / V); the volume-weighted
    /// RMS of P_K is η; ZZ's equal-share η_K = √(e_K / ((Σe + Σu)/N)).
    #[test]
    fn percentages_follow_the_formulas() {
        let est = ErrorEstimate::from_energies(vec![1.0, 3.0], vec![40.0, 56.0], vec![1.0, 4.0]);
        assert!((est.overall_percent - 20.0).abs() < 1e-12);
        let level = 100.0_f64 / 5.0;
        assert!((est.element_percent[0] - 100.0 * (1.0 / 1.0 / level).sqrt()).abs() < 1e-12);
        assert!((est.element_percent[1] - 100.0 * (3.0 / 4.0 / level).sqrt()).abs() < 1e-12);
        let rms = ((1.0 * est.element_percent[0].powi(2) + 4.0 * est.element_percent[1].powi(2))
            / 5.0)
            .sqrt();
        assert!((rms - est.overall_percent).abs() < 1e-12);
        assert!((est.share_percent(0) - 100.0 * (2.0_f64 / 100.0).sqrt()).abs() < 1e-12);
        assert!((est.share_percent(1) - 100.0 * (6.0_f64 / 100.0).sqrt()).abs() < 1e-12);
        assert_eq!(est.share_percent(7), 0.0);
        assert_eq!(est.overall_line(), "Estimated overall error: 20 %");
    }

    /// Cutting an element into two halves with the same error density leaves every
    /// element percentage as it was (it does not depend on the element count), and the
    /// volume-weighted RMS still equals the overall figure on a graded set.
    #[test]
    fn element_percent_does_not_depend_on_the_element_count() {
        let one = ErrorEstimate::from_energies(vec![1.0, 3.0], vec![40.0, 56.0], vec![1.0, 4.0]);
        let two = ErrorEstimate::from_energies(
            vec![1.0, 1.5, 1.5],
            vec![40.0, 28.0, 28.0],
            vec![1.0, 2.0, 2.0],
        );
        assert!((one.element_percent[0] - two.element_percent[0]).abs() < 1e-12);
        assert!((one.element_percent[1] - two.element_percent[1]).abs() < 1e-12);
        assert!((one.element_percent[1] - two.element_percent[2]).abs() < 1e-12);
        assert!((one.overall_percent - two.overall_percent).abs() < 1e-12);
        let graded = ErrorEstimate::from_energies(
            vec![0.5, 2.0, 0.01, 7.0],
            vec![10.0, 3.0, 80.0, 25.0],
            vec![0.1, 0.4, 50.0, 3.0],
        );
        let v: f64 = graded.element_volume.iter().sum();
        let rms = (graded
            .element_percent
            .iter()
            .zip(&graded.element_volume)
            .map(|(p, vk)| vk * p * p)
            .sum::<f64>()
            / v)
            .sqrt();
        assert!((rms - graded.overall_percent).abs() < 1e-12 * graded.overall_percent);
    }

    #[test]
    fn the_line_says_what_is_not_in_it() {
        let mut est = ErrorEstimate::from_energies(vec![4.0], vec![96.0], vec![1.0]);
        assert_eq!(est.overall_line(), "Estimated overall error: 20 %");
        est.draft_shells = true;
        // Also when the estimate is raised.
        est.raise(1.0);
        assert_eq!(
            est.overall_line(),
            "Estimated overall error: 20 % (with draft shell elements the real error can be 2 times as large or more)"
        );
        est.beams_left_out = 3;
        assert!(
            est.overall_line()
                .contains("(without the beams; with draft shell")
        );
    }

    #[test]
    fn an_unloaded_part_reads_zero() {
        let est = ErrorEstimate::from_energies(vec![0.0; 3], vec![0.0; 3], vec![1.0; 3]);
        assert_eq!(est.overall_percent, 0.0);
        assert_eq!(est.element_percent, vec![0.0; 3]);
        assert_eq!(est.overall_line(), "Estimated overall error: 0.0 %");
        let none = ErrorEstimate::from_energies(Vec::new(), Vec::new(), Vec::new());
        assert_eq!(none.overall_percent, 0.0);
        let flat = ErrorEstimate::from_energies(vec![1.0, 1.0], vec![1.0, 1.0], vec![1.0, 0.0]);
        assert_eq!(flat.element_percent[1], 0.0);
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
        let est = ErrorEstimate::from_energies(vec![2.0, 18.0], vec![40.0, 40.0], vec![1.0, 1.0]);
        let hint = est.refine_hint(&mesh, 5, 10.0);
        assert_eq!(hint.worst.len(), 2);
        assert_eq!(hint.worst[0].element, 1);
        assert_eq!(hint.elements_above_target, 2);
        let w = hint.worst[0];
        assert!((w.percent - 60.0).abs() < 1e-9, "{w:?}");
        assert!((w.size - 2.0_f64.sqrt()).abs() < 1e-12);
        assert!((w.suggested_size - w.size / 6.0).abs() < 1e-12);
        assert_eq!(hint.faces, vec![(None, FaceId(7)), (None, FaceId(3))]);
        assert!(hint.edges.is_empty());
        // At or below the target: the size stays.
        let calm = est.refine_hint(&mesh, 1, 100.0);
        assert_eq!(calm.worst[0].suggested_size, calm.worst[0].size);
        assert_eq!(calm.elements_above_target, 0);
        // The worst element is the one the plot shows highest (error per volume), and its
        // size comes from ZZ's equal-share measure: here the tiny element 0 has the
        // highest plotted error but only a fifth of the error energy (η_K = 20 %).
        let dense =
            ErrorEstimate::from_energies(vec![2.0, 18.0], vec![40.0, 40.0], vec![0.01, 100.0]);
        let hint = dense.refine_hint(&mesh, 1, 10.0);
        let w = hint.worst[0];
        assert_eq!(w.element, 0);
        assert!(w.percent > dense.element_percent[1]);
        assert!((w.share_percent - 20.0).abs() < 1e-9);
        assert!((w.suggested_size - w.size / 2.0).abs() < 1e-12);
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
        let est = ErrorEstimate::from_energies(vec![0.1, 4.0], vec![10.0, 10.0], vec![1.0, 1.0]);
        let hint = est.refine_hint(&mesh, 1, DEFAULT_TARGET_PERCENT);
        assert_eq!(hint.edges, vec![EdgeId(2)]);
        assert!(hint.faces.is_empty());
    }
}
