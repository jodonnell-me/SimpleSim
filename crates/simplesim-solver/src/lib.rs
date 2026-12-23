//! SimpleSim solver: linear static analysis with Tet4 (draft) and Tet10 (high quality)
//! elements, and for 2D studies (plane stress, plane strain, axisymmetric) Tri3 and Tri6.
//!
//! [`solve`] takes a mesh, a material, fixtures and loads and returns displacements and
//! stresses; [`run_study`] gathers those from a project, calls the mesher and then
//! [`solve`]. Units: mm, N, MPa; Z is up.

pub mod adaptive;
mod assembly;
mod assembly_report;
mod beam;
#[cfg(test)]
mod beam_section_tests;
mod bearing;
mod checks;
mod connectors;
mod constraints;
mod coupling;
mod cut_check;
pub mod design_run;
mod element;
mod element2d;
pub mod error_estimate;
mod field_loads;
mod fine_loads;
mod fine_near;
mod fine_notes;
mod fine_run;
mod fine_sharp;
mod fine_study;
pub mod free_parts;
mod hinge;
mod loads;
mod loads2d;
mod local_axes;
pub mod ordering;
mod orthotropic;
mod patches;
mod reactions;
mod rigid;
mod section_solution;
#[cfg(test)]
mod section_tests;
mod section_values;
mod shell;
#[cfg(test)]
mod shell_reference;
#[cfg(test)]
mod shell_tests;
mod solve;
mod solve2d;
mod springs;
mod study;
mod submodel;
mod surface;
#[cfg(test)]
mod tests2d;
mod thin;
mod ties;

pub use cut_check::{COVERED_AREA, FullRun, area_numbers, cut_check};
pub use error_estimate::{energy_error_against, error_estimate};
pub use fine_loads::{AREA_MISMATCH, AreaSetup, loads_in_area};
pub use fine_run::{FineRun, run_fine_model, solve_fine_model};
pub use fine_study::{
    FineModelResults, FineRequest, FineStudyRun, FullRunKind, NewFullRun, run_fine_study,
};
pub use free_parts::solve_with_settings;
pub use orthotropic::ORTHOTROPIC_CRITERIA_NOTE;
pub use simplesim_core::fine_piece::{CutFace, FaceInArea, FaceShare, FinePiece};
pub use solve::{SolveError, SolveInput, SolvedFields, solve, solve_with_extra_constraints};
pub use study::{RunError, run_study, run_study_2d};
pub use submodel::{
    CoarseRun, CutDisplacements, FixtureDifference, SubmodelFields, cut_displacements,
    cut_face_nodes, solve_submodel, solve_with_cut_displacements,
};
pub use thin::estimate::shell_error_against;

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
