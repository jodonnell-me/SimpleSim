//! SimpleSim solver: linear static analysis with Tet4 (draft) and Tet10 (high quality)
//! elements, and for 2D studies (plane stress, plane strain, axisymmetric) Tri3 and Tri6.
//!
//! [`solve`] takes a mesh, a material, fixtures and loads and returns displacements and
//! stresses; [`run_study`] gathers those from a project, calls the mesher and then
//! [`solve`]. Units: mm, N, MPa; Z is up.

pub mod adaptive;
mod assembly;
mod assembly_report;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the solver does not use beams yet; its tests do")
)]
mod beam;
#[cfg(test)]
mod beam_section_tests;
mod bearing;
mod checks;
mod connectors;
mod constraints;
mod coupling;
pub mod design_run;
mod element;
mod element2d;
pub mod error_estimate;
mod field_loads;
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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the solver does not use beams yet; its tests do")
)]
mod section_solution;
#[cfg(test)]
mod section_tests;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the solver does not use beams yet; its tests do")
)]
mod section_values;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the solver does not use shells yet; its tests do")
)]
mod shell;
#[cfg(test)]
mod shell_reference;
#[cfg(test)]
mod shell_tests;
mod solve;
mod solve2d;
mod springs;
mod study;
mod surface;
#[cfg(test)]
mod tests2d;
mod ties;

pub use error_estimate::{energy_error_against, error_estimate};
pub use free_parts::solve_with_settings;
pub use orthotropic::ORTHOTROPIC_CRITERIA_NOTE;
pub use solve::{SolveError, SolveInput, SolvedFields, solve, solve_with_extra_constraints};
pub use study::{RunError, run_study, run_study_2d};

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
