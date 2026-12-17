//! SimpleSim solver: linear static analysis with Tet4 (draft) and Tet10 (high quality)
//! elements.
//!
//! [`solve`] takes a mesh, a material, fixtures and loads and returns displacements and
//! stresses; [`run_study`] gathers those from a project, calls the mesher and then
//! [`solve`]. Units: mm, N, MPa; Z is up.

mod checks;
mod constraints;
mod element;
mod loads;
pub mod ordering;
mod solve;
mod study;

pub use solve::{SolveError, SolveInput, SolvedFields, solve, solve_with_extra_constraints};
pub use study::{RunError, run_study};

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
