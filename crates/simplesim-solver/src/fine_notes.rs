//! What the user should know about the mesh of a fine model compared with the full run's: that
//! it is not finer there, or of draft quality. Both leave the results as they are.

use crate::cut_check::mean_edge;
use crate::submodel::Reader;
use simplesim_core::run::{FeMesh, Point};

/// From this share of the full run's element size on, a fine mesh is not clearly finer.
///
/// Gmsh meshes the piece alone, so a mesh asked for at the full run's size does not come out the
/// same: 0.83 (typical element) and 0.70 to 0.78 (at the highest stress) on the cantilever of
/// `tests/fine_study.rs`. Automatic fine meshes, which ask for half the full run's size, gave 0.2
/// to 0.5 on the cases of that file.
const NOT_FINER: f64 = 0.8;

const NOT_FINER_NOTE: &str = "The mesh of the fine model is not clearly finer than the mesh of \
     the full study";

const DRAFT_NOTE: &str = "The fine model has a draft quality mesh (Tet4). Its stresses are much \
     less exact than with high quality, most of all in bending. Set the fine model to high \
     quality.";

/// The notes for a fine model with the mesh `fine` and the von Mises stress `von_mises` at its
/// nodes, driven by a run on `full`.
///
/// Sizes are the mean edge lengths of the elements themselves, not the sizes asked for. Each
/// element of the fine mesh is compared with the element of the full run's mesh at its middle.
/// The mesh is not clearly finer when that holds for the typical (median) element of the area, or on
/// average for the elements at the highest stress (an adaptive full run is fine only where it
/// matters).
pub(crate) fn mesh_notes(full: &FeMesh, fine: &FeMesh, von_mises: &[f64]) -> Vec<String> {
    let mut notes = Vec::new();
    if !fine.is_quadratic() {
        notes.push(DRAFT_NOTE.to_owned());
    }
    let highest = (von_mises.iter().enumerate())
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|h| h.0);
    let reader = Reader::new(full);
    let mut all = Vec::with_capacity(fine.tets.len());
    let mut at_highest = Vec::new();
    for (e, t) in fine.tets.iter().enumerate() {
        let middle: Point = std::array::from_fn(|k| t.iter().map(|&n| fine.nodes[n][k]).sum());
        let Some(at) = reader.read(middle.map(|v| v / t.len() as f64)) else {
            continue;
        };
        let ratio = mean_edge(fine, e) / mean_edge(full, at.element);
        all.push(ratio);
        let mid = fine.mid.get(e);
        if highest.is_some_and(|h| t.contains(&h) || mid.is_some_and(|m| m.contains(&h))) {
            at_highest.push(ratio);
        }
    }
    all.sort_by(f64::total_cmp);
    let everywhere = all.get(all.len() / 2).is_some_and(|r| *r >= NOT_FINER);
    let there = !at_highest.is_empty()
        && at_highest.iter().sum::<f64>() / at_highest.len() as f64 >= NOT_FINER;
    let place = if everywhere {
        Some("in this area")
    } else if there {
        Some("at the place of its highest stress")
    } else {
        None
    };
    if let Some(place) = place {
        notes.push(format!(
            "{NOT_FINER_NOTE} {place}, so it cannot be expected to be more exact than the full \
             study there. Use a smaller element size for the fine model."
        ));
    }
    notes
}
